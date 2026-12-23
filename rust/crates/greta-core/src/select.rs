//! `MultimodalSignalSelector.selectFrom` for a behaviour set: which combination of the set's signal items, which
//! shapes, and when.

use std::collections::HashMap;

use crate::draw::Draw;
use crate::expressivity::{Expressivity, Parameter};
use crate::fml::{Body, Intention, same_ignoring_case};
use crate::lexicon::BehaviorSet;
use crate::signals::{Expressive, Modality, Signal, main_modality};

/// A free interval of a modality.
#[derive(Debug, Clone, Copy)]
struct Hole {
    start: f64,
    end: f64,
}

/// Selects signals of `set` for `intention`, timed `[start, end]`, given its expressivity `line` and the signals
/// already selected that overlap it (`existing`). An error stands for an exception Java would throw (a modality
/// missing from the baseline) or a loop it would not leave.
pub(crate) fn select_from(
    intention: &Intention,
    (start, end): (f64, f64),
    set: &BehaviorSet,
    line: &Expressivity,
    existing: &[&Signal],
    draw: &mut dyn Draw,
) -> Result<Vec<Signal>, String> {
    // I) The candidate combinations (`:150-182`): each item kept by the draw on its modality's OAC, and only if its
    // modality still has a hole as long as its shortest shape. Holes are computed once per modality.
    let mut holes: HashMap<String, Vec<Hole>> = HashMap::new();
    let mut candidates: Vec<&[usize]> = Vec::new();
    for combination in &set.combinations {
        let mut activable = true;
        for &i in combination {
            if !activable {
                break;
            }
            let item = &set.signals[i];
            let oac = parameter(line, &item.modality, "OAC")?.value_in(0.0, 1.0);
            activable = draw.keep(&intention.id, combination, set, oac);
            if activable {
                let list = holes
                    .entry(item.modality.clone())
                    .or_insert_with(|| holes_of(&item.modality, (start, end), existing));
                activable = max_hole(list).is_some_and(|h| h.end - h.start >= item.min_duration);
            }
        }
        if activable {
            candidates.push(combination);
        }
    }
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    // II-1) The multiplicity (`:199-225`): the number of items, from the importance between the smallest and the
    // largest candidate; if no candidate has it, one more or one less, always in the same direction.
    let min = candidates.iter().map(|c| c.len()).min().unwrap_or(0) as i64;
    let max = candidates.iter().map(|c| c.len()).max().unwrap_or(0) as i64;
    let selected = (min as f64 + (max - min) as f64 * intention.importance) as i64;
    if selected < min || selected > max {
        return Err(format!(
            "{}: multiplicity {selected} outside [{min}, {max}] (importance {}): Java would loop forever",
            intention.id, intention.importance
        ));
    }
    let mut looking = selected;
    let mut counter = 0;
    while counter == 0 {
        counter = candidates
            .iter()
            .filter(|c| c.len() as i64 == looking)
            .count();
        if counter == 0 {
            looking += if max - selected < selected - min {
                1
            } else {
                -1
            };
        }
    }

    // II-2) Preference (`:227-247`): the combinations whose summed preference is within 0.1 of the best so far.
    let mut kept: Vec<&[usize]> = Vec::new();
    let mut best = 0.0;
    for combination in candidates.iter().filter(|c| c.len() as i64 == looking) {
        let mut preference = 0.0;
        for &i in combination.iter() {
            preference += parameter(line, &set.signals[i].modality, "preference")?.value;
        }
        if preference - best > 0.1 {
            counter = 1;
            kept.clear();
            best = preference;
            kept.push(combination);
        } else if (preference - best).abs() <= 0.1 {
            counter += 1;
            kept.push(combination);
        }
    }
    // II-3) Java draws among `counter`, which equals `kept.len()` unless the first combination's preference is at most
    // 0.1; it then may pick past the list and throw (`:253`, known bug).
    if counter != kept.len() {
        return Err(format!(
            "{}: Java would draw among {counter} combinations for {} (known bug)",
            intention.id,
            kept.len()
        ));
    }
    let chosen = kept[draw.combination(&intention.id, &kept, set)];

    // III) The signals (`:255-318`): ids by position, a shape fitting the largest hole, intensity and expressivity,
    // then the timing by value at the start of that hole.
    let intensity = match intention.body {
        Body::Emotion { intensity } | Body::Certainty { intensity } => intensity,
        _ => 1.0,
    };
    let mut signals = Vec::new();
    for (position, &i) in chosen.iter().enumerate() {
        let item = &set.signals[i];
        let id = format!("{}_{position}", intention.id);
        let Some(modality) = Modality::of_item(&item.modality) else {
            continue;
        };
        let hole = holes
            .get(&item.modality)
            .and_then(|list| max_hole(list))
            .ok_or_else(|| {
                format!("{id}: no hole for {}", item.modality) // a candidate always has one
            })?;
        let Some(shape) = draw.shape(&id, item, hole.end - hole.start) else {
            continue;
        };
        let shape = &item.shapes[shape];
        let value =
            |name: &str| parameter(line, &item.modality, name).map(|p| p.value_in(-1.0, 1.0));
        let expressive = Expressive {
            intensity,
            spc: value("SPC")?,
            tmp: value("TMP")?,
            fld: value("FLD")?,
            pwr: value("PWR")?,
            rep: value("REP")?,
        };
        let begin = hole.start;
        let finish = if shape.max > hole.end - hole.start {
            hole.end
        } else {
            hole.start + shape.max
        };
        let mut signal = Signal {
            id,
            modality,
            lexeme: shape.name.clone(),
            start: None,
            end: None,
            ready: None,
            relax: None,
            expressive,
            target: None,
            audio: None,
        };
        if modality == Modality::Gesture && stroke_timed(&shape.name) {
            signal.ready = Some(begin);
            signal.relax = Some(finish);
        } else {
            signal.start = Some(begin);
            signal.end = Some(finish);
        }
        signals.push(signal);
    }
    Ok(signals)
}

