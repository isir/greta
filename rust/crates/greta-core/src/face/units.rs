//! Action units (AU) of the face, right and left side: the names of the face library (`FaceLibrary.java`), and the FAPs
//! each unit moves (`AULibrary.java`, `SimpleAUPerformer.toFAPFrame`).

use std::collections::HashMap;
use std::path::Path;

use roxmltree::Node;

use crate::fml::{elements, named};
use crate::xml::{number, parse};

/// The number of action units a frame has (`AUAPFrame.NUM_OF_AUS`), from 1.
const UNITS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Right,
    Left,
}

/// The values of the action units at one moment (`AUAPFrame`), thousandths. A unit whose mark is taken away keeps its
/// value, which later computations read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionUnits {
    values: [i32; ActionUnits::SLOTS],
    /// Bit `n` for slot `n`.
    marks: u128,
}

impl Default for ActionUnits {
    fn default() -> ActionUnits {
        ActionUnits {
            values: [0; ActionUnits::SLOTS],
            marks: 0,
        }
    }
}

impl ActionUnits {
    /// Unit 1 right, unit 1 left, unit 2 right…
    pub(super) const SLOTS: usize = 2 * UNITS;

    fn slot(unit: usize, side: Side) -> Option<usize> {
        let left = usize::from(side == Side::Left);
        (1..=UNITS).contains(&unit).then(|| (unit - 1) * 2 + left)
    }

    /// Sets a unit. One that a frame does not have (the face library names AU65 to AU68) is left out.
    pub fn put(&mut self, unit: usize, side: Side, intensity: f64) {
        if let Some(slot) = ActionUnits::slot(unit, side) {
            self.apply(slot, (intensity * 1000.0) as i32);
        }
    }

    /// The value of a unit that is set.
    pub fn get(&self, unit: usize, side: Side) -> Option<i32> {
        self.marked(ActionUnits::slot(unit, side)?)
    }

    pub fn is_empty(&self) -> bool {
        self.marks == 0
    }

    /// `applyValue`: the value and the mark.
    pub(super) fn apply(&mut self, slot: usize, value: i32) {
        self.values[slot] = value;
        self.marks |= 1 << slot;
    }

    /// The value of a slot, marked or not.
    pub(super) fn value(&self, slot: usize) -> i32 {
        self.values[slot]
    }

    /// Clears the units that `others` do not set; they keep their value.
    pub(super) fn keep(&mut self, others: &ActionUnits) {
        self.marks &= others.marks;
    }

    /// `blendMax`: takes each unit that `others` set to at least the value it has here, set or not.
    pub(super) fn raise(&mut self, others: &ActionUnits) {
        for slot in 0..ActionUnits::SLOTS {
            if let Some(value) = others.marked(slot)
                && value >= self.values[slot]
            {
                self.apply(slot, value);
            }
        }
    }

    pub(super) fn marked(&self, slot: usize) -> Option<i32> {
        (self.marks >> slot & 1 == 1).then(|| self.values[slot])
    }
}

/// An action unit of a face; without a side, both.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub unit: usize,
    pub side: Option<Side>,
    pub intensity: f64,
}

/// The action units of each face name.
#[derive(Debug, Clone, Default)]
pub struct FaceLibrary {
    /// By upper-cased name.
    expressions: HashMap<String, Vec<Action>>,
}

impl FaceLibrary {
    /// Reads the character's library over the default one (`FACELIBRARY`).
    pub fn load(current: &Path, default: &Path) -> Result<FaceLibrary, String> {
        let mut expressions = parse(default, read_expressions)?;
        expressions.extend(parse(current, read_expressions)?);
        Ok(FaceLibrary { expressions })
    }

    /// The units of `faceexp=joy`, in the file's order; upper and lower case are the same.
    pub fn get(&self, name: &str) -> Option<&[Action]> {
        self.expressions
            .get(&name.to_uppercase())
            .map(Vec::as_slice)
    }
}

/// `FaceLibrary.load`; a later expression replaces an earlier one of the same name.
fn read_expressions(root: Node) -> Result<HashMap<String, Vec<Action>>, String> {
    let mut expressions = HashMap::new();
    for expression in elements(root).filter(|n| named(*n, "expression")) {
        let instance = expression.attribute("instance");
        let instance = instance.ok_or("an <expression> has no instance")?;
        let class = expression.attribute("class").unwrap_or("faceexp");
        let name = format!("{class}={instance}");
        let actions = elements(expression)
            .filter(|n| named(*n, "action"))
            .map(read_action)
            .collect::<Result<_, _>>()
            .map_err(|e| format!("{name}: {e}"))?;
        expressions.insert(name.to_uppercase(), actions);
    }
    Ok(expressions)
}

