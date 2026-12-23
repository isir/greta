//! Ogre's binary meshes (1.40) and skeletons (1.10), and the pictures that its material scripts name.
//!
//! A file is a row of blocks: kind, length, content, often with blocks in it. The lengths are wrong in places (a submesh
//! says less than it holds, a bone leaves out its name), so these two are read by what they must hold.

use std::collections::HashMap;

use greta_core::math::{Quat, Vec3};

/// A bone at rest, relative to its parent.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub turn: Quat,
    pub place: Vec3,
    pub size: Vec3,
}

/// A part of a mesh with one material.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Part {
    pub material: String,
    pub places: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Where each vertex is in the picture, from its upper left corner.
    pub picture: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    /// The bones of each vertex; `(0, 0.0)` where it has fewer than four.
    pub weights: Vec<[(u8, f32); 4]>,
}

const HEADER: u16 = 0x1000;
const MESH: u16 = 0x3000;
const SUBMESH: u16 = 0x4000;
const SUBMESH_OPERATION: u16 = 0x4010;
const SUBMESH_ASSIGNMENT: u16 = 0x4100;
const SUBMESH_TEXTURE_ALIAS: u16 = 0x4200;
const GEOMETRY: u16 = 0x5000;
const GEOMETRY_DECLARATION: u16 = 0x5100;
const GEOMETRY_BUFFER: u16 = 0x5200;
const BOUNDS: u16 = 0x9000;
const BONE: u16 = 0x2000;
const BONE_PARENT: u16 = 0x3000;

/// The length of a bone without a size and, as the files have it, without its name.
const PLAIN_BONE: usize = BLOCK_HEAD + 2 + 3 * 4 + 4 * 4;
/// Kind and length.
const BLOCK_HEAD: usize = 6;

/// What a vertex element holds (`VertexElementSemantic`).
const PLACE: u16 = 1;
const NORMAL: u16 = 4;
const PICTURE: u16 = 7;

/// The bones by their handles; parents come before their children.
pub fn skeleton(file: &[u8]) -> Result<Vec<Bone>, String> {
    let mut reader = Reader::new(file, "[Serializer_v1.10]")?;
    let mut bones: Vec<Bone> = Vec::new();
    while reader.at < file.len() {
        let block = reader.block("a block of the skeleton")?;
        match block.kind {
            BONE => {
                let name = reader.text("a bone")?;
                let [handle] = reader.shorts(&name)?;
                if usize::from(handle) != bones.len() {
                    return Err(format!("{name} has the handle {handle}"));
                }
                let place = reader.vector(&name)?;
                let [x, y, z, w] = reader.floats(&name)?.map(f64::from);
                let turn = Quat { x, y, z, w };
                let mut size = Vec3 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                };
                if block.length > PLAIN_BONE {
                    size = reader.vector(&name)?;
                }
                bones.push(Bone {
                    name,
                    parent: None,
                    turn,
                    place,
                    size,
                });
            }
            BONE_PARENT => {
                let [child, parent] = reader.shorts("the parent of a bone")?.map(usize::from);
                if parent >= child || child >= bones.len() {
                    return Err(format!("bone {child} hangs on bone {parent}"));
                }
                bones[child].parent = Some(parent);
            }
            _ => reader.at = block.end,
        }
    }
    // A file that ends behind its first bone would pass for a skeleton of one.
    match &bones[..] {
        [root, others @ ..]
            if root.parent.is_none()
                && !others.is_empty()
                && others.iter().all(|bone| bone.parent.is_some()) =>
        {
            Ok(bones)
        }
        _ => Err("the skeleton ends before all its bones hang on one".into()),
    }
}

