//! Gestures: the gestuary's poses (`Gestuary.java`), the movement times of `FittsLaw.java` and the scheduling of
//! `GestureSignal.schedule`.

use std::collections::HashMap;
use std::path::Path;

use roxmltree::{Document, Node};

use crate::fml::{elements, named, same_ignoring_case};
use crate::math::{Quat, Vec3};
use crate::signals::{Expressive, Modality, Signal};
use crate::spine::Key;
use crate::xml::{number, read};

/// A hand position (`UniformPosition`; a `SymbolicPosition` is one whose values come from its symbols).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Fixed coordinates are not scaled by the spatial extent.
    pub fixed: [bool; 3],
}

impl Position {
    /// `UniformPosition.applySpacial`.
    fn apply_spatial(&mut self, spc: f64) {
        if !self.fixed[0] {
            self.x *= (spc * if spc > 0.0 { 1.3 } else { 0.7 }) + 1.0;
        }
        if !self.fixed[1] {
            self.y *= (spc * if spc > 0.0 { 0.6 } else { 0.25 }) + 1.0;
        }
        if !self.fixed[2] {
            self.z *= (spc * 0.25) + 1.0;
        }
    }

    fn point(&self) -> Vec3 {
        Vec3 {
            x: self.x,
            y: self.y,
            z: self.z,
        }
    }
}

/// One hand of a pose, with what the pose says of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Hand {
    pub shape: Option<String>,
    pub position: Option<Position>,
    pub wrist: Option<Quat>,
    /// The wrist's orientation is the world's, not the forearm's.
    pub global: bool,
    /// How far the elbow is from the body.
    pub openness: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pose {
    pub left: Option<Hand>,
    pub right: Option<Hand>,
}

impl Pose {
    fn hand(&self, left: bool) -> Option<&Hand> {
        if left { &self.left } else { &self.right }.as_ref()
    }
}

/// One gesture of the gestuary.
#[derive(Debug, Clone, PartialEq)]
pub struct Gesture {
    pub id: String,
    pub category: String,
    pub phases: Vec<Pose>,
}

/// The character's gestuary over the default one, by `category=id` (`Gestuary`, a `ParameterSet`).
#[derive(Debug, Clone, Default)]
pub struct Gestuary {
    current: Option<HashMap<String, Gesture>>,
    default: HashMap<String, Gesture>,
}

impl Gestuary {
    /// Reads `current` (the character's `GESTUARY`) over `default` (`default.ini`'s); the same path is read once.
    pub fn load(current: &Path, default: &Path) -> Result<Gestuary, String> {
        let same = same_ignoring_case(&current.to_string_lossy(), &default.to_string_lossy());
        Ok(Gestuary {
            current: if same {
                None
            } else {
                Some(read_gestuary(current)?)
            },
            default: read_gestuary(default)?,
        })
    }

    /// `Gestuary.getSignal(reference)`: `category=id`, case ignored, the character's file first.
    pub fn get(&self, reference: &str) -> Option<&Gesture> {
        let key = reference.to_uppercase();
        self.current
            .as_ref()
            .and_then(|g| g.get(&key))
            .or_else(|| self.default.get(&key))
    }
}

/// `Gestuary.load`: gestures by `category=id` upper-cased, a later one replacing an earlier one.
fn read_gestuary(path: &Path) -> Result<HashMap<String, Gesture>, String> {
    let text = read(path)?;
    let document = Document::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut gestures = HashMap::new();
    for node in elements(document.root_element()).filter(|n| named(*n, "gesture")) {
        let gesture = read_gesture(node).map_err(|e| format!("{}: {e}", path.display()))?;
        gestures.insert(
            format!("{}={}", gesture.category, gesture.id).to_uppercase(),
            gesture,
        );
    }
    Ok(gestures)
}

