//! The face of a model that listens, MODIFF_VQ: a line of text per frame, and the action units it makes.

use crate::face::units::{ActionUnits, Side};

/// The units of a line, in its order, behind its time.
pub const UNITS: [usize; 17] = [1, 2, 4, 5, 6, 7, 9, 10, 12, 14, 15, 17, 20, 23, 25, 26, 45];

/// How much of a value received goes into the one shown; the rest is the value before.
const NEW: f64 = 0.05;

/// The smoothed value of each unit, for as long as the core runs.
#[derive(Debug, Clone)]
pub struct Listening {
    /// Whether each of [`UNITS`] moves her face.
    chosen: [bool; UNITS.len()],
    shown: [f64; UNITS.len()],
}

impl Listening {
    /// One whose face has only the units `chosen`, of [`UNITS`].
    pub fn new(chosen: &[usize]) -> Listening {
        Listening {
            chosen: UNITS.map(|unit| chosen.contains(&unit)),
            shown: [0.0; UNITS.len()],
        }
    }

    /// The units after one line of the model. A field that is not a plain decimal number leaves its unit out. An
    /// error, and nothing changed, if the line has too few fields or does not begin with a time.
    pub fn read(&mut self, line: &str) -> Result<ActionUnits, String> {
        let fields: Vec<&str> = line.split(',').collect();
        let time = fields[0].trim();
        let Some(values) = fields.get(1..=UNITS.len()) else {
            let count = UNITS.len() + 1;
            return Err(format!("{} fields instead of {count}", fields.len()));
        };
        if !time.parse().is_ok_and(f64::is_finite) {
            return Err(format!("no time: {time:?}"));
        }
        let mut units = ActionUnits::default();
        for (i, value) in values.iter().enumerate() {
            if let (true, Some(value)) = (self.chosen[i], decimal(value)) {
                self.shown[i] = NEW * value + (1.0 - NEW) * self.shown[i];
                units.put(UNITS[i], Side::Right, self.shown[i]);
                units.put(UNITS[i], Side::Left, self.shown[i]);
            }
        }
        Ok(units)
    }
}

/// `isNumeric`: `[-+ ]?\d*\.?\d+`.
fn decimal(text: &str) -> Option<f64> {
    let digits = text.strip_prefix(['-', '+', ' ']).unwrap_or(text);
    let (whole, fraction) = digits.split_once('.').unwrap_or(("", digits));
    let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let is_decimal = all_digits(whole) && all_digits(fraction) && !fraction.is_empty();
    is_decimal.then(|| text.trim_start().parse().ok()).flatten()
}
