//! DeepGram: when she listens, and what of it goes to the counsellor.

mod common;

use std::ffi::OsStr;
use std::time::Duration;

use common::{fake_script, repo};
use greta_bus::messages::{Feedback, FeedbackKind};
use greta_core::ways::deepgram::{Do, Ear};
use greta_core::ways::script::{Did, Heard, Script, program};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

fn listening(automatic: bool) -> Ear {
    let mut ear = Ear::new(automatic);
    let did = ear.connected(true);
    assert_eq!(did, if automatic { Do::Listen } else { Do::Nothing });
    if !automatic {
        assert_eq!(ear.asked(true), Do::Listen);
    }
    assert!(ear.listens());
    ear
}

fn silent(automatic: bool) -> Ear {
    let mut ear = listening(automatic);
    assert_eq!(ear.asked(false), Do::Stop);
    assert!(!ear.listens());
    ear
}

fn send(text: &str) -> Do {
    Do::Send(text.into())
}

fn told(id: &str, kind: FeedbackKind) -> Feedback {
    Feedback {
        request_id: id.into(),
        kind,
        time_ms: 0,
    }
}

const END: &str = "fml-endSentence-4";

/// As Java's `DeepGramFrame`, but for `Utterance End`, and for `Speech Started` when it does not listen: Java then
/// notes that it does. When that comes after a `STOP`, she would never listen again.
#[test]
fn each_line_does_what_java_does() {
    for automatic in [false, true] {
        let mut ear = listening(automatic);
        for line in [
            "Speech Started",
            "Is Final: Bonjour",
            "Interim Results: Bon",
            "Connection Open",
            "language : FR",
            "",
        ] {
            assert_eq!(ear.heard(line, 1.0), Do::Nothing, "{line}");
            assert!(ear.listens(), "{line}");
        }
        assert_eq!(ear.heard("Speech Final: Bonjour. ", 1.0), send("Bonjour."));
        assert!(!ear.listens());

        let mut ear = silent(automatic);
        assert_eq!(ear.heard("Speech Final: Bonjour.", 1.0), Do::Nothing);
        assert_eq!(ear.heard("Speech Started", 1.0), Do::Nothing);
        assert!(!ear.listens());
    }
}

/// Its threads can write into one line.
#[test]
fn a_sentence_begins_at_its_mark() {
    let mut ear = listening(false);
    let line = "Interim Results: bonSpeech Final: Bonjour.";
    assert_eq!(ear.heard(line, 1.0), send("Bonjour."));
}

#[test]
fn the_filter_is_javas() {
    let mut ear = listening(false);
    assert_eq!(ear.heard("Speech Final:  ", 0.0), Do::Nothing);
    assert_eq!(
        ear.heard("Speech Final: D'accord, à bientôt !", 1.0),
        send("D'accord, à bientôt !")
    );
    ear.asked(true);
    for same in [
        "d'accord à bientôt",
        "Daccord  A BIENTOT.",
        "D'accord, a\u{300} biento\u{302}t",
    ] {
        let line = format!("Speech Final: {same}");
        assert_eq!(ear.heard(&line, 3.9), Do::Nothing, "{same}");
    }
    assert_eq!(ear.heard("Speech Final: d'accord", 3.9), send("d'accord"));
    ear.asked(true);
    assert_eq!(ear.heard("Speech Final: D'accord.", 6.9), send("D'accord."));
}

/// The script goes on after it has written a sentence, until it gets `STOP`.
#[test]
fn a_turn_has_one_sentence() {
    let mut ear = listening(true);
    assert_eq!(ear.heard("Speech Final: un", 1.0), send("un"));
    assert_eq!(ear.heard("Speech Started", 1.1), Do::Nothing);
    assert_eq!(ear.heard("Speech Final: deux", 1.2), Do::Nothing);
    assert_eq!(ear.told(&told(END, FeedbackKind::Start)), Do::Nothing);
    assert_eq!(ear.told(&told(END, FeedbackKind::End)), Do::Listen);
    assert_eq!(ear.heard("Speech Final: trois", 9.0), send("trois"));
}

