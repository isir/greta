//! The body fixtures (`tests/fixtures/body/`) and their reader: everything is there and reads as its record.py says, so
//! that the tests of the body path compare what they think they compare.

mod common;

use common::body::{Request, recorded_requests, session};
use common::camille;
use greta_core::mode::{Mode, Reaction};
use greta_core::realizer::Realizer;
use greta_core::signals::Modality;

const ALONE: [&str; 11] = [
    "pass1",
    "pass2",
    "pass3",
    "half",
    "sweep",
    "squeezed",
    "gazes",
    "spines",
    "chained",
    "unknown-head",
    "overlap-gestures",
];

fn names(requests: &[Request]) -> Vec<String> {
    requests.iter().map(|r| r.name.clone()).collect()
}

#[test]
fn body_fixtures_are_complete() {
    for (name, pass) in [
        ("pass1", "1"),
        ("pass2", "2"),
        ("pass3", "3"),
        ("half", "2"),
    ] {
        let recorded = recorded_requests(pass);
        assert_eq!(recorded.len(), 16);
        assert_eq!(names(&session(name)), recorded, "{name}");
    }
    assert_eq!(session("sweep").len(), 173);
    assert_eq!(session("squeezed").len(), 7);
    assert_eq!(session("gazes").len(), 6);
    assert_eq!(session("spines").len(), 10);
    assert_eq!(names(&session("unknown-head")), ["unknown-head"]);
    assert_eq!(names(&session("unknown-torso")), ["unknown-torso", "04-2"]);
    assert_eq!(names(&session("two-gestures")), ["two-gestures"]);
    assert_eq!(session("chained").len(), 65);
    assert_eq!(names(&session("overlap-gestures")), ["04-2", "05-2"]);
    assert_eq!(names(&session("overlap-gaze")), ["07-2", "07-2", "15-2"]);

    for name in ALONE
        .iter()
        .chain(&["unknown-torso", "two-gestures", "overlap-gaze"])
    {
        for request in session(name) {
            let at = format!("{name} {}", request.name);
            // The laugh of 10 leaves no BML; Java threw for both requests of `unknown-torso`.
            let empty = request.name.starts_with("10-") || *name == "unknown-torso";
            assert_eq!(request.throws, *name == "unknown-torso", "{at}");
            assert_eq!(
                request.signals.is_empty(),
                request.name.starts_with("10-"),
                "{at}"
            );
            assert_eq!(request.extent.is_none(), empty, "{at}");
            // Nor has a request that lasts no time any frame.
            let no_frame = empty || request.name == "no-time";
            assert_eq!(request.frame_count == 0, no_frame, "{at}");
            let every = if ["sweep", "spines", "chained"].contains(name) {
                5
            } else {
                1
            };
            assert_eq!(request.every, every, "{at}");
            assert_eq!(
                request.frames.len(),
                request.frame_count.div_ceil(request.every),
                "{at}"
            );
            assert!(request.frames.iter().all(|f| f.values.len() == 295), "{at}");
            assert!(
                request.frames.windows(2).all(|w| w[0].number < w[1].number),
                "{at}"
            );
            // A request without a body signal has frames too, with nothing set.
            assert_eq!(
                request
                    .frames
                    .iter()
                    .any(|f| f.values.iter().any(Option::is_some)),
                !request.keyframes.is_empty() && !no_frame,
                "{at}"
            );
        }
    }
}

/// How the requests of the sessions of modes join the one before.
#[test]
fn modes_are_complete() {
    const REPLACE: Mode = Mode::Replace(Reaction::None);
    const HALT: Mode = Mode::Replace(Reaction::Halt);
    const OVERLAP: Mode = Mode::Replace(Reaction::Overlap);
    let blend = Mode::Blend;
    for (name, wanted) in [
        ("rest", vec![blend, blend, REPLACE]),
        ("append", vec![blend, Mode::Append, Mode::Append]),
        ("replace", [blend, REPLACE].repeat(3)),
        ("halt", [blend, HALT].repeat(3)),
        ("overlap", [blend, OVERLAP].repeat(2)),
    ] {
        let requests = session(name);
        let modes: Vec<Mode> = requests.iter().map(|r| r.mode).collect();
        assert_eq!(modes, wanted, "{name}");
        for request in &requests {
            let at = format!("{name} {}", request.name);
            assert_eq!(request.frame_count, request.frames.len(), "{at}");
            assert!(request.frame_count > 0 && !request.throws, "{at}");
            let rest = request.name == "rest";
            assert_eq!(request.signals.is_empty(), rest, "{at}");
        }
    }
    assert!(session("pass2").iter().all(|r| r.mode == blend));
}

