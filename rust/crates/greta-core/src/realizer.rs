//! The Behavior Realizer's timing (`Realizer.performSignals`): when a request starts, which audio plays when, and when
//! its last keyframe is, which the `end` feedback waits for. The keyframes of the body and the face have their values
//! too, a speech its phonemes; of the others only the times are Java's.

use std::cmp::Ordering;

use crate::body::data::Intervals;
use crate::face::face_keys;
use crate::face::units::{ActionUnits, FaceLibrary};
use crate::gesture::{
    Gestuary, HandPose, Scheduled, coarticulate, hand_keys, place, rest_keys, schedule,
};
use crate::math::to_radians;
use crate::mode::{Mode, Reaction};
use crate::signals::{Modality, Signal};
use crate::speech::{Phoneme, lasting};
use crate::spine::{
    Angle, Direction, HeadPose, Key, Move, SpineLibrary, TorsoPose, head_keys, torso_keys,
    torso_move,
};

/// What the realizer reads for a character: the poses that its signals name.
#[derive(Debug, Clone, Default)]
pub struct Libraries {
    pub gestuary: Gestuary,
    pub heads: SpineLibrary,
    pub torsos: SpineLibrary,
    /// How far the head turns: how long a head movement takes depends on it.
    pub head_turns: Intervals,
    pub faces: FaceLibrary,
}

/// What a keyframe holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// Nothing, or not ported yet.
    None,
    Head(HeadPose),
    Torso(TorsoPose),
    Hand(HandPose),
    Phonemes(Vec<Phoneme>),
    Face(Box<ActionUnits>),
}

/// One keyframe: Java's class and modality, the signal it comes from, its offset in seconds from the request's
/// start, and how long it lasts when that counts for the end (audio, phonemes).
#[derive(Debug, Clone, PartialEq)]
pub struct Keyframe {
    pub class: &'static str,
    pub modality: &'static str,
    pub signal: String,
    pub offset: f64,
    pub duration: Option<f64>,
    pub part: Part,
}

/// What one request gives.
#[derive(Debug, Clone, PartialEq)]
pub struct Realized {
    /// How the request joins those that still play.
    pub mode: Mode,
    /// The clock when it was realized, seconds.
    pub now: f64,
    /// When the request starts on the core's clock, in seconds: the `start` feedback.
    pub absolute_start: f64,
    /// The latest keyframe time in seconds, kept across requests: the `end` feedback.
    pub last_keyframe: f64,
    /// Each audio, in time order: when it starts, its bytes, and how many samples of it make a second.
    pub audio: Vec<(f64, Vec<u8>, u32)>,
    /// In time order.
    pub keyframes: Vec<Keyframe>,
    /// The names of faces and gazes that the face library does not have, each once: these faces do not move.
    pub unknown: Vec<String>,
}

impl Realized {
    /// From when to when each audio plays, seconds on the core's clock.
    pub fn sounds(&self) -> impl Iterator<Item = (f64, f64)> {
        let audio = self.keyframes.iter().filter(|k| k.class == "AudioKeyFrame");
        audio.map(|keyframe| {
            let start = self.absolute_start + keyframe.offset;
            (start, start + keyframe.duration.unwrap_or(0.0))
        })
    }
}

/// The realizer's state across requests.
#[derive(Debug, Clone)]
pub struct Realizer {
    last_keyframe: f64,
    libraries: Libraries,
    body: BodyState,
}

/// What a request leaves to the next one.
#[derive(Debug, Clone)]
struct BodyState {
    /// Where the last torso stayed: where the next one starts from.
    torso_rest: TorsoPose,
    /// How long after a gaze starts the head follows, seconds (`GazeKeyframeGenerator.headLatency`).
    head_latency: f64,
}

impl Realizer {
    /// Java sets the last keyframe time to the clock when the realizer is made (`Realizer.java:86`).
    pub fn new(now: f64, libraries: Libraries) -> Realizer {
        Realizer {
            last_keyframe: now,
            libraries,
            body: BodyState {
                torso_rest: TorsoPose::default(),
                head_latency: 0.05,
            },
        }
    }

    /// [`Realizer::compose`] in blend mode.
    pub fn realize(
        &mut self,
        signals: &[Signal],
        neck_yaw: f64,
        now: f64,
    ) -> Result<Realized, String> {
        self.compose(signals, Mode::Blend, neck_yaw, now)
    }

