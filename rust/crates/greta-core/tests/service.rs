//! The service without the broker: what it publishes for the messages it receives, on a clock the test moves.

mod common;

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;

use common::{VOICE, camille, fml, tts};
use greta_bus::frames::ParamFrame;
use greta_bus::messages::{Audio, BusMessage, Feedback, FeedbackKind, Topics, decode};
use greta_bus::requests::Outgoing;
use greta_core::character::Character;
use greta_core::draw::RandomDraw;
use greta_core::face::lips::{LipModel, LipSettings};
use greta_core::fml::{self, Intention};
use greta_core::mode::Mode;
use greta_core::prepare::Preparer;
use greta_core::service::Service;
use greta_core::signals::Signal;
use greta_tts::worker::{Replay, Synthesis, Synthesizer};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// A service and its clock.
struct Bench {
    service: Service,
    preparer: Preparer,
    now: Cell<f64>,
}

impl Bench {
    fn new(tts: Replay) -> Bench {
        Bench::drawing(tts, 1)
    }

    /// One whose planner draws by `seed`.
    fn drawing(tts: Replay, seed: u64) -> Bench {
        Bench::with(camille(), Box::new(tts), seed)
    }

    fn with(character: Character, tts: Box<dyn Synthesizer + Send>, seed: u64) -> Bench {
        let (character, draw) = (Arc::new(character), RandomDraw::new(seed));
        let service = Service::new(Topics::shadow(), &character, 0.0).unwrap();
        Bench {
            service,
            preparer: Preparer::new(character, VOICE, tts, Box::new(draw)),
            now: Cell::new(10.0),
        }
    }

    /// The answer to a message, and to the end of the preparation if it asks for one.
    fn receive(&mut self, message: &BusMessage) -> Vec<BusMessage> {
        let mut published = self.queue(message);
        while let Some(intentions) = self.service.next_job() {
            published.extend(self.prepare(intentions));
        }
        published
    }

    /// The answer to a message; a request waits.
    fn queue(&mut self, message: &BusMessage) -> Vec<BusMessage> {
        let now = &self.now;
        read(self.service.handle(message, &|| now.get()))
    }

    fn prepare(&mut self, intentions: Vec<Intention>) -> Vec<BusMessage> {
        let (signals, now) = (self.preparer.prepare(intentions), &self.now);
        read(self.service.prepared(signals, &|| now.get()))
    }

    /// The answer to a request alone, on another clock.
    fn start(&mut self, request: &BusMessage, clock: &dyn Fn() -> f64) -> Vec<Outgoing> {
        assert!(self.service.handle(request, clock).is_empty());
        let intentions = self.service.next_job().unwrap();
        let signals = self.preparer.prepare(intentions);
        self.service.prepared(signals, clock)
    }

    /// A request of the core's own, which waits for its turn.
    fn submit(&mut self, name: &str, mode: Mode, document: &str) {
        let intentions = fml::parse(&fml(document)).unwrap();
        self.service.submit(name, mode, intentions);
    }

    /// The next one that waits, prepared and started.
    fn prepare_next(&mut self) -> Vec<BusMessage> {
        let intentions = self.service.next_job().unwrap();
        self.prepare(intentions)
    }

    fn nod(&mut self) -> Vec<BusMessage> {
        let now = &self.now;
        let published = self.service.play_now("nod", &nod(), &|| now.get());
        read(published)
    }

    fn silence(&mut self) -> Vec<BusMessage> {
        let now = &self.now;
        read(self.service.silence("hush", &|| now.get()))
    }

    fn poll_at(&mut self, now: f64) -> Vec<BusMessage> {
        self.now.set(now);
        read(self.service.poll(now))
    }

    /// Moves the clock from message to message until `now`; what was published on the way.
    fn play_until(&mut self, now: f64) -> Vec<BusMessage> {
        let mut published = Vec::new();
        while let Some(due) = self.service.next_due().filter(|due| due + 0.001 <= now) {
            published.extend(self.poll_at(due + 0.001));
        }
        self.now.set(now);
        published
    }

    /// Moves the clock from message to message until half a second after an `end` with nothing but the face since,
    /// which goes on for ever; what was published on the way.
    fn play_to_the_end(&mut self) -> Vec<BusMessage> {
        let mut published = Vec::new();
        let (mut ended, mut last) = (false, 0.0);
        let until = self.now.get() + 60.0;
        while let Some(due) = self.service.next_due()
            && !(ended && due > last + 0.5)
        {
            assert!(due < until, "no end within a minute");
            for message in self.poll_at(due + 0.001) {
                if let BusMessage::Feedback(feedback) = &message {
                    ended = feedback.kind == FeedbackKind::End;
                }
                if !matches!(message, BusMessage::Fap { .. }) {
                    last = due;
                }
                published.push(message);
            }
        }
        published
    }
}

/// The published messages as a client of the shadow topics reads them.
fn read(published: Vec<Outgoing>) -> Vec<BusMessage> {
    published
        .iter()
        .map(|out| decode(&Topics::shadow(), &out.destination, &out.headers, &out.body).unwrap())
        .collect()
}

fn request(id: &str, name: &str) -> BusMessage {
    BusMessage::Fml {
        content_id: Some(id.into()),
        fml: fml(name),
    }
}

