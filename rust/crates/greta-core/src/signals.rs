//! The signals the planner gives the realizer (`greta.core.signals`): one per behaviour, with its timing by value.

use crate::fml::same_ignoring_case;
use crate::speech::Spoken;

/// The kind of a signal (Java's signal classes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modality {
    Speech,
    Head,
    Face,
    Gaze,
    Gesture,
    Torso,
    Laugh,
    Shoulder,
}

impl Modality {
    /// `SignalProvider.create`: the signal a lexicon item of `modality` makes (`face`, `head`, `gaze` compared whole;
    /// `gesture`, `torso`, `shoulder` before a `.`); `None` for anything else. Java also makes a `PointingSignal` for
    /// `pointing`, unreachable here: no baseline has that modality, so its item fails before (`select.rs`).
    pub fn of_item(modality: &str) -> Option<Modality> {
        let main = main_modality(modality);
        [
            ("face", Modality::Face),
            ("head", Modality::Head),
            ("gaze", Modality::Gaze),
        ]
        .into_iter()
        .find(|(name, _)| same_ignoring_case(modality, name))
        .or_else(|| {
            [
                ("gesture", Modality::Gesture),
                ("torso", Modality::Torso),
                ("shoulder", Modality::Shoulder),
            ]
            .into_iter()
            .find(|(name, _)| same_ignoring_case(main, name))
        })
        .map(|(_, m)| m)
    }

    /// Java's `getModality()`.
    pub fn name(self) -> &'static str {
        match self {
            Modality::Speech => "speech",
            Modality::Head => "head",
            Modality::Face => "face",
            Modality::Gaze => "gaze",
            Modality::Gesture => "gesture",
            Modality::Torso => "torso",
            Modality::Laugh => "laugh",
            Modality::Shoulder => "shoulder",
        }
    }
}

/// `SignalProvider.getModalityAndSubmodality`: the part before the `.` of `modality.submodality` (exactly two
/// parts), else the whole.
pub(crate) fn main_modality(modality: &str) -> &str {
    match modality.split('.').collect::<Vec<_>>().as_slice() {
        [main, _] => main,
        _ => modality,
    }
}

/// What `MultimodalSignalSelector` sets on a parametric signal (`:286-302`): the intention's intensity and the
/// expressivity of its modality, each in [-1, 1].
#[derive(Debug, Clone, PartialEq)]
pub struct Expressive {
    pub intensity: f64,
    pub spc: f64,
    pub tmp: f64,
    pub fld: f64,
    pub pwr: f64,
    pub rep: f64,
}

impl Expressive {
    /// A signal that is not parametric (speech, laugh): only an intensity.
    pub fn intensity(intensity: f64) -> Expressive {
        Expressive {
            intensity,
            spc: 0.0,
            tmp: 0.0,
            fld: 0.0,
            pwr: 0.0,
            rep: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// `<intention>_<position>`, or the speech's or the laugh's own id.
    pub id: String,
    pub modality: Modality,
    /// The shape (Java's `reference`), e.g. `DOWN_LEFT`, `faceexp=frown`; empty for speech and laugh.
    pub lexeme: String,
    /// Times in seconds from the start of the request; `None` for a marker without value (Java reads it as 0). A
    /// gesture is timed by `ready`/`relax` unless its category is `ADJECTIVALS` or it has none
    /// (`SignalProvider.getBegining`).
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub ready: Option<f64>,
    pub relax: Option<f64>,
    pub expressive: Expressive,
    /// A gaze's target, from a deictic's `target` (after its `:`).
    pub target: Option<String>,
    /// A speech's audio and marker times.
    pub audio: Option<Spoken>,
}

impl Signal {
    /// `getStart().getValue()`: 0 when the start has no value.
    pub fn start_value(&self) -> f64 {
        self.start.unwrap_or(0.0)
    }

    /// `getEnd().getValue()`: 0 when the end has no value.
    pub fn end_value(&self) -> f64 {
        self.end.unwrap_or(0.0)
    }
}