    /// Realizes `signals` at `now` (`Realizer.java:184-218`): the keyframes sorted by offset; the request starts at
    /// `now`, or for `append` at the last keyframe time if that is later, and later by the first offset if it is
    /// negative; the last keyframe time is raised to each keyframe's time and to the end of each audio and phoneme
    /// sequence, after those of the requests before are forgotten, except in blend mode or without a keyframe.
    /// `neck_yaw` is how far the neck is turned at `now`, in radians, negative to the right.
    pub fn compose(
        &mut self,
        signals: &[Signal],
        mode: Mode,
        neck_yaw: f64,
        now: f64,
    ) -> Result<Realized, String> {
        let mut body = self.body.clone();
        let keyframes = keyframes(signals, &self.libraries, neck_yaw, &mut body)?;
        // Without a torso of its own, a `replace` brings it upright.
        if matches!(mode, Mode::Replace(_)) && !keyframes.iter().any(|k| k.modality == "torso") {
            body.torso_rest = TorsoPose::default();
        }
        self.body = body;
        Ok(self.placed(keyframes, signals, mode, now))
    }

    /// What a cancel plays at `now`, in place of everything else: the rest pose.
    pub fn rest(&mut self, now: f64) -> Realized {
        self.body.torso_rest = TorsoPose::default();
        let keys = rest_keys(&self.libraries.gestuary);
        let keyframes = posed(keys, "GestureKeyframe", "gesture", Part::Hand).collect();
        self.placed(keyframes, &[], Mode::Replace(Reaction::None), now)
    }

    /// The keyframes of a request in time order, and when it starts and ends.
    fn placed(
        &mut self,
        mut keyframes: Vec<Keyframe>,
        signals: &[Signal],
        mode: Mode,
        now: f64,
    ) -> Realized {
        // Java's comparator, `(int) Math.signum(a - b)`, in a stable sort.
        keyframes.sort_by(|a, b| a.offset.partial_cmp(&b.offset).unwrap_or(Ordering::Equal));
        let first = keyframes.first().map_or(0.0, |k| k.offset);
        let from = match mode {
            Mode::Append => f64::max(self.last_keyframe, now),
            Mode::Blend | Mode::Replace(_) => now,
        };
        let absolute_start = from - if first < 0.0 { first } else { 0.0 };
        if mode != Mode::Blend && !keyframes.is_empty() {
            self.last_keyframe = 0.0;
        }
        let mut audio = Vec::new();
        for keyframe in &keyframes {
            let at = keyframe.offset + absolute_start;
            if self.last_keyframe < at {
                self.last_keyframe = at;
            }
            if let Some(duration) = keyframe.duration
                && self.last_keyframe < at + duration
            {
                self.last_keyframe = at + duration;
            }
            if keyframe.class == "AudioKeyFrame"
                && let Some(spoken) = signals
                    .iter()
                    .find(|s| s.id == keyframe.signal)
                    .and_then(|s| s.audio.as_ref())
            {
                audio.push((at, spoken.wav.clone(), spoken.rate));
            }
        }
        let mut unknown: Vec<String> = Vec::new();
        for signal in signals {
            if matches!(signal.modality, Modality::Face | Modality::Gaze)
                && self.libraries.faces.get(&signal.lexeme).is_none()
                && !unknown.contains(&signal.lexeme)
            {
                unknown.push(signal.lexeme.clone());
            }
        }
        Realized {
            mode,
            now,
            absolute_start,
            last_keyframe: self.last_keyframe,
            audio,
            keyframes,
            unknown,
        }
    }
}

