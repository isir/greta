//! How the neighbours of a phoneme change the targets of its lips (`CalculationCoarticulation.java`, with Java's bugs).
//! Single precision where Java has it.

use crate::speech::Sound;

/// The channels of the lips: upper and lower lip opening, jaw, lip width, upper and lower protrusion, corners; the 8th
/// is the lower lip opening again, and only gives the times of FAP 1.
pub(super) const CHANNELS: usize = 8;

/// Per channel, a value for each point: 3 for a vowel; for the others, 1 and two that stay 0.
pub(super) type Points = [[f32; 3]; CHANNELS];

/// A phoneme before its neighbours are mixed in.
#[derive(Debug, Clone, Default)]
pub(super) struct Shape {
    /// When its points are reached, seconds from the start of the speech.
    pub times: Points,
    /// Its targets next to the phoneme before it, and next to the one after it.
    pub before: Points,
    pub after: Points,
}

/// What decides how a phoneme is mixed: itself, its logical neighbours, and the phonemes right beside it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Context {
    pub sound: Sound,
    pub previous: Option<Sound>,
    pub next: Option<Sound>,
    pub beside: (Option<Sound>, Option<Sound>),
}

pub(super) fn is_vowel(sound: Sound) -> bool {
    use Sound::*;
    matches!(
        sound,
        a | a1 | e | e1 | E1 | i | i1 | o | o1 | O1 | u | u1 | y
    )
}

pub(super) fn is_bilabial(sound: Sound) -> bool {
    matches!(sound, Sound::b | Sound::m | Sound::p)
}

pub(super) fn is_labiodental(sound: Sound) -> bool {
    matches!(sound, Sound::f | Sound::v)
}

/// Said with the lips pushed forward.
fn is_protruded(sound: Sound) -> bool {
    matches!(sound, Sound::tS | Sound::SS | Sound::q | Sound::w)
}

/// The vowels that pull the lips of a vowel right beside them.
fn is_rounded(sound: Sound) -> bool {
    use Sound::*;
    matches!(sound, u | u1 | o | o1 | O1 | y)
}

const STRONG: f64 = 4.5;
const MILD: f64 = 3.5;

/// How the targets of the two sides are mixed, by how far the phoneme is from the one to the other, 0 to 1.
#[derive(Debug, Clone, Copy)]
enum Mix {
    /// `A_coart`: goes to the next side early.
    Early(f64),
    /// `CO_coart`: keeps the previous side until late.
    Late(f64),
    Linear,
}

impl Mix {
    fn of(self, way: f64, previous: f32, next: f32) -> f32 {
        let (previous, next) = (f64::from(previous), f64::from(next));
        let mixed = match self {
            Mix::Early(strength) => {
                let low = (-strength).exp();
                let shift = (1.0 + low) / (low - 1.0);
                let share = -2.0 * shift / (1.0 + (-strength * way).exp()) + shift;
                share * next + (1.0 - share) * previous
            }
            Mix::Late(strength) => {
                let high = strength.exp();
                let shift = (high + 1.0) / (high - 1.0);
                let share = -2.0 * shift / (1.0 + (-strength * (way - 1.0)).exp()) + shift;
                share * previous + (1.0 - share) * next
            }
            Mix::Linear => (1.0 - way) * previous + way * next,
        };
        mixed as f32
    }
}

/// The targets of `shapes[at]` once mixed.
pub(super) fn mixed(shapes: &[Shape], at: usize, context: Context) -> Points {
    let not_pause = |sound: Option<Sound>| sound.filter(|sound| *sound != Sound::pause);
    if is_vowel(context.sound) {
        return vowel(shapes, at, context);
    }
    if context.sound == Sound::pause {
        return Points::default();
    }
    match (not_pause(context.previous), not_pause(context.next)) {
        (Some(previous), Some(next)) => consonant(shapes, at, (previous, context.sound, next)),
        (_, Some(_)) => shapes[at].after,
        (Some(_), None) => shapes[at].before,
        (None, None) => Points::default(),
    }
}

