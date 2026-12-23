//! What the body performer reads for a character (`SymbolicConverter`): the skeleton of its arms, its hand shapes, how
//! far its head and torso turn. A file that is not complete is an error, where Java goes on with zeros.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use roxmltree::Node;

use super::joints::{JointId, joint};
use crate::fml::{elements, named, same_ignoring_case};
use crate::math::{Quat, Vec3};
use crate::xml::{first_child, first_text, number, parse};

/// Where the data of a character are.
#[derive(Debug, Clone)]
pub struct Files {
    /// `IK_SKELETON`.
    pub skeleton: PathBuf,
    /// `HANDSHAPE_REPOSITORY`, the character's and `default.ini`'s.
    pub hand_shapes: PathBuf,
    pub default_hand_shapes: PathBuf,
    /// `HEAD_INTERVALS`, `TORSO_INTERVALS`.
    pub head: PathBuf,
    pub torso: PathBuf,
}

#[derive(Debug, Clone)]
pub struct BodyData {
    pub skeleton: Skeleton,
    pub hand_shapes: HandShapes,
    pub head: Intervals,
    pub torso: Intervals,
}

impl BodyData {
    pub fn load(files: &Files) -> Result<BodyData, String> {
        Ok(BodyData {
            skeleton: parse(&files.skeleton, read_skeleton)?,
            hand_shapes: HandShapes::load(&files.hand_shapes, &files.default_hand_shapes)?,
            head: parse(&files.head, read_intervals)?,
            torso: parse(&files.torso, read_intervals)?,
        })
    }
}

/// The bones at rest.
#[derive(Debug, Clone)]
pub struct Skeleton {
    positions: HashMap<String, Vec3>,
}

impl Skeleton {
    /// Where the bone starts in the world (`Joint.getWorldPosition`), centimetres.
    pub fn position(&self, bone: &str) -> Option<Vec3> {
        self.positions.get(bone).copied()
    }
}

/// `IKSkeletonParser`: `<bones>`, each placed relative to its parent, and `<bonehierarchy>`. The rotations are not
/// read, as in Java.
fn read_skeleton(root: Node) -> Result<Skeleton, String> {
    let items = |list: &'static str, item: &'static str| {
        elements(root)
            .filter(move |n| named(*n, list))
            .flat_map(elements)
            .filter(move |n| named(*n, item))
    };
    let mut parents = HashMap::new();
    for link in items("bonehierarchy", "boneparent") {
        parents.insert(attribute(link, "bone")?, attribute(link, "parent")?);
    }
    let mut positions: HashMap<String, Vec3> = HashMap::new();
    for bone in items("bones", "bone") {
        let name = attribute(bone, "name")?;
        let position = first_child(bone, "position").ok_or(format!("bone {name}: no position"))?;
        let mut position = vector(position).map_err(|e| format!("bone {name}: {e}"))?;
        if let Some(parent) = parents.get(name) {
            let parent = positions
                .get(*parent)
                .ok_or(format!("bone {name}: its parent {parent} is not before it"))?;
            position = position + *parent;
        }
        positions.insert(name.to_string(), position);
    }
    Ok(Skeleton { positions })
}

fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str, String> {
    node.attribute(name)
        .ok_or_else(|| format!("<{}> has no {name}", node.tag_name().name()))
}

/// The attributes `x`, `y` and `z`.
fn vector(node: Node) -> Result<Vec3, String> {
    let get = |name| number(node, name)?.ok_or_else(|| format!("no {name}"));
    Ok(Vec3 {
        x: get("x")?,
        y: get("y")?,
        z: get("z")?,
    })
}

/// The finger joints of one hand in one shape.
type Fingers = Vec<(JointId, Quat)>;

/// The character's hand shapes over the default ones, by name (`HandShapeLibrary`, a `ParameterSet`).
#[derive(Debug, Clone)]
pub struct HandShapes {
    /// Upper-cased name → left hand, right hand.
    shapes: HashMap<String, [Fingers; 2]>,
}

