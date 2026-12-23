//! FML → intentions (`FMLTranslator.FMLToIntentions`, `Speech.readFromXML`).
//!
//! Parsing only: no time is resolved, nothing is random.
//! Reads what the files of `tests/fml/` and `bin/Examples/` use and answers [`FmlError::Unsupported`] for the rest.

use std::fmt;

use roxmltree::Node;

use crate::mode::Mode;
use crate::signals::{Expressive, Modality, Signal};
use crate::time::TimeRef;

/// One intention given to the planner, in document order.
#[derive(Debug, Clone, PartialEq)]
pub struct Intention {
    pub id: String,
    /// Java's `getName()`: `speech`, `boundary`, `pitchaccent`, `laugh`, `emotion`, or the element name of any other
    /// function.
    pub name: String,
    /// Java's `getType()`: `speech`, the boundary type (`LL`), the accent type (`Hstar`), `laugh`, or the function's
    /// `type` attribute.
    pub kind: String,
    pub start: TimeRef,
    pub end: TimeRef,
    pub importance: f64,
    /// A `deictic`'s `target` attribute (`""` when absent); `None` for every other intention.
    pub target: Option<String>,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Speech(Speech),
    /// A boundary of the speech whose id is `speech`.
    Boundary {
        kind: BoundaryKind,
        speech: String,
    },
    Laugh {
        intensity: f64,
    },
    Emotion {
        intensity: f64,
    },
    Certainty {
        intensity: f64,
    },
    Basic,
}

/// Boundary types of `Boundary.java`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryKind {
    L,
    H,
    LL,
    LH,
    HL,
    HH,
}

impl BoundaryKind {
    /// `Boundary.typeOf`: case ignored; anything else is `LL`.
    pub fn of(text: &str) -> BoundaryKind {
        use BoundaryKind::*;
        [L, H, LL, LH, HL, HH]
            .into_iter()
            .find(|kind| kind.as_str().eq_ignore_ascii_case(text))
            .unwrap_or(LL)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            BoundaryKind::L => "L",
            BoundaryKind::H => "H",
            BoundaryKind::LL => "LL",
            BoundaryKind::LH => "LH",
            BoundaryKind::HL => "HL",
            BoundaryKind::HH => "HH",
        }
    }

    /// Duration in seconds of a boundary without `end` (`Boundary.java:38`).
    pub fn default_duration(self) -> f64 {
        if self == BoundaryKind::L { 0.3 } else { 0.5 }
    }
}

/// The accent types of `PitchAccent.java`: the name the planner sees, and the other one `typeOf` reads.
const ACCENTS: [(&str, &str); 6] = [
    ("Lstar", "L*"),
    ("LstarplusH", "L*+H"),
    ("LplusHstar", "L+H*"),
    ("HstarplusL", "H*+L"),
    ("HplusLstar", "H+L*"),
    ("Hstar", "H*"),
];

/// `PitchAccent.typeOf`: case ignored; anything else is `Hstar`.
fn accent_type(text: &str) -> &'static str {
    ACCENTS
        .into_iter()
        .find(|(name, short)| name.eq_ignore_ascii_case(text) || short.eq_ignore_ascii_case(text))
        .map_or("Hstar", |(name, _)| name)
}

/// How strongly a pitch accent is spoken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    None,
    Reduced,
    Moderate,
    Strong,
}

impl Level {
    /// `PitchAccent.levelOf`: case ignored; anything else is `Moderate`.
    pub fn of(text: &str) -> Level {
        match text.to_ascii_lowercase().as_str() {
            "none" => Level::None,
            "weak" | "reduced" => Level::Reduced,
            "strong" => Level::Strong,
            _ => Level::Moderate,
        }
    }

