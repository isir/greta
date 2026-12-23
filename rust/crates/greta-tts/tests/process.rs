//! The speech worker as a child process: the Rust worker on every system, shell scripts for the accidents (Unix).

use std::io::Cursor;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::time::Duration;

use greta_tts::process::{Limits, Program, Worker};
use greta_tts::protocol::{Next, Request, read_request};
use greta_tts::ssml::{adapt, python_strip};
use greta_tts::worker::{Replay, Synthesizer};

const PATIENCE: Duration = Duration::from_secs(20);

fn patient() -> Limits {
    Limits {
        ready: PATIENCE,
        answer: PATIENCE,
    }
}

/// An empty folder of this test, also when the tests run twice at once; deleted afterwards.
struct Folder(PathBuf);

fn folder(test: &str) -> Folder {
    let name = format!("{test}-{}", std::process::id());
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    Folder(dir)
}

impl Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn store() -> PathBuf {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"));
    crates.join("../../../tests/tts").canonicalize().unwrap()
}

/// The Rust worker, which answers from `tests/tts`.
fn replaying(dir: &Path) -> Program {
    Program {
        path: env!("CARGO_BIN_EXE_greta-tts-worker").into(),
        args: Vec::new(),
        dir: dir.to_path_buf(),
        env: vec![("GRETA_TTS_REPLAY".into(), store().into())],
    }
}

/// What Greta asked for in a recorded run, as the core asks for it: adapted SSML, and the voice.
fn requests() -> Vec<(String, String)> {
    let mut input = Cursor::new(include_bytes!("fixtures/requests.bin"));
    let mut requests = Vec::new();
    while let Next::Request(Request { voice, body, .. }) = read_request(&mut input).unwrap() {
        let body = String::from_utf8(body).unwrap();
        requests.push((adapt(python_strip(&body), &voice), voice));
    }
    requests
}

#[test]
fn it_speaks_as_the_replay_does() {
    let dir = folder("speaks");
    let mut worker = Worker::new(replaying(&dir), patient());
    worker.start().unwrap();
    let requests = requests();
    assert_eq!(requests.len(), 17);
    for (ssml, voice) in requests {
        let recorded = Replay { store: store() }.synthesize(&ssml, &voice);
        assert!(recorded.is_ok(), "{recorded:?}");
        assert!(worker.synthesize(&ssml, &voice) == recorded, "{ssml}");
    }
    // Its audio files are gone.
    let left = std::fs::read_dir(&*dir).unwrap();
    let left: Vec<_> = left.map(|file| file.unwrap().file_name()).collect();
    assert_eq!(left, ["python_log.txt"]);
}

/// Greta's Python worker, on the same recordings.
#[test]
#[ignore = "needs uv, and the packages of bin/Common/Data/AzureTTS"]
fn the_python_worker_speaks_too() {
    let repo = store().join("../..").canonicalize().unwrap();
    let mut program = Program::from_env(None, &repo);
    program.env.extend(replaying(&repo).env);
    let mut worker = Worker::new(program, Limits::default());
    for (ssml, voice) in requests() {
        let recorded = Replay { store: store() }.synthesize(&ssml, &voice);
        assert!(worker.synthesize(&ssml, &voice) == recorded, "{ssml}");
    }
}

#[test]
fn an_unknown_sentence_is_its_error() {
    let dir = folder("unknown");
    let mut worker = Worker::new(replaying(&dir), patient());
    let error = worker.synthesize("<speak>Never said.</speak>", "v");
    let error = error.unwrap_err();
    assert!(error.starts_with("replay: no recording "), "{error}");
    let (ssml, voice) = &requests()[0];
    // It would read the end of the header as another request.
    let error = worker.synthesize(ssml, "two words").unwrap_err();
    assert!(error.contains("\"two words\""), "{error}");
    assert!(worker.synthesize(ssml, voice).is_ok());
}

#[test]
fn the_program_comes_from_the_environment() {
    let repo = Path::new("/r");
    let program = |worker: Option<&str>| Program::from_env(worker.map(AsRef::as_ref), repo);
    for unset in [None, Some("")] {
        let python = program(unset);
        assert_eq!(python.path, Path::new("uv"));
        let args = [
            "run",
            "--project",
            ".",
            "python",
            "-u",
            "azuretts_server.py",
        ];
        assert_eq!(python.args, args);
        assert_eq!(python.dir, repo.join("bin/Common/Data/AzureTTS"));
        let env = [("PYTHONIOENCODING".into(), "utf-8".into())];
        assert_eq!(python.env, env);
    }
    // A name is looked for on the `PATH`; a path starts at the repository, as that of the recordings.
    for (named, path) in [("w", "w"), ("/x/w", "/x/w"), ("x/w", "/r/x/w")] {
        let other = program(Some(named));
        assert_eq!(other.path, Path::new(path));
        assert!(other.args.is_empty());
        assert_eq!(other.dir, repo.join("bin/Common/Data/AzureTTS"));
    }
}

#[test]
fn a_worker_that_ends_before_ready_is_an_error() {
    let dir = folder("ends");
    // This very program: it lists its tests and ends.
    let lists = Program {
        path: std::env::current_exe().unwrap(),
        args: vec!["--list".into()],
        ..replaying(&dir)
    };
    let missing = Program {
        path: dir.join("no-such-program"),
        ..replaying(&dir)
    };
    for (program, why) in [
        (lists, "ended before it was ready"),
        (missing, "no-such-program"),
    ] {
        let error = Worker::new(program, patient()).start().unwrap_err();
        assert!(error.contains(why), "{error}");
        assert!(error.contains("GRETA_TTS_REPLAY"), "{error}");
    }
}

