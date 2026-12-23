//! From the phonemes of a speech to the frames of the lips (`LipModel.java`, `Viseme.java`, `InterpolationLip.java`,
//! `TCBSpline.java`). Single precision where Java has it.

use std::collections::HashMap;
use std::path::Path;

use roxmltree::Node;

use super::coarticulation::{
    CHANNELS, Context, Points, Shape, is_bilabial, is_labiodental, is_vowel, mixed,
};
use super::units::Fap;
use crate::fml::elements;
use crate::speech::{Phoneme, Sound};
use crate::xml::{number, parse};

/// How strongly a character's lips move.
#[derive(Debug, Clone, PartialEq)]
pub struct LipSettings {
    /// Of ULO, LLO, JAW, LW, ULP, LLP, CR (`WEIGHT_*`).
    pub weights: [f64; 7],
    /// `BaseTensionSup`, `BaseTensionInf`.
    pub tension_upper: f32,
    pub tension_lower: f32,
}

/// The names of the first 7 channels in the data.
const NAMES: [&str; 7] = ["ULO", "LLO", "JAW", "LW", "ULP", "LLP", "CR"];

/// The FAPs of each channel.
const FAPS: [&[usize]; CHANNELS] = [
    &[4, 8, 9, 51, 55, 56],
    &[5, 10, 11, 52, 57, 58],
    &[3, 41, 42],
    &[6, 7, 53, 54, 61, 62],
    &[17, 63],
    &[16],
    &[12, 13, 59, 60],
    &[1],
];

/// Between two frames, seconds: `1.0f / 25`.
const STEP: f32 = 0.04;

/// Frames with FAP 1 alone that close the mouth.
const CLOSING: usize = 3;

/// The target of a channel: at its strongest, when that is (0 to 1 of the phoneme), and on both sides of it.
#[derive(Debug, Clone, Copy, Default)]
struct Target {
    apex: f64,
    time: f64,
    middle: f64,
}

type Targets = [Target; 7];

/// The lips of a character.
#[derive(Debug, Clone)]
pub struct LipModel {
    settings: LipSettings,
    /// By phoneme and neighbour.
    data: HashMap<Sound, HashMap<Sound, Targets>>,
}

/// A moment that the curves go through.
struct Point {
    times: [f32; CHANNELS],
    faps: [f32; 70],
}

impl LipModel {
    /// Reads the targets (`LIP_DATA`).
    pub fn load(data: &Path, settings: &LipSettings) -> Result<LipModel, String> {
        Ok(LipModel {
            settings: settings.clone(),
            data: parse(data, read_data)?,
        })
    }

    /// Whether every phoneme has targets; Java's lips would stop with a null pointer at one that has none.
    pub fn check(&self, phonemes: &[Phoneme]) -> Result<(), String> {
        let missing = phonemes.iter().find(|p| !self.data.contains_key(&p.sound));
        missing.map_or(Ok(()), |p| {
            Err(format!("phoneme {} has no lip targets", p.sound.name()))
        })
    }

