//! The core beside a running Greta (`--shadow`). Ignored by default (CI has no Greta); run with
//!     GRETA_TTS_REPLAY=tests/tts ./run.sh minimal-headless-activemq      (see BUILD.md)
//!     uv run python tests/wait_greta.py
//!     cargo test -p greta-core --test live -- --ignored --test-threads=1
//! No other greta-core may run: two would both answer on the shadow topics.

mod common;

use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{fml, repo};
use greta_bus::client::BusClient;
use greta_bus::frames::ParamFrame;
use greta_bus::messages::{Audio, BusMessage, Feedback, FeedbackKind, Topics};
use greta_bus::requests::{RequestId, cancel_request, fml_request};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::{Instant, timeout, timeout_at};

const BROKER: &str = "127.0.0.1:61613";

/// Starts greta-core and waits until it is subscribed; it is killed when dropped.
async fn core() -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_greta-core"))
        .arg("--greta")
        .arg(repo())
        .args(["--shadow", "--host", "127.0.0.1"])
        .env("GRETA_TTS_REPLAY", "tests/tts")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = async {
        while let Some(line) = lines.next_line().await.unwrap() {
            if line.starts_with("greta-core ready on ") {
                return true;
            }
        }
        false
    };
    let ready = timeout(Duration::from_secs(20), ready).await;
    assert_eq!(ready, Ok(true), "greta-core did not start");
    // Keep its stdout open, or its next line would fail.
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    // Its subscriptions were sent before that line; the broker handles them in the meantime.
    tokio::time::sleep(Duration::from_millis(300)).await;
    child
}

async fn listen(topics: Topics) -> BusClient {
    let subscribe = [
        topics.audio.clone(),
        topics.bap.clone(),
        topics.fap.clone(),
        topics.feedback.clone(),
    ];
    BusClient::connect(BROKER, topics, &subscribe)
        .await
        .unwrap()
}

/// What a core answered to one request.
#[derive(Default)]
struct Answer {
    audio: Vec<Audio>,
    body: Vec<ParamFrame>,
    face: Vec<ParamFrame>,
    feedback: Vec<Feedback>,
}

/// The answer to request `id`, until half a second after its `end`: Java's last body frame may follow it, and the face
/// never stops.
async fn answer(bus: &mut BusClient, id: &RequestId) -> Answer {
    let mut answer = Answer::default();
    let mut ended = false;
    let mut until = Instant::now() + Duration::from_secs(30);
    loop {
        let message = match timeout_at(until, bus.next()).await {
            Err(_) if ended => return answer,
            message => message
                .expect("no end within 30 s")
                .expect("connection closed"),
        };
        match message.unwrap() {
            BusMessage::Audio(a) if a.request_id == id.as_str() => answer.audio.push(a),
            BusMessage::Bap { request_id, frames } if request_id == id.as_str() => {
                answer.body.extend(frames);
            }
            BusMessage::Fap { request_id, frames } if request_id == id.as_str() => {
                answer.face.extend(frames);
            }
            BusMessage::Feedback(f) if f.request_id == id.as_str() => {
                if f.kind != FeedbackKind::Start {
                    ended = true;
                    until = Instant::now() + Duration::from_millis(500);
                }
                answer.feedback.push(f);
            }
            _ => {}
        }
    }
}