/// A request whose root says how it joins the others.
fn composed(id: &str, name: &str, attributes: &str) -> BusMessage {
    BusMessage::Fml {
        content_id: Some(id.into()),
        fml: fml(name).replacen("<fml-apml", &format!("<fml-apml {attributes}"), 1),
    }
}

const APPEND: &str = r#"composition="append""#;
const REPLACE: &str = r#"composition="replace""#;
const HALT: &str = r#"composition="replace" reaction_type="HALT""#;

/// The turn manager's shortest nod, of 1 s.
fn nod() -> Vec<Signal> {
    let file = common::repo().join("bin/Examples/DemoEN/backchannel/woz_nod_short.xml");
    let xml = common::files::as_sent(&std::fs::read(file).unwrap());
    fml::parse_with_bml(&xml).unwrap().heads
}

fn cancel(id: &str) -> BusMessage {
    BusMessage::Cancel {
        request_id: id.into(),
    }
}

fn audio(message: &BusMessage) -> &Audio {
    match message {
        BusMessage::Audio(audio) => audio,
        other => panic!("not audio: {other:?}"),
    }
}

/// The numbers of the body frames of `request`, one a message, in order.
fn frames(request: &str, messages: &[BusMessage]) -> Vec<i32> {
    messages
        .iter()
        .filter_map(|message| match message {
            BusMessage::Bap { request_id, frames } if request_id == request => {
                assert_eq!(frames.len(), 1);
                Some(frames[0].number)
            }
            _ => None,
        })
        .collect()
}

/// The face frames, one a message, in order, each with its request.
fn faces(messages: &[BusMessage]) -> Vec<(&str, &ParamFrame)> {
    let faces = messages.iter().filter_map(|message| match message {
        BusMessage::Fap { request_id, frames } => {
            assert_eq!(frames.len(), 1);
            Some((request_id.as_str(), &frames[0]))
        }
        _ => None,
    });
    faces.collect()
}

/// When `request` got this feedback, in seconds.
fn time_of(request: &str, wanted: FeedbackKind, messages: &[BusMessage]) -> f64 {
    let mut times = messages.iter().filter_map(|message| match message {
        BusMessage::Feedback(f) if f.request_id == request && f.kind == wanted => {
            Some(f.time_ms as f64 / 1000.0)
        }
        _ => None,
    });
    let time = times.next();
    time.unwrap_or_else(|| panic!("no {wanted:?} of {request}"))
}

/// The requests of the body and face frames.
fn shown(messages: &[BusMessage]) -> Vec<&str> {
    let ids = messages.iter().filter_map(|message| match message {
        BusMessage::Bap { request_id, .. } | BusMessage::Fap { request_id, .. } => {
            Some(request_id.as_str())
        }
        _ => None,
    });
    ids.collect()
}

/// `(request, kind)` of each feedback; the others are frames.
fn kinds(messages: &[BusMessage]) -> Vec<(&str, FeedbackKind)> {
    messages
        .iter()
        .filter_map(|message| match message {
            BusMessage::Feedback(Feedback {
                request_id, kind, ..
            }) => Some((request_id.as_str(), kind.clone())),
            BusMessage::Bap { .. } | BusMessage::Fap { .. } => None,
            other => panic!("neither feedback nor frame: {other:?}"),
        })
        .collect()
}

