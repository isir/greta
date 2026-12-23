//! The core on a real bus, with a voice that takes its time: frames, cancels and the end do not wait for it.

mod common;

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::{VOICE, camille, fml, repo, tts};
use greta_bus::broker::{Broker, Listen};
use greta_bus::client::BusClient;
use greta_bus::messages::{BusMessage, Feedback, FeedbackKind, Topics, encode_feedback};
use greta_bus::requests::{RequestId, cancel_request, fml_request};
use greta_core::character::Language;
use greta_core::draw::RandomDraw;
use greta_core::options::Asked;
use greta_core::prepare::Preparer;
use greta_core::service::{Service, run};
use greta_core::ways::Ways;
use greta_tts::worker::{Synthesis, Synthesizer};
use std::sync::Arc;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(20);

/// Speaks its first sentence at once; for each other one it says so and holds up its thread until it may go on.
struct Slow {
    first: bool,
    asked: UnboundedSender<()>,
    go: mpsc::Receiver<()>,
}

impl Synthesizer for Slow {
    fn synthesize(&mut self, ssml: &str, voice: &str) -> Result<Synthesis, String> {
        if !std::mem::take(&mut self.first) {
            self.asked.send(()).map_err(|e| e.to_string())?;
            self.go.recv().map_err(|e| e.to_string())?;
        }
        tts().synthesize(ssml, voice)
    }
}

struct Panics;

impl Synthesizer for Panics {
    fn synthesize(&mut self, _: &str, _: &str) -> Result<Synthesis, String> {
        panic!("this voice always does")
    }
}

/// A client of a broker on which the core runs, in a thread of its own as in the program.
struct Bench {
    client: BusClient,
    stop: oneshot::Sender<()>,
    ended: oneshot::Receiver<Result<(), String>>,
    _broker: Broker,
}

impl Bench {
    async fn new(voice: impl Synthesizer + Send + 'static) -> Bench {
        let broker = Broker::start(Listen::ThisMachine, 0).unwrap();
        let (address, topics) = (broker.address(), Topics::default());
        let all = [&topics.feedback, &topics.bap, &topics.fap, &topics.audio];
        let client = BusClient::connect(&address, topics.clone(), &all.map(String::clone))
            .await
            .unwrap();
        let (stop, stopped) = oneshot::channel();
        let (end, ended) = oneshot::channel();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let _ = end.send(runtime.block_on(core(&address, voice, stopped)));
        });
        let mut bench = Bench {
            client,
            stop,
            ended,
            _broker: broker,
        };
        bench.until("ready", FeedbackKind::Start).await;
        bench
    }

    async fn ask(&mut self, id: &str, name: &str) {
        let id = RequestId::new(id).unwrap();
        let request = fml_request(self.client.topics(), &id, &fml(name)).unwrap();
        self.client.send(request).await.unwrap();
    }

    async fn cancel(&mut self, id: &str) {
        let id = RequestId::new(id).unwrap();
        let request = cancel_request(self.client.topics(), &id);
        self.client.send(request).await.unwrap();
    }

    /// What comes until this feedback, included.
    async fn until(&mut self, id: &str, kind: FeedbackKind) -> Vec<BusMessage> {
        let mut messages = Vec::new();
        loop {
            let next = timeout(PATIENCE, self.client.next()).await;
            let message = next.expect("nothing comes").expect("closed").unwrap();
            let last =
                matches!(&message, BusMessage::Feedback(f) if f.request_id == id && f.kind == kind);
            messages.push(message);
            if last {
                return messages;
            }
        }
    }

    async fn ended(self) -> Result<(), String> {
        let ended = timeout(PATIENCE, self.ended).await;
        ended.expect("it goes on").unwrap()
    }
}

/// What the program does; says `start` of `ready` once the broker sends it the requests.
async fn core(
    address: &str,
    voice: impl Synthesizer + Send + 'static,
    stopped: oneshot::Receiver<()>,
) -> Result<(), String> {
    let topics = Topics::default();
    let subscribe = [topics.fml.clone(), topics.cancel.clone()];
    let mut bus = BusClient::connect(address, topics.clone(), &subscribe)
        .await
        .unwrap();
    // The broker takes the frames of a connection in their order.
    let ready = Feedback {
        request_id: "ready".into(),
        kind: FeedbackKind::Start,
        time_ms: 0,
    };
    bus.send(encode_feedback(&topics, &ready)).await.unwrap();
    let character = Arc::new(camille());
    let mut service = Service::new(topics, &character, 0.0)?;
    let preparer = Preparer::new(
        character,
        VOICE,
        Box::new(voice),
        Box::new(RandomDraw::new(1)),
    );
    let begun = Instant::now();
    // Never half-way between two frames: a request that starts there may lose one, as in Java (a known bug of Java's).
    let clock = move || {
        let ms = begun.elapsed().as_millis();
        (ms - u128::from(ms % 40 == 20)) as f64 / 1000.0
    };
    let (bin, draw) = (repo().join("bin"), RandomDraw::new(1));
    let mut ways = Ways::open(&Asked::default(), &bin, Language::En, &draw).await?;
    tokio::select! {
        ended = run(&mut bus, &mut service, &mut ways, preparer, &clock) => ended.map(|never| match never {}),
        Ok(()) = stopped => Ok(()),
    }
}