    /// The `level` of the SSML `<emphasis>` (`PitchAccent.java`, `stringsOfLevels`), with Java's space (known bug,
    /// kept).
    pub fn as_ssml(self) -> &'static str {
        match self {
            Level::None => "none",
            Level::Reduced => " reduced",
            Level::Moderate => "moderate",
            Level::Strong => "strong",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub id: String,
    pub language: String,
    /// Text, time markers, boundaries and pitch accents in speaking order, without Java's implicit `start` and `end`
    /// markers.
    pub parts: Vec<SpeechPart>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpeechPart {
    /// Text, runs of ASCII whitespace collapsed to one space (Java's `\s+`).
    Text(String),
    /// A `<tm id>` time marker.
    Mark(String),
    /// The boundary of this id, placed right after the marker its start names, with the duration in seconds that
    /// the SSML `<break>` gets.
    Boundary { id: String, duration: f64 },
    /// A pitch accent, placed right after the marker its start names: what follows is emphasized, up to the next
    /// accent or the marker `until`.
    Accent { level: Level, until: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FmlError {
    /// Not well-formed XML, or an attribute that should be a number and is not.
    Xml(String),
    /// Valid FML that the core does not play.
    Unsupported(String),
    /// The id of a function without `type` that Java turns into a `null` intention (not an emotion, laugh or
    /// deictic). The request is dropped.
    MissingType(String),
}

impl fmt::Display for FmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FmlError::Xml(message) => write!(f, "invalid FML: {message}"),
            FmlError::Unsupported(message) => write!(f, "FML not supported yet: {message}"),
            FmlError::MissingType(id) => write!(f, "FML function {id} has no type"),
        }
    }
}

impl std::error::Error for FmlError {}

/// What the FML receiver reads on the root element (`CancelableFMLReceiver.java:97-118`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    /// The request id, when the root gives one.
    pub id: Option<String>,
    /// How the request joins those that still play.
    pub mode: Mode,
    /// The other attributes (`name="value"`), which change nothing.
    pub ignored: Vec<String>,
}

/// Reads the root element of an FML document.
pub fn root(xml: &str) -> Result<Root, FmlError> {
    let document = roxmltree::Document::parse(xml).map_err(|e| FmlError::Xml(e.to_string()))?;
    let root = document.root_element();
    let ignored = root
        .attributes()
        .filter(|a| !matches!(a.name(), "id" | "composition" | "reaction_type"))
        .map(|a| format!("{}={:?}", a.name(), a.value()))
        .collect();
    Ok(Root {
        id: root.attribute("id").map(str::to_string),
        mode: Mode::read(
            root.attribute("composition"),
            root.attribute("reaction_type"),
        ),
        ignored,
    })
}

/// An FML document whose BML counts too, as the turn manager and the counsellor read theirs.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub intentions: Vec<Intention>,
    /// The `<head>` elements of the BML.
    pub heads: Vec<Signal>,
}

/// Reads an FML document whose BML may hold movements of the head beside, or rather instead of, a speech. Whatever
/// else is in the BML is [`FmlError::Unsupported`]: the documents that come this way hold nothing else.
pub fn parse_with_bml(xml: &str) -> Result<Document, FmlError> {
    let intentions = parse(xml)?;
    let document = roxmltree::Document::parse(xml).map_err(|e| FmlError::Xml(e.to_string()))?;
    let mut heads = Vec::new();
    let mut speaks = false;
    for bml in elements(document.root_element()).filter(|node| named(*node, "bml")) {
        for element in elements(bml) {
            if named(element, "speech") {
                speaks = true;
            } else if named(element, "head") {
                heads.push(read_head(element)?);
            } else {
                let name = element.tag_name().name();
                return Err(FmlError::Unsupported(format!("<{name}> in the BML")));
            }
        }
    }
    if speaks && !heads.is_empty() {
        let both = "a <head> beside a <speech> in the BML";
        return Err(FmlError::Unsupported(both.to_string()));
    }
    Ok(Document { intentions, heads })
}

