//! A character's data, read as the test configuration resolves it (`CharacterManager`, `IniManager`): the
//! character's ini file over `Common/Data/characters/default.ini`, every path relative to `bin/`.

use std::collections::HashMap;
use std::path::Path;

use crate::body::compose::Holds;
use crate::body::data::{BodyData, Files};
use crate::body::frames::FRAMES_PER_SECOND;
use crate::expressivity::{Expressivity, Qualifiers};
use crate::face::lips::{LipModel, LipSettings};
use crate::face::units::{AuLibrary, FaceLibrary};
use crate::gesture::Gestuary;
use crate::lexicon::Lexicon;
use crate::realizer::Libraries;
use crate::spine::SpineLibrary;
use crate::xml::read;

/// The language that the ways into a conversation use, where they know more than one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Fr,
}

/// What the planner, the realizer, the body and the face performers read for one character.
#[derive(Debug, Clone)]
pub struct Character {
    pub lexicon: Lexicon,
    pub baseline: Expressivity,
    pub qualifiers: Qualifiers,
    pub libraries: Libraries,
    pub body: BodyData,
    pub holds: Holds,
    pub units: AuLibrary,
    pub lips: LipModel,
    /// French if her voice for CereProc is, else English.
    pub language: Language,
    /// Her voice for CereProc: its language and name (`CEREPROC_LANG`, `CEREPROC_VOICE`).
    pub cereproc: (String, String),
}

/// The default character (`Greta.ini`, `DEFAULT_CHARACTER`).
const DEFAULT_INI: &str = "Common/Data/characters/default.ini";

impl Character {
    /// Reads `LEXICON`, `BASELINE`, `QUALIFIERS`, `GESTUARY`, `HEADGESTURES`, `TORSOGESTURES`, `FACELIBRARY`,
    /// `AULIBRARY`, `LIP_DATA`, the weights and tensions of the lips, how long an interrupted gesture is held and the
    /// files of the body of `ini` (relative to `bin`, e.g. `Common/Data/characters/Camille_deterministic.ini`), each
    /// falling back to `default.ini`; the default file of each is the one `default.ini` names
    /// (`getDefaultValueString`).
    pub fn load(bin: &Path, ini: &Path) -> Result<Character, String> {
        let own = read_ini(&bin.join(ini))?;
        let default = read_ini(&bin.join(DEFAULT_INI))?;
        let paths = |key: &str| -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
            let fallback = default
                .get(key)
                .ok_or_else(|| format!("{DEFAULT_INI} has no {key}"))?;
            let current = own.get(key).unwrap_or(fallback);
            Ok((bin.join(current), bin.join(fallback)))
        };
        let (lexicon, default_lexicon) = paths("LEXICON")?;
        let (baseline, default_baseline) = paths("BASELINE")?;
        let (qualifiers, default_qualifiers) = paths("QUALIFIERS")?;
        let (gestuary, default_gestuary) = paths("GESTUARY")?;
        let (heads, default_heads) = paths("HEADGESTURES")?;
        let (torsos, default_torsos) = paths("TORSOGESTURES")?;
        let (hand_shapes, default_hand_shapes) = paths("HANDSHAPE_REPOSITORY")?;
        let (faces, default_faces) = paths("FACELIBRARY")?;
        let (units, default_units) = paths("AULIBRARY")?;
        let lip = |key: &str| -> Result<f64, String> {
            let text = own.get(key).or_else(|| default.get(key));
            let text = text.ok_or_else(|| format!("{DEFAULT_INI} has no {key}"))?;
            let value = text.parse();
            value.map_err(|_| format!("{key} is not a number: {text:?}"))
        };
        let lips = LipSettings {
            weights: [
                lip("WEIGHT_ULO")?,
                lip("WEIGHT_LLO")?,
                lip("WEIGHT_JAW")?,
                lip("WEIGHT_LW")?,
                lip("WEIGHT_ULP")?,
                lip("WEIGHT_LLP")?,
                lip("WEIGHT_CR")?,
            ],
            tension_upper: lip("BASETENSIONSUP")? as f32,
            tension_lower: lip("BASETENSIONINF")? as f32,
        };
        // Seconds, none if no file has the key.
        let hold = |key: &str| -> Result<i32, String> {
            let text = own.get(key).or_else(|| default.get(key));
            let Some(text) = text.filter(|text| !text.is_empty()) else {
                return Ok(0);
            };
            let value: Result<f64, _> = text.parse();
            let seconds = value.map_err(|_| format!("{key} is not a number: {text:?}"))?;
            Ok((seconds * FRAMES_PER_SECOND) as i32)
        };
        let holds = Holds {
            hold: hold("INTERRUPTION_GESTURE_HOLD_DUR")?,
            retract: hold("INTERRUPTION_GESTURE_RETRACT_DUR")?,
        };
        // The last is Java's own (`CereProcConstants`).
        let voice = |key: &str, last: &str| {
            let files = [own.get(key), default.get(key)];
            let set = files.into_iter().flatten().find(|value| !value.is_empty());
            set.map_or(last.to_string(), String::clone)
        };
        let cereproc = (
            voice("CEREPROC_LANG", "en-GB"),
            voice("CEREPROC_VOICE", "Sarah"),
        );
        let french = cereproc.0.to_lowercase().starts_with("fr");
        let body = BodyData::load(&Files {
            skeleton: paths("IK_SKELETON")?.0,
            hand_shapes,
            default_hand_shapes,
            head: paths("HEAD_INTERVALS")?.0,
            torso: paths("TORSO_INTERVALS")?.0,
        })?;
        Ok(Character {
            lexicon: Lexicon::load(&lexicon, &default_lexicon)?,
            baseline: Expressivity::load_baseline(&baseline, &default_baseline)?,
            qualifiers: Qualifiers::load(&qualifiers, &default_qualifiers)?,
            libraries: Libraries {
                gestuary: Gestuary::load(&gestuary, &default_gestuary)?,
                heads: SpineLibrary::heads(&heads, &default_heads)?,
                torsos: SpineLibrary::torsos(&torsos, &default_torsos)?,
                head_turns: body.head,
                faces: FaceLibrary::load(&faces, &default_faces)?,
            },
            body,
            holds,
            units: AuLibrary::load(&units, &default_units)?,
            lips: LipModel::load(&paths("LIP_DATA")?.0, &lips)?,
            language: if french { Language::Fr } else { Language::En },
            cereproc,
        })
    }
}

/// `IniManager.load`: trimmed lines; those starting with `//`, `#` or `;` are comments; `KEY = value` with the key
/// upper-cased and both trimmed; a later key replaces an earlier one.
pub(crate) fn read_ini(path: &Path) -> Result<HashMap<String, String>, String> {
    let mut values = HashMap::new();
    for line in read(path)?.lines() {
        let line = line.trim();
        if line.starts_with("//") || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_uppercase();
            if !key.is_empty() {
                values.insert(key, value.trim().to_string());
            }
        }
    }
    Ok(values)
}
