//! When the body's frames go out, and what a request does to those of another one in each mode, against what Greta's own
//! classes gave out (`tests/fixtures/body/`).

mod common;

use std::collections::BTreeMap;

use common::body::{Request, session};
use common::camille;
use greta_bus::frames::ParamFrame;
use greta_core::body::Body;
use greta_core::body::pose::Converter;
use greta_core::mode::{Mode, Reaction};
use greta_core::realizer::{Realized, Realizer};
use greta_core::signals::{Expressive, Modality, Signal};
use greta_core::speech::Spoken;

const REPLACE: Mode = Mode::Replace(Reaction::None);
const HALT: Mode = Mode::Replace(Reaction::Halt);
const OVERLAP: Mode = Mode::Replace(Reaction::Overlap);
/// The left elbow, which 04 holds at `RAISED`.
const ELBOW: usize = 38;
const RAISED: i32 = -155_962;
const NECK: std::ops::RangeInclusive<usize> = 51..=71;

fn body() -> Body {
    let character = camille();
    Body::new(Converter::new(character.body).unwrap(), character.holds)
}

fn realized(request: &Request, now: f64) -> Realized {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    realizer.realize(&request.signals, 0.0, now).unwrap()
}

/// `04-2` of `pass2`: a gesture, 26 frames.
fn gesture() -> Request {
    let requests = session("pass2").into_iter();
    requests.into_iter().find(|r| r.name == "04-2").unwrap()
}

fn numbers(frames: &[(String, ParamFrame)]) -> Vec<i32> {
    frames.iter().map(|(_, frame)| frame.number).collect()
}

/// Plays a session on one body, as Greta does: the frames due before each request go out first, and the gaze looks at
/// the neck. Everything given out, by request.
fn play(requests: &[Request]) -> Vec<Vec<ParamFrame>> {
    let mut body = body();
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let mut given: Vec<(String, ParamFrame)> = Vec::new();
    for (i, request) in requests.iter().enumerate() {
        given.extend(body.due(request.clock));
        let yaw = body.neck_yaw(request.clock);
        let realized = if request.name == "rest" {
            realizer.rest(request.clock)
        } else {
            let (signals, mode) = (&request.signals, request.mode);
            realizer.compose(signals, mode, yaw, request.clock).unwrap()
        };
        body.perform(&i.to_string(), &realized);
    }
    while let Some(due) = body.next_due() {
        given.extend(body.due(due + 0.001));
    }
    let sent = numbers(&given);
    assert!(sent.is_sorted_by(|a, b| a < b), "{sent:?}");
    let of = |i: usize| {
        let mine = given.iter().filter(|(id, _)| *id == i.to_string());
        mine.map(|(_, frame)| frame.clone()).collect()
    };
    (0..requests.len()).map(of).collect()
}

fn assert_java(name: &str) {
    let requests = session(name);
    for (request, ours) in requests.iter().zip(play(&requests)) {
        let at = format!("{name} {} at {}", request.name, request.clock);
        assert_eq!(request.every, 1, "{at}");
        let numbers = |frames: &[ParamFrame]| frames.iter().map(|f| f.number).collect::<Vec<_>>();
        assert_eq!(numbers(&ours), numbers(&request.frames), "{at}");
        for (ours, java) in ours.iter().zip(&request.frames) {
            for channel in 1..=java.values.len() {
                let same = match (ours.value(channel), java.value(channel)) {
                    (Some(ours), Some(java)) => (ours - java).abs() <= 1,
                    (ours, java) => ours == java,
                };
                assert!(
                    same,
                    "{at}, frame {}, channel {channel}: {:?}, Java {:?}",
                    java.number,
                    ours.value(channel),
                    java.value(channel)
                );
            }
        }
    }
}

