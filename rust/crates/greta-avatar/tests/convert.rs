//! The characters as glTF.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::glb::{BYTE, Glb, LONG, number, numbers};
use common::{NINE, media, repo};
use greta_avatar::characters;
use greta_avatar::glb::write;
use greta_avatar::ogre::{Bone, Part, mesh, skeleton};
use serde_json::{Value, json};

struct Character {
    bones: Vec<Bone>,
    parts: Vec<Part>,
    pictures: HashMap<String, Vec<u8>>,
}

fn character(name: &str) -> Character {
    let title = name[..1].to_uppercase() + &name[1..];
    let mut pictures = HashMap::new();
    let body = media(&format!("{name}/color.jpg"));
    pictures.insert(format!("{title}_Autodesk_Body"), body);
    if ["alice", "camille", "emma", "laura"].contains(&name) {
        let hair = media(&format!("{name}/hair_color.jpg"));
        pictures.insert(format!("{title}_Autodesk_Hair"), hair);
    }
    Character {
        bones: skeleton(&media(&format!("{name}/body.skeleton"))).unwrap(),
        parts: mesh(&media(&format!("{name}/body.mesh"))).unwrap(),
        pictures,
    }
}

fn glb(of: &Character) -> Glb {
    Glb::read(&write(&of.bones, &of.parts, &of.pictures))
}

#[test]
fn a_glb_holds_what_ogre_holds() {
    for name in NINE {
        let ogre = character(name);
        let glb = glb(&ogre);

        let nodes = glb.list("nodes");
        let skin = &glb.list("skins")[0];
        let joints = skin["joints"].as_array().unwrap();
        assert_eq!(joints.len(), ogre.bones.len());
        for (i, bone) in ogre.bones.iter().enumerate() {
            // A bone's place in the skin, which the weights use, and its node are its place in Ogre's file.
            assert_eq!(joints[i], json!(i));
            let node = &nodes[i];
            assert_eq!(node["name"], bone.name.as_str());
            let turn = [bone.turn.x, bone.turn.y, bone.turn.z, bone.turn.w];
            assert_eq!(numbers(&node["rotation"]), turn.map(|n| n as f32));
            let place = [bone.place.x, bone.place.y, bone.place.z];
            assert_eq!(numbers(&node["translation"]), place.map(|n| n as f32));
            let size = [bone.size.x, bone.size.y, bone.size.z];
            assert_eq!(numbers(&node["scale"]), size.map(|n| n as f32));
            let children = ogre.bones.iter().enumerate();
            let children = children.filter(|(_, child)| child.parent == Some(i));
            let children: Vec<usize> = children.map(|(child, _)| child).collect();
            let expected = (!children.is_empty()).then(|| json!(children));
            assert_eq!(node.get("children"), expected.as_ref(), "{}", bone.name);
        }

        let primitives = glb.list("meshes")[0]["primitives"].as_array().unwrap();
        assert_eq!(primitives.len(), ogre.parts.len());
        for (i, (part, primitive)) in ogre.parts.iter().zip(primitives).enumerate() {
            let has = &primitive["attributes"];
            let what = format!("{name}, part {i}");
            let same = |read: Vec<[f32; 3]>, ogre: &[[f32; 3]]| read == ogre;
            let places = glb.floats(&has["POSITION"], "VEC3");
            assert!(same(places, &part.places), "{what}: places");
            let normals = glb.floats(&has["NORMAL"], "VEC3");
            assert!(same(normals, &part.normals), "{what}: normals");
            let picture = glb.floats::<2>(&has["TEXCOORD_0"], "VEC2");
            assert!(picture == part.picture, "{what}: picture");
            let bones = glb.rows::<4>(&has["JOINTS_0"], "VEC4", BYTE);
            let weights = glb.floats::<4>(&has["WEIGHTS_0"], "VEC4");
            for (v, expected) in part.weights.iter().enumerate() {
                let found: [(u8, f32); 4] =
                    std::array::from_fn(|k| (bones[v][k] as u8, weights[v][k]));
                assert_eq!(found, *expected, "{what}, vertex {v}");
            }
            let corners = glb.rows::<1>(&primitive["indices"], "SCALAR", LONG);
            assert!(corners.as_flattened() == part.triangles.as_flattened());

            let material = &glb.list("materials")[number(&primitive["material"])];
            assert_eq!(material["doubleSided"], true);
            let surface = &material["pbrMetallicRoughness"];
            assert_eq!(
                [&surface["metallicFactor"], &surface["roughnessFactor"]],
                [0.0, 1.0]
            );
            match ogre.pictures.get(&part.material) {
                Some(jpeg) => {
                    assert_eq!(material["name"], part.material.as_str());
                    let texture = number(&surface["baseColorTexture"]["index"]);
                    let image = number(&glb.list("textures")[texture]["source"]);
                    let image = &glb.list("images")[image];
                    assert_eq!(image["mimeType"], "image/jpeg");
                    assert!(
                        glb.view(&image["bufferView"]) == jpeg,
                        "{what}: its picture"
                    );
                }
                None => {
                    assert_eq!(material["name"], "eye_glass");
                    assert_eq!(material["alphaMode"], "BLEND");
                    assert_eq!(numbers::<4>(&surface["baseColorFactor"])[3..], [0.0]);
                    assert_eq!(surface.get("baseColorTexture"), None);
                }
            }
        }
        assert_eq!(
            glb.list("materials").len(),
            ogre.pictures.len() + 1,
            "{name}"
        );
        assert_eq!(glb.list("images").len(), ogre.pictures.len(), "{name}");
    }
}

