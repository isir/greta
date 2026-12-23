//! From the hand, head or torso of a keyframe to the rotations of the joints (`SymbolicConverter.java`).

use std::collections::BTreeMap;
use std::f64::consts::PI;

use super::data::BodyData;
use super::ik::ArmIk;
use super::joints::{JointId, joint};
use crate::gesture::HandPose;
use crate::math::{Quat, Vec3, to_radians};
use crate::spine::{Angle, Direction, HeadPose, TorsoPose};

/// The rotation of each joint that a pose sets.
pub type Joints = BTreeMap<JointId, Quat>;

const X: Vec3 = Vec3 {
    x: 1.0,
    ..Vec3::ZERO
};
const Y: Vec3 = Vec3 {
    y: 1.0,
    ..Vec3::ZERO
};
const Z: Vec3 = Vec3 {
    z: 1.0,
    ..Vec3::ZERO
};

/// How the rotation of the head and of the torso is spread.
const NECK: [(&str, f64); 7] = [
    ("vc1", 0.1),
    ("vc2", 0.1),
    ("vc3", 0.1),
    ("vc4", 0.2),
    ("vc5", 0.1),
    ("vc6", 0.1),
    ("vc7", 0.2),
];
const SPINE: [(&str, f64); 4] = [("vl5", 0.3), ("vl3", 0.3), ("vt7", 0.2), ("vt12", 0.2)];

/// What turns the poses of a character's keyframes.
#[derive(Debug, Clone)]
pub struct Converter {
    data: BodyData,
    left: Arm,
    right: Arm,
    /// How hard a hand's openness of 1 pushes the elbow outwards.
    openness: f64,
}

/// One arm, with the space of its gestures: a position is in arm's lengths from `origin`.
#[derive(Debug, Clone)]
struct Arm {
    ik: ArmIk,
    origin: Vec3,
    /// Towards the arm's own side, up, forward.
    scale: Vec3,
    /// Shoulder, elbow, wrist.
    joints: [JointId; 3],
}

impl Arm {
    fn new(data: &BodyData, left: bool) -> Result<Arm, String> {
        let bone = |name: &str| {
            let position = data.skeleton.position(name);
            position.ok_or_else(|| format!("the skeleton has no {name}"))
        };
        let names = ["shoulder", "elbow", "wrist"].map(|name| format!("{}_{name}", side(left)));
        let [shoulder, elbow, wrist] = &names;
        let length = (bone(shoulder)? - bone(wrist)?).length();
        Ok(Arm {
            ik: ArmIk::new(&data.skeleton, left)?,
            origin: Vec3 {
                x: bone("HumanoidRoot")?.x,
                y: bone(elbow)?.y,
                z: bone(shoulder)?.z,
            },
            scale: Vec3 {
                x: if left { length } else { -length },
                y: length,
                z: length,
            },
            joints: [known(shoulder), known(elbow), known(wrist)],
        })
    }
}

fn side(left: bool) -> &'static str {
    if left { "l" } else { "r" }
}

/// A joint named in this file.
fn known(name: &str) -> JointId {
    joint(name).unwrap_or_else(|| panic!("no joint {name}"))
}

impl Converter {
    pub fn new(data: BodyData) -> Result<Converter, String> {
        let (left, right) = (Arm::new(&data, true)?, Arm::new(&data, false)?);
        Ok(Converter {
            openness: (left.scale.y + right.scale.y) / 2.0 * f64::from(0.0362_f32),
            data,
            left,
            right,
        })
    }

    /// The fingers, the wrist, and the arm that brings it to its target (`getArm`); the target comes back too, in the
    /// world.
    pub fn arm(&self, hand: &HandPose) -> (Joints, Vec3) {
        let arm = if hand.left { &self.left } else { &self.right };
        let mut joints = Joints::new();
        match self.data.hand_shapes.get(&hand.shape, hand.left) {
            Some(fingers) => joints.extend(fingers.iter().copied()),
            None => eprintln!("body: no hand shape {}", hand.shape),
        }
        let target = Vec3 {
            x: hand.position.x * arm.scale.x + arm.origin.x,
            y: hand.position.y * arm.scale.y + arm.origin.y,
            z: hand.position.z * arm.scale.z + arm.origin.z,
        };
        let solved = arm.ik.solve(target, hand.openness * self.openness);
        let wrist = if hand.global {
            (solved.shoulder * solved.elbow).inverse() * hand.wrist
        } else {
            hand.wrist
        };
        joints.extend(
            arm.joints
                .into_iter()
                .zip([solved.shoulder, solved.elbow, wrist]),
        );
        (joints, target)
    }

    /// The neck (`getHead`); an angle without direction is not turned.
    pub fn head(&self, head: &HeadPose) -> Joints {
        let most = &self.data.head;
        let turn = |angle: Angle, positive, most: f64, least: f64| match angle.direction {
            None => 0.0,
            Some(way) if way == positive => to_radians(most) * angle.value,
            Some(_) => -to_radians(least) * angle.value,
        };
        let x = turn(
            head.sagittal,
            Direction::Forward,
            most.forward,
            most.backward,
        );
        let y = turn(
            head.vertical,
            Direction::Leftward,
            most.turn_left,
            most.turn_right,
        );
        let z = turn(
            head.lateral,
            Direction::Rightward,
            most.roll_right,
            most.roll_left,
        );
        let share = |share: f64| {
            Quat::from_axis_angle(Y, y * share)
                * Quat::from_axis_angle(X, x * share)
                * Quat::from_axis_angle(Z, z * share)
        };
        NECK.iter()
            .map(|(name, part)| (known(name), share(*part)))
            .collect()
    }

    /// The joints that the pose names, or its three angles spread over the spine (`getTorse`). Known bugs, kept: an
    /// angle without direction turns to the right, backward or to the right side; the vertical one goes as far as the
    /// lateral one may, and lacks the 0.45 of the two others.
    pub fn torso(&self, torso: &TorsoPose) -> Joints {
        if !torso.rotations.is_empty() {
            return torso.rotations.iter().copied().collect();
        }
        let most = &self.data.torso;
        let is = |angle: Angle, way| angle.direction == Some(way);
        let y = if is(torso.vertical, Direction::Leftward) {
            torso.vertical.value * to_radians(most.roll_left)
        } else {
            -torso.vertical.value * to_radians(most.roll_right)
        };
        let x = if is(torso.sagittal, Direction::Forward) {
            torso.sagittal.value * most.forward
        } else {
            -torso.sagittal.value * most.backward
        };
        let z = if is(torso.lateral, Direction::Leftward) {
            -torso.lateral.value * most.roll_left
        } else {
            torso.lateral.value * most.roll_right
        };
        let whole = Quat::from_axis_angle(Y, y)
            * Quat::from_axis_angle(X, x * PI / 180.0 * 0.45)
            * Quat::from_axis_angle(Z, z * PI / 180.0 * 0.45);
        SPINE
            .iter()
            .map(|(name, part)| (known(name), Quat::IDENTITY.slerp(whole, *part, true)))
            .collect()
    }
}
