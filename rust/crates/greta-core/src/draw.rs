//! The planner's random draws. Java's formulas are the functions [`keeps`], [`picks`] and [`shape_at`] on a uniform
//! number in [0, 1); [`RandomDraw`] feeds them from a seeded source, [`ReplayDraw`] makes the choices a recorded Java
//! run made.

use std::collections::HashMap;
use std::ffi::OsStr;

use crate::fml::same_ignoring_case;
use crate::lexicon::{BehaviorSet, SignalItem};

/// The three choices of `MultimodalSignalSelector`.
pub trait Draw {
    /// Is an item of `combination` (indices into `set.signals`), a candidate for `intention`, kept, given its
    /// modality's OAC (`:157`)?
    fn keep(
        &mut self,
        intention: &str,
        combination: &[usize],
        set: &BehaviorSet,
        probability: f64,
    ) -> bool;
    /// Which of `options` (the combinations whose preference is within 0.1 of the best, `:230-253`) is taken: an
    /// index into `options`.
    fn combination(&mut self, intention: &str, options: &[&[usize]], set: &BehaviorSet) -> usize;
    /// Which shape of `item` signal `signal` gets, given the largest free hole of its modality (`:282`): an index
    /// into `item.shapes`, or `None` (the signal is then dropped).
    fn shape(&mut self, signal: &str, item: &SignalItem, max_hole: f64) -> Option<usize>;
}

/// `Math.random() <= oac` (`MultimodalSignalSelector.java:157`).
pub fn keeps(u: f64, probability: f64) -> bool {
    u <= probability
}

/// `(int)(Math.random() * (double) counter)` (`MultimodalSignalSelector.java:253`).
pub fn picks(u: f64, count: usize) -> usize {
    (u * count as f64) as usize
}

/// `SignalItem.getRandomShape(maxHole)` (`SignalItem.java:160-183`): `u · totalProb` against the cumulative
/// probabilities, main shape first, skipping shapes whose `min` exceeds the hole; then the main shape if it fits.
pub fn shape_at(u: f64, item: &SignalItem, max_hole: f64) -> Option<usize> {
    let choose = u * item.total_probability;
    let mut base = 0.0;
    for (index, shape) in item.shapes.iter().enumerate() {
        if choose < base + shape.probability && shape.min <= max_hole {
            return Some(index);
        }
        base += shape.probability;
    }
    (item.shapes[0].min <= max_hole).then_some(0)
}

/// Java's formulas on SplitMix64 (Vigna), uniform numbers from its top 53 bits.
#[derive(Debug, Clone)]
pub struct RandomDraw {
    state: u64,
}

impl RandomDraw {
    pub fn new(seed: u64) -> RandomDraw {
        RandomDraw { state: seed }
    }

    /// Seeded by `GRETA_CORE_SEED` when it is set, else by the clock; the seed is logged so that a run can be
    /// repeated.
    pub fn from_env() -> Result<RandomDraw, String> {
        let seed = seed_from(std::env::var_os("GRETA_CORE_SEED").as_deref(), || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        })?;
        eprintln!("greta-core: draws seeded with {seed} (GRETA_CORE_SEED)");
        Ok(RandomDraw::new(seed))
    }

    /// A source of its own for `way`, that the same seed repeats too. To be taken before the first draw.
    pub fn apart(&self, way: &str) -> RandomDraw {
        // FNV-1a, which is the same on every machine.
        let mix = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        let way = way.bytes().fold(0xCBF2_9CE4_8422_2325, mix);
        RandomDraw::new(self.state ^ way)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniform number in [0, 1).
    pub fn next_uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}

/// The seed: `value` (decimal) when set and not empty, else `clock()`.
pub fn seed_from(value: Option<&OsStr>, clock: impl FnOnce() -> u64) -> Result<u64, String> {
    match value.filter(|v| !v.is_empty()) {
        Some(value) => {
            let text = value.to_string_lossy();
            text.trim()
                .parse()
                .map_err(|_| format!("GRETA_CORE_SEED is not a number: {text:?}"))
        }
        None => Ok(clock()),
    }
}

impl Draw for RandomDraw {
    fn keep(
        &mut self,
        _intention: &str,
        _combination: &[usize],
        _set: &BehaviorSet,
        probability: f64,
    ) -> bool {
        keeps(self.next_uniform(), probability)
    }

