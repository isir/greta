//! Greta without Java or windows: FML in; audio, body and face frames and feedback out, on a STOMP broker of its own
//! (`rust/README.md`). With `--shadow`, beside a Greta that runs.
//!
//! The sentences are spoken by the program that `GRETA_TTS_WORKER` names, else played from the recordings of
//! `GRETA_TTS_REPLAY` (relative to the checkout), else spoken by CereProc if it is there, else by Greta's Python
//! worker; `GRETA_TTS`, `cereproc` or `azure`, asks for one of them. `GRETA_CORE_SEED` repeats the random draws of a
//! run. The ways into a conversation, such as the face of a model that listens, are off unless an option asks for them.
//! `GRETA_COUNSELLOR` and `GRETA_DEEPGRAM` name the Python of their scripts.

use std::convert::Infallible;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use greta_bus::broker::{Broker, check_port};
use greta_bus::client::BusClient;
use greta_bus::messages::Topics;
use greta_core::character::Character;
use greta_core::draw::RandomDraw;
use greta_core::options::{Options, Place, USAGE};
use greta_core::prepare::Preparer;
use greta_core::service::{Service, run};
use greta_core::speech::DEFAULT_VOICE;
use greta_core::voice::{Speaker, choose};
use greta_core::ways::Ways;
use greta_tts::cereproc;
use greta_tts::process::{Limits, Stopper, Worker};
use greta_tts::worker::{Replay, Synthesizer};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let options = match Options::read(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(why) => {
            eprintln!("greta-core: {why}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let ended = tokio::select! {
        // First, so that it is heard while the rest gets ready.
        biased;
        asked = asked_to_end() => asked.map_err(|e| format!("no signals: {e}")),
        ended = serve(options) => ended.map(|never| match never {}),
    };
    match ended {
        Ok(how) => {
            eprintln!("greta-core: asked to end ({how})");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("greta-core: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Runs until something fails, or this future is dropped.
async fn serve(options: Options) -> Result<Infallible, String> {
    let Options { greta, port, .. } = &options;
    if let Place::Alone { listen } = options.place {
        check_port(listen, *port)?;
    }
    let folder = std::path::absolute(greta).map_err(|e| format!("{}: {e}", greta.display()))?;
    let repo = folder
        .ancestors()
        .find(|dir| dir.join("bin/Modular.xml").is_file())
        .ok_or_else(|| format!("no Greta checkout at {} or above", folder.display()))?;
    let bin = repo.join("bin");
    let character = Arc::new(Character::load(&bin, &options.character)?);
    let draw = RandomDraw::from_env()?;
    // Before the voice, which takes longer.
    let mut ways = Ways::open(&options.ways, &bin, character.language, &draw).await?;
    for (way, port) in ways.ports() {
        println!("greta-core: {way}: port {port} is open");
    }
    let (language, name) = &character.cereproc;
    let speaker = choose(&|name| std::env::var_os(name), repo, (language, name))?;
    let voice = Voice::of(speaker).await?;
    let preparer = Preparer::new(character.clone(), &voice.name, voice.tts, Box::new(draw));

    let (_broker, topics, address, beside) = match &options.place {
        Place::Alone { listen } => {
            let broker = Broker::start(*listen, *port)?;
            let address = broker.address();
            (Some(broker), Topics::default(), address, "")
        }
        Place::Shadow { host } => {
            let address = format!("{host}:{port}");
            (None, Topics::shadow(), address, ", beside Greta")
        }
    };
    let subscribe = [&topics.fml, &topics.cancel, &topics.conversation].map(String::clone);
    let mut bus = BusClient::connect(&address, topics.clone(), &subscribe)
        .await
        .map_err(|e| format!("cannot connect to {address}: {e}"))?;
    // Greta's clock has whole milliseconds too (`DefaultTimeController`).
    let begun = Instant::now();
    let clock = move || begun.elapsed().as_millis() as f64 / 1000.0;
    let mut service = Service::new(topics, &character, clock())?;
    println!("greta-core ready on {address}: {}{beside}", voice.from);
    run(&mut bus, &mut service, &mut ways, preparer, &clock).await
}

/// Who speaks.
struct Voice {
    tts: Box<dyn Synthesizer + Send>,
    name: String,
    /// Where the speech comes from, for the user.
    from: String,
    _end: Option<EndOnDrop>,
}

/// Ends the worker however this program ends: the thread that uses it may still wait for a sentence.
struct EndOnDrop(Stopper);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.0.stop();
    }
}

impl Voice {
    async fn of(speaker: Speaker) -> Result<Voice, String> {
        let recorded = |store: &std::path::Path| match store.is_dir() {
            true => Ok(format!("the sentences recorded in {}", store.display())),
            false => Err(format!("no recorded sentences at {}", store.display())),
        };
        match speaker {
            Speaker::Replay { store } => Ok(Voice {
                from: recorded(&store)?,
                tts: Box::new(Replay { store }),
                name: DEFAULT_VOICE.into(),
                _end: None,
            }),
            Speaker::CereProcReplay { store, files } => Ok(Voice {
                from: format!("{} with {}", recorded(&store)?, files.name()),
                tts: Box::new(cereproc::Replay { store }),
                name: files.name(),
                _end: None,
            }),
            Speaker::Worker { program, named } => {
                let from = match named {
                    true => format!("speech from {}", program.path.display()),
                    false => "speech from Greta's Python worker".into(),
                };
                let mut worker = Worker::new(program, Limits::default());
                let end = EndOnDrop(worker.stopper());
                let started = tokio::task::spawn_blocking(move || worker.start().map(|()| worker));
                let worker = started.await.map_err(|e| e.to_string())??;
                Ok(Voice {
                    tts: Box::new(worker),
                    name: DEFAULT_VOICE.into(),
                    from,
                    _end: Some(end),
                })
            }
            #[cfg(feature = "cereproc")]
            Speaker::CereProc {
                library,
                files,
                record,
            } => {
                let name = files.name();
                // A voice has hundreds of megabytes.
                let opened =
                    tokio::task::spawn_blocking(move || cereproc::Voice::open(&library, &files));
                let from = opened.await.map_err(|e| e.to_string())??;
                Ok(Voice {
                    from: format!("speech from CereProc's {name}"),
                    tts: match record {
                        Some(store) => Box::new(cereproc::Recorder { store, from }),
                        None => Box::new(from),
                    },
                    name,
                    _end: None,
                })
            }
            #[cfg(not(feature = "cereproc"))]
            Speaker::CereProc { .. } => {
                Err("this greta-core was built without the feature cereproc".into())
            }
        }
    }
}

/// Completes on Ctrl+C, or when the system asks this program to end; says which.
async fn asked_to_end() -> std::io::Result<&'static str> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        Ok(tokio::select! {
            _ = interrupt.recv() => "Ctrl+C",
            _ = terminate.recv() => "SIGTERM",
        })
    }
    #[cfg(windows)]
    {
        let mut ctrl_c = tokio::signal::windows::ctrl_c()?;
        let mut ctrl_break = tokio::signal::windows::ctrl_break()?;
        let mut close = tokio::signal::windows::ctrl_close()?;
        Ok(tokio::select! {
            _ = ctrl_c.recv() => "Ctrl+C",
            _ = ctrl_break.recv() => "Ctrl+Break",
            _ = close.recv() => "its console closes",
        })
    }
}
