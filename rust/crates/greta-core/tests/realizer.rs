//! The realizer's timing against Java's (`Realizer.performSignals`): the keyframes of each modality against what
//! Greta's own realizer computed for the same request (`tests/fixtures/realizer/`), and the end of each request against
//! the measured `end` feedback.

mod common;

use common::body::session;
use common::{Recorded, VOICE, camille, fml, recorded, tts};
use greta_core::draw::ReplayDraw;
use greta_core::fml::parse;
use greta_core::mode::{Mode, Reaction};
use greta_core::planner::plan;
use greta_core::realizer::{Libraries, Part, Realizer};
use greta_core::signals::{Expressive, Modality, Signal};
use greta_core::speech::{Phoneme, Sound, Spoken};

fn speech(id: &str, start: f64, seconds: f64, phonemes: f64) -> Signal {
    Signal {
        id: id.to_string(),
        modality: Modality::Speech,
        lexeme: String::new(),
        start: Some(start),
        end: Some(start + seconds),
        ready: None,
        relax: None,
        expressive: Expressive::intensity(1.0),
        target: None,
        audio: Some(Spoken {
            wav: vec![7; (seconds * 32_000.0) as usize],
            rate: 16_000,
            duration: seconds,
            marks: vec![("end".to_string(), seconds)],
            phonemes: vec![Phoneme {
                sound: Sound::a,
                duration: phonemes,
            }],
        }),
    }
}

/// Why the realizer refuses `signals`.
fn refused(signals: &[Signal], libraries: Libraries) -> String {
    let realized = Realizer::new(0.0, libraries).realize(signals, 0.0, 0.0);
    realized.unwrap_err()
}

