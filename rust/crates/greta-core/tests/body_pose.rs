//! From a keyframe to joint rotations: the arm's inverse kinematics against what Greta's own solver computes
//! (`tests/fixtures/body/ik.tsv`), and what `SymbolicConverter` makes of a hand, a head and a torso. The values of whole
//! requests are compared in `body_frames.rs`.

mod common;

use common::{camille, number};
use greta_core::body::ik::ArmIk;
use greta_core::body::joints::joint;
use greta_core::body::pose::{Converter, Joints};
use greta_core::gesture::HandPose;
use greta_core::math::{Quat, Vec3};
use greta_core::spine::{Angle, Direction, HeadPose, TorsoPose};

fn numbers(text: &str) -> Vec<f64> {
    text.split(' ').map(number).collect()
}

fn same(a: Quat, b: Quat) -> bool {
    let off = [a.x - b.x, a.y - b.y, a.z - b.z, a.w - b.w];
    off.iter().all(|d| d.abs() < 1e-9)
}

fn at(joints: &Joints, name: &str) -> Quat {
    joints[&joint(name).unwrap()]
}

fn names(joints: &Joints, expected: &[&str]) -> bool {
    let mut ids: Vec<_> = expected.iter().map(|name| joint(name).unwrap()).collect();
    ids.sort_unstable();
    joints.keys().copied().eq(ids)
}

/// 40 targets per arm: the shoulder itself, one 10 m away, and those that Java gives up after 150 loops among them.
#[test]
fn ik_matches_java() {
    let skeleton = camille().body.skeleton;
    let arms = [true, false].map(|left| ArmIk::new(&skeleton, left).unwrap());
    let path = format!("{}/tests/fixtures/body/ik.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    let mut given_up = 0;
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with("joint")).collect();
    assert_eq!(lines.len(), 80);
    for line in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let [side, target, openness, loops, shoulder, elbow] = fields[..] else {
            panic!("{line}");
        };
        let target = numbers(target);
        let target = Vec3 {
            x: target[0],
            y: target[1],
            z: target[2],
        };
        let quat = |text| {
            let q = numbers(text);
            Quat {
                x: q[0],
                y: q[1],
                z: q[2],
                w: q[3],
            }
        };
        let solved = arms[usize::from(side == "right")].solve(target, number(openness));
        assert_eq!(solved.loops.to_string(), loops, "{line}");
        assert!(same(solved.shoulder, quat(shoulder)), "{line}\n{solved:?}");
        assert!(same(solved.elbow, quat(elbow)), "{line}\n{solved:?}");
        given_up += usize::from(solved.loops == 150);
    }
    assert_eq!(given_up, 42);
}

/// The cosine of a stretched arm may round to more than 1: no angle has it, so it counts as 1.
#[test]
fn a_stretched_arm_has_an_angle() {
    let arm = ArmIk::new(&camille().body.skeleton, true).unwrap();
    for step in 0..200 {
        let way = f64::from(step) / 20.0;
        let target = Vec3 {
            x: 500.0 * way.sin(),
            y: 60.0 + 500.0 * way.cos(),
            z: 100.0 * way,
        };
        let elbow = arm.solve(target, 0.0).elbow;
        assert!((elbow.angle()).is_finite(), "{target:?} {elbow:?}");
    }
}

fn converter() -> Converter {
    Converter::new(camille().body).unwrap()
}

fn hand(left: bool) -> HandPose {
    HandPose {
        left,
        shape: "relax".to_string(),
        position: Vec3 {
            x: 0.3,
            y: 0.2,
            z: 0.4,
        },
        wrist: Quat::from_euler_xyz_radians([0.3, -0.2, 0.5]),
        global: false,
        openness: 0.2,
        object: 0,
        stroke_end: false,
        fld: 0.0,
        pwr: 0.0,
    }
}

/// The origin is the middle of the body at the height of the elbow and the depth of the shoulder; the unit is the arm's
/// length, towards the hand's own side.
#[test]
fn hands_are_placed_in_the_gesture_space() {
    let converter = converter();
    let skeleton = camille().body.skeleton;
    for (left, side, out) in [(true, "l", 1.0), (false, "r", -1.0)] {
        let bone = |name: &str| skeleton.position(&format!("{side}_{name}")).unwrap();
        let length = (bone("shoulder") - bone("wrist")).length();
        let (_, target) = converter.arm(&hand(left));
        let expected = Vec3 {
            x: out * 0.3 * length,
            y: bone("elbow").y + 0.2 * length,
            z: bone("shoulder").z + 0.4 * length,
        };
        assert!((target - expected).length() < 1e-9, "{target:?}");
    }
}

#[test]
fn unknown_hand_shape_leaves_the_fingers_out() {
    let unknown = HandPose {
        shape: "no such shape".to_string(),
        ..hand(true)
    };
    let (joints, _) = converter().arm(&unknown);
    assert!(names(&joints, &["l_shoulder", "l_elbow", "l_wrist"]));
    let (joints, _) = converter().arm(&hand(false));
    assert_eq!(joints.len(), 3 + 15);
    assert!(joints.contains_key(&joint("r_thumb1").unwrap()));
}

