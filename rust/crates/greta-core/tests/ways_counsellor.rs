//! The counsellor: a script writes her answers, sentence by sentence.

mod common;

use std::ffi::OsStr;
use std::time::Duration;

use common::{fake_script, repo};
use greta_core::character::Language;
use greta_core::fml::{Body, parse, sentence};
use greta_core::speech::ssml_of;
use greta_core::ways::counsellor::{Answer, Counsellor, Settings};
use greta_core::ways::net::Said;
use greta_core::ways::script::{Did, Heard, Script, program};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(20);

fn counsellor(language: Language, system_prompt: &str) -> Counsellor {
    let settings = Settings {
        system_prompt: system_prompt.into(),
        ..Settings::default()
    };
    Counsellor::new(language, settings)
}

/// What the script gets for `text`.
fn asked(text: &str) -> String {
    let line = counsellor(Language::Fr, "").ask(text).unwrap();
    line.into_iter().map(char::from).collect()
}

#[test]
fn the_request_is_javas() {
    let expected =
        "Online#SEP#FR#SEP#Baseline#SEP#Resistant#SEP#Drinking#SEP#Je suis fatigué#SEP#\n";
    assert_eq!(asked("Je suis fatigué"), expected);
    let settings = Settings {
        condition: "RL".into(),
        user_type: "Open".into(),
        theme: "Sport".into(),
        system_prompt: "Be\nkind".into(),
    };
    let mut english = Counsellor::new(Language::En, settings);
    let line = english.stop();
    let expected = b"Online#SEP#EN#SEP#RL#SEP#Open#SEP#Sport#SEP#STOPCONV#SEP#Be kind\n";
    assert_eq!(line, expected);
}

/// The script reads ISO-8859-1, and a request ends with its line.
#[test]
fn what_the_script_cannot_read_is_replaced() {
    assert!(asked("Mon cœur, 5 €").contains("#SEP#Mon c?ur, 5 ?#SEP#"));
    assert!(asked("un\r\ndeux\ntrois").contains("#SEP#un deux trois#SEP#"));
}

#[test]
fn a_second_question_is_dropped() {
    let mut counsellor = counsellor(Language::Fr, "");
    assert!(counsellor.ask("  ").is_err());
    assert!(counsellor.ask("un").is_ok());
    assert!(counsellor.ask("deux").is_err());
    counsellor.read("START:Oui.");
    assert!(counsellor.ask("trois").is_err());
    counsellor.read("STOP");
    assert!(counsellor.ask("quatre").is_ok());
    // To stop does not wait, and is a question too.
    counsellor.stop();
    assert!(counsellor.ask("cinq").is_err());
}

#[test]
fn the_answer_ends_with_the_script() {
    let mut counsellor = counsellor(Language::Fr, "");
    counsellor.ask("un").unwrap();
    counsellor.ended();
    assert!(counsellor.ask("deux").is_ok());
}

fn read(line: &str) -> Answer {
    counsellor(Language::Fr, "").read(line)
}

fn said(first: bool, text: &str) -> Answer {
    let text = text.to_string();
    Answer::Sentence { first, text }
}

#[test]
fn only_a_line_of_its_own_ends_an_answer() {
    assert_eq!(read("STOP"), Answer::End);
    assert_eq!(read("STOP "), Answer::End);
    assert_eq!(read("il a dit STOP."), said(false, "il a dit STOP."));
    assert_eq!(read("START:Il faut STOP"), said(true, "Il faut STOP"));
}

#[test]
fn what_it_prints_is_said_sentence_by_sentence() {
    assert_eq!(read("START:Bonjour. "), said(true, "Bonjour. "));
    assert_eq!(read("Ça va ?"), said(false, "Ça va ?"));
    for line in ["", " ", "a", "START:", "START: ", "   "] {
        assert_eq!(read(line), Answer::Nothing, "{line:?}");
    }
}

#[test]
fn diagnostics_are_not_spoken() {
    for line in [
        "[MICounselorIncrementalDA] stream attempt 1 failed: Timeout: x",
        "DA_Server encountered an error: x",
        "DA_Server closed",
        "Error in client connection: x",
    ] {
        assert_eq!(read(line), Answer::Log(line.into()));
    }
}

