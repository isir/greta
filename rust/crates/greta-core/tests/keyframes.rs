//! The body's keyframes against those of Java's realizer (`tests/fixtures/body/*.kf`): which, in what order, when, and
//! their values. The sessions are played whole: what a request leaves behind is part of the next one.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use common::body::session;
use common::{camille, face, number, repo};
use greta_core::body::joints::joint;
use greta_core::face::units::{ActionUnits, Side};
use greta_core::gesture::{Gestuary, HandPose};
use greta_core::math::{Quat, Vec3};
use greta_core::mode::{Mode, Reaction};
use greta_core::realizer::{Keyframe, Libraries, Part, Realized, Realizer};
use greta_core::signals::{Expressive, Modality, Signal};
use greta_core::spine::{Angle, Direction, HeadPose, SpineLibrary, TorsoPose};

fn quat(text: &str) -> Quat {
    let q: Vec<f64> = text.split(',').map(number).collect();
    Quat {
        x: q[0],
        y: q[1],
        z: q[2],
        w: q[3],
    }
}

/// Java's keyframe, from its line in the `.kf`.
fn java(line: &str) -> Keyframe {
    let fields: Vec<&str> = line.split('\t').collect();
    let angle = |text: &str| {
        let (value, direction) = text.split_once(':').unwrap();
        Angle {
            direction: match direction {
                "FORWARD" => Some(Direction::Forward),
                "BACKWARD" => Some(Direction::Backward),
                "LEFTWARD" => Some(Direction::Leftward),
                "RIGHTWARD" => Some(Direction::Rightward),
                "-" => None,
                other => panic!("{other}"),
            },
            value: number(value),
        }
    };
    let (class, modality, part) = match fields[0] {
        "head" => {
            let pose = HeadPose {
                sagittal: angle(fields[3]),
                vertical: angle(fields[4]),
                lateral: angle(fields[5]),
                pwr: number(fields[6]),
            };
            ("HeadKeyframe", "head", Part::Head(pose))
        }
        "torso" => {
            // `shakeHead` turns a `vt15`, which is no joint: `null_joint` for Java's performer.
            let known = |r: &&str| *r != "-" && !r.starts_with("vt15=");
            let rotations = fields[7].split(';').filter(known).map(|r| {
                let (name, q) = r.split_once('=').unwrap();
                let joint = joint(name).unwrap_or_else(|| panic!("no joint {name}"));
                (joint, quat(q))
            });
            let pose = TorsoPose {
                sagittal: angle(fields[3]),
                vertical: angle(fields[4]),
                lateral: angle(fields[5]),
                rotations: rotations.collect(),
                pwr: number(fields[6]),
            };
            ("TorsoKeyframe", "torso", Part::Torso(pose))
        }
        "hand" => {
            let either = |text: &str, yes: &str, no: &str| {
                assert!([yes, no].contains(&text), "{text}");
                text == yes
            };
            let pose = HandPose {
                left: either(fields[3], "left", "right"),
                shape: fields[4].to_string(),
                position: Vec3 {
                    x: number(fields[5]),
                    y: number(fields[6]),
                    z: number(fields[7]),
                },
                wrist: quat(fields[8]),
                global: either(fields[9], "global", "local"),
                openness: number(fields[10]),
                fld: number(fields[11]),
                pwr: number(fields[12]),
                stroke_end: either(fields[13], "stroke_end", "useless"),
                object: fields[14].parse().unwrap(),
            };
            ("GestureKeyframe", "gesture", Part::Hand(pose))
        }
        other => panic!("{other}"),
    };
    Keyframe {
        class,
        modality,
        signal: fields[2].to_string(),
        offset: number(fields[1]),
        duration: None,
        part,
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// The body's keyframes, without the `-ready` and the `-relax` that come at the time of a `-stroke` of the same hand:
/// Java makes them or not by the last bit of `ready - preparation + preparation`, which is the platform's, and its
/// performer leaves out the second of two keyframes at the same time.
fn body(keyframes: &[Keyframe]) -> Vec<Keyframe> {
    let hand = |k: &Keyframe| match &k.part {
        Part::Hand(pose) => Some(pose.object),
        _ => None,
    };
    let twice = |k: &Keyframe| {
        let named = k.signal.contains("-ready-") || k.signal.contains("-relax-");
        let stroke = |s: &Keyframe| {
            s.signal.contains("-stroke-") && hand(s) == hand(k) && near(s.offset, k.offset)
        };
        named && keyframes.iter().any(stroke)
    };
    let of_the_body =
        |k: &Keyframe| matches!(k.part, Part::Head(_) | Part::Torso(_) | Part::Hand(_));
    let kept = |k: &&Keyframe| of_the_body(k) && !twice(k);
    keyframes.iter().filter(kept).cloned().collect()
}

/// The same poses in the same order. Times and angles to 1e-9: Java's times are rounded by the clock added to them,
/// and its angles depend on `sin` and `acos`, whose last bit is the platform's. The rest is read from files: equal.
fn assert_same(at: &str, rust: &[Keyframe], java_lines: &[String]) -> usize {
    let rust = body(rust);
    let java = body(&java_lines.iter().map(|l| java(l)).collect::<Vec<_>>());
    let list = |keyframes: &[Keyframe]| -> String {
        keyframes.iter().map(|k| format!("\n  {k:?}")).collect()
    };
    let show = || format!("{at}\nRust:{}\nJava:{}", list(&rust), list(&java));
    assert_eq!(rust.len(), java.len(), "{}", show());
    let same = |a: &Angle, b: &Angle| a.direction == b.direction && near(a.value, b.value);
    // Java's number for each hand that several keyframes share.
    let mut objects: BTreeMap<usize, usize> = BTreeMap::new();
    for (r, j) in rust.iter().zip(&java) {
        let values = match (&r.part, &j.part) {
            (Part::Head(a), Part::Head(b)) => {
                same(&a.sagittal, &b.sagittal)
                    && same(&a.vertical, &b.vertical)
                    && same(&a.lateral, &b.lateral)
                    && a.pwr == b.pwr
            }
            (Part::Torso(a), Part::Torso(b)) => {
                let mut rotations = [a.rotations.clone(), b.rotations.clone()];
                for list in &mut rotations {
                    list.sort_by_key(|(joint, _)| *joint);
                }
                same(&a.sagittal, &b.sagittal)
                    && same(&a.vertical, &b.vertical)
                    && same(&a.lateral, &b.lateral)
                    && a.pwr == b.pwr
                    && rotations[0] == rotations[1]
            }
            (Part::Hand(a), Part::Hand(b)) => {
                let known = objects.insert(a.object, b.object);
                let object = a.object;
                known.is_none_or(|known| known == b.object)
                    && *a
                        == HandPose {
                            object,
                            ..b.clone()
                        }
            }
            _ => false,
        };
        assert!(
            values && r.signal == j.signal && near(r.offset, j.offset),
            "{}\nfirst difference:\n  {r:?}\n  {j:?}",
            show()
        );
    }
    let distinct: BTreeSet<&usize> = objects.values().collect();
    assert_eq!(distinct.len(), objects.len(), "{}", show());
    java_lines.len()
}

/// Plays the session, the neck turned by `yaw` when each request comes; how many keyframes were compared.
fn compare_looking(name: &str, yaw: impl Fn(usize) -> f64) -> usize {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let mut compared = 0;
    for (i, request) in session(name).iter().enumerate() {
        let at = format!("{name} {}", request.name);
        let realized = realizer
            .realize(&request.signals, yaw(i), request.clock)
            .unwrap_or_else(|e| panic!("{at}: {e}"));
        compared += assert_same(&at, &realized.keyframes, &request.keyframes);
    }
    compared
}

fn compare(name: &str) -> usize {
    compare_looking(name, |_| 0.0)
}

/// What the planner made of the 16 FML, four times.
#[test]
fn recorded_keyframes_match_java() {
    let sessions = ["pass1", "pass2", "pass3", "half"];
    assert_eq!(sessions.map(compare), [117, 112, 114, 112]);
}

/// Every gesture, head and torso that Camille's lexicon can name, too short and long enough, over the range of the
/// expressivity.
#[test]
fn keyframes_of_the_lexicon_match_java() {
    assert_eq!(compare("sweep"), 2048);
}

/// Overlapping heads, their sum above 1, repetitions, torsos with angles and what they leave to the next one.
#[test]
fn overlapping_heads_and_turned_torsos_match_java() {
    assert_eq!(compare("spines"), 59);
}

/// Two gestures of a request share the hands of the rest pose; those of two requests do not.
#[test]
fn two_gestures_match_java() {
    assert_eq!(compare("two-gestures"), 26);
    assert_eq!(compare("overlap-gestures"), 26);
}

/// Three gestures less than 0.5 s apart, down to overlapping ones: they go from one to the next without a rest, or lose
/// the one whose stroke comes too early.
#[test]
fn chained_gestures_match_java() {
    assert_eq!(compare("chained"), 1846);
}

/// Gestures of up to 11 poses with less time than these need, down to none.
#[test]
fn squeezed_gestures_match_java() {
    assert_eq!(compare("squeezed"), 114);
}

/// Gazes too short for the head to get there, two in a request, the one that ends last given first, and a nod that
/// begins before the gaze or ends after it.
#[test]
fn unusual_gazes_match_java() {
    assert_eq!(compare("gazes"), 72);
}

/// The head follows a gaze 0.05 s later, until a gaze comes while the neck is turned to the right: from then on, at
/// once (`GazeKeyframeGenerator.java:340-342`).
#[test]
fn gaze_loses_its_latency_when_the_neck_is_right() {
    let right_at_the_second = |i| if i == 1 { -0.02 } else { 0.0 };
    assert_eq!(compare_looking("overlap-gaze", right_at_the_second), 38);
}

/// A head that no library has still holds the default position from its start to its end.
#[test]
fn unknown_head_rests() {
    assert_eq!(compare("unknown-head"), 14);
}

/// A torso that no library has is left out, and the realizer goes on, where Java stops for good (a known bug of
/// Java's): the rest of the request, 03, is as without it, and so is 04 after it.
#[test]
fn unknown_torso_is_left_out() {
    let alone = session("pass2");
    let alone = |name: &str| alone.iter().find(|r| r.name == name).unwrap();
    let mut realizer = Realizer::new(0.0, camille().libraries);
    for (request, same) in session("unknown-torso").iter().zip(["03-2", "04-2"]) {
        let realized = realizer
            .realize(&request.signals, 0.0, request.clock)
            .unwrap();
        let mut java = alone(same).keyframes.clone();
        java.retain(|line| !line.starts_with("torso"));
        assert_same(same, &realized.keyframes, &java);
        let ends = [&realized.keyframes[0], realized.keyframes.last().unwrap()];
        let (first, last) = alone(same).extent.unwrap();
        assert!((ends[0].offset - first).abs() < 1e-9, "{same}: {ends:?}");
        assert!((ends[1].offset - last).abs() < 1e-9, "{same}: {ends:?}");
    }
}

fn head(shape: &str) -> Signal {
    Signal {
        id: "h_0".to_string(),
        modality: Modality::Head,
        lexeme: shape.to_string(),
        start: Some(0.0),
        end: Some(10.0),
        ready: None,
        relax: None,
        expressive: Expressive {
            spc: 1.0,
            ..Expressive::intensity(1.0)
        },
        target: None,
        audio: None,
    }
}

/// A head library of `content` over the default one.
fn heads(file: &str, content: &str) -> Libraries {
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file);
    std::fs::write(&own, format!("<HeadGestures>{content}</HeadGestures>")).unwrap();
    let default: PathBuf = repo().join("bin/BehaviorRealizer/BehaviorLexicon/HeadGestures.xml");
    Libraries {
        heads: SpineLibrary::heads(&own, &default).unwrap(),
        ..camille().libraries
    }
}

/// The greatest sagittal tilt of a head alone in its request.
fn tilt(libraries: &Libraries, shape: &str) -> f64 {
    let realized = Realizer::new(0.0, libraries.clone()).realize(&[head(shape)], 0.0, 0.0);
    let tilts = realized
        .unwrap()
        .keyframes
        .into_iter()
        .map(|k| match k.part {
            Part::Head(pose) => pose.sagittal.value,
            other => panic!("{other:?}"),
        });
    tilts.fold(0.0, f64::max)
}

/// `HeadKeyframeGenerator.limit`, with its jump.
#[test]
fn limit_jumps_above_one() {
    let shape = |max: &str| {
        format!(
            r#"<head id="to {max}" lexeme="x"><KeyPoint><SagittalTilt direction="Forward" max="{max}"/></KeyPoint></head>"#
        )
    };
    let libraries = heads("limit.xml", &(shape("1.0") + &shape("1.01")));
    assert_eq!(tilt(&libraries, "to 1.0"), 1.0);
    assert_eq!(tilt(&libraries, "to 1.01"), 1.0 + 1.01 / 10.0);
}

/// The character's file first, then the default one, by id and by lexeme; in a file, the last of an id.
#[test]
fn own_heads_come_before_the_default_ones() {
    let libraries = heads(
        "own.xml",
        r#"<head id="nod_big" lexeme="x"/>
           <head id="NOD_big" lexeme="nod"><KeyPoint><SagittalTilt direction="Forward" min="0" max="0.75"/></KeyPoint></head>"#,
    );
    assert_eq!(tilt(&libraries, "Nod_Big"), 0.75);
    assert_eq!(tilt(&libraries, "head=nod_big"), 0.75);
    assert_eq!(tilt(&libraries, "Nod"), 0.75);
    assert_eq!(tilt(&libraries, "Toss_Big"), 0.4);
}

/// Neither the planner nor a recorded request has such heads: refused, not guessed.
#[test]
fn heads_without_both_times_are_refused() {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let open = Signal {
        end: None,
        ..head("NOD")
    };
    let backwards = Signal {
        start: Some(11.0),
        ..head("NOD")
    };
    for (signal, why) in [(open, "start and end"), (backwards, "before it starts")] {
        let error = realizer.realize(&[signal], 0.0, 0.0).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
}

/// A torso that sinks turns other joints (`collapse`): no lexicon names one, so nothing checks it.
#[test]
fn collapsing_torsos_are_refused() {
    let torso = Signal {
        modality: Modality::Torso,
        ..head("LeftVerticalCollapse")
    };
    let error = Realizer::new(0.0, camille().libraries)
        .realize(&[torso], 0.0, 0.0)
        .unwrap_err();
    assert!(error.contains("collapse"), "{error}");
}

/// The hands of a gesture in a gestuary of its own, `along` being its `rest=along`.
fn hands(file: &str, along: &str) -> Vec<(String, HandPose)> {
    let own = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file);
    let gesture = r#"<gesture category="own" id="wave"><phase><hand side="RIGHT">
        <wristOrientation global="true" x="1" y="0" z="0" w="0"/></hand></phase>
        <phase><hand side="RIGHT"><handShape value="fist"/></hand></phase></gesture>"#;
    std::fs::write(&own, format!("<gestuary>{gesture}{along}</gestuary>")).unwrap();
    let libraries = Libraries {
        gestuary: Gestuary::load(&own, &own).unwrap(),
        ..camille().libraries
    };
    let wave = Signal {
        modality: Modality::Gesture,
        start: None,
        end: None,
        ready: Some(3.0),
        relax: Some(9.0),
        ..head("own=wave")
    };
    let realized = Realizer::new(0.0, libraries).realize(&[wave], 0.0, 0.0);
    let hand = |k: Keyframe| match k.part {
        Part::Hand(pose) => (k.signal, pose),
        other => panic!("{other:?}"),
    };
    realized.unwrap().keyframes.into_iter().map(hand).collect()
}

/// What a pose does not say is as in the pose before, whether its wrist is the world's included.
#[test]
fn a_pose_keeps_what_it_does_not_say() {
    let hands = hands("wave.xml", "");
    let last = hands.iter().rfind(|h| h.0 == "h_0-stroke-right").unwrap();
    assert_eq!((last.1.shape.as_str(), last.1.global), ("fist", true));
    assert_eq!((last.1.wrist.x, last.1.wrist.w), (1.0, 0.0));
    let left = hands.iter().rfind(|h| h.0 == "h_0-stroke-left").unwrap();
    assert!(!left.1.global);
}

/// The hands rest in the last pose of `rest=along`, completed by, or without it, `Gestuary.defaultRestPose`.
#[test]
fn hands_rest_along_the_body_or_in_the_default_pose() {
    let rest = |file: &str, along: &str| {
        let hands = hands(file, along);
        [0, 1].map(|side| {
            assert!(hands[side].0.starts_with("h_0-start"));
            let hand = &hands[side].1;
            (hand.shape.clone(), hand.position.x, hand.openness)
        })
    };
    let default = ("relax".to_string(), 0.25, 0.0);
    assert_eq!(rest("none.xml", ""), [default.clone(), default.clone()]);
    let along = r#"<gesture category="rest" id="Along"><phase/><phase>
        <hand side="LEFT" openness="0.5"><handShape value="fist"/></hand></phase></gesture>"#;
    let own = ("fist".to_string(), 0.25, 0.5);
    assert_eq!(rest("along.xml", along), [own, default]);
}

/// What a cancel plays: both hands at rest three times, whatever played before.
#[test]
fn rest_keyframes_match_java() {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let mut keys = 0;
    for (i, request) in session("rest").iter().enumerate() {
        let realized = if request.name == "rest" {
            realizer.rest(request.clock)
        } else {
            let signals = &request.signals;
            realizer.realize(signals, 0.0, request.clock).unwrap()
        };
        keys += assert_same(
            &format!("{i} {}", request.name),
            &realized.keyframes,
            &request.keyframes,
        );
        assert!(near(realized.absolute_start, request.start));
        let end = request.start + request.extent.unwrap().1;
        // 04 goes on longer, but the rest pose ends it.
        assert!(near(realized.last_keyframe, end), "{i}: {realized:?}");
    }
    assert_eq!(keys, 6 + 8 + 6);
}

#[test]
fn the_rest_pose_replaces_what_plays() {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let rest = realizer.rest(10.0);
    assert_eq!((rest.mode, rest.now), (Mode::Replace(Reaction::None), 10.0));
    assert!(rest.audio.is_empty() && rest.unknown.is_empty());
    let after = realizer.compose(&[], Mode::Append, 0.0, 10.1).unwrap();
    assert_eq!(after.absolute_start, rest.last_keyframe);

    // Without `rest=along` there is nothing to play.
    let rest = Realizer::new(5.0, Libraries::default()).rest(10.0);
    assert!(rest.keyframes.is_empty(), "{rest:?}");
    assert_eq!((rest.absolute_start, rest.last_keyframe), (10.0, 5.0));
}

/// A torso starts from where the last one stayed. A `replace` without a torso brings it upright, so there the next one
/// starts; one with a torso begins with the pose it finds, as in Java.
#[test]
fn the_next_torso_starts_upright_after_a_replace_without_one() {
    let spines = session("spines");
    let signals = |name: &str| {
        let request = spines.iter().find(|r| r.name == name).unwrap();
        request.signals.clone()
    };
    let (bent, next) = (signals("torso-carried"), signals("torso-after"));
    let first = |realized: Realized| {
        let mut torsos = realized.keyframes.into_iter().filter_map(|k| match k.part {
            Part::Torso(pose) => Some(pose),
            _ => None,
        });
        torsos.next()
    };
    let after = |between: &dyn Fn(&mut Realizer)| {
        let mut realizer = Realizer::new(0.0, camille().libraries);
        realizer.realize(&bent, 0.0, 0.0).unwrap();
        between(&mut realizer);
        first(realizer.realize(&next, 0.0, 20.0).unwrap())
    };
    let upright = first(
        Realizer::new(0.0, camille().libraries)
            .realize(&next, 0.0, 20.0)
            .unwrap(),
    );
    let bent_still = after(&|_| {});
    assert_ne!(bent_still, upright);
    assert_eq!(after(&|r| drop(r.rest(10.0))), upright);
    let compose = |r: &mut Realizer, signals: &[Signal], mode| {
        first(r.compose(signals, mode, 0.0, 10.0).unwrap())
    };
    let replace = Mode::Replace(Reaction::None);
    let halt = Mode::Replace(Reaction::Halt);
    assert_eq!(after(&|r| drop(compose(r, &[], replace))), upright);
    assert_eq!(after(&|r| drop(compose(r, &[], halt))), upright);
    assert_eq!(after(&|r| drop(compose(r, &[], Mode::Append))), bent_still);

    let mut realizer = Realizer::new(0.0, camille().libraries);
    realizer.realize(&bent, 0.0, 0.0).unwrap();
    assert_eq!(compose(&mut realizer, &next, replace), bent_still);
}

/// Offset and units of each `AUKeyFrame`.
fn units_of(keyframes: &[Keyframe]) -> Vec<(f64, &ActionUnits)> {
    let of_the_face = keyframes.iter().filter(|k| k.class == "AUKeyFrame");
    of_the_face
        .map(|k| match &k.part {
            Part::Face(units) => (k.offset, &**units),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// The faces and eyes of the recorded requests, of every name in Camille's lexicon, and of made-up requests with
/// overlapping faces: the same keys, in the same order, with the same units.
#[test]
fn face_keyframes_match_java() {
    let mut compared = 0;
    for name in ["pass1", "pass2", "pass3", "whole", "names", "faces"] {
        let mut realizer = Realizer::new(0.0, camille().libraries);
        for request in face::session(name) {
            let at = format!("{name} {}", request.name);
            let realized = realizer
                .realize(&request.signals, 0.0, request.clock)
                .unwrap_or_else(|e| panic!("{at}: {e}"));
            assert_eq!(realized.absolute_start, request.start, "{at}");
            let rust = units_of(&realized.keyframes);
            assert_eq!(rust.len(), request.keys.len(), "{at}");
            for ((offset, units), (java_offset, java_units)) in rust.iter().zip(&request.keys) {
                assert!(
                    near(*offset, *java_offset),
                    "{at}: {offset}, Java {java_offset}"
                );
                assert_eq!(face::listed(units), *java_units, "{at}: at {offset}");
            }
            compared += rust.len();
        }
    }
    assert!(compared > 900, "{compared}");
}

fn face_or_gaze(modality: Modality, name: &str, end: f64) -> Signal {
    Signal {
        id: format!("{}_0", modality.name()),
        modality,
        end: Some(end),
        ..head(name)
    }
}

/// `faceexp=frown`, the boundary face, and `gaze=look_at` are in the lexicon but not in the face library: their keys
/// are there, without units, and what is said about them names them once.
#[test]
fn an_unknown_expression_is_named_and_the_face_stays_still() {
    let frown = face_or_gaze(Modality::Face, "faceexp=frown", 0.5);
    let gaze = face_or_gaze(Modality::Gaze, "gaze=look_at", 3.0);
    let signals = [frown.clone(), gaze, frown];
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let realized = realizer.realize(&signals, 0.0, 0.0).unwrap();
    assert_eq!(realized.unknown, ["faceexp=frown", "gaze=look_at"]);
    let keys = units_of(&realized.keyframes);
    let (eyes, face) = keys.split_last().unwrap();
    assert!(face.iter().all(|(_, units)| units.is_empty()), "{face:?}");
    assert_eq!((face[0].0, face.last().unwrap().0), (0.0, 0.48));
    assert_eq!(eyes.0, 3.0);
    let both_at_0 = (61..=64).flat_map(|unit| [(unit, 'r', 0), (unit, 'l', 0)]);
    assert_eq!(face::listed(eyes.1), both_at_0.collect::<Vec<_>>());

    let joy = face_or_gaze(Modality::Face, "faceexp=joy", 2.0);
    let known = realizer.realize(&[joy], 0.0, 10.0).unwrap();
    assert!(known.unknown.is_empty());
}

/// A known bug of Java's: Java takes the time in seconds for the strength of the eyes, and leaves them there.
#[test]
fn the_eyes_grow_with_the_time() {
    let gaze = face_or_gaze(Modality::Gaze, "gaze=look_down", 3.212);
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let realized = realizer.realize(&[gaze], 0.0, 0.0).unwrap();
    let keys = units_of(&realized.keyframes);
    let down = |side| {
        keys.iter()
            .map(|(_, units)| units.get(64, side).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(down(Side::Left), [0, 535, 1070, 1606]);
    assert_eq!(down(Side::Right), down(Side::Left));
    assert!(near(keys[3].0, 3.2), "on its frame: {}", keys[3].0);
}

/// `FaceSignal.checkTimming` throws: the face is not scheduled and has no key.
#[test]
fn a_face_that_ends_before_it_starts_is_left_out() {
    let mut joy = face_or_gaze(Modality::Face, "faceexp=joy", 0.5);
    joy.start = Some(1.0);
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let realized = realizer.realize(&[joy], 0.0, 0.0).unwrap();
    assert!(realized.keyframes.is_empty(), "{:?}", realized.keyframes);
}
