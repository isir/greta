//! The face and the lips: from the realizer's keyframes to FAP frames, each given out when its time comes. A model that
//! listens gives a second face, under that of the requests.

pub mod blender;
mod coarticulation;
mod keys;
pub mod lips;
pub mod timeline;
pub mod units;

use std::collections::{BTreeMap, VecDeque};

use greta_bus::frames::ParamFrame;

use crate::body::{current_frame, time_of};
use crate::mode::Mode;
use crate::realizer::{Part, Realized};
pub(crate) use keys::face_keys;
pub use keys::{Direction, glance};
use lips::LipModel;
use timeline::Timeline;
use units::{ActionUnits, AuLibrary, Fap};

/// Which face a frame shows: the one 4 frames later. In Java it depends on two threads, 3 to 5; 4 is the most frequent.
const LEAD: i32 = 4;
/// How far ahead of the clock the Lip Model hands its frames over; they are not replaced any more then.
const LIPS_AHEAD: i32 = 2;
/// Over how many frames the lips of a sentence that is cut off close.
const LIPS_CLOSING: i32 = 5;
/// Over how many a sentence that begins just then takes them over (`LipModel.replaceFrames`).
const LIPS_MIXED: usize = 10;
/// For how many frames the last lips are kept (`LipBlender.LIP_STATE_HOLD_FRAMES`).
const LIPS_HELD: i32 = 5;
/// For how many the last face of the requests is kept over that of a model (`FaceBlender.FACE2_STATE_HOLD_FRAMES`).
const FACE_HELD: i32 = 5;
/// The id of a frame that shows a model's face and no lips, with a number as each has: clients cut it at the `_`.
/// Java's is `From_AU_Parser` with another number for each line.
const MODEL: &str = "From-AU-Parser_0";
/// The id of a frame when only microsaccades moved her so far.
const GLANCES: &str = "idle-Microsaccard_0";
/// How many frames may leave late; with more, the stream goes on at the clock.
const LATE: i32 = 25;

/// The face of the agent: one frame every 40 ms from the first request or the first face of a model on, whether
/// something moves or not (`FaceKeyframePerformer`, `FaceBlender`, `LipModel`, `LipBlender`).
#[derive(Clone)]
pub struct Face {
    units: AuLibrary,
    lips: LipModel,
    timeline: Timeline,
    /// The lips to come, by number, each with its request.
    spoken: BTreeMap<i32, (String, Fap)>,
    /// Those handed over, and the last number that was.
    handed: VecDeque<(i32, (String, Fap))>,
    last_handed: i32,
    /// The last face of a model, from the first one on.
    listening: Option<Fap>,
    /// The small movements of the eyes, apart from the requests, which they leave as they are; and the last one read.
    glances: Timeline,
    eyes: Option<Fap>,
    /// With a model, the faces of the requests to come: hers is shown under theirs of the same number.
    asked: VecDeque<(i32, (String, Fap))>,
    /// What the frames show until something else comes, with its number.
    face: Option<(i32, (String, Fap))>,
    mouth: Option<(i32, (String, Fap))>,
    /// The number of the next frame, and the request of the last one.
    next: Option<i32>,
    request: String,
}

impl Face {
    pub fn new(units: AuLibrary, lips: LipModel) -> Face {
        Face {
            units,
            lips,
            timeline: Timeline::default(),
            spoken: BTreeMap::new(),
            handed: VecDeque::new(),
            last_handed: -1,
            listening: None,
            glances: Timeline::default(),
            eyes: None,
            asked: VecDeque::new(),
            face: None,
            mouth: None,
            next: None,
            request: String::new(),
        }
    }

