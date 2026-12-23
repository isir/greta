//! The body's data files and joints against what Greta's own classes read (`tests/fixtures/body/data.tsv`): the BAP
//! channels of each joint, the skeleton, the intervals of the head and the torso, the hand shapes.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use common::{camille, repo};
use greta_core::body::data::{BodyData, Files, Intervals};
use greta_core::body::joints::{JOINTS, channels, joint};

/// The lines of `data.tsv` that begin with `kind`, without it.
fn java(kind: &str) -> Vec<Vec<String>> {
    let path = format!(
        "{}/tests/fixtures/body/data.tsv",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    let lines = text
        .lines()
        .map(|line| line.split('\t').map(str::to_string));
    lines
        .filter_map(|mut fields| {
            (fields.next().unwrap() == kind).then(|| fields.collect::<Vec<String>>())
        })
        .collect()
}

fn numbers<T: std::str::FromStr<Err: std::fmt::Debug>>(text: &str, separator: char) -> Vec<T> {
    text.split(separator).map(|n| n.parse().unwrap()).collect()
}

/// `JointType` and the order of `BAPType`; 0 is `null_bap`, an axis the joint does not have.
#[test]
fn joints_are_javas() {
    let lines = java("joint");
    assert_eq!((lines.len(), JOINTS), (89, 89));
    let mut ids = Vec::new();
    for line in &lines {
        let id = joint(&line[0]).unwrap_or_else(|| panic!("no joint {}", line[0]));
        let java: Vec<usize> = numbers(&line[1], ' ');
        assert_eq!(channels(id).to_vec(), java, "{}", line[0]);
        ids.push(id);
    }
    ids.sort_unstable();
    assert_eq!(ids, (0..JOINTS).collect::<Vec<_>>());
    assert_eq!(channels(joint("vc1").unwrap()), [53, 52, 51]);
    assert_eq!(joint("VC1"), None); // `Enum.valueOf`
    assert_eq!(joint("null_joint"), None);
}

/// World positions at rest, to the last bit: the file's bones have no rotation, so they are sums.
#[test]
fn skeleton_matches_java() {
    let skeleton = camille().body.skeleton;
    let lines = java("bone");
    assert_eq!(lines.len(), 99);
    for line in &lines {
        let p = skeleton
            .position(&line[0])
            .unwrap_or_else(|| panic!("no {}", line[0]));
        assert_eq!(vec![p.x, p.y, p.z], numbers::<f64>(&line[1], ' '));
    }
    assert_eq!(skeleton.position("tail"), None);
}

#[test]
fn intervals_match_java() {
    let body = camille().body;
    for (kind, ours) in [("head", body.head), ("torso", body.torso)] {
        let line = &java(kind)[0];
        assert_eq!(
            line[0],
            "forward backward turn_left turn_right roll_left roll_right"
        );
        let Intervals {
            forward,
            backward,
            turn_left,
            turn_right,
            roll_left,
            roll_right,
        } = ours;
        assert_eq!(
            vec![
                forward, backward, turn_left, turn_right, roll_left, roll_right
            ],
            numbers::<f64>(&line[1], ' '),
            "{kind}"
        );
    }
}

/// All shapes of Camille's file and of the default one, on both hands: Camille's come first (they share 27 names,
/// all with other angles), the left hand mirrors the right (`SymbolicConverter.java:199-221`).
#[test]
fn hand_shapes_match_java() {
    let shapes = camille().body.hand_shapes;
    let lines = java("shape");
    assert_eq!(lines.len(), 2 * 36);
    let mut rotations = 0;
    for line in &lines {
        let [name, side, joints] = &line[..] else {
            panic!("{line:?}");
        };
        let ours: BTreeMap<usize, _> = shapes
            .get(name, side == "left")
            .unwrap_or_else(|| panic!("no shape {name}"))
            .iter()
            .copied()
            .collect();
        let java: BTreeMap<usize, Vec<f64>> = joints
            .split(';')
            .map(|j| j.split_once('=').unwrap())
            .map(|(name, q)| (joint(name).unwrap(), numbers(q, ',')))
            .collect();
        rotations += java.len();
        assert!(ours.keys().eq(java.keys()), "{name} {side}");
        for (id, java) in &java {
            let q = ours[id];
            for (ours, java) in [q.x, q.y, q.z, q.w].iter().zip(java) {
                assert!((ours - java).abs() <= 1e-12, "{name} {side}: {q:?} {java}");
            }
        }
    }
    assert_eq!(rotations, 2 * (35 * 19 + 15)); // Camille's `relax` leaves four fingertips out
    // `Definition.getParameter`: whatever the case.
    assert_eq!(shapes.get("Form_Open", true), shapes.get("FORM_OPEN", true));
    assert!(shapes.get("Form_Open", true).is_some());
    assert_eq!(shapes.get("open_default", true), None); // of the gestuary, in no file
}

fn files() -> Files {
    let lexicon = repo().join("bin/BehaviorRealizer/AnimationLexicon");
    Files {
        skeleton: repo().join("bin/BehaviorRealizer/Skeleton/greta_skeleton.xml"),
        hand_shapes: lexicon.join("HandShape_camille.xml"),
        default_hand_shapes: lexicon.join("HandShape.xml"),
        head: lexicon.join("HeadIntervals.xml"),
        torso: lexicon.join("TorsoIntervals.xml"),
    }
}

#[test]
fn missing_file_is_an_error() {
    assert!(BodyData::load(&files()).is_ok());
    let forget: [fn(&mut Files) -> &mut PathBuf; 5] = [
        |f| &mut f.skeleton,
        |f| &mut f.hand_shapes,
        |f| &mut f.default_hand_shapes,
        |f| &mut f.head,
        |f| &mut f.torso,
    ];
    for (i, field) in forget.into_iter().enumerate() {
        let mut files = files();
        let name = format!("no-such-file-{i}.xml");
        *field(&mut files) = repo().join(&name);
        let error = BodyData::load(&files).unwrap_err();
        assert!(error.contains(&name), "{error}");
    }
}

fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("greta-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Greta's files give both directions of a movement the same angle: here each has its own.
#[test]
fn each_direction_has_its_own_interval() {
    let dir = scratch("intervals");
    let mut files = files();
    let text = std::fs::read_to_string(&files.head).unwrap();
    let mut parts = text.split("<max>");
    let mut numbered = parts.next().unwrap().to_string();
    for (i, part) in parts.enumerate() {
        let (_, rest) = part.split_once("</max>").unwrap();
        numbered += &format!("<max>{}</max>{rest}", i + 1);
    }
    files.head = dir.join("numbered.xml");
    std::fs::write(&files.head, numbered).unwrap();
    let head = BodyData::load(&files).unwrap().head;
    // The file's order: backward before forward, then left before right.
    let expected = Intervals {
        backward: 1.0,
        forward: 2.0,
        turn_left: 3.0,
        turn_right: 4.0,
        roll_left: 5.0,
        roll_right: 6.0,
    };
    assert_eq!(head, expected);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Where Java would go on with an angle of 0, or with the bone at the origin.
#[test]
fn incomplete_file_is_an_error() {
    let dir = scratch("incomplete");
    let broken = |original: PathBuf, from: &str, to: &str| {
        let text = std::fs::read_to_string(original).unwrap();
        assert!(text.contains(from), "{from}");
        let path = dir.join("broken.xml");
        std::fs::write(&path, text.replacen(from, to, 1)).unwrap();
        path
    };
    let error = |change: &dyn Fn(&mut Files)| {
        let mut files = files();
        change(&mut files);
        let error = BodyData::load(&files).unwrap_err();
        assert!(error.contains("broken.xml"), "{error}");
        error
    };

    let e = error(&|f| f.head = broken(f.head.clone(), "\"Rightward\"", "\"Upward\""));
    assert!(e.contains("Upward"), "{e}");
    let e = error(&|f| f.torso = broken(f.torso.clone(), "LateralRoll", "Other"));
    assert!(e.contains("LateralRoll"), "{e}");
    let e = error(&|f| f.head = broken(f.head.clone(), "<max>90</max>", "<max>a lot</max>"));
    assert!(e.contains("a lot"), "{e}");
    let e = error(&|f| {
        f.skeleton = broken(
            f.skeleton.clone(),
            "parent=\"sacroiliac\"",
            "parent=\"tail\"",
        );
    });
    assert!(e.contains("tail"), "{e}");
    let e = error(&|f| f.hand_shapes = broken(f.hand_shapes.clone(), "x=\"0.000\"", ""));
    assert!(e.contains("thumb_away"), "{e}");
    std::fs::remove_dir_all(dir).unwrap();
}
