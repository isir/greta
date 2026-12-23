//! What a request with `composition="replace"` does to the frames of those before it (`BodyAnimationBapBlender`).

use std::collections::BTreeMap;

use greta_bus::frames::ParamFrame;

use super::Pose;
use super::frames::BAPS;
use crate::mode::Reaction;

/// How many frames the body takes from one request to the next.
pub const FADE: i32 = 10;

/// How long HALT and OVERLAP keep a gesture in the air, in frames: as it is, then drawn back or stretched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Holds {
    pub hold: i32,
    pub retract: i32,
}

impl Holds {
    /// An OVERLAP does not hold the gesture as it is (`BodyAnimationBapBlender.java:250-252`, for that request only).
    fn of(self, reaction: Reaction) -> Holds {
        match reaction {
            Reaction::Overlap => Holds { hold: 0, ..self },
            _ => self,
        }
    }

    /// How many frames it takes until the arms are the new request's.
    pub(super) fn frames(self, reaction: Reaction) -> i32 {
        let Holds { hold, retract } = self.of(reaction);
        hold + FADE + retract + FADE
    }
}

/// Whether a BAP is of the arms and legs, all that HALT and OVERLAP hold.
pub(super) fn is_limb(channel: usize) -> bool {
    (4..=47).contains(&channel) || (123..=180).contains(&channel)
}

pub(super) fn empty(number: i32) -> ParamFrame {
    ParamFrame {
        number,
        values: vec![None; BAPS],
    }
}

fn mix(old: i32, new: i32, weight: f64) -> i32 {
    (f64::from(new) * weight + f64::from(old) * (1.0 - weight)) as i32
}

/// HALT and OVERLAP as Java has them (`replaceFramesWithInterruption`): the frames of a request, the first one left
/// out, under the arms and legs of `pose`, the old frame with the number of the second one. They are held, go to 0.75
/// (HALT) or 1.25 (OVERLAP) of the pose, stay there, and go to the new request. A channel that it does not set there
/// goes to 0 and stays a tenth short of it.
pub fn interrupted(
    frames: Vec<ParamFrame>,
    pose: &ParamFrame,
    reaction: Reaction,
    holds: Holds,
) -> Vec<ParamFrame> {
    let Holds { hold, retract } = holds.of(reaction);
    let further = if reaction == Reaction::Overlap {
        0.25
    } else {
        -0.25
    };
    let new = frames.into_iter().skip(1);
    let mut new: BTreeMap<i32, ParamFrame> = new.map(|frame| (frame.number, frame)).collect();
    let step = |i: i32| f64::from(i) / f64::from(FADE);
    let last = pose.number + holds.frames(reaction);
    // Java takes the head and the torso out of the frame it goes to.
    if let Some(after) = new.get_mut(&last) {
        for channel in (1..=BAPS).filter(|channel| !is_limb(*channel)) {
            after.values[channel - 1] = None;
        }
    }
    let after = new.get(&last).cloned().unwrap_or_else(|| empty(last));
    for channel in (1..=BAPS).filter(|channel| is_limb(*channel)) {
        let held = pose.value(channel);
        let stretched = |i| held.map(|held| mix(0, held, 1.0 + further * step(i)));
        let to = after.value(channel);
        for i in 0..holds.frames(reaction) {
            let moving = i - hold + 1;
            let leaving = moving - FADE - retract;
            let value = if moving <= 0 {
                held
            } else if leaving <= 0 {
                stretched(moving.min(FADE))
            } else if leaving < FADE {
                let from = stretched(FADE);
                let set = from.is_some() || to.is_some();
                set.then(|| mix(from.unwrap_or(0), to.unwrap_or(0), step(leaving)))
            } else {
                to
            };
            let number = pose.number + i;
            let frame = new.entry(number).or_insert_with(|| empty(number));
            frame.values[channel - 1] = value.or(frame.values[channel - 1]);
        }
    }
    new.into_values().collect()
}

/// How the body would have gone on: how it stands at each of `FADE` frames, and which channels they set.
pub(super) struct Old {
    pub shown: Vec<Pose>,
    pub sets: Vec<bool>,
}

/// Which channels go from the old frames to the new ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fading {
    All,
    /// The head and the torso while the new request does not move them: HALT and OVERLAP care for the arms and legs.
    Left,
}

/// The frames of a request, its first `FADE` from `start` on (as many, if it is shorter) coming from the old ones in
/// equal steps. While the new request does not set a channel, this goes to the first value it will have, or to 0 if it
/// has none; but arms and legs that no old frame moves stay.
pub(super) fn faded(
    frames: Vec<ParamFrame>,
    start: i32,
    old: &Old,
    fading: Fading,
) -> Vec<ParamFrame> {
    let mut new: BTreeMap<i32, ParamFrame> = frames
        .into_iter()
        .map(|frame| (frame.number, frame))
        .collect();
    let numbers = start..start + FADE;
    for number in numbers.clone() {
        new.entry(number).or_insert_with(|| empty(number));
    }
    for channel in 1..=BAPS {
        let i = channel - 1;
        if fading == Fading::Left && is_limb(channel) {
            continue;
        }
        let first = new.values().find_map(|frame| frame.values[i]);
        let moved = old.sets[i] || (!is_limb(channel) && old.shown[0].0[i] != 0);
        let Some(mut to) = first.or(moved.then_some(0)) else {
            continue;
        };
        for (step, (number, shown)) in (1..).zip(numbers.clone().zip(&old.shown)) {
            let value = &mut new.get_mut(&number).expect("all were made").values[i];
            to = value.unwrap_or(to);
            if value.is_none() || fading == Fading::All {
                *value = Some(mix(shown.0[i], to, f64::from(step) / f64::from(FADE)));
            }
        }
    }
    new.into_values().collect()
}
