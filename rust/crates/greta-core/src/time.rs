//! Time references of FML and BML (`SynchPoint.java`) and the temporizer that resolves them (`Temporizer.java`).

use crate::fml::{FmlError, same_ignoring_case};

/// One reference of a time marker, as `SynchPoint` holds it.
#[derive(Debug, Clone, PartialEq)]
pub enum TimeRef {
    /// An absolute time in seconds.
    Value(f64),
    /// The time of `target` (`"<id>:<marker>"`, e.g. `"s1:tm4"`) plus `offset` seconds.
    Sync { target: String, offset: f64 },
    /// No reference: the temporizer decides.
    Unset,
}

impl TimeRef {
    /// Reads a synch point the way `SynchPoint.parse` does (`SynchPoint.java:207-279`): the target name is the run
    /// that starts at the first letter (with the digits glued before it) and ends at the last letter (with the digits
    /// glued after it); every number around it is summed into the offset. `"s1:tm4+0.5"` → `s1:tm4` + 0.5, `"0.0"` →
    /// 0. Time constraints (`before(`, `after(`, `around(`, `at(`) and parentheses are not supported.
    pub fn parse(text: &str) -> Result<TimeRef, FmlError> {
        if text.contains(['(', ')']) {
            return Err(FmlError::Unsupported(format!(
                "time constraint or parentheses in {text:?}"
            )));
        }
        let chars: Vec<char> = text.chars().collect();
        let len = chars.len();
        let Some(letter) = chars.iter().position(|&c| !is_sign_or_number(c)) else {
            return Ok(TimeRef::Value(sum(text)?));
        };
        let mut first = letter;
        while first > 0 && is_number(chars[first - 1]) {
            first -= 1;
        }
        let mut last = len - 1;
        while last > first && is_sign_or_number(chars[last]) {
            last -= 1;
        }
        last += 1;
        while last < len && is_number(chars[last]) {
            last += 1;
        }
        let target: String = chars[first..last].iter().collect();
        let rest: String = chars[..first]
            .iter()
            .chain(['+', '0', '+'].iter())
            .chain(chars[last..].iter())
            .collect();
        Ok(TimeRef::Sync {
            target,
            offset: sum(&rest)?,
        })
    }
}

fn is_number(c: char) -> bool {
    c.is_ascii_digit() || c == '.'
}

fn is_sign_or_number(c: char) -> bool {
    is_number(c) || matches!(c, ' ' | '+' | '-')
}

/// `SynchPoint.valueOf` without parentheses: spaces removed, each number added with the last sign read before it.
fn sum(formula: &str) -> Result<f64, FmlError> {
    let chars: Vec<char> = formula.chars().filter(|&c| c != ' ').collect();
    let mut result = 0.0;
    let mut sign = 1.0;
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        while i < chars.len() && is_number(chars[i]) {
            i += 1;
        }
        if i > start {
            let number: String = chars[start..i].iter().collect();
            let value: f64 = number.parse().map_err(|_| {
                FmlError::Xml(format!(
                    "{number:?} is not a number in the time reference {formula:?}"
                ))
            })?;
            result += sign * value;
        }
        match chars.get(i) {
            Some('+') => sign = 1.0,
            Some('-') => sign = -1.0,
            _ => {}
        }
        i += 1;
    }
    Ok(result)
}

/// A time marker (`TimeMarker.java`): its value once known, and the references that may give it.
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub name: String,
    /// `None` until set; Java reads such a marker as 0.
    pub value: Option<f64>,
    pub refs: Vec<TimeRef>,
}

impl Marker {
    /// A marker without value that refers to `time` (no reference for [`TimeRef::Unset`]).
    pub fn new(name: &str, time: TimeRef) -> Marker {
        let refs = if matches!(time, TimeRef::Unset) {
            Vec::new()
        } else {
            vec![time]
        };
        Marker {
            name: name.to_string(),
            value: None,
            refs,
        }
    }
}

/// Something with time markers (`Temporizable.java`); its `start` and `end` are the markers of those names.
pub trait Timed {
    fn id(&self) -> &str;
    fn markers(&self) -> &[Marker];
    fn markers_mut(&mut self) -> &mut Vec<Marker>;

    /// `Temporizable.getTimeMarker(name)`: by default the first marker of that name, case ignored, as most Java
    /// types do. A speech compares exactly (`Speech.java:136-143`); signals add their aliases.
    fn marker_index(&self, name: &str) -> Option<usize> {
        self.markers()
            .iter()
            .position(|marker| same_ignoring_case(&marker.name, name))
    }
}