#[tokio::test]
#[ignore = "needs Greta running minimal-headless-activemq"]
async fn shadow_01_has_java_audio_frames_and_end() {
    let _core = core().await;
    let mut java = listen(Topics::default()).await;
    let mut rust = listen(Topics::shadow()).await;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let id = RequestId::new(&format!("rscore{nanos:x}")).unwrap();
    let request = fml_request(java.topics(), &id, &fml("01-salutation")).unwrap();
    java.send(request).await.unwrap();
    let (java, rust) = tokio::join!(answer(&mut java, &id), answer(&mut rust, &id));

    let (audio, feedback) = (rust.audio, rust.feedback);
    assert_eq!((java.audio.len(), audio.len()), (1, 1));
    assert!(audio[0].pcm == java.audio[0].pcm, "not Java's audio bytes");
    assert_eq!(audio[0].format, java.audio[0].format);

    // A start 20 ms into a frame loses some; the frames themselves are compared by scripts/check_stage2.py.
    let (frames, java_frames) = (rust.body.len(), java.body.len());
    println!("body frames: Rust {frames}, Java {java_frames}");
    assert!(frames.abs_diff(java_frames) <= 2 && java_frames > 50);
    assert!(rust.body.is_sorted_by_key(|frame| frame.number));

    // One number after the other, where Java skips some; the values are compared by scripts/check_stage3.py.
    let (faces, java_faces) = (rust.face.len(), java.face.len());
    println!("face frames: Rust {faces}, Java {java_faces}");
    assert!(faces >= java_faces && java_faces > 50);
    let next = |pair: &[ParamFrame]| pair[1].number == pair[0].number + 1;
    assert!(rust.face.windows(2).all(next));

    let kinds: Vec<_> = feedback.iter().map(|f| &f.kind).collect();
    assert_eq!(kinds, [&FeedbackKind::Start, &FeedbackKind::End]);
    let length = |f: &[Feedback]| f[1].time_ms - f[0].time_ms;
    let late = feedback[0].time_ms as f64 - audio[0].start_s * 1000.0;
    println!(
        "end - start: Rust {} ms, Java {} ms; start {late:.0} ms after the audio",
        length(&feedback),
        length(&java.feedback)
    );
    // Rule 3 of scripts/check_stage1.py; rule 2 (the length) is measured over several passes.
    assert!((0.0..=40.0).contains(&late), "start {late} ms after audio");
}

/// The kind of each feedback of requests `r…` until nothing came for a second, by request.
async fn told(bus: &mut BusClient, prefix: &str) -> BTreeMap<String, Vec<FeedbackKind>> {
    let mut told: BTreeMap<String, Vec<FeedbackKind>> = BTreeMap::new();
    let mut until = Instant::now() + Duration::from_secs(10);
    while let Ok(message) = timeout_at(until, bus.next()).await {
        if let BusMessage::Feedback(f) = message.expect("connection closed").unwrap()
            && f.request_id.starts_with(prefix)
        {
            told.entry(f.request_id).or_default().push(f.kind);
            until = Instant::now() + Duration::from_secs(1);
        }
    }
    told
}

/// A client may take a request back in the same breath. Java loses some of these cancels (a known bug of Java's); the
/// core finds the request as long as the broker keeps the order of the two topics.
#[tokio::test]
#[ignore = "needs Greta running minimal-headless-activemq"]
async fn a_cancel_right_after_its_request_finds_it() {
    const TIMES: usize = 50;
    let _core = core().await;
    let mut sender = listen(Topics::default()).await;
    let mut java = listen(Topics::default()).await;
    let mut rust = listen(Topics::shadow()).await;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let prefix = format!("rsrace{nanos:x}-");
    let send = async {
        for i in 0..TIMES {
            let id = RequestId::new(&format!("{prefix}{i}")).unwrap();
            let request = fml_request(sender.topics(), &id, &fml("02-phrase-neutre")).unwrap();
            let cancel = cancel_request(sender.topics(), &id);
            sender.send(request).await.unwrap();
            sender.send(cancel).await.unwrap();
            // Past the end of the rest pose, 0.8 s long; what the sender hears itself must not pile up.
            let next = Instant::now() + Duration::from_millis(900);
            while let Ok(message) = timeout_at(next, sender.next()).await {
                message.expect("connection closed").unwrap();
            }
        }
    };
    let ((), java, rust) = tokio::join!(send, told(&mut java, &prefix), told(&mut rust, &prefix));

    let lost = |told: &BTreeMap<String, Vec<FeedbackKind>>| {
        let stopped =
            |kind: &FeedbackKind| matches!(kind, FeedbackKind::Stopped | FeedbackKind::Dead);
        let found = |i: &usize| {
            let kinds = told.get(&format!("{prefix}{i}"));
            kinds.is_some_and(|kinds| kinds.last().is_some_and(stopped))
        };
        (0..TIMES).filter(|i| !found(i)).collect::<Vec<_>>()
    };
    println!(
        "cancels lost: Rust {:?}, Java {:?}",
        lost(&rust),
        lost(&java)
    );
    assert_eq!(rust.len(), TIMES, "requests told of");
    assert_eq!(lost(&rust), [] as [usize; 0]);
}
