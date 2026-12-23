//! The intention lexicon: behaviour sets, their signal items and shapes (`Lexicon.java`, `BehaviorSet.java`,
//! `SignalItem.java`, `Shape.java`).

use std::collections::HashMap;
use std::path::Path;

use roxmltree::{Document, Node};

use crate::fml::{elements, named, same_ignoring_case};
use crate::xml::{first_child, number, read};

/// One shape of a signal item: a lexeme such as `DOWN_LEFT` or `faceexp=frown`.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub name: String,
    /// Shortest duration in seconds (attribute `min`, default 0).
    pub min: f64,
    /// Longest duration in seconds (attribute `max`, default ∞).
    pub max: f64,
    pub probability: f64,
}

impl Shape {
    /// A shape of probability 1 (`Shape.java:65`).
    pub fn new(name: &str, min: f64, max: f64) -> Shape {
        Shape {
            name: name.to_string(),
            min,
            max,
            probability: 1.0,
        }
    }
}

/// One `<signal>` of a behaviour set: its main shape first, then its alternatives.
#[derive(Debug, Clone, PartialEq)]
pub struct SignalItem {
    pub id: String,
    pub modality: String,
    pub shapes: Vec<Shape>,
    /// Java's `totalProb`, the scale of the shape draw.
    pub total_probability: f64,
    /// The smallest `min` of its shapes (`getMinSignalDuration`).
    pub min_duration: f64,
}

impl SignalItem {
    pub fn new(id: &str, modality: &str, main: Shape) -> SignalItem {
        SignalItem {
            id: id.to_string(),
            modality: modality.to_string(),
            total_probability: main.probability,
            min_duration: main.min,
            shapes: vec![main],
        }
    }

    /// `SignalItem.addAlternative`, with its arithmetic in the same order: the main shape gives up `probability`
    /// while it has more than that, so that the probabilities still sum to `total_probability`.
    pub fn add_alternative(&mut self, mut shape: Shape, probability: f64) {
        shape.probability = probability;
        let main = self.shapes[0].probability;
        self.total_probability += probability - main;
        self.shapes[0].probability = main - if main > probability { probability } else { 0.0 };
        self.total_probability += self.shapes[0].probability;
        if shape.min < self.min_duration {
            self.min_duration = shape.min;
        }
        self.shapes.push(shape);
    }
}

/// A behaviour set of type `simple` and its candidate combinations of signal items (indices into `signals`).
#[derive(Debug, Clone, PartialEq)]
pub struct BehaviorSet {
    pub name: String,
    pub signals: Vec<SignalItem>,
    pub combinations: Vec<Vec<usize>>,
}

impl BehaviorSet {
    /// Every non-empty combination of `signals`, in `BehaviorSet.add`'s order: adding an item appends it alone, then
    /// to each combination made before it.
    pub fn new(name: &str, signals: Vec<SignalItem>) -> BehaviorSet {
        let mut combinations: Vec<Vec<usize>> = Vec::new();
        for item in 0..signals.len() {
            let before = combinations.len();
            combinations.push(vec![item]);
            for c in 0..before {
                let mut combination = combinations[c].clone();
                combination.push(item);
                combinations.push(combination);
            }
        }
        BehaviorSet {
            name: name.to_string(),
            signals,
            combinations,
        }
    }

    /// `BehaviorSet.ifThen`: removes each combination where the presence of `first` is `present1` and the presence
    /// of `second` is not `present2` (ids compared ignoring case; `second` is not tested once `first` matched).
    fn remove_where(&mut self, first: &str, second: Option<&str>, present1: bool, present2: bool) {
        let signals = &self.signals;
        self.combinations.retain(|combination| {
            let (mut has_first, mut has_second) = (false, false);
            for &i in combination {
                let id = &signals[i].id;
                if same_ignoring_case(id, first) {
                    has_first = true;
                } else if second.is_some_and(|second| same_ignoring_case(id, second)) {
                    has_second = true;
                }
            }
            !(has_first == present1 && has_second != present2)
        });
    }
}

/// The character's lexicon over the default one (`ParameterSet.get`): a set is looked for in the first, then in the
/// second. Only sets of type `simple` are kept: the others (`mse`) are read by `MSESelector` only, which never takes an
/// intention.
#[derive(Debug, Clone)]
pub struct Lexicon {
    current: Option<HashMap<String, BehaviorSet>>,
    default: HashMap<String, BehaviorSet>,
}

