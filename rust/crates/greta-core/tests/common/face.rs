//! Reader of the face and lip fixtures (`tests/fixtures/face/`, formats in its record.py), and of those in
//! `tests/fixtures/ways/` that have their formats.

use greta_bus::frames::ParamFrame;
use greta_core::face::units::{ActionUnits, Side};
use greta_core::mode::Mode;
use greta_core::realizer::{Realized, Realizer};
use greta_core::signals::{Modality, Signal};
use greta_core::speech::{Phoneme, Sound, Spoken};

use super::body::{blocks, path, read, recorded, request_line, signals};
use super::number;

/// The FAPs a frame has, slot 0 aside.
const CHANNELS: usize = 69;

/// The marked action units of a keyframe: number, side (`r` or `l`), value.
pub type Units = Vec<(usize, char, i32)>;

/// These units set, the others not.
pub fn action_units(units: &Units) -> ActionUnits {
    let mut set = ActionUnits::default();
    for &(unit, side, value) in units {
        let side = if side == 'r' { Side::Right } else { Side::Left };
        // Half a thousandth more: `put` rounds down.
        set.put(unit, side, (f64::from(value) + 0.5) / 1000.0);
    }
    set
}

/// The units that are set, in the order of the files.
pub fn listed(units: &ActionUnits) -> Units {
    let sides = [('r', Side::Right), ('l', Side::Left)];
    let each = (1..=64).flat_map(|unit| sides.map(|(name, side)| (unit, name, side)));
    each.filter_map(|(unit, name, side)| Some((unit, name, units.get(unit, side)?)))
        .collect()
}

/// `<AU><r|l>=<value>,…`; nothing for none.
pub fn comma_separated(text: &str) -> Units {
    let words = text.split(',').filter(|word| !word.is_empty());
    words.map(unit).collect()
}

/// The phonemes of a speech, as the TTS gives them.
pub fn phonemes(recorded: &[(String, f64)]) -> Vec<Phoneme> {
    let sound = |name: &str| Sound::named(name).unwrap_or_else(|| panic!("no phoneme {name}"));
    let each = recorded.iter().map(|(name, duration)| Phoneme {
        sound: sound(name),
        duration: *duration,
    });
    each.collect()
}

/// One request of a session: what Java got and what it computed.
#[derive(Debug)]
pub struct Request {
    pub name: String,
    /// Greta's clock when the realizer got the signals, seconds.
    pub clock: f64,
    /// Java's `absoluteStartTime`.
    pub start: f64,
    /// How it joins the ones before.
    pub mode: Mode,
    /// None for `rest`, what a cancel plays, which Java makes without a BML. From the BML, with what it cannot carry put
    /// back: the name of a gaze, the TMP of a face, the start of 12's second speech. A speech has no audio.
    pub signals: Vec<Signal>,
    /// Per speech, its offset and its phonemes: type and seconds.
    pub phonemes: Vec<(f64, Vec<(String, f64)>)>,
    /// The keyframes of the action units, in Java's order.
    pub keys: Vec<(f64, Units)>,
    /// The frames of the Simple AU Performer; empty in `stream` and `modes`.
    pub face: Vec<ParamFrame>,
    /// The frames of the Lip Model, per speech; empty in `stream` and `modes`.
    pub lips: Vec<Vec<ParamFrame>>,
}

impl Request {
    /// What the realizer makes of it.
    pub fn realized(&self, realizer: &mut Realizer) -> Realized {
        if self.name == "rest" {
            return realizer.rest(self.clock);
        }
        realizer
            .compose(&self.spoken_signals(), self.mode, 0.0, self.clock)
            .unwrap()
    }

    /// Its signals, the phonemes put back.
    pub fn spoken_signals(&self) -> Vec<Signal> {
        let mut signals = self.signals.clone();
        let mut spoken = self.phonemes.iter();
        for speech in signals
            .iter_mut()
            .filter(|s| s.modality == Modality::Speech)
        {
            speech.audio = spoken.next().map(|(_, sounds)| Spoken {
                wav: Vec::new(),
                rate: 16_000,
                duration: 0.0,
                marks: Vec::new(),
                phonemes: phonemes(sounds),
            });
        }
        assert!(spoken.next().is_none(), "{}", self.name);
        signals
    }
}

/// The requests of a session, in the order Java got them.
pub fn session(name: &str) -> Vec<Request> {
    let mut requests = keys("face", name);
    let frames = blocks(&read(&format!("face/{name}.fap")));
    assert_eq!(requests.len(), frames.len(), "{name}");
    for (request, (header, lines)) in requests.iter_mut().zip(&frames) {
        assert_eq!(header[0], request.name, "{name}");
        let mut reader = FrameReader::default();
        for line in lines {
            match line.as_str() {
                "face" => reader = FrameReader::default(),
                "lips" => {
                    reader = FrameReader::default();
                    request.lips.push(Vec::new());
                }
                line => {
                    let part = request.lips.last_mut().unwrap_or(&mut request.face);
                    part.extend(reader.read(line));
                }
            }
        }
    }
    requests
}