fn read_gesture(node: Node) -> Result<Gesture, String> {
    let id = node.attribute("id").unwrap_or("").to_string();
    let mut phases = Vec::new();
    for phase in elements(node).filter(|n| named(*n, "phase")) {
        let mut pose = Pose::default();
        for hand in elements(phase).filter(|n| named(*n, "hand")) {
            let side = hand.attribute("side").unwrap_or("").to_uppercase();
            let read = read_hand(hand).map_err(|e| format!("gesture {id}: {e}"))?;
            match side.as_str() {
                "LEFT" => pose.left = Some(read),
                "RIGHT" => pose.right = Some(read),
                other => return Err(format!("gesture {id}: hand side {other:?}")),
            }
        }
        phases.push(pose);
    }
    Ok(Gesture {
        id,
        category: node.attribute("category").unwrap_or("").to_string(),
        phases,
    })
}

/// Java's `Boolean.parseBoolean`.
fn boolean(node: Node, name: &str) -> bool {
    node.attribute(name)
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

fn read_hand(node: Node) -> Result<Hand, String> {
    let mut hand = Hand {
        shape: None,
        position: None,
        wrist: None,
        global: false,
        openness: number(node, "openness")?.unwrap_or(0.0),
    };
    for element in elements(node) {
        let name = element.tag_name().name();
        if same_ignoring_case(name, "trajectory") || same_ignoring_case(name, "touchPosition") {
            return Err(format!(
                "<{name}> is not supported (none in the test gestuaries)"
            ));
        }
        let symbolic = same_ignoring_case(name, "symbolicPosition");
        if symbolic || same_ignoring_case(name, "uniformPosition") {
            // `new UniformPosition()` / `new SymbolicPosition()`: (0.5, 0.5, 0.5) until set.
            let mut position = Position {
                x: 0.5,
                y: 0.5,
                z: 0.5,
                fixed: [false; 3],
            };
            for (axis, child_name) in ["horizontalLocation", "verticalLocation", "frontalLocation"]
                .iter()
                .enumerate()
            {
                for child in elements(element).filter(|c| named(*c, child_name)) {
                    let value = if symbolic {
                        symbol(axis, child.attribute("value").unwrap_or(""))
                    } else {
                        Some(
                            number(child, "value")?
                                .ok_or_else(|| format!("{child_name} without value"))?,
                        )
                    };
                    if let Some(value) = value {
                        match axis {
                            0 => position.x = value,
                            1 => position.y = value,
                            _ => position.z = value,
                        }
                    }
                    position.fixed[axis] = boolean(child, "fixed");
                }
            }
            hand.position = Some(position);
        } else if same_ignoring_case(name, "handShape") {
            hand.shape = Some(element.attribute("value").unwrap_or("").to_string());
        } else if same_ignoring_case(name, "wristOrientation") {
            // `getWristOrientationValue`: each component through a float.
            let get = |axis| -> Result<f64, String> {
                let value = number(element, axis)?
                    .ok_or_else(|| format!("wristOrientation without {axis}"))?;
                Ok(f64::from(value as f32))
            };
            hand.wrist = Some(Quat {
                x: get("x")?,
                y: get("y")?,
                z: get("z")?,
                w: get("w")?,
            });
            hand.global = boolean(element, "global");
        }
    }
    Ok(hand)
}

/// `SymbolicPosition`'s tables; an unknown symbol leaves the default.
fn symbol(axis: usize, value: &str) -> Option<f64> {
    let table: &[(&str, f64)] = match axis {
        0 => &[
            ("XEP", 0.8),
            ("XP", 0.5),
            ("XC", 0.25),
            ("XCC", 0.0),
            ("XOppC", -0.25),
        ],
        1 => &[
            ("YUpperEP", 1.2),
            ("YUpperP", 0.9),
            ("YUpperC", 0.6),
            ("YCC", 0.25),
            ("YLowerC", 0.0),
            ("YLowerP", -0.3),
            ("YLowerEP", -0.5),
        ],
        _ => &[("ZNear", 0.4), ("ZMiddle", 0.65), ("ZFar", 0.95)],
    };
    table
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, v)| *v)
}