/// `BMLTranslator.java:805-848`, for a head between two times.
fn read_head(head: Node) -> Result<Signal, FmlError> {
    const READ: [&str; 4] = ["id", "lexeme", "start", "end"];
    let refused = |why: String| FmlError::Unsupported(format!("<head> {why}"));
    if let Some(other) = head.attributes().find(|a| !READ.contains(&a.name())) {
        return Err(refused(format!("with {}", other.name())));
    }
    if let Some(child) = elements(head).next() {
        return Err(refused(format!("with <{}>", child.tag_name().name())));
    }
    let [Some(id), Some(lexeme)] = ["id", "lexeme"].map(|name| non_empty(head, name)) else {
        return Err(refused("without id or lexeme".to_string()));
    };
    let seconds = |name| match time(head, name)? {
        TimeRef::Value(seconds) => Ok(Some(seconds)),
        _ => Err(refused(format!("{id} whose {name} is not in seconds"))),
    };
    let (start, end) = (seconds("start")?, seconds("end")?);
    Ok(Signal {
        id: id.to_string(),
        modality: Modality::Head,
        lexeme: lexeme.to_string(),
        start,
        end,
        ready: None,
        relax: None,
        expressive: Expressive::intensity(1.0),
        target: None,
        audio: None,
    })
}

/// Reads an FML document into its intentions: for each `<speech>` of `<bml>`, the speech, its boundaries, then its
/// pitch accents; then each function of `<fml>`. The root's name is not checked.
pub fn parse(xml: &str) -> Result<Vec<Intention>, FmlError> {
    let document = roxmltree::Document::parse(xml).map_err(|e| FmlError::Xml(e.to_string()))?;
    let mut intentions = Vec::new();
    for child in elements(document.root_element()) {
        if named(child, "bml") {
            for speech in elements(child).filter(|node| named(*node, "speech")) {
                read_speech(speech, &mut intentions)?;
            }
        } else if named(child, "fml") {
            for function in elements(child) {
                if let Some(intention) = read_function(function)? {
                    intentions.push(intention);
                }
            }
        }
    }
    Ok(intentions)
}

pub(crate) fn elements<'a, 'input>(
    node: Node<'a, 'input>,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(Node::is_element)
}

/// `XMLTree.isNamed`: local name, case ignored.
pub(crate) fn named(node: Node, name: &str) -> bool {
    same_ignoring_case(node.tag_name().name(), name)
}

/// Java's `equalsIgnoreCase`.
pub(crate) fn same_ignoring_case(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

/// An attribute that is present and not empty (Java tests `getAttribute(name).isEmpty()`).
fn non_empty<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute(name).filter(|value| !value.is_empty())
}

/// `XMLTree.getAttributeNumber` (`Double.parseDouble`, which ignores surrounding whitespace).
fn number(node: Node, name: &str) -> Result<Option<f64>, FmlError> {
    node.attribute(name)
        .map(|text| {
            text.trim().parse().map_err(|_| {
                FmlError::Xml(format!(
                    "attribute {name} of <{}> is not a number: {text:?}",
                    node.tag_name().name()
                ))
            })
        })
        .transpose()
}

fn time(node: Node, name: &str) -> Result<TimeRef, FmlError> {
    node.attribute(name)
        .map_or(Ok(TimeRef::Unset), TimeRef::parse)
}