#[test]
fn frames_leave_when_due() {
    let mut body = body();
    assert_eq!(body.next_due(), None);
    body.perform("r", &realized(&gesture(), 10.0));
    assert_eq!(body.next_due(), Some(10.0));
    assert!(numbers(&body.due(9.999)).is_empty());
    let first = body.due(10.0);
    assert_eq!((first[0].0.as_str(), numbers(&first)), ("r", vec![250]));
    assert_eq!(body.next_due(), Some(10.04));
    assert!(numbers(&body.due(10.039)).is_empty());
    assert_eq!(numbers(&body.due(10.041)), [251]);
}

/// The clock may have gone on by many frames, for example while a request was planned: all of them go out.
#[test]
fn late_frames_leave_in_order() {
    let mut body = body();
    body.perform("r", &realized(&gesture(), 10.0));
    assert_eq!(numbers(&body.due(10.21)), [250, 251, 252, 253, 254, 255]);
    let rest = numbers(&body.due(100.0));
    assert_eq!(rest.first(), Some(&256));
    assert!(rest.is_sorted_by(|a, b| a < b), "{rest:?}");
    assert_eq!(body.next_due(), None);
}

/// A request realized at 10.0 whose first number, 250, already went out for the one before.
#[test]
fn a_sent_number_is_never_sent_again() {
    let mut body = body();
    let realized = realized(&gesture(), 10.0);
    body.perform("first", &realized);
    assert_eq!(numbers(&body.due(10.0)), [250]);
    body.perform("second", &realized);
    let later = body.due(10.041);
    assert_eq!(later.len(), 1);
    assert_eq!((later[0].0.as_str(), later[0].1.number), ("second", 251));
}

#[test]
fn overlap_replaces_the_same_numbers() {
    assert_java("overlap-gestures");
}

/// A known bug of Java's: the second gaze sees the neck turned to the right, and its head starts 0.05 s earlier; so
/// does the third one's, with the neck at rest.
#[test]
fn overlap_gaze_loses_its_latency() {
    assert_java("overlap-gaze");
}

/// The neck counts the frames that are due, given out or not, and stays there while the frames set other channels.
#[test]
fn the_neck_is_where_its_last_frame_left_it() {
    let requests = session("overlap-gaze");
    let mut body = body();
    assert_eq!(body.neck_yaw(200.0), 0.0);
    body.perform("r", &realized(&requests[0], 102.013));
    assert_eq!(body.neck_yaw(102.0), 0.0);
    let before = body.neck_yaw(105.413);
    assert!(before < 0.0, "{before}");
    body.due(105.413);
    assert_eq!(body.neck_yaw(105.413), before);
    // The gesture's frames take the place of the gaze's.
    body.perform("s", &realized(&gesture(), 105.413));
    let arms = body.due(106.0);
    assert_eq!((arms.len(), arms[0].0.as_str()), (15, "s"));
    assert_eq!(body.neck_yaw(106.0), before);
}

fn realized_as(mode: Mode, signals: &[Signal], now: f64) -> Realized {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    realizer.compose(signals, mode, 0.0, now).unwrap()
}

/// What a cancel plays.
fn rest(now: f64) -> Realized {
    Realizer::new(0.0, camille().libraries).rest(now)
}

/// A sentence: its body has 2 frames, and moves nothing.
fn sentence() -> Signal {
    Signal {
        id: "s1".to_string(),
        modality: Modality::Speech,
        lexeme: String::new(),
        start: Some(0.0),
        end: Some(0.04),
        ready: None,
        relax: None,
        expressive: Expressive::intensity(1.0),
        target: None,
        audio: Some(Spoken {
            wav: vec![0; 1280],
            rate: 16_000,
            duration: 0.04,
            marks: Vec::new(),
            phonemes: Vec::new(),
        }),
    }
}

/// All that is left to give out, by number.
fn left(body: &mut Body) -> BTreeMap<i32, (String, ParamFrame)> {
    let left = body.due(100_000.0).into_iter();
    left.map(|(id, frame)| (frame.number, (id, frame)))
        .collect()
}

