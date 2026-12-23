//! CereProc's side of the trait that needs no library: the SSML it gets, its events as lines, its recordings, and where
//! its files are.

use std::path::{Path, PathBuf};

use greta_tts::cereproc::{Recorder, Replay, VoiceFiles, library_in};
use greta_tts::protocol::Event;
use greta_tts::ssml::key;
use greta_tts::worker::{Synthesis, Synthesizer};

/// A folder of a test, empty.
fn folder(test: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn oui() -> Synthesis {
    Synthesis {
        wav: vec![1, 2, 3, 4],
        events: vec![
            Event::Voice {
                language: "fr-FR".into(),
                rate: 48_000,
            },
            Event::Mark {
                start: 0.0,
                name: "cptk_1".into(),
            },
            Event::Phone {
                start: 0.05,
                end: 0.1310000121593475,
                name: "e@".into(),
            },
        ],
    }
}

/// Says `oui` to everything.
struct Oui;

impl Synthesizer for Oui {
    fn synthesize(&mut self, _: &str, _: &str) -> Result<Synthesis, String> {
        Ok(oui())
    }
}

#[test]
fn its_events_are_lines_that_lose_nothing() {
    let lines: Vec<String> = oui().events.iter().map(Event::line).collect();
    let phone = "phone 0.05 0.1310000121593475 e@";
    assert_eq!(lines, ["voice fr-FR 48000", "mark 0 cptk_1", phone]);
    let read: Option<Vec<Event>> = lines.iter().map(|line| Event::parse(line)).collect();
    assert_eq!(read, Some(oui().events));

    for line in [
        "voice fr-FR",
        "voice fr-FR x",
        "mark 1",
        "phone 1 2",
        "phone 1 x a",
    ] {
        assert_eq!(Event::parse(line), None, "{line}");
    }
}

/// `XMLTree.toString` with its declaration, which AzureTTS takes away.
#[test]
fn it_gets_the_ssml_of_java_whole() {
    let replay = Replay {
        store: PathBuf::new(),
    };
    let java = "\n<speak><prosody rate=\"0.0%\">a <mark name=\"end\"/></prosody></speak>";
    let declaration = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
    assert_eq!(replay.request(java, "v"), format!("{declaration}{java}"));
    let from = Recorder {
        store: PathBuf::new(),
        from: replay,
    };
    assert_eq!(from.request(java, "v"), format!("{declaration}{java}"));
}

#[test]
fn a_recording_is_played_again_for_the_same_voice_and_text() {
    let store = folder("recorder").join("new");
    let mut recorder = Recorder {
        store: store.clone(),
        from: Oui,
    };
    assert_eq!(recorder.synthesize("<a>oui</a>", "fr-FR-X"), Ok(oui()));
    let name = store.join(key("fr-FR-X\n<a>oui</a>"));
    let written = |kind| std::fs::read(name.with_extension(kind)).unwrap();
    assert_eq!(written("wav"), [1, 2, 3, 4]);
    assert_eq!(written("ssml"), b"fr-FR-X\n<a>oui</a>");
    assert!(written("events").ends_with(b" e@\n"));

    let mut replay = Replay {
        store: store.clone(),
    };
    assert_eq!(replay.synthesize("<a>oui</a>", "fr-FR-X"), Ok(oui()));
    let why = replay.synthesize("<a>oui</a>", "fr-FR-Y").unwrap_err();
    assert!(why.starts_with("replay: no recording "), "{why}");
    let why = replay.synthesize("<a>non</a>", "fr-FR-X").unwrap_err();
    assert!(why.ends_with("non"), "{why}");
}

#[test]
fn a_sentence_that_fails_is_not_recorded() {
    let store = folder("not-recorded");
    let mut recorder = Recorder {
        store: store.clone(),
        from: Replay {
            store: store.clone(),
        },
    };
    assert!(recorder.synthesize("<a>oui</a>", "fr-FR-X").is_err());
    assert_eq!(std::fs::read_dir(store).unwrap().count(), 0);
}

/// `CereProcTTS.toCereProcVoicePath`, `toCereProcLicensePath` and `init`.
#[test]
fn its_files_are_where_java_looks() {
    let files = VoiceFiles::in_folder("voices".as_ref(), "fr-FR", "Suzanne");
    let folder = Path::new("voices").join("fr-FR-Suzanne");
    assert_eq!(files.name(), "cerevoice_Suzanne_48k_standard");
    let voice = folder.join("cerevoice_Suzanne_48k_standard.voice");
    assert_eq!(files.voice, voice);
    assert_eq!(files.licence, folder.join("Suzanne.lic"));

    let (system, file) = match std::env::consts::OS {
        "windows" => ("Win64", "cerevoice_eng.dll"),
        "macos" => ("macOS", "libcerevoice_eng.dylib"),
        _ => ("Linux64", "libcerevoice_eng.so"),
    };
    let library = Path::new("libs").join(system).join(file);
    assert_eq!(library_in("libs".as_ref()), library);
}

/// Told before the engine is asked, which only says no.
#[test]
fn what_keeps_a_voice_from_working_is_told() {
    let folder = folder("missing");
    let files = VoiceFiles::in_folder(&folder, "fr-FR", "Suzanne");
    let why = files.missing().unwrap();
    assert_eq!(why, format!("there is no {}", files.voice.display()));
    std::fs::create_dir(files.voice.parent().unwrap()).unwrap();
    std::fs::write(&files.voice, "").unwrap();
    let why = files.missing().unwrap();
    assert_eq!(why, format!("there is no {}", files.licence.display()));
    std::fs::write(&files.licence, "").unwrap();
    assert_eq!(files.missing(), None);
}