/// A bench where `r1` plays and the voice is busy with the sentence of `r2`; and how to let it finish.
async fn busy(first: &str) -> (Bench, UnboundedReceiver<()>, mpsc::Sender<()>) {
    let (asked, mut was_asked) = unbounded_channel();
    let (let_go, go) = mpsc::channel();
    let voice = Slow {
        first: true,
        asked,
        go,
    };
    let mut bench = Bench::new(voice).await;
    bench.ask("r1", first).await;
    bench.until("r1", FeedbackKind::Start).await;
    bench.ask("r2", "02-phrase-neutre").await;
    timeout(PATIENCE, was_asked.recv()).await.unwrap().unwrap();
    (bench, was_asked, let_go)
}

fn feedback(messages: &[BusMessage]) -> Vec<(&str, FeedbackKind)> {
    let told = messages.iter().filter_map(|message| match message {
        BusMessage::Feedback(f) => Some((f.request_id.as_str(), f.kind.clone())),
        _ => None,
    });
    told.collect()
}

#[tokio::test]
async fn frames_go_on_while_a_sentence_is_made() {
    let (mut bench, _asked, let_go) = busy("04-geste-battement").await;
    let played = bench.until("r1", FeedbackKind::End).await;
    assert_eq!(feedback(&played), [("r1", FeedbackKind::End)]);
    let (mut body, mut face) = (Vec::new(), Vec::new());
    for message in &played {
        match message {
            BusMessage::Bap { frames, .. } => body.extend(frames.iter().map(|f| f.number)),
            BusMessage::Fap { frames, .. } => face.extend(frames.iter().map(|f| f.number)),
            _ => {}
        }
    }
    for frames in [&body, &face] {
        assert!(frames.len() > 40, "{frames:?}");
        assert!(frames.windows(2).all(|f| f[1] == f[0] + 1), "{frames:?}");
    }
    let_go.send(()).unwrap();
    let played = bench.until("r2", FeedbackKind::End).await;
    let told = [("r2", FeedbackKind::Start), ("r2", FeedbackKind::End)];
    assert_eq!(feedback(&played), told);
}

/// The voice gets to the third sentence only once it is through with the second, which nobody hears any more.
#[tokio::test]
async fn a_cancel_is_answered_while_a_sentence_is_made() {
    use FeedbackKind::{Dead, End, Start, Stopped};
    let (mut bench, mut asked, let_go) = busy("11-phrase-longue").await;
    bench.cancel("r1").await;
    let answer = bench.until("cancel-r1", End).await;
    let told = [
        ("r2", Dead),
        ("r1", Stopped),
        ("cancel-r1", Start),
        ("cancel-r1", End),
    ];
    assert_eq!(feedback(&answer), told);
    bench.ask("r3", "01-salutation").await;
    let_go.send(()).unwrap();
    timeout(PATIENCE, asked.recv()).await.unwrap().unwrap();
    let_go.send(()).unwrap();
    let after = bench.until("r3", End).await;
    assert_eq!(feedback(&after), [("r3", Start), ("r3", End)]);
    let audio = after.iter().filter_map(|message| match message {
        BusMessage::Audio(audio) => Some(audio.request_id.as_str()),
        _ => None,
    });
    assert_eq!(audio.collect::<Vec<_>>(), ["r3"]);
}

#[tokio::test]
async fn a_stop_does_not_wait_for_a_sentence() {
    let (mut bench, _asked, _let_go) = busy("11-phrase-longue").await;
    let (stop, _) = oneshot::channel();
    std::mem::replace(&mut bench.stop, stop).send(()).unwrap();
    assert_eq!(bench.ended().await, Ok(()));
}

/// A core that cannot plan any more must not look alive.
#[tokio::test]
async fn a_planner_that_dies_ends_it() {
    let mut bench = Bench::new(Panics).await;
    bench.ask("r1", "01-salutation").await;
    let error = bench.ended().await.unwrap_err();
    assert!(error.contains("planning"), "{error}");
}
