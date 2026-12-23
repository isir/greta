//! CereProc against Java's own module: both speak the same sentences on the pretend engine
//! (`tests/fixtures/cereproc/record.sh`).

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::cereproc::Pretend;
use common::repo;
use greta_core::fml::{Body, Speech, parse};
use greta_core::speech::{Spoken, speak};
use greta_tts::cereproc::{Recorder, Replay, Voice, VoiceFiles, library_in};
use sha2::{Digest, Sha256};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cereproc")
}

fn speeches(file: &Path) -> Vec<Speech> {
    let bodies = parse(&std::fs::read_to_string(file).unwrap()).unwrap();
    let bodies = bodies.into_iter().map(|intention| intention.body);
    bodies
        .filter_map(|body| match body {
            Body::Speech(speech) => Some(speech),
            _ => None,
        })
        .collect()
}

/// The sentences that `record.sh` has every voice say.
fn sentences() -> Vec<Speech> {
    speeches(&fixtures().join("sentences.xml"))
}

/// What Java made of a speech: the lines of its recording by their first word.
type Java = BTreeMap<String, Vec<String>>;

fn recorded(voice: &str) -> (String, Vec<Java>) {
    read(&fixtures().join(format!("{voice}.tsv")))
}

/// What Java did before the first speech, and what it made of each.
fn read(recording: &Path) -> (String, Vec<Java>) {
    let text = std::fs::read_to_string(recording).unwrap();
    let (open, speeches) = text.split_once("speech\t").unwrap_or((&text, ""));
    let speeches = speeches.split("\nspeech\t").filter(|s| !s.is_empty());
    let speeches = speeches.map(|speech| {
        let lines = speech.lines().skip(1).map(|line| {
            let mut parts = line.split('\t').map(str::to_string);
            (parts.next().unwrap(), parts.collect())
        });
        lines.collect()
    });
    (open.to_string(), speeches.collect())
}

/// The columns `name=value` of Java's; those without a value were never set.
fn values(columns: &[String]) -> Vec<(String, f64)> {
    let columns = columns.iter().map(|column| column.split_once('=').unwrap());
    let set = columns.filter(|(_, value)| *value != "none");
    set.map(|(name, value)| (name.to_string(), value.parse().unwrap()))
        .collect()
}

fn assert_as_java(spoken: &Spoken, java: &Java, of: &str) {
    let mut marks = vec![("start".to_string(), 0.0)];
    marks.extend(spoken.marks.iter().cloned());
    assert_eq!(marks, values(&java["marks"]), "{of}");
    let phonemes = spoken.phonemes.iter();
    let phonemes: Vec<(String, f64)> = phonemes
        .map(|phoneme| (phoneme.sound.name().to_string(), phoneme.duration))
        .collect();
    assert_eq!(phonemes, values(&java["phonemes"]), "{of}");
    let sum = Sha256::digest(&spoken.wav);
    let sum: String = sum.iter().map(|byte| format!("{byte:02x}")).collect();
    let audio = [
        format!(
            "PCM_SIGNED {:?} Hz, 16 bit, mono, 2 bytes/frame, little-endian",
            f64::from(spoken.rate)
        ),
        spoken.wav.len().to_string(),
        format!("{:?}", spoken.duration),
        sum,
    ];
    assert_eq!(audio[..], java["audio"], "{of}");
}

/// Has the voice of `recording` say `speeches`; those that Java's module failed on are an error. How many are not.
fn compare(recording: &str, name: &str, speeches: &[Speech]) -> usize {
    let pretend = Pretend::new(recording, recording, name);
    let mut voice = Voice::open(&pretend.library, &pretend.files).unwrap();
    let (open, java) = recorded(recording);
    // Java loads it, lets it go, and loads it again.
    let loaded = format!("open\t{}", pretend.calls());
    assert_eq!(open, loaded.repeat(2));
    assert_eq!(speeches.len(), java.len());
    let mut compared = 0;
    for (speech, java) in speeches.iter().zip(&java) {
        let of = format!("{recording}, {speech:?}");
        let spoken = speak(speech, "", &mut voice);
        let heard = java.get("heard").map(|heard| heard.join("\t") + "\n");
        assert_eq!(pretend.calls(), heard.clone().unwrap_or_default(), "{of}");
        if heard.is_none() {
            assert!(spoken.is_err(), "{of}");
            continue;
        }
        assert_as_java(&spoken.unwrap(), java, &of);
        compared += 1;
    }
    compared
}