fn java(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/java")
        .join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn a_spoken_request_gives_javas_audio_then_start_and_end() {
    let mut bench = Bench::new(tts());
    let published = bench.receive(&request("r1", "01-salutation"));
    assert_eq!(published.len(), 1);
    let audio = audio(&published[0]);
    assert_eq!((audio.request_id.as_str(), audio.start_s), ("r1", 10.0));
    let format = &audio.format;
    assert_eq!(
        (
            format.encoding.as_str(),
            format.sample_rate,
            format.sample_size_bits
        ),
        ("PCM_SIGNED", 16000.0, 16)
    );
    assert_eq!(
        (
            format.channels,
            format.frame_size,
            format.frame_rate,
            format.big_endian
        ),
        (1, 2, 16000.0, false)
    );
    let recorded = java("01-1");
    let sha: String = Sha256::digest(&audio.pcm)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(sha, recorded["audio_sha256"].as_str().unwrap());

    let mut feedback = bench.play_to_the_end();
    assert_eq!(
        kinds(&feedback),
        [("r1", FeedbackKind::Start), ("r1", FeedbackKind::End)]
    );
    feedback.retain(|message| matches!(message, BusMessage::Feedback(_)));
    let BusMessage::Feedback(end) = &feedback[1] else {
        unreachable!()
    };
    let after_audio = end.time_ms - 10_000;
    let expected = recorded["end_after_audio_ms"].as_i64().unwrap();
    // The seeded draw may choose another boundary than Java's: up to 23 ms apart.
    assert!(
        (after_audio - expected).abs() <= 40,
        "end {after_audio} ms after the audio, Java {expected}"
    );
}

/// A laugh.
#[test]
fn request_without_audio_ends() {
    let mut bench = Bench::new(tts());
    assert_eq!(bench.receive(&request("r1", "10-rire")), []);
    assert_eq!(
        kinds(&bench.play_to_the_end()),
        [("r1", FeedbackKind::Start), ("r1", FeedbackKind::End)]
    );
}

/// What the core answers at once to a request it cannot play.
fn dead(id: &str, time_ms: i64) -> BusMessage {
    BusMessage::Feedback(Feedback {
        request_id: id.into(),
        kind: FeedbackKind::Dead,
        time_ms,
    })
}

#[test]
fn a_request_that_cannot_be_played_is_dead_and_the_next_one_plays() {
    let mut bench = Bench::new(tts());
    let untyped = "<fml-apml><fml><performative id=\"p1\" start=\"0\" end=\"1\"/></fml></fml-apml>";
    for bad in ["", "not xml", "<fml-apml>", untyped] {
        let message = BusMessage::Fml {
            content_id: Some("bad".into()),
            fml: bad.into(),
        };
        assert_eq!(bench.receive(&message), [dead("bad", 10_000)], "{bad:?}");
        assert_eq!(bench.service.next_due(), None, "{bad:?}");
    }
    // Java plays these without telling when they start or end (`Realizer.java:220-227`): not ported.
    for id in ["py-stop-1", "renew1"] {
        let answer = bench.receive(&request(id, "01-salutation"));
        assert_eq!(answer, [dead(id, 10_000)], "{id}");
        assert_eq!(bench.service.next_due(), None, "{id}");
    }
    assert_eq!(bench.receive(&request("r1", "01-salutation")).len(), 1);
}

/// As a request that is played: the root's `id`, the header's, or `FMLReceiver`; nothing for an id Java never reports.
#[test]
fn a_refused_request_is_named_as_in_java() {
    let mut bench = Bench::new(tts());
    let mut answer = |content_id: Option<&str>, fml: &str| {
        bench.receive(&BusMessage::Fml {
            content_id: content_id.map(String::from),
            fml: fml.into(),
        })
    };
    let untyped = r#"<fml-apml id="own"><fml><beat id="b1" start="0" end="1"/></fml></fml-apml>"#;
    assert_eq!(answer(Some("header"), untyped), [dead("own", 10_000)]);
    assert_eq!(answer(Some("header"), "<"), [dead("header", 10_000)]);
    assert_eq!(answer(None, "<"), [dead("FMLReceiver", 10_000)]);
    assert_eq!(answer(Some("backchannel-1"), "<"), []);
}

/// `CancelableFMLReceiver.java:117-118`: the root's `id`, else the `content-id` header, else `FMLReceiver`.
#[test]
fn the_request_id_is_the_roots_then_the_headers_then_a_default() {
    let laugh = |root: &str| {
        format!(
            "<fml-apml{root}><fml><laugh id=\"l1\" start=\"0\" end=\"3\" intensity=\"0.8\"/></fml></fml-apml>"
        )
    };
    for (root, content_id, expected) in [
        (" id=\"root\"", Some("header"), "root"),
        ("", Some("header"), "header"),
        ("", None, "FMLReceiver"),
        // Root attributes that nobody reads are logged and ignored.
        (
            " composition=\"replace\" mood=\"x\"",
            Some("header"),
            "header",
        ),
    ] {
        let mut bench = Bench::new(tts());
        let message = BusMessage::Fml {
            content_id: content_id.map(str::to_string),
            fml: laugh(root),
        };
        assert_eq!(bench.receive(&message), []);
        assert_eq!(
            kinds(&bench.play_to_the_end()),
            [
                (expected, FeedbackKind::Start),
                (expected, FeedbackKind::End)
            ],
            "{root:?} {content_id:?}"
        );
    }
}

/// 04 lasts 26 frames in Java. The clock is at 10.0 s, frame 250, when the request is received.
#[test]
fn body_frames_go_out_on_their_time() {
    let mut bench = Bench::new(tts());
    let audio_only = bench.receive(&request("r1", "04-geste-battement"));
    assert!(frames("r1", &audio_only).is_empty());
    assert_eq!(bench.service.next_due(), Some(10.0));
    assert_eq!(frames("r1", &bench.poll_at(10.001)), [250]);
    assert_eq!(bench.service.next_due(), Some(10.04));
    assert!(frames("r1", &bench.poll_at(10.03)).is_empty());
    assert_eq!(frames("r1", &bench.poll_at(10.09)), [251, 252]);
    let rest = frames("r1", &bench.play_to_the_end());
    let expected: Vec<i32> = (253..253 + rest.len() as i32).collect();
    assert_eq!(rest, expected);
}

/// 01 starts at 10.0 s, frame 250.
#[test]
fn face_frames_go_out_on_their_time() {
    let mut bench = Bench::new(tts());
    let audio_only = bench.receive(&request("r1", "01-salutation"));
    assert!(faces(&audio_only).is_empty());
    let numbers = |messages: &[BusMessage]| -> Vec<i32> {
        let faces = faces(messages);
        assert!(faces.iter().all(|(id, _)| *id == "r1"));
        faces.iter().map(|(_, frame)| frame.number).collect()
    };
    assert_eq!(numbers(&bench.poll_at(10.001)), [250]);
    assert!(numbers(&bench.poll_at(10.03)).is_empty());
    assert_eq!(numbers(&bench.poll_at(10.09)), [251, 252]);
    let rest = numbers(&bench.play_to_the_end());
    let expected: Vec<i32> = (253..253 + rest.len() as i32).collect();
    assert_eq!(rest, expected);
    assert!(rest.len() > 50, "{}", rest.len());
}

#[test]
fn the_face_goes_on_after_the_end() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "08-emotion-surprise"));
    let played = bench.play_to_the_end();
    let last = faces(&played).last().unwrap().1.clone();
    let mut since = Vec::new();
    for _ in 0..50 {
        let due = bench.service.next_due().unwrap();
        since.extend(bench.poll_at(due + 0.001));
    }
    assert_eq!(
        (faces(&since).len(), since.len()),
        (50, 50),
        "only the face"
    );
    for (number, (id, frame)) in (last.number + 1..).zip(faces(&since)) {
        assert_eq!((id, frame.number), ("r1", number));
        assert_eq!(frame.values, last.values);
    }
}