/// `GestureSignal.defaultRestPose`'s hand: at `(0.25, −0.5, 0)`, fixed, shape `relax`, identity orientation.
fn rest_hand() -> Hand {
    Hand {
        shape: Some("relax".to_string()),
        position: Some(Position {
            x: 0.25,
            y: -0.5,
            z: 0.0,
            fixed: [true; 3],
        }),
        wrist: Some(Quat::IDENTITY),
        global: false,
        openness: 0.0,
    }
}

/// `GestureSignal.defaultRestPose`.
fn default_rest_pose() -> Pose {
    Pose {
        left: Some(rest_hand()),
        right: Some(rest_hand()),
    }
}

/// Java's `Math.max`: NaN when either is.
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `FittsLaw.getMovementTime`: from `a` to `b`, the largest of the finger, wrist and wrist-orientation distances (at
/// least 0.1), through Fitts' law with a slope from TMP and PWR.
fn movement_time(a: Option<&Hand>, b: Option<&Hand>, tmp: f64, pwr: f64) -> f64 {
    let mut distance = 0.1;
    if let (Some(a), Some(b)) = (a, b) {
        let finger = if a.shape.is_some() && a.shape == b.shape {
            0.0
        } else {
            0.2
        };
        let wrist = match (a.position, b.position) {
            (Some(p), Some(q)) => (q.point() - p.point()).length(),
            _ => 0.1,
        };
        let orientation = match (a.wrist, b.wrist) {
            (Some(p), Some(q)) => {
                let back = Quat {
                    x: -p.x,
                    y: -p.y,
                    z: -p.z,
                    w: p.w,
                };
                (back * q).normalized().angle() * (std::f64::consts::PI / 4.0)
            }
            _ => 0.0,
        };
        distance = java_max(java_max(java_max(finger, wrist), orientation), 0.1);
    }
    let slope = (0.2 + (1.6 * (1.0 - tmp))) * (1.0 - 0.3 * pwr) * 0.3;
    0.09 + slope * ((distance / 1.0).ln_1p() / 2f64.ln())
}

/// `Functions.changeInterval`.
fn change_interval(x: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    if a == b {
        c
    } else {
        (x - a) / (b - a) * (d - c) + c
    }
}

/// The TMP of a preparation or a retraction: half the signal's, in `[0, 1]` terms.
fn half_tmp(tmp: f64) -> f64 {
    change_interval(
        change_interval(tmp, 0.0, 1.0, -1.0, 1.0) * 0.5,
        -1.0,
        1.0,
        0.0,
        1.0,
    )
}

/// `GestureSignal.propagateHand`.
fn propagate_hand(prev: &Hand, next: &mut Hand) {
    if next.shape.is_none() {
        next.shape = prev.shape.clone();
    }
    if next.position.is_none() && prev.position.is_some() {
        next.position = prev.position;
    }
    if next.wrist.is_none() && prev.wrist.is_some() {
        next.wrist = prev.wrist;
        next.global = prev.global;
    }
}

/// `GestureSignal.propagatePose`.
fn propagate_pose(prev: &Pose, next: &mut Pose) {
    for (from, to) in [(&prev.left, &mut next.left), (&prev.right, &mut next.right)] {
        if let Some(from) = from {
            match to {
                None => *to = Some(from.clone()),
                Some(to) => propagate_hand(from, to),
            }
        }
    }
}

/// One hand in a keyframe.
#[derive(Debug, Clone, PartialEq)]
pub struct HandPose {
    pub left: bool,
    pub shape: String,
    pub position: Vec3,
    pub wrist: Quat,
    /// The wrist's orientation is the world's, not the forearm's.
    pub global: bool,
    pub openness: f64,
    /// The keyframes of a request with the same number share one Java `Hand`: moving one moves them all.
    pub object: usize,
    /// The last pose of a stroke.
    pub stroke_end: bool,
    pub fld: f64,
    pub pwr: f64,
}

/// When a gesture takes its poses, seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheduled {
    pub start: f64,
    pub ready: f64,
    pub stroke_start: f64,
    pub stroke_end: f64,
    pub relax: f64,
    pub end: f64,
    /// Each pose of the stroke, `(seconds after stroke_start, pose)`; a hand is missing until a pose has it.
    pub poses: Vec<(f64, Pose)>,
}

