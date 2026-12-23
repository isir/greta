//! The face frame by frame: the whole chain against Java's (`stream` of `tests/fixtures/face/`), and what it does
//! between requests and when it is called late.

mod common;

use common::camille;
use common::face::{Request, session, stream};
use greta_bus::frames::ParamFrame;
use greta_core::face::units::Fap;
use greta_core::face::{Face, blend};
use greta_core::mode::{Mode, Reaction};
use greta_core::realizer::{Realized, Realizer};
use greta_core::signals::{Expressive, Modality, Signal};

type Frames = Vec<(String, ParamFrame)>;

const REPLACE: Mode = Mode::Replace(Reaction::None);

fn face() -> Face {
    let camille = camille();
    Face::new(camille.units, camille.lips)
}

fn realizer() -> Realizer {
    Realizer::new(0.0, camille().libraries)
}

/// Asks for the frames 13 ms into each frame from the first to the last number.
fn play(face: &mut Face, numbers: impl IntoIterator<Item = i32>) -> Frames {
    let times = numbers.into_iter().map(|n| f64::from(n) * 0.04 + 0.013);
    times.flat_map(|time| face.due(time)).collect()
}

fn numbers(frames: &Frames) -> Vec<i32> {
    frames.iter().map(|(_, frame)| frame.number).collect()
}

fn recorded(name: &str) -> Request {
    let request = session("pass1").into_iter().find(|r| r.name == name);
    request.unwrap()
}

/// A request of `pass1`, performed at its time; and that time's number.
fn performed(face: &mut Face, name: &str) -> i32 {
    let request = recorded(name);
    face.perform(name, &request.realized(&mut realizer()));
    (request.start * 25.0) as i32
}

fn laugh() -> Realized {
    let laugh = Signal {
        id: "l1".into(),
        modality: Modality::Laugh,
        lexeme: String::new(),
        start: Some(0.0),
        ready: None,
        relax: None,
        end: Some(3.0),
        expressive: Expressive::intensity(0.8),
        target: None,
        audio: None,
    };
    realizer().realize(&[laugh], 0.0, 1.0).unwrap()
}

/// Eight requests one after the other and over each other, in the order of Java's classes when they were recorded: the
/// first request before the frame of its start, each other one after it.
#[test]
fn the_stream_is_javas() {
    assert_stream("stream", 15_000);
}

/// With requests that replace the one before, or come after it, and what a cancel plays; none that goes to neutral has
/// lips that Java would let go on. The frames on the way there are the new request's here, in Java nobody's.
#[test]
fn modes_match_java() {
    assert_stream("modes", 16_000);
}

fn assert_stream(name: &str, least: usize) {
    let (requests, java) = stream(name);
    let (mut face, mut realizer) = (face(), realizer());
    let mut rust = Frames::new();
    let mut next = (requests[0].clock * 25.0) as i32;
    for (i, request) in requests.iter().enumerate() {
        let now = (request.clock * 25.0) as i32;
        if i > 0 {
            rust.extend(play(&mut face, next..=now));
            next = now + 1;
        }
        face.perform(&request.name, &request.realized(&mut realizer));
    }
    let last = java.last().unwrap().1.number;
    rust.extend(play(&mut face, next..=last));

    assert_eq!(rust.len(), java.len());
    let (mut values, mut off) = (0, 0);
    let mut previous = &rust[0].0;
    for ((id, frame), (java_id, java)) in rust.iter().zip(&java) {
        let at = format!("frame {} of {id}", java.number);
        assert_eq!(frame.number, java.number);
        // Between the faces of two requests Java makes an id up; here it stays the one before.
        let expected = match java_id {
            Some(java_id) => java_id,
            None if name == "stream" => previous,
            None => id,
        };
        assert_eq!(id, expected, "{at}");
        previous = id;
        for (fap, pair) in (1..).zip(frame.values.iter().zip(&java.values)) {
            match pair {
                (None, None) => {}
                (Some(ours), Some(theirs)) if ours.abs_diff(*theirs) <= 1 => {
                    values += 1;
                    off += usize::from(ours != theirs);
                }
                pair => panic!("{at}, FAP {fap}: {pair:?}"),
            }
        }
    }
    println!("{off} of {values} values 1 unit off");
    assert!(values > least && off * 100 <= values, "{off} of {values}");
}

