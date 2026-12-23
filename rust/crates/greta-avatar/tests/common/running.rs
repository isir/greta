//! The bridge as a program, and the core that speaks to it.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use greta_bus::broker::{Broker, Listen};
use greta_bus::client::BusClient;
use greta_bus::messages::{BusMessage, FeedbackKind, Topics};
use greta_bus::requests::{RequestId, fml_request};
use greta_core::character::Character;
use greta_core::draw::RandomDraw;
use greta_core::options::Asked;
use greta_core::prepare::Preparer;
use greta_core::service::{Service, run};
use greta_core::speech::DEFAULT_VOICE;
use greta_core::ways::Ways;
use greta_tts::worker::Replay;
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::timeout;

use super::repo;

pub const LONG: Duration = Duration::from_secs(60);

pub fn program(repo: &Path, args: &[&str]) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_greta-avatar"));
    program
        .args(args)
        .arg("--greta")
        .arg(repo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    program
}

/// The program while it runs.
pub struct Avatar {
    _child: Child,
    output: Lines<BufReader<ChildStdout>>,
    pub address: String,
}

impl Avatar {
    /// For the core on this port.
    pub async fn start(repo: &Path, core: u16) -> Avatar {
        let port = core.to_string();
        let mut program = program(repo, &["--port", &port, "--listen", "0"]);
        let mut child = program.stderr(Stdio::inherit()).spawn().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut avatar = Avatar {
            _child: child,
            output,
            address: String::new(),
        };
        let ready = avatar.says("greta-avatar ready on ").await;
        avatar.address = ready.split_once(": ").unwrap().0.into();
        avatar
    }

    /// Reads on until a line begins like this; the rest of it.
    pub async fn says(&mut self, start: &str) -> String {
        let said = async {
            while let Some(line) = self.output.next_line().await.unwrap() {
                if let Some(rest) = line.strip_prefix(start) {
                    return rest.to_string();
                }
            }
            panic!("it ended without {start:?}");
        };
        let said = timeout(LONG, said).await;
        said.unwrap_or_else(|_| panic!("it never said {start:?}"))
    }

    pub fn port(&self) -> u16 {
        self.address.rsplit_once(':').unwrap().1.parse().unwrap()
    }

    pub async fn hears_the_core(&mut self) {
        self.says("greta-avatar: the core is there").await;
    }
}

pub fn broker(port: u16) -> Broker {
    Broker::start(Listen::ThisMachine, port).unwrap()
}

/// The core, with Camille and the recorded voices, says an FML of `tests/fml/` as request `r1`. `each` gets what it sends,
/// but for the feedback; it is over when that says so.
pub async fn camille_plays(name: &str, broker: &Broker, mut each: impl AsyncFnMut(BusMessage)) {
    let topics = Topics::default();
    let connect = async |topics: &[&String]| {
        let names: Vec<String> = topics.iter().map(|name| name.to_string()).collect();
        BusClient::connect(&broker.address(), Topics::default(), &names)
            .await
            .unwrap()
    };
    let mut bus = connect(&[&topics.fml, &topics.cancel, &topics.conversation]).await;
    let mut listener = connect(&[&topics.fap, &topics.bap, &topics.audio, &topics.feedback]).await;
    let bin = repo().join("bin");
    let ini = "Common/Data/characters/Camille_deterministic.ini";
    let character = Arc::new(Character::load(&bin, ini.as_ref()).unwrap());
    let draw = RandomDraw::new(1);
    let mut ways = Ways::open(&Asked::default(), &bin, character.language, &draw)
        .await
        .unwrap();
    let begun = Instant::now();
    let clock = move || begun.elapsed().as_millis() as f64 / 1000.0;
    let mut service = Service::new(topics.clone(), &character, clock()).unwrap();
    let store = repo().join("tests/tts");
    let voice = Box::new(Replay { store });
    let preparer = Preparer::new(character, DEFAULT_VOICE, voice, Box::new(draw));

    let fml = std::fs::read(repo().join(format!("tests/fml/{name}.xml"))).unwrap();
    let fml = String::from_utf8(fml).unwrap();
    let request = fml_request(&topics, &RequestId::new("r1").unwrap(), &fml).unwrap();
    listener.send(request).await.unwrap();
    let watch = async {
        loop {
            let said = timeout(LONG, listener.next()).await.expect("no end");
            match said.expect("closed").unwrap() {
                BusMessage::Feedback(told) if told.kind == FeedbackKind::Start => {}
                BusMessage::Feedback(told) => {
                    assert_eq!(told.kind, FeedbackKind::End);
                    return;
                }
                other => each(other).await,
            }
        }
    };
    tokio::select! {
        ended = run(&mut bus, &mut service, &mut ways, preparer, &clock) => panic!("{ended:?}"),
        () = watch => {}
    }
}
