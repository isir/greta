//! Expressivity: the baseline of a character and the qualifiers that modify it for an intention (`BaseLine`,
//! `EngineParameterSetOfSet`, `DynamicLine`, `BehaviorQualityComputer`).

use std::collections::HashMap;
use std::path::Path;

use roxmltree::{Document, Node};

use crate::fml::{elements, same_ignoring_case};
use crate::xml::{first_child, first_text, number, read};

/// One engine parameter (`EngineParameter.java`).
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
}

impl Parameter {
    /// `EngineParameter.getValueIn` (`Functions.changeInterval`): the value moved from `[self.min, self.max]` to
    /// `[min, max]`.
    pub fn value_in(&self, min: f64, max: f64) -> f64 {
        if self.min == self.max {
            min
        } else {
            (self.value - self.min) / (self.max - self.min) * (max - min) + min
        }
    }
}

/// Parameters by modality (Java's `DynamicLine`): `preference`, `OAC`, `SPC`, `TMP`, `FLD`, `PWR`, `REP`.
#[derive(Debug, Clone, PartialEq)]
pub struct Expressivity {
    pub modalities: Vec<(String, Vec<Parameter>)>,
}

impl Expressivity {
    /// The baseline: for each modality, the parameters of `current` (the character's `BASELINE`), then those of
    /// `default` (`default.ini`'s) that `current` does not have (`ParameterSet.getAll`); modalities in the order the
    /// files first name them, `default` first (`EngineParameterSetOfSet`).
    pub fn load_baseline(current: &Path, default: &Path) -> Result<Expressivity, String> {
        let default_sets = read_baseline(default)?;
        let current_sets =
            if same_ignoring_case(&current.to_string_lossy(), &default.to_string_lossy()) {
                Vec::new()
            } else {
                read_baseline(current)?
            };
        let mut modalities: Vec<(String, Vec<Parameter>)> = Vec::new();
        for (name, _) in default_sets.iter().chain(current_sets.iter()) {
            if modalities
                .iter()
                .any(|(known, _)| same_ignoring_case(known, name))
            {
                continue;
            }
            let find = |sets: &[(String, Vec<Parameter>)]| {
                sets.iter()
                    .find(|(set, _)| same_ignoring_case(set, name))
                    .map(|(_, p)| p.clone())
                    .unwrap_or_default()
            };
            let mut parameters = find(&current_sets);
            for parameter in find(&default_sets) {
                if !parameters
                    .iter()
                    .any(|p| same_ignoring_case(&p.name, &parameter.name))
                {
                    parameters.push(parameter);
                }
            }
            modalities.push((name.clone(), parameters));
        }
        Ok(Expressivity { modalities })
    }

    /// `DynamicLine.getParameter`: the modality exactly (a `HashMap` key), the parameter name ignoring case.
    pub fn parameter(&self, modality: &str, name: &str) -> Option<&Parameter> {
        let (_, parameters) = self.modalities.iter().find(|(m, _)| m == modality)?;
        parameters
            .iter()
            .find(|p| same_ignoring_case(&p.name, name))
    }

    fn parameter_mut(&mut self, modality: &str, name: &str) -> Option<&mut Parameter> {
        let (_, parameters) = self.modalities.iter_mut().find(|(m, _)| m == modality)?;
        parameters
            .iter_mut()
            .find(|p| same_ignoring_case(&p.name, name))
    }
}

/// `EngineParameterSetOfSet.load`: each child of the root is a set named by `name`; each of its children a parameter
/// (`value`; `min` 0 and `max` 1 by default); a parameter or set named twice is merged, the later values winning.
fn read_baseline(path: &Path) -> Result<Vec<(String, Vec<Parameter>)>, String> {
    let text = read(path)?;
    let document = Document::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut sets: Vec<(String, Vec<Parameter>)> = Vec::new();
    for set in elements(document.root_element()) {
        let name = set.attribute("name").unwrap_or("").to_string();
        let index = match sets
            .iter()
            .position(|(known, _)| same_ignoring_case(known, &name))
        {
            Some(index) => index,
            None => {
                sets.push((name, Vec::new()));
                sets.len() - 1
            }
        };
        for node in elements(set) {
            let parameter = read_parameter(node).map_err(|e| format!("{}: {e}", path.display()))?;
            let parameters = &mut sets[index].1;
            match parameters
                .iter_mut()
                .find(|p| same_ignoring_case(&p.name, &parameter.name))
            {
                Some(known) => {
                    *known = Parameter {
                        name: known.name.clone(),
                        ..parameter
                    }
                }
                None => parameters.push(parameter),
            }
        }
    }
    Ok(sets)
}

