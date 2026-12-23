//! The temporizer, against `core/Util/src/greta/core/util/time/Temporizer.java` (the whole file is the spec).
//! Times are binary fractions so that sums are exact.

use std::collections::HashMap;

use greta_core::time::{Marker, Scheduler, TimeRef, Timed, temporize};

struct Item {
    id: String,
    markers: Vec<Marker>,
}

impl Timed for Item {
    fn id(&self) -> &str {
        &self.id
    }
    fn markers(&self) -> &[Marker] {
        &self.markers
    }
    fn markers_mut(&mut self) -> &mut Vec<Marker> {
        &mut self.markers
    }
}

/// A speech: `start`, its time markers, `end`; Java's `Speech.getTimeMarker` compares names exactly.
struct ExactItem(Item);

impl Timed for ExactItem {
    fn id(&self) -> &str {
        &self.0.id
    }
    fn markers(&self) -> &[Marker] {
        &self.0.markers
    }
    fn markers_mut(&mut self) -> &mut Vec<Marker> {
        &mut self.0.markers
    }
    fn marker_index(&self, name: &str) -> Option<usize> {
        self.0.markers.iter().position(|marker| marker.name == name)
    }
}

fn item(id: &str, markers: &[(&str, TimeRef)]) -> Item {
    Item {
        id: id.to_string(),
        markers: markers
            .iter()
            .map(|(name, time)| Marker::new(name, time.clone()))
            .collect(),
    }
}

fn speech(id: &str, start: TimeRef, marks: &[&str]) -> Item {
    let mut markers = vec![("start", start)];
    markers.extend(marks.iter().map(|mark| (*mark, TimeRef::Unset)));
    markers.push(("end", TimeRef::Unset));
    item(id, &markers)
}

fn sync(target: &str, offset: f64) -> TimeRef {
    TimeRef::Sync {
        target: target.to_string(),
        offset,
    }
}

fn value(item: &dyn Timed, name: &str) -> Option<f64> {
    item.markers()
        .iter()
        .find(|marker| marker.name == name)
        .unwrap()
        .value
}

/// Sets the given markers of each item it schedules (only those still without value), and records the order.
#[derive(Default)]
struct Fixed {
    values: HashMap<String, Vec<(String, f64)>>,
    scheduled: Vec<String>,
}

impl Fixed {
    fn with(mut self, id: &str, values: &[(&str, f64)]) -> Fixed {
        let values = values
            .iter()
            .map(|(name, v)| (name.to_string(), *v))
            .collect();
        self.values.insert(id.to_string(), values);
        self
    }
}

impl Scheduler for Fixed {
    fn schedule(&mut self, item: &mut dyn Timed) -> Result<(), String> {
        self.scheduled.push(item.id().to_string());
        for (name, v) in self.values.get(item.id()).cloned().unwrap_or_default() {
            for marker in item
                .markers_mut()
                .iter_mut()
                .filter(|m| m.name == name && m.value.is_none())
            {
                marker.value = Some(v);
            }
        }
        Ok(())
    }
}

#[test]
fn references_resolve_in_dependency_order() {
    let mut s1 = speech("s1", TimeRef::Value(0.0), &["tm1", "tm2"]);
    let mut s1b = item(
        "s1b",
        &[("start", sync("s1:tm2", 0.0)), ("end", sync("s1:tm2", 0.5))],
    );
    let mut s2 = speech("s2", sync("s1:end", 0.25), &["tm1"]);
    let mut scheduler = Fixed::default()
        .with("s1", &[("tm1", 0.0), ("tm2", 1.25), ("end", 1.5)])
        .with("s2", &[("tm1", 1.75), ("end", 3.0)]);
    temporize(&mut [&mut s1, &mut s1b, &mut s2], &mut scheduler).unwrap();

    assert_eq!(
        scheduler.scheduled,
        ["s1", "s2"],
        "only items with a marker lacking value and reference"
    );
    assert_eq!(
        (value(&s1b, "start"), value(&s1b, "end")),
        (Some(1.25), Some(1.75))
    );
    assert_eq!(
        (value(&s2, "start"), value(&s2, "end")),
        (Some(1.75), Some(3.0))
    );
}

/// Observed: the boundary is not shifted; it starts at the marker its start names.
#[test]
fn boundary_starts_at_its_tm() {
    let mut s1 = speech("s1", TimeRef::Value(0.0), &["tm1", "tm4"]);
    let mut s1b = item(
        "s1b",
        &[("start", sync("s1:tm4", 0.0)), ("end", sync("s1:tm4", 0.5))],
    );
    let mut scheduler = Fixed::default().with("s1", &[("tm1", 0.0), ("tm4", 2.0), ("end", 2.0)]);
    temporize(&mut [&mut s1, &mut s1b], &mut scheduler).unwrap();
    assert_eq!(
        (value(&s1b, "start"), value(&s1b, "end")),
        (Some(2.0), Some(2.5))
    );
}

