//! greta-bus against a running Greta. Ignored by default (CI has no Greta); run with
//!     GRETA_TTS_REPLAY=tests/tts ./run.sh minimal-headless-activemq      (see BUILD.md)
//!     uv run python tests/wait_greta.py
//!     cargo test -p greta-bus --test live -- --ignored --test-threads=1
//! One test at a time: Greta handles one FML at a time and a request's idle frames run into the next one.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use greta_bus::client::BusClient;
use greta_bus::messages::{BusMessage, Feedback, FeedbackKind, Topics};
use greta_bus::requests::{RequestId, cancel_request, fml_request};
use tokio::time::timeout;

const BROKER: &str = "127.0.0.1:61613";

fn repo_file(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(path)
}

fn fresh_id(prefix: &str) -> RequestId {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    RequestId::new(&format!("{prefix}{nanos:x}")).unwrap()
}

/// Duration recorded in tests/golden/<name>/audio.json, read without a JSON library: `"duration": <s>,`.
fn golden_duration(name: &str) -> f64 {
    let text =
        std::fs::read_to_string(repo_file(&format!("tests/golden/{name}/audio.json"))).unwrap();
    let after = text.split("\"duration\":").nth(1).unwrap();
    after
        .split([',', '}'])
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

async fn connect() -> BusClient {
    let topics = Topics::default();
    let subscribe = vec![
        topics.fap.clone(),
        topics.bap.clone(),
        topics.audio.clone(),
        topics.feedback.clone(),
    ];
    BusClient::connect(BROKER, topics, &subscribe)
        .await
        .unwrap()
}

async fn next_message(bus: &mut BusClient) -> BusMessage {
    timeout(Duration::from_secs(60), bus.next())
        .await
        .expect("no message within 60 s")
        .expect("connection closed")
        .unwrap()
}

fn feedback_of<'a>(msg: &'a BusMessage, id: &RequestId) -> Option<&'a FeedbackKind> {
    match msg {
        BusMessage::Feedback(Feedback {
            request_id, kind, ..
        }) if request_id == id.as_str() => Some(kind),
        _ => None,
    }
}

#[tokio::test]
#[ignore = "needs Greta running minimal-headless-activemq"]
async fn speaks_an_fml_and_reports_start_frames_audio_and_end() {
    let mut bus = connect().await;
    let id = fresh_id("rslive");
    let fml = std::fs::read_to_string(repo_file("tests/fml/01-salutation.xml")).unwrap();
    bus.send(fml_request(bus.topics(), &id, &fml).unwrap())
        .await
        .unwrap();

    let (mut started, mut fap, mut bap, mut audio_s) = (false, 0, 0, 0.0);
    loop {
        let msg = next_message(&mut bus).await;
        match (&msg, feedback_of(&msg, &id)) {
            (_, Some(FeedbackKind::Start)) => started = true,
            (_, Some(FeedbackKind::End)) => break,
            (_, Some(other)) => panic!("unexpected feedback {other:?}"),
            (BusMessage::Fap { request_id, frames }, _) if request_id == id.as_str() => {
                fap += frames.len()
            }
            (BusMessage::Bap { request_id, frames }, _) if request_id == id.as_str() => {
                bap += frames.len()
            }
            (BusMessage::Audio(a), _) if a.request_id == id.as_str() => audio_s += a.duration_s(),
            _ => {}
        }
    }
    assert!(started, "no start feedback before the end");
    assert!(fap > 0 && bap > 0, "fap {fap}, bap {bap}");
    let golden = golden_duration("01-salutation");
    assert!(
        (audio_s - golden).abs() <= 0.05,
        "audio {audio_s} s, golden {golden} s (tolerances.toml: audio_s = 0.05)"
    );
}

#[tokio::test]
#[ignore = "needs Greta running minimal-headless-activemq"]
async fn cancel_stops_a_request_with_stopped_feedback() {
    let mut bus = connect().await;
    let id = fresh_id("rscancel");
    let fml = std::fs::read_to_string(repo_file("tests/fml/11-phrase-longue.xml")).unwrap();
    bus.send(fml_request(bus.topics(), &id, &fml).unwrap())
        .await
        .unwrap();
    while feedback_of(&next_message(&mut bus).await, &id) != Some(&FeedbackKind::Start) {}
    tokio::time::sleep(Duration::from_millis(500)).await;
    bus.send(cancel_request(bus.topics(), &id)).await.unwrap();
    loop {
        match feedback_of(&next_message(&mut bus).await, &id) {
            Some(FeedbackKind::Stopped) => break,
            Some(other) => panic!("expected stopped, got {other:?}"),
            None => {}
        }
    }
}

/// Regression test for the zero-length request race: with the reference timings, a laugh after a sentence must get
/// `start` then `end`, never `dead`. 10 rounds: before the fix, at least one round failed in every run seen (3/10 to
/// 6/10).
#[tokio::test]
#[ignore = "needs Greta running minimal-headless-activemq"]
async fn a_laugh_after_a_sentence_gets_start_then_end_every_time() {
    let mut bus = connect().await;
    let mut failures = Vec::new();
    for round in 1..=10 {
        for name in ["09-emotion-colere", "10-rire"] {
            let id = fresh_id("rsround");
            let fml = std::fs::read_to_string(repo_file(&format!("tests/fml/{name}.xml"))).unwrap();
            bus.send(fml_request(bus.topics(), &id, &fml).unwrap())
                .await
                .unwrap();
            let mut kinds = Vec::new();
            while !matches!(
                kinds.last(),
                Some(FeedbackKind::End | FeedbackKind::Stopped | FeedbackKind::Dead)
            ) {
                match timeout(Duration::from_secs(30), bus.next()).await {
                    Ok(Some(Ok(msg))) => kinds.extend(feedback_of(&msg, &id).cloned()),
                    Ok(Some(Err(_))) => {}
                    Ok(None) => panic!("connection closed"),
                    Err(_) => {
                        kinds.push(FeedbackKind::Other("no end in 30 s".into()));
                        break;
                    }
                }
            }
            if kinds != [FeedbackKind::Start, FeedbackKind::End] {
                failures.push(format!("round {round}, {name}: {kinds:?}"));
            }
            tokio::time::sleep(Duration::from_secs(2)).await; // reference settle (0.5 s) + pause (1.5 s)
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