/// A channel in each frame that sets it.
fn values(frames: &BTreeMap<i32, (String, ParamFrame)>, channel: usize) -> Vec<i32> {
    let frames = frames.values();
    frames.filter_map(|(_, f)| f.value(channel)).collect()
}

/// The channels of the arms and legs, which HALT and OVERLAP hold.
fn is_limb(channel: usize) -> bool {
    (4..=47).contains(&channel) || (123..=180).contains(&channel)
}

fn same(ours: Option<i32>, java: Option<i32>) -> bool {
    match (ours, java) {
        (Some(ours), Some(java)) => (ours - java).abs() <= 1,
        (ours, java) => ours == java,
    }
}

#[test]
fn append_matches_java() {
    assert_java("append");
}

/// HALT and OVERLAP as Java, but that what the arms and legs held is let go of altogether, and that a head or a torso
/// the new request does not move goes back to 0.
fn assert_interrupts_as_java(name: &str) {
    let requests = session(name);
    let mut let_go = 0;
    for (i, (request, ours)) in requests.iter().zip(play(&requests)).enumerate() {
        let at = format!("{name} {i} {}", request.name);
        let numbers = |frames: &[ParamFrame]| frames.iter().map(|f| f.number).collect::<Vec<_>>();
        assert_eq!(numbers(&ours), numbers(&request.frames), "{at}");
        let interrupts = matches!(request.mode, Mode::Replace(_));
        let moves =
            |channel| (request.frames.iter()).any(|f: &ParamFrame| f.value(channel).is_some());
        for (nth, (ours, java)) in ours.iter().zip(&request.frames).enumerate() {
            for channel in 1..=295 {
                let (mine, theirs) = (ours.value(channel), java.value(channel));
                let at = format!("{at}, frame {}, channel {channel}", java.number);
                if same(mine, theirs) {
                    continue;
                }
                assert!(interrupts, "{at}: {mine:?}, Java {theirs:?}");
                if is_limb(channel) {
                    // The last of the 10 frames that let go.
                    let before = request.frames[nth - 1].value(channel);
                    assert_eq!((mine, theirs), (Some(0), None), "{at}");
                    assert!(before.is_some(), "{at}");
                    let_go += 1;
                } else {
                    assert!(!moves(channel) && nth < 10, "{at}: {mine:?}, {theirs:?}");
                }
            }
        }
    }
    assert!(let_go > 0, "{name}: no request ends in the air");
}

#[test]
fn halt_matches_java() {
    assert_interrupts_as_java("halt");
}

#[test]
fn overlap_matches_java() {
    assert_interrupts_as_java("overlap");
}

/// The frames a request gives when it plays alone.
fn alone(request: &Request) -> BTreeMap<i32, ParamFrame> {
    let mut body = body();
    let clock = request.clock;
    let realized = match request.name.as_str() {
        "rest" => rest(clock),
        _ => realized(request, clock),
    };
    body.perform("alone", &realized);
    let left = left(&mut body).into_iter();
    left.map(|(number, (_, frame))| (number, frame)).collect()
}

