//! The face of a model under that of a request (`FaceBlender.blend`).

use super::units::Fap;

/// Those that both faces show; the others are the listening face's alone, set or not: the jaw, the mouth and the lips.
const SHARED: [std::ops::RangeInclusive<usize>; 4] = [14..=15, 18..=40, 43..=50, 64..=68];
/// The eyelids, which take the greater value: half a blink would be none.
const EYELIDS: std::ops::RangeInclusive<usize> = 19..=22;

/// The listening face, with what the one asked for by a request shows beside it: half of each where both are set.
pub fn blend(listening: &Fap, asked: &Fap) -> Fap {
    let mut blended = *listening;
    for fap in SHARED.into_iter().flatten() {
        blended[fap] = match (listening[fap], asked[fap]) {
            (Some(one), Some(other)) if EYELIDS.contains(&fap) => Some(one.max(other)),
            (Some(one), Some(other)) => {
                Some((f64::from(one) * 0.5 + f64::from(other) * 0.5) as i32)
            }
            (one, other) => one.or(other),
        };
    }
    blended
}