/// The sentences and all the test FML, as `record.sh` has a French voice, and one by hand, say them.
fn all_sentences() -> Vec<Speech> {
    let mut all = sentences();
    let mut files: Vec<PathBuf> = std::fs::read_dir(repo().join("tests/fml"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "xml"))
        .collect();
    files.sort();
    all.extend(files.iter().flat_map(|file| speeches(file)));
    all
}

#[test]
fn a_french_voice_says_the_test_sentences_as_java_does() {
    assert_eq!(compare("fr-FR", "Suzanne", &all_sentences()), 9 + 16);
}

/// With the real engine, on a computer that has one: `rust/README.md`, "CereProc".
#[test]
#[ignore = "needs CereProc, and what Java made of it"]
fn a_real_voice_says_the_test_sentences_as_java_does() {
    let set =
        |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("no {name}")));
    let files = VoiceFiles {
        voice: set("CEREPROC_VOICE"),
        licence: set("CEREPROC_LICENSE"),
    };
    let library = library_in(Path::new(""));
    let library = set("CEREPROC_SDK_DIR").join(library.file_name().unwrap());
    let mut voice = Voice::open(&library, &files).unwrap();
    let (_, java) = read(&set("GRETA_CEREPROC_JAVA"));
    let speeches = all_sentences();
    assert_eq!(speeches.len(), java.len());
    let mut compared = 0;
    for (speech, java) in speeches.iter().zip(&java) {
        match speak(speech, "", &mut voice) {
            Ok(spoken) => {
                assert_as_java(&spoken, java, &speech.id);
                compared += 1;
            }
            // Where Java's module fails, or plays 0.002 s of zeros.
            Err(why) => println!("{}: {why}; Java: {:?}", speech.id, java["audio"]),
        }
    }
    println!("{compared} of {} sentences are as Java's", speeches.len());
    assert!(compared > 20);
}

/// Each has its table, American English that of British; Spanish has none, and no phonemes.
#[test]
fn other_languages_have_the_phonemes_of_java() {
    for (language, name) in [
        ("en-GB", "Sarah"),
        ("en-US", "Hannah"),
        ("de-DE", "Gudrun"),
        ("es-ES", "Sara"),
    ] {
        assert_eq!(compare(language, name, &sentences()), 9, "{language}");
    }
}

/// Java would take Sarah, but lets her go again and is mute (`missing.tsv`), or is not even made (`unset.tsv`).
#[test]
fn a_voice_that_is_not_there_is_an_error() {
    let (_, mute) = recorded("missing");
    assert!(mute.iter().all(|speech| !speech.contains_key("heard")));
    assert!(recorded("unset").0.contains("broken\t"));

    let pretend = Pretend::new("missing", "fr-FR", "Nobody");
    std::fs::remove_file(&pretend.files.licence).unwrap();
    let why = Voice::open(&pretend.library, &pretend.files).err().unwrap();
    assert!(why.contains("Nobody.lic"), "{why}");
}

#[test]
fn a_recording_is_heard_as_the_voice_was() {
    let pretend = Pretend::new("recording", "fr-FR", "Suzanne");
    let store = pretend.folder.join("recorded");
    let mut recorder = Recorder {
        store: store.clone(),
        from: Voice::open(&pretend.library, &pretend.files).unwrap(),
    };
    let mut replay = Replay { store };
    for speech in &sentences()[..9] {
        let spoken = speak(speech, "Suzanne", &mut recorder).unwrap();
        assert_eq!(speak(speech, "Suzanne", &mut replay), Ok(spoken));
    }
}