type Matrix = [[f64; 4]; 3];

/// `a` after `b`.
fn after(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            let own = if c == 3 { a[r][3] } else { 0.0 };
            own + (0..3).map(|k| a[r][k] * b[k][c]).sum::<f64>()
        })
    })
}

/// From turn, place and size of a node, written out as glTF defines it.
fn matrix(node: &Value) -> Matrix {
    let [x, y, z, w] = numbers(&node["rotation"]).map(f64::from);
    let size: [f64; 3] = numbers(&node["scale"]).map(f64::from);
    let place: [f64; 3] = numbers(&node["translation"]).map(f64::from);
    let turn = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            if c == 3 {
                place[r]
            } else {
                turn[r][c] * size[c]
            }
        })
    })
}

#[test]
fn at_rest_the_skin_is_the_mesh() {
    for name in ["lena", "alice"] {
        let ogre = character(name);
        let glb = glb(&ogre);
        let mut in_figure: Vec<Matrix> = Vec::new();
        for (bone, node) in ogre.bones.iter().zip(glb.list("nodes")) {
            let own = matrix(node);
            in_figure.push(match bone.parent {
                Some(parent) => after(&in_figure[parent], &own),
                None => own,
            });
        }
        let back = &glb.list("skins")[0]["inverseBindMatrices"];
        let back = glb.floats::<16>(back, "MAT4");
        assert_eq!(back.len(), in_figure.len());
        let skin: Vec<Matrix> = in_figure
            .iter()
            .zip(&back)
            .map(|(bone, back)| {
                assert_eq!([back[3], back[7], back[11], back[15]], [0.0, 0.0, 0.0, 1.0]);
                let back = std::array::from_fn(|r| std::array::from_fn(|c| back[4 * c + r].into()));
                after(bone, &back)
            })
            .collect();
        for part in &ogre.parts {
            for (place, weights) in part.places.iter().zip(&part.weights) {
                let [x, y, z] = place.map(f64::from);
                for (r, own) in [x, y, z].into_iter().enumerate() {
                    let pulled = weights.iter().map(|(bone, weight)| {
                        let m = skin[usize::from(*bone)][r];
                        f64::from(*weight) * (m[0] * x + m[1] * y + m[2] * z + m[3])
                    });
                    let pulled: f64 = pulled.sum();
                    assert!((pulled - own).abs() < 1e-5, "{name}: {pulled}, not {own}");
                }
            }
        }
    }
}

