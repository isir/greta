//! The engine, driven as Java drives it, on the pretend one of `examples/pretend_engine.rs`: there is no real one for
//! every system, and none in the repository's tests.

use std::path::{Path, PathBuf};
use std::process::Command;

use greta_tts_cereproc_sys::{Engine, Item, Kind};

/// `examples/pretend_engine.rs`, which `cargo test` builds, unless it is told to run a single file of tests. It is in
/// `target/debug/examples`; this program is one folder below `target/debug`, or since cargo 1.100 four.
fn library() -> PathBuf {
    let file = Path::new("examples").join(libloading::library_filename("pretend_engine"));
    let tests = std::env::current_exe().unwrap();
    let mut places = tests.ancestors().map(|folder| folder.join(&file));
    let hint = "cargo build -p greta-tts-cereproc-sys --example pretend_engine";
    let found = places.find(|path| path.is_file());
    found.unwrap_or_else(|| panic!("no {} above {}: {hint}", file.display(), tests.display()))
}

/// A folder with a voice for the pretend engine, gone when it is dropped.
struct Voice(PathBuf);

impl Voice {
    fn new(test: &str) -> Voice {
        let voice = Voice(Path::new(env!("CARGO_TARGET_TMPDIR")).join(test));
        let folder = voice.folder();
        std::fs::create_dir_all(&folder).unwrap();
        for file in [voice.file(), voice.licence(), folder.join("calls.log")] {
            std::fs::write(file, "").unwrap();
        }
        voice
    }

    fn folder(&self) -> PathBuf {
        self.0.join("fr-FR-Suzanne")
    }

    fn file(&self) -> PathBuf {
        self.folder().join("cerevoice_Suzanne_48k_standard.voice")
    }

    fn licence(&self) -> PathBuf {
        self.folder().join("Suzanne.lic")
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.folder().join("calls.log")).unwrap()
    }

    fn engine(&self) -> Engine {
        let mut engine = Engine::open(&library()).unwrap();
        assert_eq!(engine.load(&self.file(), &self.licence()), Ok(true));
        engine
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn it_loads_a_voice_as_java_does_and_tells_what_it_is() {
    let voice = Voice::new("loads");
    let engine = voice.engine();
    assert_eq!(engine.rate(), 48_000);
    assert_eq!(engine.language(), "fr-FR");
    let file = "cerevoice_Suzanne_48k_standard.voice";
    assert_eq!(
        voice.calls(),
        format!("load {file} there=true as_java=true\n")
    );
}

#[test]
fn a_voice_that_the_engine_refuses_is_not_loaded() {
    let voice = Voice::new("refuses");
    let mut engine = Engine::open(&library()).unwrap();
    std::fs::remove_file(voice.licence()).unwrap();
    assert_eq!(engine.load(&voice.file(), &voice.licence()), Ok(false));
    let why = engine.speak("<speak>oui</speak>").unwrap_err();
    assert_eq!(why, "CereProc has no voice");
}

#[test]
fn it_says_the_sounds_words_and_marks_of_a_text() {
    let voice = Voice::new("says");
    let ssml = "<speak>ab<mark name=\"tm1\"/> unspeakable <break time=\"10ms\"/></speak>";
    let said = voice.engine().speak(ssml).unwrap();
    let item = |kind, start, end, name: &str| Item {
        kind,
        start,
        end,
        name: name.into(),
    };
    // The pretend engine's own idea of these letters.
    let expected = [
        item(Kind::Mark, 0.0, 0.0, "cptk_1"),
        item(Kind::Phone, 0.0, 0.05, "sil"),
        item(Kind::Phone, 0.05, 0.13, "rr"),
        item(Kind::Phone, 0.13, 0.227, "KK"),
        item(Kind::Word, 0.05, 0.227, "ab"),
        item(Kind::Mark, 0.227, 0.227, "tm1"),
        item(Kind::Error, 0.227, 0.227, "no such word"),
        item(Kind::Word, 0.227, 0.227, "unspeakable"),
        item(Kind::Phone, 0.227, 0.237, "sil"),
        item(Kind::Phone, 0.237, 0.317, "sil"),
    ];
    assert_eq!(said.items, expected);
    assert_eq!(said.samples.len(), 317 * 48);
    assert_eq!(said.samples[..4], [-10005, -2086, 5833, -6259]);
    assert!(voice.calls().ends_with(&format!("speak {ssml}\n")));
}

#[test]
fn it_speaks_again_and_again() {
    let voice = Voice::new("again");
    let mut engine = voice.engine();
    let first = engine.speak("<speak>oui</speak>").unwrap();
    assert_eq!(engine.speak("<speak></speak>").unwrap().samples, []);
    assert_eq!(engine.speak("<speak>oui</speak>").unwrap(), first);
}

/// JNI's own way with characters beyond U+FFFF, and Java's length, which is not that of what JNI gives.
#[test]
fn an_emoji_costs_the_end_of_the_text_as_in_java() {
    let voice = Voice::new("emoji");
    voice.engine().speak("<speak>oui 😀</speak>").unwrap();
    let calls = voice.calls();
    let heard = calls.trim_end().rsplit_once('\n').unwrap().1;
    assert!(heard.starts_with("speak <speak>oui "), "{heard}");
    assert!(heard.ends_with("</spea"), "{heard}");
    assert!(!heard.contains('😀'), "{heard}");
}

#[test]
fn an_exception_or_no_answer_is_an_error() {
    let voice = Voice::new("errors");
    let mut engine = voice.engine();
    let why = engine.speak("<speak>exception</speak>").unwrap_err();
    let exception = "java/lang/NullPointerException: it did not want to";
    assert_eq!(why, format!("CereProc: {exception}"));
    let why = engine.speak("<speak>refused</speak>").unwrap_err();
    assert_eq!(why, "CereProc gave no answer for this text");
    assert!(engine.speak("<speak>oui</speak>").is_ok(), "after errors");
}

#[test]
fn a_file_that_is_no_library_or_another_one_is_an_error() {
    let voice = Voice::new("library");
    let why = Engine::open(&voice.file()).err().unwrap();
    let file = voice.file().display().to_string();
    assert!(why.starts_with(&format!("cannot load {file}: ")), "{why}");

    let system = match std::env::consts::OS {
        "windows" => "kernel32.dll",
        "macos" => "/usr/lib/libSystem.B.dylib",
        _ => "libc.so.6",
    };
    let why = Engine::open(Path::new(system)).err().unwrap();
    let hint = format!("{system} is not CereProc's library for Java: ");
    assert!(why.starts_with(&hint), "{why}");
    assert!(why.contains("CPRCEN_1engine_1new"), "{why}");
}

/// Run by the next test, since it ends the program.
#[test]
#[ignore = "ends the program"]
fn foreign() {
    let voice = Voice::new("foreign");
    let _ = voice.engine().speak("<speak>foreign</speak>");
}

/// The first thing to know if the real library wants more of Java than expected.
#[test]
fn a_function_of_java_that_is_not_there_is_named_before_the_end() {
    let tests = std::env::current_exe().unwrap();
    let run = Command::new(tests)
        .args(["--ignored", "--exact", "foreign", "--nocapture"])
        .output()
        .unwrap();
    let told = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success());
    assert!(told.contains("JNI function 10,"), "{told}"); // GetSuperclass
}
