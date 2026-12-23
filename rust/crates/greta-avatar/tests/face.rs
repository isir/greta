//! FAP → bones, against Java's own classes (`fixtures/bones/`).

mod common;

use std::collections::BTreeSet;

use common::NINE;
use common::bones::{assert_near, expected, figure, handle, recorded};
use greta_avatar::figure::{Figure, Place};
use greta_core::math::{Quat, Vec3};

/// Java leaves the nose still when only the right nostril is set (a known bug of Java's), the port does not.
const RIGHT_NOSTRIL_ALONE: [&str; 2] = ["alone-f62+", "alone-f62-"];

fn handles(bones: &[(u16, Place)]) -> BTreeSet<u16> {
    bones.iter().map(|(at, _)| *at).collect()
}

fn names(figure: &Figure, handles: &BTreeSet<u16>) -> Vec<String> {
    let name = |at: &u16| figure.bones()[usize::from(*at)].name.clone();
    handles.iter().map(name).collect()
}

/// By how much a bone is turned away from its start, in degrees.
fn turned(start: Place, now: Place) -> f64 {
    let (a, b) = (start.turn, now.turn);
    let along = (a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w).abs();
    2.0 * along.min(1.0).acos().to_degrees()
}

#[test]
fn the_face_is_javas() {
    let mut frames_seen = 0;
    let mut eyes_held_back = 0;
    for name in NINE {
        let figure = figure(name);
        for frame in recorded(name).1 {
            if RIGHT_NOSTRIL_ALONE.contains(&frame.name.as_str()) {
                continue;
            }
            frames_seen += 1;
            let face = figure.face(&frame.face);
            assert_eq!(face.len(), 20, "the bones of the face");
            for (at, place) in face {
                let at = usize::from(at);
                let bone = &figure.bones()[at].name;
                let java = expected(figure.start()[at], frame.moved.get(bone));
                let what = format!("{name}, frame {}, {bone}", frame.name);
                if bone.ends_with("Eye") && turned(figure.start()[at], java) > 45.0 {
                    // No further than 45 degrees, where Java has no limit.
                    eyes_held_back += 1;
                    let turn = turned(figure.start()[at], place);
                    assert!((turn - 45.0).abs() < 1e-3, "{what}: {turn} degrees");
                    continue;
                }
                assert_near(&what, place, java);
            }
        }
    }
    assert_eq!(frames_seen, 2 * 631 + 7 * 3);
    // Both eyes of camille and lena, in the three frames of `15-regard` with 121,500, and in the five of `16-hochement`,
    // which was recorded after it: Java leaves the eyes where they are.
    assert_eq!(eyes_held_back, 2 * 2 * (3 + 5));
}

/// Both eyes, turned by hundred-thousandths of a radian to the side and up or down.
fn eyes(figure: &Figure, yaw: i32, pitch: i32) -> [Place; 2] {
    let mut values = vec![None; 69];
    values[22..26].copy_from_slice(&[Some(yaw), Some(yaw), Some(pitch), Some(pitch)]);
    let face = figure.face(&values);
    ["LeftEye", "RightEye"].map(|eye| {
        let at = handle(figure, eye);
        let of = |(bone, _): &&(u16, Place)| usize::from(*bone) == at;
        face.iter().find(of).unwrap().1
    })
}

/// 45 degrees are 78,540 units.
#[test]
fn the_eyes_turn_no_further_than_45_degrees() {
    let figure = figure("camille");
    let start = ["LeftEye", "RightEye"].map(|eye| figure.start()[handle(&figure, eye)]);
    let degrees = |yaw, pitch| {
        let now = eyes(&figure, yaw, pitch);
        [0, 1].map(|eye| turned(start[eye], now[eye]))
    };
    let told = |yaw, pitch, expected: f64| {
        for turn in degrees(yaw, pitch) {
            let near = (turn - expected).abs() < 1e-3;
            assert!(near, "{yaw}, {pitch}: {turn} degrees, not {expected}");
        }
    };
    told(34_907, 0, 20.0);
    told(0, -61_087, 35.0);
    told(78_539, 0, 45.0);
    // As Java tells her to in `15-regard`, to the other side, up, down, and both at once.
    for (yaw, pitch) in [
        (121_500, 0),
        (-121_500, 0),
        (0, 90_000),
        (0, -90_000),
        (60_000, 60_000),
        (-314_000, 200_000),
    ] {
        told(yaw, pitch, 45.0);
    }
}

