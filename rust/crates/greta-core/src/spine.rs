//! The movements of the spine: the heads and torsos of the libraries (`HeadLibrary`, `TorsoLibrary`), when a head takes
//! each of its positions (`SpineSignal`), and the keyframes of both (`HeadKeyframeGenerator`,
//! `TorsoKeyframeGenerator`).

use std::ops::Range;
use std::path::Path;

use roxmltree::{Document, Node};

use crate::body::data::Intervals;
use crate::body::joints::{JointId, joint};
use crate::fml::{elements, named, same_ignoring_case};
use crate::math::{Quat, to_radians};
use crate::signals::Signal;
use crate::xml::{number, read};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Backward,
    Leftward,
    Rightward,
}

impl Direction {
    fn opposite(self) -> Direction {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
            Direction::Leftward => Direction::Rightward,
            Direction::Rightward => Direction::Leftward,
        }
    }
}

/// How far the spine turns one way, 1 being the greatest angle of the character's intervals (`SpineDirection`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Angle {
    pub direction: Option<Direction>,
    pub value: f64,
}

impl Angle {
    /// `SpineDirection.add`. An angle without direction is opposite to all the others.
    fn plus(self, other: Angle) -> Angle {
        if self.direction == other.direction {
            return Angle {
                value: self.value + other.value,
                ..self
            };
        }
        let value = self.value - other.value;
        if value < 0.0 {
            Angle {
                direction: other.direction,
                value: -value,
            }
        } else {
            Angle { value, ..self }
        }
    }

    fn inverted(self) -> Angle {
        Angle {
            direction: self.direction.map(Direction::opposite),
            ..self
        }
    }

    /// `SpineDirection.multiply`; `by` is never negative here.
    fn times(self, by: f64) -> Angle {
        Angle {
            value: self.value * by,
            ..self
        }
    }

    /// `HeadKeyframeGenerator.limit`: above 1, a tenth of the value on top of 1, so 1.01 becomes 1.101.
    fn limited(self) -> Angle {
        if self.value > 1.0 {
            Angle {
                value: 1.0 + self.value / 10.0,
                ..self
            }
        } else {
            self
        }
    }
}

/// A head in a keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HeadPose {
    pub sagittal: Angle,
    pub vertical: Angle,
    pub lateral: Angle,
    /// How the head comes here; 0 for the planner's heads, because Java's copies lose it.
    pub pwr: f64,
}

impl HeadPose {
    fn map(self, change: impl Fn(Angle) -> Angle) -> HeadPose {
        HeadPose {
            sagittal: change(self.sagittal),
            vertical: change(self.vertical),
            lateral: change(self.lateral),
            pwr: self.pwr,
        }
    }

    /// `HeadKeyframeGenerator.blend`.
    fn plus(self, other: HeadPose) -> HeadPose {
        HeadPose {
            sagittal: self.sagittal.plus(other.sagittal),
            vertical: self.vertical.plus(other.vertical),
            lateral: self.lateral.plus(other.lateral),
            pwr: self.pwr,
        }
    }
}

/// A torso in a keyframe.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TorsoPose {
    pub sagittal: Angle,
    pub vertical: Angle,
    pub lateral: Angle,
    /// The joints that the library turns itself.
    pub rotations: Vec<(JointId, Quat)>,
    pub pwr: f64,
}

/// A pose, when it is reached, and the id of the signal it is for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Key<P> {
    pub signal: String,
    pub offset: f64,
    pub pose: P,
}

/// From where the head or the torso is at `start` to a pose at `end`, where it stays (a direction shift).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Move<P> {
    pub signal: String,
    pub start: f64,
    pub end: f64,
    pub to: P,
}

/// How far a movement of the library turns one way: from `min` to `max`, as the SPC asks.
#[derive(Debug, Clone, Copy, Default)]
struct Span {
    direction: Option<Direction>,
    min: f64,
    max: f64,
}

impl Span {
    /// `computeDrirectionWithSPC`, `spc` from 0 to 1.
    fn at(self, spc: f64) -> Angle {
        Angle {
            direction: self.direction,
            value: spc * (self.max - self.min) + self.min,
        }
    }
}

/// A position of a movement of the library (`SpinePhase`).
#[derive(Debug, Clone, Default)]
struct Position {
    sagittal: Span,
    vertical: Span,
    lateral: Span,
    rotations: Vec<(JointId, Quat)>,
    /// It has a `<Collapse>`, which turns other joints.
    collapses: bool,
}

#[derive(Debug, Clone)]
struct Movement {
    lexeme: Option<String>,
    positions: Vec<Position>,
}