/// The document that `LLMFrame.TextToFML` writes for a sentence.
fn document(text: &str) -> String {
    let mut words: Vec<&str> = text.split(' ').collect();
    while words.last() == Some(&"") {
        words.pop();
    }
    let marked = words.iter().enumerate();
    let marked = marked.map(|(i, word)| format!("\n<tm id=\"tm{}\"/>{word}", i + 1));
    let (marked, last) = (marked.collect::<String>(), words.len() + 1);
    format!(
        "<fml-apml>\n<bml>\n<speech id=\"s1\" language=\"english\" start=\"0.0\" text=\"\" type=\"SAPI4\" \
         voice=\"marytts\" xmlns=\"\">\n<description level=\"1\" type=\"gretabml\"><reference>tmp/from-fml-apml.pho\
         </reference></description>{marked}\n<tm id=\"tm{last}\"/>\n\
         <boundary id=\"b1\" type=\"LL\" start=\"s1:tm1\" end=\"s1:tm{last}\"/>\n</speech>\n</bml>\n\
         <fml>\n</fml>\n</fml-apml>"
    )
}

#[test]
fn a_sentence_is_as_its_document() {
    for text in [
        "Bonjour.",
        "Comment allez-vous aujourd'hui ?",
        "two  spaces",
        " at the start",
        "at the end  ",
        "a\ttab",
    ] {
        assert_eq!(sentence(text), parse(&document(text)).unwrap(), "{text:?}");
    }
}

/// What a language model writes must not break the voice's document, in which Java takes `<` for a tag.
#[test]
fn any_text_is_spoken() {
    for (text, spoken) in [
        ("R&D & moi", "R&D & moi"),
        ("un <b>gros</b> mot", "un b gros /b mot"),
        ("3 < 4 > 2", "3 4 2"),
        ("\"été\", 'œuf' \u{1F600}", "\"été\", 'œuf' \u{1F600}"),
        ("et #!hop!# là", "et hop là"),
        ("&amp; <mark name=\"x\"/>", "&amp; mark name=\"x\"/"),
    ] {
        let intentions = sentence(text);
        let Body::Speech(speech) = &intentions[0].body else {
            panic!("{intentions:?}");
        };
        let ssml = ssml_of(speech);
        let document = roxmltree::Document::parse(ssml.trim()).unwrap();
        let texts = document.descendants().filter(|node| node.is_text());
        let texts: String = texts.filter_map(|node| node.text()).collect();
        let words: Vec<&str> = texts.split_whitespace().collect();
        assert_eq!(words.join(" "), spoken, "{ssml}");
    }
}

/// A script that runs as the core runs it, and what it does.
struct Open {
    script: Script,
    did: UnboundedReceiver<Did>,
}

const COUNSELLOR: &str = "LLM/MICounselorRL/MICounselorIncrementalDA.py";

impl Open {
    async fn new(name: &str) -> Result<Open, String> {
        let (tell, did) = unbounded_channel();
        let name = name.to_string();
        let program = move |port| {
            program(
                "GRETA_X",
                Some(OsStr::new(&name)),
                COUNSELLOR,
                port,
                &repo(),
            )
        };
        let tell = move |did| drop(tell.send(did));
        let script = Script::open("test", 0, program, tell).await?;
        Ok(Open { script, did })
    }

    async fn fake() -> Open {
        Open::new(fake_script().to_str().unwrap()).await.unwrap()
    }

    /// The next thing that matters.
    async fn next(&mut self, now: f64) -> Heard {
        loop {
            let did = timeout(PATIENCE, self.did.recv()).await;
            let did = did.expect("it does nothing").unwrap();
            match self.script.handle(did, now) {
                Heard::Nothing => {}
                heard => return heard,
            }
        }
    }

    async fn line(&mut self, now: f64) -> String {
        match self.next(now).await {
            Heard::Line(line) => line,
            other => panic!("{other:?}"),
        }
    }
}

/// It starts with the core; what it is asked meanwhile is sent once it has connected.
#[tokio::test]
async fn a_request_waits_for_the_script() {
    let mut open = Open::fake().await;
    assert!(open.script.send(b"one\n".to_vec(), 0.0));
    assert!(open.script.send(b"two\n".to_vec(), 0.0));
    assert_eq!(open.next(0.0).await, Heard::Came);
    assert_eq!([open.line(0.0).await, open.line(0.0).await], ["one", "two"]);
    assert!(open.script.send(b"three\n".to_vec(), 0.0));
    assert_eq!(open.line(0.0).await, "three");
}

/// ISO-8859-1 on its port, UTF-8 on its output, on every system.
#[tokio::test]
async fn accents_survive() {
    let mut open = Open::fake().await;
    assert!(
        open.script
            .send(b"\xe9t\xe9 \xab \xe7a \xbb\n".to_vec(), 0.0)
    );
    assert_eq!(open.next(0.0).await, Heard::Came);
    assert_eq!(open.line(0.0).await, "été « ça »");
}

