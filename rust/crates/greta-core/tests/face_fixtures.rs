//! The face and lip fixtures (`tests/fixtures/face/`) and their reader: everything is there and reads as its
//! record.py says, so that the tests of the face compare what they think they compare.

mod common;

use std::collections::BTreeSet;

use common::camille;
use common::face::{Request, session, stream};
use greta_core::mode::{Mode, Reaction};
use greta_core::realizer::Realizer;
use greta_core::signals::Modality;

/// The sessions whose requests are played one by one, and how many they have.
const ALONE: [(&str, usize); 8] = [
    ("pass1", 15),
    ("pass2", 15),
    ("pass3", 15),
    ("whole", 15),
    ("names", 128),
    ("faces", 11),
    ("phonemes", 21),
    ("tension", 21),
];

/// The FAPs of a lip frame: `viseme`, then the mouth.
const LIPS: [usize; 29] = [
    1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 16, 17, 41, 42, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60,
    61, 62, 63,
];

fn names(requests: &[Request]) -> Vec<&str> {
    requests.iter().map(|r| r.name.as_str()).collect()
}

#[test]
fn face_fixtures_are_complete() {
    for (name, count) in ALONE {
        let requests = session(name);
        assert_eq!(requests.len(), count, "{name}");
        for request in &requests {
            let at = format!("{name} {}", request.name);
            let first = (request.start * 25.0) as i32;
            // From the request's start to its last key, without a gap.
            let numbers = request.face.iter().map(|f| f.number);
            assert!(numbers.eq((first..).take(request.face.len())), "{at}");
            assert_eq!(request.face.is_empty(), request.keys.is_empty(), "{at}");
            assert_eq!(request.lips.len(), request.phonemes.len(), "{at}");
            for ((offset, sounds), frames) in request.phonemes.iter().zip(&request.lips) {
                assert!(sounds.len() >= 2 || name == "phonemes" || name == "tension");
                let first = ((offset + request.start) * 25.0) as i32;
                assert!(
                    frames
                        .iter()
                        .map(|f| f.number)
                        .eq((first..).take(frames.len()))
                );
                let (spoken, closing) = frames.split_at(frames.len() - 3);
                assert!(!spoken.is_empty(), "{at}");
                assert!(spoken.iter().all(|f| channels(f) == LIPS), "{at}");
                assert!(closing.iter().all(|f| channels(f) == [1]), "{at}");
            }
        }
    }
    for pass in ["1", "2", "3"] {
        let mut recorded = common::body::recorded_requests(pass);
        recorded.retain(|name| !name.starts_with("10-")); // a laugh: no audio
        assert_eq!(names(&session(&format!("pass{pass}"))), recorded);
    }
}

fn channels(frame: &greta_bus::frames::ParamFrame) -> Vec<usize> {
    assert_eq!(frame.values.len(), 69);
    (1..=69).filter(|c| frame.value(*c).is_some()).collect()
}

/// The names of Camille's lexicon that the face library does not have leave the face still; the others move it.
#[test]
fn a_third_of_the_names_have_no_entry() {
    let requests = session("names");
    let of = |modality: Modality| {
        requests
            .iter()
            .filter(move |r| r.signals.len() == 1 && r.signals[0].modality == modality)
    };
    assert_eq!(
        (of(Modality::Face).count(), of(Modality::Gaze).count()),
        (109, 19)
    );
    let still = |r: &&Request| r.keys.iter().all(|(_, units)| units.is_empty());
    assert_eq!(of(Modality::Face).filter(still).count(), 41 + 2);
    assert_eq!(of(Modality::Gaze).filter(still).count(), 1); // `faceexp=neutral`, an empty entry
    let forward = |r: &&Request| {
        r.keys
            .iter()
            .all(|(_, units)| units.len() == 4 && units.iter().all(|u| u.0 > 60 && u.2 == 0))
    };
    assert_eq!(of(Modality::Gaze).filter(forward).count(), 11);
}

#[test]
fn every_pair_of_sounds_is_there() {
    let mut pairs = BTreeSet::new();
    let mut sounds = BTreeSet::new();
    for request in session("phonemes") {
        for (_, phonemes) in &request.phonemes {
            sounds.extend(phonemes.iter().map(|p| p.0.clone()));
            pairs.extend(
                phonemes
                    .windows(2)
                    .map(|w| (w[0].0.clone(), w[1].0.clone())),
            );
        }
    }
    assert_eq!((sounds.len(), pairs.len()), (16, 256));
    for pass in ["pass1", "pass2", "pass3"] {
        for request in session(pass) {
            for (_, phonemes) in &request.phonemes {
                assert!(phonemes.iter().all(|p| sounds.contains(&p.0)), "{pass}");
            }
        }
    }
}