impl Movement {
    /// `isMovement`: what goes on as long as the signal lasts.
    fn repeats(&self) -> bool {
        let lexeme = self.lexeme.as_deref().unwrap_or("");
        ["nod", "shake", "tilt"]
            .iter()
            .any(|name| same_ignoring_case(name, lexeme))
    }
}

/// The character's movements, then the default ones (`HeadLibrary`, `TorsoLibrary`).
#[derive(Debug, Clone, Default)]
pub struct SpineLibrary {
    /// By upper-cased id, in the order of Java's `getAll()`, which decides between those of the same lexeme.
    movements: Vec<(String, Movement)>,
}

impl SpineLibrary {
    /// `HeadLibrary.load` of the character's file and of the default one.
    pub fn heads(current: &Path, default: &Path) -> Result<SpineLibrary, String> {
        SpineLibrary::load(current, default, "head", "headDirectionShift")
    }

    /// `TorsoLibrary.load`. Java does not repeat a `<torso>`, which does not show: its keyframes have only its last
    /// position.
    pub fn torsos(current: &Path, default: &Path) -> Result<SpineLibrary, String> {
        SpineLibrary::load(current, default, "torso", "torsoDirectionShift")
    }

    fn load(
        current: &Path,
        default: &Path,
        movement: &str,
        shift: &str,
    ) -> Result<SpineLibrary, String> {
        let mut library = SpineLibrary::default();
        for path in [current, default] {
            let text = read(path)?;
            let movements = Document::parse(&text)
                .map_err(|e| e.to_string())
                .and_then(|document| read_movements(document.root_element(), movement, shift))
                .map_err(|e| format!("{}: {e}", path.display()))?;
            for (id, movement) in movements {
                if library.find(&id).is_none() {
                    library.movements.push((id, movement));
                }
            }
        }
        Ok(library)
    }

    fn find(&self, id: &str) -> Option<&Movement> {
        let id = id.to_uppercase();
        let found = self.movements.iter().find(|(key, _)| *key == id);
        found.map(|(_, movement)| movement)
    }

    /// The movement whose id is the shape after its `=`, if it has one (`SignalFiller`).
    fn by_id(&self, shape: &str) -> Option<&Movement> {
        let id = shape.split_once('=').map_or(shape, |(_, id)| id);
        self.find(id.trim())
    }

    /// `HeadLibrary.findOneForLexeme`.
    fn by_lexeme(&self, lexeme: &str) -> Option<&Movement> {
        let has = |m: &Movement| {
            let own = m.lexeme.as_deref();
            own.is_some_and(|own| same_ignoring_case(own, lexeme))
        };
        let found = self.movements.iter().find(|(_, movement)| has(movement));
        found.map(|(_, movement)| movement)
    }
}

/// The movements under `root` by upper-cased id, a later one replacing an earlier one, in the order of a Java 8
/// `HashMap`: by bucket, and as they came within a bucket (none here is long enough to become a tree).
fn read_movements(
    root: Node,
    movement: &str,
    shift: &str,
) -> Result<Vec<(String, Movement)>, String> {
    let mut movements: Vec<(String, Movement)> = Vec::new();
    // `HeadLibrary` lists each `<head>` twice (`:151`, `:190`), and its map is made for the whole list.
    let mut listed = 0;
    for node in elements(root) {
        let is_shift = named(node, shift);
        if !is_shift && !named(node, movement) {
            continue;
        }
        listed += if named(node, "head") { 2 } else { 1 };
        let Some(id) = node.attribute("id") else {
            continue;
        };
        let read = if is_shift {
            read_position(node).map(|position| Movement {
                lexeme: None,
                positions: vec![position],
            })
        } else {
            read_movement(node)
        }
        .map_err(|e| format!("{id}: {e}"))?;
        let id = id.to_uppercase();
        match movements.iter_mut().find(|(known, _)| *known == id) {
            Some((_, earlier)) => *earlier = read,
            None => movements.push((id, read)),
        }
    }
    let mut buckets = usize::next_power_of_two(listed);
    while movements.len() * 4 > buckets * 3 {
        buckets *= 2;
    }
    movements.sort_by_key(|(id, _)| {
        let hash = id
            .encode_utf16()
            .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c.into()));
        (hash ^ (hash >> 16)) as usize & (buckets - 1)
    });
    Ok(movements)
}