fn read_parameter(node: Node) -> Result<Parameter, String> {
    let name = node.attribute("name").unwrap_or("");
    let lower = name.to_lowercase();
    if lower.ends_with(".value") || lower.ends_with(".min") || lower.ends_with(".max") {
        return Err(format!(
            "parameter {name}: the old .value/.min/.max syntax is not supported"
        ));
    }
    Ok(Parameter {
        name: name.to_string(),
        value: number(node, "value")?.ok_or_else(|| format!("parameter {name} has no value"))?,
        min: number(node, "min")?.unwrap_or(0.0),
        max: number(node, "max")?.unwrap_or(1.0),
    })
}

/// An operand of a modulation (`Modulation.setOperand*`): a number, or `<modality>.<parameter>.<value|min|max>`.
#[derive(Debug, Clone, PartialEq)]
enum Operand {
    Number(f64),
    /// Also an operand that is absent or names nothing: it then reads as 0 (op1, op3) or the importance (op2).
    Parameter {
        modality: String,
        attribute: String,
    },
}

impl Operand {
    fn parse(text: &str) -> Operand {
        match text.parse() {
            Ok(number) => Operand::Number(number),
            Err(_) => {
                let (modality, attribute) = text.split_once('.').unwrap_or(("", ""));
                Operand::Parameter {
                    modality: modality.to_string(),
                    attribute: attribute.to_string(),
                }
            }
        }
    }

    fn absent() -> Operand {
        Operand::Parameter {
            modality: String::new(),
            attribute: String::new(),
        }
    }
}

/// One `<modulation>`: `destination.parameter = operator(op1, op2, op3)`.
#[derive(Debug, Clone, PartialEq)]
struct Modulation {
    modality: String,
    attribute: String,
    operator: String,
    operands: [Operand; 3],
}

/// The behaviour qualifiers of `behaviorqualifiers.xml`, by upper-case name, over the default file's.
#[derive(Debug, Clone)]
pub struct Qualifiers {
    current: Option<HashMap<String, Vec<Modulation>>>,
    default: HashMap<String, Vec<Modulation>>,
}

impl Qualifiers {
    /// Reads `current` (the character's `QUALIFIERS`) over `default` (`default.ini`'s); the same path is read once.
    pub fn load(current: &Path, default: &Path) -> Result<Qualifiers, String> {
        let same = same_ignoring_case(&current.to_string_lossy(), &default.to_string_lossy());
        Ok(Qualifiers {
            current: if same {
                None
            } else {
                Some(read_qualifiers(current)?)
            },
            default: read_qualifiers(default)?,
        })
    }

    /// `BehaviorQualityComputer.computeDynamicline`: `base` modified by the qualifier `name-kind`, else `name-*`
    /// (none: `base` as it is). `importance` is the intention's, used when op2 names nothing. Modulations are applied
    /// modality by modality, each in file order; Java takes the modalities in `HashMap` order, which only matters if
    /// a modulation reads another modality's parameter (none does in `behaviorqualifiers.xml`, checked 2026-12-21).
    pub fn apply(
        &self,
        base: &Expressivity,
        name: &str,
        kind: &str,
        importance: f64,
    ) -> Expressivity {
        let mut line = base.clone();
        let Some(modulations) = self
            .find(&format!("{name}-{kind}"))
            .or_else(|| self.find(&format!("{name}-*")))
        else {
            return line;
        };
        let mut order: Vec<&str> = Vec::new();
        for modulation in modulations {
            if !order.contains(&modulation.modality.as_str()) {
                order.push(&modulation.modality);
            }
        }
        for modality in order {
            for modulation in modulations.iter().filter(|m| m.modality == modality) {
                let Some(base_value) = get_field(&line, modality, &modulation.attribute) else {
                    continue;
                };
                let [op1, op2, op3] = &modulation.operands;
                let op1 = value_of(&line, op1).unwrap_or(0.0);
                let op2 = value_of(&line, op2).unwrap_or(importance);
                let op3 = value_of(&line, op3).unwrap_or(0.0);
                let value = compute(base_value, &modulation.operator, op1, op2, op3);
                set_field(&mut line, modality, &modulation.attribute, value);
            }
        }
        line
    }

    fn find(&self, name: &str) -> Option<&Vec<Modulation>> {
        let key = name.to_uppercase();
        self.current
            .as_ref()
            .and_then(|q| q.get(&key))
            .or_else(|| self.default.get(&key))
    }
}

