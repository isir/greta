//! The face frames that a running Greta and a running greta-core sent, made again (rule 3 of
//! `scripts/check_stage3.py`): from the start of each request, for some draw of the planner,
//! - every frame of Java from the request's 4th on is the blend of the port's lips with the port's face 3 to 5 frames
//!   later, or the last one the performer read;
//! - so is every frame of greta-core, and `Face` gives exactly the same ones again.
//!
//! Ignored by default; needs a capture of scripts/capture_stage3.py, from a greta-core that had just started, since the
//! exact comparison begins with the first frame of its stream:
//!     GRETA_STAGE3_CAPTURE=<folder>/face cargo test --release -p greta-core --test live_faces -- --ignored --nocapture
//! `GRETA_CHARACTER` names the character's ini if it was not Camille.

mod common;

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use common::face::{Units, listed};
use common::{VOICE, character, fml, tts};
use greta_bus::frames::{ParamFrame, decode};
use greta_core::draw::RandomDraw;
use greta_core::face::lips::LipModel;
use greta_core::face::timeline::Timeline;
use greta_core::face::units::{AuLibrary, Fap};
use greta_core::face::{Face, blend};
use greta_core::fml::parse;
use greta_core::planner::plan;
use greta_core::realizer::{Part, Realized, Realizer};

/// The rarest choice, of both boundaries of 12, comes once in 300 draws or so.
const DRAWS: u64 = 5000;
/// Java takes the face 3 to 5 frames ahead of the lips.
const LEADS: RangeInclusive<i32> = 3..=5;
/// A request's first frames may still show the face of the one before.
const FIRST: usize = 3;
const LIPS_HELD: i32 = 5;

/// What one core sent for one request.
struct Sent {
    /// The start of the audio, on the core's clock; none for a laugh.
    start: Option<f64>,
    frames: Vec<ParamFrame>,
}

/// The requests of a capture, in the order they were sent: the pass, the FML and what the core `side` sent.
fn captured(side: &str) -> Vec<(u32, String, Sent)> {
    let folder = std::env::var_os("GRETA_STAGE3_CAPTURE").expect("GRETA_STAGE3_CAPTURE");
    let subfolders = |folder: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{folder:?}: {e}"));
        let paths = entries.map(|entry| entry.unwrap().path());
        paths.filter(|path| path.is_dir()).collect()
    };
    let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_string();
    let mut files = Vec::new();
    for pass in subfolders(Path::new(&folder)) {
        for request in subfolders(&pass) {
            let file = request.join(format!("{side}.txt"));
            files.push((name(&pass).parse().unwrap(), name(&request), file));
        }
    }
    files.sort();
    assert!(!files.is_empty());
    let requests = files.into_iter().map(|(pass, name, file)| {
        let text = std::fs::read_to_string(file).unwrap();
        let (start, frames) = text.split_once('\n').unwrap();
        let start = start.parse::<f64>().ok().filter(|start| start.is_finite());
        let frames = if frames.is_empty() {
            Vec::new()
        } else {
            decode(frames).unwrap()
        };
        assert_eq!(start.is_none(), frames.is_empty(), "pass {pass} {name}");
        (pass, name, Sent { start, frames })
    });
    requests.collect()
}

/// What the realizer makes of the request when it starts at `start`, for each draw that gives the face something else.
fn drawn(name: &str, start: f64) -> impl Iterator<Item = (u64, Realized)> {
    let character = character();
    let intentions = parse(&fml(name)).unwrap();
    let mut seen: Vec<Vec<(f64, Units)>> = Vec::new();
    (0..DRAWS).filter_map(move |seed| {
        let mut draw = RandomDraw::new(seed);
        let signals = plan(intentions.clone(), &character, VOICE, &mut tts(), &mut draw).unwrap();
        // Neither the turn of the neck nor the requests before change the keyframes of the face.
        let mut realizer = Realizer::new(0.0, character.libraries.clone());
        let realized = realizer.realize(&signals, 0.0, start).unwrap();
        let keys = realized
            .keyframes
            .iter()
            .filter_map(|keyframe| match &keyframe.part {
                Part::Face(units) => Some((keyframe.offset, listed(units))),
                _ => None,
            });
        let keys = keys.collect();
        if seen.contains(&keys) {
            return None;
        }
        seen.push(keys);
        Some((seed, realized))
    })
}