/// The signals read from the files are those Java computed from: the timing ends the face where Java does, which may be
/// the end of the request.
#[test]
fn keys_end_where_the_timing_says() {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let mut compared = 0;
    for name in ["names", "faces"] {
        for request in session(name) {
            let realized = realizer
                .realize(&request.signals, 0.0, request.clock)
                .unwrap_or_else(|e| panic!("{name} {}: {e}", request.name));
            let last = realized
                .keyframes
                .iter()
                .filter(|k| k.class == "AUKeyFrame")
                .map(|k| k.offset)
                .fold(f64::NEG_INFINITY, f64::max);
            let java = request.keys.last().unwrap().0;
            assert!(
                (last - java).abs() < 1e-9,
                "{name} {}: {last}, Java {java}",
                request.name
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 128 + 11);
}

/// Java's lip blender gave one frame per number; only what the port decided otherwise has no request.
#[test]
fn the_stream_has_no_gap() {
    let (requests, frames) = stream("stream");
    assert_eq!(
        names(&requests),
        [
            "07-2", "08-2", "15-2", "16-2", "10-2", "joy", "12-2", "03-2"
        ]
    );
    assert!(requests[4].signals.is_empty() && requests[4].keys.is_empty());
    let first = (requests[0].start * 25.0) as i32;
    assert!(
        frames
            .iter()
            .map(|(_, f)| f.number)
            .eq((first..).take(frames.len()))
    );
    let mut ids: Vec<Option<&str>> = frames.iter().map(|(id, _)| id.as_deref()).collect();
    ids.dedup();
    // After the lips of 16, which has no face, the face is still that of 15; the laugh gives nothing.
    assert_eq!(
        ids,
        [
            Some("07-2"),
            Some("08-2"),
            Some("15-2"),
            Some("16-2"),
            Some("15-2"),
            Some("joy"),
            Some("12-2"),
            Some("03-2"),
            None,
            Some("03-2"),
        ]
    );
}

/// Requests that do not blend with the one before. After the last one, the rest pose, the face goes on to neutral.
#[test]
fn modes_are_complete() {
    let (requests, frames) = stream("modes");
    let each: Vec<(&str, Mode)> = requests.iter().map(|r| (r.name.as_str(), r.mode)).collect();
    let replace = Mode::Replace(Reaction::None);
    assert_eq!(
        each,
        [
            ("14-2", Mode::Blend),
            ("02-2", replace),
            ("08-2", Mode::Blend),
            ("15-2", replace),
            ("07-2", Mode::Blend),
            ("03-2", Mode::Append),
            ("joy", Mode::Blend),
            ("surprise", replace),
            ("joy", Mode::Blend),
            ("rest", replace),
        ]
    );
    let rest = &requests[9];
    assert!(rest.signals.is_empty() && rest.keys.is_empty() && rest.phonemes.is_empty());
    let first = (requests[0].start * 25.0) as i32;
    let numbers = frames.iter().map(|(_, f)| f.number);
    assert!(numbers.eq((first..).take(frames.len())));
    assert!(stream("stream").0.iter().all(|r| r.mode == Mode::Blend));
}

/// A few values as they stand in the files.
#[test]
fn a_request_reads_as_written() {
    let requests = session("names");
    let (down, small) = (&requests[2], &requests[1]);
    assert_eq!((down.clock, down.start), (109.013, 109.013));
    assert_eq!(down.signals[0].lexeme, "gaze=look_down");
    assert_eq!(down.keys.len(), 4);
    assert_eq!(
        down.keys[0].1,
        [(43, 'r', 80), (43, 'l', 80), (64, 'r', 200), (64, 'l', 200)]
    );
    let expressive = &small.signals[0].expressive;
    assert_eq!((expressive.intensity, expressive.tmp), (0.6, 1.0));

    let second = session("pass2").remove(10);
    assert_eq!(second.name, "12-2");
    let speeches: Vec<_> = second
        .signals
        .iter()
        .filter(|s| s.modality == Modality::Speech)
        .map(|s| s.start)
        .collect();
    assert_eq!(speeches[1], Some(2.4259999999999997));
    assert_eq!(
        second.phonemes[0].1[0],
        ("pause".to_string(), 0.03749999999999999)
    );

    let (_, frames) = stream("stream");
    let frame = &frames[1].1;
    assert_eq!(frame.number, 2551);
    assert_eq!(
        [1, 3, 4, 5].map(|c| frame.value(c)),
        [None, Some(8), Some(-5), Some(-47)]
    );
}