/// Java mixes the first 9 new frames with the old ones of the same number, where it counts 0 for a channel that one of
/// them does not set; and leaves the 10th as it is. In these sessions the first one is never seen, since the old one is
/// out; here it is held back, for the fade to begin with it.
#[test]
fn replace_matches_java() {
    let mut compared = 0;
    for name in ["replace", "rest"] {
        let requests = session(name);
        for pair in requests.windows(2).filter(|pair| pair[1].mode == REPLACE) {
            let (old, new) = (&pair[0], &pair[1]);
            let (old_alone, new_alone) = (alone(old), alone(new));
            let first = *new_alone.keys().next().unwrap();
            let mut body = body();
            body.perform("old", &realized(old, old.clock));
            let sent = body.due(new.clock - 0.04);
            assert_eq!(sent.last().unwrap().1.number, first - 1);
            let realized = match new.name.as_str() {
                "rest" => rest(new.clock),
                _ => realized_as(REPLACE, &new.signals, new.clock),
            };
            body.perform("new", &realized);
            let ours = left(&mut body);
            assert!(ours.values().all(|(id, _)| id == "new"));
            assert_eq!(ours.keys().next(), Some(&first));
            assert_eq!(ours.keys().last(), Some(&new.frames.last().unwrap().number));
            for java in &new.frames {
                let ours = &ours[&java.number].1;
                for channel in 1..=295 {
                    let (mine, theirs) = (ours.value(channel), java.value(channel));
                    let sets = |frames: &BTreeMap<i32, ParamFrame>| {
                        let frame = frames.get(&java.number);
                        frame.is_some_and(|f| f.value(channel).is_some())
                    };
                    let after = java.number > first + 9;
                    if after || (sets(&old_alone) && sets(&new_alone)) {
                        let at = format!("{name} {} {}, channel {channel}", new.name, java.number);
                        assert!(same(mine, theirs), "{at}: {mine:?}, Java {theirs:?}");
                        compared += usize::from(theirs.is_some() && !after);
                    }
                }
            }
        }
    }
    assert!(compared > 1000, "{compared}");
}

/// 04 cancelled while the elbow is up.
#[test]
fn a_fade_is_ten_equal_steps() {
    // Whether the frame of the moment is out already, as at 11.0, or not, as at 11.03.
    for (cancelled, first) in [(11.0, 276), (11.03, 276)] {
        let mut body = body();
        body.perform("r", &realized(&gesture(), 10.0));
        assert_eq!(body.due(cancelled).last().unwrap().1.number, 275);
        body.perform("cancel-r", &rest(cancelled));
        let frames = left(&mut body);
        assert_eq!(frames.keys().next(), Some(&first), "{cancelled}");
        assert!(frames.values().all(|(id, _)| id == "cancel-r"));
        let elbow = values(&frames, ELBOW);
        let mut before = RAISED;
        for value in &elbow[..10] {
            assert!((value - before - 15_596).abs() <= 1, "{elbow:?}");
            before = *value;
        }
        assert!(elbow[9..].iter().all(|value| *value == 0), "{elbow:?}");
    }
}

/// 07 cancelled while it looks to the side: Java leaves the neck there.
#[test]
fn a_turned_head_comes_back() {
    let gaze = &session("overlap-gaze")[0];
    let mut body = body();
    body.perform("r", &realized(gaze, 10.0));
    body.due(11.2);
    let turned = body.neck_yaw(11.2);
    assert!(turned.abs() > 1.0, "{turned}");
    body.perform("cancel-r", &rest(11.2));
    let frames = body.due(11.2 + 0.4);
    assert_eq!(frames.len(), 10);
    for channel in NECK {
        assert_eq!(frames[9].1.value(channel), Some(0), "{channel}");
    }
    assert_eq!(body.neck_yaw(11.6), 0.0);
}

/// Java's fade is as long as the request, and stops half way when it has 2 frames.
#[test]
fn a_short_request_fades_for_ten_frames() {
    let empty = Realized {
        keyframes: Vec::new(),
        ..realized_as(REPLACE, &[], 11.0)
    };
    for replace in [realized_as(REPLACE, &[sentence()], 11.0), empty] {
        let mut body = body();
        body.perform("r", &realized(&gesture(), 10.0));
        body.due(11.0);
        body.perform("s", &replace);
        let frames = left(&mut body);
        assert_eq!(
            frames.keys().copied().collect::<Vec<_>>(),
            (276..=285).collect::<Vec<_>>()
        );
        let last = &frames[&285].1;
        let limbs = (1..=295).filter(|c| is_limb(*c));
        let set: Vec<i32> = limbs.filter_map(|c| last.value(c)).collect();
        assert!(set.len() > 60 && set.iter().all(|value| *value == 0));
    }
}