/// The signals the planner makes for a request of `fixtures/java/`, Java's choices replayed from its BML.
fn planned(fixture: &str) -> (Vec<Signal>, serde_json::Value) {
    let path = format!(
        "{}/tests/fixtures/java/{fixture}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let trace: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let java: Vec<Recorded> = trace["bml"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|b| recorded(b.as_str().unwrap()))
        .collect();
    let told: Vec<(&str, &str)> = java
        .iter()
        .filter_map(|r| r.shape.as_deref().map(|s| (r.id.as_str(), s)))
        .collect();
    let name = trace["fml"].as_str().unwrap();
    let signals = plan(
        parse(&fml(name)).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut ReplayDraw::new(&told),
    )
    .unwrap();
    (signals, trace)
}

/// `SpeechKeyframeGenerator`: the audio keyframe at the speech's start; the end waits for the audio
/// (`Realizer.java:192-216`).
#[test]
fn speech_ends_with_its_audio() {
    let mut realizer = Realizer::new(0.0, Libraries::default());
    let realized = realizer
        .realize(&[speech("s1", 0.25, 2.0, 1.5)], 0.0, 10.0)
        .unwrap();
    assert_eq!(realized.absolute_start, 10.0);
    assert_eq!(realized.last_keyframe, 10.25 + 2.0);
    assert_eq!(realized.audio.len(), 1);
    assert_eq!(realized.audio[0].0, 10.25);
    assert_eq!(realized.audio[0].1.len(), 64_000);
}

/// The phoneme sequence counts too, from the speech's start.
#[test]
fn phonemes_can_end_after_the_audio() {
    let mut realizer = Realizer::new(0.0, Libraries::default());
    let realized = realizer
        .realize(&[speech("s1", 0.25, 2.0, 2.5)], 0.0, 10.0)
        .unwrap();
    assert_eq!(realized.last_keyframe, 10.25 + 2.5);
}

/// The lips read them from their keyframe (`SpeechKeyframeGenerator.java:42-72`).
#[test]
fn a_speech_gives_its_phonemes() {
    let speech = speech("s1", 0.25, 2.0, 2.5);
    let phonemes = speech.audio.as_ref().unwrap().phonemes.clone();
    let mut realizer = Realizer::new(0.0, Libraries::default());
    let realized = realizer.realize(&[speech], 0.0, 10.0).unwrap();
    let sequence = realized
        .keyframes
        .iter()
        .find(|k| k.class == "PhonemSequence")
        .unwrap();
    assert_eq!(sequence.part, Part::Phonemes(phonemes));
    assert_eq!((sequence.offset, sequence.duration), (0.25, Some(2.5)));
}

/// `10-rire`: the laugh's keyframes (an audio keyframe without audio, its phonemes) are at its start, so the request
/// ends where it starts: `start` then `end` at once.
#[test]
fn laugh_has_zero_length() {
    let signals = plan(
        parse(&fml("10-rire")).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut ReplayDraw::new(&[]),
    )
    .unwrap();
    let mut realizer = Realizer::new(5.0, Libraries::default());
    let realized = realizer.realize(&signals, 0.0, 10.0).unwrap();
    assert_eq!(
        (realized.absolute_start, realized.last_keyframe),
        (10.0, 10.0)
    );
    assert!(realized.audio.is_empty());
}

/// `append` starts when what was realized before ends, or now if that is over (`Realizer.java:184-187`).
#[test]
fn append_starts_when_the_last_one_ends() {
    let mut realizer = Realizer::new(0.0, Libraries::default());
    let long = [speech("s1", 0.0, 4.0, 4.0)];
    let mut starts = |mode, now| {
        let realized = realizer.compose(&long, mode, 0.0, now).unwrap();
        assert_eq!((realized.mode, realized.now), (mode, now));
        assert_eq!(realized.audio[0].0, realized.absolute_start);
        (realized.absolute_start, realized.last_keyframe)
    };
    assert_eq!(starts(Mode::Blend, 10.0), (10.0, 14.0));
    assert_eq!(starts(Mode::Append, 11.0), (14.0, 18.0));
    assert_eq!(starts(Mode::Append, 11.5), (18.0, 22.0));
    assert_eq!(starts(Mode::Append, 30.0), (30.0, 34.0));
}

/// `replace` ends what came before, so its own end counts, even when it is earlier (`Realizer.java:189-191`).
#[test]
fn replace_starts_now_and_forgets_the_last_end() {
    let mut realizer = Realizer::new(0.0, Libraries::default());
    let long = [speech("s1", 0.0, 8.0, 8.0)];
    let short = [speech("s1", 0.0, 2.0, 2.0)];
    realizer.realize(&long, 0.0, 10.0).unwrap();
    let replace = Mode::Replace(Reaction::None);
    let realized = realizer.compose(&short, replace, 0.0, 11.0).unwrap();
    assert_eq!(
        (realized.absolute_start, realized.last_keyframe),
        (11.0, 13.0)
    );
    let next = realizer.compose(&short, Mode::Append, 0.0, 11.5).unwrap();
    assert_eq!((next.absolute_start, next.last_keyframe), (13.0, 15.0));
}

/// Without a keyframe nothing is forgotten: the end stays that of the ones before, whatever the mode.
#[test]
fn a_request_without_keyframes_keeps_the_last_end() {
    let mut realizer = Realizer::new(0.0, Libraries::default());
    let long = [speech("s1", 0.0, 8.0, 8.0)];
    realizer.realize(&long, 0.0, 10.0).unwrap();
    for (mode, start) in [
        (Mode::Replace(Reaction::None), 11.0),
        (Mode::Append, 18.0),
        (Mode::Blend, 11.0),
    ] {
        let realized = realizer.compose(&[], mode, 0.0, 11.0).unwrap();
        assert_eq!(
            (realized.absolute_start, realized.last_keyframe),
            (start, 18.0),
            "{mode:?}"
        );
    }
}

/// Every request of the sessions of modes starts and ends when Java's did.
#[test]
fn starts_are_javas() {
    let mut compared = 0;
    for name in ["append", "replace", "halt", "overlap"] {
        let mut realizer = Realizer::new(0.0, camille().libraries);
        for request in session(name) {
            let realized = realizer
                .compose(&request.signals, request.mode, 0.0, request.clock)
                .unwrap();
            let at = format!("{name} {}", request.name);
            let start = realized.absolute_start;
            assert!((start - request.start).abs() < 1e-9, "{at}: {start}");
            let end = request.start + request.extent.unwrap().1;
            assert!(
                (realized.last_keyframe - end).abs() < 1e-9,
                "{at}: {} instead of {end}",
                realized.last_keyframe
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 3 + 6 + 6 + 4);
}

/// Blend mode: the last keyframe time is kept across requests and only raised (`Realizer.java:192-205`).
#[test]
fn blend_keeps_the_latest_end() {
    let mut realizer = Realizer::new(0.0, Libraries::default());
    let first = realizer
        .realize(&[speech("s1", 0.0, 3.0, 3.0)], 0.0, 10.0)
        .unwrap();
    assert_eq!(first.last_keyframe, 13.0);
    let second = realizer
        .realize(&[speech("s2", 0.0, 0.5, 0.5)], 0.0, 11.0)
        .unwrap();
    assert_eq!((second.absolute_start, second.last_keyframe), (11.0, 13.0));
}

/// `12-deux-phrases`: two audio keyframes, in time order, the second at its speech's start (`s1:end+0.3`).
#[test]
fn two_speeches_send_two_audios_in_time_order() {
    let (signals, _) = planned("12-1");
    let speeches: Vec<Signal> = signals
        .into_iter()
        .filter(|s| s.modality == Modality::Speech)
        .collect();
    let second_start = speeches[1].start.unwrap();
    let realized = Realizer::new(0.0, Libraries::default())
        .realize(&speeches, 0.0, 100.0)
        .unwrap();
    let starts: Vec<f64> = realized.audio.iter().map(|(at, ..)| *at).collect();
    assert_eq!(starts, [100.0, 100.0 + second_start]);
    assert!(second_start > 2.0);
}

/// What Greta's own realizer computed for a request of `fixtures/java/` (`tests/fixtures/realizer/`).
struct Java {
    name: String,
    signals: Vec<String>,
    /// (class, modality, offset).
    keyframes: Vec<(String, String, f64)>,
}

fn java_realizer() -> Vec<Java> {
    let dir = format!("{}/tests/fixtures/realizer", env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.retain(|p| p.extension().is_some_and(|e| e == "json"));
    files.sort();
    files
        .iter()
        .map(|path| {
            let record: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
            Java {
                name: path.file_stem().unwrap().to_string_lossy().to_string(),
                signals: record["signals"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| text(&s[0]))
                    .collect(),
                keyframes: record["keyframes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|k| (text(&k[0]), text(&k[1]), k[4].as_f64().unwrap()))
                    .collect(),
            }
        })
        .collect()
}

/// The earliest and latest offsets of the keyframes of `class`, if any.
fn extent(offsets: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    offsets.fold(None, |range, at| match range {
        None => Some((at, at)),
        Some((lo, hi)) => Some((f64::min(lo, at), f64::max(hi, at))),
    })
}

/// Compares, for every request, the extent of Java's keyframes of `class` with the Rust core's from the planned
/// signals of `modalities`; requests with a gaze are skipped when `without_gaze` (its keyframes come with the gaze).
fn same_extent(class: &str, modalities: &[Modality], without_gaze: bool) -> usize {
    let mut realizer = Realizer::new(0.0, camille().libraries);
    let mut compared = 0;
    for java in java_realizer() {
        if without_gaze && java.signals.iter().any(|s| s == "GazeSignal") {
            continue;
        }
        let (signals, _) = planned(&java.name);
        let mut ours = signals;
        ours.retain(|s| modalities.contains(&s.modality));
        for gaze in ours.iter_mut().filter(|s| s.modality == Modality::Gaze) {
            // Java's realizer got these requests from their BML, which does not carry the name of a gaze.
            gaze.lexeme.clear();
        }
        let rust = extent(
            realizer
                .realize(&ours, 0.0, 0.0)
                .unwrap()
                .keyframes
                .into_iter()
                .filter(|k| k.class == class)
                .map(|k| k.offset),
        );
        let theirs = extent(java.keyframes.iter().filter(|k| k.0 == class).map(|k| k.2));
        match (rust, theirs) {
            (None, None) => {}
            (Some(r), Some(j)) => {
                assert!(
                    (r.0 - j.0).abs() < 1e-6 && (r.1 - j.1).abs() < 1e-6,
                    "{}: {class} {r:?} vs {j:?}",
                    java.name
                );
                compared += 1;
            }
            _ => panic!("{}: {class} {rust:?} vs {theirs:?}", java.name),
        }
    }
    compared
}

/// `FaceKeyframeGenerator`: a face's frames are at `(int)(t · 25)` frames of 40 ms, from its start to its end (its
/// attack, decay and sustain frames lie between).
#[test]
fn face_frames_match_java() {
    assert_eq!(same_extent("AUKeyFrame", &[Modality::Face], true), 31);
}

/// `HeadKeyframeGenerator`: a keyframe at the earliest start and one at the latest end of the head signals (none is
/// a direction shift here); their phases lie between.
#[test]
fn head_keyframes_match_java() {
    assert_eq!(same_extent("HeadKeyframe", &[Modality::Head], true), 26);
}

/// `TorsoKeyframeGenerator`: per torso, a keyframe at its start and one at its last phase, which
/// `SpineSignal.schedulePhases` puts at its end (03's `You`).
#[test]
fn torso_keyframes_match_java() {
    assert_eq!(same_extent("TorsoKeyframe", &[Modality::Torso], true), 3);
}

/// Everything but gestures (`GazeKeyframeGenerator` for a gaze without target, FRONT, angle 0, as the planner makes
/// them): the gaze adds two head direction shifts, two torso signals and, at its end, the eyes' AU keyframes; all
/// 48 requests, 07 and 15 included.
#[test]
fn gaze_keyframes_match_java() {
    let all = [
        Modality::Speech,
        Modality::Laugh,
        Modality::Face,
        Modality::Head,
        Modality::Torso,
        Modality::Gaze,
    ];
    assert_eq!(same_extent("HeadKeyframe", &all, false), 32);
    assert_eq!(same_extent("TorsoKeyframe", &all, false), 9);
    assert_eq!(same_extent("AUKeyFrame", &all, false), 37);
}

/// A gaze aimed at something needs the scene's geometry, which is not ported: refused, not guessed.
#[test]
fn a_gaze_with_a_target_is_refused() {
    let mut gaze = speech("d1_0", 0.5, 1.5, 1.5);
    gaze.modality = Modality::Gaze;
    gaze.audio = None;
    gaze.target = Some("Bob".to_string());
    let error = refused(&[gaze], Libraries::default());
    assert!(error.contains("target"), "{error}");
}

/// `GestureSignal.schedule` with ready and relax given (every gesture of the lexicon has a category, so the planner
/// times them by ready/relax): start = ready − preparation, end = relax + retraction, durations by `FittsLaw` from
/// the gestuary's poses to the default rest pose; a gesture missing from the gestuary (07's `dispersed`) has no
/// keyframe (`GestureKeyframeGenerator`). All 48 requests.
#[test]
fn gesture_keyframes_match_java() {
    assert_eq!(
        same_extent("GestureKeyframe", &[Modality::Gesture], false),
        15
    );
}

/// Java throws when it joins a gesture that the library gives no pose with another one (`GestureKeyframeGenerator`,
/// `getPhases().get(0)`), and plays nothing.
#[test]
fn a_gesture_without_a_pose_near_another_is_refused() {
    let (signals, _) = planned("01-1");
    let gesture = signals
        .iter()
        .find(|s| s.modality == Modality::Gesture)
        .unwrap()
        .clone();
    let mut second = gesture.clone();
    second.id = "p2_0".to_string();
    second.ready = Some(gesture.relax.unwrap() + 0.2);
    second.relax = Some(gesture.relax.unwrap() + 1.2);
    second.lexeme = "empty=empty".to_string();
    let error = refused(&[gesture, second], camille().libraries);
    assert!(error.contains("without a pose"), "{error}");
}

/// The end of every recorded request: the Rust core's last keyframe after its audio starts equals Java's measured
/// `end` feedback after the audio start, to the 2 ms of the callback's polling.
#[test]
fn end_after_audio_matches_java() {
    let character = camille();
    let mut compared = 0;
    for java in java_realizer() {
        let (signals, trace) = planned(&java.name);
        let Some(expected) = trace["end_after_audio_ms"].as_i64() else {
            continue;
        };
        let realized = Realizer::new(0.0, character.libraries.clone())
            .realize(&signals, 0.0, 100.0)
            .unwrap();
        let audio_start = realized.audio[0].0;
        let ours = ((realized.last_keyframe - audio_start) * 1000.0).round() as i64;
        assert!(
            (ours - expected).abs() <= 2,
            "{}: {ours} ms vs Java's {expected} ms",
            java.name
        );
        compared += 1;
    }
    assert_eq!(compared, 45);
}

/// A rest gesture changes the rest pose that later gestures start from (`GestureKeyframeGenerator.restPoses`), and a
/// gesture timed by start and end takes another branch of `GestureSignal.schedule`: neither is ported.
#[test]
fn rest_gestures_and_start_end_gestures_are_refused() {
    let (signals, _) = planned("01-1");
    let gesture = signals
        .iter()
        .find(|s| s.modality == Modality::Gesture)
        .unwrap()
        .clone();
    let mut rest = gesture.clone();
    rest.lexeme = "rest=Akimbo".to_string();
    let error = refused(&[rest], camille().libraries);
    assert!(error.contains("rest gesture"), "{error}");
    let mut timed = gesture.clone();
    (timed.start, timed.end, timed.ready, timed.relax) = (Some(0.5), Some(2.0), None, None);
    let error = refused(&[timed], camille().libraries);
    assert!(error.contains("ready and relax"), "{error}");
}
