//! The worker: answers `synth` requests on stdin like `azuretts_server.py`, with a [`Synthesizer`]: [`Replay`] of a
//! store such as `tests/tts/` for now.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use crate::protocol::{Event, Next, Request, read_request};
use crate::ssml::{adapt, key, python_strip, text_of};

/// Audio and events of one sentence.
#[derive(Debug, Clone, PartialEq)]
pub struct Synthesis {
    /// The audio as Greta plays it: Azure's WAV file, header included; CereProc's samples alone.
    pub wav: Vec<u8>,
    /// Azure's visemes and bookmarks, or a voice of CereProc with its phones and marks, in order.
    pub events: Vec<Event>,
}

/// Turns SSML into a [`Synthesis`]. Errors are the text of the worker's `error` line.
pub trait Synthesizer {
    /// What it wants to get for the SSML that Java makes of a speech: unless it says otherwise, what Azure's worker
    /// makes of it.
    fn request(&self, ssml: &str, voice: &str) -> String {
        adapt(python_strip(ssml), voice)
    }

    /// Synthesizes `ssml`, a [`Synthesizer::request`], with `voice`.
    fn synthesize(&mut self, ssml: &str, voice: &str) -> Result<Synthesis, String>;
}

/// Answers from recordings: `<store>/<key>.wav` and `<key>.events`.
#[derive(Debug, Clone)]
pub struct Replay {
    /// The store, e.g. `<repo>/tests/tts`.
    pub store: PathBuf,
}

impl Synthesizer for Replay {
    fn synthesize(&mut self, ssml: &str, _voice: &str) -> Result<Synthesis, String> {
        let k = key(ssml);
        let wav_path = self.store.join(format!("{k}.wav"));
        if !wav_path.is_file() {
            return Err(format!(
                "replay: no recording {k} in {} for: {}",
                self.store.display(),
                text_of(ssml)
            ));
        }
        let events_path = self.store.join(format!("{k}.events"));
        let text = std::fs::read_to_string(&events_path)
            .map_err(|e| format!("replay: cannot read {}: {e}", events_path.display()))?;
        let events = text
            .lines()
            .map(|line| {
                Event::parse(line).ok_or_else(|| {
                    format!(
                        "replay: bad event line {line:?} in {}",
                        events_path.display()
                    )
                })
            })
            .collect::<Result<_, _>>()?;
        let wav = std::fs::read(&wav_path)
            .map_err(|e| format!("replay: cannot read {}: {e}", wav_path.display()))?;
        Ok(Synthesis { wav, events })
    }
}