/// The orientation of a wrist is the forearm's, unless it is `global`: then the arm's rotations are taken off it
/// (`ArmIKsolver.java:178-181`).
#[test]
fn global_wrist_is_turned_back_by_the_arm() {
    for (left, side) in [(true, "l"), (false, "r")] {
        let local = hand(left);
        let global = HandPose {
            global: true,
            ..local.clone()
        };
        let rotations = |hand: &HandPose| {
            let (joints, _) = converter().arm(hand);
            ["shoulder", "elbow", "wrist"].map(|name| at(&joints, &format!("{side}_{name}")))
        };
        let [shoulder, elbow, wrist] = rotations(&local);
        assert_eq!(wrist, local.wrist);
        let [same_shoulder, same_elbow, turned] = rotations(&global);
        assert_eq!([same_shoulder, same_elbow], [shoulder, elbow]);
        assert!(same(shoulder * elbow * turned, global.wrist), "{turned:?}");
    }
}

fn angle(direction: Option<Direction>, value: f64) -> Angle {
    Angle { direction, value }
}

/// 0.9 of the angle goes to the neck. The head turns 90° at most, leans 50° and rolls 60°.
#[test]
fn neck_spread() {
    use Direction::*;
    let rest = HeadPose::default();
    let vertical = |to| HeadPose {
        vertical: angle(Some(to), 0.5),
        ..rest
    };
    let sagittal = |to| HeadPose {
        sagittal: angle(Some(to), 0.5),
        ..rest
    };
    let lateral = |to| HeadPose {
        lateral: angle(Some(to), 0.5),
        ..rest
    };
    let unset = HeadPose {
        vertical: angle(None, 0.5),
        ..rest
    };
    let cases: [(HeadPose, [f64; 3]); 7] = [
        (vertical(Leftward), [0.0, 45.0, 0.0]),
        (vertical(Rightward), [0.0, -45.0, 0.0]),
        (sagittal(Forward), [25.0, 0.0, 0.0]),
        (sagittal(Backward), [-25.0, 0.0, 0.0]),
        (lateral(Leftward), [0.0, 0.0, -30.0]),
        (lateral(Rightward), [0.0, 0.0, 30.0]),
        (unset, [0.0; 3]),
    ];
    let all = ["vc1", "vc2", "vc3", "vc4", "vc5", "vc6", "vc7"];
    for (pose, degrees) in cases {
        let joints = converter().head(&pose);
        assert!(names(&joints, &all));
        for name in all {
            let share = if ["vc4", "vc7"].contains(&name) {
                0.2
            } else {
                0.1
            };
            let expected = Quat::from_euler_xyz_radians(degrees.map(|d| d.to_radians() * share));
            assert!(same(at(&joints, name), expected), "{pose:?} {name}");
        }
    }
}

/// How far the whole torso turns, from the 0.3 of it that `vl3` takes.
fn turned(pose: &TorsoPose) -> Quat {
    let joints = converter().torso(pose);
    assert!(names(&joints, &["vl5", "vl3", "vt7", "vt12"]));
    let [low, high] = [("vl5", "vl3", 0.3), ("vt7", "vt12", 0.2)].map(|(one, other, share)| {
        assert_eq!(at(&joints, one), at(&joints, other));
        let q = at(&joints, one);
        let axis = Vec3 {
            x: q.x,
            y: q.y,
            z: q.z,
        };
        Quat::from_axis_angle(axis, q.angle() / share)
    });
    assert!(same(low, high), "{low:?} {high:?}");
    low
}

/// A known bug of Java's: the gaze gives its torso no direction, and it turns to the right.
#[test]
fn torso_without_direction_turns_right() {
    let turn = std::f64::consts::FRAC_PI_8;
    let pose = |direction| TorsoPose {
        vertical: angle(direction, turn),
        ..TorsoPose::default()
    };
    let expected =
        |sign: f64| Quat::from_euler_xyz_radians([0.0, sign * turn * 45.0_f64.to_radians(), 0.0]);
    assert!(same(turned(&pose(None)), expected(-1.0)));
    assert!(same(
        turned(&pose(Some(Direction::Rightward))),
        expected(-1.0)
    ));
    assert!(same(
        turned(&pose(Some(Direction::Leftward))),
        expected(1.0)
    ));
}

/// The two other angles have a factor that the vertical one lacks (a known bug of Java's).
#[test]
fn torso_leans_and_rolls_less_than_it_turns() {
    use Direction::*;
    let most = (45.0_f64 * 0.45).to_radians();
    let sagittal = |to| TorsoPose {
        sagittal: angle(Some(to), 1.0),
        ..TorsoPose::default()
    };
    let lateral = |to| TorsoPose {
        lateral: angle(Some(to), 1.0),
        ..TorsoPose::default()
    };
    for (pose, expected) in [
        (sagittal(Forward), [most, 0.0, 0.0]),
        (sagittal(Backward), [-most, 0.0, 0.0]),
        (lateral(Leftward), [0.0, 0.0, -most]),
        (lateral(Rightward), [0.0, 0.0, most]),
    ] {
        let turned = turned(&pose);
        assert!(
            same(turned, Quat::from_euler_xyz_radians(expected)),
            "{pose:?} {turned:?}"
        );
    }
}

/// A torso of the library that names joints turns these, and nothing else.
#[test]
fn torso_with_joints_turns_these() {
    let turn = Quat::from_euler_xyz_radians([0.1, 0.2, 0.3]);
    let pose = TorsoPose {
        sagittal: angle(Some(Direction::Forward), 1.0),
        rotations: vec![(joint("vt2").unwrap(), turn)],
        ..TorsoPose::default()
    };
    let joints = converter().torso(&pose);
    assert!(names(&joints, &["vt2"]));
    assert_eq!(at(&joints, "vt2"), turn);
}
