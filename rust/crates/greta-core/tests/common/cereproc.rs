//! The pretend engine (`greta-tts-cereproc-sys/examples/pretend_engine.rs`) and a voice for it, in folders like Java's.

use std::path::{Path, PathBuf};

use greta_tts::cereproc::{VoiceFiles, library_in};

/// The folders of `Greta.ini`: `libs` and `voices`. Gone when it is dropped.
pub struct Pretend {
    pub folder: PathBuf,
    pub library: PathBuf,
    pub files: VoiceFiles,
}

impl Pretend {
    pub fn new(test: &str, language: &str, name: &str) -> Pretend {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cereproc-{test}"));
        let _ = std::fs::remove_dir_all(&folder);
        let library = library_in(&folder.join("libs"));
        std::fs::create_dir_all(library.parent().unwrap()).unwrap();
        std::fs::copy(built(), &library).unwrap();
        let files = VoiceFiles::in_folder(&folder.join("voices"), language, name);
        std::fs::create_dir_all(files.voice.parent().unwrap()).unwrap();
        let pretend = Pretend {
            folder,
            library,
            files,
        };
        for file in [&pretend.files.voice, &pretend.files.licence, &pretend.log()] {
            std::fs::write(file, "").unwrap();
        }
        pretend
    }

    fn log(&self) -> PathBuf {
        self.files.voice.with_file_name("calls.log")
    }

    /// The calls since the last time.
    pub fn calls(&self) -> String {
        let calls = std::fs::read_to_string(self.log()).unwrap();
        std::fs::write(self.log(), "").unwrap();
        calls
    }
}

impl Drop for Pretend {
    fn drop(&mut self) {
        // On Windows a library that is loaded stays.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// `cargo test` builds it, unless it is told to run a single file of tests.
fn built() -> PathBuf {
    let (before, after) = (std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let name = format!("examples/{before}pretend_cereproc{after}");
    let path = PathBuf::from(env!("CARGO_BIN_EXE_greta-core")).with_file_name(name);
    let hint = "cargo build -p greta-core --example pretend_cereproc";
    assert!(path.is_file(), "no {}: {hint}", path.display());
    path
}
