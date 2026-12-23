//! The keyframes of the face and the eyes (`FaceKeyframeGenerator.java`, `GazeKeyframeGenerator.java:872-1391`,
//! `FaceSignal.schedule`).

use super::timeline::Timeline;
use super::units::{Action, ActionUnits, FaceLibrary, Side};
use crate::math::to_radians;
use crate::realizer::end_value;
use crate::signals::{Modality, Signal};

/// `Constants.FRAME_DURATION_SECONDS`.
const FRAME_DURATION: f64 = 1.0 / 25.0;

/// Units on a frame.
type Key = (i32, ActionUnits);

/// The keys of the faces and gazes among `signals`, each at its time from the request's start. When the request has a
/// face, the keys of the eyes are blended with it and lose those that set nothing (`findExistingAU`).
pub(crate) fn face_keys(signals: &[Signal], library: &FaceLibrary) -> Vec<(f64, ActionUnits)> {
    let of = |modality| signals.iter().filter(move |s| s.modality == modality);
    let mut gazes: Vec<&Signal> = of(Modality::Gaze).collect();
    gazes.sort_by(|a, b| end_value(a).total_cmp(&end_value(b)));
    let mut eyes: Vec<(f64, Key)> = Vec::new();
    for gaze in gazes {
        match library.get(&gaze.lexeme) {
            Some(actions) => eyes.extend(at_their_frames(&eyes_moving(gaze, actions))),
            None => {
                let end = end_value(gaze);
                eyes.extend(
                    [Side::Left, Side::Right].map(|side| (end, (frame_of(end), ahead(side)))),
                );
            }
        }
    }
    if of(Modality::Face).next().is_none() {
        return eyes
            .into_iter()
            .map(|(at, (_, units))| (at, units))
            .collect();
    }
    let mut timeline = Timeline::default();
    timeline.blend(eyes.into_iter().map(|(_, key)| key).collect(), None);
    timeline.drop_empty();
    for face in of(Modality::Face) {
        let actions = library.get(&face.lexeme).unwrap_or_default();
        timeline.blend(face_moving(face, actions), None);
    }
    let keys = at_their_frames(&timeline);
    keys.map(|(at, (_, units))| (at, units)).collect()
}

/// `(int)(time · 25)`
fn frame_of(time: f64) -> i32 {
    (time * 25.0) as i32
}

/// Each key of the timeline at the time of its frame, which may not round back to it (29 · 0.04 · 25 < 29).
fn at_their_frames(timeline: &Timeline) -> impl Iterator<Item = (f64, Key)> {
    let keys = timeline.keys();
    keys.map(|(frame, units)| (f64::from(frame) * FRAME_DURATION, (frame, units.clone())))
}

/// The expression at `time`, its intensities times `scale` (`generateAUAPFrameFromAUItems`).
fn key(actions: &[Action], time: f64, scale: f64) -> Key {
    let mut units = ActionUnits::default();
    for action in actions {
        for side in [Side::Left, Side::Right] {
            if action.side.is_none_or(|only| only == side) {
                units.put(action.unit, side, action.intensity * scale);
            }
        }
    }
    (frame_of(time), units)
}

/// A gaze whose name is in the face library: at its start, its thirds and its end. Java gives the **time** where the
/// scale of the moment is meant, so that the eyes turn further the later it is, and stay there (a known bug of Java's).
fn eyes_moving(gaze: &Signal, actions: &[Action]) -> Timeline {
    let (start, end) = (gaze.start_value(), end_value(gaze));
    let third = (end - start) / 3.0;
    let ready = start + third;
    let relax = ready + third;
    let keys = [start, ready, ready, relax, end];
    let keys = keys.map(|time| key(actions, time, time * gaze.expressive.intensity));
    let mut timeline = Timeline::default();
    timeline.blend(keys.into(), None);
    timeline
}

/// An eye that looks straight ahead (`setupAUAPFrameForEyeSide`).
fn ahead(side: Side) -> ActionUnits {
    let mut units = ActionUnits::default();
    for unit in 61..=64 {
        units.put(unit, side, 0.0);
    }
    units
}