/// A `<head>` or a `<torso>`: its positions, as often as its `repetition`. Java doubles a single one here, `schedule`
/// does it anyway.
fn read_movement(node: Node) -> Result<Movement, String> {
    let mut positions = elements(node)
        .map(read_position)
        .collect::<Result<Vec<_>, _>>()?;
    let once = positions.clone();
    for _ in 1..number(node, "repetition")?.unwrap_or(1.0) as usize {
        positions.extend(once.iter().cloned());
    }
    Ok(Movement {
        lexeme: node.attribute("lexeme").map(str::to_string),
        positions,
    })
}

fn read_position(node: Node) -> Result<Position, String> {
    let mut position = Position::default();
    for child in elements(node) {
        let span = if named(child, "SagittalTilt") {
            &mut position.sagittal
        } else if named(child, "VerticalTorsion") {
            &mut position.vertical
        } else if named(child, "LateralRoll") {
            &mut position.lateral
        } else {
            if named(child, "Collapse") {
                position.collapses = true;
            } else if named(child, "Rotations") {
                position.rotations = read_rotations(child)?;
            }
            continue;
        };
        *span = Span {
            direction: Some(read_direction(child)?),
            min: number(child, "min")?.unwrap_or(0.0),
            max: number(child, "max")?.unwrap_or(1.0),
        };
    }
    Ok(position)
}

fn read_direction(node: Node) -> Result<Direction, String> {
    let name = node.attribute("direction").unwrap_or("");
    [
        ("forward", Direction::Forward),
        ("backward", Direction::Backward),
        ("leftward", Direction::Leftward),
        ("rightward", Direction::Rightward),
    ]
    .into_iter()
    .find(|(known, _)| same_ignoring_case(known, name))
    .map(|(_, direction)| direction)
    .ok_or_else(|| format!("<{}>: direction {name:?}", node.tag_name().name()))
}

/// The quaternions, through a `float`, by joint. A joint that `JointType` does not know is left out: Java sends its
/// rotation to `null_bap`.
fn read_rotations(node: Node) -> Result<Vec<(JointId, Quat)>, String> {
    let mut rotations = Vec::new();
    for rotation in elements(node) {
        let name = rotation.tag_name().name();
        let get = |axis| -> Result<f64, String> {
            let value = number(rotation, axis)?.ok_or_else(|| format!("<{name}> has no {axis}"))?;
            Ok(f64::from(value as f32))
        };
        let q = Quat {
            x: get("x")?,
            y: get("y")?,
            z: get("z")?,
            w: get("w")?,
        };
        rotations.extend(joint(name).map(|joint| (joint, q)));
    }
    Ok(rotations)
}

/// When a head or a torso starts and ends. The planner gives both, and `Temporizer` leaves them as they are.
fn times(signal: &Signal) -> Result<(f64, f64), String> {
    let id = &signal.id;
    match (signal.start, signal.end) {
        (Some(start), Some(end)) if start <= end => Ok((start, end)),
        (Some(_), Some(_)) => Err(format!("realizer: {id} ends before it starts")),
        _ => Err(format!(
            "realizer: {id} is not timed by start and end, not ported"
        )),
    }
}

/// `SpineSignal.warp`.
fn warp(parameter: f64) -> f64 {
    parameter.clamp(0.0, 1.0)
}

/// `SpineSignal.timeBeetween`: from 27 to 90 degrees a second, as the TMP asks, and 10 degrees more for any movement.
fn time_between(a: &HeadPose, b: &HeadPose, turns: &Intervals, tmp: f64) -> f64 {
    let orientation = |pose: &HeadPose| {
        // Radians in a `float`; `negative` is the direction of the negative angles.
        let real = |angle: Angle, negative: Direction, most: f64, least: f64| {
            let greatest = if angle.direction == Some(negative) {
                -most
            } else {
                least
            };
            f64::from((angle.value * to_radians(greatest)) as f32)
        };
        let right = Direction::Rightward;
        Quat::from_euler_xyz_radians([
            real(pose.vertical, right, turns.turn_right, turns.turn_left),
            real(pose.lateral, right, turns.roll_right, turns.roll_left),
            real(
                pose.sagittal,
                Direction::Forward,
                turns.forward,
                turns.backward,
            ),
        ])
    };
    let delta = (orientation(b) * orientation(a).inverse()).normalized();
    let distance = (delta.angle() * 180.0 / std::f64::consts::PI).abs();
    let least = if distance > 0.001 { 10.0 } else { 0.0 };
    (distance + least) / (27.0 + warp(tmp) * (90.0 - 27.0))
}