/// The parts, up to the bounds of the mesh; what follows only makes Ogre faster.
pub fn mesh(file: &[u8]) -> Result<Vec<Part>, String> {
    let mut reader = Reader::new(file, "[MeshSerializer_v1.40]")?;
    let block = reader.block("the mesh")?;
    if block.kind != MESH {
        return Err(format!("a block {:#06x} instead of the mesh", block.kind));
    }
    reader.bytes(1, "the mesh")?; // does it move with a skeleton
    let mut parts = Vec::new();
    loop {
        let block = reader.block("the mesh, before its bounds")?;
        match block.kind {
            SUBMESH => parts.push(submesh(&mut reader)?),
            BOUNDS => return Ok(parts),
            _ => reader.at = block.end,
        }
    }
}

fn submesh(reader: &mut Reader) -> Result<Part, String> {
    let mut part = Part {
        material: reader.text("a part of the mesh")?,
        ..Part::default()
    };
    let what = part.material.clone();
    if reader.bytes(1, &what)? != [0] {
        return Err(format!("{what} has no vertices of its own"));
    }
    let count = reader.long(&what)? as usize;
    let wide = reader.bytes(1, &what)? != [0];
    let indices: Vec<u32> = if wide {
        let (raw, _) = reader.bytes(count.saturating_mul(4), &what)?.as_chunks();
        raw.iter().map(|index| u32::from_le_bytes(*index)).collect()
    } else {
        let (raw, _) = reader.bytes(count.saturating_mul(2), &what)?.as_chunks();
        let short = raw.iter().map(|index| u16::from_le_bytes(*index));
        short.map(u32::from).collect()
    };
    part.triangles = indices.as_chunks().0.to_vec();
    while let Some(kind) = reader.next_kind() {
        if !matches!(
            kind,
            GEOMETRY | SUBMESH_OPERATION | SUBMESH_ASSIGNMENT | SUBMESH_TEXTURE_ALIAS
        ) {
            break;
        }
        let block = reader.block(&what)?;
        match kind {
            GEOMETRY => geometry(reader, &mut part, block.end)?,
            SUBMESH_ASSIGNMENT => assignment(reader, &mut part)?,
            _ => reader.at = block.end,
        }
    }
    let vertices = part.places.len();
    match indices.iter().find(|index| **index as usize >= vertices) {
        Some(index) => Err(format!("{what}: no vertex {index} of {vertices}")),
        None => Ok(part),
    }
}

fn geometry(reader: &mut Reader, part: &mut Part, end: usize) -> Result<(), String> {
    let what = part.material.clone();
    let count = reader.long(&what)? as usize;
    // Buffer, form, what it holds, where in a vertex, number.
    let mut elements: Vec<[u16; 5]> = Vec::new();
    while reader.at < end {
        let block = reader.block(&what)?;
        if block.kind == GEOMETRY_DECLARATION {
            while reader.at < block.end {
                reader.block(&what)?;
                elements.push(reader.shorts(&what)?);
            }
        } else if block.kind == GEOMETRY_BUFFER {
            let [number, size] = reader.shorts(&what)?;
            reader.block(&what)?;
            let data = reader.bytes(count.saturating_mul(size.into()), &what)?;
            let floats = |held: u16| -> Option<(&[u8], usize)> {
                let element = elements.iter().find(|e| e[0] == number && e[2] == held)?;
                Some((data, usize::from(element[3])))
            };
            let size = usize::from(size);
            if let Some((data, offset)) = floats(PLACE) {
                part.places = rows(data, size, offset, &what)?;
            }
            if let Some((data, offset)) = floats(NORMAL) {
                part.normals = rows(data, size, offset, &what)?;
            }
            if let Some((data, offset)) = floats(PICTURE) {
                part.picture = rows(data, size, offset, &what)?;
            }
        }
        reader.at = block.end;
    }
    if [part.places.len(), part.normals.len(), part.picture.len()] != [count; 3] {
        return Err(format!("{what}: places, normals or picture are missing"));
    }
    part.weights = vec![[(0, 0.0); 4]; count];
    Ok(())
}

/// `N` floats of each vertex.
fn rows<const N: usize>(
    data: &[u8],
    size: usize,
    offset: usize,
    what: &str,
) -> Result<Vec<[f32; N]>, String> {
    if offset + 4 * N > size {
        return Err(format!("{what}: a vertex of {size} bytes"));
    }
    let vertices = data.chunks_exact(size);
    Ok(vertices
        .map(|vertex| std::array::from_fn(|i| float(&vertex[offset + 4 * i..])))
        .collect())
}