    /// The lips of a speech: frame `i` is `i · 0.04` s after its phonemes begin; the last three have FAP 1 alone, at
    /// 0.
    pub fn frames(&self, phonemes: &[Phoneme]) -> Vec<Fap> {
        if phonemes.is_empty() {
            return Vec::new();
        }
        let phonemes = padded(phonemes);
        let begins: Vec<f64> = phonemes
            .iter()
            .scan(0.0, |time, phoneme| {
                let begin = *time;
                *time += phoneme.duration;
                Some(begin)
            })
            .collect();
        let last = phonemes.len() - 1;
        let total = begins[last] + phonemes[last].duration;

        let contexts: Vec<Context> = (0..=last).map(|i| context(&phonemes, i)).collect();
        let shapes: Vec<Shape> = (0..=last)
            .map(|i| self.shape(contexts[i], phonemes[i].duration, begins[i]))
            .collect();
        let mut points = vec![Point {
            times: [0.0; CHANNELS],
            faps: [0.0; 70],
        }];
        // The first point of each vowel.
        let mut vowels = Vec::new();
        for i in 0..last {
            let targets = mixed(&shapes, i, contexts[i]);
            let context = contexts[i];
            let near = [context.previous, context.next];
            let pressed =
                i > 1 && i + 1 < last && near.iter().flatten().any(|sound| is_bilabial(*sound));
            let tension = self.tension(context.sound, phonemes[i].duration, begins[i], total);
            let count = if is_vowel(context.sound) { 3 } else { 1 };
            if count == 3 {
                vowels.push(points.len());
            }
            points.extend((0..count).map(|point| Point {
                times: shapes[i].times.map(|times| times[point]),
                faps: faps(context.sound, &shapes[i], &targets, point, pressed, tension),
            }));
        }
        points.push(Point {
            times: [total as f32; CHANNELS],
            faps: [0.0; 70],
        });

        let mut frames = vec![[None; 70]; until(0.0, f64::from(total as f32))];
        for (channel, faps) in FAPS.iter().enumerate() {
            let times: Vec<f64> = points.iter().map(|p| f64::from(p.times[channel])).collect();
            for &fap in *faps {
                let values: Vec<f64> = points.iter().map(|p| f64::from(p.faps[fap])).collect();
                let mut curve = curve(&times, &values, &vowels).into_iter();
                for frame in &mut frames {
                    // 0 where the curve ends too early: Java's array begins with zeros.
                    frame[fap] = Some(curve.next().unwrap_or_default() as i32);
                }
            }
        }
        let mut closed = [None; 70];
        closed[1] = Some(0);
        frames.extend([closed; CLOSING]);
        frames
    }

    /// The targets and times of a phoneme (`Viseme.setTimeAndTargetPreAndTargetSuc`).
    fn shape(&self, context: Context, duration: f64, begin: f64) -> Shape {
        let own = self.data.get(&context.sound);
        let beside = |neighbour: Option<Sound>| own?.get(&base(neighbour?));
        let (before, after) = (beside(context.previous), beside(context.next));
        let vowel = is_vowel(context.sound);
        let mut shape = Shape::default();
        for channel in 0..CHANNELS {
            let source = if channel == 7 { 1 } else { channel };
            let weight = self.settings.weights[source];
            let targets = |side: Option<&Targets>| {
                let target = side.map(|side| side[source]).unwrap_or_default();
                let (apex, middle) = (target.apex * weight, target.middle * weight);
                if vowel {
                    [middle as f32, apex as f32, middle as f32]
                } else {
                    [apex as f32, 0.0, 0.0]
                }
            };
            shape.before[channel] = targets(before);
            shape.after[channel] = targets(after);
            let time = match (before, after) {
                (Some(before), Some(after)) => (before[source].time + after[source].time) / 2.0,
                (Some(side), None) | (None, Some(side)) => side[source].time,
                (None, None) => 0.0,
            };
            let apex = (time * duration) as f32;
            let times = match (vowel, before.or(after)) {
                (true, Some(_)) => [apex / 2.0, apex, apex + (duration as f32 - apex) / 2.0],
                _ => [apex, 0.0, 0.0],
            };
            shape.times[channel] = times.map(|time| time + begin as f32);
        }
        shape
    }

    /// The tension of the upper and the lower lip, less at the beginning of a speech, and in a phoneme that is nearly
    /// all of it (`Viseme.lipToFap`).
    fn tension(&self, sound: Sound, duration: f64, begin: f64, total: f64) -> (f32, f32) {
        let mut share = 1.0f32;
        if begin <= 0.3 {
            share = (begin / 0.3) as f32;
        }
        let most = total - total / 5.0;
        if duration >= most {
            share = (1.0 - (duration - most) / (total / 5.0)) as f32;
        }
        let upper = self.settings.tension_upper * share;
        let lower = self.settings.tension_lower * share;
        if sound == Sound::pause {
            (upper * 4.0 / 5.0, lower * 6.0 / 7.0)
        } else {
            (upper, lower)
        }
    }
}