/// By the next request, but not before 5 s after its last start.
#[tokio::test]
async fn a_script_that_ends_is_started_again() {
    let mut open = Open::fake().await;
    assert_eq!(open.next(1.0).await, Heard::Came);
    assert!(open.script.send(b"exit\n".to_vec(), 1.0));
    assert_eq!(open.next(1.0).await, Heard::Ended);
    assert_eq!(open.script.next_due(), None);

    assert!(open.script.send(b"one\n".to_vec(), 2.0));
    assert_eq!(open.script.next_due(), Some(5.0));
    assert!(open.script.poll(4.9));
    assert_eq!(open.script.next_due(), Some(5.0));
    assert!(open.script.poll(5.0));
    assert_eq!(open.script.next_due(), None);
    assert_eq!(open.next(5.5).await, Heard::Came);
    assert_eq!(open.line(5.5).await, "one");

    // Long after its start, at once.
    assert!(open.script.send(b"exit\n".to_vec(), 60.0));
    assert_eq!(open.next(60.0).await, Heard::Ended);
    assert!(open.script.send(b"two\n".to_vec(), 60.0));
    assert_eq!(open.script.next_due(), None);
    assert_eq!(open.next(60.0).await, Heard::Came);
    assert_eq!(open.line(60.0).await, "two");
}

/// The end of its output and that of its connection come by two ways, so the second may be told when the next one runs.
#[tokio::test]
async fn a_late_goodbye_does_not_end_the_next_script() {
    let mut open = Open::fake().await;
    assert_eq!(open.next(1.0).await, Heard::Came);
    assert!(open.script.send(b"exit\n".to_vec(), 60.0));
    let (mut left, mut over) = (None, None);
    while left.is_none() || over.is_none() {
        let did = timeout(PATIENCE, open.did.recv()).await;
        match did.expect("it does nothing").unwrap() {
            did @ Did::Port(Said::Left) => left = Some(did),
            did @ Did::Output(None) => over = Some(did),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(open.script.handle(over.unwrap(), 60.0), Heard::Ended);
    assert!(open.script.send(b"two\n".to_vec(), 60.0));
    assert_eq!(open.script.handle(left.unwrap(), 60.0), Heard::Nothing);
    assert_eq!(open.next(60.0).await, Heard::Came);
    assert_eq!(open.line(60.0).await, "two");
    assert!(open.script.send(b"three\n".to_vec(), 60.0));
    assert_eq!(open.line(60.0).await, "three");
}

/// What was asked of a script that ends before it connects is lost, or it would be started for it again and again.
#[cfg(unix)]
#[tokio::test]
async fn a_script_that_never_connects_is_given_up() {
    let mut open = Open::new("true").await.unwrap();
    assert!(open.script.send(b"one\n".to_vec(), 0.0));
    assert_eq!(open.next(1.0).await, Heard::Ended);
    assert_eq!(open.script.next_due(), None);
}

#[tokio::test]
async fn a_python_that_is_not_there_is_named() {
    let error = Open::new("no-such-python").await.err().unwrap();
    assert!(error.contains("no-such-python"), "{error}");
}

#[test]
fn the_variable_names_a_python() {
    let of = |value: Option<&str>| {
        program(
            "GRETA_X",
            value.map(OsStr::new),
            COUNSELLOR,
            4000,
            "/g".as_ref(),
        )
    };
    let named = of(Some("python3")).unwrap();
    assert_eq!(named.path, "python3".as_ref() as &std::path::Path);
    let folder = std::path::Path::new("/g/bin/Common/Data/LLM/MICounselorRL");
    assert_eq!(named.dir, folder);
    let script = folder.join("MICounselorIncrementalDA.py");
    let [unbuffered, file, port] = named.args.as_slice() else {
        panic!("{named:?}");
    };
    assert_eq!((unbuffered, port), (&"-u".into(), &"4000".into()));
    assert_eq!(std::path::Path::new(file), script);
    assert_eq!(named.env, [("PYTHONIOENCODING".into(), "utf-8".into())]);
    let relative = of(Some("envs/a/python")).unwrap().path;
    assert_eq!(relative, std::path::Path::new("/g/envs/a/python"));
    for nothing in [None, Some("")] {
        let error = of(nothing).unwrap_err();
        assert!(error.contains("GRETA_X"), "{error}");
    }
}