fn read_action(node: Node) -> Result<Action, String> {
    let name = node.attribute("name").unwrap_or_default();
    // `Integer.parseInt(name.substring(2))` (`AUItem.java`).
    let unit = name.get(2..).and_then(|number| number.parse().ok());
    let side = match node.attribute("side").map(str::to_uppercase).as_deref() {
        None | Some("BOTH") => None,
        Some("RIGHT") => Some(Side::Right),
        Some("LEFT") => Some(Side::Left),
        Some(other) => return Err(format!("unknown side {other:?}")),
    };
    Ok(Action {
        unit: unit.ok_or_else(|| format!("not an action unit: {name:?}"))?,
        side,
        intensity: number(node, "intensity")?.unwrap_or(1.0),
    })
}

/// The value of each FAP of a face frame, 1 to 68; `None` where the frame sets nothing.
pub type Fap = [Option<i32>; 70];

/// The FAPs that each action unit moves.
#[derive(Debug, Clone, Default)]
pub struct AuLibrary {
    /// By upper-cased name (`AU12`): FAP and value at full intensity.
    units: HashMap<String, Vec<(usize, i32)>>,
}

impl AuLibrary {
    /// Reads the character's library over the default one (`AULIBRARY`).
    pub fn load(current: &Path, default: &Path) -> Result<AuLibrary, String> {
        let mut units = parse(default, read_units)?;
        units.extend(parse(current, read_units)?);
        Ok(AuLibrary { units })
    }

    /// `SimpleAUPerformer.toFAPFrame`: of the values that the units give a FAP, the one farthest from 0; when they have
    /// both signs, the lowest plus the greatest. A unit in no library moves nothing.
    pub fn faps(&self, units: &ActionUnits) -> Fap {
        let mut range = [None::<(i32, i32)>; 70];
        for unit in 1..=UNITS {
            for side in [Side::Right, Side::Left] {
                let Some(value) = units.get(unit, side) else {
                    continue;
                };
                let intensity = f64::from(value) / 1000.0;
                let moved = self.units.get(&format!("AU{unit}")).into_iter().flatten();
                for &(fap, full) in moved.filter(|(fap, _)| on_side(*fap, side)) {
                    let value = (f64::from(full) * intensity) as i32;
                    let (low, high) = range[fap].unwrap_or((value, value));
                    range[fap] = Some((low.min(value), high.max(value)));
                }
            }
        }
        range.map(|range| range.map(|(low, high)| low.min(0) + high.max(0)))
    }
}

/// `AULibrary.load`. Values of a FAP that no frame has are left out (`FAPType.get` makes them `null_fap`).
fn read_units(root: Node) -> Result<HashMap<String, Vec<(usize, i32)>>, String> {
    let mut units = HashMap::new();
    for unit in elements(root).filter(|n| named(*n, "actiondeclaration")) {
        let name = unit.attribute("name");
        let name = name.ok_or("an <actiondeclaration> has no name")?;
        let mut moved = Vec::new();
        for fap in elements(unit).filter(|n| named(*n, "fap")) {
            let integer = |key: &str| {
                let text = fap.attribute(key).unwrap_or_default();
                text.parse::<i32>().map_err(|_| {
                    format!("{name}: {key} of a <fap> is not a whole number: {text:?}")
                })
            };
            let (number, value) = (integer("num")?, integer("value")?);
            if let Some(number) = usize::try_from(number).ok().filter(|n| *n < 70) {
                moved.push((number, value));
            }
        }
        units.insert(name.to_uppercase(), moved);
    }
    Ok(units)
}

/// Whether `fap` belongs to that side of the face (`FAPType.java`): the ones in the middle to both.
fn on_side(fap: usize, side: Side) -> bool {
    let left = match fap {
        3..=5 | 14..=18 | 43..=52 | 63 | 64 => return true,
        6..=13 => fap.is_multiple_of(2),
        19..=42 | 53..=62 | 65..=68 => !fap.is_multiple_of(2),
        _ => return false,
    };
    left == (side == Side::Left)
}
