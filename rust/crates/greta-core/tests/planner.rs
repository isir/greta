//! The planner against Java's: for each request of `fixtures/java/`, with Java's choices replayed, the signals
//! its BML carries (ids in order, modality, shape, times to 1 ms, expressivity) equal the Rust core's.

mod common;

use std::path::PathBuf;

use common::{Recorded, VOICE, camille, fml, recorded, tts};
use greta_core::draw::{RandomDraw, ReplayDraw};
use greta_core::fml::{Body, parse};
use greta_core::planner::plan;
use greta_core::signals::{Modality, Signal};
use greta_core::speech::ssml_of;
use greta_tts::ssml::{adapt, python_strip};
use greta_tts::worker::{Synthesis, Synthesizer};

fn time_of(signal: &Signal, name: &str) -> Option<f64> {
    match name {
        "start" => signal.start,
        "end" => signal.end,
        "ready" => signal.ready,
        _ => signal.relax,
    }
}

fn expressivity_of(signal: &Signal, name: &str) -> f64 {
    let e = &signal.expressive;
    match name {
        "intensity" => e.intensity,
        "SPC.value" => e.spc,
        "TMP.value" => e.tmp,
        "FLD.value" => e.fld,
        "PWR.value" => e.pwr,
        _ => e.rep,
    }
}

/// Signals the Planner makes that the loopback BML does not carry (`fixtures/record.py`): the laugh of 10.
const LOST: &[(&str, &str)] = &[("10-rire", "l1")];

#[test]
fn signals_match_java_bml() {
    let character = camille();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/java");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let mut compared = 0;
    for path in files {
        let trace: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let name = trace["fml"].as_str().unwrap();
        let file = path.file_name().unwrap().to_string_lossy().to_string();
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
        let signals = plan(
            parse(&fml(name)).unwrap(),
            &character,
            VOICE,
            &mut tts(),
            &mut ReplayDraw::new(&told),
        )
        .unwrap_or_else(|e| panic!("{file}: {e}"));

        let rust_ids: Vec<&str> = signals
            .iter()
            .map(|s| s.id.as_str())
            .filter(|id| !LOST.contains(&(name, *id)))
            .collect();
        let java_ids: Vec<&str> = java.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(rust_ids, java_ids, "{file}: signals in order");
        for (rust, java) in signals
            .iter()
            .filter(|s| !LOST.contains(&(name, s.id.as_str())))
            .zip(&java)
        {
            let what = format!("{file} {}", java.id);
            assert_eq!(rust.modality.name(), java.modality, "{what}: modality");
            if let Some(shape) = &java.shape {
                assert!(
                    rust.lexeme.eq_ignore_ascii_case(shape),
                    "{what}: shape {} vs {shape}",
                    rust.lexeme
                );
            }
            for (time, at) in &java.times {
                let value = time_of(rust, time).unwrap_or_else(|| panic!("{what}: no {time}"));
                assert!(
                    (value - at).abs() <= 0.001,
                    "{what}: {time} {value} vs {at}"
                );
            }
            for (parameter, value) in &java.expressivity {
                let ours = expressivity_of(rust, parameter);
                assert!(
                    (ours - value).abs() <= 0.0006,
                    "{what}: {parameter} {ours} vs {value}"
                );
            }
            if rust.modality == Modality::Speech {
                assert!(rust.audio.is_some(), "{what}: speech without audio");
            }
        }
        compared += 1;
    }
    assert_eq!(compared, 48);
}

/// No deictic gaze without a target; test 03's deictic has none (Java took none either).
#[test]
fn test_03_has_no_deictic_gaze() {
    let signals = plan(
        parse(&fml("03-geste-pointage")).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut RandomDraw::new(3),
    )
    .unwrap();
    assert!(
        signals.iter().all(|s| s.modality != Modality::Gaze),
        "{signals:#?}"
    );
    let d1: Vec<&str> = signals
        .iter()
        .filter(|s| s.id.starts_with("d1_"))
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(d1, ["d1_0", "d1_1", "d1_2", "d1_3"]);
}

