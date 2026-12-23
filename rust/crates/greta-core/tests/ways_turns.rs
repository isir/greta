//! The turn manager: a model says when she nods, says "oui" or stops.

mod common;

use std::collections::HashMap;
use std::time::Duration;

use common::bench::{Core, numbers, same, session};
use common::repo;
use greta_bus::messages::FeedbackKind;
use greta_core::character::Language;
use greta_core::draw::RandomDraw;
use greta_core::fml::parse;
use greta_core::mode::Mode;
use greta_core::options::{Asked, TurnManager};
use greta_core::ways::turns::{Turn, Turns, weighted, weights};
use greta_core::ways::{SPEAKS, TURNS, Ways};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(20);

fn turns(language: Language) -> Turns {
    Turns::load(&repo().join("bin"), language, RandomDraw::new(1)).unwrap()
}

/// How often each document is drawn for `word`, of `count` times.
fn drawn(turns: &mut Turns, word: &str, count: usize) -> HashMap<String, usize> {
    let mut drawn = HashMap::new();
    for _ in 0..count {
        match turns.word(word) {
            Turn::Say { name, intentions } => {
                assert!(!intentions.is_empty(), "{name}");
                *drawn.entry(name).or_default() += 1;
            }
            other => panic!("{other:?}"),
        }
    }
    drawn
}

#[test]
fn every_document_is_read() {
    let mut turns = turns(Language::En);
    for (word, document, count) in [
        ("shortNod", "woz_nod_short", 3),
        ("longNod", "woz_nod_long", 1),
        ("longNodTwice", "woz_nod_long_twice", 2),
    ] {
        match turns.word(word) {
            Turn::Nod { name, heads } => {
                assert_eq!((name.as_str(), heads.len()), (document, count))
            }
            other => panic!("{word}: {other:?}"),
        }
    }
    for word in ["continuerBC", "assessmentBC"] {
        let drawn = drawn(&mut turns, word, 200);
        assert_eq!(drawn.len(), 6, "{drawn:?}");
        let kind = word.strip_suffix("BC").unwrap();
        assert!(drawn.keys().all(|name| name.starts_with(kind)), "{drawn:?}");
    }
}

#[test]
fn a_missing_document_is_named() {
    let nowhere = repo().join("tests");
    let error = Turns::load(&nowhere, Language::En, RandomDraw::new(1)).err();
    let error = error.expect("nothing is missing");
    assert!(error.contains("woz_nod_short.xml"), "{error}");
}

/// How often each word was said in the training data of the model, by name as the files are.
const CONTINUER: [(&str, f64); 6] = [
    ("continuer_daccord", 182.0),
    ("continuer_hmm", 191.0),
    ("continuer_ok", 516.0),
    ("continuer_ouais", 931.0),
    ("continuer_oui", 953.0),
    ("continuer_tresbien", 258.0),
];
const ASSESSMENT: [(&str, f64); 6] = [
    ("assessment_ah", 225.0),
    ("assessment_cestfou", 4.0),
    ("assessment_genial", 10.0),
    ("assessment_incroyable", 4.0),
    ("assessment_oh", 13.0),
    ("assessment_super", 18.0),
];

#[test]
fn words_are_drawn_by_their_weights() {
    for table in [CONTINUER, ASSESSMENT] {
        let names = table.map(|(name, _)| name);
        assert_eq!(
            weights(&names, Language::Fr),
            table.map(|(_, weight)| weight)
        );
        let alike = weights(&names, Language::En);
        assert!(alike.iter().all(|weight| *weight == alike[0]), "{alike:?}");

        let shares = table.map(|(_, weight)| weight);
        let all: f64 = shares.iter().sum();
        let mut edge = 0.0;
        for (nth, share) in shares.iter().enumerate() {
            assert_eq!(weighted((edge + 0.001) / all, &shares), nth);
            edge += share;
            assert_eq!(weighted((edge - 0.001) / all, &shares), nth);
        }
    }
    // The edge itself still belongs to the share before it.
    assert_eq!(weighted(0.25, &[1.0, 3.0]), 0);
    assert_eq!(weighted(1.0, &[0.1, 0.1, 0.1]), 2);
    // A file that somebody added.
    assert_eq!(weights(&["continuer_new"], Language::Fr), [1.0]);
}

