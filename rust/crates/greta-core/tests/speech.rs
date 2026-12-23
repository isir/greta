//! Speech through the TTS, against what Java sent to its worker (`greta-tts/tests/fixtures/requests.bin`), the
//! SSML Java builds (`tests/fixtures/ssml/`), the audio it played (`tests/fixtures/java/`) and `AzureTTS.compute`.

mod common;

use std::io::Cursor;
use std::path::{Path, PathBuf};

use greta_core::fml::{Body, Speech, parse};
use greta_core::speech::{Phoneme, Sound, Spoken, lasting, speak, ssml_of};
use greta_tts::protocol::{Event, Next, read_request};
use greta_tts::worker::{Replay, Synthesis, Synthesizer};
use sha2::{Digest, Sha256};

const VOICE: &str = "en-GB-AdaMultilingualNeural";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn speeches_of_xml(xml: &str) -> Vec<Speech> {
    parse(xml)
        .unwrap()
        .into_iter()
        .filter_map(|intention| match intention.body {
            Body::Speech(speech) => Some(speech),
            _ => None,
        })
        .collect()
}

fn speeches(file: &str) -> Vec<Speech> {
    speeches_of_xml(&std::fs::read_to_string(repo().join("tests/fml").join(file)).unwrap())
}

fn fml_files() -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(repo().join("tests/fml"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".xml"))
        .collect();
    files.sort();
    files
}

fn replay() -> Replay {
    Replay {
        store: repo().join("tests/tts"),
    }
}

/// The 17 requests of one Greta run: the readiness check plays 01, then the 16 files in order (10 has no speech, 12
/// two).
#[test]
fn ssml_matches_java_traffic() {
    let mut expected = vec![speeches("01-salutation.xml").remove(0)];
    for file in fml_files() {
        expected.extend(speeches(&file));
    }
    let traffic = repo().join("rust/crates/greta-tts/tests/fixtures/requests.bin");
    let mut input = Cursor::new(std::fs::read(traffic).unwrap());
    let mut count = 0;
    while let Next::Request(request) = read_request(&mut input).unwrap() {
        let speech = &expected[count];
        count += 1;
        assert_eq!(request.voice, VOICE);
        assert_eq!(
            String::from_utf8(request.body).unwrap(),
            ssml_of(speech),
            "request {count} ({})",
            speech.id
        );
    }
    assert_eq!(count, 17);
    assert_eq!(count, expected.len());
}

/// What Greta's own `Speech.toSSML` gives for an ampersand, quotes, brackets and an `L` boundary.
#[test]
fn ssml_escapes_like_java() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ssml");
    for name in ["special", "emoji"] {
        let read = |kind| std::fs::read_to_string(dir.join(name).with_extension(kind)).unwrap();
        let speech = speeches_of_xml(&read("xml")).remove(0);
        assert_eq!(ssml_of(&speech), read("ssml"));
    }
}

/// Pitch accents: the SSML of every speech of `accents.xml`, one after the other, as Greta's own classes write it.
#[test]
fn accents_reach_the_voice_as_in_java() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ssml");
    let speeches = speeches_of_xml(&std::fs::read_to_string(dir.join("accents.xml")).unwrap());
    let java = std::fs::read_to_string(dir.join("accents.ssml")).unwrap();
    let java: Vec<&str> = java.lines().skip(1).collect();
    assert_eq!(speeches.len(), java.len());
    for (speech, java) in speeches.iter().zip(java) {
        assert_eq!(ssml_of(speech), format!("\n{java}"), "{}", speech.id);
    }
}

/// The Java fixture of the first pass of `file`: audio size and SHA-256 of the whole request.
fn java_audio(file: &str) -> (u64, String) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/fixtures/java/{}-1.json", &file[..2]));
    let trace: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    (
        trace["audio_bytes"].as_u64().unwrap(),
        trace["audio_sha256"].as_str().unwrap().to_string(),
    )
}