/// A deictic whose target is not empty also gets a gaze (`Planner.java:306-311`, `:486-513`), aimed at what follows
/// the `:` of the target.
#[test]
fn deictic_with_a_target_adds_a_gaze() {
    let xml = r#"<fml-apml><fml><deictic id="d1" type="youpoint" target="Agent:Bob" start="0.5" end="2" importance="1.0"/></fml></fml-apml>"#;
    let signals = plan(
        parse(xml).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut RandomDraw::new(1),
    )
    .unwrap();
    let gaze: Vec<&Signal> = signals
        .iter()
        .filter(|s| s.modality == Modality::Gaze)
        .collect();
    assert_eq!(gaze.len(), 1, "{signals:#?}");
    assert_eq!(gaze[0].target.as_deref(), Some("Bob"));
    assert_eq!((gaze[0].start, gaze[0].end), (Some(0.5), Some(2.0)));
}

/// Review Focus 2: no behaviour set for `name-type` nor `name-*`: nothing for that function, the rest is planned.
#[test]
fn unknown_function_selects_nothing() {
    let xml = fml("01-salutation").replace(
        "</fml>",
        r#"<nosuchfunction id="x1" type="none" start="s1:tm1" end="s1:tm2" importance="1.0"/></fml>"#,
    );
    let signals = plan(
        parse(&xml).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut RandomDraw::new(5),
    )
    .unwrap();
    assert!(
        signals.iter().all(|s| !s.id.starts_with("x1")),
        "{signals:#?}"
    );
    assert!(signals.iter().any(|s| s.id == "p1_0") && signals.iter().any(|s| s.id == "s1"));
}

#[test]
fn laugh_is_one_signal_0_to_3() {
    let signals = plan(
        parse(&fml("10-rire")).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut RandomDraw::new(1),
    )
    .unwrap();
    assert_eq!(signals.len(), 1);
    let laugh = &signals[0];
    assert_eq!((laugh.id.as_str(), laugh.modality), ("l1", Modality::Laugh));
    assert_eq!(
        (laugh.start, laugh.end, laugh.expressive.intensity),
        (Some(0.0), Some(3.0), 0.8)
    );
}

/// Java plans on without the sentence (`AzureTTS.compute`); the core refuses the request, and says which sentence and why.
#[test]
fn a_speech_without_recording_is_an_error() {
    let xml = r#"<fml-apml><bml><speech id="s1" start="0.0"><tm id="tm1"/>Never recorded, this sentence.<tm id="tm2"/>
        <boundary type="LL" id="s1b" start="s1:tm2" end="s1:tm2+0.5"/></speech></bml></fml-apml>"#;
    let error = plan(
        parse(xml).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut RandomDraw::new(1),
    )
    .unwrap_err();
    assert!(error.contains("speech s1"), "{error}");
    assert!(error.contains("no recording"), "{error}");
}

/// Speaks 01's recording whatever it is asked, and keeps what it was asked.
struct Instead(Vec<String>);

impl Synthesizer for Instead {
    fn synthesize(&mut self, ssml: &str, voice: &str) -> Result<Synthesis, String> {
        self.0.push(ssml.to_string());
        let intentions = parse(&fml("01-salutation")).unwrap();
        let Body::Speech(speech) = &intentions[0].body else {
            panic!("01 starts with a speech")
        };
        tts().synthesize(&adapt(python_strip(&ssml_of(speech)), voice), voice)
    }
}

/// `lexicon_Camille.xml`, `pitchaccent-Hstar`: a head, one of three, and a face, while the voice emphasizes the words.
/// Another head waits for the accent's.
#[test]
fn an_accent_moves_the_head_and_the_face() {
    let accent = r#"<pitchaccent id="a1" type="Hstar" level="strong" start="s1:tm1" end="s1:tm2"/></speech>"#;
    let accented = parse(&fml("01-salutation").replace("</speech>", accent)).unwrap();
    let character = camille();
    let mut heads = std::collections::BTreeSet::new();
    for seed in 0..60 {
        let mut voice = Instead(Vec::new());
        let draw = &mut RandomDraw::new(seed);
        let signals = plan(accented.clone(), &character, VOICE, &mut voice, draw).unwrap();
        let emphasis = r#"<emphasis level="strong">Hello, </emphasis>"#;
        assert!(voice.0[0].contains(emphasis), "{}", voice.0[0]);
        let of = |modality| {
            signals
                .iter()
                .find(|s| s.id.starts_with("a1_") && s.modality == modality)
        };
        let (head, face) = (of(Modality::Head).unwrap(), of(Modality::Face).unwrap());
        assert_eq!(face.lexeme, "faceexp=Hstar");
        for signal in [head, face] {
            assert_eq!((signal.start, signal.end), (Some(0.025), Some(0.5625)));
        }
        heads.insert(head.lexeme.clone());
        for nod in signals.iter().filter(|s| s.id.starts_with("p1_")) {
            if nod.modality == Modality::Head {
                assert_eq!(nod.start, Some(0.5625), "seed {seed}");
            }
        }
    }
    let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
    assert_eq!(heads, ["DOWN_ASIDE_LEFT", "DOWN_ASIDE_RIGHT", "nod_middle"]);
}