/// How far point `point` of `shapes[at]` is between the first points of the phonemes right beside it.
fn way(shapes: &[Shape], at: usize, channel: usize, point: usize) -> f64 {
    let first = |index: Option<usize>| {
        let shape = index.and_then(|at| shapes.get(at));
        shape.map_or(0.0, |shape| shape.times[channel][0])
    };
    let (from, to) = (first(at.checked_sub(1)), first(Some(at + 1)));
    f64::from((shapes[at].times[channel][point] - from) / (to - from))
}

fn vowel(shapes: &[Shape], at: usize, context: Context) -> Points {
    let shape = &shapes[at];
    let mut targets = Points::default();
    for (channel, targets) in targets.iter_mut().enumerate().take(7) {
        let marked = |sound: Option<Sound>| {
            sound.is_some_and(|sound| {
                is_protruded(sound)
                    || (channel <= 2 && is_bilabial(sound))
                    || (channel != 3 && is_labiodental(sound))
            })
        };
        let strength = if channel <= 2 { MILD } else { STRONG };
        let mix = if marked(context.previous) {
            Mix::Late(strength)
        } else if marked(context.next) {
            Mix::Early(strength)
        } else {
            Mix::Linear
        };
        for (point, target) in targets.iter_mut().enumerate() {
            let (before, after) = (shape.before[channel][point], shape.after[channel][point]);
            let (from, to) = match (channel, mix) {
                (3..=5, Mix::Linear) => (before, before), // a Java bug, kept
                (6, Mix::Early(_)) => (after, before),    // a Java bug, kept
                _ => (before, after),
            };
            *target = mix.of(way(shapes, at, channel, point), from, to);
        }
    }
    // A rounded vowel right beside it, the one after it last.
    let mut pull = |by: Option<Sound>, theirs: Option<&Points>, own: &Points| {
        let Some(theirs) = theirs.filter(|_| by.is_some_and(is_rounded)) else {
            return;
        };
        if !is_rounded(context.sound) {
            for channel in 0..7 {
                for point in 0..3 {
                    targets[channel][point] = (theirs[channel][point] + own[channel][point]) / 2.0;
                }
            }
        }
    };
    let before = at.checked_sub(1).map(|at| &shapes[at].after);
    pull(context.beside.0, before, &shape.before);
    let after = shapes.get(at + 1).map(|shape| &shape.before);
    pull(context.beside.1, after, &shape.after);
    targets
}

/// A consonant between two vowels, given in the order they are said. Only these six types of vowels are told apart:
/// next to `a1` or `e1` most targets stay 0 (a known bug of Java's).
fn consonant(shapes: &[Shape], at: usize, said: (Sound, Sound, Sound)) -> Points {
    use Sound::*;
    let (previous, sound, next) = said;
    let mut targets = Points::default();
    for (channel, targets) in targets.iter_mut().enumerate().take(7) {
        // The last rule that applies counts.
        let mix = match channel {
            0..=2 => match (previous, next) {
                (e | o, u | i | y) => Some(Mix::Late(MILD)),
                (u | i | y, e | o) => Some(Mix::Early(STRONG)),
                (e | o, e | o) | (u | i | y, u | i | y) => Some(Mix::Linear),
                (_, a) => Some(Mix::Early(STRONG)),
                (a, _) => Some(Mix::Late(STRONG)),
                _ => None,
            },
            // Java tests `tS` twice where it means `SS` (a known bug of Java's).
            _ if matches!(sound, tS | q | w) => None,
            3 => match (previous, next) {
                (e | i | u | o | y, a) => Some(Mix::Late(STRONG)),
                (a, e | i | u | o | y) => Some(Mix::Early(STRONG)),
                (e | i | u | o | y, e | i | u | o | y) => Some(Mix::Linear),
                _ => None,
            },
            _ => match (previous, next) {
                (a | e | i | o | u | y, u | o | y) => Some(Mix::Early(STRONG)),
                (u | o | y, a | e | i) => Some(Mix::Late(STRONG)),
                (a | e | i, a | e | i) => Some(Mix::Linear),
                _ => None,
            },
        };
        if let Some(mix) = mix {
            let (before, after) = (shapes[at].before[channel][0], shapes[at].after[channel][0]);
            targets[0] = mix.of(way(shapes, at, channel, 0), before, after);
        }
    }
    targets
}
