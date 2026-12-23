//! Who speaks: chosen by the environment and by what there is.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use greta_tts::cereproc::{VoiceFiles, library_in};
use greta_tts::process::Program;
use greta_tts::worker::store_from_env;

use crate::character::read_ini;

#[derive(Debug, Clone, PartialEq)]
pub enum Speaker {
    /// A program that speaks: the one that `GRETA_TTS_WORKER` has `named`, else Greta's Python worker, with Azure.
    Worker { program: Program, named: bool },
    /// What Azure said.
    Replay { store: PathBuf },
    CereProc {
        library: PathBuf,
        files: VoiceFiles,
        /// Where to keep what it says.
        record: Option<PathBuf>,
    },
    /// What CereProc said with this voice.
    CereProcReplay { store: PathBuf, files: VoiceFiles },
}

/// Chooses with the variables that `get` gives, in the checkout `repo`, for a character with this language and voice of
/// CereProc. Unless `GRETA_TTS` asks for one, CereProc speaks if its library and the voice are there and no worker or
/// recording is named. Whether they work is for later: if not, that is no reason to send the text to Azure.
pub fn choose(
    get: &dyn Fn(&str) -> Option<OsString>,
    repo: &Path,
    (language, voice): (&str, &str),
) -> Result<Speaker, String> {
    let set = |name: &str| get(name).filter(|value| !value.is_empty());
    let path = |name: &str| store_from_env(get(name).as_deref(), repo);
    let (named, replay) = (set("GRETA_TTS_WORKER"), path("GRETA_TTS_REPLAY"));

    let ini = read_ini(&repo.join("bin/Greta.ini"))?;
    // Java puts them after the folder it runs in.
    let folder = |key: &str| {
        let value = ini
            .get(key)
            .map_or("", |value| value.trim_start_matches('/'));
        repo.join("bin").join(value)
    };
    let mut library = library_in(&folder("CEREPROC_DEPENDENCIES_PATH"));
    if let Some(sdk) = path("CEREPROC_SDK_DIR") {
        library = sdk.join(library.file_name().unwrap_or_default());
    }
    let mut files = VoiceFiles::in_folder(&folder("CEREPROC_VOICES_PATH"), language, voice);
    if let Some(voice) = path("CEREPROC_VOICE") {
        files.voice = voice;
    }
    if let Some(licence) = path("CEREPROC_LICENSE") {
        files.licence = licence;
    }

    let asked = set("GRETA_TTS");
    let cereproc = match asked.as_deref().map(OsStr::to_str) {
        Some(Some("cereproc")) => true,
        Some(Some("azure")) => false,
        None => {
            let there = library.is_file() && files.voice.is_file();
            cfg!(feature = "cereproc") && there && named.is_none() && replay.is_none()
        }
        Some(_) => {
            let asked = asked.unwrap_or_default();
            return Err(format!("GRETA_TTS is {asked:?}, not cereproc or azure"));
        }
    };
    Ok(match (cereproc, replay) {
        (true, Some(store)) => Speaker::CereProcReplay { store, files },
        (true, None) => Speaker::CereProc {
            library,
            files,
            record: path("GRETA_TTS_RECORD"),
        },
        (false, Some(store)) if named.is_none() => Speaker::Replay { store },
        (false, _) => Speaker::Worker {
            program: Program::from_env(named.as_deref(), repo),
            named: named.is_some(),
        },
    })
}