/// Speaks the first sentence only.
struct FailsLater(Option<Replay>);

impl Synthesizer for FailsLater {
    fn synthesize(&mut self, ssml: &str, voice: &str) -> Result<Synthesis, String> {
        let mut replay = self.0.take().ok_or("no voice left")?;
        replay.synthesize(ssml, voice)
    }
}

/// Java plays the request without its sound, and says `start` and `end`.
#[test]
fn a_speech_without_audio_is_dead() {
    let mut bench = Bench::with(camille(), Box::new(FailsLater(Some(tts()))), 1);
    bench.receive(&request("r1", "08-emotion-surprise"));
    let played = bench.play_to_the_end();
    let held = faces(&played).last().unwrap().1.values.clone();
    let time_ms = (bench.now.get() * 1000.0) as i64;
    let answer = bench.receive(&request("r2", "08-emotion-surprise"));
    assert_eq!(answer, [dead("r2", time_ms)]);
    let played = bench.play_until(bench.now.get() + 1.0);
    assert_eq!(kinds(&played), []);
    let faces = faces(&played);
    assert!(faces.len() > 10, "{}", faces.len());
    for (id, frame) in faces {
        assert_eq!((id, &frame.values), ("r1", &held));
    }
}

/// `a1`, which the TTS gives, has no targets in this character's data: Java's lips would stop with a null pointer.
#[test]
fn a_refused_phoneme_refuses_the_whole_request() {
    let data = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("only-a.xml");
    std::fs::write(&data, "<lipdata><vowel name=\"a\"/></lipdata>").unwrap();
    let settings = LipSettings {
        weights: [1.0; 7],
        tension_upper: 0.0,
        tension_lower: 0.0,
    };
    let mut character = camille();
    character.lips = LipModel::load(&data, &settings).unwrap();
    let mut bench = Bench::with(character, Box::new(tts()), 1);
    let answer = bench.receive(&request("r1", "01-salutation"));
    assert_eq!(answer, [dead("r1", 10_000)]);
    assert_eq!(bench.service.next_due(), None);
    assert_eq!(bench.receive(&request("r2", "10-rire")), []);
    assert_eq!(
        kinds(&bench.play_to_the_end()),
        [("r2", FeedbackKind::Start), ("r2", FeedbackKind::End)]
    );
}

/// How many frames of `request` come before its first one that turns the neck.
fn still_frames(bench: &mut Bench, request: &str) -> usize {
    let mut still = 0;
    loop {
        let due = bench
            .service
            .next_due()
            .expect("a frame that turns the neck");
        for message in bench.poll_at(due + 0.001) {
            match message {
                BusMessage::Bap { request_id, frames } if request_id == request => {
                    if frames[0].value(52).is_some() {
                        return still;
                    }
                    still += 1;
                }
                _ => {}
            }
        }
    }
}

/// A known bug of Java's: once a gaze finds the neck turned to the right, as the head of 07's boundary turns it after
/// 3.4 s, the head starts 0.05 s earlier with every gaze, so that one frame less sets nothing.
#[test]
fn a_gaze_looks_at_the_neck() {
    // Of the boundary's heads, 8 draws one to the right.
    let mut bench = Bench::drawing(tts(), 8);
    bench.now.set(10.013);
    bench.receive(&request("r1", "07-emotion-tristesse"));
    assert_eq!(still_frames(&mut bench, "r1"), 2);
    bench.poll_at(13.493);
    bench.receive(&request("r2", "15-regard"));
    // Its first frame has the number of the last one of r1: it does not go out.
    assert_eq!(still_frames(&mut bench, "r2"), 0);
    bench.play_to_the_end();
    bench.now.set(30.013);
    bench.receive(&request("r3", "15-regard"));
    assert_eq!(still_frames(&mut bench, "r3"), 1);
}

/// 06 has only speech and a face: its body frames set nothing, but they go out. At its end the planner may draw a head
/// for the boundary, as this one does.
#[test]
fn speech_only_request_sends_empty_frames() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "06-emotion-joie"));
    let mut empty = 0;
    for message in bench.play_to_the_end() {
        if let BusMessage::Bap { frames, .. } = message {
            assert_eq!(frames[0].values.len(), 295);
            let mut set = (1..=295).filter(|channel| frames[0].value(*channel).is_some());
            match set.next() {
                None => empty += 1,
                Some(first) => assert!(first >= 51 && set.all(|channel| channel <= 71)),
            }
        }
    }
    assert!(empty > 50, "{empty}");
}