/// Workers made of shell scripts: `$1` is their folder.
#[cfg(unix)]
mod accidents {
    use super::*;
    use std::thread;
    use std::time::Instant;

    /// Counts the starts and answers `ready`.
    const START: &str = "echo $$ >> starts; echo ready; read -r synth voice file size;";
    /// Answers the request that was read.
    const ANSWER: &str = "echo sound > $file; echo 'viseme 1.00 2'; echo done; read -r end;";

    fn script(dir: &Path, text: &str) -> Program {
        Program {
            path: "sh".into(),
            args: vec!["-c".into(), text.into()],
            dir: dir.to_path_buf(),
            env: Vec::new(),
        }
    }

    fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
        let begun = Instant::now();
        loop {
            if let Some(found) = found() {
                return found;
            }
            assert!(begun.elapsed() < PATIENCE, "{what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The process numbers that a script wrote into `file`, one per line.
    fn numbers(file: &Path) -> Vec<libc::pid_t> {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        text.lines().map(|line| line.parse().unwrap()).collect()
    }

    /// With all that it has started: a script leads its group.
    fn assert_gone(script: libc::pid_t) {
        until(&format!("group {script} is alive"), || {
            // SAFETY: signal 0 only asks whether there is one.
            (unsafe { libc::killpg(script, 0) } == -1).then_some(())
        });
    }

    #[test]
    fn a_dead_worker_is_started_again_once() {
        let dir = folder("dies-once");
        let text = format!("{START} test $(wc -l < starts) -eq 1 && exit 3; {ANSWER}");
        let mut worker = Worker::new(script(&dir, &text), patient());
        worker.start().unwrap();
        let answer = worker.synthesize("<speak/>", "v").unwrap();
        assert_eq!((answer.wav, answer.events.len()), (b"sound\n".to_vec(), 1));
        assert_eq!(numbers(&dir.join("starts")).len(), 2);

        let dir = folder("dies-always");
        let mut worker = Worker::new(script(&dir, &format!("{START} exit 3")), patient());
        for starts in [2, 4] {
            let error = worker.synthesize("<speak/>", "v").unwrap_err();
            assert!(error.contains("ended"), "{error}");
            assert_eq!(numbers(&dir.join("starts")).len(), starts);
        }
    }

    /// One that does not even read what it is asked, which is more than the system keeps for it.
    #[test]
    fn a_silent_worker_is_ended() {
        let dir = folder("silent");
        let text = "echo $$ >> starts; sleep 1000 & echo ready; wait";
        let limits = Limits {
            answer: Duration::from_millis(200),
            ..patient()
        };
        let mut worker = Worker::new(script(&dir, text), limits);
        for starts in [1, 2] {
            let error = worker.synthesize(&"x".repeat(1 << 20), "v").unwrap_err();
            assert!(error.contains("said nothing"), "{error}");
            let started = numbers(&dir.join("starts"));
            assert_eq!(started.len(), starts);
            started.into_iter().for_each(assert_gone);
        }
    }

    #[test]
    fn never_ready_is_an_error() {
        let dir = folder("never-ready");
        let limits = Limits {
            ready: Duration::from_millis(500),
            ..patient()
        };
        let program = script(&dir, "echo $$ > starts; echo soon; sleep 1000");
        let error = Worker::new(program, limits).start().unwrap_err();
        assert!(error.contains("not ready within"), "{error}");
        numbers(&dir.join("starts"))
            .into_iter()
            .for_each(assert_gone);
    }

    /// While it speaks, and while it gets ready; again and again, since it may be about to start a program of its own.
    #[test]
    fn stopping_ends_a_busy_worker() {
        let busy = format!("{START} echo half > $file; echo > busy; sleep 1000");
        let starting = "echo $$ > starts; echo > busy; sleep 1000";
        for (name, text) in [("busy", busy.as_str()), ("starting", starting)].repeat(20) {
            let dir = folder(&format!("stopped-{name}"));
            let mut worker = Worker::new(script(&dir, text), patient());
            let stopper = worker.stopper();
            let speaking = thread::spawn(move || {
                let first = worker.synthesize("<speak/>", "v").unwrap_err();
                let then = worker.synthesize("<speak/>", "v").unwrap_err();
                (first, then, worker)
            });
            until("not busy", || dir.join("busy").exists().then_some(()));
            stopper.stop();
            let sounds = std::fs::read_dir(&*dir).unwrap();
            let sounds = sounds.filter(|file| {
                let name = file.as_ref().unwrap().file_name();
                name.to_string_lossy().ends_with(".wav")
            });
            assert_eq!(sounds.count(), 0, "{name}: half a sound is left");
            let (first, then, _worker) = speaking.join().unwrap();
            assert!(first.contains("was stopped"), "{name}: {first}");
            assert!(then.contains("was stopped"), "{name}: {then}");
            let starts = numbers(&dir.join("starts"));
            assert_eq!(starts.len(), 1, "{name}: nothing starts again");
            assert_gone(starts[0]);
        }
    }

    /// It may finish what it does; one that goes on is ended.
    #[test]
    fn dropping_it_closes_its_input() {
        let dir = folder("dropped");
        let text = format!("{START} echo > finished");
        let mut worker = Worker::new(script(&dir, &text), patient());
        worker.start().unwrap();
        drop(worker);
        assert!(dir.join("finished").exists());

        let dir = folder("dropped-deaf");
        let mut worker = Worker::new(script(&dir, &format!("{START} sleep 1000")), patient());
        worker.start().unwrap();
        drop(worker);
        assert_gone(numbers(&dir.join("starts"))[0]);
    }
}
