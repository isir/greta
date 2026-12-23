//! CereProc as a [`Synthesizer`]: [`Voice`] with its library (feature `cereproc`), [`Recorder`] to keep what it says,
//! and [`Replay`] to say it again without the library.

use std::path::{Path, PathBuf};

use crate::ssml::key;
use crate::worker::{self, Synthesis, Synthesizer};

/// What AzureTTS takes away from the SSML, and CereProc gets.
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

fn request(ssml: &str) -> String {
    format!("{DECLARATION}{ssml}")
}

/// What a recording is of: the SSML does not say the voice.
fn recorded(ssml: &str, voice: &str) -> String {
    format!("{voice}\n{ssml}")
}

/// Says what a [`Recorder`] has kept.
#[derive(Debug, Clone)]
pub struct Replay {
    pub store: PathBuf,
}

impl Synthesizer for Replay {
    fn request(&self, ssml: &str, _: &str) -> String {
        request(ssml)
    }

    fn synthesize(&mut self, ssml: &str, voice: &str) -> Result<Synthesis, String> {
        let store = self.store.clone();
        worker::Replay { store }.synthesize(&recorded(ssml, voice), voice)
    }
}

/// Keeps what `from` says in `store`, for [`Replay`]: `<key>.wav`, which is what Greta plays and has no header,
/// `<key>.events` and `<key>.ssml`.
#[derive(Debug, Clone)]
pub struct Recorder<S> {
    pub store: PathBuf,
    pub from: S,
}

impl<S: Synthesizer> Synthesizer for Recorder<S> {
    fn request(&self, ssml: &str, _: &str) -> String {
        request(ssml)
    }

    fn synthesize(&mut self, ssml: &str, voice: &str) -> Result<Synthesis, String> {
        let said = self.from.synthesize(ssml, voice)?;
        let of = recorded(ssml, voice);
        let events: String = said.events.iter().map(|e| e.line() + "\n").collect();
        let file = self.store.join(key(&of));
        std::fs::create_dir_all(&self.store)
            .and_then(|()| std::fs::write(file.with_extension("ssml"), &of))
            .and_then(|()| std::fs::write(file.with_extension("events"), events))
            .and_then(|()| std::fs::write(file.with_extension("wav"), &said.wav))
            .map_err(|why| format!("cannot record {}: {why}", file.display()))?;
        Ok(said)
    }
}

/// The library for this system in the folder `CEREPROC_DEPENDENCIES_PATH` of `Greta.ini`.
pub fn library_in(dependencies: &Path) -> PathBuf {
    let bits = usize::BITS;
    let (folder, file) = match std::env::consts::OS {
        "windows" => (format!("Win{bits}"), "cerevoice_eng.dll"),
        "macos" => ("macOS".into(), "libcerevoice_eng.dylib"),
        _ => (format!("Linux{bits}"), "libcerevoice_eng.so"),
    };
    dependencies.join(folder).join(file)
}

/// The files of a voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceFiles {
    pub voice: PathBuf,
    pub licence: PathBuf,
}

impl VoiceFiles {
    /// Java's, in the folder `CEREPROC_VOICES_PATH` of `Greta.ini`: never the neural voice.
    pub fn in_folder(voices: &Path, language: &str, voice: &str) -> VoiceFiles {
        let folder = voices.join(format!("{language}-{voice}"));
        VoiceFiles {
            voice: folder.join(format!("cerevoice_{voice}_48k_standard.voice")),
            licence: folder.join(format!("{voice}.lic")),
        }
    }

    /// That of the voice's file, such as `cerevoice_Suzanne_48k_standard`.
    pub fn name(&self) -> String {
        let name = self.voice.file_stem().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    /// The file that is not there, if one is not.
    pub fn missing(&self) -> Option<String> {
        let missing = [&self.voice, &self.licence]
            .into_iter()
            .find(|file| !file.is_file())?;
        Some(format!("there is no {}", missing.display()))
    }
}

#[cfg(feature = "cereproc")]
pub use engine::Voice;

#[cfg(feature = "cereproc")]
mod engine {
    use std::path::Path;

    use greta_tts_cereproc_sys::{Engine, Kind};

    use super::{VoiceFiles, request};
    use crate::protocol::Event;
    use crate::worker::{Synthesis, Synthesizer};

    /// CereProc with a voice.
    pub struct Voice(Engine);

    impl Voice {
        pub fn open(library: &Path, files: &VoiceFiles) -> Result<Voice, String> {
            if let Some(missing) = files.missing() {
                return Err(format!("CereProc: {missing}"));
            }
            let mut engine = Engine::open(library)?;
            if !engine.load(&files.voice, &files.licence)? {
                return Err(format!(
                    "CereProc does not take the voice {} with the licence {} (has it ended?)",
                    files.voice.display(),
                    files.licence.display()
                ));
            }
            Ok(Voice(engine))
        }
    }

    impl Synthesizer for Voice {
        fn request(&self, ssml: &str, _: &str) -> String {
            request(ssml)
        }

        fn synthesize(&mut self, ssml: &str, _: &str) -> Result<Synthesis, String> {
            let said = self.0.speak(ssml)?;
            let rate = self.0.rate();
            let mut events = vec![Event::Voice {
                language: self.0.language().to_string(),
                rate,
            }];
            for item in said.items {
                let (start, end, name) = (written(item.start), written(item.end), item.name);
                match item.kind {
                    Kind::Phone => events.push(Event::Phone { start, end, name }),
                    Kind::Mark => events.push(Event::Mark { start, name }),
                    Kind::Word => {}
                    Kind::Error => {
                        eprintln!("CereProc: a part of a sentence has no sounds: {name}")
                    }
                }
            }
            let mut wav: Vec<u8> = said
                .samples
                .into_iter()
                .flat_map(i16::to_le_bytes)
                .collect();
            if wav.is_empty() {
                // `emptyBufferInterruptionFallback`: 0.002 s.
                wav = vec![0; (f64::from(2.0 * rate as f32) * 0.002) as usize];
            }
            Ok(Synthesis { wav, events })
        }
    }

    /// Java writes the seconds down and reads them again, as a `double`: the one next to the shortest decimal number
    /// that is this `float`.
    fn written(seconds: f32) -> f64 {
        seconds.to_string().parse().unwrap_or(f64::NAN)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn seconds_go_through_text() {
            assert_eq!(super::written(0.1), 0.1);
            assert_ne!(super::written(0.1), f64::from(0.1f32));
            assert_eq!(super::written(1e-10), 1e-10);
        }
    }
}