/// What a cancel plays, as it was seen on the bus of a running Greta (2026-12-22): both arms and the hands, nothing
/// else, for 0.8 s.
#[test]
fn the_rest_pose_is_the_one_seen_on_the_bus() {
    let rest = session("rest").remove(0);
    let (first, last) = rest.extent.unwrap();
    assert!(
        first == 0.0 && (last - 0.8).abs() < 0.01,
        "{first} … {last}"
    );
    assert_eq!(rest.frames.len(), 21);
    assert!(rest.frames[0].values.iter().all(Option::is_none));
    for frame in &rest.frames[1..] {
        let set: Vec<usize> = (1..=295).filter(|c| frame.value(*c).is_some()).collect();
        assert_eq!((set.len(), set[0], set[68]), (69, 32, 180));
        for (channel, seen) in [(32, -18136), (38, 0), (46, 66000), (47, -84799)] {
            let value = frame.value(channel).unwrap();
            assert!((value - seen).abs() <= 1, "channel {channel}: {value}");
        }
    }
}

/// HALT holds the pose for 1 s, lets it sink in 10 frames, holds it for 1 s and fades in 10 frames, however short the
/// request is; OVERLAP leaves out the first second. The first frame of the request is dropped.
#[test]
fn a_halt_lasts_seventy_frames_at_least() {
    for (name, frames) in [("halt", 70), ("overlap", 45)] {
        let brief = session(name).remove(3);
        assert_eq!(
            (brief.name.as_str(), brief.frame_count),
            ("brief", frames),
            "{name}"
        );
        let first = (brief.start * 25.0) as i32 + 1;
        let numbers = brief.frames.iter().map(|f| f.number);
        assert!(numbers.eq(first..first + frames as i32), "{name}");
    }
}

/// The signals read from the BML are those Java computed from: the realizer's timing gives the first and the last
/// keyframe that Java's realizer had. Not for the gazes that lose their latency.
#[test]
fn signals_have_the_extent_of_java() {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let mut compared = 0;
    for name in ALONE {
        for request in session(name) {
            let Some((first, last)) = request.extent else {
                continue;
            };
            let offsets: Vec<f64> = realizer
                .realize(&request.signals, 0.0, request.clock)
                .unwrap_or_else(|e| panic!("{name} {}: {e}", request.name))
                .keyframes
                .iter()
                .map(|k| k.offset)
                .collect();
            let earliest = offsets.iter().copied().fold(f64::INFINITY, f64::min);
            let latest = offsets.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            // Java moves a request whose first keyframe is before 0.
            let shift = f64::min(earliest, 0.0);
            assert!(
                (earliest - shift - first).abs() < 1e-6 && (latest - shift - last).abs() < 1e-6,
                "{name} {}: {earliest} … {latest}, Java {first} … {last}",
                request.name
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 4 * 15 + 173 + 7 + 6 + 10 + 65 + 1 + 2);
}

/// A few values as they stand in the files.
#[test]
fn a_request_reads_as_written() {
    let requests = session("overlap-gestures");
    let second = &requests[1];
    assert_eq!((second.clock, second.start), (103.013, 103.013));
    assert_eq!(second.frame_count, 83);
    let frame = &second.frames[0];
    assert_eq!(frame.number, 2576);
    assert_eq!(
        [31, 32, 33].map(|c| frame.value(c)),
        [None, Some(-18136), Some(-85937)]
    );
    let speech = second.signals.iter().find(|s| s.id == "s1").unwrap();
    assert_eq!(
        (speech.modality, speech.audio.is_none()),
        (Modality::Speech, true)
    );
    let gesture = second
        .signals
        .iter()
        .find(|s| s.modality == Modality::Gesture)
        .unwrap();
    assert_eq!((gesture.ready, gesture.relax), (Some(0.05), Some(2.776)));
    assert!(second.keyframes[0].starts_with("hand\t0.0\ti1_0-start-left\tleft\tRELAX\t0.37\t"));
}