/// Runs the worker until `input` ends: `banner` (if any) and `ready`, then one answer per request. Audio files and
/// `python_log.txt` go to `dir` (the worker's folder). Without a synthesizer every request is answered with an
/// error.
pub fn run(
    banner: Option<&str>,
    synthesizer: Option<&mut dyn Synthesizer>,
    dir: &Path,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> std::io::Result<()> {
    let mut synthesizer = synthesizer;
    if let Some(banner) = banner {
        writeln!(output, "{banner}")?;
    }
    writeln!(output, "ready")?;
    output.flush()?;
    loop {
        match read_request(input)? {
            Next::End => return Ok(()),
            Next::BadRequest(line) => writeln!(output, "{line}")?,
            Next::Request(request) => {
                match answer(synthesizer.as_deref_mut(), dir, &request, output) {
                    Ok(()) => writeln!(output, "done")?,
                    Err(why) => writeln!(output, "error {}", why.replace('\n', " "))?,
                }
            }
        }
        output.flush()?;
    }
}

/// Writes the events of `request`'s synthesis to `output` and its audio file to `dir`; the error text otherwise.
fn answer(
    synthesizer: Option<&mut (dyn Synthesizer + '_)>,
    dir: &Path,
    request: &Request,
    output: &mut impl Write,
) -> Result<(), String> {
    let body = std::str::from_utf8(&request.body).map_err(|e| format!("body is not UTF-8: {e}"))?;
    let ssml = adapt(python_strip(body), &request.voice);
    let log = dir.join("python_log.txt");
    std::fs::write(
        &log,
        format!("##### SSML received #####\n{ssml}\n#########################\n"),
    )
    .map_err(|e| format!("cannot write {}: {e}", log.display()))?;
    let Some(synthesizer) = synthesizer else {
        return Err(NO_SYNTHESIZER["error ".len()..].to_string());
    };
    let name = Path::new(&request.audio_name);
    let audio_path = dir.join(name.file_name().unwrap_or(name.as_os_str()));
    let synthesis = synthesizer.synthesize(&ssml, &request.voice)?;
    for event in &synthesis.events {
        writeln!(output, "{}", event.line()).map_err(|e| e.to_string())?;
    }
    std::fs::write(&audio_path, &synthesis.wav)
        .map_err(|e| format!("cannot write {}: {e}", audio_path.display()))
}

/// The store named by `GRETA_TTS_REPLAY` (or `GRETA_TTS_RECORD`), like `store_from_env` of the Python worker: unset
/// or empty is none; a relative path is taken from the repository root.
pub fn store_from_env(value: Option<&std::ffi::OsStr>, repo: &Path) -> Option<PathBuf> {
    let value = Path::new(value.filter(|v| !v.is_empty())?);
    // Like Python's Path: "." components and a trailing separator do not count.
    Some(repo.join(value).components().collect())
}

/// The error line when no synthesizer is available.
pub const NO_SYNTHESIZER: &str = "error no synthesizer in the Rust worker: set GRETA_TTS_REPLAY";

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!(
                "greta-tts-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SSML: &str = "<speak><voice name=\"V\">Hi <bookmark mark=\"tm1\"/></voice></speak>";

    /// A store with one recording of SSML (voice V): two events, 6 bytes of "audio".
    fn store_with_one_recording(root: &TempDir) -> PathBuf {
        let store = root.0.join("store");
        std::fs::create_dir_all(&store).unwrap();
        let k = key(SSML);
        std::fs::write(store.join(format!("{k}.wav")), b"RIFF..").unwrap();
        std::fs::write(
            store.join(format!("{k}.events")),
            "bookmark tm1 50.00\nviseme 50.00 0\n",
        )
        .unwrap();
        store
    }

    fn request(voice: &str, name: &str, body: &str) -> Vec<u8> {
        let mut bytes = format!("synth {voice} {name} {}\n", body.len()).into_bytes();
        bytes.extend_from_slice(body.as_bytes());
        bytes
    }

    fn answer(
        banner: Option<&str>,
        synthesizer: Option<&mut dyn Synthesizer>,
        dir: &Path,
        input: Vec<u8>,
    ) -> String {
        let mut out = Vec::new();
        run(banner, synthesizer, dir, &mut Cursor::new(input), &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn store_comes_from_the_variable_relative_to_the_repository() {
        use std::ffi::OsStr;
        let repo = Path::new("/r");
        assert_eq!(
            store_from_env(Some(OsStr::new("tests/tts")), repo),
            Some(PathBuf::from("/r/tests/tts"))
        );
        assert_eq!(
            store_from_env(Some(OsStr::new("./tests/tts/")), repo),
            Some(PathBuf::from("/r/tests/tts"))
        );
        assert_eq!(
            store_from_env(Some(OsStr::new("/abs/store")), repo),
            Some(PathBuf::from("/abs/store"))
        );
        assert_eq!(store_from_env(Some(OsStr::new("")), repo), None);
        assert_eq!(store_from_env(None, repo), None);
    }

    #[test]
    fn replay_gives_the_recording() {
        let root = TempDir::new("replay");
        let mut replay = Replay {
            store: store_with_one_recording(&root),
        };
        let synthesis = replay.synthesize(SSML, "V").unwrap();
        assert_eq!(synthesis.wav, b"RIFF..");
        assert_eq!(
            synthesis.events,
            vec![
                Event::Bookmark {
                    name: "tm1".into(),
                    offset_ms: 50.0
                },
                Event::Viseme {
                    offset_ms: 50.0,
                    id: 0
                }
            ]
        );
    }

    #[test]
    fn replay_of_an_unknown_sentence_names_key_store_and_text() {
        let root = TempDir::new("unknown");
        let store = store_with_one_recording(&root);
        let mut replay = Replay {
            store: store.clone(),
        };
        let other = "<speak><voice name=\"V\">Bye</voice></speak>";
        assert_eq!(
            replay.synthesize(other, "V").unwrap_err(),
            format!(
                "replay: no recording {} in {} for: Bye",
                key(other),
                store.display()
            )
        );
    }

    #[test]
    fn answers_a_request_with_events_then_done_and_writes_the_audio() {
        let root = TempDir::new("answer");
        let mut replay = Replay {
            store: store_with_one_recording(&root),
        };
        let java_ssml = "\n<speak><prosody pitch=\"+0%\">Hi <mark name=\"tm1\"/></prosody></speak>";
        let out = answer(
            Some("replaying TTS from /s"),
            Some(&mut replay),
            &root.0,
            request("V", "output0.wav", java_ssml),
        );
        assert_eq!(
            out,
            "replaying TTS from /s\nready\nbookmark tm1 50.00\nviseme 50.00 0\ndone\n"
        );
        assert_eq!(
            std::fs::read(root.0.join("output0.wav")).unwrap(),
            b"RIFF.."
        );
        assert_eq!(
            std::fs::read_to_string(root.0.join("python_log.txt")).unwrap(),
            format!("##### SSML received #####\n{SSML}\n#########################\n")
        );
    }

    #[test]
    fn the_audio_file_keeps_only_the_last_part_of_the_name() {
        let root = TempDir::new("name");
        let mut replay = Replay {
            store: store_with_one_recording(&root),
        };
        answer(
            None,
            Some(&mut replay),
            &root.0,
            request("V", "x/y/out.wav", SSML),
        );
        assert!(root.0.join("out.wav").is_file());
    }

    #[test]
    fn an_unknown_sentence_is_an_error_line_and_no_audio() {
        let root = TempDir::new("noaudio");
        let mut replay = Replay {
            store: store_with_one_recording(&root),
        };
        let out = answer(
            None,
            Some(&mut replay),
            &root.0,
            request("V", "o.wav", "<speak>Bye</speak>"),
        );
        assert!(
            out.starts_with("ready\nerror replay: no recording "),
            "{out}"
        );
        assert!(out.ends_with(" for: Bye\n"), "{out}");
        assert!(!root.0.join("o.wav").exists());
    }

    #[test]
    fn keeps_answering_after_bad_requests() {
        let root = TempDir::new("bad");
        let mut replay = Replay {
            store: store_with_one_recording(&root),
        };
        let mut input = b"hello\n".to_vec();
        input.extend(b"synth V o.wav 2\n\xff\xfe");
        input.extend(request("V", "o.wav", SSML));
        let out = answer(None, Some(&mut replay), &root.0, input);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "ready");
        assert_eq!(lines[1], "error bad request: b'hello\\n'");
        assert!(lines[2].starts_with("error "), "{}", lines[2]);
        assert_eq!(lines.last(), Some(&"done"));
    }

    #[test]
    fn without_a_synthesizer_every_request_is_an_error() {
        let root = TempDir::new("none");
        let out = answer(None, None, &root.0, request("V", "o.wav", SSML));
        assert_eq!(out, format!("ready\n{NO_SYNTHESIZER}\n"));
    }
}