/// Each request gets its own number in `content-id`, as `IDProvider` gives.
#[test]
fn requests_are_numbered() {
    let mut bench = Bench::new(tts());
    let mut content_id = |id: &str| {
        let out = bench.start(&request(id, "01-salutation"), &|| 10.0);
        let header = out[0].headers.iter().find(|(name, _)| name == "content-id");
        header.unwrap().1.clone()
    };
    let (first, second) = (content_id("a"), content_id("a"));
    assert!(first.starts_with("a_") && second.starts_with("a_"));
    assert_ne!(first, second);
}

/// A body message has its request's number too, then the wall clock's time (`BAPSender.java:56`).
#[test]
fn a_body_message_tells_both_clocks() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("a", "04-geste-battement"));
    bench.receive(&request("b", "04-geste-battement"));
    let out = &bench.service.poll(10.0)[0];
    let header = |wanted: &str| {
        let header = out.headers.iter().find(|(name, _)| name == wanted);
        header.unwrap().1.clone()
    };
    assert_eq!(header("usertime"), "10000");
    let wall = header("content-creation-time");
    assert!(wall.parse::<u64>().unwrap() > 1_700_000_000_000, "{wall}");
    assert_eq!(header("content-id"), format!("b_1{wall}"));
}

/// The clock is read after planning, which includes the TTS: the request starts when it is ready to play.
#[test]
fn a_request_starts_when_its_planning_is_done() {
    let mut bench = Bench::new(tts());
    let reads = Cell::new(0);
    let message = request("r1", "01-salutation");
    let published = read(bench.start(&message, &|| {
        reads.set(reads.get() + 1);
        20.0 + f64::from(reads.get())
    }));
    assert_eq!(
        audio(&published[0]).start_s,
        21.0,
        "first read of the clock"
    );
    // Registered at 22, after its start: `start` goes out with the audio.
    assert_eq!(kinds(&published[1..]), [("r1", FeedbackKind::Start)]);
}

/// Not only the request it names, as in Java.
#[test]
fn a_cancel_stops_everything() {
    use FeedbackKind::{End, Start, Stopped};
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "11-phrase-longue"));
    bench.play_until(11.0);
    bench.receive(&request("r2", "06-emotion-joie"));
    bench.play_until(12.0);
    let stopped = bench.receive(&cancel("r1"));
    assert_eq!(kinds(&stopped), [("r1", Stopped), ("r2", Stopped)]);
    assert_eq!(stopped.len(), 2, "no audio");
    let after = bench.play_to_the_end();
    assert_eq!(kinds(&after), [("cancel-r1", Start), ("cancel-r1", End)]);
    let start = time_of("cancel-r1", Start, &after);
    let end = time_of("cancel-r1", End, &after);
    assert!((start - 12.0).abs() < 0.005, "{start}");
    assert!((end - start - 0.8).abs() < 0.005, "{start} {end}");
    assert_eq!(frames("r1", &after).len() + frames("r2", &after).len(), 0);
    assert!(frames("cancel-r1", &after).len() >= 20);
    // The lips of two frames were handed over already.
    let faces = faces(&after);
    let old = faces.iter().filter(|(id, _)| *id != "cancel-r1");
    assert!(old.count() <= 2);
}

#[test]
fn a_cancel_empties_the_queue() {
    use FeedbackKind::{Dead, Stopped};
    let queue = || {
        let mut bench = Bench::new(tts());
        bench.receive(&request("r1", "04-geste-battement"));
        bench.play_until(10.2);
        bench.receive(&composed("r2", "06-emotion-joie", APPEND));
        bench.receive(&composed("r3", "11-phrase-longue", APPEND));
        bench.play_until(10.5);
        let stopped = bench.receive(&cancel("r3"));
        assert_eq!(
            kinds(&stopped),
            [("r2", Dead), ("r3", Dead), ("r1", Stopped)]
        );
        let after = bench.play_until(10.6);
        (bench, after)
    };
    let (mut bench, mut after) = queue();
    after.extend(bench.play_to_the_end());
    after.extend(bench.play_until(30.0));
    let shown = shown(&after);
    assert!(shown.len() > 400);
    assert!(shown.iter().all(|id| !["r2", "r3"].contains(id)));

    let (mut bench, _) = queue();
    let now = bench.receive(&request("r4", "02-phrase-neutre"));
    assert_eq!(audio(&now[0]).start_s, 10.6);

    let (mut bench, _) = queue();
    let next = bench.receive(&composed("r4", "02-phrase-neutre", APPEND));
    let start = audio(&next[0]).start_s;
    assert!((start - 11.2986).abs() < 1e-3, "{start}");
}

#[test]
fn a_finished_request_can_be_cancelled() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "02-phrase-neutre"));
    bench.play_to_the_end();
    bench.receive(&request("r2", "11-phrase-longue"));
    let now = bench.now.get();
    bench.play_until(now + 1.0);
    let stopped = bench.receive(&cancel("r1"));
    assert_eq!(kinds(&stopped), [("r2", FeedbackKind::Stopped)]);
    let after = bench.play_to_the_end();
    assert_eq!(kinds(&after)[1], ("cancel-r1", FeedbackKind::End));
}