#[test]
fn nothing_goes_out_before_the_first_request() {
    let mut face = face();
    assert_eq!(face.next_due(), None);
    assert!(face.due(1000.0).is_empty());
    let first = performed(&mut face, "08-1");
    assert_eq!(face.next_due(), Some(f64::from(first) / 25.0));
    assert!(play(&mut face, [first - 1]).is_empty());
    assert_eq!(numbers(&play(&mut face, [first])), [first]);
}

#[test]
fn the_last_frame_is_held_between_requests() {
    let mut face = face();
    let first = performed(&mut face, "08-1");
    let end = first + 250;
    let frames = play(&mut face, first..=end + 250);
    assert_eq!(numbers(&frames), Vec::from_iter(first..=end + 250));
    let (id, held) = &frames[250];
    assert_eq!(id, "08-1");
    for (id, frame) in &frames[250..] {
        assert_eq!((id.as_str(), &frame.values), ("08-1", &held.values));
    }
    assert_eq!(face.next_due(), Some(f64::from(end + 251) / 25.0));
}

#[test]
fn a_laugh_changes_nothing() {
    let mut face = face();
    face.perform("laugh", &laugh());
    assert_eq!(face.next_due(), None);

    let first = performed(&mut face, "08-1");
    let before = play(&mut face, first..=first + 250).pop().unwrap();
    face.perform("laugh", &laugh());
    let after = play(&mut face, [first + 251]).pop().unwrap();
    assert_eq!((after.0, after.1.values), (before.0, before.1.values));
}

#[test]
fn late_frames_leave_in_order() {
    let in_time = {
        let mut face = face();
        let first = performed(&mut face, "08-1");
        play(&mut face, first..=first + 60)
    };
    let mut late = face();
    let first = performed(&mut late, "08-1");
    let mut frames = play(&mut late, first..=first + 20);
    // 0.9 s without a call, then all that was due since.
    let caught_up = play(&mut late, [first + 43]);
    assert_eq!(numbers(&caught_up), Vec::from_iter(first + 21..=first + 43));
    frames.extend(caught_up);
    frames.extend(play(&mut late, first + 44..=first + 60));
    assert_eq!(frames, in_time);
}

/// The one frame shows the face as it would be by then, not as it was when the calls stopped.
#[test]
fn after_more_than_a_second_the_stream_starts_again_at_the_clock() {
    let mut face = face();
    let first = performed(&mut face, "08-1");
    play(&mut face, first..=first + 20);
    let hour = 3600 * 25;
    let mut frames = play(&mut face, [first + hour]);
    assert_eq!(numbers(&frames), [first + hour]);
    assert_eq!(face.next_due(), Some(f64::from(first + hour + 1) / 25.0));

    let mut in_time = self::face();
    performed(&mut in_time, "08-1");
    let held = play(&mut in_time, first..=first + 250).pop().unwrap();
    let (id, frame) = frames.pop().unwrap();
    assert_eq!((id, frame.values), (held.0, held.1.values));

    // In the middle of the request.
    let mut face = self::face();
    performed(&mut face, "08-1");
    play(&mut face, first..=first + 5);
    let mut in_time = self::face();
    performed(&mut in_time, "08-1");
    let there = play(&mut in_time, first..=first + 50).pop();
    assert_eq!(play(&mut face, [first + 50]).pop(), there);
}

#[test]
fn without_lips_the_face_is_sent_as_it_is() {
    let request = session("names").into_iter().find(|r| r.keys.len() > 1);
    let request = request.unwrap();
    let mut face = face();
    face.perform(&request.name, &request.realized(&mut realizer()));
    let first = (request.start * 25.0) as i32;
    let frames = play(&mut face, first..first + 30);
    assert_eq!(frames.len(), 30);
    assert!(
        request.face[20]
            .values
            .iter()
            .flatten()
            .any(|value| *value != 0)
    );
    // Each frame shows the face 4 frames ahead.
    for (i, (_, frame)) in frames.iter().enumerate() {
        let ahead = &request.face[(i + 4).min(request.face.len() - 1)];
        assert_eq!(frame.values, ahead.values, "frame {i}");
    }
}