#[test]
fn a_fade_starts_from_the_fade_before() {
    let play = |cancels: &[f64]| {
        let mut body = body();
        body.perform("r", &realized(&gesture(), 10.0));
        let mut given = body.due(11.0);
        for (i, cancel) in cancels.iter().enumerate() {
            given.extend(body.due(*cancel));
            body.perform(&format!("cancel-{i}"), &rest(*cancel));
        }
        given.extend(body.due(100.0));
        given
    };
    let step = |frames: &[(String, ParamFrame)], channel: usize| {
        let set: Vec<i32> = frames
            .iter()
            .filter(|(_, f)| f.number >= 275)
            .filter_map(|(_, f)| f.value(channel))
            .collect();
        let steps = set.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        (steps.max().unwrap_or(0), set.last().copied())
    };
    let (once, twice) = (play(&[11.0]), play(&[11.0, 11.1]));
    for channel in 1..=295 {
        let (once, twice) = (step(&once, channel), step(&twice, channel));
        assert!(twice.0 <= once.0 + 1, "{channel}: {twice:?}, once {once:?}");
        assert_eq!(twice.1, once.1, "{channel}");
    }
}

/// The arms at rest are not at 0.
#[test]
fn arms_at_rest_stay() {
    let mut body = body();
    body.perform("r", &realized(&gesture(), 10.0));
    body.due(100.0);
    body.perform("s", &realized_as(REPLACE, &[sentence()], 100.0));
    for (number, (_, frame)) in left(&mut body) {
        let moved = (1..=295).find(|c| is_limb(*c) && frame.value(*c).is_some());
        assert_eq!(moved, None, "frame {number}");
    }
}

/// A request without arms, a moment after a cancel, does not leave the arms and the head where the fade was.
#[test]
fn the_next_request_does_not_stop_a_fade() {
    let mut body = body();
    body.perform("r", &realized(&gesture(), 10.0));
    body.due(11.0);
    body.perform("cancel-r", &rest(11.0));
    body.due(11.1);
    // 07 moves only the head and the torso.
    body.perform("next", &realized(&session("overlap-gaze")[0], 11.1));
    let frames = left(&mut body);
    assert!(frames.values().all(|(id, _)| id == "next"));
    let elbow = values(&frames, ELBOW);
    assert_eq!(elbow.last(), Some(&0), "{elbow:?}");
    assert!(elbow.is_sorted(), "{elbow:?}");
}

/// Java throws, and the request is gone.
#[test]
fn halt_over_nothing_is_a_replace() {
    let signals = gesture().signals;
    let play = |mode, before: Option<f64>, signals: &[Signal]| {
        let mut body = body();
        if let Some(before) = before {
            body.perform("r", &realized(&gesture(), before));
        }
        body.due(20.0);
        body.perform("s", &realized_as(mode, signals, 20.0));
        left(&mut body)
    };
    for mode in [HALT, OVERLAP] {
        // Nothing before; or something that is over.
        for before in [None, Some(5.0)] {
            let halted = play(mode, before, &signals);
            assert_eq!(halted, play(REPLACE, before, &signals));
            assert!(halted.len() > 80);
        }
        // Something, but no second new frame.
        let halted = play(mode, Some(19.0), &[]);
        assert_eq!(halted, play(REPLACE, Some(19.0), &[]));
        assert_eq!(values(&halted, ELBOW).last(), Some(&0));
    }
}

/// In Java an OVERLAP leaves nothing to hold for the HALTs after it.
#[test]
fn halt_holds_after_an_overlap() {
    let mut body = body();
    let mut held = |mode, at: f64| {
        body.perform("r", &realized(&gesture(), at));
        body.due(at + 1.0);
        body.perform("s", &realized_as(mode, &[sentence()], at + 1.0));
        let elbow = values(&left(&mut body), ELBOW);
        elbow.iter().filter(|value| **value == RAISED).count()
    };
    assert_eq!(held(HALT, 10.0), 25);
    assert_eq!(held(OVERLAP, 1100.0), 0);
    assert_eq!(held(HALT, 1200.0), 25);
}