/// An eye that is held back still looks to where it is told.
#[test]
fn an_eye_that_is_held_back_keeps_its_direction() {
    let figure = figure("camille");
    let same = |a: [Place; 2], b: [Place; 2]| {
        assert_near("left", a[0], b[0]);
        assert_near("right", a[1], b[1]);
    };
    same(eyes(&figure, 121_500, 0), eyes(&figure, 78_540, 0));
    same(eyes(&figure, 0, -90_000), eyes(&figure, 0, -78_540));
    // To the side and up at once: the same way as without the limit, but not all of it.
    let side = Vec3 {
        x: 1.0,
        ..Vec3::ZERO
    };
    let up = Vec3 {
        z: -1.0,
        ..Vec3::ZERO
    };
    let whole = Quat::from_axis_angle(side, 0.6) * Quat::from_axis_angle(up, 0.6);
    let part = 45_f64.to_radians() / whole.angle();
    assert!(part < 1.0, "it is held back");
    let start = figure.start()[handle(&figure, "LeftEye")];
    let expected = Place {
        turn: Quat::IDENTITY.slerp(whole, part, true) * start.turn,
        ..start
    };
    assert_near("both", eyes(&figure, 60_000, 60_000)[0], expected);
}

#[test]
fn face_and_body_share_no_bone() {
    for name in NINE {
        let figure = figure(name);
        let face = handles(&figure.face(&[]));
        let body = handles(&figure.body(&[]));
        assert_eq!(face.len(), 20, "{name}: a bone is there twice");
        let both = face.intersection(&body).copied().collect();
        assert_eq!(names(&figure, &both), [""; 0], "{name}");
        // Together they are all that Java moves, and each only with its own values.
        for frame in recorded(name).1 {
            assert_eq!(handles(&figure.face(&frame.face)), face, "always the same");
            for bone in frame.moved.keys() {
                let at = handle(&figure, bone) as u16;
                let known = match frame.name.get(..7) {
                    Some("alone-f") => face.contains(&at),
                    Some("alone-b") => body.contains(&at),
                    _ => face.contains(&at) || body.contains(&at),
                };
                assert!(known, "{name}, {}: {bone}", frame.name);
            }
        }
    }
}

/// FAP 61 and 62, the left and the right nostril.
fn nostrils(figure: &Figure, left: Option<i32>, right: Option<i32>) -> Place {
    let mut values = vec![None; 69];
    (values[60], values[61]) = (left, right);
    let at = handle(figure, "Nostrils");
    let face = figure.face(&values);
    face.iter()
        .find(|(bone, _)| usize::from(*bone) == at)
        .unwrap()
        .1
}

#[test]
fn the_right_nostril_alone_moves_the_nose() {
    let figure = figure("camille");
    for value in [700, -450] {
        let left = nostrils(&figure, Some(value), None);
        assert_ne!(left.size, nostrils(&figure, None, None).size);
        assert_eq!(nostrils(&figure, None, Some(value)), left);
    }
}

/// The larger of those that are set; one that is not set is not a 0.
#[test]
fn a_negative_nostril_counts() {
    let figure = figure("camille");
    let left = nostrils(&figure, Some(-300), None);
    assert!(left.size.x < 1.0, "{left:?}");
    assert_eq!(nostrils(&figure, Some(-300), Some(-600)), left);
    assert_eq!(nostrils(&figure, Some(-600), Some(-300)), left);
    let both = nostrils(&figure, Some(-300), Some(0));
    assert_eq!(both, nostrils(&figure, None, None));
}
