//! What the bridge says to a window, message by message.

mod common;

use std::path::Path;

use common::bones::{figure, handle};
use greta_avatar::bridge::Bridge;
use greta_avatar::figure::Place;
use greta_avatar::wire::{Half, Message};
use greta_bus::frames::ParamFrame;
use greta_bus::messages::{Audio, AudioFormat, BusMessage, Feedback, FeedbackKind};

const HEAD: usize = 28; // skullbase_tilt, one of three that turn the head
const LATERAL: usize = 182;
const JAW: usize = 3; // open_jaw

fn bridge() -> Bridge {
    Bridge::new("lena", figure("lena"), Path::new("/g/lena.glb"))
}

/// A frame with a few values, by their parameters from 1.
fn frame(number: i32, set: &[(usize, i32)]) -> ParamFrame {
    let mut values = vec![None; 296];
    for (parameter, value) in set {
        values[parameter - 1] = Some(*value);
    }
    ParamFrame { number, values }
}

fn body(frames: &[ParamFrame]) -> BusMessage {
    BusMessage::Bap {
        request_id: "one".into(),
        frames: frames.to_vec(),
    }
}

fn face(frames: &[ParamFrame]) -> BusMessage {
    BusMessage::Fap {
        request_id: "one".into(),
        frames: frames.to_vec(),
    }
}

/// Two samples of a second each.
fn sound(request: &str, start_s: f64) -> Audio {
    Audio {
        request_id: request.into(),
        start_s,
        format: AudioFormat {
            encoding: "PCM_SIGNED".into(),
            sample_rate: 1.0,
            sample_size_bits: 16,
            channels: 1,
            frame_size: 2,
            frame_rate: 1.0,
            big_endian: false,
        },
        pcm: vec![1, 2, 3, 4],
    }
}

fn told(request: &str, kind: FeedbackKind) -> BusMessage {
    BusMessage::Feedback(Feedback {
        request_id: request.into(),
        kind,
        time_ms: 0,
    })
}

/// The pose of a message.
fn pose(message: &Message) -> (Half, i32, &[(u16, Place)]) {
    match message {
        Message::Pose { half, frame, bones } => (*half, *frame, bones),
        other => panic!("{other:?}"),
    }
}

/// The whole pose that these values make.
fn posed(half: Half, set: &[(usize, i32)]) -> Vec<(u16, Place)> {
    let values = frame(0, set).values;
    match half {
        Half::Body => figure("lena").body(&values),
        Half::Face => figure("lena").face(&values),
    }
}

/// The requests of the sounds among the messages.
fn sounds(messages: &[Message]) -> Vec<&str> {
    let mut requests = Vec::new();
    for message in messages {
        if let Message::Sound { request, .. } = message {
            requests.push(request.as_str());
        }
    }
    requests
}

#[test]
fn a_window_learns_who_she_is_and_how_she_stands() {
    let greeting = bridge().greeting();
    let Message::Hello {
        character,
        glb,
        bones,
    } = &greeting[0]
    else {
        panic!("{:?}", greeting[0]);
    };
    assert_eq!([character, glb], ["lena", "/g/lena.glb"]);
    let lena = figure("lena");
    assert_eq!(bones[handle(&lena, "Head")], "Head");
    assert_eq!(bones.len(), lena.bones().len());
    let start = |half| (half, -1, posed(half, &[]));
    for (message, start) in greeting[1..]
        .iter()
        .zip([Half::Body, Half::Face].map(start))
    {
        assert_eq!(pose(message), (start.0, start.1, &start.2[..]));
    }
    assert_eq!(greeting.len(), 3);
}

#[test]
fn channels_keep_their_values() {
    let mut bridge = bridge();
    let said = bridge.handle(body(&[
        frame(3, &[(HEAD, 9_000)]),
        frame(4, &[(LATERAL, 500)]),
    ]));
    let both = [(HEAD, 9_000), (LATERAL, 500)];
    let poses: Vec<_> = said.iter().map(pose).collect();
    assert_eq!(poses.len(), 2, "one for each frame");
    assert_eq!(
        poses[0],
        (Half::Body, 3, &posed(Half::Body, &both[..1])[..])
    );
    assert_eq!(poses[1], (Half::Body, 4, &posed(Half::Body, &both)[..]));
    assert_ne!(poses[0].2, poses[1].2);

    let said = bridge.handle(face(&[frame(1, &[(JAW, 300)])]));
    let open = posed(Half::Face, &[(JAW, 300)]);
    assert_eq!(pose(&said[0]), (Half::Face, 1, &open[..]));
    assert_ne!(open, posed(Half::Face, &[]));

    // The same number again adds to it, as in Java.
    let said = bridge.handle(body(&[frame(4, &[(HEAD, 0)])]));
    let head_back = posed(Half::Body, &[(HEAD, 0), (LATERAL, 500)]);
    assert_eq!(pose(&said[0]), (Half::Body, 4, &head_back[..]));

    let greeting = bridge.greeting();
    assert_eq!(pose(&greeting[1]), (Half::Body, 4, &head_back[..]));
    assert_eq!(pose(&greeting[2]), (Half::Face, 1, &open[..]));
}