#[test]
fn the_language_sets_the_weights() {
    for (language, tables) in [
        (Language::Fr, [CONTINUER, ASSESSMENT]),
        (
            Language::En,
            [CONTINUER, ASSESSMENT].map(|table| table.map(|(name, _)| (name, 1.0))),
        ),
    ] {
        let mut turns = turns(language);
        for (word, table) in ["continuerBC", "assessmentBC"].into_iter().zip(tables) {
            let drawn = drawn(&mut turns, word, 20_000);
            let all: f64 = table.iter().map(|(_, weight)| weight).sum();
            for (name, weight) in table {
                let count = drawn.get(name).copied().unwrap_or(0) as f64;
                let off = (count / 20_000.0 - weight / all).abs();
                assert!(off < 0.015, "{language:?}, {name}: {count}");
            }
        }
    }
}

/// The files are drawn in the order of their names, not in that of the folder.
#[test]
fn a_seed_draws_the_same_words_on_every_machine() {
    let mut turns = turns(Language::En);
    let mut draw = RandomDraw::new(1);
    for _ in 0..20 {
        let expected = CONTINUER[weighted(draw.next_uniform(), &[1.0; 6])].0;
        match turns.word("continuerBC") {
            Turn::Say { name, .. } => assert_eq!(name, expected),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn unknown_words_play_nothing() {
    let mut turns = turns(Language::Fr);
    assert!(matches!(turns.word("nothing"), Turn::Nothing));
    assert!(matches!(turns.word("turnShift"), Turn::Silence));
    for word in ["", "shortnod", "dance", "shortNod longNod"] {
        assert!(matches!(turns.word(word), Turn::Unknown), "{word}");
    }
}

/// The core, and a model that is connected as `RealTimeGreta.py` is.
struct Talk {
    core: Core,
    ways: Ways,
    words: BufReader<TcpStream>,
    speaks: TcpStream,
}

impl Talk {
    async fn new() -> Talk {
        let asked = Asked {
            turn_manager: Some(TurnManager {
                words: 0,
                speaks: 0,
            }),
            ..Asked::default()
        };
        let (bin, draw) = (repo().join("bin"), RandomDraw::new(1));
        let ways = Ways::open(&asked, &bin, Language::Fr, &draw).await.unwrap();
        let connect = async |way| {
            let port = ways
                .ports()
                .iter()
                .find(|(name, _)| *name == way)
                .unwrap()
                .1;
            TcpStream::connect(("127.0.0.1", port)).await.unwrap()
        };
        let speaks = connect(SPEAKS).await;
        let words = BufReader::new(connect(TURNS).await);
        let core = Core::new(RandomDraw::new(1));
        let mut talk = Talk {
            core,
            ways,
            words,
            speaks,
        };
        talk.answered("ok").await;
        talk.happens().await; // It has connected to the one port,
        talk.happens().await; // and to the other.
        talk.tell("[RealTimeGreta] Generator started").await;
        talk
    }

    /// Does what comes next.
    async fn happens(&mut self) {
        let event = timeout(PATIENCE, self.ways.next()).await;
        let event = event.expect("nothing happens");
        let ways = &mut self.ways;
        self.core
            .act(|service, clock| ways.handle(event, service, clock));
    }

    async fn tell(&mut self, word: &str) {
        let line = format!("{word}\r\n");
        self.words.write_all(line.as_bytes()).await.unwrap();
        self.happens().await;
    }

    async fn answered(&mut self, answer: &str) {
        let mut line = String::new();
        let read = timeout(PATIENCE, self.words.read_line(&mut line)).await;
        read.expect("no answer").unwrap();
        assert_eq!(line, format!("{answer}\r\n"));
    }

    /// Says a word as the model does, which waits for the answer.
    async fn word(&mut self, word: &str) {
        self.tell(word).await;
        self.answered("ok").await;
    }

    /// Says a sentence of four seconds with a wave.
    fn wave(&mut self) {
        let wave = common::body::read("ways/wave.xml");
        self.core
            .service
            .submit("wave", Mode::Blend, parse(&wave).unwrap());
    }

    fn told(&mut self) -> Vec<(String, FeedbackKind)> {
        let told = self.core.service.told().into_iter();
        told.map(|told| (told.request_id, told.kind)).collect()
    }
}

fn told(id: &str, kind: FeedbackKind) -> (String, FeedbackKind) {
    (id.to_string(), kind)
}

/// Also what it is told at the end: `kill`.
#[tokio::test]
async fn every_word_is_answered_ok() {
    let mut talk = Talk::new().await;
    for word in ["nothing", "shortNod", "dance", "continuerBC", "turnShift"] {
        talk.word(word).await;
    }
    talk.tell("").await;
    talk.word(" nothing ").await;
    drop(talk.ways);
    let (mut rest, mut nothing) = (String::new(), String::new());
    let read = timeout(PATIENCE, talk.words.read_to_string(&mut rest)).await;
    read.expect("it goes on").unwrap();
    assert_eq!(rest, "kill\r\n");
    let read = timeout(PATIENCE, talk.speaks.read_to_string(&mut nothing)).await;
    read.expect("it goes on").unwrap();
    assert_eq!(nothing, "");
}

#[tokio::test]
async fn a_nod_moves_the_head() {
    let mut talk = Talk::new().await;
    let requests = session("nods");
    for request in &requests {
        talk.core.play_until(request.clock);
        let word = match request.name.as_str() {
            "woz_nod_short" => "shortNod",
            "woz_nod_long" => "longNod",
            "woz_nod_long_twice" => "longNodTwice",
            other => panic!("{other}"),
        };
        talk.word(word).await;
    }
    talk.core.play_until(200.0);
    let first = &talk.core.frames[0].0;
    assert!(first.starts_with("woz-nod-"), "{first}");
    for (nth, request) in requests.iter().enumerate() {
        let ours = talk.core.frames_of(nth);
        assert_eq!(numbers(ours.iter().copied()), numbers(&request.frames));
        for (ours, java) in ours.iter().zip(&request.frames) {
            let off = (1..=295).find(|c| !same(ours.value(*c), java.value(*c)));
            assert_eq!(off, None, "{nth}, frame {}", java.number);
        }
    }
}

#[tokio::test]
async fn a_word_is_said_over_the_rest() {
    use FeedbackKind::{End, Start};
    let mut talk = Talk::new().await;
    talk.wave();
    talk.core.prepare();
    talk.core.play_until(0.5);
    talk.word("continuerBC").await;
    talk.core.prepare();
    talk.core.play_until(200.0);
    let [wave, word] = talk.core.sounds.as_slice() else {
        panic!("{:?}", talk.core.sounds);
    };
    let name = word.0.clone();
    assert!(
        name.starts_with("continuer-") && name.ends_with("-1"),
        "{name}"
    );
    assert_eq!((wave.1, word.1), (0.0, 0.5));
    let all = talk.told();
    let (starts, ends) = all.split_at(2);
    assert_eq!(starts, [told("wave-0", Start), told(&name, Start)]);
    // Nobody was stopped.
    assert_eq!(ends.len(), 2, "{ends:?}");
    for id in ["wave-0", &name] {
        assert!(ends.contains(&told(id, End)), "{ends:?}");
    }
}

#[tokio::test]
async fn a_turn_shift_stops_her() {
    use FeedbackKind::{End, Start, Stopped};
    let mut talk = Talk::new().await;
    talk.word("turnShift").await;
    assert_eq!(talk.told(), []);
    talk.wave();
    talk.core.prepare();
    talk.core.play_until(0.5);
    talk.word("turnShift").await;
    // Silent now.
    talk.word("turnShift").await;
    talk.core.play_until(200.0);
    let halt = "TurnManagementModel-HALT-1";
    let expected = [
        told("wave-0", Start),
        told("wave-0", Stopped),
        told(halt, Start),
        told(halt, End),
    ];
    assert_eq!(talk.told(), expected);
}

/// She is stopped while her next sentence is still being made; it is said when it is ready.
#[tokio::test]
async fn a_turn_shift_does_not_wait_for_a_sentence() {
    use FeedbackKind::{End, Start, Stopped};
    let mut talk = Talk::new().await;
    talk.wave();
    talk.core.prepare();
    talk.core.play_until(0.5);
    talk.wave();
    let next = talk.core.service.next_job().unwrap();
    talk.word("turnShift").await;
    assert_eq!(
        talk.told()[..2],
        [told("wave-0", Start), told("wave-0", Stopped)]
    );
    talk.core.play_until(1.5);
    let signals = talk.core.preparer.prepare(next);
    talk.core
        .act(|service, clock| service.prepared(signals, clock));
    talk.core.play_until(200.0);
    let rest = talk.told();
    let next: Vec<_> = rest
        .iter()
        .filter(|(id, _)| id == "wave-1")
        .cloned()
        .collect();
    assert_eq!(next, [told("wave-1", Start), told("wave-1", End)]);
}