/// Every frame of greta-core, exactly: for some draw, `Face` gives them again, one request after the other.
#[test]
#[ignore = "needs a capture of a running greta-core"]
fn some_draw_gives_the_cores_own_frames() {
    let character = character();
    let mut face = Face::new(character.units, character.lips);
    // The next number to ask `face` for.
    let mut next = None;
    let (mut frames, mut wrong) = (0, Vec::new());
    for (pass, name, sent) in captured("rust") {
        let Some(start) = sent.start else { continue };
        let id = format!("pass {pass} {name}");
        let (first, last) = (sent.frames[0].number, sent.frames.last().unwrap().number);
        let tick = |face: &mut Face, number: i32| face.due(f64::from(number) * 0.04 + 0.013);
        let found = drawn(&name, start).find_map(|(seed, realized)| {
            // The last frame before the request came: the one before its first, or some earlier.
            (0..5).find_map(|earlier| {
                let mut face = face.clone();
                let before = first - 1 - earlier;
                for number in next.unwrap_or(first)..=before {
                    tick(&mut face, number);
                }
                face.perform(&id, &realized);
                let from = next.map_or(first, |next: i32| next.max(before + 1));
                let sent_for = (from..=last).flat_map(|number| tick(&mut face, number));
                let ours = sent_for.filter(|(request, _)| *request == id);
                let ours: Vec<ParamFrame> = ours.map(|(_, frame)| frame).collect();
                (ours == sent.frames).then_some((seed, face))
            })
        });
        match found {
            Some((seed, after)) => {
                println!(
                    "{id:32} start {start:8.3} {:3} frames (draw {seed})",
                    sent.frames.len()
                );
                frames += sent.frames.len();
                face = after;
                next = Some(last + 1);
            }
            None => wrong.push(id),
        }
    }
    println!("{frames} frames of greta-core");
    assert!(wrong.is_empty(), "no draw gives the frames of {wrong:#?}");
}

/// What Java's Simple AU Performer and Lip Model hand to the Lip Blender, by number.
#[derive(Clone)]
struct Parts {
    units: AuLibrary,
    lips_of: LipModel,
    timeline: Timeline,
    /// The next number to read from the timeline.
    next: i32,
    faces: BTreeMap<i32, Fap>,
    lips: BTreeMap<i32, Fap>,
    /// The last key, when the performer left its number out: its thread takes a little more than 40 ms a turn. The face
    /// then stays at the frame before it.
    missed: Option<i32>,
}

impl Parts {
    /// The faces up to `last`; each stays until the next one comes.
    fn read(&mut self, last: i32) {
        for number in self.next..=last {
            // The performer works 5 frames ahead of the clock.
            let units = self.timeline.read(number, f64::from(number - 5) / 25.0);
            let units = units.filter(|_| self.missed != Some(number));
            let face = match (units, self.faces.last_key_value()) {
                (Some((_, units)), _) => self.units.faps(&units),
                (None, Some((_, held))) => *held,
                (None, None) => [None; 70],
            };
            self.faces.insert(number, face);
        }
        self.next = self.next.max(last + 1);
    }

    /// Those of a request too; `miss` leaves the last key out.
    fn perform(&mut self, realized: &Realized, miss: bool) {
        let number = |offset: f64| ((offset + realized.absolute_start) * 25.0) as i32;
        // It has read ahead before the request comes.
        self.read(number(0.0) + 4);
        let mut keys = Vec::new();
        for keyframe in &realized.keyframes {
            match &keyframe.part {
                Part::Face(units) => keys.push((number(keyframe.offset), (**units).clone())),
                Part::Phonemes(phonemes) => {
                    let first = number(keyframe.offset);
                    self.lips
                        .extend((first..).zip(self.lips_of.frames(phonemes)));
                }
                _ => {}
            }
        }
        self.timeline.blend(keys, Some("request"));
        let last = self.timeline.keys().last().map(|(number, _)| number);
        self.missed = last.filter(|_| miss);
        self.faces = self.faces.split_off(&(number(0.0) - 10));
    }

