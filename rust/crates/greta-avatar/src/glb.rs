//! A character as binary glTF 2.0: bones, skin and pictures in one file.
//!
//! The numbers are those of Ogre's files, bit for bit: both count in metres with Y up, and both begin a picture at its
//! upper left corner. Only what Ogre works out by itself is added, how to come from the mesh to each bone.

use std::collections::HashMap;

use greta_core::math::{Quat, Vec3};
use serde_json::{Value, json};

use crate::ogre::{Bone, Part};

/// The name of the material over the eyes, which the window draws as glass.
pub const GLASS: &str = "eye_glass";

/// Component types and targets of glTF.
const BYTE: u32 = 5121;
const LONG: u32 = 5125;
const FLOAT: u32 = 5126;
const VERTICES: u32 = 34962;
const INDICES: u32 = 34963;

/// `pictures`: material → JPEG. A material without one is the glass of the eyes.
pub fn write(bones: &[Bone], parts: &[Part], pictures: &HashMap<String, Vec<u8>>) -> Vec<u8> {
    let mut file = File::default();
    let mut materials: Vec<(&str, Value)> = Vec::new();
    let (mut images, mut textures) = (Vec::new(), Vec::new());
    let mut primitives = Vec::new();
    for part in parts {
        let known = materials
            .iter()
            .position(|(name, _)| *name == part.material);
        let material = known.unwrap_or_else(|| {
            let surface = match pictures.get(&part.material) {
                Some(jpeg) => {
                    let view = file.view(jpeg, None);
                    images.push(json!({ "bufferView": view, "mimeType": "image/jpeg" }));
                    textures.push(json!({ "source": images.len() - 1 }));
                    skin_material(&part.material, textures.len() - 1)
                }
                None => glass(),
            };
            materials.push((&part.material, surface));
            materials.len() - 1
        });
        primitives.push(file.primitive(part, material));
    }
    let back = file.floats(&to_bones(bones), "MAT4", None);

    let mut nodes: Vec<Value> = bones.iter().map(node).collect();
    for (at, bone) in bones.iter().enumerate() {
        if let Some(parent) = bone.parent {
            let children = &mut nodes[parent]["children"];
            match children.as_array_mut() {
                Some(children) => children.push(at.into()),
                None => *children = json!([at]),
            }
        }
    }
    nodes.push(json!({ "name": "Figure", "mesh": 0, "skin": 0 }));
    let joints: Vec<usize> = (0..bones.len()).collect();
    let mut json = json!({
        "asset": { "version": "2.0", "generator": "greta-avatar" },
        "scene": 0,
        "scenes": [{ "nodes": [0, bones.len()] }],
        "nodes": nodes,
        "meshes": [{ "name": "Figure", "primitives": primitives }],
        "skins": [{ "joints": joints, "skeleton": 0, "inverseBindMatrices": back }],
        "materials": materials.into_iter().map(|(_, surface)| surface).collect::<Vec<_>>(),
        "accessors": file.accessors,
        "bufferViews": file.views,
        "buffers": [{ "byteLength": file.data.len() }],
    });
    // A list may be left out, but not be empty.
    if !images.is_empty() {
        json["images"] = images.into();
        json["textures"] = textures.into();
    }
    chunks(json.to_string().into_bytes(), file.data)
}

fn node(bone: &Bone) -> Value {
    let Bone {
        turn, place, size, ..
    } = bone;
    json!({
        "name": bone.name,
        "rotation": [turn.x, turn.y, turn.z, turn.w],
        "translation": [place.x, place.y, place.z],
        "scale": [size.x, size.y, size.z],
    })
}

fn skin_material(name: &str, texture: usize) -> Value {
    json!({
        "name": name,
        "doubleSided": true,
        "pbrMetallicRoughness": {
            "baseColorTexture": { "index": texture },
            "metallicFactor": 0.0,
            "roughnessFactor": 1.0,
        },
    })
}

/// Not to be seen at all, so that another program shows the eyes behind it.
fn glass() -> Value {
    json!({
        "name": GLASS,
        "doubleSided": true,
        "alphaMode": "BLEND",
        "pbrMetallicRoughness": {
            "baseColorFactor": [1.0, 1.0, 1.0, 0.0],
            "metallicFactor": 0.0,
            "roughnessFactor": 1.0,
        },
    })
}