/// The keyframes of `signals`, modality by modality in the order of Java's generators (`Realizer.java:87-97`), which
/// the sort by offset keeps for those at the same time.
fn keyframes(
    signals: &[Signal],
    libraries: &Libraries,
    neck_yaw: f64,
    state: &mut BodyState,
) -> Result<Vec<Keyframe>, String> {
    let mut speeches = Vec::new();
    let mut laughs = Vec::new();
    let mut torsos = Vec::new();
    let mut heads: Vec<&Signal> = Vec::new();
    let mut gazes: Vec<Gaze> = Vec::new();
    let mut gestures: Vec<(&Signal, Scheduled)> = Vec::new();
    for signal in signals {
        match signal.modality {
            Modality::Speech => speech(signal, &mut speeches),
            Modality::Laugh => laugh(signal, &mut laughs),
            // Its keys and those of the eyes come last.
            Modality::Face => {}
            Modality::Head => heads.push(signal),
            Modality::Torso => torsos.extend(torso_move(signal, &libraries.torsos)?),
            Modality::Gaze => {
                // For good: Java's field stays 0 (a known bug of Java's).
                if neck_yaw < 0.0 {
                    state.head_latency = 0.0;
                }
                gazes.push(gaze(signal, state.head_latency)?);
            }
            Modality::Gesture => {
                let scheduled = schedule(signal, &libraries.gestuary)?;
                gestures.extend(scheduled.map(|scheduled| (signal, scheduled)));
            }
            other => {
                return Err(format!(
                    "realizer: {} signals are not ported yet",
                    other.name()
                ));
            }
        }
    }
    // The gazes give their moves to the generators of the head and the torso, after the planner's own. Java takes them
    // by their end, which changes nothing: each leaves both at rest.
    let mut shifts = Vec::new();
    for gaze in &gazes {
        shifts.extend(gaze.heads.clone());
        torsos.extend(gaze.torsos.clone());
    }
    let mut keyframes = hands(gestures, &libraries.gestuary)?;
    keyframes.append(&mut speeches);
    let heads = head_keys(&heads, shifts, &libraries.heads, &libraries.head_turns)?;
    keyframes.extend(posed(heads, "HeadKeyframe", "head", Part::Head));
    keyframes.append(&mut laughs);
    let torsos = torso_keys(torsos, &mut state.torso_rest);
    keyframes.extend(posed(torsos, "TorsoKeyframe", "torso", Part::Torso));
    for (offset, units) in face_keys(signals, &libraries.faces) {
        keyframes.push(Keyframe {
            class: "AUKeyFrame",
            modality: "face",
            signal: String::new(),
            offset,
            duration: None,
            part: Part::Face(Box::new(units)),
        });
    }
    Ok(keyframes)
}

fn posed<P>(
    keys: Vec<Key<P>>,
    class: &'static str,
    modality: &'static str,
    part: fn(P) -> Part,
) -> impl Iterator<Item = Keyframe> {
    keys.into_iter().map(move |key| Keyframe {
        class,
        modality,
        signal: key.signal,
        offset: key.offset,
        duration: None,
        part: part(key.pose),
    })
}

/// `GestureKeyframeGenerator.generateKeyframes` for gestures with a gestuary entry.
fn hands(
    mut gestures: Vec<(&Signal, Scheduled)>,
    gestuary: &Gestuary,
) -> Result<Vec<Keyframe>, String> {
    gestures.sort_by(|a, b| a.1.start.total_cmp(&b.1.start));
    let mut gestures = place(gestures, gestuary);
    coarticulate(&mut gestures)?;
    let keys = gestures.iter().flat_map(hand_keys).collect();
    Ok(posed(keys, "GestureKeyframe", "gesture", Part::Hand).collect())
}

/// `GazeKeyframeGenerator.HEAD_ANGULAR_SPEED`, rad/s; a gaze without speed moves the head 5 times faster.
const HEAD_ANGULAR_SPEED: f64 = 0.872665;
/// `ShouldersAngles.shoulderLatency`: `(0.25 · eye angle in degrees + 47.5) / 1000`, with the eyes at 0.
const SHOULDER_LATENCY: f64 = 47.5 / 1000.0;

/// What a gaze makes the body do.
struct Gaze {
    heads: [Move<HeadPose>; 2],
    torsos: [Move<TorsoPose>; 2],
}