/// What a cancel plays cannot be cancelled either, as in Java.
#[test]
fn requests_are_prepared_one_at_a_time_in_order() {
    let mut bench = Bench::new(tts());
    for (id, name) in [("r1", "02-phrase-neutre"), ("r2", "10-rire")] {
        assert_eq!(bench.queue(&request(id, name)), []);
    }
    let first = bench.service.next_job().unwrap();
    assert!(bench.service.next_job().is_none(), "one at a time");
    assert_eq!(audio(&bench.prepare(first)[0]).request_id, "r1");
    let second = bench.service.next_job().unwrap();
    bench.prepare(second);
    assert!(bench.service.next_job().is_none());
    let played = bench.play_until(10.1);
    let started = [("r1", FeedbackKind::Start), ("r2", FeedbackKind::Start)];
    assert_eq!(kinds(&played)[..2], started);
}

/// `A` plays, the sentence of `B` is being made, `C` waits.
fn busy() -> (Bench, Vec<Intention>) {
    let mut bench = Bench::new(tts());
    bench.receive(&request("A", "11-phrase-longue"));
    bench.play_until(11.0);
    bench.queue(&request("B", "06-emotion-joie"));
    let job = bench.service.next_job().unwrap();
    bench.queue(&request("C", "02-phrase-neutre"));
    (bench, job)
}

/// The sentence being made is finished, and nobody hears it.
#[test]
fn a_cancel_acts_while_a_sentence_is_made() {
    use FeedbackKind::{Dead, End, Start, Stopped};
    // The cancel of any of them stops them all.
    for id in ["A", "B", "C"] {
        let (mut bench, job) = busy();
        let stopped = bench.queue(&cancel(id));
        let told = [("B", Dead), ("C", Dead), ("A", Stopped)];
        assert_eq!(kinds(&stopped), told, "{id}");
        assert_eq!(stopped.len(), 3, "no audio");
        assert!(bench.service.next_job().is_none(), "the voice is busy");
        let rest = format!("cancel-{id}");
        assert_eq!(kinds(&bench.play_until(11.1)), [(rest.as_str(), Start)]);

        bench.queue(&request("D", "02-phrase-neutre"));
        assert_eq!(bench.prepare(job), []);
        let job = bench.service.next_job().unwrap();
        assert_eq!(audio(&bench.prepare(job)[0]).request_id, "D");
        let after = bench.play_to_the_end();
        let told = [("D", Start), (rest.as_str(), End), ("D", End)];
        assert_eq!(kinds(&after), told);
        assert!(shown(&after).iter().all(|id| !["A", "B", "C"].contains(id)));
    }
}

/// The rest pose is played over nothing, as when the request is over.
#[test]
fn a_cancel_over_nothing_but_waiting_requests() {
    use FeedbackKind::{Dead, End, Start};
    let mut bench = Bench::new(tts());
    bench.queue(&request("r1", "02-phrase-neutre"));
    assert_eq!(kinds(&bench.queue(&cancel("r1"))), [("r1", Dead)]);
    assert!(bench.service.next_job().is_none());
    let after = bench.play_to_the_end();
    assert_eq!(kinds(&after), [("cancel-r1", Start), ("cancel-r1", End)]);
}

/// What plays goes on until the other one can start.
#[test]
fn a_replace_waits_its_turn() {
    use FeedbackKind::{Start, Stopped};
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "11-phrase-longue"));
    bench.play_until(11.0);
    assert_eq!(
        bench.queue(&composed("r2", "02-phrase-neutre", REPLACE)),
        []
    );
    let job = bench.service.next_job().unwrap();
    let meanwhile = bench.play_until(12.0);
    assert_eq!(kinds(&meanwhile), []);
    assert!(frames("r1", &meanwhile).len() > 20);
    let started = bench.prepare(job);
    assert_eq!(audio(&started[0]).start_s, 12.0);
    assert_eq!(kinds(&started[1..]), [("r1", Stopped)]);
    assert_eq!(kinds(&bench.play_until(12.1)), [("r2", Start)]);
}

#[test]
fn an_unknown_cancel_changes_nothing() {
    let mut bench = Bench::new(tts());
    assert_eq!(bench.receive(&cancel("r1")), []);
    assert_eq!(bench.service.next_due(), None);
    bench.receive(&request("r1", "01-salutation"));
    bench.play_until(10.5);
    assert_eq!(bench.receive(&cancel("r2")), []);
    // Refused, so never played.
    bench.receive(&request("stop-r3", "01-salutation"));
    assert_eq!(bench.receive(&cancel("stop-r3")), []);
    let after = bench.play_to_the_end();
    assert_eq!(kinds(&after), [("r1", FeedbackKind::End)]);
    bench.receive(&cancel("r1"));
    bench.play_to_the_end();
    assert_eq!(bench.receive(&cancel("cancel-r1")), []);
    let now = bench.now.get();
    assert!(kinds(&bench.play_until(now + 2.0)).is_empty());
}

/// Playing it again does not help it, as in Java.
#[test]
fn the_201st_request_forgets_the_first() {
    let mut bench = Bench::new(tts());
    for i in (0..200).chain([0, 200]) {
        bench.receive(&request(&format!("r{i}"), "10-rire"));
    }
    bench.play_to_the_end();
    assert_eq!(bench.service.next_due(), None);
    bench.receive(&cancel("r0"));
    assert_eq!(bench.service.next_due(), None);
    bench.receive(&cancel("r1"));
    let after = bench.play_to_the_end();
    assert_eq!(
        kinds(&after),
        [
            ("cancel-r1", FeedbackKind::Start),
            ("cancel-r1", FeedbackKind::End)
        ]
    );
}