/// `Temporizable.schedule()`: called for an item that has a marker with neither value nor reference.
pub trait Scheduler {
    fn schedule(&mut self, item: &mut dyn Timed) -> Result<(), String>;
}

/// `Temporizer.temporize()`. Items are visited in order. A marker without value takes the value of its first
/// reference that can be computed. An item with a marker still unresolved goes to the end of the queue if that marker
/// has references, else it is scheduled. After every visit, its start ≤ 0, NaN or ∞ becomes 0 and its end ≤ 0, NaN or
/// ∞ becomes the start, a marker without value counting as 0 (`:143-148`): an item queued once gets start 0 at once
/// (known bug, kept). The loop stops, with an error log and `Ok`, when a whole pass resolves nothing: Java's
/// `temporize()` returns `false` then, and the planner ignores it (`Planner.java:255`). A scheduler error stops it.
pub fn temporize(
    items: &mut [&mut dyn Timed],
    scheduler: &mut dyn Scheduler,
) -> Result<(), String> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    let mut i = 0;
    let mut stalled = 0;
    while i < order.len() {
        let current = order[i];
        let mut to_queue = false;
        let mut to_schedule = false;
        let mut progress = false;
        for k in 0..items[current].markers().len() {
            let marker = &items[current].markers()[k];
            if marker.value.is_some() {
                continue;
            }
            let refs = marker.refs.clone();
            match refs
                .iter()
                .find_map(|time| resolve(items, &order, current, time))
            {
                Some(value) => {
                    items[current].markers_mut()[k].value = Some(value);
                    progress = true;
                }
                None => {
                    to_schedule = true;
                    to_queue |= !refs.is_empty();
                }
            }
        }
        if to_queue {
            let queued = order.remove(i);
            order.push(queued);
        } else {
            if to_schedule {
                scheduler.schedule(&mut *items[current])?;
            }
            progress = true;
            i += 1;
        }
        stalled = if progress { 0 } else { stalled + 1 };
        normalize(&mut *items[current]);
        if stalled > order.len() - i {
            let left: Vec<&str> = order[i..].iter().map(|&j| items[j].id()).collect();
            eprintln!(
                "greta-core: can not temporize {} (recursive references or incomplete information)",
                left.join(" ")
            );
            break;
        }
    }
    Ok(())
}

/// The value of one reference, if its target is known and has a value (`Temporizer.java:69-102`). A target without
/// `:` names a marker of the item itself; the item is looked up by exact id in the current queue order.
fn resolve(
    items: &[&mut dyn Timed],
    order: &[usize],
    current: usize,
    time: &TimeRef,
) -> Option<f64> {
    let (target, offset) = match time {
        TimeRef::Value(value) => return Some(*value),
        TimeRef::Unset => return None,
        TimeRef::Sync { target, offset } => (target, offset),
    };
    let parts = java_split(target);
    let (source, name) = match parts.as_slice() {
        [] => {
            eprintln!("greta-core: the target of the synch point {target:?} is missing");
            return None;
        }
        [name] => (items[current].id(), *name),
        [source, name, ..] => (*source, *name),
    };
    let Some(&j) = order.iter().find(|&&j| items[j].id() == source) else {
        eprintln!("greta-core: can not find the target source id {source:?}");
        return None;
    };
    let Some(k) = items[j].marker_index(name) else {
        eprintln!("greta-core: can not find the target synch name {name:?}");
        return None;
    };
    items[j].markers()[k].value.map(|value| value + offset)
}

/// Java's `String.split(":")`: trailing empty strings removed; a text without `:` is one part.
fn java_split(text: &str) -> Vec<&str> {
    if !text.contains(':') {
        return vec![text];
    }
    let mut parts: Vec<&str> = text.split(':').collect();
    while parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}

/// `Temporizer.java:143-148`.
fn normalize(item: &mut dyn Timed) {
    let (Some(s), Some(e)) = (item.marker_index("start"), item.marker_index("end")) else {
        return;
    };
    let markers = item.markers_mut();
    let valid = |value: f64| value.is_finite() && value > 0.0;
    let start = markers[s].value.filter(|&v| valid(v)).unwrap_or(0.0);
    markers[s].value = Some(start);
    let end = markers[e].value.filter(|&v| valid(v)).unwrap_or(start);
    markers[e].value = Some(end);
}