/// `GazeKeyframeGenerator.generateHeadTorsoEyeKeyframes` for the only gaze the planner makes here: no target,
/// direction FRONT, offset angle 0, not a shift, of type GAZE (`:214-822`). In the scene of the test configuration
/// (the agent at the origin, the default gaze target `(0, 1.55)` straight ahead of its head), Java finds a yaw of
/// exactly 90° (`atan2(dz, 0)`), so it moves eyes, head and torso, with shoulder angles 0: the shoulders take no time
/// and start `SHOULDER_LATENCY` later; the head takes `(90° · HEAD_YAW_LIMIT) / (5 · HEAD_ANGULAR_SPEED)`, with
/// `HEAD_YAW_LIMIT` the 90° of `HeadIntervals.xml` (`VerticalTorsion` max). Head and torso go to the target, then back
/// to rest (`offsetAngle < 20`); the eyes are in `face_keys`. A gaze with a target needs the scene's
/// geometry: refused.
fn gaze(signal: &Signal, head_latency: f64) -> Result<Gaze, String> {
    if signal.target.as_deref().is_some_and(|t| !t.is_empty()) {
        return Err(format!(
            "realizer: gaze {} has a target; its geometry is not ported",
            signal.id
        ));
    }
    let start = signal.start_value();
    let end = end_value(signal);
    if end == 0.0 {
        return Err(format!(
            "realizer: gaze {} ends at 0, a case not ported",
            signal.id
        ));
    }
    // `GazeSignal.schedule`: ready and relax at the thirds.
    let third = (end - start) / 3.0;
    let ready = start + third;
    let relax = ready + third;

    // Torso (`:528-705`): to the target from `start + 0.1`, held until a second after; back to rest from `relax`. Java
    // gives the torsion no direction, which turns it to the right (a known bug of Java's).
    let shoulder_at_target = (start + SHOULDER_LATENCY).min(ready);
    let shoulder_back = relax.min(end);
    let torso = |id: &str, from: f64, end, turn| Move {
        signal: id.to_string(),
        start: from + SHOULDER_LATENCY,
        end,
        to: TorsoPose {
            vertical: Angle {
                direction: None,
                value: turn,
            },
            ..TorsoPose::default()
        },
    };

    // Head (`:720-816`): half of the yaw, in radians where the library's ratios are meant (a known bug of Java's).
    let head_move = (to_radians(90.0) * to_radians(90.0)).abs() / (HEAD_ANGULAR_SPEED * 5.0);
    let head_at_target = (start + head_latency + head_move).min(ready);
    let head_back = (relax + head_move).min(end);
    let head = |start, end, vertical| Move {
        signal: "gazegenerator".to_string(),
        start,
        end,
        to: HeadPose {
            vertical,
            ..HeadPose::default()
        },
    };
    let left = Angle {
        direction: Some(Direction::Leftward),
        value: to_radians(90.0 / 2.0),
    };
    Ok(Gaze {
        heads: [
            head(start + head_latency, head_at_target, left),
            head(relax, head_back, Angle::default()),
        ],
        torsos: [
            torso(
                "gazegenerator",
                start + 0.1,
                shoulder_at_target + 1.0,
                to_radians(90.0) / 4.0,
            ),
            torso("restgenerator", relax, shoulder_back + end - 0.2, 0.0),
        ],
    })
}

/// A signal's end after the realizer's temporizer: an end without value, or ≤ 0, is the start
/// (`Temporizer.java:143-148`).
pub(crate) fn end_value(signal: &Signal) -> f64 {
    signal
        .end
        .filter(|&end| end > 0.0 && end.is_finite())
        .unwrap_or(signal.start_value())
}

fn keyframe(class: &'static str, modality: &'static str, signal: &Signal, offset: f64) -> Keyframe {
    Keyframe {
        class,
        modality,
        signal: signal.id.clone(),
        offset,
        duration: None,
        part: Part::None,
    }
}

/// `SpeechKeyframeGenerator`: at the speech's start, its keyframe, then its phonemes if it has any, then its audio
/// if it lasts at least a millisecond. A speech whose TTS failed has neither.
fn speech(signal: &Signal, out: &mut Vec<Keyframe>) {
    let start = signal.start_value();
    out.push(keyframe("SpeechKeyframe", "speech", signal, start));
    if let Some(spoken) = &signal.audio {
        out.push(Keyframe {
            duration: Some(lasting(&spoken.phonemes)),
            part: Part::Phonemes(spoken.phonemes.clone()),
            ..keyframe("PhonemSequence", "speech", signal, start)
        });
        if spoken.duration > 0.0 {
            out.push(Keyframe {
                duration: Some(spoken.duration),
                ..keyframe("AudioKeyFrame", "speech", signal, start)
            });
        }
    }
}

/// `LaughKeyframeGenerator`: at the laugh's start, its phonemes (whose duration Java does not count) and an audio
/// keyframe without audio (duration 0): a laugh ends where it starts.
fn laugh(signal: &Signal, out: &mut Vec<Keyframe>) {
    let start = signal.start_value();
    out.push(keyframe("LaughPhonemSequence", "laugh", signal, start));
    out.push(Keyframe {
        duration: Some(0.0),
        ..keyframe("AudioKeyFrame", "speech", signal, start)
    });
}