    /// Blends the face of a request into what is to come; its lips take the place of those under the same numbers. With
    /// `replace` nothing else is to come any more, but the way there. The first request that has any begins the frames.
    pub fn perform(&mut self, request: &str, realized: &Realized) {
        // As Java computes it, the frame before when the sum rounds down (a known bug of Java's).
        let number = |offset: f64| current_frame(offset + realized.absolute_start);
        let mut keys: Vec<(i32, ActionUnits)> = Vec::new();
        let mut sentences: Vec<(i32, Vec<Fap>)> = Vec::new();
        for keyframe in &realized.keyframes {
            match &keyframe.part {
                Part::Face(units) => keys.push((number(keyframe.offset), (**units).clone())),
                Part::Phonemes(phonemes) => {
                    sentences.push((number(keyframe.offset), self.lips.frames(phonemes)));
                }
                _ => {}
            }
        }
        let any = !(keys.is_empty() && sentences.is_empty());
        match realized.mode {
            Mode::Blend | Mode::Append => self.timeline.blend(keys, Some(request)),
            Mode::Replace(_) => {
                // The last frame that is out, when some are late: the others show the way to neutral too.
                let clock = current_frame(realized.now);
                let now = self.next.map_or(clock, |next| clock.min(next - 1));
                self.timeline.replace(now, keys, request);
                if let Some((_, (of, _))) = &mut self.face {
                    *of = request.to_string();
                }
                self.cut_off(request, now + LIPS_AHEAD + 1, sentences.first_mut());
            }
        }
        for (first, lips) in sentences {
            for (number, lips) in (first..).zip(lips) {
                self.spoken.insert(number, (request.to_string(), lips));
            }
        }
        if any && self.next.is_none() {
            self.next = Some(number(0.0));
            self.request = request.to_string();
        }
    }

    /// The face of a model that listens, at `now`: every frame shows it until the next one, under what the requests
    /// ask for. The first one begins the frames, as a request does.
    pub fn listen(&mut self, units: &ActionUnits, now: f64) {
        self.listening = Some(self.units.faps(units));
        self.next.get_or_insert(current_frame(now));
    }

    /// A small movement of the eyes at `now`, blended into the one before and added to what the frames show. It is no
    /// request: they keep the id that they have.
    pub fn glance(&mut self, direction: Direction, degrees: f64, now: f64) {
        let start = now + keys::GLANCE_BEFORE;
        let keys = glance(direction, degrees).into_iter();
        let keys = keys.map(|(offset, units)| (current_frame(offset + start), units));
        self.glances.blend(keys.collect(), None);
        if self.next.is_none() {
            self.next = Some(current_frame(now));
            self.request = GLANCES.to_string();
        }
    }

    /// Takes away the lips that are not handed over yet, from the frame `next` on. A new sentence that has begun by then
    /// is mixed into them, as in Java; else they close, for the request that stops them.
    fn cut_off(&mut self, request: &str, next: i32, sentence: Option<&mut (i32, Vec<Fap>)>) {
        let old = std::mem::take(&mut self.spoken);
        match sentence {
            Some((first, lips)) if *first <= next => {
                let mixed = lips.len().min(LIPS_MIXED);
                for (i, (number, lips)) in (1..mixed).zip((*first..).zip(lips)) {
                    if let Some((_, old)) = old.get(&number) {
                        *lips = mix(old, lips, i as f64 / mixed as f64);
                    }
                }
            }
            _ => {
                for (step, number) in (1..=LIPS_CLOSING).zip(next..) {
                    if let Some((_, lips)) = old.get(&number) {
                        let weight = f64::from(step) / f64::from(LIPS_CLOSING);
                        let lips = mix(lips, &[None; 70], weight);
                        self.spoken.insert(number, (request.to_string(), lips));
                    }
                }
            }
        }
    }

    /// The frames whose time has come, in order, each with its request. When more than a second of them is late, only
    /// the last one.
    pub fn due(&mut self, now: f64) -> Vec<(String, ParamFrame)> {
        let current = current_frame(now);
        let Some(mut next) = self.next.filter(|next| *next <= current) else {
            return Vec::new();
        };
        if current - next >= LATE {
            eprintln!("greta-core: {} face frames late: left out", current - next);
            // The last one shows what these lead to.
            while next < current && !self.is_still(next) {
                self.show(next);
                next += 1;
            }
            next = current;
        }
        self.next = Some(current + 1);
        (next..=current)
            .filter_map(|number| {
                let (request, faps) = self.show(number)?;
                self.request.clone_from(&request);
                let values = faps[1..].to_vec();
                Some((request, ParamFrame { number, values }))
            })
            .collect()
    }

    /// When the next frame is due.
    pub fn next_due(&self) -> Option<f64> {
        self.next.map(time_of)
    }

    /// Whether the frames from `number` on are all the same.
    fn is_still(&self, number: i32) -> bool {
        self.timeline.is_over(number + LEAD)
            && self.spoken.is_empty()
            && self.handed.is_empty()
            && self.asked.is_empty()
            && self.mouth.is_none()
            && self.glances.is_over(number + LEAD)
    }