/// The 15 spoken files: the same audio bytes as Java played, and the duration of `Audio.getDuration()`.
#[test]
fn durations_match_java() {
    let mut spoken_files = 0;
    for file in fml_files() {
        let speeches = speeches(&file);
        if speeches.is_empty() {
            continue;
        }
        spoken_files += 1;
        let spoken: Vec<Spoken> = speeches
            .iter()
            .map(|speech| speak(speech, VOICE, &mut replay()).unwrap())
            .collect();
        let audio: Vec<u8> = spoken.iter().flat_map(|s| s.wav.iter().copied()).collect();
        let (bytes, sha256) = java_audio(&file);
        assert_eq!(audio.len() as u64, bytes, "{file}");
        let digest: String = Sha256::digest(&audio)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(digest, sha256, "{file}");
        if let [one] = spoken.as_slice() {
            assert_eq!(one.duration, (bytes / 32) as f64 / 1000.0, "{file}");
        }
    }
    assert_eq!(spoken_files, 15);
}

/// Returns the same synthesis whatever it is asked.
struct Canned(Synthesis);

impl Synthesizer for Canned {
    fn synthesize(&mut self, _ssml: &str, _voice: &str) -> Result<Synthesis, String> {
        Ok(self.0.clone())
    }
}

fn bookmark(name: &str, offset_ms: f64) -> Event {
    Event::Bookmark {
        name: name.to_string(),
        offset_ms,
    }
}

fn three_marks() -> Speech {
    let xml = r#"<fml-apml><bml><speech id="s1"><tm id="tm1"/>Hello <tm id="tm2"/>there<tm id="tm3"/></speech></bml></fml-apml>"#;
    speeches_of_xml(xml).remove(0)
}

fn marks(spoken: &Spoken) -> Vec<(&str, f64)> {
    spoken
        .marks
        .iter()
        .map(|(name, at)| (name.as_str(), *at))
        .collect()
}

/// `AzureTTS.java:340-368`, `:554-648`: bookmark names are ignored; sorted by time, the n-th bookmark sets the n-th
/// marker of `[start, tm…, end]` after `start`; a last bookmark at the audio's duration is added; extra ones are
/// dropped.
#[test]
fn marks_by_position() {
    let events = vec![
        bookmark("zz", 300.0),
        Event::Viseme {
            offset_ms: 0.0,
            id: 1,
        },
        bookmark("a", 100.0),
        bookmark("b", 200.0),
        bookmark("c", 400.0),
    ];
    let mut tts = Canned(Synthesis {
        wav: vec![0; 16_000],
        events,
    });
    let spoken = speak(&three_marks(), VOICE, &mut tts).unwrap();
    assert_eq!(spoken.duration, 0.5);
    assert_eq!(
        marks(&spoken),
        [("tm1", 0.1), ("tm2", 0.2), ("tm3", 0.3), ("end", 0.4)]
    );
}

/// With too few bookmarks, the added one at the duration fills the next marker; the end is the latest time set; the
/// markers after stay without value.
#[test]
fn missing_bookmarks_take_the_duration_once() {
    let mut tts = Canned(Synthesis {
        wav: vec![0; 6_400],
        events: vec![bookmark("tm1", 100.0)],
    });
    let spoken = speak(&three_marks(), VOICE, &mut tts).unwrap();
    assert_eq!(spoken.duration, 0.2);
    assert_eq!(marks(&spoken), [("tm1", 0.1), ("tm2", 0.2), ("end", 0.2)]);
}

/// `Audio.getDurationMillis`: `(long)(bytes / 32.0)` ms, WAV header included.
#[test]
fn duration_truncates_to_the_millisecond() {
    let mut tts = Canned(Synthesis {
        wav: vec![0; 3_231],
        events: vec![],
    });
    assert_eq!(
        speak(&three_marks(), VOICE, &mut tts).unwrap().duration,
        0.1
    );
}

#[test]
fn missing_recording_is_an_error_not_a_panic() {
    let mut tts = Replay {
        store: Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-store"),
    };
    let error = speak(&three_marks(), VOICE, &mut tts).unwrap_err();
    assert!(error.contains("no recording"), "{error}");
}

fn viseme(offset_ms: f64, id: u32) -> Event {
    Event::Viseme { offset_ms, id }
}

fn phoneme(sound: &str, duration: f64) -> Phoneme {
    Phoneme {
        sound: Sound::named(sound).unwrap(),
        duration,
    }
}