/// Bug 1: Java stops there, and nothing makes it listen again.
#[test]
fn a_pause_does_not_end_the_listening() {
    for automatic in [false, true] {
        let mut ear = listening(automatic);
        for line in ["Utterance End", "Utterance End: je"] {
            assert_eq!(ear.heard(line, 1.0), Do::Nothing);
            assert!(ear.listens());
        }
        assert_eq!(ear.heard("Speech Final: suis là", 2.0), send("suis là"));
    }
}

#[test]
fn she_listens_again_after_an_answer() {
    let mut ear = listening(true);
    ear.heard("Speech Final: Bonjour", 1.0);
    assert_eq!(ear.told(&told(END, FeedbackKind::Start)), Do::Nothing);
    assert_eq!(ear.told(&told(END, FeedbackKind::End)), Do::Listen);
    // The opening of a conversation, which nobody has asked for by voice.
    assert_eq!(ear.told(&told(END, FeedbackKind::Start)), Do::Stop);
    assert_eq!(ear.told(&told(END, FeedbackKind::End)), Do::Listen);

    let mut by_hand = listening(false);
    assert_eq!(by_hand.told(&told(END, FeedbackKind::Start)), Do::Stop);
    assert_eq!(by_hand.told(&told(END, FeedbackKind::End)), Do::Nothing);
}

/// Java stops only at the end of the answer. A conversation that a client begins would hear itself until then.
#[test]
fn she_does_not_listen_to_herself() {
    for automatic in [false, true] {
        let mut ear = listening(automatic);
        assert_eq!(ear.answers(), Do::Stop);
        assert!(!ear.listens());
        assert_eq!(ear.heard("Speech Final: Bonjour", 1.0), Do::Nothing);
        assert_eq!(ear.told(&told(END, FeedbackKind::Start)), Do::Nothing);
        let after = if automatic { Do::Listen } else { Do::Nothing };
        assert_eq!(ear.told(&told(END, FeedbackKind::End)), after);
    }
    // Nor when the script comes, or fails, meanwhile.
    let mut ear = Ear::new(true);
    assert_eq!(ear.answers(), Do::Nothing);
    assert_eq!(ear.connected(true), Do::Nothing);
    let mut ear = listening(true);
    ear.heard("Could not open socket: refused", 1.0);
    assert_eq!(ear.answers(), Do::Nothing);
    assert_eq!(ear.next_due(), None);
}

/// Bug 5: Java does not know `dead`, which the end mark gets when it has not begun.
#[test]
fn she_listens_again_after_an_interruption() {
    let mut ear = listening(true);
    ear.heard("Speech Final: Bonjour", 1.0);
    assert_eq!(ear.told(&told(END, FeedbackKind::Dead)), Do::Listen);
    ear.heard("Speech Final: Encore", 9.0);
    ear.told(&told(END, FeedbackKind::Start));
    assert_eq!(ear.told(&told(END, FeedbackKind::Stopped)), Do::Listen);
}

#[test]
fn other_requests_change_nothing() {
    let mut ear = listening(true);
    for id in ["r1", "woz-nod-short-3", "my-fml-endSentence"] {
        for kind in [FeedbackKind::Start, FeedbackKind::End, FeedbackKind::Dead] {
            assert_eq!(ear.told(&told(id, kind)), Do::Nothing);
        }
    }
    ear.heard("Speech Final: Bonjour", 1.0);
    assert_eq!(ear.told(&told("r1", FeedbackKind::End)), Do::Nothing);
    let other = FeedbackKind::Other("x".into());
    assert_eq!(ear.told(&told(END, other)), Do::Nothing);
}

