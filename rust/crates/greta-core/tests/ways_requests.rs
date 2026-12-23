//! The requests that the core makes itself, next to what Greta's own classes made of the same documents
//! (`tests/fixtures/ways/`).

mod common;

use common::bench::{Core, is_limb, numbers, same, session};
use common::body::read;
use common::{files, repo};
use greta_core::draw::ReplayDraw;
use greta_core::fml::{Body, Document, parse, parse_with_bml};
use greta_core::mode::Mode;

fn document(file: &str) -> Document {
    let bytes = std::fs::read(repo().join("bin").join(file)).unwrap();
    parse_with_bml(&files::as_sent(&bytes)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Plays the wave of the fixtures, which has one shape only.
fn core() -> Core {
    Core::new(ReplayDraw::new(&[("i1_0", "iconic=HandWave_Ges_R")]))
}

/// Of the 15 documents of the turn manager, the heads and speeches that Java's planner handed on; but Java has each
/// speech twice (a known bug of Java's).
#[test]
fn the_documents_hold_what_java_read() {
    let recorded = read("ways/documents.tsv");
    let mut files: Vec<&str> = Vec::new();
    for line in recorded.lines() {
        let file = line.split('\t').next().unwrap();
        if files.last() != Some(&file) {
            files.push(file);
        }
    }
    assert_eq!(files.len(), 15);
    for file in files {
        let Document { intentions, heads } = document(file);
        let mut ours = Vec::new();
        for head in &heads {
            let (id, lexeme) = (&head.id, &head.lexeme);
            let (start, end) = (head.start_value(), head.end_value());
            ours.push(format!("{file}\thead\t{id}\t{lexeme}\t{start:?}\t{end:?}"));
        }
        let speeches = intentions
            .iter()
            .filter(|i| matches!(i.body, Body::Speech(_)));
        for speech in speeches {
            let line = format!("{file}\tspeech\t{}", speech.id);
            ours.extend([line.clone(), line]);
        }
        let java: Vec<&str> = recorded
            .lines()
            .filter(|line| line.split('\t').next() == Some(file))
            .collect();
        assert_eq!(ours, java);
    }
}

#[test]
fn the_nods_are_javas() {
    let mut core = core();
    let requests = session("nods");
    for request in &requests {
        core.play_until(request.clock);
        let heads = document(&format!("Examples/DemoEN/backchannel/{}.xml", request.name)).heads;
        core.act(|service, clock| service.play_now(&request.name, &heads, clock));
    }
    core.play_until(200.0);
    for (nth, request) in requests.iter().enumerate() {
        let ours = core.frames_of(nth);
        let at = format!("{nth}, {}", request.name);
        assert_eq!(
            numbers(ours.iter().copied()),
            numbers(&request.frames),
            "{at}"
        );
        for (ours, java) in ours.iter().zip(&request.frames) {
            for channel in 1..=295 {
                let (mine, theirs) = (ours.value(channel), java.value(channel));
                assert!(
                    same(mine, theirs),
                    "{at}, frame {}, channel {channel}: {mine:?}, Java {theirs:?}",
                    java.number
                );
            }
        }
    }
}

/// She waves and speaks, is silenced, and says the next sentence. As in Java, but for what the port does better on
/// purpose: what a fade still moves goes on under the next request, where Java leaves it as it is.
#[test]
fn a_turn_shift_is_javas() {
    let mut core = core();
    let requests = session("turnshift");
    let wave = parse(&read("ways/wave.xml")).unwrap();
    let [first, silence, next] = requests.as_slice() else {
        panic!("{} requests", requests.len());
    };
    core.play_until(first.clock);
    core.service.submit("wave", Mode::Blend, wave.clone());
    core.prepare();
    core.play_until(silence.clock);
    core.act(|service, clock| service.silence("silence", clock));
    core.play_until(next.clock);
    core.service.submit("wave", Mode::Append, wave);
    core.prepare();
    core.play_until(200.0);

    let starts: Vec<f64> = core.sounds.iter().map(|sound| sound.1).collect();
    assert_eq!(starts, [first.start, next.start]);
    let silenced = silence.frames[0].number;
    for (nth, request) in requests.iter().enumerate() {
        let ours = core.frames_of(nth);
        assert_eq!(
            numbers(ours.iter().copied()),
            numbers(&request.frames),
            "{nth}"
        );
        for (i, (ours, java)) in ours.iter().zip(&request.frames).enumerate() {
            for channel in 1..=295 {
                let (mine, theirs) = (ours.value(channel), java.value(channel));
                if same(mine, theirs) {
                    continue;
                }
                let at = format!("{nth}, frame {}, channel {channel}", java.number);
                let at = format!("{at}: {mine:?}, Java {theirs:?}");
                assert_eq!(theirs, None, "{at}");
                match nth {
                    // The spine goes back to 0.
                    1 => assert!(i < 10 && !is_limb(channel), "{at}"),
                    // The arms are still held.
                    2 => assert!(ours.number < silenced + 70 && is_limb(channel), "{at}"),
                    _ => panic!("{at}"),
                }
            }
        }
    }
}