/// The requests of `stream` or `modes`, and what the lip blender gave out, each frame with the request it was sent for;
/// `None` when Java made up an id.
pub fn stream(name: &str) -> Stream {
    stream_in("face", name)
}

pub type Stream = (Vec<Request>, Vec<(Option<String>, ParamFrame)>);

/// One of another folder of `tests/fixtures/`.
pub fn stream_in(folder: &str, name: &str) -> Stream {
    let mut reader = FrameReader::default();
    let mut id = None;
    let mut frames = Vec::new();
    for line in read(&format!("{folder}/{name}.fap")).lines() {
        match line.strip_prefix("out ") {
            Some(request) => id = (request != "-").then(|| request.to_string()),
            None => frames.extend(reader.read(line).map(|frame| (id.clone(), frame))),
        }
    }
    (keys(folder, name), frames)
}

/// The frames of a file without anything else.
pub fn frames(file: &str) -> Vec<ParamFrame> {
    let mut reader = FrameReader::default();
    let text = read(file);
    text.lines().filter_map(|line| reader.read(line)).collect()
}

/// The requests of `<session>.keys`, still without frames.
fn keys(folder: &str, name: &str) -> Vec<Request> {
    // These have no BML at all.
    let without_bml = ["phonemes", "tension", "saccades"].contains(&name);
    let own = std::fs::read_to_string(path(&format!("{folder}/{name}.bml")));
    let own = own.map(|text| blocks(&text)).unwrap_or_default();
    blocks(&read(&format!("{folder}/{name}.keys")))
        .into_iter()
        .map(|(header, lines)| {
            let ([request, clock, start], mode) = request_line(&header);
            let bml = match own.iter().find(|(header, _)| header[0] == *request) {
                Some((_, lines)) => lines.join("\n"),
                None if without_bml || request == "rest" => String::new(),
                None => recorded(request),
            };
            let mut request = Request {
                name: request.clone(),
                clock: number(clock),
                start: number(start),
                mode,
                signals: signals(&bml),
                phonemes: Vec::new(),
                keys: Vec::new(),
                face: Vec::new(),
                lips: Vec::new(),
            };
            for line in &lines {
                let words: Vec<&str> = line.split(' ').collect();
                match words[0] {
                    "set" => set(&mut request.signals, &words[1..]),
                    "phonemes" => request.phonemes.push((
                        number(words[1]),
                        words[2..].iter().map(|word| sound(word)).collect(),
                    )),
                    "au" => request.keys.push((
                        number(words[1]),
                        words[2..].iter().map(|word| unit(word)).collect(),
                    )),
                    _ => panic!("{name} {}: {line}", request.name),
                }
            }
            request
        })
        .collect()
}

fn set(signals: &mut [Signal], words: &[&str]) {
    let [id, what, value] = words else {
        panic!("set {words:?}");
    };
    let signal = signals.iter_mut().find(|s| s.id == *id);
    let signal = signal.unwrap_or_else(|| panic!("no signal {id}"));
    match *what {
        "reference" => signal.lexeme = value.to_string(),
        "tmp" => signal.expressive.tmp = number(value),
        "start" => signal.start = Some(number(value)),
        _ => panic!("set {words:?}"),
    }
}

/// `<type>:<seconds>`
fn sound(word: &str) -> (String, f64) {
    let (sound, seconds) = word.split_once(':').unwrap();
    (sound.to_string(), number(seconds))
}

/// `<AU><r|l>=<value>`
fn unit(word: &str) -> (usize, char, i32) {
    let (unit, value) = word.split_once('=').unwrap();
    let (unit, side) = unit.split_at(unit.len() - 1);
    let side = side.chars().next().unwrap();
    assert!(side == 'r' || side == 'l', "{word}");
    (unit.parse().unwrap(), side, value.parse().unwrap())
}

/// Reads frame lines, which mean the channels of the last `channels` line.
#[derive(Default)]
struct FrameReader {
    channels: Vec<usize>,
}

impl FrameReader {
    fn read(&mut self, line: &str) -> Option<ParamFrame> {
        let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
        let mut rest = rest.split_whitespace();
        if first == "channels" {
            self.channels = rest.map(|c| c.parse().unwrap()).collect();
            return None;
        }
        let mut values = vec![None; CHANNELS];
        for channel in &self.channels {
            let value = rest.next().unwrap_or_else(|| panic!("too short: {line}"));
            values[channel - 1] = Some(value.parse().unwrap());
        }
        assert!(rest.next().is_none(), "too long: {line}");
        Some(ParamFrame {
            number: first.parse().unwrap(),
            values,
        })
    }
}
