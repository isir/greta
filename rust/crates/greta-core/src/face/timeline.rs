//! The action units of the session over time (`AUAPFrameInterpolator.java`): keys on frames, a new request blended into
//! those that are there.

use super::units::ActionUnits;

#[derive(Debug, Clone)]
struct Key {
    frame: i32,
    units: ActionUnits,
    /// The request that brought the key.
    request: Option<String>,
}

/// How far ahead of the clock a `replace` takes the face it goes to neutral from (`frameDelay`), and has it there
/// (`RESET_DURATION_IN_FRAME_NUM`).
const TAKEN: i32 = 5;
const NEUTRAL: i32 = 10;

/// Keys in the order of their frames, at most one a frame.
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    keys: Vec<Key>,
}

impl Timeline {
    /// Adds the keys of a request (`blendSegment`): where they overlap those that are there, both get the greatest
    /// value of each unit. A key on the frame of another one goes into it, which keeps its request.
    pub fn blend(&mut self, mut keys: Vec<(i32, ActionUnits)>, request: Option<&str>) {
        keys.sort_by_key(|(frame, _)| *frame);
        let mixed: Vec<_> = keys
            .iter()
            .map(|(frame, units)| {
                let mut there = self.at(*frame);
                there.raise(units);
                (*frame, there)
            })
            .collect();
        for key in &mut self.keys {
            // The new keys around this one: the first at or after it, else the last, and the one before that.
            let next = keys.partition_point(|(frame, _)| *frame < key.frame);
            if let (Some(before), Some(after)) = (next.checked_sub(1), keys.get(next)) {
                let (from, units) = &keys[before];
                key.units
                    .raise(&between((*from, units), (after.0, &after.1), key.frame));
            }
        }
        for (frame, units) in mixed {
            match self.keys.binary_search_by_key(&frame, |key| key.frame) {
                Ok(same) => self.keys[same].units.raise(&units),
                Err(place) => {
                    let request = request.map(str::to_string);
                    let key = Key {
                        frame,
                        units,
                        request,
                    };
                    self.keys.insert(place, key);
                }
            }
        }
    }

    /// The keys of a request in place of all that are there (`FaceKeyframePerformer.updateAUs`): the face that they
    /// would show goes to neutral, and the new ones are blended into that. `now` is the number of the frame at the
    /// clock. The way to neutral is the new request's; in Java it is nobody's.
    pub fn replace(&mut self, now: i32, keys: Vec<(i32, ActionUnits)>, request: &str) {
        let shown = self.at(now + TAKEN);
        self.keys.clear();
        if shown.is_empty() && keys.is_empty() {
            return;
        }
        let mut neutral = ActionUnits::default();
        for slot in 0..ActionUnits::SLOTS {
            if shown.marked(slot).is_some() {
                neutral.apply(slot, 0);
            }
        }
        let away = vec![(now + TAKEN, shown), (now + NEUTRAL, neutral)];
        self.blend(away, Some(request));
        self.blend(keys, Some(request));
    }

    /// The units at `frame`, and their request; `None` after the last key. Between the keys of two requests there is
    /// none. Each frame is to be read once, in order (`getAUAPFramesWithIdAt`): a unit that the next key does not set
    /// is cleared after it was read, and the keys before the last one past at `now` are forgotten.
    pub fn read(&mut self, frame: i32, now: f64) -> Option<(Option<String>, ActionUnits)> {
        if self.is_over(frame) {
            return None;
        }
        let past = |key: &Key| f64::from(key.frame) < now * 25.0;
        let past = self.keys.iter().take_while(|key| past(key)).count();
        self.keys.drain(..past.saturating_sub(1));

        let next = self.keys.partition_point(|key| key.frame < frame);
        if self.keys[next].frame == frame {
            let key = &self.keys[next];
            return Some((key.request.clone(), key.units.clone()));
        }
        let Some(before) = next.checked_sub(1) else {
            return Some((None, ActionUnits::default()));
        };
        let units = self.at(frame);
        let [first, second] = &mut self.keys[before..=next] else {
            unreachable!()
        };
        first.units.keep(&second.units);
        let same = first.request == second.request;
        Some((first.request.clone().filter(|_| same), units))
    }

    /// Whether there is nothing at `frame` or later (`isEmptyAt`).
    pub fn is_over(&self, frame: i32) -> bool {
        self.keys.last().is_none_or(|key| key.frame < frame)
    }

    /// The units at `frame`: none before the first key and after the last one (`getAUAPFrameAt`).
    fn at(&self, frame: i32) -> ActionUnits {
        let next = self.keys.partition_point(|key| key.frame < frame);
        match (next.checked_sub(1), self.keys.get(next)) {
            (_, Some(key)) if key.frame == frame => key.units.clone(),
            (Some(before), Some(after)) => {
                let before = &self.keys[before];
                between(
                    (before.frame, &before.units),
                    (after.frame, &after.units),
                    frame,
                )
            }
            _ => ActionUnits::default(),
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = (i32, &ActionUnits)> {
        self.keys.iter().map(|key| (key.frame, &key.units))
    }

    /// Takes the keys without any unit away (`cleanEmptyKeys`).
    pub fn drop_empty(&mut self) {
        self.keys.retain(|key| !key.units.is_empty());
    }
}

/// `interpolate`: the units of the second key on the line between the two, from the value of the first key, set or
/// not; the others as the first key has them.
fn between(first: (i32, &ActionUnits), second: (i32, &ActionUnits), frame: i32) -> ActionUnits {
    let mut units = first.1.clone();
    let [from, to, at] = [first.0, second.0, frame].map(f64::from);
    for slot in 0..ActionUnits::SLOTS {
        if let Some(end) = second.1.marked(slot) {
            let (start, end) = (f64::from(first.1.value(slot)), f64::from(end));
            let value = if from == to {
                start
            } else {
                (at - from) / (to - from) * (end - start) + start
            };
            units.apply(slot, value as i32);
        }
    }
    units
}