fn assignment(reader: &mut Reader, part: &mut Part) -> Result<(), String> {
    let vertex = reader.long(&part.material)? as usize;
    let [bone] = reader.shorts(&part.material)?;
    let [weight] = reader.floats(&part.material)?;
    let slot = part.weights.get_mut(vertex);
    let slot = slot.and_then(|slots| slots.iter_mut().find(|(_, weight)| *weight == 0.0));
    match (slot, u8::try_from(bone)) {
        (Some(slot), Ok(bone)) => *slot = (bone, weight),
        _ => {
            let what = &part.material;
            return Err(format!(
                "{what}: vertex {vertex} cannot hang on bone {bone}"
            ));
        }
    }
    Ok(())
}

/// Material → its picture (`diffuseMap`), relative to `media/`.
pub fn pictures(material_file: &str) -> HashMap<String, String> {
    let mut pictures = HashMap::new();
    let mut material = "";
    for line in material_file.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[..] {
            ["material", name, ..] => material = name.trim_end_matches(':'),
            ["set_texture_alias", "diffuseMap", picture] => {
                pictures.insert(material.to_string(), picture.to_string());
            }
            _ => {}
        }
    }
    pictures
}

struct Block {
    kind: u16,
    length: usize,
    /// Where the next one begins, if its length is right.
    end: usize,
}

struct Reader<'a> {
    file: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(file: &'a [u8], version: &str) -> Result<Reader<'a>, String> {
        let mut reader = Reader { file, at: 0 };
        let known = reader.shorts("its header") == Ok([HEADER]);
        if known && reader.text("its header").as_deref() == Ok(version) {
            return Ok(reader);
        }
        Err(format!("not a file of Ogre's {version}"))
    }

    fn bytes(&mut self, count: usize, what: &str) -> Result<&'a [u8], String> {
        let rest = self.file.get(self.at..).unwrap_or_default();
        let bytes = rest.get(..count);
        let bytes = bytes.ok_or_else(|| format!("the file ends in {what}"))?;
        self.at += count;
        Ok(bytes)
    }

    fn shorts<const N: usize>(&mut self, what: &str) -> Result<[u16; N], String> {
        let bytes = self.bytes(2 * N, what)?;
        Ok(std::array::from_fn(|i| {
            u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]])
        }))
    }

    fn long(&mut self, what: &str) -> Result<u32, String> {
        let bytes = self.bytes(4, what)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn floats<const N: usize>(&mut self, what: &str) -> Result<[f32; N], String> {
        let bytes = self.bytes(4 * N, what)?;
        Ok(std::array::from_fn(|i| float(&bytes[4 * i..])))
    }

    fn vector(&mut self, what: &str) -> Result<Vec3, String> {
        let [x, y, z] = self.floats(what)?.map(f64::from);
        Ok(Vec3 { x, y, z })
    }

    /// Up to the end of the line, which is not part of it.
    fn text(&mut self, what: &str) -> Result<String, String> {
        let rest = self.file.get(self.at..).unwrap_or_default();
        let length = rest.iter().position(|byte| *byte == b'\n');
        let length = length.ok_or_else(|| format!("the file ends in the name of {what}"))?;
        self.at += length + 1;
        Ok(String::from_utf8_lossy(&rest[..length]).into_owned())
    }

    fn next_kind(&self) -> Option<u16> {
        let bytes = self.file.get(self.at..self.at + 2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn block(&mut self, what: &str) -> Result<Block, String> {
        let start = self.at;
        let [kind] = self.shorts(what)?;
        let length = self.long(what)? as usize;
        Ok(Block {
            kind,
            length,
            end: start.saturating_add(length.max(BLOCK_HEAD)),
        })
    }
}

fn float(bytes: &[u8]) -> f32 {
    f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}