fn span(signals: &[Signal], id: &str) -> (Option<f64>, Option<f64>) {
    let signal = signals
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no {id} in {signals:#?}"));
    (signal.start, signal.end)
}

/// No test file has two signals of one modality at once. Expected values from the code (`findHoles`, `Planner`'s
/// existing signals), not from a Java run: the second head starts where the first ends.
#[test]
fn a_head_waits_for_an_earlier_head() {
    let xml = r#"<fml-apml><fml>
        <performative id="p1" type="trigger-head_nod" start="0.5" end="2" importance="1.0"/>
        <performative id="p2" type="trigger-head_nod" start="1" end="3" importance="1.0"/>
    </fml></fml-apml>"#;
    let signals = plan(
        parse(xml).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut RandomDraw::new(1),
    )
    .unwrap();
    assert_eq!(span(&signals, "p1_0"), (Some(0.5), Some(2.0)));
    assert_eq!(span(&signals, "p2_0"), (Some(2.0), Some(3.0)));
}

/// `SignalProvider.hasSameModality` is false for an existing face: faces never wait (expected from the code).
#[test]
fn faces_never_wait() {
    let xml = r#"<fml-apml><fml>
        <emotion id="e1" type="surprise" start="0.5" end="2" importance="1.0"/>
        <emotion id="e2" type="surprise" start="1" end="3" importance="1.0"/>
    </fml></fml-apml>"#;
    let signals = plan(
        parse(xml).unwrap(),
        &camille(),
        VOICE,
        &mut tts(),
        &mut RandomDraw::new(1),
    )
    .unwrap();
    assert_eq!(span(&signals, "e1_0"), (Some(0.5), Some(2.0)));
    assert_eq!(span(&signals, "e2_0"), (Some(1.0), Some(3.0)));
}

/// Sadness keeps its gesture with probability 0.7 in each of the two combinations that have it (OAC 1 lowered by its
/// qualifier), and its gaze comes with the gesture: all four signals in 0.7 of the requests, no head in 0.3 · 0.7, and
/// head and face only, the short variant of 07, in 0.3 · 0.3.
#[test]
fn sadness_leaves_its_gesture_out_as_often_as_java() {
    let character = camille();
    let intentions = parse(&fml("07-emotion-tristesse")).unwrap();
    let mut draw = RandomDraw::new(7);
    let mut seen = std::collections::BTreeMap::<Vec<&str>, usize>::new();
    const REQUESTS: usize = 4000;
    for _ in 0..REQUESTS {
        let signals = plan(intentions.clone(), &character, VOICE, &mut tts(), &mut draw).unwrap();
        let drawn = signals
            .iter()
            .filter(|s| s.id.starts_with("e1_"))
            .map(|s| s.modality.name())
            .collect();
        *seen.entry(drawn).or_default() += 1;
    }
    let expected = [
        (vec!["head", "face"], 0.09),
        (vec!["gesture", "gaze", "face"], 0.21),
        (vec!["head", "gesture", "gaze", "face"], 0.7),
    ];
    assert_eq!(seen.len(), expected.len(), "{seen:?}");
    for (drawn, probability) in expected {
        let share = seen[&drawn] as f64 / REQUESTS as f64;
        // More than four standard deviations of 4000 requests.
        assert!(
            (share - probability).abs() < 0.03,
            "{drawn:?}: {share}, expected {probability}"
        );
    }
}