/// How long a movement of both hands takes when each needs what `time` says.
fn both(time: impl Fn(bool) -> f64) -> f64 {
    let (left, right) = (time(true), time(false));
    if left < right { right } else { left }
}

/// `GestureSignal.getPreparationDuration`: from the first phase that uses each hand, from `from`.
fn preparation(phases: &[(f64, Pose)], from: &[Hand; 2], e: &Expressive) -> f64 {
    both(|left| {
        let used = phases.iter().find_map(|(_, pose)| pose.hand(left));
        used.map_or(0.0, |hand| {
            let from = &from[usize::from(!left)];
            movement_time(Some(hand), Some(from), half_tmp(e.tmp), e.pwr * 0.6)
        })
    })
}

/// `GestureSignal.getRetractionDuration`: from the last phase but the first that uses each hand, else from `from`, to
/// `to`.
fn retraction(phases: &[(f64, Pose)], from: &[Hand; 2], to: &Pose, e: &Expressive) -> f64 {
    both(|left| {
        let later = phases.iter().skip(1).rev();
        let used = later.into_iter().find_map(|(_, pose)| pose.hand(left));
        let last = used.unwrap_or(&from[usize::from(!left)]);
        movement_time(Some(last), to.hand(left), half_tmp(e.tmp), e.pwr * 0.6)
    })
}

/// The poses of a gesture and how long each of its movements needs, seconds.
struct Needed {
    /// Each pose, after when the stroke takes it, from its start.
    phases: Vec<(f64, Pose)>,
    stroke: f64,
    preparation: f64,
    retraction: f64,
}

/// The start of `GestureSignal.schedule` (`:346-361`): poses propagated and scaled by SPC; stroke, preparation and
/// retraction durations by `FittsLaw`. The hands come from the default rest pose, which is still the gesture's own when
/// the temporizer schedules it, and go back to `back`.
fn needed(signal: &Signal, gesture: &Gesture, back: &Pose) -> Needed {
    let mut phases: Vec<Pose> = gesture.phases.clone();
    for i in 1..phases.len() {
        let (before, after) = phases.split_at_mut(i);
        propagate_pose(&before[i - 1], &mut after[0]);
    }
    let e = &signal.expressive;
    for pose in &mut phases {
        for hand in [&mut pose.left, &mut pose.right].into_iter().flatten() {
            if let Some(position) = &mut hand.position {
                position.apply_spatial(e.spc);
            }
        }
    }
    // `getStrokeDuration`: between consecutive phases, the slower hand.
    let mut stroke = 0.0;
    let mut times = vec![0.0; phases.len()];
    for i in 1..phases.len() {
        let time = |left| {
            let (from, to) = (phases[i - 1].hand(left), phases[i].hand(left));
            movement_time(from, to, e.tmp, e.pwr)
        };
        stroke += java_max(time(false), time(true));
        times[i] = stroke;
    }
    let phases: Vec<(f64, Pose)> = times.into_iter().zip(phases).collect();
    let rest = [rest_hand(), rest_hand()];
    Needed {
        stroke,
        preparation: preparation(&phases, &rest, e),
        retraction: retraction(&phases, &rest, back, e),
        phases,
    }
}