/// `AzureTTS.compute` and `trimUnprocessedEventsBuffer`: one phoneme per viseme, lasting until the next viseme (in
/// time order) or the end of the audio; `PhonemSequence.getDuration` sums them.
#[test]
fn phonemes_last_from_viseme_to_viseme() {
    let events = vec![
        viseme(100.0, 21),
        bookmark("tm1", 50.0),
        viseme(0.0, 0),
        viseme(250.0, 1),
    ];
    let mut tts = Canned(Synthesis {
        wav: vec![0; 16_000],
        events,
    });
    let spoken = speak(&three_marks(), VOICE, &mut tts).unwrap();
    assert_eq!(
        spoken.phonemes,
        [
            phoneme("pause", 0.1 - 0.0),
            phoneme("p", 0.25 - 0.1),
            phoneme("a1", 0.5 - 0.25)
        ]
    );
    assert_eq!(
        lasting(&spoken.phonemes),
        0.0 + (0.1 - 0.0) + (0.25 - 0.1) + (0.5 - 0.25)
    );
}

/// Fewer than 3 phonemes: pauses of `0.1f` are added (`AzureTTS.java:410-418`).
#[test]
fn fewer_than_three_phonemes_get_pauses() {
    let mut tts = Canned(Synthesis {
        wav: vec![0; 16_000],
        events: vec![viseme(100.0, 1)],
    });
    let spoken = speak(&three_marks(), VOICE, &mut tts).unwrap();
    let pause = f64::from(0.1f32);
    assert_eq!(
        spoken.phonemes,
        [
            phoneme("a1", 0.5 - 0.1),
            phoneme("pause", pause),
            phoneme("pause", pause)
        ]
    );
    assert_eq!(lasting(&spoken.phonemes), 0.0 + (0.5 - 0.1) + pause + pause);
}

/// `AzureTTSConstants`, then `ClientPhoneme`, then `h` turned into `a`.
#[test]
fn every_viseme_has_its_phoneme() {
    let expected = "pause a1 a o e e y w o a o a a r l s SS th f d k p";
    let of_viseme: Vec<&str> = (0..22)
        .map(|id| Sound::of_viseme(id).unwrap().name())
        .collect();
    assert_eq!(of_viseme.join(" "), expected);
    assert_eq!(Sound::of_viseme(22), None);
}

/// `Phoneme.PhonemeType` tells `e1` from `E1`, `s` from `SS`.
#[test]
fn sounds_have_javas_names() {
    let java =
        "pause a1 a e1 e E1 i1 i o1 o O1 u1 u y b c d f g h k l m n p q r s t v w z SS tS th";
    let names: Vec<&str> = Sound::ALL.iter().map(|sound| sound.name()).collect();
    assert_eq!(names.join(" "), java);
    for sound in Sound::ALL {
        assert_eq!(Sound::named(sound.name()), Some(sound));
    }
    assert_eq!(Sound::named("ss"), None);
}

/// Every sentence of the test FML gives the phonemes that Java's realizer got (`tests/fixtures/face/pass1.keys`).
#[test]
fn the_test_sentences_have_javas_phonemes() {
    let java = common::face::session("pass1");
    let mut java = java.iter().flat_map(|request| {
        let name = &request.name;
        request
            .phonemes
            .iter()
            .map(move |(_, sounds)| (name, sounds))
    });
    let mut compared = 0;
    for file in fml_files() {
        for speech in speeches(&file) {
            let spoken = speak(&speech, VOICE, &mut replay()).unwrap();
            let (request, expected) = java.next().unwrap();
            assert_eq!(request[..2], file[..2]);
            let expected: Vec<Phoneme> = expected
                .iter()
                .map(|(sound, duration)| phoneme(sound, *duration))
                .collect();
            assert_eq!(spoken.phonemes, expected, "{file}");
            compared += 1;
        }
    }
    assert_eq!((compared, java.next()), (16, None));
}

/// Java would stop with a null pointer; here the sentence is not spoken, as when its synthesis fails.
#[test]
fn an_unknown_viseme_is_an_error() {
    let mut tts = Canned(Synthesis {
        wav: vec![0; 16_000],
        events: vec![viseme(0.0, 0), viseme(100.0, 22)],
    });
    let error = speak(&three_marks(), VOICE, &mut tts).unwrap_err();
    assert!(error.contains("viseme 22"), "{error}");
}