impl Lexicon {
    /// Reads `current` (the character's `LEXICON`) and `default` (`default.ini`'s); the same path, case ignored, is
    /// read once (`ParameterSet.isDefaultDefinition`).
    pub fn load(current: &Path, default: &Path) -> Result<Lexicon, String> {
        let same = same_ignoring_case(&current.to_string_lossy(), &default.to_string_lossy());
        Ok(Lexicon {
            current: if same {
                None
            } else {
                Some(read_sets(current)?)
            },
            default: read_sets(default)?,
        })
    }

    /// `Lexicon.fromIntentionToBehaviorSet` for type `simple`: `name-kind`, then `name-*`; names ignore case.
    pub fn get(&self, name: &str, kind: &str) -> Option<&BehaviorSet> {
        self.find(&format!("{name}-{kind}"))
            .or_else(|| self.find(&format!("{name}-*")))
    }

    fn find(&self, key: &str) -> Option<&BehaviorSet> {
        let key = key.to_uppercase();
        self.current
            .as_ref()
            .and_then(|sets| sets.get(&key))
            .or_else(|| self.default.get(&key))
    }
}

/// `Lexicon.load`: the sets of one file, by upper-case name; a later set of the same name replaces the earlier one
/// (`Definition.addParameter`); a set without `<signals>` is skipped.
fn read_sets(path: &Path) -> Result<HashMap<String, BehaviorSet>, String> {
    let text = read(path)?;
    let document = Document::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut sets = HashMap::new();
    for node in elements(document.root_element()).filter(|node| named(*node, "behaviorset")) {
        let kind = node.attribute("type").unwrap_or("simple");
        if !same_ignoring_case(kind, "simple") {
            continue;
        }
        let Some(signals) = first_child(node, "signals") else {
            continue;
        };
        let name = node.attribute("name").unwrap_or("");
        let set = read_set(name, node, signals)
            .map_err(|e| format!("{}: {name}: {e}", path.display()))?;
        sets.insert(name.to_uppercase(), set);
    }
    Ok(sets)
}

fn read_set(name: &str, node: Node, signals: Node) -> Result<BehaviorSet, String> {
    let mut items = Vec::new();
    for signal in elements(signals).filter(|signal| named(*signal, "signal")) {
        let mut item = SignalItem::new(
            signal.attribute("id").unwrap_or(""),
            signal.attribute("modality").unwrap_or(""),
            read_shape(signal)?,
        );
        for alternative in elements(signal).filter(|alternative| named(*alternative, "alternative"))
        {
            let probability = number(alternative, "probability")?.ok_or_else(|| {
                format!(
                    "alternative {:?} has no probability",
                    alternative.attribute("name")
                )
            })?;
            item.add_alternative(read_shape(alternative)?, probability);
        }
        items.push(item);
    }
    let mut set = BehaviorSet::new(name, items);
    if let Some(constraints) = first_child(node, "constraints") {
        if let Some(core) = first_child(constraints, "core") {
            for item in elements(core).filter(|item| named(*item, "item")) {
                set.remove_where(item.attribute("id").unwrap_or(""), None, false, true);
            }
        }
        if let Some(rules) = first_child(constraints, "rules") {
            for implication in elements(rules).filter(|rule| named(*rule, "implication")) {
                let Some(if_present) = first_child(implication, "ifpresent") else {
                    continue;
                };
                let first = if_present.attribute("id").unwrap_or("");
                for then in elements(implication) {
                    let second = then.attribute("id").unwrap_or("");
                    if named(then, "thenpresent") {
                        set.remove_where(first, Some(second), true, true);
                    } else if named(then, "thennotpresent") {
                        set.remove_where(first, Some(second), true, false);
                    }
                }
            }
        }
    }
    Ok(set)
}

fn read_shape(node: Node) -> Result<Shape, String> {
    Ok(Shape::new(
        node.attribute("name").unwrap_or(""),
        number(node, "min")?.unwrap_or(0.0),
        number(node, "max")?.unwrap_or(f64::INFINITY),
    ))
}