#[test]
fn the_mouth_is_halved_while_she_speaks() {
    let (mut face, mut lips): (Fap, Fap) = ([None; 70], [None; 70]);
    (face[5], face[12], face[31], face[4]) = (Some(-7), Some(200), Some(80), Some(9));
    lips[1] = Some(500);
    let blended = blend(&face, &lips);
    assert_eq!((blended[5], blended[4]), (Some(-3), Some(4)));
    assert_eq!(blended[12], Some(100));
    assert_eq!(blended[31], Some(80), "the brows are the face's");
    assert_eq!(blended[1], None, "how much the lips count is not shown");
    // Of the lips, all that they move is set, even where neither has a value.
    assert_eq!(blended.iter().flatten().count(), 28 + 1);
    lips[12] = Some(50);
    lips[1] = Some(1000);
    assert_eq!(blend(&face, &lips)[12], Some(50));
}

/// The FAPs that the lips have a part in.
const LIPS: [usize; 28] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 16, 17, 41, 42, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60,
    61, 62, 63,
];

/// The clock 13 ms into a frame.
fn clock(number: i32) -> f64 {
    f64::from(number) * 0.04 + 0.013
}

fn cancel(face: &mut Face, number: i32) {
    face.perform("cancel", &realizer().rest(clock(number)));
}

/// What a client shows after each frame: a FAP that a frame does not set stays.
fn shown(frames: &Frames) -> Vec<Vec<i32>> {
    let mut stands = vec![0; 69];
    let mut shown = Vec::new();
    for (_, frame) in frames {
        for (value, new) in stands.iter_mut().zip(&frame.values) {
            *value = new.unwrap_or(*value);
        }
        shown.push(stands.clone());
    }
    shown
}

/// What it shows of the lips, and of FAP 1, how much they count.
fn mouth(shown: &[i32]) -> Vec<i32> {
    let faps = std::iter::once(&1).chain(&LIPS);
    faps.map(|fap| shown[fap - 1]).collect()
}

fn is_neutral(values: &[i32]) -> bool {
    values.iter().all(|value| *value == 0)
}

#[test]
fn a_cancel_brings_the_face_to_neutral() {
    let mut face = face();
    let first = performed(&mut face, "08-1");
    let at = first + 25;
    let mut frames = play(&mut face, first..=at);
    cancel(&mut face, at);
    frames.extend(play(&mut face, at + 1..=at + 35));
    let shown = &shown(&frames)[25..];
    assert_eq!(shown.len(), 36);
    for (i, shown) in shown.iter().enumerate().skip(10) {
        assert!(is_neutral(shown), "frame {i}: {shown:?}");
    }
    assert!(frames[26..].iter().filter(|(id, _)| id == "cancel").count() >= 33);
    // The part of the lips takes longer.
    let faps = (1..=69).filter(|fap| *fap != 1 && !LIPS.contains(fap));
    let mut moved = 0;
    for fap in faps.filter(|fap| shown[0][fap - 1].abs() > 10) {
        let values: Vec<i32> = shown[..=6].iter().map(|s| s[fap - 1]).collect();
        assert!(values[4] != 0 && values[6] == 0, "FAP {fap}: {values:?}");
        let towards = values[1..].windows(2);
        assert!(
            towards.into_iter().all(|v| v[1].abs() <= v[0].abs()),
            "FAP {fap}: {values:?}"
        );
        moved += 1;
    }
    assert!(moved > 3, "{moved}");
}

