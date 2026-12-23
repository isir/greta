//! Who speaks, by the environment and what there is.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use greta_core::voice::{Speaker, choose};
use greta_tts::cereproc::{VoiceFiles, library_in};

/// A checkout with no more than `Greta.ini`, and what one chooses in it for a character with the voice Suzanne.
struct Checkout(PathBuf);

impl Checkout {
    fn new(test: &str) -> Checkout {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("voice-{test}"));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("bin")).unwrap();
        let ini = "CEREPROC_DEPENDENCIES_PATH = /libs/\nCEREPROC_VOICES_PATH = /voices/\n";
        std::fs::write(folder.join("bin/Greta.ini"), ini).unwrap();
        Checkout(folder)
    }

    fn library(&self) -> PathBuf {
        library_in(&self.0.join("bin/libs"))
    }

    fn files(&self) -> VoiceFiles {
        VoiceFiles::in_folder(&self.0.join("bin/voices"), "fr-FR", "Suzanne")
    }

    #[cfg(feature = "cereproc")]
    fn put(&self, file: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }

    fn choose(&self, environment: &[(&str, &str)]) -> Result<Speaker, String> {
        let get = |name: &str| {
            let mut set = environment.iter().filter(|(set, _)| *set == name);
            set.next().map(|(_, value)| OsString::from(value))
        };
        choose(&get, &self.0, ("fr-FR", "Suzanne"))
    }

    fn cereproc(&self) -> Speaker {
        Speaker::CereProc {
            library: self.library(),
            files: self.files(),
            record: None,
        }
    }
}

const WORKER: (&str, &str) = ("GRETA_TTS_WORKER", "a-worker");
const REPLAY: (&str, &str) = ("GRETA_TTS_REPLAY", "recorded");

#[test]
fn without_cereproc_it_is_as_before() {
    let checkout = Checkout::new("before");
    for tts in [None, Some(("GRETA_TTS", "azure"))] {
        let with = |more: &[(&str, &str)]| {
            let environment: Vec<(&str, &str)> = tts.iter().chain(more).copied().collect();
            checkout.choose(&environment).unwrap()
        };
        let Speaker::Worker { program, named } = with(&[]) else {
            panic!("no worker");
        };
        assert!(!named, "{program:?}");
        let Speaker::Worker { program, named } = with(&[WORKER, REPLAY]) else {
            panic!("no worker");
        };
        assert_eq!((program.path, named), ("a-worker".into(), true));
        let store = checkout.0.join("recorded");
        assert_eq!(with(&[REPLAY]), Speaker::Replay { store });
    }
}

/// Both files are needed. A licence that is missing is told when the voice is opened: it is not a reason to send the
/// text to Azure.
#[cfg(feature = "cereproc")]
#[test]
fn cereproc_speaks_when_it_is_there() {
    let checkout = Checkout::new("there");
    let is_cereproc = |environment: &[(&str, &str)]| {
        let speaker = checkout.choose(environment).unwrap();
        matches!(speaker, Speaker::CereProc { .. })
    };
    checkout.put(&checkout.library());
    assert!(!is_cereproc(&[]));
    checkout.put(&checkout.files().voice);
    assert_eq!(checkout.choose(&[]), Ok(checkout.cereproc()));
    std::fs::remove_file(checkout.library()).unwrap();
    assert!(!is_cereproc(&[]));

    checkout.put(&checkout.library());
    for asked in [WORKER, REPLAY, ("GRETA_TTS", "azure")] {
        assert!(!is_cereproc(&[asked]), "{asked:?}");
    }
}

#[test]
fn cereproc_can_be_asked_for() {
    let checkout = Checkout::new("asked");
    let asked = ("GRETA_TTS", "cereproc");
    assert_eq!(checkout.choose(&[asked]), Ok(checkout.cereproc()));
    assert_eq!(checkout.choose(&[asked, WORKER]), Ok(checkout.cereproc()));
    let store = checkout.0.join("recorded");
    let files = checkout.files();
    let replay = Speaker::CereProcReplay { store, files };
    assert_eq!(checkout.choose(&[asked, REPLAY]), Ok(replay));

    // Relative to the checkout, or not.
    let neural = std::path::absolute("cerevoice_Suzanne_24k_cerewave.voice").unwrap();
    let elsewhere = [
        asked,
        ("CEREPROC_SDK_DIR", "sdk"),
        ("CEREPROC_VOICE", neural.to_str().unwrap()),
        ("CEREPROC_LICENSE", "Suzanne.lic"),
        ("GRETA_TTS_RECORD", "new"),
    ];
    let library = checkout.library();
    let expected = Speaker::CereProc {
        library: checkout.0.join("sdk").join(library.file_name().unwrap()),
        files: VoiceFiles {
            voice: neural.clone(),
            licence: checkout.0.join("Suzanne.lic"),
        },
        record: Some(checkout.0.join("new")),
    };
    assert_eq!(checkout.choose(&elsewhere), Ok(expected));
}

#[test]
fn another_word_is_an_error() {
    let why = Checkout::new("word").choose(&[("GRETA_TTS", "cereprok")]);
    let why = why.unwrap_err();
    assert!(why.contains("cereprok") && why.contains("azure"), "{why}");
}