    /// One tick (`FaceBlender.tick`, then `LipBlender.tick`): what frame `number` shows, and the request it is sent
    /// for. Each number once, in order.
    fn show(&mut self, number: i32) -> Option<(String, Fap)> {
        while let Some(next) = self.spoken.first_entry()
            && *next.key() <= number + LIPS_AHEAD
        {
            let (of, lips) = next.remove_entry();
            if of > self.last_handed {
                self.last_handed = of;
                self.handed.push_back((of, lips));
            }
        }
        if let Some((request, units)) = self.timeline.read(number + LEAD, time_of(number)) {
            // Java makes an id up between the faces of two requests; here it stays the last one.
            let request = request.unwrap_or_else(|| self.request.clone());
            let face = (number + LEAD, (request, self.units.faps(&units)));
            if self.listening.is_some() {
                self.asked.push_back(face);
            } else {
                self.face = Some(face);
            }
        }
        let mut face = self.face_at(number);
        if let Some((_, units)) = self.glances.read(number + LEAD, time_of(number)) {
            self.eyes = Some(self.units.faps(&units));
        }
        if let Some(eyes) = &self.eyes {
            let (_, face) = face.get_or_insert_with(|| (self.request.clone(), [None; 70]));
            for (face, moved) in face.iter_mut().zip(eyes) {
                if let Some(moved) = moved {
                    *face = Some(face.unwrap_or(0) + moved);
                }
            }
        }
        while self.handed.front().is_some_and(|(of, _)| *of <= number) {
            self.mouth = self.handed.pop_front();
        }
        let old = |(of, _): &(i32, _)| of + LIPS_HELD < number;
        if self.handed.is_empty() && self.mouth.as_ref().is_some_and(old) {
            self.mouth = None;
        }
        match (face, &self.mouth) {
            (Some((_, face)), Some((_, (request, lips)))) => {
                Some((request.clone(), blend(&face, lips)))
            }
            (Some(alone), None) => Some(alone),
            (None, mouth) => mouth.as_ref().map(|(_, alone)| alone.clone()),
        }
    }

    /// The face of frame `number`, without lips. Without a model, the one read last; with one, hers, under that of the
    /// requests that is due. So when she begins to listen, the face of a request stands still for the `LEAD` frames
    /// that it was ahead.
    fn face_at(&mut self, number: i32) -> Option<(String, Fap)> {
        let Some(listening) = &self.listening else {
            return self.face.as_ref().map(|(_, face)| face.clone());
        };
        while self.asked.front().is_some_and(|(of, _)| *of <= number) {
            self.face = self.asked.pop_front();
        }
        let old = |(of, _): &(i32, _)| of + FACE_HELD < number;
        if self.asked.is_empty() && self.face.as_ref().is_some_and(old) {
            self.face = None;
        }
        let shown = match &self.face {
            Some((_, (_, asked))) => blender::blend(listening, asked),
            None => *listening,
        };
        Some((MODEL.to_string(), shown))
    }
}

/// `LipModel.blend`: what either sets, `weight` of it the new one's. A FAP that is not set counts as 0.
fn mix(old: &Fap, new: &Fap, weight: f64) -> Fap {
    let mut mixed = *new;
    for (new, old) in mixed.iter_mut().zip(old) {
        if new.is_some() || old.is_some() {
            let [from, to] = [*old, *new].map(|value| f64::from(value.unwrap_or(0)));
            *new = Some((to * weight + from * (1.0 - weight)) as i32);
        }
    }
    mixed
}

/// The FAPs that show half of the face and half of the lips.
const HALVED: [usize; 16] = [3, 4, 5, 8, 9, 10, 11, 16, 17, 51, 52, 55, 56, 57, 58, 63];
/// Those that show the lips as much as the phoneme counts, FAP 1 in thousandths.
const SHARED: [usize; 12] = [6, 7, 12, 13, 41, 42, 53, 54, 59, 60, 61, 62];

/// The face while she speaks (`LipBlender.blend`): the lips' FAPs mixed into it, FAP 1 left out. A FAP that is not set
/// counts as 0.
pub fn blend(face: &Fap, lips: &Fap) -> Fap {
    let mut blended = *face;
    let value = |of: &Fap, fap: usize| of[fap].unwrap_or(0);
    for fap in HALVED {
        blended[fap] = Some((value(face, fap) + value(lips, fap)) / 2);
    }
    let share = f64::from(value(lips, 1)) / 1000.0;
    for fap in SHARED {
        let (face, lips) = (f64::from(value(face, fap)), f64::from(value(lips, fap)));
        blended[fap] = Some((face * (1.0 - share) + lips * share) as i32);
    }
    blended
}
