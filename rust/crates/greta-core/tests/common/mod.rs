//! Helpers shared by the fixture tests: the repository, Camille, the replayed TTS, the test FML, and the signals of a
//! recorded loopback BML.
#![allow(dead_code)] // each test binary uses its own part

pub mod bench;
pub mod body;
#[cfg(feature = "cereproc")]
pub mod cereproc;
pub mod face;
pub mod files;
pub mod made_up;

use std::path::PathBuf;
use std::sync::LazyLock;

use greta_core::character::Character;
use greta_tts::worker::Replay;
use roxmltree::{Document, Node};

pub const VOICE: &str = greta_core::speech::DEFAULT_VOICE;

pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// `examples/fake_script.rs`, which `cargo test` builds, unless it is told to run a single file of tests.
pub fn fake_script() -> PathBuf {
    let programs = PathBuf::from(env!("CARGO_BIN_EXE_greta-core"));
    let name = format!("examples/fake_script{}", std::env::consts::EXE_SUFFIX);
    let path = programs.with_file_name(name);
    let hint = "cargo build -p greta-core --example fake_script";
    assert!(path.is_file(), "no {}: {hint}", path.display());
    path
}

/// Read once for all the tests of a program.
pub fn camille() -> Character {
    static CAMILLE: LazyLock<Character> = LazyLock::new(|| {
        Character::load(
            &repo().join("bin"),
            "Common/Data/characters/Camille_deterministic.ini".as_ref(),
        )
        .unwrap()
    });
    CAMILLE.clone()
}

/// The one that a live capture was made with: the ini that `GRETA_CHARACTER` names, relative to `bin`, else Camille.
pub fn character() -> Character {
    match std::env::var_os("GRETA_CHARACTER") {
        Some(ini) => Character::load(&repo().join("bin"), ini.as_ref()).unwrap(),
        None => camille(),
    }
}

/// Where `fml` and `tts` look: `tests/`, or what `examples/made_up_voice.rs` wrote into the folder `GRETA_CORPUS`.
fn corpus() -> PathBuf {
    std::env::var_os("GRETA_CORPUS").map_or_else(|| repo().join("tests"), PathBuf::from)
}

pub fn tts() -> Replay {
    Replay {
        store: corpus().join("tts"),
    }
}

pub fn fml(name: &str) -> String {
    let file = corpus().join("fml").join(format!("{name}.xml"));
    files::as_sent(&std::fs::read(file).unwrap())
}

/// One signal of a recorded BML.
#[derive(Debug)]
pub struct Recorded {
    pub id: String,
    pub modality: String,
    /// The lexicon shape: `<reference>`, or `faceexp=` + the face's lexeme; none for a gaze (lost by the loopback).
    pub shape: Option<String>,
    pub times: Vec<(String, f64)>,
    /// intensity, SPC, TMP, FLD, PWR, REP; a face has only its amount (intensity).
    pub expressivity: Vec<(String, f64)>,
}

pub fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

pub fn number(text: &str) -> f64 {
    text.trim()
        .parse()
        .unwrap_or_else(|_| panic!("not a number: {text:?}"))
}

pub fn recorded(bml: &str) -> Vec<Recorded> {
    let document = Document::parse(bml).unwrap();
    let mut signals = Vec::new();
    for node in document.root_element().children().filter(Node::is_element) {
        let modality = node.tag_name().name().to_string();
        let times = ["start", "end", "ready", "relax"]
            .iter()
            .filter(|_| modality != "speech")
            .filter_map(|name| node.attribute(*name).map(|v| (name.to_string(), number(v))))
            .collect();
        let mut shape = None;
        let mut expressivity = Vec::new();
        if modality == "face" {
            shape = child(node, "lexeme")
                .and_then(|l| l.attribute("lexeme"))
                .map(|l| format!("faceexp={l}"));
            expressivity.push((
                "intensity".to_string(),
                number(node.attribute("amount").unwrap()),
            ));
        } else if let (false, Some(description)) =
            (modality == "speech", child(node, "description"))
        {
            shape = child(description, "reference")
                .and_then(|r| r.text())
                .map(str::to_string);
            for name in [
                "intensity",
                "SPC.value",
                "TMP.value",
                "FLD.value",
                "PWR.value",
                "REP.value",
            ] {
                let value = child(description, name).and_then(|v| v.text()).unwrap();
                expressivity.push((name.to_string(), number(value)));
            }
        }
        let id = node.attribute("id").unwrap().to_string();
        signals.push(Recorded {
            id,
            modality,
            shape,
            times,
            expressivity,
        });
    }
    signals
}