/// Every request, cancelled at any moment. What the face no longer sets by itself by then stays, with or without a
/// cancel (a known bug of Java's): the eyes of 07 once they have looked down.
#[test]
fn a_cancel_leaves_nothing() {
    for request in session("pass1") {
        for after in [1, 7, 20, 45, 80, 120, 170] {
            let mut face = face();
            let first = performed(&mut face, &request.name);
            let at = first + after;
            let before = play(&mut face, first..=at);
            cancel(&mut face, at);
            let frames = play(&mut face, at + 1..=at + 60);
            let ended = before.last().is_some_and(|(_, frame)| frame.number < at);
            let at = format!("{} after {after}", request.name);
            let Some((_, moving)) = frames.first() else {
                // A sentence without a face, over by then.
                assert!(ended, "{at}");
                continue;
            };
            for (i, (_, frame)) in frames.iter().enumerate().skip(9) {
                let set = frame.values.iter().flatten();
                assert!(set.into_iter().all(|v| *v == 0), "{at}, {i}: {frame:?}");
            }
            let shown = shown(&frames).pop().unwrap();
            for fap in (1..=69).filter(|fap| moving.value(*fap).is_some()) {
                assert_eq!(shown[fap - 1], 0, "{at}, FAP {fap}");
            }
        }
    }
}

/// Java's lips go on to the end of the sentence.
#[test]
fn a_cancel_closes_the_mouth() {
    let mut face = face();
    let first = performed(&mut face, "11-1");
    let at = first + 50;
    let mut frames = play(&mut face, first..=at);
    let mut left_alone = face.clone();
    cancel(&mut face, at);
    frames.extend(play(&mut face, at + 1..=first + 300));
    let shown = shown(&frames);
    assert!(!is_neutral(&mouth(&shown[50])));
    // The lips of two frames were handed over already; the face goes to neutral from the second on.
    let next = play(&mut left_alone, at + 1..=at + 2);
    assert_eq!(frames[51], next[0]);
    assert_eq!(frames[52].0, "11-1");
    assert_eq!(frames[53].0, "cancel");
    for (i, shown) in shown.iter().enumerate().skip(50 + 7) {
        assert!(is_neutral(&mouth(shown)), "frame {i}: {shown:?}");
    }
}

/// 02, a sentence without a face: after the two frames handed over, 4/5 of the lips to come, then 3/5, … and 0.
#[test]
fn the_mouth_closes_in_five_steps() {
    let mut face = face();
    let first = performed(&mut face, "02-1");
    let at = first + 25;
    play(&mut face, first..=at);
    let mut left_alone = face.clone();
    cancel(&mut face, at);
    let next = play(&mut left_alone, at + 1..=at + 7);
    let closing = play(&mut face, at + 1..=at + 60);
    assert_eq!(closing[..2], next[..2]);
    let mut moved = 0;
    for (step, (open, closing)) in (1..=5).zip(next[2..].iter().zip(&closing[2..])) {
        assert_eq!(closing.0, "cancel");
        for (open, closing) in open.1.values.iter().zip(&closing.1.values) {
            let share = 1.0 - f64::from(step) / 5.0;
            let expected = open.map(|open| (f64::from(open) * share) as i32);
            assert_eq!(*closing, expected, "step {step}");
            moved += usize::from(expected.is_some_and(|value| value != 0));
        }
    }
    assert!(moved > 40, "{moved}");
    for (_, frame) in &closing[6..] {
        assert!(frame.values.iter().flatten().all(|v| *v == 0), "{frame:?}");
    }
}

#[test]
fn a_request_cancelled_before_its_start_never_shows() {
    let (mut face, mut realizer) = (face(), realizer());
    let (playing, waiting) = (recorded("04-1"), recorded("06-1"));
    face.perform("04", &playing.realized(&mut realizer));
    let first = (playing.start * 25.0) as i32;
    let mut frames = play(&mut face, first..=first + 10);
    let appended = realizer
        .compose(
            &waiting.spoken_signals(),
            Mode::Append,
            0.0,
            clock(first + 10),
        )
        .unwrap();
    assert!(appended.absolute_start > clock(first + 30));
    face.perform("06", &appended);
    frames.extend(play(&mut face, first + 11..=first + 20));
    face.perform("cancel", &realizer.rest(clock(first + 20)));
    frames.extend(play(&mut face, first + 21..=first + 500));
    assert!(frames.iter().all(|(id, _)| id != "06"));
    assert!(is_neutral(shown(&frames).last().unwrap()));
}