/// A gesture as the realizer's temporizer leaves it; `None` without an entry in the gestuary, when
/// `GestureKeyframeGenerator` leaves it out. `GestureSignal.schedule` for the case the planner makes, ready and relax
/// given (`:571-668`): the stroke shortened to fit between ready and relax, the rest a hold; start = ready −
/// preparation, end = start + the phases; a start ≤ 0 becomes 0, the others staying (`Temporizer.java:143-148`).
pub fn schedule(signal: &Signal, gestuary: &Gestuary) -> Result<Option<Scheduled>, String> {
    let (Some(ready), Some(relax), None, None) =
        (signal.ready, signal.relax, signal.start, signal.end)
    else {
        return Err(format!(
            "realizer: gesture {} is not timed by ready and relax, not ported",
            signal.id
        ));
    };
    let Some(gesture) = gestuary.get(&signal.lexeme) else {
        return Ok(None);
    };
    if same_ignoring_case(&gesture.category, "rest") {
        return Err(format!(
            "realizer: rest gesture {} changes the rest pose, not ported",
            signal.id
        ));
    }
    let Needed {
        mut phases,
        stroke: stroke_needed,
        preparation: prep,
        retraction: retr,
    } = needed(signal, gesture, &default_rest_pose());

    let hold1_to_hold2 = relax - ready;
    let strk = if hold1_to_hold2 < stroke_needed {
        hold1_to_hold2
    } else {
        stroke_needed
    };
    if strk < stroke_needed {
        let scale = strk / stroke_needed;
        for (time, _) in &mut phases {
            *time *= scale;
        }
    }
    let hold1 = (hold1_to_hold2 - strk) * 0.0;
    let hold2 = hold1_to_hold2 - strk - hold1;
    let start = ready + -prep;
    let stroke_start = start + (prep + hold1);
    let stroke_end = start + ((prep + hold1) + strk);
    let end = start + ((((prep + hold1) + strk) + hold2) + retr);
    let start = if start.is_finite() && start > 0.0 {
        start
    } else {
        0.0
    };
    let end = if end.is_finite() && end > 0.0 {
        end
    } else {
        start
    };
    Ok(Some(Scheduled {
        start,
        ready,
        stroke_start,
        stroke_end,
        relax,
        end,
        poses: phases,
    }))
}

/// The keyframes of the gesture that a cancel plays, `rest=along` given only its start, 0
/// (`CancelableFMLReceiver.java:161-170`); none without that gesture. `GestureSignal.schedule` for that case
/// (`:364-371`, `:559-565`): preparation, stroke and retraction as long as they need, without a hold. It ends in its own
/// last pose, the new rest pose (`SignalFiller.java:85-87`), with hands of their own.
pub(crate) fn rest_keys(gestuary: &Gestuary) -> Vec<Key<HandPose>> {
    let signal = Signal {
        id: "cancelRestPose".to_string(),
        modality: Modality::Gesture,
        lexeme: "rest=along".to_string(),
        start: Some(0.0),
        ready: None,
        relax: None,
        end: None,
        expressive: Expressive::intensity(1.0),
        target: None,
        audio: None,
    };
    let Some(gesture) = gestuary.get(&signal.lexeme) else {
        return Vec::new();
    };
    let Some(last) = gesture.phases.last() else {
        return Vec::new();
    };
    let needed = needed(&signal, gesture, last);
    let ready = needed.preparation;
    let stroke_end = ready + needed.stroke;
    let times = Scheduled {
        start: 0.0,
        ready,
        stroke_start: ready,
        stroke_end,
        relax: stroke_end,
        end: stroke_end + needed.retraction,
        poses: needed.phases,
    };
    let end = times.end;
    let [gesture] = &place(vec![(&signal, times)], gestuary)[..] else {
        unreachable!("one gesture gives one");
    };
    let mut keys = hand_keys(gesture);
    for key in keys.iter_mut().filter(|key| key.offset == end) {
        key.pose.object += gesture.object + 2 * gesture.times.poses.len();
    }
    keys
}

/// The pose between the gestures: `rest=along`, which only a `rest` gesture would change
/// (`GestureKeyframeGenerator.createFirstestPose`).
fn rest_pose(gestuary: &Gestuary) -> Pose {
    let along = gestuary.get("rest=along").and_then(|g| g.phases.last());
    let mut rest = along.cloned().unwrap_or_default();
    propagate_pose(&default_rest_pose(), &mut rest);
    rest
}