/// A pause in front and two behind, where there are none (`LipModel.performKeyframes`).
fn padded(phonemes: &[Phoneme]) -> Vec<Phoneme> {
    let pause = |duration| Phoneme {
        sound: Sound::pause,
        duration,
    };
    let is_pause = |phoneme: Option<&Phoneme>| phoneme.is_some_and(|p| p.sound == Sound::pause);
    let mut padded = Vec::with_capacity(phonemes.len() + 3);
    if !is_pause(phonemes.first()) {
        padded.push(pause(0.0));
    }
    padded.extend_from_slice(phonemes);
    while padded.len() < 2 || !padded.iter().rev().take(2).all(|p| is_pause(Some(p))) {
        padded.push(pause(0.04));
    }
    padded
}

/// The neighbours of phoneme `i`: the logical ones are the nearest on each side that are no vowel for a vowel, and that
/// are a vowel or a pause for the others (`FindPrePhonemeAndSucPhoneme`).
fn context(phonemes: &[Phoneme], i: usize) -> Context {
    let vowel = is_vowel(phonemes[i].sound);
    let logical = |sound: &Sound| *sound == Sound::pause || is_vowel(*sound) != vowel;
    let before = phonemes[..i].iter().rev().map(|p| p.sound);
    let after = phonemes[i + 1..].iter().map(|p| p.sound);
    Context {
        sound: phonemes[i].sound,
        previous: before.clone().find(logical),
        next: after.clone().find(logical),
        beside: (before.clone().next(), after.clone().next()),
    }
}

/// The vowel that stands for `sound` as a neighbour (`LipModel.getBaseVowel`).
fn base(sound: Sound) -> Sound {
    use Sound::*;
    match sound {
        a1 => a,
        e1 | E1 => e,
        i1 => i,
        o1 | O1 => o,
        u1 => u,
        other => other,
    }
}

/// The FAPs at one point of a phoneme (`Viseme.lipToFap`); `pressed`: a bilabial is near.
fn faps(
    sound: Sound,
    shape: &Shape,
    targets: &Points,
    point: usize,
    pressed: bool,
    (upper, lower): (f32, f32),
) -> [f32; 70] {
    // Of the side before, a vowel's apex.
    let side = usize::from(is_vowel(sound));
    let (width, protrusion) = (shape.before[3][side], shape.before[4][side]);
    // The inner and the outer line, of the upper then of the lower lip.
    let mut lines = [1.0f32; 4];
    if is_bilabial(sound) {
        lines[1] = 3.0;
    } else {
        if width > 0.0 {
            lines = [0.9, 0.7, 0.9, 0.6];
        } else if width < 0.0 {
            lines[1] *= 1.1;
            lines[3] *= 1.1;
        }
        if pressed {
            lines[1] *= 0.8;
            lines[3] *= 0.8;
        }
    }
    let nose = if protrusion > 0.0 {
        -0.05f32 * -0.05
    } else {
        -0.05
    };
    let nostrils = 0.2f32 * if width > 0.0 { 0.25 } else { 0.1 };

    let target = |channel: usize| targets[channel][point];
    let mut faps = [0.0; 70];
    let mut set = |which: &[usize], value: f32| which.iter().for_each(|fap| faps[*fap] = value);
    set(&[4, 8, 9], -target(0) * lines[0]);
    set(&[51, 55, 56], -target(0) * lines[1] + upper);
    set(&[5, 10, 11], -target(1) * lines[2] + lower * 0.2);
    set(&[52, 57, 58], -target(1) * 0.5 * lines[3] + lower);
    set(&[3], target(2) - lower * 0.01);
    set(&[41, 42], target(2) / 4.0);
    set(&[6, 7, 53, 54], target(3));
    set(&[61, 62], target(3) * nostrils);
    set(&[17], target(4));
    set(&[63], target(4) * nose);
    set(&[16], target(5));
    set(&[12, 13, 59, 60], target(6));
    // How much the lips count against the face.
    let share = match sound {
        Sound::pause => 0.0,
        sound if is_bilabial(sound) || is_labiodental(sound) => 1000.0,
        _ => 500.0,
    };
    set(&[1], share);
    faps
}