impl HandShapes {
    fn load(current: &Path, default: &Path) -> Result<HandShapes, String> {
        let mut shapes = parse(default, read_hand_shapes)?;
        shapes.extend(parse(current, read_hand_shapes)?);
        Ok(HandShapes { shapes })
    }

    /// The rotations of the fingers in the shape `name`, whatever its case (`SymbolicConverter.getHandShape`).
    pub fn get(&self, name: &str, left: bool) -> Option<&[(JointId, Quat)]> {
        let [of_left, of_right] = self.shapes.get(&name.to_uppercase())?;
        Some(if left { of_left } else { of_right })
    }
}

/// `HandShapeLibrary.load`: the angles of a right hand, in degrees; a later shape replaces an earlier one of its name.
/// A joint that `JointType` does not know is left out: Java sends its rotation to `null_bap`.
fn read_hand_shapes(root: Node) -> Result<HashMap<String, [Fingers; 2]>, String> {
    let mut shapes = HashMap::new();
    for shape in elements(root).filter(|n| named(*n, "HandShape")) {
        let name = attribute(shape, "id")?;
        let mut hands: [Fingers; 2] = Default::default();
        for finger in elements(shape) {
            let right = finger.tag_name().name();
            let angles = vector(finger).map_err(|e| format!("shape {name}: {right}: {e}"))?;
            // `HandShape.setJoint` keeps `float`s.
            let [x, y, z] = [angles.x, angles.y, angles.z].map(|angle| angle as f32);
            for (hand, joint, angles) in [
                (0, joint(&right.replace("r_", "l_")), [x, -y, -z]),
                (1, joint(right), [x, y, z]),
            ] {
                hands[hand].extend(joint.map(|joint| (joint, Quat::from_euler_xyz(angles))));
            }
        }
        shapes.insert(name.to_uppercase(), hands);
    }
    Ok(shapes)
}

/// How far the head or the torso turns each way, degrees (`HeadIntervals`, `TorsoIntervals`: the `<max>`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Intervals {
    pub forward: f64,
    pub backward: f64,
    pub turn_left: f64,
    pub turn_right: f64,
    pub roll_left: f64,
    pub roll_right: f64,
}

/// Movement and amount in the file, then the two directions.
const MOVEMENTS: [(&str, &str, [&str; 2]); 3] = [
    ("SagittalTilt", "sagittal_amount", ["Forward", "Backward"]),
    (
        "VerticalTorsion",
        "vertical_amount",
        ["Leftward", "Rightward"],
    ),
    ("LateralRoll", "lateral_amount", ["Leftward", "Rightward"]),
];

fn read_intervals(root: Node) -> Result<Intervals, String> {
    let mut greatest = [[None; 2]; 3];
    for ((movement, amount, directions), greatest) in MOVEMENTS.iter().zip(&mut greatest) {
        let amounts = elements(root)
            .filter(|n| named(*n, movement))
            .flat_map(elements)
            .filter(|n| named(*n, amount));
        for node in amounts {
            let direction = attribute(node, "direction")?;
            let way = directions
                .iter()
                .position(|d| same_ignoring_case(d, direction))
                .ok_or_else(|| format!("<{amount}>: unknown direction {direction}"))?;
            let max = first_child(node, "max")
                .and_then(first_text)
                .ok_or_else(|| format!("<{amount}> {direction}: no max"))?;
            let max: f64 = max
                .trim()
                .parse()
                .map_err(|_| format!("<{amount}> {direction}: not a number: {max:?}"))?;
            greatest[way] = Some(max);
        }
    }
    let get = |movement: usize, way: usize| {
        greatest[movement][way].ok_or_else(|| {
            let (name, _, directions) = MOVEMENTS[movement];
            format!("no <{name}> {}", directions[way])
        })
    };
    Ok(Intervals {
        forward: get(0, 0)?,
        backward: get(0, 1)?,
        turn_left: get(1, 0)?,
        turn_right: get(1, 1)?,
        roll_left: get(2, 0)?,
        roll_right: get(2, 1)?,
    })
}
