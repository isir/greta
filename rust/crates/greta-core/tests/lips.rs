//! The lip frames against what Java's Lip Model made of the same phonemes (`tests/fixtures/face/`).

mod common;

use common::face::{phonemes, session};
use greta_bus::frames::ParamFrame;
use greta_core::face::lips::{LipModel, LipSettings};
use greta_core::face::units::Fap;
use greta_core::speech::{Phoneme, Sound};

/// Camille's weights, with the tension of `default.ini`.
fn tense() -> LipModel {
    let settings = LipSettings {
        weights: [15.0, 70.0, 7.0, 40.0, 30.0, 30.0, 1.0],
        tension_upper: 50.0,
        tension_lower: 70.0,
    };
    let data = common::repo().join("bin/BehaviorRealizer/LipModel/LipData.xml");
    LipModel::load(&data, &settings).unwrap()
}

/// The same frames, on the same numbers, with the same FAPs; values at most 1 unit apart, and no more than 1 % of them.
fn same_lips(model: &LipModel, name: &str) {
    let (mut values, mut off) = (0, 0);
    for request in session(name) {
        assert_eq!(request.phonemes.len(), request.lips.len());
        for ((offset, spoken), java) in request.phonemes.iter().zip(&request.lips) {
            let at = format!("{name} {}", request.name);
            let spoken = phonemes(spoken);
            model.check(&spoken).unwrap();
            let ours = model.frames(&spoken);
            assert_eq!(ours.len(), java.len(), "{at}: number of frames");
            let first = ((offset + request.start) * 25.0) as i64;
            for (i, (ours, java)) in ours.iter().zip(java).enumerate() {
                assert_eq!(first + i as i64, java.number as i64, "{at}");
                let gaps = gaps(ours, java, &format!("{at}: frame {i}"));
                values += gaps.len();
                off += gaps.iter().filter(|gap| **gap != 0).count();
            }
        }
    }
    println!("{name}: {off} of {values} values 1 unit off");
    assert!(
        values > 0 && off * 100 <= values,
        "{name}: {off} of {values} off"
    );
}

fn gaps(ours: &Fap, java: &ParamFrame, at: &str) -> Vec<i32> {
    let mut gaps = Vec::new();
    for (fap, java) in (1..).zip(&java.values) {
        match (ours[fap], java) {
            (None, None) => {}
            (Some(ours), Some(java)) if ours.abs_diff(*java) <= 1 => gaps.push(ours - java),
            (ours, java) => panic!("{at}, FAP {fap}: {ours:?}, Java {java:?}"),
        }
    }
    gaps
}

#[test]
fn lip_frames_match_java() {
    let model = common::camille().lips;
    for pass in ["pass1", "pass2", "pass3"] {
        same_lips(&model, pass);
    }
}

#[test]
fn every_pair_of_phonemes_matches_java() {
    same_lips(&common::camille().lips, "phonemes");
}

#[test]
fn the_default_tension_matches_java() {
    same_lips(&tense(), "tension");
}

#[test]
fn a_phoneme_without_targets_is_refused() {
    let model = common::camille().lips;
    for sound in Sound::ALL {
        let checked = model.check(&[lasting(Sound::a, 0.1), lasting(sound, 0.1)]);
        if matches!(sound, Sound::c | Sound::h | Sound::q) {
            let refusal = format!("phoneme {} has no lip targets", sound.name());
            assert_eq!(checked, Err(refusal));
        } else {
            assert_eq!(checked, Ok(()), "{}", sound.name());
        }
    }
}

/// Java's lips would stop with an exception for each of these.
#[test]
fn odd_lists_do_not_panic() {
    let model = common::camille().lips;
    assert_eq!(model.frames(&[]).len(), 0);
    // The pause behind it lasts one frame: 0 and 0.04 s, then the three that close the mouth.
    let pause = model.frames(&[lasting(Sound::pause, 0.0)]);
    assert_eq!(pause.len(), 5);
    let backwards = [lasting(Sound::a, 0.2), lasting(Sound::pause, -0.5)];
    let closing = model.frames(&backwards);
    assert_eq!(closing.len(), 3);
    for frame in &closing {
        assert_eq!(frame[1], Some(0));
        assert_eq!(frame.iter().flatten().count(), 1);
    }
    // More frames up to the end of the first vowel than the whole lasts.
    model.frames(&[lasting(Sound::a, 1.0), lasting(Sound::s, -0.9)]);
    // No target of its own: refused by `check`, still when nobody asked.
    model.frames(&[lasting(Sound::h, 0.1), lasting(Sound::a, 0.1)]);
}

fn lasting(sound: Sound, duration: f64) -> Phoneme {
    Phoneme { sound, duration }
}