#[test]
fn a_laugh_that_replaces_closes_the_mouth() {
    let mut face = face();
    let first = performed(&mut face, "11-1");
    let mut frames = play(&mut face, first..=first + 50);
    let laugh = Realized {
        mode: REPLACE,
        now: clock(first + 50),
        absolute_start: clock(first + 50),
        ..laugh()
    };
    face.perform("laugh", &laugh);
    frames.extend(play(&mut face, first + 51..=first + 300));
    for shown in &shown(&frames)[50 + 7..] {
        assert!(is_neutral(&mouth(shown)), "{shown:?}");
    }
}

/// In Java the old sentence goes on until the new one begins.
#[test]
fn a_later_sentence_does_not_bring_the_old_lips_back() {
    let mut face = face();
    let first = performed(&mut face, "11-1");
    let mut frames = play(&mut face, first..=first + 50);
    let mut later = recorded("02-1").spoken_signals();
    for signal in &mut later {
        signal.start = Some(signal.start.unwrap_or(0.0) + 1.0);
        signal.end = signal.end.map(|end| end + 1.0);
    }
    later.retain(|signal| signal.modality == Modality::Speech);
    let now = clock(first + 50);
    let later = realizer().compose(&later, REPLACE, 0.0, now).unwrap();
    face.perform("later", &later);
    frames.extend(play(&mut face, first + 51..=first + 300));
    let shown = shown(&frames);
    for shown in &shown[50 + 7..50 + 25] {
        assert!(is_neutral(&mouth(shown)), "{shown:?}");
    }
    assert!(shown[50 + 25..].iter().any(|s| !is_neutral(&mouth(s))));
}

#[test]
fn a_second_cancel_changes_nothing_at_rest() {
    let mut face = face();
    let first = performed(&mut face, "08-1");
    let mut frames = play(&mut face, first..=first + 25);
    cancel(&mut face, first + 25);
    frames.extend(play(&mut face, first + 26..=first + 100));
    cancel(&mut face, first + 100);
    frames.extend(play(&mut face, first + 101..=first + 200));
    assert_eq!(numbers(&frames), Vec::from_iter(first..=first + 200));
    assert!(shown(&frames)[36..].iter().all(|shown| is_neutral(shown)));
}

/// Twice in a row, 0.1 s apart.
#[test]
fn a_cancel_during_a_cancel_does_not_jump() {
    let play = |cancels: &[i32]| {
        let mut face = face();
        let first = performed(&mut face, "08-1");
        let mut frames = Frames::new();
        let mut next = first;
        for cancelled in cancels {
            frames.extend(play(&mut face, next..=first + cancelled));
            cancel(&mut face, first + cancelled);
            next = first + cancelled + 1;
        }
        frames.extend(play(&mut face, next..=first + 60));
        shown(&frames)
    };
    let step = |shown: &[Vec<i32>], fap: usize| {
        let steps = shown[26..].windows(2);
        steps.map(|s| (s[1][fap] - s[0][fap]).abs()).max().unwrap()
    };
    let (once, twice) = (play(&[25]), play(&[25, 28]));
    assert!(is_neutral(&twice[38]));
    let faps = (0..69).filter(|fap| !LIPS.contains(&(fap + 1)));
    for fap in faps {
        let (once, twice) = (step(&once, fap), step(&twice, fap));
        assert!(twice <= once + 1, "FAP {}: {twice}, once {once}", fap + 1);
    }
}

#[test]
fn a_cancel_before_any_face_sends_nothing() {
    let mut face = face();
    cancel(&mut face, 100);
    assert_eq!(face.next_due(), None);
    assert!(face.due(1000.0).is_empty());
}

/// While a request is planned no frame leaves: those then go to neutral too, from where the last one was.
#[test]
fn a_cancel_that_finds_frames_late_does_not_flash() {
    let mut face = face();
    let first = performed(&mut face, "08-1");
    let at = first + 25;
    let mut in_time = face.clone();
    let mut frames = play(&mut in_time, first..=at);
    cancel(&mut in_time, at);
    frames.extend(play(&mut in_time, at + 1..=at + 30));

    let mut late = play(&mut face, first..=at);
    cancel(&mut face, at + 3);
    late.extend(play(&mut face, at + 3..=at + 30));
    assert_eq!(late, frames);
}