/// `FMLTranslator.java:93-187`.
fn read_function(function: Node) -> Result<Option<Intention>, FmlError> {
    let element = function.tag_name().name();
    let Some(id) = function.attribute("id") else {
        eprintln!("greta-core: FML function {element} has no id, it is ignored");
        return Ok(None);
    };
    for name in ["world", "ideationalunit"] {
        if named(function, name) {
            return Err(FmlError::Unsupported(format!(
                "function <{element}> ({id})"
            )));
        }
    }
    if function.has_attribute("character") {
        return Err(FmlError::Unsupported(format!(
            "character attribute of {id}"
        )));
    }
    let start = time(function, "start")?;
    let end = time(function, "end")?;
    let importance = number(function, "importance")?.unwrap_or(0.5);
    let kind = function.attribute("type");
    let mut intention = Intention {
        id: id.to_string(),
        name: element.to_string(),
        kind: kind.unwrap_or("").to_string(),
        start,
        end,
        importance,
        target: None,
        body: Body::Basic,
    };
    if named(function, "emotion") {
        let regulation = function.attribute("regulation").unwrap_or("");
        if same_ignoring_case(regulation, "fake") || same_ignoring_case(regulation, "inhibited") {
            return Err(FmlError::Unsupported(format!(
                "regulation {regulation:?} of {id}"
            )));
        }
        intention.name = "emotion".to_string();
        intention.body = Body::Emotion {
            intensity: number(function, "intensity")?.unwrap_or(1.0),
        };
    } else if named(function, "certainty") {
        intention.name = "certainty".to_string();
        intention.body = Body::Certainty {
            intensity: number(function, "intensity")?.unwrap_or(1.0),
        };
    } else if named(function, "laugh") {
        intention.name = "laugh".to_string();
        intention.kind = "laugh".to_string();
        intention.importance = 0.5;
        intention.body = Body::Laugh {
            intensity: number(function, "intensity")?.unwrap_or(0.5),
        };
    } else if element == "deictic" {
        intention.target = Some(function.attribute("target").unwrap_or("").to_string());
    } else if kind.is_none() {
        return Err(FmlError::MissingType(id.to_string()));
    }
    Ok(Some(intention))
}

/// `Speech.readFromXML` (`Speech.java:528-749`) and `FMLTranslator.java:75-91`: pushes the speech, then its
/// boundaries, then its pitch accents, each in document order.
fn read_speech(node: Node, intentions: &mut Vec<Intention>) -> Result<(), FmlError> {
    let id = node.attribute("id").unwrap_or("").to_string();
    if id.is_empty() {
        eprintln!("greta-core: a speech has an empty identifier");
    }
    if non_empty(node, "ref").is_some() {
        return Err(FmlError::Unsupported(format!("audio ref of speech {id}")));
    }
    let language = non_empty(node, "language").unwrap_or("english").to_string();
    let start = non_empty(node, "start").map_or(Ok(TimeRef::Value(0.0)), TimeRef::parse)?;
    let end = non_empty(node, "end").map_or(Ok(TimeRef::Unset), TimeRef::parse)?;

    let mut parts = Vec::new();
    let mut boundaries = Vec::new();
    let mut accents = Vec::new();
    for child in node.children() {
        if child.is_text() {
            add_text(&mut parts, child.text().unwrap_or(""));
        } else if !child.is_element() {
            return Err(FmlError::Unsupported(format!(
                "comment or processing instruction in speech {id}"
            )));
        } else if named(child, "boundary") {
            if let Some(boundary) = read_boundary(child, &id)? {
                boundaries.push(boundary);
            }
        } else if named(child, "pitchaccent") {
            if let Some(accent) = read_accent(child, &id)? {
                accents.push(accent);
            }
        } else if named(child, "tm") {
            let Some(mark) = non_empty(child, "id") else {
                eprintln!("greta-core: a time marker of speech {id} has no id, it is ignored");
                continue;
            };
            if non_empty(child, "time").is_some() {
                return Err(FmlError::Unsupported(format!(
                    "time of marker {mark} in speech {id}"
                )));
            }
            parts.push(SpeechPart::Mark(mark.to_string()));
        } else if !named(child, "description") {
            return Err(FmlError::Unsupported(format!(
                "<{}> in speech {id}",
                child.tag_name().name()
            )));
        }
    }
    // `Speech.java:734-741`: the accents first, then the boundaries, each right after its marker.
    for (accent, level) in &accents {
        let part = SpeechPart::Accent {
            level: *level,
            until: accent_until(accent, &id)?,
        };
        parts.insert(place(accent, &parts, &id)?, part);
    }
    for boundary in &boundaries {
        let Body::Boundary { kind, .. } = boundary.body else {
            unreachable!("read_boundary makes boundaries")
        };
        let duration = boundary_duration(&boundary.id, kind, &boundary.start, &boundary.end);
        let part = SpeechPart::Boundary {
            id: boundary.id.clone(),
            duration,
        };
        parts.insert(place(boundary, &parts, &id)?, part);
    }

    intentions.push(Intention {
        id: id.clone(),
        name: "speech".to_string(),
        kind: "speech".to_string(),
        start,
        end,
        importance: 0.5,
        target: None,
        body: Body::Speech(Speech {
            id,
            language,
            parts,
        }),
    });
    intentions.extend(boundaries);
    intentions.extend(accents.into_iter().map(|(accent, _)| accent));
    Ok(())
}