/// The audio, what stops, then the `start` when it is past already (`Realizer.java:230-241`).
#[test]
fn a_replace_stops_the_others_then_starts() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "11-phrase-longue"));
    bench.play_until(12.0);
    let reads = Cell::new(0);
    let message = composed("r2", "02-phrase-neutre", REPLACE);
    let out = read(bench.start(&message, &|| {
        reads.set(reads.get() + 1);
        12.0 + 0.001 * f64::from(reads.get())
    }));
    assert_eq!(audio(&out[0]).request_id, "r2");
    assert_eq!(
        kinds(&out[1..]),
        [("r1", FeedbackKind::Stopped), ("r2", FeedbackKind::Start)]
    );
    bench.now.set(12.01);
    let after = bench.play_to_the_end();
    assert_eq!(kinds(&after), [("r2", FeedbackKind::End)]);
    assert!(frames("r1", &after).is_empty());
}

/// What is over when the `replace` comes, but was not told yet, ended.
#[test]
fn a_replace_tells_the_end_that_came_before_it() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "04-geste-battement"));
    let played = bench.play_to_the_end();
    let end = time_of("r1", FeedbackKind::End, &played);

    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "04-geste-battement"));
    bench.play_until(end - 0.1);
    bench.now.set(end + 0.02);
    let out = bench.receive(&composed("r2", "10-rire", REPLACE));
    assert_eq!(kinds(&out), [("r1", FeedbackKind::End)]);
}

/// A client can load it before it is heard. It starts before the one before is told to have ended, as in Java.
#[test]
fn an_appended_request_sends_its_audio_at_once() {
    use FeedbackKind::{End, Start};
    let mut bench = Bench::new(tts());
    bench.receive(&request("r1", "02-phrase-neutre"));
    bench.play_until(10.5);
    let out = bench.receive(&composed("r2", "02-phrase-neutre", APPEND));
    assert_eq!(out.len(), 1);
    let start_s = audio(&out[0]).start_s;
    assert!(start_s > 11.5, "{start_s}");
    let after = bench.play_to_the_end();
    assert_eq!(kinds(&after), [("r2", Start), ("r1", End), ("r2", End)]);
    for time in [time_of("r2", Start, &after), time_of("r1", End, &after)] {
        assert!((time - start_s).abs() < 0.002, "{time}, audio {start_s}");
    }
}

/// Nobody would speak at all.
#[test]
fn a_refused_replace_stops_nothing() {
    let refused = [
        // A gaze with a target.
        r#"<fml-apml composition="replace"><fml><deictic id="d1" type="youpoint" target="Agent:Bob" start="0.5" end="2" importance="1.0"/></fml></fml-apml>"#,
        r#"<fml-apml composition="replace"><fml>"#,
    ];
    for bad in refused {
        let mut bench = Bench::new(tts());
        bench.receive(&request("r1", "11-phrase-longue"));
        bench.play_until(11.0);
        let message = BusMessage::Fml {
            content_id: Some("bad".into()),
            fml: bad.into(),
        };
        assert_eq!(bench.receive(&message), [dead("bad", 11_000)], "{bad}");
        let after = bench.play_to_the_end();
        assert_eq!(kinds(&after), [("r1", FeedbackKind::End)], "{bad}");
        assert!(shown(&after).iter().all(|id| *id == "r1"));
        assert!(frames("r1", &after).len() > 100);
    }
}

#[test]
fn a_replace_over_nothing_tells_nobody() {
    let mut bench = Bench::new(tts());
    let out = bench.receive(&composed("r1", "02-phrase-neutre", REPLACE));
    assert_eq!((out.len(), audio(&out[0]).start_s), (1, 10.0));
    bench.play_to_the_end();
    let out = bench.receive(&composed("r2", "02-phrase-neutre", REPLACE));
    assert_eq!(out.len(), 1, "r1 is over");
}

/// Java throws: no audio, no frame, no feedback (a known bug of Java's).
#[test]
fn halt_over_nothing_plays() {
    let mut bench = Bench::new(tts());
    let out = bench.receive(&composed("r1", "04-geste-battement", HALT));
    assert_eq!(audio(&out[0]).request_id, "r1");
    let played = bench.play_to_the_end();
    assert_eq!(
        kinds(&played),
        [("r1", FeedbackKind::Start), ("r1", FeedbackKind::End)]
    );
    assert!(frames("r1", &played).len() > 40);
}

/// A nod needs no voice, so nothing holds it up: neither the sentence that plays, nor the one that is made.
#[test]
fn a_nod_does_not_wait_for_a_sentence() {
    let (mut bench, job) = busy();
    assert_eq!(bench.nod(), []);
    let played = bench.play_until(11.5);
    assert!(kinds(&played).contains(&("nod-0", FeedbackKind::Start)));
    assert!(!frames("nod-0", &played).is_empty());
    // It stopped nothing, and it took nobody's turn.
    assert!(!kinds(&played).contains(&("A", FeedbackKind::Stopped)));
    assert_eq!(audio(&bench.prepare(job)[0]).request_id, "B");
    assert_eq!(audio(&bench.prepare_next()[0]).request_id, "C");
}