/// `SignalProvider.getBegining`/`getEnding`: a gesture whose reference has a category (before `=`) other than
/// `ADJECTIVALS` is timed by `ready`/`relax`. The lexicon writes `adjectival=`, so those are too.
fn stroke_timed(reference: &str) -> bool {
    reference
        .split_once('=')
        .is_some_and(|(category, _)| !same_ignoring_case(category.trim(), "ADJECTIVALS"))
}

/// `DynamicLine.getParameter`; missing, Java throws a `NullPointerException` and the request is lost.
fn parameter<'a>(
    line: &'a Expressivity,
    modality: &str,
    name: &str,
) -> Result<&'a Parameter, String> {
    line.parameter(modality, name)
        .ok_or_else(|| format!("the baseline has no {name} for modality {modality:?}"))
}

/// The free holes of `modality` in `[start, end]`: the existing signals of the same modality cut it
/// (`SignalProvider.hasSameModality`: a face never does).
fn holes_of(modality: &str, (start, end): (f64, f64), existing: &[&Signal]) -> Vec<Hole> {
    let main = main_modality(modality);
    let mut holes = vec![Hole { start, end }];
    for signal in existing {
        let same =
            signal.modality != Modality::Face && same_ignoring_case(signal.modality.name(), main);
        if same {
            holes = find_holes(&holes, signal.start_value(), signal.end_value());
        }
    }
    holes
}

/// `findHoles` (`:337-352`), as written.
fn find_holes(old: &[Hole], start: f64, end: f64) -> Vec<Hole> {
    let mut holes = Vec::new();
    for h in old {
        if start > h.start && start < h.end {
            holes.push(Hole {
                start: h.start,
                end: start,
            });
        }
        if end > h.start && end < h.end {
            holes.push(Hole {
                start: end,
                end: h.end,
            });
        }
        if end < h.start || start > h.end {
            holes.push(*h);
        }
    }
    holes
}

/// `findMaximumHole`: the first longest hole of positive length.
fn max_hole(holes: &[Hole]) -> Option<Hole> {
    let mut longest = 0.0;
    let mut found = None;
    for h in holes {
        if h.end - h.start > longest {
            longest = h.end - h.start;
            found = Some(*h);
        }
    }
    found
}
