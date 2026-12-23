//! BAP → bones, against Java's own classes (`fixtures/bones/`).

mod common;

use std::collections::BTreeSet;

use common::bones::{Move, assert_near, expected, figure, handle, recorded};
use common::{NINE, media};
use greta_avatar::figure::{Figure, Place};
use greta_avatar::ogre::skeleton;
use greta_core::math::{Quat, Vec3};

/// BAP 1 to 296 with these set.
fn baps(set: &[(usize, i32)]) -> Vec<Option<i32>> {
    let mut values = vec![None; 296];
    for (channel, value) in set {
        values[channel - 1] = Some(*value);
    }
    values
}

fn of(figure: &Figure, body: &[(u16, Place)], bone: &str) -> Place {
    let handle = handle(figure, bone);
    let found = body.iter().find(|(at, _)| usize::from(*at) == handle);
    found.unwrap_or_else(|| panic!("{bone} is left out")).1
}

#[test]
fn the_start_is_javas() {
    for name in NINE {
        let figure = figure(name);
        let (start, _) = recorded(name);
        assert_eq!(start.len(), 6, "{name}");
        assert_eq!(figure.start().len(), figure.bones().len());
        for (bone, place) in figure.bones().iter().zip(figure.start()) {
            let file = Place {
                turn: bone.turn,
                place: bone.place,
                size: bone.size,
            };
            let java = expected(file, start.get(&bone.name));
            assert_near(&format!("{name}, {}", bone.name), *place, java);
        }
    }
}

#[test]
fn the_body_is_javas() {
    let mut frames_seen = 0;
    for name in NINE {
        let figure = figure(name);
        for frame in recorded(name).1 {
            frames_seen += 1;
            let body = figure.body(&frame.body);
            assert_eq!(
                body.len(),
                1 + 9 + 3 + 2 * (25 + 3),
                "the bones of the body"
            );
            for (at, place) in body {
                let (bone, before) = (
                    &figure.bones()[usize::from(at)].name,
                    figure.start()[usize::from(at)],
                );
                // Java moves the whole figure, not its first bone.
                let agent = Move {
                    place: Some(before.place + frame.agent),
                    ..Move::default()
                };
                let moved = if bone == "master" {
                    Some(&agent)
                } else {
                    frame.moved.get(bone)
                };
                let what = format!("{name}, frame {}, {bone}", frame.name);
                assert_near(&what, place, expected(before, moved));
            }
        }
    }
    assert_eq!(frames_seen, 2 * 633 + 7 * 3);
}

#[test]
fn nothing_else_moves() {
    for name in NINE {
        let figure = figure(name);
        let bones = |body: Vec<(u16, Place)>| -> Vec<u16> {
            body.into_iter().map(|(handle, _)| handle).collect()
        };
        let still = bones(figure.body(&baps(&[])));
        let each: BTreeSet<_> = still.iter().collect();
        assert_eq!(each.len(), still.len(), "{name}: a bone is there twice");
        for frame in recorded(name).1 {
            assert_eq!(bones(figure.body(&frame.body)), still, "always the same");
            if !frame.name.starts_with("alone-b") {
                continue;
            }
            for bone in frame.moved.keys() {
                let at = handle(&figure, bone) as u16;
                assert!(each.contains(&at), "{name}, {}: {bone}", frame.name);
            }
        }
    }
}

/// Java puts the product of several joints back into whole BAP values.
#[test]
fn joints_are_cut_to_whole_units() {
    let figure = figure("camille");
    let neck = handle(&figure, "Neck1");
    let mut parent = Quat::IDENTITY;
    let mut above = figure.bones()[neck].parent;
    while let Some(bone) = above {
        parent = figure.start()[bone].turn * parent;
        above = figure.bones()[bone].parent;
    }
    let own = figure.start()[neck].turn;
    // vc6 tilts, vc5 turns and rolls.
    let set = [(68, 31_234), (64, 23_456), (63, -17_890)];
    let turn = of(&figure, &figure.body(&baps(&set)), "Neck1").turn;
    let joint = parent * turn * (parent * own).inverse();
    let angles = joint.normalized().euler_xyz();
    let product = Quat::from_euler_xyz_radians([0.31234, 0.0, 0.0])
        * Quat::from_euler_xyz_radians([0.0, 0.23456, -0.17890]);
    let exact = product.euler_xyz();
    let units = |v: Vec3| [v.x, v.y, v.z].map(|angle| angle * 100_000.0);
    for (angle, exact) in units(angles).into_iter().zip(units(exact)) {
        assert!((exact - exact.round()).abs() > 0.01, "{exact} is whole");
        assert!(
            (angle - exact.trunc()).abs() < 1e-5,
            "{angle}, not {exact} cut"
        );
    }
}

/// A known bug of Java's: the ankle has no roll, so its turn stays in the foot.
#[test]
fn the_lower_leg_stays_as_in_java() {
    let figure = figure("camille");
    let body = figure.body(&baps(&[(16, 60_000), (17, 60_000)]));
    for side in ["Left", "Right"] {
        let roll = handle(&figure, &format!("{side}LegRoll"));
        assert!(body.iter().all(|(at, _)| usize::from(*at) != roll));
        let foot = handle(&figure, &format!("{side}Foot"));
        let turned = of(&figure, &body, &format!("{side}Foot")).turn;
        let angle = (turned * figure.start()[foot].turn.inverse()).angle();
        assert!((angle - 0.6).abs() < 1e-6, "{side}: {angle}");
    }
}

#[test]
fn other_skeletons_are_refused() {
    let read = |path: &str| Figure::new(skeleton(&media(path)).unwrap());
    let why = read("franck/body.skeleton").err().unwrap();
    assert!(why.contains("Spine3"), "{why}");
    for old in [
        "greta/woman.skeleton",
        "obadiah/body.skeleton",
        "obadiah/man.skeleton",
        "poppy/body.skeleton",
        "spike/body.skeleton",
    ] {
        let why = read(old).err().unwrap();
        assert!(why.contains("master"), "{old}: {why}");
    }
    assert!(Figure::new(Vec::new()).is_err());
}