/// The positions of a head from `start` to `end`: at rest, then those of the library, then at rest
/// (`SpineSignal.schedule` for a signal with only a start and an end, then `schedulePhases`).
fn schedule(
    signal: &Signal,
    movement: &Movement,
    turns: &Intervals,
    start: f64,
    end: f64,
) -> Vec<Key<HeadPose>> {
    let spc = warp(signal.expressive.spc);
    let time = |a: &HeadPose, b: &HeadPose| time_between(a, b, turns, signal.expressive.tmp);
    let rest = HeadPose::default();
    // The positions between the two at rest.
    let mut poses: Vec<HeadPose> = movement
        .positions
        .iter()
        .map(|position| HeadPose {
            sagittal: position.sagittal.at(spc),
            vertical: position.vertical.at(spc),
            lateral: position.lateral.at(spc),
            pwr: 0.0,
        })
        .collect();
    let mut offsets = Vec::new();
    if let (Some(first), Some(last)) = (poses.first().copied(), poses.last().copied()) {
        let total = end - start;
        let natural_go = time(&rest, &first);
        let natural_hold = poses
            .windows(2)
            .fold(0.0, |sum, w| sum + time(&w[0], &w[1]));
        let natural_back = time(&rest, &last);
        let needed = natural_go + natural_hold + natural_back;
        let shorten = if needed > total { total / needed } else { 1.0 };
        let (go, back) = (natural_go * shorten, natural_back * shorten);
        // The rounding can bring it below 0.
        let hold = f64::max(total - go - back, 0.0);
        let attack = start + go;
        let wanted = start + (go + hold) - attack;

        if natural_hold == 0.0 {
            // All the positions are the same: one is held.
            if poses.len() == 1 {
                poses.push(first);
            }
            let step = wanted / (poses.len() - 1) as f64;
            offsets.extend((0..poses.len()).map(|i| attack + step * i as f64));
        } else {
            let ratio = if wanted <= natural_hold {
                wanted / natural_hold
            } else {
                if movement.repeats() {
                    let again = time(&first, &last);
                    let long =
                        |times: i32| f64::from(times) * natural_hold + f64::from(times - 1) * again;
                    let mut times = 1;
                    while wanted > long(times + 1) {
                        times += 1;
                    }
                    let once = poses.clone();
                    for _ in 1..times {
                        poses.extend(&once);
                    }
                }
                1.0
            };
            let mut at = attack;
            for (i, pose) in poses.iter().enumerate() {
                offsets.push(at);
                at += ratio * time(pose, poses.get(i + 1).unwrap_or(&rest));
            }
        }

        // Too short for all of it: smaller.
        let room = if needed == 0.0 { 1.0 } else { total / needed };
        let scale = f64::max(room.min(1.0), 0.1 * (1.0 + spc));
        for pose in &mut poses {
            *pose = pose.map(|angle| angle.times(scale));
        }
    }
    let middle = offsets.into_iter().zip(poses);
    std::iter::once((start, rest))
        .chain(middle)
        .chain([(end, rest)])
        .map(|(offset, pose)| Key {
            signal: signal.id.clone(),
            offset,
            pose,
        })
        .collect()
}

/// `HeadKeyframeGenerator.getCurrent`: the keys from `start` to `end`, with the one before and the one after where
/// there is none at these times. For a single time, one key or two.
fn around(keys: &[Key<HeadPose>], start: f64, end: f64) -> Range<usize> {
    let last_until = |time: f64| keys.iter().rposition(|k| k.offset <= time).unwrap_or(0);
    let last = last_until(end);
    let after = keys[last..].iter().position(|k| k.offset >= end);
    last_until(start)..after.map_or(keys.len(), |i| last + i + 1)
}

/// `HeadKeyframeGenerator.interpolate`.
fn interpolated(a: &Key<HeadPose>, b: &Key<HeadPose>, time: f64) -> HeadPose {
    let t = (time - a.offset) / (b.offset - a.offset);
    let way = a.pose.map(Angle::inverted).plus(b.pose);
    way.map(|angle| angle.times(t)).plus(a.pose)
}

/// `HeadKeyframeGenerator.addMovement`: adds the head `movement` onto the keys that it meets, and its own keys to them.
fn add_movement(movement: &[Key<HeadPose>], keys: &mut Vec<Key<HeadPose>>) {
    let (Some(first), Some(last)) = (movement.first(), movement.last()) else {
        return;
    };
    let met = around(keys, first.offset, last.offset);
    let mut added = Vec::new();
    for key in movement {
        let segment = &keys[met.clone()][around(&keys[met.clone()], key.offset, key.offset)];
        let under = match segment {
            [a, b] => interpolated(a, b, key.offset),
            _ => segment[0].pose,
        };
        added.push(Key {
            pose: key.pose.plus(under),
            ..key.clone()
        });
    }
    for key in &keys[met.clone()] {
        if let [a, b] = &movement[around(movement, key.offset, key.offset)] {
            added.push(Key {
                pose: key.pose.plus(interpolated(a, b, key.offset)),
                ..key.clone()
            });
        }
    }
    let Range { start, mut end } = met;
    for key in added {
        let segment = around(&keys[start..end], key.offset, key.offset);
        if segment.len() == 1 {
            keys[start + segment.start] = key;
        } else {
            keys.insert(start + segment.start + 1, key);
            end += 1;
        }
    }
}

