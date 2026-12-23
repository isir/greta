//! The body frames that a running Greta sent, made again: for each request, some draw of the planner makes the port
//! give exactly Java's frames when it starts at Java's time. So the neck, 07, how many frames there are, and which ones
//! are lost by a start half-way between two frames are compared too, which no comparison of two running cores can do:
//! each draws on its own. Ignored by default; needs a capture of scripts/capture_stage2.py:
//!     GRETA_STAGE2_CAPTURE=<folder> cargo test --release -p greta-core --test live_draws -- --ignored --nocapture
//! For requests that are not in tests/fml, `GRETA_CORPUS` names the folder of the made-up voice they were captured
//! with. `GRETA_CHARACTER` names the character's ini if it was not Camille.

mod common;

use std::path::{Path, PathBuf};

use common::{VOICE, character, fml, tts};
use greta_bus::frames::{ParamFrame, decode};
use greta_core::body::frames::frames;
use greta_core::body::pose::Converter;
use greta_core::draw::RandomDraw;
use greta_core::fml::parse;
use greta_core::planner::plan;
use greta_core::realizer::Realizer;

/// The rarest choice of tests/fml, of both boundaries of 12, comes once in 300 draws or so; that of a document of
/// bin/Examples took 8129.
const DRAWS: u64 = 20_000;

/// The requests of a capture, in the order they were sent: the pass, the FML and the file of Java's frames.
fn captured(folder: &Path) -> Vec<(u32, String, PathBuf)> {
    let subfolders = |folder: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{folder:?}: {e}"));
        entries.map(|entry| entry.unwrap().path()).collect()
    };
    let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_string();
    let mut requests = Vec::new();
    for pass in subfolders(folder) {
        for request in subfolders(&pass) {
            let number = name(&pass).parse().unwrap();
            requests.push((number, name(&request), request.join("java.txt")));
        }
    }
    requests.sort();
    requests
}

/// How many values are set, and how many of them 1 off; none if the frames are not the same.
fn same(ours: &[ParamFrame], java: &[ParamFrame]) -> Option<(usize, usize)> {
    if ours.len() != java.len() {
        return None;
    }
    let (mut set, mut off) = (0, 0);
    for (ours, java) in ours.iter().zip(java) {
        if ours.number != java.number || ours.values.len() != java.values.len() {
            return None;
        }
        for values in ours.values.iter().zip(&java.values) {
            match values {
                (Some(ours), Some(java)) if (ours - java).abs() <= 1 => {
                    set += 1;
                    off += usize::from(ours != java);
                }
                (None, None) => {}
                _ => return None,
            }
        }
    }
    Some((set, off))
}

#[test]
#[ignore = "needs a capture of a running Greta"]
fn some_draw_gives_javas_frames() {
    let folder = std::env::var_os("GRETA_STAGE2_CAPTURE").expect("GRETA_STAGE2_CAPTURE");
    let character = character();
    let converter = Converter::new(character.body.clone()).unwrap();
    let mut realizer = Realizer::new(0.0, character.libraries.clone());
    let (mut wrong, mut values, mut ones) = (Vec::new(), 0, 0);
    let requests = captured(Path::new(&folder));
    assert!(!requests.is_empty());
    for (pass, name, file) in &requests {
        let text = std::fs::read_to_string(file).unwrap();
        let (start, body) = text.split_once('\n').unwrap();
        // A request may have nothing for the body, or nothing at all.
        let java = if body.is_empty() {
            Vec::new()
        } else {
            decode(body).unwrap()
        };
        // A laugh has no audio to tell its start: its frames set nothing, so that any time of the first one will do.
        let start = start
            .parse::<f64>()
            .ok()
            .filter(|start| start.is_finite())
            .unwrap_or(java.first().map_or(0.0, |f| f64::from(f.number) * 0.04));
        let intentions = parse(&fml(name)).unwrap();
        let found = (0..DRAWS).find_map(|seed| {
            let mut draw = RandomDraw::new(seed);
            let signals =
                plan(intentions.clone(), &character, VOICE, &mut tts(), &mut draw).unwrap();
            let mut after = realizer.clone();
            // The pauses between the requests leave the neck at rest.
            let realized = after.realize(&signals, 0.0, start).unwrap();
            let ours = frames(&converter, &realized.keyframes, realized.absolute_start);
            same(&ours, &java).map(|same| (seed, same, after))
        });
        match found {
            Some((seed, (set, off), after)) => {
                println!(
                    "pass {pass} {name:24} start {start:8.3} {:3} frames, {set:5} values, {off} off by 1 (draw {seed})",
                    java.len()
                );
                realizer = after;
                values += set;
                ones += off;
            }
            None => wrong.push(format!("pass {pass} {name}, {} frames", java.len())),
        }
    }
    println!(
        "{} requests, {values} values, {ones} off by 1",
        requests.len()
    );
    assert!(wrong.is_empty(), "no draw gives the frames of {wrong:#?}");
}