    fn combination(&mut self, _intention: &str, options: &[&[usize]], _set: &BehaviorSet) -> usize {
        picks(self.next_uniform(), options.len())
    }

    fn shape(&mut self, _signal: &str, item: &SignalItem, max_hole: f64) -> Option<usize> {
        shape_at(self.next_uniform(), item, max_hole)
    }
}

/// For the fixture tests: told the shape of each signal a Java run produced, by signal id (`<intention>_<position>`,
/// `MultimodalSignalSelector`'s ids). It keeps an item Java cannot drop (probability 1); one Java can drop only in
/// the recorded combination (the one whose items carry the told shapes at the told positions), so that the
/// candidates are those Java always had plus the recorded one. It takes that combination and the told shapes; a
/// signal it was not told (a gaze, whose shape the BML loses) gets its item's only shape, an intention it was not
/// told its only combination. It panics on a choice it cannot make from what it was told.
#[derive(Debug, Clone)]
pub struct ReplayDraw {
    shapes: HashMap<String, String>,
}

impl ReplayDraw {
    pub fn new(signals: &[(&str, &str)]) -> ReplayDraw {
        ReplayDraw {
            shapes: signals
                .iter()
                .map(|(id, shape)| (id.to_string(), shape.to_string()))
                .collect(),
        }
    }

    /// The told signals of `intention`, as (position, shape).
    fn signals_of(&self, intention: &str) -> Vec<(usize, &str)> {
        self.shapes
            .iter()
            .filter_map(|(id, shape)| {
                let (owner, position) = id.rsplit_once('_')?;
                (owner == intention).then_some((position.parse().ok()?, shape.as_str()))
            })
            .collect()
    }
}

impl ReplayDraw {
    /// Does `combination` carry every told shape of `intention` at its position?
    fn recorded(&self, intention: &str, combination: &[usize], set: &BehaviorSet) -> bool {
        self.signals_of(intention).iter().all(|&(position, shape)| {
            combination
                .get(position)
                .is_some_and(|&item| has_shape(&set.signals[item], shape))
        })
    }
}

fn has_shape(item: &SignalItem, name: &str) -> bool {
    item.shapes
        .iter()
        .any(|shape| same_ignoring_case(&shape.name, name))
}

impl Draw for ReplayDraw {
    fn keep(
        &mut self,
        intention: &str,
        combination: &[usize],
        set: &BehaviorSet,
        probability: f64,
    ) -> bool {
        probability >= 1.0 || self.recorded(intention, combination, set)
    }

    fn combination(&mut self, intention: &str, options: &[&[usize]], set: &BehaviorSet) -> usize {
        if self.signals_of(intention).is_empty() {
            if options.len() == 1 {
                return 0;
            }
            panic!("ReplayDraw: no recorded signal for intention {intention}");
        }
        let matching: Vec<usize> = (0..options.len())
            .filter(|&o| self.recorded(intention, options[o], set))
            .collect();
        let told = self.signals_of(intention);
        match matching.as_slice() {
            [one] => *one,
            _ => panic!(
                "ReplayDraw: {} options match {told:?} for {intention} among {options:?}",
                matching.len()
            ),
        }
    }

    fn shape(&mut self, signal: &str, item: &SignalItem, max_hole: f64) -> Option<usize> {
        let Some(told) = self.shapes.get(signal) else {
            if item.shapes.len() == 1 {
                return shape_at(0.0, item, max_hole);
            }
            panic!("ReplayDraw: no recorded shape for signal {signal}");
        };
        match item
            .shapes
            .iter()
            .position(|shape| same_ignoring_case(&shape.name, told))
        {
            Some(index) => Some(index),
            None => panic!("ReplayDraw: signal {signal} has no shape {told}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_in_draws_for_itself() {
        let first = |draw: &RandomDraw, way: &str| draw.apart(way).next_u64();
        let (one, other) = (RandomDraw::new(1), RandomDraw::new(2));
        assert_eq!(first(&one, "a"), first(&one, "a"));
        assert_ne!(first(&one, "a"), first(&one, "b"));
        assert_ne!(first(&one, "a"), first(&other, "a"));
        assert_ne!(first(&one, "a"), one.clone().next_u64());
    }
}