/// The bytes, and what is where in them.
#[derive(Default)]
struct File {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl File {
    fn primitive(&mut self, part: &Part, material: usize) -> Value {
        let places = self.floats(&part.places, "VEC3", Some(VERTICES));
        let (least, most) = ends(&part.places);
        self.accessors[places]["min"] = json!(least);
        self.accessors[places]["max"] = json!(most);
        let normals = self.floats(&part.normals, "VEC3", Some(VERTICES));
        let picture = self.floats(&part.picture, "VEC2", Some(VERTICES));
        let joints: Vec<u8> = part
            .weights
            .iter()
            .flatten()
            .map(|(bone, _)| *bone)
            .collect();
        let joints = self.accessor(&joints, part.weights.len(), "VEC4", BYTE, Some(VERTICES));
        let weights: Vec<[f32; 4]> = part
            .weights
            .iter()
            .map(|w| w.map(|(_, weight)| weight))
            .collect();
        let weights = self.floats(&weights, "VEC4", Some(VERTICES));
        let corners = part.triangles.as_flattened();
        let bytes: Vec<u8> = corners
            .iter()
            .flat_map(|corner| corner.to_le_bytes())
            .collect();
        let indices = self.accessor(&bytes, corners.len(), "SCALAR", LONG, Some(INDICES));
        json!({
            "attributes": {
                "POSITION": places,
                "NORMAL": normals,
                "TEXCOORD_0": picture,
                "JOINTS_0": joints,
                "WEIGHTS_0": weights,
            },
            "indices": indices,
            "material": material,
        })
    }

    fn floats<const N: usize>(
        &mut self,
        rows: &[[f32; N]],
        kind: &str,
        target: Option<u32>,
    ) -> usize {
        let numbers = rows.as_flattened().iter();
        let bytes: Vec<u8> = numbers.flat_map(|number| number.to_le_bytes()).collect();
        self.accessor(&bytes, rows.len(), kind, FLOAT, target)
    }

    fn accessor(
        &mut self,
        bytes: &[u8],
        count: usize,
        kind: &str,
        component: u32,
        target: Option<u32>,
    ) -> usize {
        let view = self.view(bytes, target);
        self.accessors.push(json!({
            "bufferView": view,
            "componentType": component,
            "count": count,
            "type": kind,
        }));
        self.accessors.len() - 1
    }

    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        let mut view = json!({
            "buffer": 0,
            "byteOffset": self.data.len(),
            "byteLength": bytes.len(),
        });
        if let Some(target) = target {
            view["target"] = target.into();
        }
        self.views.push(view);
        self.data.extend(bytes);
        fill(&mut self.data, 0);
        self.views.len() - 1
    }
}

/// The least and the largest number on each axis.
fn ends(places: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let on = |axis: usize| places.iter().map(move |place| place[axis]);
    (
        std::array::from_fn(|axis| on(axis).fold(f32::INFINITY, f32::min)),
        std::array::from_fn(|axis| on(axis).fold(f32::NEG_INFINITY, f32::max)),
    )
}

/// Rows of a matrix without the last one, which is always 0 0 0 1.
type Matrix = [[f64; 4]; 3];

/// For each bone, from the resting mesh to the bone; column by column, as glTF has it.
fn to_bones(bones: &[Bone]) -> Vec<[f32; 16]> {
    let mut into: Vec<Matrix> = Vec::with_capacity(bones.len());
    for bone in bones {
        let own = from_parent(bone);
        into.push(match bone.parent {
            Some(parent) => after(&own, &into[parent]),
            None => own,
        });
    }
    let column_by_column = |m: Matrix| {
        std::array::from_fn(|i| match (i % 4, i / 4) {
            (3, 3) => 1.0,
            (3, _) => 0.0,
            (row, column) => m[row][column] as f32,
        })
    };
    into.into_iter().map(column_by_column).collect()
}

/// From the parent's frame into the bone's: the way of its node, back.
fn from_parent(bone: &Bone) -> Matrix {
    let axes = axes(bone.turn.normalized());
    let size = [bone.size.x, bone.size.y, bone.size.z];
    std::array::from_fn(|row| {
        let axis = axes[row] * (1.0 / size[row]);
        [axis.x, axis.y, axis.z, -axis.dot(bone.place)]
    })
}

/// Where a turn brings X, Y and Z.
fn axes(turn: Quat) -> [Vec3; 3] {
    let Quat { x, y, z, w } = turn;
    let axis = |x, y, z| Vec3 { x, y, z };
    [
        axis(
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
        ),
        axis(
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
        ),
        axis(
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
        ),
    ]
}

/// `a` after `b`.
fn after(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let own = if column == 3 { a[row][3] } else { 0.0 };
            own + (0..3).map(|k| a[row][k] * b[k][column]).sum::<f64>()
        })
    })
}

fn chunks(mut json: Vec<u8>, data: Vec<u8>) -> Vec<u8> {
    fill(&mut json, b' ');
    let size = |bytes: &[u8]| (bytes.len() as u32).to_le_bytes();
    let length = 12 + 8 + json.len() + 8 + data.len();
    let mut file = Vec::with_capacity(length);
    file.extend(b"glTF");
    file.extend(2u32.to_le_bytes());
    file.extend((length as u32).to_le_bytes());
    file.extend(size(&json));
    file.extend(b"JSON");
    file.extend(json);
    file.extend(size(&data));
    file.extend(b"BIN\0");
    file.extend(data);
    file
}

/// Up to a multiple of 4.
fn fill(bytes: &mut Vec<u8>, with: u8) {
    bytes.resize(bytes.len().next_multiple_of(4), with);
}