/// The number of frames from `start` to `end` (Java's `while` loops).
fn until(start: f64, end: f64) -> usize {
    std::iter::successors(Some(start), |time| Some(time + f64::from(STEP)))
        .take_while(|time| *time <= end)
        .count()
}

/// The curve through all points, one value per frame, in pieces from the first point of a vowel to the last of the
/// next one (`InterpolationLip.getTargetFapsSequence`).
fn curve(times: &[f64], values: &[f64], vowels: &[usize]) -> Vec<f32> {
    let starts = std::iter::once(0).chain(vowels.iter().copied());
    let ends = vowels
        .iter()
        .map(|first| first + 2)
        .chain([times.len() - 1]);
    let mut curve = Vec::new();
    let mut time = 0.0f32;
    for (start, end) in starts.zip(ends) {
        let (times, values) = (&times[start..=end], &values[start..=end]);
        let from = f64::from(time);
        let mut span = 0;
        for frame in 0..until(from, times[times.len() - 1]) {
            let now = from + f64::from(frame as f32 * STEP);
            while span + 2 < times.len() && now > times[span + 1] {
                span += 1;
            }
            curve.push(between(times, values, span, now) as f32);
            time += STEP;
        }
    }
    curve
}

/// The curve between points `span` and `span + 1` (`TCBSpline`, tension 1, no speed at the ends): NaN when they, or two
/// spans side by side, last no time.
fn between(times: &[f64], values: &[f64], span: usize, now: f64) -> f64 {
    let lasts = |span: usize| times[span + 1] - times[span];
    // 0, but not a number where Java divides by 0.
    let speed = |point: usize| {
        if point == 0 || point == times.len() - 1 {
            0.0
        } else {
            2.0 * lasts(point) / (lasts(point) + lasts(point - 1)) * 0.0
        }
    };
    let part = (now - times[span]) / lasts(span);
    let change = values[span + 1] - values[span];
    let (from, to) = (lasts(span) * speed(span), lasts(span) * speed(span + 1));
    values[span]
        + part * from
        + part.powi(2) * (3.0 * change - (2.0 * from + to))
        + part.powi(3) * (-2.0 * change + (from + to))
}

/// `Lipdata.load`: phonemes, their neighbours, a target per channel; a channel left out has 0 everywhere.
fn read_data(root: Node) -> Result<HashMap<Sound, HashMap<Sound, Targets>>, String> {
    let sound = |node: Node| {
        let name = node.attribute("name").unwrap_or_default();
        Sound::named(name).ok_or_else(|| format!("no phoneme {name:?}"))
    };
    let mut data = HashMap::new();
    for phoneme in elements(root) {
        let mut neighbours = HashMap::new();
        for neighbour in elements(phoneme) {
            let mut targets = Targets::default();
            for target in elements(neighbour) {
                let name = target.attribute("name").unwrap_or_default();
                let Some(channel) = NAMES.iter().position(|n| n.eq_ignore_ascii_case(name)) else {
                    continue;
                };
                let given = |key: &str| {
                    number(target, key)?.ok_or_else(|| format!("a target {name} has no {key}"))
                };
                targets[channel] = Target {
                    apex: given("apex")?,
                    time: given("apextime")?,
                    middle: number(target, "middle")?.unwrap_or_default(),
                };
            }
            neighbours.insert(sound(neighbour)?, targets);
        }
        data.insert(sound(phoneme)?, neighbours);
    }
    Ok(data)
}