/// `HeadKeyframeGenerator.generateKeyframes`: the gaze's `shifts` one after the other, or at rest, from the first start
/// to the last end, with each head of the planner, none of which is a shift, added onto it. Java keeps the last
/// position for the next request; it is always at rest, since every head and every gaze ends there.
pub(crate) fn head_keys(
    signals: &[&Signal],
    mut shifts: Vec<Move<HeadPose>>,
    library: &SpineLibrary,
    turns: &Intervals,
) -> Result<Vec<Key<HeadPose>>, String> {
    let mut heads = Vec::new();
    for signal in signals {
        let (start, end) = times(signal)?;
        let shape = &signal.lexeme;
        let movement = library.by_id(shape).or_else(|| library.by_lexeme(shape));
        let keys = movement.map(|movement| schedule(signal, movement, turns, start, end));
        heads.push((start, end, keys.unwrap_or_default()));
    }
    let at_rest = |offset: f64| Key {
        signal: "rest".to_string(),
        offset,
        pose: HeadPose::default(),
    };
    shifts.sort_by(|a, b| a.end.total_cmp(&b.end));
    let mut keys: Vec<Key<HeadPose>> = Vec::new();
    for shift in shifts {
        let from = match keys.last() {
            Some(last) => Key {
                offset: shift.start,
                ..last.clone()
            },
            None => at_rest(shift.start),
        };
        keys.push(from);
        keys.push(Key {
            signal: shift.signal,
            offset: shift.end,
            pose: shift.to,
        });
    }
    heads.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let (Some(first), Some(end)) = (heads.first(), heads.iter().map(|h| h.1).reduce(f64::max)) {
        if keys.last().is_none_or(|last| end > last.offset) {
            keys.push(at_rest(end)); // as the last gaze leaves it
        }
        if first.0 < keys[0].offset {
            keys.insert(0, at_rest(first.0));
        }
    }
    for (_, _, movement) in &heads {
        add_movement(movement, &mut keys);
    }
    for key in &mut keys {
        key.pose = key.pose.map(Angle::limited);
    }
    Ok(keys)
}

/// A torso of the planner: to its last position, as far as it goes. One that no library has is left out, where Java
/// stops for good.
pub(crate) fn torso_move(
    signal: &Signal,
    library: &SpineLibrary,
) -> Result<Option<Move<TorsoPose>>, String> {
    let (start, end) = times(signal)?;
    let Some(movement) = library.by_id(&signal.lexeme) else {
        eprintln!(
            "greta-core: torso {} left out: no library has {}",
            signal.id, signal.lexeme
        );
        return Ok(None);
    };
    let last = movement.positions.last().cloned().unwrap_or_default();
    if last.collapses {
        return Err(format!(
            "realizer: torso {} collapses ({}), not ported",
            signal.id, signal.lexeme
        ));
    }
    Ok(Some(Move {
        signal: signal.id.clone(),
        start,
        end,
        to: TorsoPose {
            sagittal: last.sagittal.at(1.0),
            vertical: last.vertical.at(1.0),
            lateral: last.lateral.at(1.0),
            rotations: last.rotations,
            pwr: signal.expressive.pwr,
        },
    }))
}

/// `TorsoKeyframeGenerator.generateKeyframes`: each torso from where the one before left it (`rest`) to its pose.
pub(crate) fn torso_keys(moves: Vec<Move<TorsoPose>>, rest: &mut TorsoPose) -> Vec<Key<TorsoPose>> {
    let mut keys = Vec::new();
    for Move {
        signal,
        start,
        end,
        to,
    } in moves
    {
        // The lateral roll and the joints' rotations are not kept (`setRestPosition`).
        let left = TorsoPose {
            sagittal: to.sagittal,
            vertical: to.vertical,
            ..TorsoPose::default()
        };
        let from = TorsoPose {
            pwr: to.pwr,
            ..std::mem::replace(rest, left)
        };
        keys.push(Key {
            signal: "rest".to_string(),
            offset: start,
            pose: from,
        });
        keys.push(Key {
            signal,
            offset: end,
            pose: to,
        });
    }
    keys
}