/// Where a boundary or an accent of `speech` goes (`Speech.addSpeechElement`, `:894-918`): right after the marker it
/// starts at; last if it starts at a time or at no marker of this speech. Java throws when the name has no `:`.
fn place(intention: &Intention, parts: &[SpeechPart], speech: &str) -> Result<usize, FmlError> {
    let TimeRef::Sync { target, .. } = &intention.start else {
        return Ok(parts.len());
    };
    let Some((source, name)) = target.split_once(':') else {
        return Err(FmlError::Unsupported(format!(
            "{} {} starts at {target:?}, which names no speech",
            intention.name, intention.id
        )));
    };
    let marker = parts
        .iter()
        .position(|part| matches!(part, SpeechPart::Mark(mark) if same_ignoring_case(mark, name)))
        .filter(|_| same_ignoring_case(source, speech));
    Ok(marker.map_or(parts.len(), |marker| marker + 1))
}

/// The name of the marker that ends the emphasis (`Speech.java:449-461`): the one the end names, if it names this
/// speech, case included; else `end`. An end that is a time names nothing, and Java throws.
fn accent_until(accent: &Intention, speech: &str) -> Result<String, FmlError> {
    let TimeRef::Sync { target, .. } = &accent.end else {
        return Err(FmlError::Unsupported(format!(
            "pitch accent {} ends at a time, not at a marker",
            accent.id
        )));
    };
    let marker = target.strip_prefix(&format!("{speech}:"));
    Ok(marker.unwrap_or("end").to_string())
}

/// What the document of `LLMFrame.TextToFML` says (`:138-182`), without the document: a marker before each word (cut at
/// each space) and one after the last, and one boundary over all of it. What a voice could take for a tag, or not read,
/// is left out: Java loses a sentence with `<` or `&`.
pub fn sentence(text: &str) -> Vec<Intention> {
    let unread = |c: char| matches!(c, '<' | '>') || c.is_control() && c != '\t';
    // Java's own signs for brackets (`Speech.java:405`).
    let text = text
        .replace(unread, " ")
        .replace("#!", " ")
        .replace("!#", " ");
    let kind = BoundaryKind::LL;
    let mark = |marker: usize| SpeechPart::Mark(format!("tm{marker}"));
    // Right after the first marker, where it starts.
    let boundary = SpeechPart::Boundary {
        id: "b1".into(),
        duration: kind.default_duration(),
    };
    let mut parts = vec![SpeechPart::Text(" ".into()), mark(1), boundary];
    let mut marker = 1;
    for word in text.trim_end_matches(' ').split(' ') {
        add_text(&mut parts, &format!("{word} "));
        marker += 1;
        parts.push(mark(marker));
    }
    add_text(&mut parts, " ");
    let at = |marker: usize| TimeRef::Sync {
        target: format!("s1:tm{marker}"),
        offset: 0.0,
    };
    let intention = |id: &str, name: &str, kind: &str, start, end, body| Intention {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        start,
        end,
        importance: 0.5,
        target: None,
        body,
    };
    let speech = Speech {
        id: "s1".into(),
        language: "english".into(),
        parts,
    };
    let over = Body::Boundary {
        kind,
        speech: "s1".into(),
    };
    let (start, end) = (TimeRef::Value(0.0), TimeRef::Unset);
    vec![
        intention("s1", "speech", "speech", start, end, Body::Speech(speech)),
        intention("b1", "boundary", kind.as_str(), at(1), at(marker), over),
    ]
}

/// `Speech.addSpeechElement` for a string: joined with `" "` to a text right before it, then whitespace collapsed.
fn add_text(parts: &mut Vec<SpeechPart>, text: &str) {
    if let Some(SpeechPart::Text(previous)) = parts.last_mut() {
        *previous = collapse_whitespace(&format!("{previous} {text}"));
    } else {
        parts.push(SpeechPart::Text(collapse_whitespace(text)));
    }
}