/// A hand, and its number: two with the same one are one Java `Hand`.
type Numbered = (Hand, usize);

/// A gesture, the hands it comes from and those it goes to, left then right.
#[derive(Debug, Clone)]
pub(crate) struct Placed<'a> {
    signal: &'a Signal,
    times: Scheduled,
    from: [Numbered; 2],
    to: [Numbered; 2],
    /// The number of the left hand of its first pose; the others follow.
    object: usize,
}

/// The gestures of a request, each from the rest pose, whose hands are the objects 0 and 1, and back to it
/// (`GestureKeyframeGenerator.generateKeyframes`, II).
pub(crate) fn place<'a>(
    gestures: Vec<(&'a Signal, Scheduled)>,
    gestuary: &Gestuary,
) -> Vec<Placed<'a>> {
    let rest = rest_pose(gestuary);
    let rest = [true, false].map(|left| {
        let hand = rest.hand(left).cloned().unwrap_or_else(rest_hand);
        (hand, usize::from(!left))
    });
    let mut next = 2;
    let placed = gestures.into_iter().map(|(signal, times)| {
        let object = next;
        next += 2 * times.poses.len();
        Placed {
            signal,
            times,
            from: rest.clone(),
            to: rest.clone(),
            object,
        }
    });
    placed.collect()
}

impl Placed<'_> {
    /// Its poses with both hands, one that a pose does not use staying where it was (`GestureSignal.propagatePoses`).
    fn poses(&self) -> Vec<(f64, [Numbered; 2])> {
        let mut poses = Vec::new();
        let mut before = self.from.clone().map(|(hand, _)| hand);
        for (i, (after, pose)) in self.times.poses.iter().enumerate() {
            before = [true, false].map(|left| {
                let last = &before[usize::from(!left)];
                let mut hand = pose.hand(left).unwrap_or(last).clone();
                propagate_hand(last, &mut hand);
                hand
            });
            let object = self.object + 2 * i;
            let [left, right] = before.clone();
            poses.push((*after, [(left, object), (right, object + 1)]));
        }
        poses
    }

    fn preparation(&self) -> f64 {
        let from = self.from.clone().map(|(hand, _)| hand);
        preparation(&self.times.poses, &from, &self.signal.expressive)
    }

    /// Once `poses` says where its hands are.
    fn retraction(&self) -> f64 {
        let from = self.from.clone().map(|(hand, _)| hand);
        let [left, right] = self.to.clone().map(|(hand, _)| Some(hand));
        let poses = self.poses().into_iter().map(|(after, [left, right])| {
            let pose = Pose {
                left: Some(left.0),
                right: Some(right.0),
            };
            (after, pose)
        });
        let poses: Vec<(f64, Pose)> = poses.collect();
        retraction(
            &poses,
            &from,
            &Pose { left, right },
            &self.signal.expressive,
        )
    }
}

/// `GestureKeyframeGenerator.timeDistanceThreshold`, seconds.
const NEAR: f64 = 0.5;

