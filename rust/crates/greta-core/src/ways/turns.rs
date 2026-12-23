//! What the turn manager makes her do: a model says one word for it.

use std::path::Path;

use crate::character::Language;
use crate::draw::RandomDraw;
use crate::fml::{Document, Intention, parse_with_bml};
use crate::signals::Signal;
use crate::xml::read_declared;

/// What goes with a word.
#[derive(Debug, Clone)]
pub enum Turn {
    Nothing,
    Nod {
        name: String,
        heads: Vec<Signal>,
    },
    Say {
        name: String,
        intentions: Vec<Intention>,
    },
    /// She stops, if she speaks.
    Silence,
    Unknown,
}

/// The documents that go with the words, each with the name of its file.
#[derive(Debug)]
pub struct Turns {
    nods: Vec<(&'static str, String, Vec<Signal>)>,
    continuer: Choice,
    assessment: Choice,
    draw: RandomDraw,
}

/// Documents of which one is drawn.
#[derive(Debug)]
struct Choice {
    documents: Vec<(String, Vec<Intention>)>,
    weights: Vec<f64>,
}

/// The nods, by the word of the model.
const NODS: [(&str, &str); 3] = [
    ("shortNod", "woz_nod_short"),
    ("longNod", "woz_nod_long"),
    ("longNodTwice", "woz_nod_long_twice"),
];
const NODS_IN: &str = "Examples/DemoEN/backchannel";
/// The French ones, whatever her language is, as in Java.
const WORDS_IN: &str = "Examples/DemoFR/backchannel/verbal_backchannel";

/// How often each word was said in the training data of the model.
const FRENCH: [(&str, f64); 12] = [
    ("continuer_oui", 953.0),
    ("continuer_ouais", 931.0),
    ("continuer_ok", 516.0),
    ("continuer_tresbien", 258.0),
    ("continuer_hmm", 191.0),
    ("continuer_daccord", 182.0),
    ("assessment_ah", 225.0),
    ("assessment_super", 18.0),
    ("assessment_oh", 13.0),
    ("assessment_genial", 10.0),
    ("assessment_incroyable", 4.0),
    ("assessment_cestfou", 4.0),
];

impl Turns {
    /// Reads the documents under `bin`; an error names the one that cannot be used.
    pub fn load(bin: &Path, language: Language, draw: RandomDraw) -> Result<Turns, String> {
        let nod = |(word, name): (&'static str, &str)| {
            let path = bin.join(NODS_IN).join(format!("{name}.xml"));
            let Document { intentions, heads } = document(&path)?;
            if heads.is_empty() || !intentions.is_empty() {
                return Err(format!("{}: not a nod", path.display()));
            }
            Ok((word, name.to_string(), heads))
        };
        let words = bin.join(WORDS_IN);
        Ok(Turns {
            nods: NODS.into_iter().map(nod).collect::<Result<_, String>>()?,
            continuer: Choice::load(&words.join("continuer"), language)?,
            assessment: Choice::load(&words.join("assessment"), language)?,
            draw,
        })
    }

    /// What `word` makes her do.
    pub fn word(&mut self, word: &str) -> Turn {
        let choice = match word {
            "nothing" => return Turn::Nothing,
            "turnShift" => return Turn::Silence,
            "continuerBC" => &self.continuer,
            "assessmentBC" => &self.assessment,
            _ => {
                let nod = self.nods.iter().find(|(own, ..)| *own == word);
                return nod.map_or(Turn::Unknown, |(_, name, heads)| Turn::Nod {
                    name: name.clone(),
                    heads: heads.clone(),
                });
            }
        };
        let drawn = weighted(self.draw.next_uniform(), &choice.weights);
        let (name, intentions) = choice.documents[drawn].clone();
        Turn::Say { name, intentions }
    }
}

impl Choice {
    /// The XML files of `folder`, by name, so that a seed draws the same ones on every machine.
    fn load(folder: &Path, language: Language) -> Result<Choice, String> {
        let unreadable = |e: std::io::Error| format!("cannot read {}: {e}", folder.display());
        let mut documents = Vec::new();
        for entry in std::fs::read_dir(folder).map_err(unreadable)? {
            let path = entry.map_err(unreadable)?.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(name) = name.strip_suffix(".xml") else {
                continue;
            };
            let Document { intentions, heads } = document(&path)?;
            if intentions.is_empty() || !heads.is_empty() {
                return Err(format!("{}: not something to say", path.display()));
            }
            documents.push((name.to_string(), intentions));
        }
        if documents.is_empty() {
            return Err(format!("no documents in {}", folder.display()));
        }
        documents.sort_by(|(one, _), (other, _)| one.cmp(other));
        let names: Vec<&str> = documents.iter().map(|(name, _)| name.as_str()).collect();
        let weights = weights(&names, language);
        Ok(Choice { documents, weights })
    }
}

fn document(path: &Path) -> Result<Document, String> {
    parse_with_bml(&read_declared(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// How much each document counts in a draw: for a French character, how often it was said in the training data (1 for a
/// file that is not known), else all alike.
pub fn weights(names: &[&str], language: Language) -> Vec<f64> {
    let weight = |name: &&str| match language {
        Language::En => 1.0,
        Language::Fr => {
            let known = FRENCH.iter().find(|(known, _)| known == name);
            known.map_or(1.0, |(_, weight)| *weight)
        }
    };
    names.iter().map(weight).collect()
}

/// The first whose share, added to those before it, reaches `u`, a number in [0, 1); `weights` need not add up to 1
/// (`TurnManagementModel.weightedRandomIndex`).
pub fn weighted(u: f64, weights: &[f64]) -> usize {
    let all: f64 = weights.iter().sum();
    let mut reached = 0.0;
    let drawn = weights.iter().position(|weight| {
        reached += weight / all;
        u <= reached
    });
    drawn.unwrap_or(weights.len() - 1)
}