#[test]
fn an_older_frame_changes_nothing() {
    let mut bridge = bridge();
    bridge.handle(body(&[frame(9, &[(HEAD, 9_000)])]));
    let before = bridge.greeting();
    assert_eq!(bridge.handle(body(&[frame(8, &[(HEAD, 0)])])), []);
    assert_eq!(bridge.greeting(), before);
    // The face has a number of its own.
    assert_eq!(bridge.handle(face(&[frame(8, &[])])).len(), 1);
}

#[test]
fn a_restarted_core_moves_her() {
    let mut bridge = bridge();
    let new = bridge.greeting();
    bridge.handle(BusMessage::Audio(sound("one", 36.0)));
    bridge.handle(body(&[frame(900, &[(HEAD, 9_000)])]));
    bridge.alone();
    assert_eq!(pose(&bridge.greeting()[1]).1, 900, "she stands still");
    assert_eq!(bridge.restart(), new);
    assert_eq!(bridge.greeting(), new);
    let said = bridge.handle(body(&[frame(2, &[(LATERAL, 500)])]));
    let moved = posed(Half::Body, &[(LATERAL, 500)]);
    assert_eq!(pose(&said[0]), (Half::Body, 2, &moved[..]));
}

#[test]
fn who_comes_late_gets_the_sound_too() {
    let mut bridge = bridge();
    let said = bridge.handle(BusMessage::Audio(sound("one", 1.0)));
    let expected = Message::Sound {
        request: "one".into(),
        start: 1.0,
        rate: 1,
        channels: 1,
        pcm: vec![1, 2, 3, 4].into(),
    };
    assert_eq!(said, [expected]);
    bridge.handle(BusMessage::Audio(sound("two", 3.0)));
    assert_eq!(sounds(&bridge.greeting()), ["one", "two"]);
    // "one" lasts until 3 s, that is frame 75.
    bridge.handle(body(&[frame(75, &[])]));
    assert_eq!(sounds(&bridge.greeting()), ["one", "two"]);
    bridge.handle(face(&[frame(76, &[])]));
    let late = bridge.greeting();
    assert_eq!(sounds(&late), ["two"]);
    assert!(matches!(
        late[..],
        [Message::Hello { .. }, .., Message::Sound { .. }]
    ));
}

/// Its last frame may be a little too early to say so.
#[test]
fn nobody_hears_what_has_ended() {
    let mut bridge = bridge();
    for request in ["one", "two", "three"] {
        bridge.handle(BusMessage::Audio(sound(request, 1.0)));
    }
    bridge.handle(told("one", FeedbackKind::End));
    bridge.handle(told("two", FeedbackKind::Stopped));
    assert_eq!(sounds(&bridge.greeting()), ["three"]);
    bridge.alone();
    assert_eq!(sounds(&bridge.greeting()), Vec::<&str>::new());
}

#[test]
fn big_endian_is_turned_round() {
    let mut audio = sound("one", 0.0);
    audio.format.big_endian = true;
    let said = bridge().handle(BusMessage::Audio(audio));
    let Message::Sound { pcm, .. } = &said[0] else {
        panic!("{said:?}");
    };
    assert_eq!(pcm[..], [2, 1, 4, 3]);
}

#[test]
fn another_format_is_left_out() {
    let changes: [fn(&mut AudioFormat); 6] = [
        |format| format.encoding = "ULAW".into(),
        |format| format.sample_size_bits = 8,
        |format| format.channels = 0,
        |format| format.channels = 3,
        |format| format.sample_rate = -1.0, // Java's "not specified"
        |format| format.sample_rate = 0.5,
    ];
    let mut bridge = bridge();
    for change in changes {
        let mut audio = sound("one", 0.0);
        change(&mut audio.format);
        assert_eq!(
            bridge.handle(BusMessage::Audio(audio.clone())),
            [],
            "{:?}",
            audio.format
        );
    }
    assert_eq!(bridge.greeting().len(), 3);
    assert_eq!(
        bridge.handle(body(&[frame(1, &[])])).len(),
        1,
        "the picture goes on"
    );
}

#[test]
fn stopped_ends_the_sound() {
    let mut bridge = bridge();
    bridge.handle(BusMessage::Audio(sound("one", 0.0)));
    for kind in [FeedbackKind::Start, FeedbackKind::End, FeedbackKind::Dead] {
        assert_eq!(bridge.handle(told("one", kind)), []);
    }
    let stop = Message::Stop {
        request: "one".into(),
    };
    assert_eq!(bridge.handle(told("one", FeedbackKind::Stopped)), [stop]);
}

/// Godot wants `/` between folders, on Windows too, and knows nothing of `\\?\`.
#[test]
fn the_path_is_one_that_godot_opens() {
    let (given, expected) = if cfg!(windows) {
        (r"\\?\C:\Gréta été\lena.glb", "C:/Gréta été/lena.glb")
    } else {
        (r"/Gréta été/a\b/lena.glb", r"/Gréta été/a\b/lena.glb")
    };
    let greeting = Bridge::new("lena", figure("lena"), Path::new(given)).greeting();
    let [Message::Hello { glb, .. }, ..] = &greeting[..] else {
        panic!("{greeting:?}");
    };
    assert_eq!(glb, expected);
}
