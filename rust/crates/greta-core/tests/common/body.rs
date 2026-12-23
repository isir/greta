//! Reader of the body fixtures (`tests/fixtures/body/`, formats in its record.py).

use greta_bus::frames::ParamFrame;
use greta_core::mode::{Mode, Reaction};
use greta_core::signals::{Expressive, Modality, Signal};

use super::number;

/// The BAP channels a frame has, `null_bap` (0) aside.
const CHANNELS: usize = 295;

/// One request of a session: what Java got and what it computed.
#[derive(Debug)]
pub struct Request {
    pub name: String,
    /// Greta's clock when the realizer got the signals, seconds.
    pub clock: f64,
    /// Java's `absoluteStartTime`; the clock when it threw.
    pub start: f64,
    /// How it joins the ones before.
    pub mode: Mode,
    /// None for `rest`, what a cancel plays, which Java makes without a BML. From the BML, so with its rounded times and
    /// expressivity, as Java had them. A speech has no audio, and no start (0): the second one of 12 starts at
    /// `s1:end+0.3`, which nothing here resolves.
    pub signals: Vec<Signal>,
    pub throws: bool,
    /// The offsets of the first and the last keyframe, of any modality.
    pub extent: Option<(f64, f64)>,
    /// The body's keyframes, a line each as in the file.
    pub keyframes: Vec<String>,
    /// How many frames Java gave out; `frames` has every `every`th.
    pub frame_count: usize,
    pub every: usize,
    pub frames: Vec<ParamFrame>,
}

/// The requests of a session, in the order Java got them.
pub fn session(name: &str) -> Vec<Request> {
    let own = std::fs::read_to_string(path(&format!("body/{name}.bml")));
    let own = own.map(|text| blocks(&text)).unwrap_or_default();
    session_with(&format!("body/{name}"), |request| {
        match own.iter().find(|(header, _)| header[0] == request) {
            Some((_, lines)) => lines.join("\n"),
            None if request == "rest" => String::new(),
            None => recorded(request),
        }
    })
}

/// The requests of the session in `<file>.kf` and `<file>.bap`; `bml_of` finds the BML of each, `""` if it has none.
pub fn session_with(file: &str, bml_of: impl Fn(&str) -> String) -> Vec<Request> {
    let keyframes = blocks(&read(&format!("{file}.kf")));
    let frames = blocks(&read(&format!("{file}.bap")));
    assert_eq!(keyframes.len(), frames.len(), "{file}");
    keyframes
        .iter()
        .zip(&frames)
        .map(|((header, keyframes), (same, frames))| {
            assert_eq!(header, same, "{file}");
            let ([request, clock, start], mode) = request_line(header);
            let throws = keyframes.iter().any(|l| l.starts_with("throws "));
            let clock = number(clock);
            let mut request = Request {
                name: request.clone(),
                clock,
                start: if throws { clock } else { number(start) },
                mode,
                signals: signals(&bml_of(request)),
                throws,
                extent: None,
                keyframes: Vec::new(),
                frame_count: 0,
                every: 1,
                frames: Vec::new(),
            };
            for line in keyframes.iter().filter(|_| !throws) {
                match line
                    .strip_prefix("extent\t")
                    .and_then(|e| e.split_once('\t'))
                {
                    Some((first, last)) => request.extent = Some((number(first), number(last))),
                    None => request.keyframes.push(line.clone()),
                }
            }
            read_frames(frames, &mut request);
            request
        })
        .collect()
}

pub fn path(file: &str) -> String {
    format!("{}/tests/fixtures/{file}", env!("CARGO_MANIFEST_DIR"))
}