/// `Temporizer.java:143-148`, after each item.
#[test]
fn nonpositive_start_becomes_zero() {
    let mut a = item(
        "a",
        &[
            ("start", TimeRef::Value(-1.0)),
            ("end", TimeRef::Value(-0.5)),
        ],
    );
    let mut b = item(
        "b",
        &[
            ("start", TimeRef::Value(f64::NAN)),
            ("end", TimeRef::Value(f64::INFINITY)),
        ],
    );
    temporize(&mut [&mut a, &mut b], &mut Fixed::default()).unwrap();
    assert_eq!(
        (value(&a, "start"), value(&a, "end")),
        (Some(0.0), Some(0.0))
    );
    assert_eq!(
        (value(&b, "start"), value(&b, "end")),
        (Some(0.0), Some(0.0))
    );
}

/// An end the scheduler leaves without value takes the start (Java reads an unset marker as 0).
#[test]
fn end_without_value_takes_the_start() {
    let mut a = item(
        "a",
        &[("start", TimeRef::Value(1.5)), ("end", TimeRef::Unset)],
    );
    let mut scheduler = Fixed::default();
    temporize(&mut [&mut a], &mut scheduler).unwrap();
    assert_eq!(scheduler.scheduled, ["a"]);
    assert_eq!(value(&a, "end"), Some(1.5));
}

/// Known bug, kept: an item queued because its start names a later item gets start 0 (and end = start) at once,
/// since the normalisation runs after every visit and reads an unset marker as 0; it is never scheduled.
#[test]
fn forward_reference_falls_to_zero() {
    let mut a = item(
        "a",
        &[("start", sync("b:start", 0.0)), ("end", sync("b:end", 0.0))],
    );
    let mut b = item(
        "b",
        &[("start", TimeRef::Value(2.0)), ("end", TimeRef::Value(3.0))],
    );
    let mut scheduler = Fixed::default();
    temporize(&mut [&mut a, &mut b], &mut scheduler).unwrap();
    assert_eq!(
        (value(&a, "start"), value(&a, "end")),
        (Some(0.0), Some(0.0))
    );
    assert_eq!(
        (value(&b, "start"), value(&b, "end")),
        (Some(2.0), Some(3.0))
    );
    assert!(scheduler.scheduled.is_empty());
}

/// A reference that never resolves: the loop stops (Java logs "can not temporize") and the marker stays unset.
#[test]
fn unresolvable_reference_stops_and_leaves_the_marker_unset() {
    let mut g = item(
        "g",
        &[
            ("start", TimeRef::Value(1.0)),
            ("end", TimeRef::Value(2.0)),
            ("stroke", sync("x:missing", 0.0)),
        ],
    );
    let mut h = item(
        "h",
        &[
            ("start", sync("g:nothing", 0.0)),
            ("end", TimeRef::Value(4.0)),
        ],
    );
    let mut scheduler = Fixed::default();
    temporize(&mut [&mut g, &mut h], &mut scheduler).unwrap();
    assert_eq!(value(&g, "stroke"), None);
    assert_eq!(
        (value(&g, "start"), value(&g, "end")),
        (Some(1.0), Some(2.0))
    );
    assert_eq!(
        (value(&h, "start"), value(&h, "end")),
        (Some(0.0), Some(4.0))
    );
    assert!(scheduler.scheduled.is_empty());
}

/// A target without `:` names a marker of the item itself (`Temporizer.java:77-80`).
#[test]
fn target_without_item_names_the_item_itself() {
    let mut b = item(
        "b",
        &[("start", TimeRef::Value(1.0)), ("end", sync("start", 0.5))],
    );
    temporize(&mut [&mut b], &mut Fixed::default()).unwrap();
    assert_eq!(value(&b, "end"), Some(1.5));
}

/// `getTimeMarker` ignores case for most types; a speech overrides `marker_index` to compare exactly.
#[test]
fn marker_names_ignore_case_unless_the_item_says_otherwise() {
    let mut s1 = ExactItem(speech("s1", TimeRef::Value(0.0), &["tm1"]));
    let mut g = item(
        "g",
        &[("start", TimeRef::Value(0.5)), ("end", TimeRef::Value(1.0))],
    );
    let mut a = item(
        "a",
        &[("start", sync("s1:TM1", 0.0)), ("end", sync("g:END", 0.0))],
    );
    let mut scheduler = Fixed::default().with("s1", &[("tm1", 0.25), ("end", 1.0)]);
    temporize(&mut [&mut s1, &mut g, &mut a], &mut scheduler).unwrap();
    assert_eq!(value(&a, "end"), Some(1.0), "g:END finds g's end");
    assert_eq!(
        value(&a, "start"),
        Some(0.0),
        "s1:TM1 finds nothing: queued, then the start falls to 0"
    );
}

#[test]
fn a_scheduler_error_stops_temporize() {
    struct Failing;
    impl Scheduler for Failing {
        fn schedule(&mut self, item: &mut dyn Timed) -> Result<(), String> {
            Err(format!("cannot schedule {}", item.id()))
        }
    }
    let mut s1 = speech("s1", TimeRef::Value(0.0), &["tm1"]);
    assert_eq!(
        temporize(&mut [&mut s1], &mut Failing),
        Err("cannot schedule s1".to_string())
    );
}