#[test]
fn own_requests_wait_in_order() {
    let mut bench = Bench::new(tts());
    bench.queue(&request("A", "01-salutation"));
    bench.submit("own", Mode::Append, "02-phrase-neutre");
    bench.queue(&composed("B", "01-salutation", APPEND));
    bench.submit("own", Mode::Append, "02-phrase-neutre");
    let mut ids = Vec::new();
    let mut starts = Vec::new();
    for _ in 0..4 {
        let published = bench.prepare_next();
        let audio = audio(&published[0]);
        ids.push(audio.request_id.clone());
        starts.push(audio.start_s);
    }
    assert_eq!(ids, ["A", "own-0", "B", "own-1"]);
    assert!(starts.is_sorted(), "{starts:?}");
    assert!(bench.service.next_job().is_none());
}

/// Whatever the core said of itself, a client's cancel stops it: what plays, what is made, and what waits.
#[test]
fn a_cancel_stops_them_too() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("A", "11-phrase-longue"));
    bench.nod();
    bench.play_until(10.2);
    bench.submit("made", Mode::Append, "02-phrase-neutre");
    bench.submit("waits", Mode::Append, "02-phrase-neutre");
    let job = bench.service.next_job().unwrap();
    let answer = bench.queue(&cancel("A"));
    assert_eq!(
        kinds(&answer),
        [
            ("made-1", FeedbackKind::Dead),
            ("waits-2", FeedbackKind::Dead),
            ("A", FeedbackKind::Stopped),
            ("nod-0", FeedbackKind::Stopped),
        ]
    );
    assert_eq!(bench.prepare(job), []);
    assert!(bench.service.next_job().is_none());
}

/// The receiver of Java remembers the ids of the clients, and the others do not go through it.
#[test]
fn own_requests_do_not_make_it_forget_a_client() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("A", "11-phrase-longue"));
    for _ in 0..200 {
        bench.nod();
    }
    let answer = bench.queue(&cancel("A"));
    assert!(!answer.is_empty());
}

#[test]
fn she_speaks_while_a_sound_plays() {
    let mut bench = Bench::new(tts());
    assert!(!bench.service.speaks(10.0));
    let spoken = |published: &[BusMessage]| {
        let audio = audio(&published[0]);
        let seconds = (audio.pcm.len() / 32) as f64 / 1000.0;
        (audio.start_s, audio.start_s + seconds)
    };
    // The gesture of 04 goes on after its sentence, so the next one starts later than its sound ends.
    let first = spoken(&bench.receive(&request("A", "04-geste-battement")));
    let second = spoken(&bench.receive(&composed("B", "01-salutation", APPEND)));
    assert!(first.1 + 0.1 < second.0, "{first:?}, {second:?}");
    for (now, speaks) in [
        (first.0 - 0.1, false),
        (first.0 + 0.1, true),
        (first.1 - 0.1, true),
        (first.1 + 0.05, false),
        (second.0 + 0.1, true),
        (second.1 + 0.1, false),
    ] {
        assert_eq!(bench.service.speaks(now), speaks, "{now}");
    }
    // A nod is no speech, and does not end one.
    bench.play_until(second.0 + 0.2);
    bench.nod();
    assert!(bench.service.speaks(bench.now.get()));
    bench.silence();
    assert!(!bench.service.speaks(bench.now.get()));
}

/// Silence stops what plays; a sentence that waits comes later, as when Java's counsellor goes on.
#[test]
fn a_silence_stops_the_sound_and_not_what_waits() {
    let mut bench = Bench::new(tts());
    bench.receive(&request("A", "11-phrase-longue"));
    bench.submit("own", Mode::Append, "02-phrase-neutre");
    bench.play_until(11.0);
    let answer = bench.silence();
    assert_eq!(kinds(&answer), [("A", FeedbackKind::Stopped)]);
    let next = bench.prepare_next();
    assert_eq!(audio(&next[0]).request_id, "own-0");
    let after = audio(&next[0]).start_s - 11.0;
    assert!((0.0..0.5).contains(&after), "{after}");
}

#[test]
fn told_holds_what_was_published() {
    let mut bench = Bench::new(tts());
    let mut published = bench.receive(&request("A", "11-phrase-longue"));
    published.extend(bench.receive(&BusMessage::Fml {
        content_id: Some("bad".into()),
        fml: "not xml".into(),
    }));
    published.extend(bench.play_until(11.0));
    bench.submit("waits", Mode::Append, "02-phrase-neutre");
    published.extend(bench.queue(&cancel("A")));
    published.extend(bench.play_until(13.0));
    let feedback = |messages: &[BusMessage]| -> Vec<Feedback> {
        let feedback = messages.iter().filter_map(|message| match message {
            BusMessage::Feedback(feedback) => Some(feedback.clone()),
            _ => None,
        });
        feedback.collect()
    };
    let told = bench.service.told();
    assert_eq!(told, feedback(&published));
    let kinds: Vec<_> = told.iter().map(|f| f.kind.clone()).collect();
    use FeedbackKind::{Dead, End, Start, Stopped};
    assert_eq!(kinds, [Dead, Start, Dead, Stopped, Start, End]);
    assert_eq!(bench.service.told(), []);
}
