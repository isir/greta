//! The Behavior Planner (`Planner.performIntentions`): intentions in, signals out, in the order Java sends them to the
//! realizer.

use std::collections::HashMap;

use greta_tts::worker::Synthesizer;

use crate::character::Character;
use crate::draw::Draw;
use crate::fml::{Body, Intention, Speech, SpeechPart, same_ignoring_case};
use crate::lexicon::{BehaviorSet, Shape, SignalItem};
use crate::select::select_from;
use crate::signals::{Expressive, Modality, Signal};
use crate::speech::{Spoken, speak};
use crate::time::{Marker, Scheduler, TimeRef, Timed, temporize};

/// Plans `fml` (the intentions of one request) for `character`, speaking with `voice` through `tts` and drawing
/// with `draw`. An error stands for an exception Java would throw while planning (the request is then lost), or for a
/// sentence that `tts` cannot make, without which Java goes on.
pub fn plan(
    fml: Vec<Intention>,
    character: &Character,
    voice: &str,
    tts: &mut dyn Synthesizer,
    draw: &mut dyn Draw,
) -> Result<Vec<Signal>, String> {
    let mut planned = timed(fml, voice, tts)?;
    sort(&mut planned);

    let mut selected: Vec<Signal> = Vec::new();
    for index in 0..planned.len() {
        let current = &planned[index];
        let intention = &current.intention;
        let span = (current.start, current.end);
        let line = expressivity_of(character, &planned, index);

        // Signals already selected that overlap this intention, and the first of them (`Planner.java:313-325`).
        let overlapping: Vec<usize> = (0..selected.len())
            .filter(|&i| {
                selected[i].start_value() < current.end && current.start < selected[i].end_value()
            })
            .collect();
        let first = overlapping.first().copied().unwrap_or(selected.len());
        let existing: Vec<&Signal> = overlapping.iter().map(|&i| &selected[i]).collect();

        let mut returned = match &intention.body {
            Body::Speech(_) => vec![Signal {
                id: intention.id.clone(),
                modality: Modality::Speech,
                lexeme: String::new(),
                start: Some(current.start),
                end: Some(current.end),
                ready: None,
                relax: None,
                expressive: Expressive::intensity(1.0),
                target: None,
                audio: current.spoken.clone(),
            }],
            Body::Laugh { intensity } => vec![Signal {
                id: intention.id.clone(),
                modality: Modality::Laugh,
                lexeme: String::new(),
                start: Some(current.start),
                end: Some(current.end),
                ready: None,
                relax: None,
                expressive: Expressive::intensity(*intensity),
                target: None,
                audio: None,
            }],
            _ => match character.lexicon.get(&intention.name, &intention.kind) {
                Some(set) => select_from(intention, span, set, &line, &existing, draw)?,
                None => {
                    eprintln!(
                        "greta-core: no behaviour set for {}-{}",
                        intention.name, intention.kind
                    );
                    Vec::new()
                }
            },
        };

        // Deictic gaze (`:306-311`, `:486-513`), only for a target that is not empty.
        let target = intention.target.as_deref().filter(|t| !t.is_empty());
        if let (true, Some(target)) = (intention.name == "deictic", target) {
            let gaze = select_from(intention, span, &deictic_gaze(), &line, &existing, draw)?;
            if let Some(mut gaze) = gaze.into_iter().next() {
                gaze.target = Some(match target.split_once(':') {
                    Some((_, agent)) => agent.trim().to_string(),
                    None => target.to_string(),
                });
                returned.push(gaze);
            }
        }
        drop(existing);

        // In start order among those overlapping; a signal whose start has no value goes last (`:519-537`).
        for signal in returned {
            let at = signal.start.and_then(|start| {
                (first..selected.len()).find(|&i| start < selected[i].start_value())
            });
            match at {
                Some(i) => selected.insert(i, signal),
                None => selected.push(signal),
            }
        }
    }
    Ok(selected)
}

/// An intention once timed.
struct Planned {
    intention: Intention,
    start: f64,
    end: f64,
    spoken: Option<Spoken>,
}

/// Step 1: the temporizer over the intentions; a speech is spoken when it is scheduled.
fn timed(
    fml: Vec<Intention>,
    voice: &str,
    tts: &mut dyn Synthesizer,
) -> Result<Vec<Planned>, String> {
    let mut items: Vec<Item> = fml.into_iter().map(Item::new).collect();
    let mut speeches = HashMap::new();
    for item in &items {
        if let Body::Speech(speech) = &item.intention.body {
            speeches
                .entry(item.intention.id.clone())
                .or_insert_with(|| speech.clone());
        }
    }
    let mut speaker = Speaker {
        voice,
        tts,
        speeches,
        spoken: HashMap::new(),
    };
    {
        let mut timed: Vec<&mut dyn Timed> = items
            .iter_mut()
            .map(|item| item as &mut dyn Timed)
            .collect();
        temporize(&mut timed, &mut speaker)?;
    }
    Ok(items
        .into_iter()
        .map(|item| {
            let value = |name: &str| {
                item.marker_index(name)
                    .and_then(|i| item.markers[i].value)
                    .unwrap_or(0.0)
            };
            let (start, end) = (value("start"), value("end"));
            let spoken = match item.intention.body {
                Body::Speech(_) => speaker.spoken.remove(&item.intention.id),
                _ => None,
            };
            Planned {
                intention: item.intention,
                start,
                end,
                spoken,
            }
        })
        .collect())
}