#[test]
fn the_file_is_well_formed() {
    let ogre = character("camille");
    let glb = glb(&ogre);
    assert_eq!(glb.json["asset"]["version"], "2.0");
    let buffers = glb.list("buffers");
    assert_eq!(buffers.len(), 1);
    assert_eq!(number(&buffers[0]["byteLength"]), glb.data.len());
    let mut end = 0;
    for view in glb.list("bufferViews") {
        assert_eq!(view["buffer"], 0);
        let from = number(&view["byteOffset"]);
        assert_eq!(from % 4, 0);
        assert!(from >= end, "two views share bytes");
        end = from + number(&view["byteLength"]);
    }
    assert!(end <= glb.data.len());
    let primitives = glb.list("meshes")[0]["primitives"].as_array().unwrap();
    for (part, primitive) in ogre.parts.iter().zip(primitives) {
        let places = number(&primitive["attributes"]["POSITION"]);
        let places = &glb.list("accessors")[places];
        for axis in 0..3 {
            let on_axis = || part.places.iter().map(|place| place[axis]);
            let (least, most) = (on_axis().reduce(f32::min), on_axis().reduce(f32::max));
            assert_eq!(numbers::<3>(&places["min"])[axis], least.unwrap());
            assert_eq!(numbers::<3>(&places["max"])[axis], most.unwrap());
        }
    }
    // What is shown: the skin's root and the mesh with the skin.
    let nodes = glb.list("nodes");
    let shown = &glb.list("scenes")[number(&glb.json["scene"])]["nodes"];
    assert_eq!(*shown, json!([0, nodes.len() - 1]));
    let last = nodes.last().unwrap();
    assert_eq!([&last["mesh"], &last["skin"]], [0, 0]);
}

/// A checkout with one character.
fn checkout(folder: &str) -> PathBuf {
    let files = ["body.mesh", "body.skeleton", "color.jpg"].map(|file| format!("lena/{file}"));
    let [mesh, skeleton, picture] = &files;
    common::checkout(folder, &["autodesk.material", mesh, skeleton, picture])
}

fn program(args: &[&str], folder: &Path) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_greta-avatar"));
    program.args(args).current_dir(folder).output().unwrap()
}

#[test]
fn it_writes_into_a_folder_with_accents() {
    let repo = checkout("Gréta été");
    let run = program(&["convert", "Lena"], &repo.join("bin"));
    let said = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let path = characters::glb(&repo, "lena");
    assert!(said.contains(&path.display().to_string()), "{said}");
    let lena = character("lena");
    let expected = write(&lena.bones, &lena.parts, &lena.pictures);
    assert!(std::fs::read(&path).unwrap() == expected);
    let folder = std::fs::read_dir(path.parent().unwrap()).unwrap();
    assert_eq!(folder.count(), 1, "nothing is left over");
}

#[test]
fn a_failed_conversion_leaves_the_old_file() {
    let repo = checkout("half way");
    let path = characters::glb(&repo, "lena");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "the old one").unwrap();
    let picture = repo.join("bin/Player/Data/media/lena/color.jpg");
    std::fs::remove_file(picture).unwrap();
    let folder = repo.to_str().unwrap();
    let run = program(&["convert", "lena", "--greta", folder], &repo);
    let said = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{said}");
    assert!(said.contains("color.jpg"), "{said}");
    assert_eq!(std::fs::read(&path).unwrap(), b"the old one");
    let folder = std::fs::read_dir(path.parent().unwrap()).unwrap();
    assert_eq!(folder.count(), 1, "nothing is left over");
}

/// Else a mistake in a name would make her skin of glass.
#[test]
fn a_material_that_is_not_known_is_an_error() {
    let repo = checkout("another material");
    let scripts = repo.join("bin/Player/Data/media/autodesk.material");
    std::fs::write(&scripts, "material Lena : base {\n}\n").unwrap();
    let why = characters::convert(&repo, "lena").unwrap_err();
    assert!(why.contains("Lena_Autodesk_Body"), "{why}");
}

#[test]
fn an_unknown_name_lists_the_nine() {
    assert_eq!(characters::find("CAMILLE"), Ok("camille"));
    let run = program(&["convert", "lena", "greta"], repo());
    let said = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(2), "{said}");
    assert!(said.contains("\"greta\""), "{said}");
    for name in NINE {
        assert!(said.contains(name), "{said}");
    }
    assert_eq!(characters::NAMES, NINE);
}