#[test]
fn a_failure_is_told_and_tried_again() {
    for line in [
        "Could not open socket: refused",
        "Failed to connect to Deepgram",
    ] {
        let mut ear = listening(true);
        assert_eq!(ear.heard(line, 10.0), Do::Log(line.into()));
        assert!(!ear.listens());
        assert_eq!(ear.next_due(), Some(15.0));
        assert_eq!(ear.poll(14.9), Do::Nothing);
        assert_eq!(ear.poll(15.0), Do::Listen);
        assert_eq!((ear.listens(), ear.next_due()), (true, None));

        // Not while she speaks.
        ear.heard(line, 20.0);
        assert_eq!(ear.told(&told(END, FeedbackKind::Start)), Do::Nothing);
        assert_eq!(ear.next_due(), None);
        assert_eq!(ear.told(&told(END, FeedbackKind::End)), Do::Listen);

        // Nor when it was not to listen any more, or by hand.
        ear.heard(line, 30.0);
        assert!(matches!(ear.asked(false), Do::Log(_)));
        assert_eq!(ear.next_due(), None);
        let mut by_hand = listening(false);
        assert_eq!(by_hand.heard(line, 10.0), Do::Log(line.into()));
        assert_eq!((by_hand.listens(), by_hand.next_due()), (false, None));
        assert_eq!(by_hand.asked(true), Do::Listen);
    }
}

#[test]
fn a_script_that_ends_is_needed_again() {
    // While it listens, at once.
    let mut ear = listening(true);
    assert_eq!(ear.connected(false), Do::Listen);
    assert_eq!(ear.connected(true), Do::Nothing);
    assert!(ear.listens());
    // One that ends before it connects is broken: not until the next time to listen.
    ear.connected(false);
    assert_eq!(ear.connected(false), Do::Nothing);
    assert!(!ear.listens());
    assert_eq!(ear.told(&told(END, FeedbackKind::End)), Do::Listen);

    // While she answers, or by hand, not before the next time.
    let mut ear = silent(true);
    assert_eq!(ear.connected(false), Do::Nothing);
    let mut ear = listening(false);
    assert_eq!(ear.connected(false), Do::Nothing);
    assert_eq!(ear.asked(true), Do::Listen);
}

#[test]
fn what_is_asked_twice_is_told() {
    let mut ear = listening(false);
    assert!(matches!(ear.asked(true), Do::Log(_)));
    assert_eq!(ear.asked(false), Do::Stop);
    assert!(matches!(ear.asked(false), Do::Log(_)));
}

async fn script() -> (Script, UnboundedReceiver<Did>) {
    let (tell, did) = unbounded_channel();
    let python = fake_script();
    let program = |port| {
        let python = Some(OsStr::new(&python));
        program(
            "GRETA_X",
            python,
            "DeepASR/DeepGram/DeepGram.py",
            port,
            &repo(),
        )
    };
    let tell = move |said| drop(tell.send(said));
    (Script::open("test", 0, program, tell).await.unwrap(), did)
}

/// The real one would then look for what it is sent for ever, and never be there again.
#[tokio::test]
async fn a_script_that_cannot_be_reached_is_ended() {
    let (mut script, mut did) = script().await;
    assert!(script.send(b"leave\n".to_vec(), 0.0));
    loop {
        let did = timeout(Duration::from_secs(20), did.recv()).await;
        let did = did.expect("it does not end").unwrap();
        if script.handle(did, 0.0) == Heard::Ended {
            break;
        }
    }
    assert!(script.send(b"FR\n".to_vec(), 1.0));
    assert_eq!(script.next_due(), Some(5.0));
}

/// `FR` and `STOP` in one go would make the script listen for ever.
#[tokio::test]
async fn a_stop_takes_back_what_waits() {
    let (mut script, mut did) = script().await;
    assert!(script.send(b"FR\n".to_vec(), 0.0));
    assert!(!script.send_now(b"STOP\n"));
    let mut lines = Vec::new();
    while lines.len() < 2 {
        let did = timeout(Duration::from_secs(20), did.recv()).await;
        match script.handle(did.expect("it does nothing").unwrap(), 0.0) {
            Heard::Came => {
                assert!(script.send(b"EN\n".to_vec(), 0.0));
                assert!(script.send_now(b"last\n"));
            }
            Heard::Line(line) => lines.push(line),
            Heard::Nothing => {}
            Heard::Ended => panic!("it ended"),
        }
    }
    assert_eq!(lines, ["EN", "last"]);
}