/// An intention with its time markers: `start`, a speech's `tm`s, `end`.
struct Item {
    intention: Intention,
    markers: Vec<Marker>,
}

impl Item {
    fn new(intention: Intention) -> Item {
        let mut markers = vec![Marker::new("start", intention.start.clone())];
        if let Body::Speech(speech) = &intention.body {
            for part in &speech.parts {
                if let SpeechPart::Mark(name) = part {
                    markers.push(Marker::new(name, TimeRef::Unset));
                }
            }
        }
        markers.push(Marker::new("end", intention.end.clone()));
        Item { intention, markers }
    }
}

impl Timed for Item {
    fn id(&self) -> &str {
        &self.intention.id
    }

    fn markers(&self) -> &[Marker] {
        &self.markers
    }

    fn markers_mut(&mut self) -> &mut Vec<Marker> {
        &mut self.markers
    }

    /// A speech compares names exactly (`Speech.getTimeMarker`); the others, `start` and `end` only, ignoring case.
    fn marker_index(&self, name: &str) -> Option<usize> {
        match self.intention.body {
            Body::Speech(_) => self.markers.iter().position(|m| m.name == name),
            _ => self
                .markers
                .iter()
                .position(|m| same_ignoring_case(&m.name, name)),
        }
    }
}

/// The schedule of the intentions (`Temporizable.schedule`). A speech is spoken as `AzureTTS.compute` does: start 0
/// if it has no value, end = start, then the markers from the bookmarks. Anything else needs nothing: `BasicIntention.schedule` sets start 0 and end ∞, which the
/// temporizer's clamp turns into start 0 and end = start anyway; a laugh has no synthesizer in Java; a boundary
/// always has references.
struct Speaker<'a> {
    voice: &'a str,
    tts: &'a mut dyn Synthesizer,
    speeches: HashMap<String, Speech>,
    spoken: HashMap<String, Spoken>,
}

impl Scheduler for Speaker<'_> {
    fn schedule(&mut self, item: &mut dyn Timed) -> Result<(), String> {
        let id = item.id().to_string();
        let Some(speech) = self.speeches.get(&id) else {
            return Ok(());
        };
        let markers = item.markers_mut();
        let last = markers.len() - 1;
        let start = *markers[0].value.get_or_insert(0.0);
        markers[last].value = Some(start);
        let spoken = speak(speech, self.voice, &mut *self.tts)
            .map_err(|error| format!("no audio for speech {id}: {error}"))?;
        if let Some(((_, end), marks)) = spoken.marks.split_last() {
            for (position, (_, at)) in marks.iter().enumerate() {
                markers[1 + position].value = Some(start + at);
            }
            markers[last].value = Some(start + end);
        }
        self.spoken.insert(id, spoken);
        Ok(())
    }
}

/// Step 2, `Planner.sortIntentions` (`:174-213`), the same insertion: higher importance first; at equal importance,
/// one ending before the other starts goes first, else, if they overlap, the shorter.
fn sort(planned: &mut Vec<Planned>) {
    for i in 1..planned.len() {
        for j in 0..i {
            let (moving, other) = (&planned[i], &planned[j]);
            let (importance, other_importance) =
                (moving.intention.importance, other.intention.importance);
            let mut before = importance > other_importance;
            if importance == other_importance {
                before = moving.end < other.start;
                if !before && moving.start < other.end {
                    before = moving.end - moving.start < other.end - other.start;
                }
            }
            if before {
                let moved = planned.remove(i);
                planned.insert(j, moved);
                break;
            }
        }
    }
}

/// Step 3 (`:274-297`): the baseline modified by the intention's qualifier, then by those of the emotion, emphasis,
/// rheme and ideational-unit intentions that overlap it, in the sorted order.
fn expressivity_of(
    character: &Character,
    planned: &[Planned],
    index: usize,
) -> crate::expressivity::Expressivity {
    let current = &planned[index];
    let i = &current.intention;
    let mut line = character
        .qualifiers
        .apply(&character.baseline, &i.name, &i.kind, i.importance);
    for (other_index, other) in planned.iter().enumerate() {
        let overlaps = other.start < current.end && current.start < other.end;
        let modifies = ["emotion", "emphasis", "rheme", "ideationalunit"]
            .iter()
            .any(|name| same_ignoring_case(&other.intention.name, name));
        if other_index != index && overlaps && modifies {
            let o = &other.intention;
            line = character
                .qualifiers
                .apply(&line, &o.name, &o.kind, o.importance);
        }
    }
    line
}

/// The set Java builds for a deictic's gaze (`:303-308`): one gaze item without shape, whose main shape is then named
/// after the modality, with a total probability of 0 (`SignalItem.java`, constructor with a null shape).
fn deictic_gaze() -> BehaviorSet {
    let mut gaze = SignalItem::new("1", "gaze", Shape::new("gaze", 0.0, f64::INFINITY));
    gaze.total_probability = 0.0;
    BehaviorSet::new("deictic-gaze", vec![gaze])
}