fn value_of(line: &Expressivity, operand: &Operand) -> Option<f64> {
    match operand {
        Operand::Number(number) => Some(*number),
        Operand::Parameter {
            modality,
            attribute,
        } => get_field(line, modality, attribute),
    }
}

/// Which field `<parameter>.<value|min|max>` names (`getAdaptor`); `None` without a known suffix.
fn adaptor(attribute: &str) -> Option<(&str, &str)> {
    let mut parts: Vec<&str> = attribute.split('.').collect();
    while parts.len() > 1 && parts.last() == Some(&"") {
        parts.pop();
    }
    let field = *parts.get(1)?;
    ["value", "min", "max"]
        .into_iter()
        .find(|f| same_ignoring_case(f, field))
        .map(|f| (parts[0], f))
}

fn get_field(line: &Expressivity, modality: &str, attribute: &str) -> Option<f64> {
    let (name, field) = adaptor(attribute)?;
    let parameter = line.parameter(modality, name)?;
    Some(match field {
        "value" => parameter.value,
        "min" => parameter.min,
        _ => parameter.max,
    })
}

fn set_field(line: &mut Expressivity, modality: &str, attribute: &str, value: f64) {
    let Some((name, field)) = adaptor(attribute) else {
        return;
    };
    let Some(parameter) = line.parameter_mut(modality, name) else {
        return;
    };
    match field {
        "value" => parameter.value = value,
        "min" => parameter.min = value,
        _ => parameter.max = value,
    }
}

/// `BehaviorQualityComputer.computeOperation`; an unknown operator keeps the value.
fn compute(base: f64, operator: &str, op1: f64, op2: f64, op3: f64) -> f64 {
    match operator.to_uppercase().as_str() {
        "VAL" => op1,
        "ADD" => op1 + op2,
        "SUB" => op1 - op2,
        "MUL" => op1 * op2,
        "DIV" => op1 / op2,
        "REL" => op1 + (op2 - op1) * op3,
        "LIM" if base > op2 => op2,
        "LIM" if base < op1 => op1,
        "LIM" => base,
        "INTENSIFY" => op1 * (op2 * 2.0),
        _ => base,
    }
}

/// `BehaviorQualityComputer.load`: each child of the root is a qualifier named by `name`; each of its children a
/// modulation; one without `destination`, or without an op1, is skipped.
fn read_qualifiers(path: &Path) -> Result<HashMap<String, Vec<Modulation>>, String> {
    let text = read(path)?;
    let document = Document::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut qualifiers = HashMap::new();
    for rule in elements(document.root_element()) {
        let name = rule.attribute("name").unwrap_or("");
        let mut modulations = Vec::new();
        for node in elements(rule) {
            if let Some(modulation) = read_modulation(node)
                .map_err(|e| format!("{}: qualifier {name}: {e}", path.display()))?
            {
                modulations.push(modulation);
            }
        }
        qualifiers.insert(name.to_uppercase(), modulations);
    }
    Ok(qualifiers)
}

fn read_modulation(node: Node) -> Result<Option<Modulation>, String> {
    let Some(destination) = first_child(node, "destination") else {
        return Ok(None);
    };
    let text = |child: Option<Node>, what: &str| -> Result<String, String> {
        child
            .and_then(first_text)
            .map(clean)
            .ok_or_else(|| format!("a modulation has no {what}"))
    };
    let modality = text(Some(destination), "destination")?;
    let attribute = text(first_child(node, "parameter"), "parameter")?;
    let operator = text(first_child(node, "operator"), "operator")?;
    let named_operand = |n: usize| {
        let modality = first_child(node, &format!("op{n}_name"))?;
        let attribute = first_child(node, &format!("op{n}_attribute"))?;
        let joined = format!(
            "{}.{}",
            first_text(modality).unwrap_or(""),
            first_text(attribute).unwrap_or("")
        );
        Some(Operand::parse(&clean(&joined)))
    };
    let value_operand = |n: usize| {
        let value = first_child(node, &format!("op{n}_value"))?;
        Some(Operand::parse(&clean(first_text(value).unwrap_or(""))))
    };
    let Some(op1) = named_operand(1).or_else(|| value_operand(1)) else {
        return Ok(None);
    };
    let op2 = named_operand(2)
        .or_else(|| value_operand(2))
        .unwrap_or_else(Operand::absent);
    let op3 = value_operand(3).unwrap_or_else(Operand::absent);
    Ok(Some(Modulation {
        modality,
        attribute,
        operator,
        operands: [op1, op2, op3],
    }))
}

/// `removeSpacesAndNewlines`.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\n' | '\r' | '\t' | ' '))
        .collect()
}