    /// The blender's frame of `number`, the face taken `lead` frames ahead.
    fn blended(&self, number: i32, lead: i32) -> Option<Fap> {
        let face = self.faces.get(&(number + lead))?;
        let mouth = self.lips.range(..=number).next_back();
        let next = self.lips.range(number + 1..).next().map(|(next, _)| *next);
        // The last lips stay longer when others have been handed over, 2 frames ahead, by the time they would go.
        let stays = |of: i32| {
            number - of <= LIPS_HELD || next.is_some_and(|next| next - 2 <= of + LIPS_HELD + 1)
        };
        Some(match mouth.filter(|(of, _)| stays(**of)) {
            Some((_, lips)) => blend(face, lips),
            None => *face,
        })
    }

    /// The frames sent for the last request; `None` when one is something else.
    fn explain(&self, sent: &[ParamFrame]) -> Option<Tally> {
        let mut total = Tally::default();
        for frame in sent {
            let ours = LEADS.filter_map(|lead| self.blended(frame.number, lead));
            let found = ours.filter_map(|ours| same(&ours, frame));
            total.add(&found.min_by_key(|tally| tally.ones)?);
        }
        Some(total)
    }
}

/// How frames were explained.
#[derive(Debug, Default)]
struct Tally {
    values: usize,
    /// Of these, 1 unit off.
    ones: usize,
    /// Requests whose last key was left out.
    missed: usize,
}

impl Tally {
    fn add(&mut self, other: &Tally) {
        self.values += other.values;
        self.ones += other.ones;
        self.missed += other.missed;
    }
}

/// Whether `sent` shows `ours`: the same channels, no value more than 1 off.
fn same(ours: &Fap, sent: &ParamFrame) -> Option<Tally> {
    let mut tally = Tally::default();
    for (ours, sent) in ours[1..].iter().zip(&sent.values) {
        match (ours, sent) {
            (None, None) => {}
            (Some(ours), Some(sent)) if ours.abs_diff(*sent) <= 1 => {
                tally.values += 1;
                tally.ones += usize::from(ours != sent);
            }
            _ => return None,
        }
    }
    Some(tally)
}

/// The frames of one core, all but the first 3 of each request.
fn blended(side: &str) -> Tally {
    let character = character();
    let mut parts: Option<Parts> = None;
    let (mut frames, mut total, mut wrong) = (0, Tally::default(), Vec::new());
    for (pass, name, sent) in captured(side) {
        let Some(start) = sent.start else { continue };
        let (first, last) = (sent.frames[0].number, sent.frames.last().unwrap().number);
        let before = parts.take().unwrap_or_else(|| Parts {
            units: character.units.clone(),
            lips_of: character.lips.clone(),
            timeline: Timeline::default(),
            next: first,
            faces: BTreeMap::new(),
            lips: BTreeMap::new(),
            missed: None,
        });
        let found = drawn(&name, start).find_map(|(seed, realized)| {
            [false, true].into_iter().find_map(|miss| {
                let mut parts = before.clone();
                parts.perform(&realized, miss);
                // The performer has not read all of this when the next request comes.
                let mut shown = parts.clone();
                shown.read(last + LEADS.end());
                let mut tally = shown.explain(&sent.frames[FIRST..])?;
                tally.missed += usize::from(miss);
                Some((seed, tally, parts))
            })
        });
        let count = sent.frames.len() - FIRST;
        parts = Some(match found {
            Some((seed, tally, after)) => {
                println!(
                    "{side} pass {pass} {name:24} start {start:8.3} {count:3} frames, {tally:?} (draw {seed})"
                );
                frames += count;
                total.add(&tally);
                after
            }
            None => {
                wrong.push(format!("pass {pass} {name}, {count} frames"));
                before
            }
        });
    }
    println!("{side}: {frames} frames, {total:?}");
    assert!(wrong.is_empty(), "no draw gives the frames of {wrong:#?}");
    total
}

#[test]
#[ignore = "needs a capture of a running Greta"]
fn javas_frames_are_the_ports_blended() {
    let tally = blended("java");
    // Rounding in Java's order of the operations gives a few.
    assert!(tally.ones * 1000 <= tally.values, "{tally:?}");
}

#[test]
#[ignore = "needs a capture of a running greta-core"]
fn the_cores_frames_are_the_ports_blended() {
    let tally = blended("rust");
    // It reads every number.
    assert_eq!((tally.ones, tally.missed), (0, 0));
}