/// Joins the gestures that begin less than 0.5 s after another one ends (`GestureKeyframeGenerator.generateKeyframes`,
/// IV): the first goes to the second's place without a rest, but with the hands that the second does not use; when there
/// is no time for that, the holds of both are cut, and then the movement between them. A gesture whose stroke begins
/// before the end of the other's is left out. They come out in the order of their strokes.
pub(crate) fn coarticulate(gestures: &mut Vec<Placed>) -> Result<(), String> {
    gestures.sort_by(|a, b| a.times.stroke_start.total_cmp(&b.times.stroke_start));
    let mut i = 0;
    while i < gestures.len() {
        let mut j = i + 1;
        while j < gestures.len() {
            let (before, after) = gestures.split_at_mut(j);
            let (first, second) = (&mut before[i], &mut after[0]);
            if second.times.start >= first.times.end + NEAR {
                break;
            }
            if second.times.stroke_start < first.times.stroke_end {
                gestures.remove(j);
                continue;
            }
            j += 1;

            let poses = first.poses();
            let (Some((_, hold)), Some((_, next))) = (poses.last(), second.times.poses.first())
            else {
                return Err(format!(
                    "realizer: gestures {} and {} are too near for one without a pose",
                    first.signal.id, second.signal.id
                ));
            };
            let next = next.clone();
            let rest = second.from.clone();
            let meeting = [true, false].map(|left| {
                let used = next.hand(left).is_some();
                let hands = if used { hold } else { &rest };
                hands[usize::from(!left)].clone()
            });
            first.to = meeting.clone();
            second.from = meeting;
            let (retraction, preparation) = (first.retraction(), second.preparation());
            first.times.end = first.times.relax + retraction;
            second.times.start = second.times.ready - preparation;
            if second.times.start >= first.times.end {
                continue;
            }
            let movement = java_max(retraction, preparation);
            let (first, second_times) = (first, &mut second.times);
            second_times.ready = second_times.stroke_start.min(first.times.relax + movement);
            first.times.relax = first.times.stroke_end.max(second_times.ready - movement);
            first.times.end = first.times.relax;
            second_times.start = second_times.ready;
            // Java also changes where the first one goes, which no longer shows: it ends as it relaxes.
            // Its own first pose, what that leaves open taken from the default pose, not from where the hands were.
            let object = second.object;
            second.from = [true, false].map(|left| {
                let side = usize::from(!left);
                next.hand(left).map_or(rest[side].clone(), |hand| {
                    let mut hand = hand.clone();
                    propagate_hand(&rest_hand(), &mut hand);
                    (hand, object + side)
                })
            });
        }
        i += 1;
    }
    Ok(())
}

/// `ExpressiveGestureModifier.generateKeyframesForOneGesture`: both hands, from where they come through the poses and to
/// where they go.
pub(crate) fn hand_keys(gesture: &Placed) -> Vec<Key<HandPose>> {
    let Placed { signal, times, .. } = gesture;
    let mut keys = Vec::new();
    // Only the poses after the first have all of the FLD and the PWR.
    let mut add = |name: &str, offset, hands: &[Numbered; 2], stroke_end, share: f64| {
        for (left, (hand, object)) in [true, false].into_iter().zip(hands.clone()) {
            let side = if left { "left" } else { "right" };
            keys.push(Key {
                signal: format!("{}-{name}-{side}", signal.id),
                offset,
                pose: HandPose {
                    left,
                    shape: hand.shape.unwrap_or_default(),
                    position: hand.position.map_or(Vec3::ZERO, |p| p.point()),
                    wrist: hand.wrist.unwrap_or(Quat::IDENTITY),
                    global: hand.global,
                    openness: hand.openness,
                    object,
                    stroke_end,
                    fld: signal.expressive.fld * share,
                    pwr: signal.expressive.pwr * share,
                },
            });
        }
    };
    let poses = gesture.poses();
    if poses.is_empty() || times.ready > times.start {
        add("start", times.start, &gesture.from, false, 0.5);
    }
    let mut last = times.start;
    if let (Some((_, first)), Some((_, end))) = (poses.first(), poses.last()) {
        if times.ready < times.stroke_start {
            add("ready", times.ready, first, poses.len() == 1, 0.5);
        }
        for (i, (after, hands)) in poses.iter().enumerate() {
            let share = if i == 0 { 0.5 } else { 1.0 };
            let at = times.stroke_start + after;
            add("stroke", at, hands, i + 1 == poses.len(), share);
        }
        last = times.stroke_end;
        if times.relax > last {
            add("relax", times.relax, end, true, 0.5);
            last = times.relax;
        }
    }
    if last < times.end {
        add("end", times.end, &gesture.to, false, 0.5);
    }
    keys
}