pub fn read(file: &str) -> String {
    std::fs::read_to_string(path(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// The words after `request` and the lines up to the next one.
pub fn blocks(text: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let mut blocks: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    for line in text.lines() {
        match line.strip_prefix("request ") {
            Some(header) => {
                blocks.push((header.split(' ').map(str::to_string).collect(), Vec::new()))
            }
            None => blocks.last_mut().unwrap().1.push(line.to_string()),
        }
    }
    blocks
}

/// Name, clock and start of a request, and its mode, which is left out when it is `blend`.
pub fn request_line(words: &[String]) -> ([&String; 3], Mode) {
    let [name, clock, start, mode @ ..] = words else {
        panic!("request {words:?}");
    };
    let mode = match mode {
        [] => Mode::Blend,
        [mode] => match mode.as_str() {
            "append" => Mode::Append,
            "replace" => Mode::Replace(Reaction::None),
            "halt" => Mode::Replace(Reaction::Halt),
            "overlap" => Mode::Replace(Reaction::Overlap),
            _ => panic!("request {words:?}"),
        },
        _ => panic!("request {words:?}"),
    };
    ([name, clock, start], mode)
}

fn read_frames(lines: &[String], request: &mut Request) {
    let mut channels: Vec<usize> = Vec::new();
    for line in lines {
        let words: Vec<&str> = line.split(' ').collect();
        match words[0] {
            "throws" => {}
            "frames" => {
                request.frame_count = words[1].parse().unwrap();
                request.every = words[3].parse().unwrap();
            }
            "channels" => channels = words[1..].iter().map(|c| c.parse().unwrap()).collect(),
            frame => {
                assert_eq!(words.len() - 1, channels.len(), "{} {frame}", request.name);
                let mut values = vec![None; CHANNELS];
                for (channel, value) in channels.iter().zip(&words[1..]) {
                    values[channel - 1] = Some(value.parse().unwrap());
                }
                request.frames.push(ParamFrame {
                    number: frame.parse().unwrap(),
                    values,
                });
            }
        }
    }
}

/// The requests of `../java/` of one pass, e.g. `01-2` … `16-2`.
pub fn recorded_requests(pass: &str) -> Vec<String> {
    let dir = format!("{}/tests/fixtures/java", env!("CARGO_MANIFEST_DIR"));
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            e.unwrap()
                .path()
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .to_string()
        })
        .filter(|name| name.ends_with(&format!("-{pass}")))
        .collect();
    names.sort();
    names
}

/// The recorded BML of a request (`../java/`); a laugh leaves none.
pub fn recorded(request: &str) -> String {
    let trace: serde_json::Value =
        serde_json::from_str(&read(&format!("java/{request}.json"))).unwrap();
    trace["bml"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_str().unwrap())
        .collect()
}

pub fn signals(bml: &str) -> Vec<Signal> {
    if bml.is_empty() {
        return Vec::new();
    }
    super::recorded(bml)
        .into_iter()
        .map(|recorded| {
            let time = |name: &str| recorded.times.iter().find(|t| t.0 == name).map(|t| t.1);
            let given = |name: &str| {
                let found = recorded.expressivity.iter().find(|e| e.0 == name);
                found.map(|e| e.1)
            };
            let value = |name: &str| given(name).unwrap_or(0.0);
            Signal {
                modality: match recorded.modality.as_str() {
                    "speech" => Modality::Speech,
                    "head" => Modality::Head,
                    "face" => Modality::Face,
                    "gaze" => Modality::Gaze,
                    "gesture" => Modality::Gesture,
                    "torso" => Modality::Torso,
                    other => panic!("a {other} signal"),
                },
                lexeme: recorded.shape.clone().unwrap_or_default(),
                start: time("start"),
                end: time("end"),
                ready: time("ready"),
                relax: time("relax"),
                expressive: Expressive {
                    // `ParametricSignal`'s own when the BML has none, as for a gaze.
                    intensity: given("intensity").unwrap_or(1.0),
                    spc: value("SPC.value"),
                    tmp: value("TMP.value"),
                    fld: value("FLD.value"),
                    pwr: value("PWR.value"),
                    rep: value("REP.value"),
                },
                target: None,
                audio: None,
                id: recorded.id,
            }
        })
        .collect()
}
