#![allow(dead_code)]
//! What Java's own classes made of FAP and BAP (`fixtures/bones/*.bones`).

use std::collections::BTreeMap;

use greta_avatar::figure::{Figure, Place};
use greta_avatar::ogre::skeleton;
use greta_core::math::{Quat, Vec3};

use super::{fixture, media};

/// By how much a rotation, a place in metres or a size may differ.
pub const NEAR: f64 = 1e-5;

/// What Java has moved, bone by bone; the rest is as before.
pub type Moved = BTreeMap<String, Move>;

#[derive(Default)]
pub struct Move {
    pub turn: Option<Quat>,
    pub place: Option<Vec3>,
    pub size: Option<Vec3>,
}

pub struct Frame {
    pub name: String,
    /// FAP from 1 and BAP from 1; for a frame that follows another, with what that one has left.
    pub face: Vec<Option<i32>>,
    pub body: Vec<Option<i32>>,
    pub agent: Vec3,
    pub moved: Moved,
}

/// What Java turned before the first frame, and the frames.
pub fn recorded(character: &str) -> (Moved, Vec<Frame>) {
    let text = std::fs::read_to_string(fixture(&format!("{character}.bones"))).unwrap();
    let mut start = Moved::new();
    let mut frames: Vec<Frame> = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        match words[0] {
            "start" => {}
            "frame" => {
                let (mut face, mut body) = (vec![None; 69], vec![None; 296]);
                if words[1].starts_with("kept-")
                    && let Some(last) = frames.last().filter(|f| f.name.starts_with("kept-"))
                {
                    (face, body) = (last.face.clone(), last.body.clone());
                }
                for word in &words[2..] {
                    let (channel, value) = word[1..].split_once('=').unwrap();
                    let values = if word.starts_with('f') {
                        &mut face
                    } else {
                        &mut body
                    };
                    let channel: usize = channel.parse().unwrap();
                    values[channel - 1] = Some(value.parse().unwrap());
                }
                frames.push(Frame {
                    name: words[1].into(),
                    face,
                    body,
                    agent: Vec3::ZERO,
                    moved: Moved::new(),
                });
            }
            "agent" => frames.last_mut().unwrap().agent = vector(&words[1..]),
            bone => {
                let moved = frames.last_mut().map_or(&mut start, |f| &mut f.moved);
                moved.insert(bone.into(), bone_line(&words[1..]));
            }
        }
    }
    (start, frames)
}

fn bone_line(mut words: &[&str]) -> Move {
    let mut moved = Move::default();
    while let [kind, rest @ ..] = words {
        let long = if *kind == "r" { 4 } else { 3 };
        let (numbers, next) = rest.split_at(long);
        match *kind {
            "r" => moved.turn = Some(quaternion(numbers)),
            "p" => moved.place = Some(vector(numbers)),
            "s" => moved.size = Some(vector(numbers)),
            other => panic!("{other}?"),
        }
        words = next;
    }
    moved
}

fn numbers(words: &[&str]) -> Vec<f64> {
    words.iter().map(|word| word.parse().unwrap()).collect()
}

fn vector(words: &[&str]) -> Vec3 {
    let n = numbers(words);
    Vec3 {
        x: n[0],
        y: n[1],
        z: n[2],
    }
}

fn quaternion(words: &[&str]) -> Quat {
    let n = numbers(words);
    Quat {
        x: n[0],
        y: n[1],
        z: n[2],
        w: n[3],
    }
}

pub fn figure(character: &str) -> Figure {
    let bones = skeleton(&media(&format!("{character}/body.skeleton"))).unwrap();
    Figure::new(bones).unwrap()
}

pub fn handle(figure: &Figure, bone: &str) -> usize {
    let found = figure.bones().iter().position(|b| b.name == bone);
    found.unwrap_or_else(|| panic!("no bone {bone}"))
}

/// The bone where Java has it.
pub fn expected(before: Place, moved: Option<&Move>) -> Place {
    let Some(moved) = moved else { return before };
    Place {
        turn: moved.turn.unwrap_or(before.turn),
        place: moved.place.unwrap_or(before.place),
        size: moved.size.unwrap_or(before.size),
    }
}

/// The largest difference of a number; `q` and `-q` are the same turn.
pub fn apart(a: Place, b: Place) -> f64 {
    let turn = |sign: f64| {
        let (p, q) = (a.turn, b.turn);
        [
            p.x - sign * q.x,
            p.y - sign * q.y,
            p.z - sign * q.z,
            p.w - sign * q.w,
        ]
    };
    let largest = |numbers: &[f64]| numbers.iter().fold(0.0, |most: f64, n| most.max(n.abs()));
    let lengths = [a.place - b.place, a.size - b.size].map(|v| [v.x, v.y, v.z]);
    let turns = largest(&turn(1.0)).min(largest(&turn(-1.0)));
    turns.max(largest(lengths.as_flattened()))
}

pub fn assert_near(what: &str, found: Place, expected: Place) {
    let apart = apart(found, expected);
    // Also for a number that is none.
    assert!(
        apart <= NEAR,
        "{what}: {apart:e} apart\n  {found:?}\n  {expected:?}"
    );
}