/// Where a gaze shift goes, from where the eyes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Right,
    Left,
    UpRight,
    UpLeft,
    DownRight,
    DownLeft,
}

impl Direction {
    /// In the order of `MicrosaccadeFrame.java`, which draws one of them.
    pub const ALL: [Direction; 8] = [
        Direction::Up,
        Direction::Down,
        Direction::Right,
        Direction::Left,
        Direction::UpRight,
        Direction::UpLeft,
        Direction::DownRight,
        Direction::DownLeft,
    ];
}

/// How far an eye turns, in degrees: a unit of 1 to the left or the right, up, and down (`EYES_YAW_LIMIT`,
/// `EYES_PITCH_LIMIT` and half of it).
const FULL_SIDEWAYS: f64 = 50.0;
const FULL_UP: f64 = 60.0;
const FULL_DOWN: f64 = 30.0;

/// The keys of a gaze shift of a few degrees without a target, for each eye, at their times from the signal's start: it
/// begins before that ([`GLANCE_BEFORE`]). The eyes stay where they are at its end.
pub fn glance(direction: Direction, degrees: f64) -> Vec<(f64, ActionUnits)> {
    use Direction::*;
    let sideways = match direction {
        Left | UpLeft | DownLeft => Some(61),
        Right | UpRight | DownRight => Some(62),
        Up | Down => None,
    };
    let upright = match direction {
        Up | UpRight | UpLeft => Some((63, FULL_UP)),
        Down | DownRight | DownLeft => Some((64, FULL_DOWN)),
        Left | Right => None,
    };
    let units = [sideways.map(|unit| (unit, FULL_SIDEWAYS)), upright];
    let eye = |side, degrees: f64| {
        let mut eye = ActionUnits::default();
        for (unit, full) in units.into_iter().flatten() {
            eye.put(unit, side, to_radians(degrees) / to_radians(full));
        }
        eye
    };
    let keys = [(-GLANCE_BEFORE, 0.0), (-0.1, degrees), (0.01, degrees)];
    let keys = keys
        .into_iter()
        .flat_map(|(at, degrees)| [Side::Left, Side::Right].map(|side| (at, eye(side, degrees))));
    keys.collect()
}

/// How long before its start a gaze shift begins to move the eyes. A request that begins before its start is put off by
/// as much (`Realizer.java`), so this is how long after its time the signal starts.
pub(super) const GLANCE_BEFORE: f64 = 0.5;

/// The five keys of a face; none if it ends before it starts, which Java does not schedule.
fn face_moving(face: &Signal, actions: &[Action]) -> Vec<Key> {
    let (start, end) = (face.start_value(), end_value(face));
    if end < start {
        return Vec::new();
    }
    let [attack, decay, sustain] = moments(face, start, end);
    // No time between attack and decay: no peak.
    let (peak, held) = if attack == decay {
        (0.95, 0.95)
    } else {
        (1.0, 0.9)
    };
    let scales = [
        (start, 0.0),
        (attack, peak),
        (decay, held),
        (sustain, held),
        (end, 0.0),
    ];
    let key = |(time, scale)| key(actions, time, scale * face.expressive.intensity);
    scales.map(key).into()
}

/// `FaceSignal.schedule` with start and end given: attack, decay and sustain. A stronger face takes longer to come and
/// go, one with a high TMP less long.
fn moments(face: &Signal, start: f64, end: f64) -> [f64; 3] {
    let intensity = face.expressive.intensity.clamp(0.0, 1.0);
    let slowness = face.expressive.tmp.clamp(0.0, 1.0) * (1.0 - 3.0) + 3.0;
    let whole = end - start;
    let to_attack = 0.2 * intensity * slowness;
    let to_decay = 0.1 * intensity * slowness;
    let to_end = to_attack;
    let (to_attack, to_decay, to_sustain) = if to_attack + to_decay + to_end > whole {
        (0.4 * whole, 0.2 * whole, 0.0)
    } else {
        (to_attack, to_decay, whole - (to_attack + to_decay + to_end))
    };
    [
        start + to_attack,
        start + (to_attack + to_decay),
        start + (to_attack + to_decay + to_sustain),
    ]
}