/// Java's `replaceAll("\\s+", " ")`: `\s` is `[ \t\n\x0B\f\r]`, not Unicode whitespace.
fn collapse_whitespace(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r') {
            if !in_space {
                collapsed.push(' ');
            }
            in_space = true;
        } else {
            collapsed.push(c);
            in_space = false;
        }
    }
    collapsed
}

/// `Boundary.getDuration()` (`Boundary.java:102-126`) as it is when the TTS reads the speech, before the boundary is
/// timed: the end's offset when it names `<id>:start`, the difference of the offsets when start and end name the same
/// marker, else (or when negative) the type's default.
fn boundary_duration(id: &str, kind: BoundaryKind, start: &TimeRef, end: &TimeRef) -> f64 {
    let duration = match (start, end) {
        (_, TimeRef::Sync { target, offset })
            if same_ignoring_case(target, &format!("{id}:start")) =>
        {
            *offset
        }
        (
            TimeRef::Sync {
                target: from,
                offset: before,
            },
            TimeRef::Sync { target, offset },
        ) if same_ignoring_case(target, from) => offset - before,
        _ => -1.0,
    };
    if duration < 0.0 {
        kind.default_duration()
    } else {
        duration
    }
}

/// `Speech.java:613-648`: a boundary without `id` or `start` is skipped with an error log.
fn read_boundary(node: Node, speech: &str) -> Result<Option<Intention>, FmlError> {
    let Some(id) = non_empty(node, "id") else {
        eprintln!("greta-core: a boundary of speech {speech} has no id, it is ignored");
        return Ok(None);
    };
    let Some(start) = non_empty(node, "start") else {
        eprintln!("greta-core: boundary {id} has no start, it is ignored");
        return Ok(None);
    };
    let kind = BoundaryKind::of(node.attribute("type").unwrap_or(""));
    let end = match non_empty(node, "end") {
        Some(end) => TimeRef::parse(end)?,
        None if node.has_attribute("duration") => {
            return Err(FmlError::Unsupported(format!("duration of boundary {id}")));
        }
        None => TimeRef::Sync {
            target: format!("{id}:start"),
            offset: kind.default_duration(),
        },
    };
    Ok(Some(Intention {
        id: id.to_string(),
        name: "boundary".to_string(),
        kind: kind.as_str().to_string(),
        start: TimeRef::parse(start)?,
        end,
        importance: 0.5,
        target: None,
        body: Body::Boundary {
            kind,
            speech: speech.to_string(),
        },
    }))
}

/// `Speech.java:613-648`: a pitch accent without `id` or `start` is skipped with an error log. Without `end`, it ends
/// after the default duration of its type (`PitchAccent.java:44`).
fn read_accent(node: Node, speech: &str) -> Result<Option<(Intention, Level)>, FmlError> {
    let Some(id) = non_empty(node, "id") else {
        eprintln!("greta-core: a pitch accent of speech {speech} has no id, it is ignored");
        return Ok(None);
    };
    let Some(start) = non_empty(node, "start") else {
        eprintln!("greta-core: pitch accent {id} has no start, it is ignored");
        return Ok(None);
    };
    let kind = accent_type(node.attribute("type").unwrap_or(""));
    let end = match non_empty(node, "end") {
        Some(end) => TimeRef::parse(end)?,
        None => TimeRef::Sync {
            target: format!("{id}:start"),
            offset: if kind == "Lstar" { 0.6 } else { 1.0 },
        },
    };
    let accent = Intention {
        id: id.to_string(),
        name: "pitchaccent".to_string(),
        kind: kind.to_string(),
        start: TimeRef::parse(start)?,
        end,
        importance: number(node, "importance")?.unwrap_or(1.0),
        target: None,
        body: Body::Basic,
    };
    let level = Level::of(node.attribute("level").unwrap_or(""));
    Ok(Some((accent, level)))
}
