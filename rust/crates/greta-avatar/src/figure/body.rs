//! BAP → bones (`BapMapper`, `ConcatenateJoints`).

use greta_core::body::joints::{channels, joint};
use greta_core::math::{Quat, Vec3};

use super::{Figure, Hinge, Place, Y};

/// `HumanoidRoot_tr_lateral`, `_vertical` and `_frontal`, millimetres: X, Y and Z of the whole figure.
const AGENT: [usize; 3] = [182, 181, 183];

/// Bones of the trunk and the joints that turn them, the lowest first.
const TRUNK: [(&str, &[&str]); 9] = [
    ("Hips", &["HumanoidRoot"]),
    ("Spine", &["vl5"]),
    ("Spine1", &["vl4", "vl3"]),
    ("Spine2", &["vl2", "vl1"]),
    ("Spine3", &["vt12"]),
    ("Spine4", &["vt11", "vt10", "vt9", "vt8", "vt7", "vt6"]),
    ("Neck", &["vt5", "vt4", "vt3", "vt2", "vt1", "vc7"]),
    ("Neck1", &["vc6", "vc5"]),
    ("Head", &["vc4", "vc3", "vc2", "vc1", "skullbase"]),
];

/// These turn the other way by half the angles, which keeps the waist its volume.
const WAIST: [(&str, &[&str]); 3] = [
    ("SpineV", &["vl5"]),
    ("Spine1V", &["vl4", "vl3"]),
    ("Spine2V", &["vl2", "vl1"]),
];

/// Bones of a side, with `Left` or `Right` in front, and their joints, with `l_` or `r_`.
const SIDE: [(&str, &[&str]); 25] = [
    ("UpLeg", &["hip"]),
    ("Leg", &["knee"]),
    ("Foot", &["ankle"]),
    ("ToeBase", &["midtarsal"]),
    ("Shoulder", &["sternoclavicular"]),
    ("Arm", &["acromioclavicular", "shoulder"]),
    ("ForeArm", &["elbow"]),
    ("Hand", &["wrist"]),
    ("HandThumb1", &["thumb1"]),
    ("HandThumb2", &["thumb2"]),
    ("HandThumb3", &["thumb3"]),
    ("HandIndex0", &["index0"]),
    ("HandIndex1", &["index1"]),
    ("HandIndex2", &["index2"]),
    ("HandIndex3", &["index3"]),
    ("HandMiddle1", &["middle1"]),
    ("HandMiddle2", &["middle2"]),
    ("HandMiddle3", &["middle3"]),
    ("HandRing1", &["ring1"]),
    ("HandRing2", &["ring2"]),
    ("HandRing3", &["ring3"]),
    ("HandPinky0", &["pinky0"]),
    ("HandPinky1", &["pinky1"]),
    ("HandPinky2", &["pinky2"]),
    ("HandPinky3", &["pinky3"]),
];

/// Main bone, the bone that takes a share of its turn about Y, the share, and on which side of the main bone it lies.
/// Java also names `LegRoll` for the foot, but the ankle has only two axes and the roll never moves (a known bug of
/// Java's).
const ROLLS: [(&str, &str, f64, Lies); 3] = [
    ("UpLeg", "UpLegRoll", 0.5, Lies::Below),
    ("Arm", "ArmRoll", 0.5, Lies::Below),
    ("Hand", "ForeArmRoll", 0.75, Lies::Above),
];

#[derive(Clone, Copy, PartialEq)]
enum Lies {
    Above,
    Below,
}

/// A bone with joints of its own.
pub(super) struct Main {
    hinge: Hinge,
    /// The BAP of each joint's axes.
    joints: Vec<[usize; 3]>,
    scale: f64,
    roll: Option<(Hinge, f64, Lies)>,
}

pub(super) fn mains(hinge: impl Fn(&str) -> Result<Hinge, String>) -> Result<Vec<Main>, String> {
    let main = |bone: &str, joints: Vec<String>, scale, roll| -> Result<Main, String> {
        Ok(Main {
            hinge: hinge(bone)?,
            joints: joints
                .iter()
                .map(|name| channels(joint(name).expect("a joint of the tables above")))
                .collect(),
            scale,
            roll,
        })
    };
    let mut mains = Vec::new();
    for (table, scale) in [(&TRUNK[..], 1.0), (&WAIST[..], -0.5)] {
        for (bone, joints) in table {
            let joints = joints.iter().map(|name| name.to_string()).collect();
            mains.push(main(bone, joints, scale, None)?);
        }
    }
    for (left, short) in [("Left", "l_"), ("Right", "r_")] {
        for (bone, joints) in SIDE {
            let roll = match ROLLS.iter().find(|(main, ..)| *main == bone) {
                Some((_, roll, share, lies)) => {
                    Some((hinge(&format!("{left}{roll}"))?, *share, *lies))
                }
                None => None,
            };
            let joints = joints.iter().map(|name| format!("{short}{name}")).collect();
            mains.push(main(&format!("{left}{bone}"), joints, 1.0, roll)?);
        }
    }
    Ok(mains)
}

impl Main {
    fn turn(&self, bap: &impl Fn(usize) -> i32) -> Quat {
        let units = match &self.joints[..] {
            [one] => one.map(bap),
            several => cut(several
                .iter()
                .map(|joint| Quat::from_euler_xyz_radians(joint.map(|c| radians(bap(c)))))
                .fold(Quat::IDENTITY, |below, joint| below * joint)),
        };
        Quat::from_euler_xyz_radians(units.map(|unit| radians(unit) * self.scale))
    }
}

/// The angles as whole BAP values, which is what Java passes on.
fn cut(turn: Quat) -> [i32; 3] {
    let Vec3 { x, y, z } = turn.euler_xyz();
    [x, y, z].map(|angle| (angle * 100_000.0) as i32)
}

fn radians(bap: i32) -> f64 {
    f64::from(bap) / 100_000.0
}

/// The turn about Y, the first of three in the order Y, X, Z.
fn about_y(turn: Quat) -> f64 {
    let Quat { x, y, z, w } = turn;
    (2.0 * (x * z + y * w)).atan2(1.0 - 2.0 * (x * x + y * y))
}

impl Figure {
    /// The bones of the body, always the same ones. `values[0]` is BAP 1, as in `ParamFrame`; `None` counts as 0.
    pub fn body(&self, values: &[Option<i32>]) -> Vec<(u16, Place)> {
        // Channel 0 is that of an axis a joint does not have.
        let bap = |channel: usize| {
            let value = channel.checked_sub(1).and_then(|i| values.get(i));
            value.copied().flatten().unwrap_or(0)
        };
        let [x, y, z] = AGENT.map(|channel| f64::from(bap(channel)) / 1000.0);
        let mut root = self.start[self.root];
        root.place = root.place + Vec3 { x, y, z };
        let mut bones = vec![(self.root as u16, root)];
        let mut turn = |hinge: &Hinge, by: Quat| {
            let place = Place {
                turn: hinge.turned(by),
                ..self.start[hinge.bone]
            };
            bones.push((hinge.bone as u16, place));
        };
        for main in &self.body {
            let mut own = main.turn(&bap);
            if let Some((roll, share, lies)) = &main.roll {
                let twist = Quat::from_axis_angle(Y, about_y(own) * share);
                turn(roll, twist);
                own = match lies {
                    Lies::Below => own * twist.inverse(),
                    Lies::Above => twist.inverse() * own,
                };
            }
            turn(&main.hinge, own);
        }
        bones
    }
}
