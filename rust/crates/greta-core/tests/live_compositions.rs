//! The body frames of cancels and compositions that a running Greta and a running greta-core sent, made again (rule 4
//! of `scripts/check_stage4.py`): for some draw of the planner,
//! - every frame of a `blend`, an `append`, a HALT and an OVERLAP, and those after the fade of a `replace` or a cancel,
//!   is what Java's rule makes of the request's own frames, for both cores. greta-core may set more channels, during a
//!   fade that goes on or for arms at rest. Its cancel leaves at 0 every channel that the rest pose does not set (a
//!   known bug of Java's). A cancel that Java mixed with another request (a known bug of Java's) is only printed;
//! - `Body` gives every frame of greta-core again, whatever its mode, exactly.
//!
//! Ignored by default; needs a capture of scripts/capture_stage4.py, from two cores that had just started, since an
//! OVERLAP changes every HALT after it in Java (a known bug of Java's):
//!     GRETA_STAGE4_CAPTURE=<folder> cargo test --release -p greta-core --test live_compositions -- --ignored \
//!         --nocapture

mod common;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use common::{VOICE, camille, fml, repo, tts};
use greta_bus::frames::{ParamFrame, decode};
use greta_core::body::Body;
use greta_core::body::compose::{FADE, Holds, interrupted};
use greta_core::body::frames::frames;
use greta_core::body::pose::Converter;
use greta_core::draw::RandomDraw;
use greta_core::fml::parse;
use greta_core::mode::{Mode, Reaction};
use greta_core::planner::plan;
use greta_core::realizer::{Realized, Realizer};
use greta_core::signals::{Modality, Signal};

/// The rarest choice of these requests, the head of one boundary, comes much more often.
const DRAWS: u64 = 5000;
const FPS: f64 = 25.0;
/// The rest pose of a cancel lasts 0.8 s.
const REST_S: f64 = 0.9;
/// After every frame of a capture, seconds.
const FAR: f64 = 1e6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Core {
    Java,
    Rust,
}

impl Core {
    fn name(self) -> &'static str {
        match self {
            Core::Java => "java",
            Core::Rust => "rust",
        }
    }

    /// How long after a request starts, in milliseconds, its `start` may be told.
    fn told_after(self) -> i32 {
        match self {
            Core::Java => 15,
            Core::Rust => 3,
        }
    }
}

/// One message as a core performed it; the times are the core's.
#[derive(Debug, Clone)]
struct Message {
    /// Whose frames it gives: `cancel-<id>` for a cancel.
    request: String,
    /// None for a cancel.
    fml: Option<String>,
    mode: Mode,
    /// When it was sent, to a few milliseconds.
    sent: f64,
    /// When its audio starts.
    audio: Option<f64>,
    /// When it was told to start.
    told: Option<f64>,
    /// When it was told to end.
    ended: Option<f64>,
    /// When it was told that it does not play.
    dead: Option<f64>,
}

impl Message {
    /// When it may have started.
    fn starts(&self, core: Core) -> Vec<f64> {
        if let Some(start) = self.audio {
            return vec![start];
        }
        let told = (self.told.expect("a start") * 1000.0).round() as i32;
        let before = 0..=core.told_after();
        before.map(|ms| f64::from(told - ms) / 1000.0).collect()
    }

    /// Its first frame, to one or two.
    fn first(&self) -> i32 {
        (self.audio.or(self.told).expect("a start") * FPS) as i32
    }

    fn kind(&self) -> &'static str {
        match (&self.fml, self.mode) {
            (None, _) => "cancel",
            (_, Mode::Blend) => "blend",
            (_, Mode::Append) => "append",
            (_, Mode::Replace(Reaction::None)) => "replace",
            (_, Mode::Replace(Reaction::Halt)) => "HALT",
            (_, Mode::Replace(Reaction::Overlap)) => "OVERLAP",
        }
    }

    /// When it was performed: an appended request waits after that.
    fn performed(&self) -> f64 {
        match self.mode {
            Mode::Append => self.sent,
            _ => self.audio.or(self.told).expect("a start"),
        }
    }
}

/// One scenario played: what a core performed and the frames it sent, in order.
struct Scene {
    name: String,
    messages: Vec<Message>,
    frames: Vec<(String, ParamFrame)>,
}

impl Scene {
    /// Java performs a cancel on a thread of its own. When another request is realized at the same moment, one may get
    /// the keyframes of the other (a known bug of Java's): the rest pose then lasts as long as that request.
    fn is_mixed(&self, message: &Message) -> bool {
        let near = |m: &Message| (m.performed() - message.performed()).abs() < 0.02;
        let lasts = message
            .ended
            .zip(message.told)
            .map(|(end, start)| end - start);
        message.fml.is_none()
            && lasts.is_some_and(|lasts| lasts > REST_S)
            && self.messages.iter().any(|m| m.fml.is_some() && near(m))
    }
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{folder:?}: {e}"));
    entries.map(|entry| entry.unwrap().path()).collect()
}

fn name(path: &Path) -> String {
    path.file_stem().unwrap().to_str().unwrap().to_string()
}

/// A request id without what makes it unique: `cancel-c81x1x0xa` is `cancel-a`.
fn short(id: &str) -> String {
    let (cancel, id) = match id.strip_prefix("cancel-") {
        Some(id) => ("cancel-", id),
        None => ("", id),
    };
    format!("{cancel}{}", id.splitn(4, 'x').last().unwrap())
}

/// The scenarios of a capture, in the order they were played.
fn captured(core: Core) -> Vec<Scene> {
    let folder = std::env::var_os("GRETA_STAGE4_CAPTURE").expect("GRETA_STAGE4_CAPTURE");
    let folder = repo().join(folder);
    let mut scenes = Vec::new();
    for pass in entries(&folder).iter().filter(|path| path.is_dir()) {
        scenes.extend(entries(pass).iter().map(|scene| {
            let label = format!("pass {} {}", name(pass), name(scene));
            read(core, label, scene)
        }));
    }
    scenes.sort_by(|a: &Scene, b| a.messages[0].sent.total_cmp(&b.messages[0].sent));
    assert!(!scenes.is_empty());
    scenes
}

fn read(core: Core, label: String, folder: &Path) -> Scene {
    let table = std::fs::read_to_string(folder.join("events.tsv")).unwrap();
    let rows: Vec<Vec<&str>> = table
        .lines()
        .skip(1)
        .map(|l| l.split('\t').collect())
        .collect();
    let number = |text: &str| text.parse::<f64>().unwrap();
    // `(event, request, seconds, clock)` of what the core answered.
    let mut answers: Vec<(&str, String, f64, f64)> = rows
        .iter()
        .filter(|row| row[1] == core.name())
        .map(|row| (row[2], short(row[3]), number(row[0]), number(row[4])))
        .collect();
    let feedback = answers.iter().filter(|(event, ..)| *event != "audio");
    let ahead = feedback.map(|(_, _, seconds, clock)| clock - seconds);
    let ahead = ahead.max_by(f64::total_cmp).unwrap();
    let mut messages = Vec::new();
    for row in rows.iter().filter(|row| row[1].is_empty()) {
        let cancel = row[2] == "cancel";
        let request = match cancel {
            true => format!("cancel-{}", short(row[3])),
            false => short(row[3]),
        };
        // The first answer, which the next cancel of the same request must not take again.
        let mut clock = |event: &str| {
            let at = answers
                .iter()
                .position(|a| a.0 == event && a.1 == request)?;
            Some(answers.remove(at).3)
        };
        let words: Vec<&str> = row[5].split(' ').collect();
        let message = Message {
            audio: clock("audio"),
            told: clock("start"),
            ended: clock("end"),
            dead: clock("dead"),
            fml: (!cancel).then(|| words[0].to_string()),
            mode: match cancel {
                true => Mode::Replace(Reaction::None),
                false => Mode::read(words.get(1).copied(), words.get(2).copied()),
            },
            sent: number(row[0]) + ahead,
            request,
        };
        messages.push(message);
    }
    let prefix = format!("{}-", core.name());
    let mut frames = Vec::new();
    for path in entries(folder) {
        if let Some(id) = name(&path).strip_prefix(&prefix) {
            let sent = decode(&std::fs::read_to_string(&path).unwrap()).unwrap();
            frames.extend(sent.into_iter().map(|frame| (short(id), frame)));
        }
    }
    frames.sort_by_key(|(_, frame)| frame.number);
    let numbers: Vec<i32> = frames.iter().map(|(_, frame)| frame.number).collect();
    assert!(numbers.is_sorted_by(|a, b| a < b), "{label}: {numbers:?}");
    // Java loses some messages (a known bug of Java's); greta-core tells a request `dead` that is cancelled before it
    // is prepared.
    messages.retain(|message| {
        let performed = message.audio.is_some() || message.told.is_some();
        let silent = frames.iter().all(|(id, _)| *id != message.request);
        let lost = core == Core::Java || message.dead.is_some();
        assert!(performed || (lost && silent), "{label}: {message:?}");
        performed
    });
    messages.sort_by(|a, b| a.performed().total_cmp(&b.performed()));
    Scene {
        name: label,
        messages,
        frames,
    }
}

/// What the planner can make of an FML, each once, without the audio.
struct Plans {
    all: Vec<Vec<Signal>>,
    /// Those of them that differ in the body.
    moving: Vec<usize>,
}

/// By the number of the FML.
static PLANS: LazyLock<HashMap<String, Plans>> = LazyLock::new(|| {
    let files = entries(&repo().join("tests/fml")).into_iter();
    let used = ["02", "04", "06", "07", "10", "11"];
    let files: Vec<String> = files.map(|path| name(&path)).collect();
    std::thread::scope(|scope| {
        let files = files.iter().filter(|file| used.contains(&&file[..2]));
        let made: Vec<_> = files
            .map(|file| (file[..2].to_string(), scope.spawn(|| plans(file))))
            .collect();
        let made = made.into_iter();
        made.map(|(number, plans)| (number, plans.join().unwrap()))
            .collect()
    })
});

fn plans(file: &str) -> Plans {
    let (character, intentions) = (camille(), parse(&fml(file)).unwrap());
    let mut all: Vec<Vec<Signal>> = Vec::new();
    let mut moving = Vec::new();
    let (mut seen, mut seen_moving) = (HashSet::new(), HashSet::new());
    for seed in 0..DRAWS {
        let mut draw = RandomDraw::new(seed);
        let intentions = intentions.clone();
        let mut signals = plan(intentions, &character, VOICE, &mut tts(), &mut draw).unwrap();
        for spoken in signals
            .iter_mut()
            .filter_map(|signal| signal.audio.as_mut())
        {
            spoken.wav.clear();
        }
        if seen.insert(format!("{signals:?}")) {
            let body = signals.iter().filter(|s| s.modality != Modality::Face);
            if seen_moving.insert(format!("{:?}", body.collect::<Vec<_>>())) {
                moving.push(all.len());
            }
            all.push(signals);
        }
    }
    println!("{file}: {} plans, {} for the body", all.len(), moving.len());
    Plans { all, moving }
}

/// Realizes a message so that it starts at `start`.
fn realized(
    realizer: &mut Realizer,
    plan: Option<&Vec<Signal>>,
    mode: Mode,
    start: f64,
) -> Realized {
    let Some(signals) = plan else {
        return realizer.rest(start);
    };
    let before = realizer.clone();
    let realized = realizer.compose(signals, mode, 0.0, start).unwrap();
    let late = realized.absolute_start - start;
    if late == 0.0 {
        return realized;
    }
    // Its first keyframe is before 0.
    *realizer = before;
    realizer.compose(signals, mode, 0.0, start - late).unwrap()
}

/// How many values the rule sets, and how many of them are 1 off; none if the frame is not the rule's. It may set
/// `more` channels than the rule.
fn same(rule: &ParamFrame, sent: &ParamFrame, more: bool) -> Option<(usize, usize)> {
    let (mut set, mut off) = (0, 0);
    assert_eq!(rule.values.len(), sent.values.len());
    for values in rule.values.iter().zip(&sent.values) {
        match values {
            (Some(rule), Some(sent)) if (rule - sent).abs() <= 1 => {
                set += 1;
                off += usize::from(rule != sent);
            }
            (None, None) => {}
            (None, Some(_)) if more => {}
            _ => return None,
        }
    }
    Some((set, off))
}

/// What was compared.
#[derive(Default)]
struct Count {
    requests: usize,
    frames: usize,
    values: usize,
    off: usize,
}

/// The first half of rule 4.
fn check_the_rule(core: Core) {
    let character = camille();
    let converter = Converter::new(character.body.clone()).unwrap();
    let mut realizer = Realizer::new(0.0, character.libraries.clone());
    let mut holds = character.holds;
    let mut wrong = Vec::new();
    let mut counts: BTreeMap<&str, Count> = BTreeMap::new();
    for scene in captured(core) {
        // By message, the frames it may have had, by number.
        let mut before: Vec<Vec<BTreeMap<i32, ParamFrame>>> = Vec::new();
        for (i, message) in scene.messages.iter().enumerate() {
            if core == Core::Java && scene.is_mixed(message) {
                println!(
                    "{}: {} got the keyframes of another request",
                    scene.name, message.request
                );
                before.push(vec![BTreeMap::new()]);
                continue;
            }
            let later = &scene.messages[i + 1..];
            // The same request cancelled twice gives two rest poses with one id.
            let twin = |m: &&Message| m.request == message.request;
            let from = scene.messages[..i]
                .iter()
                .find(twin)
                .map_or(0, |_| message.first());
            let until = later.iter().find(twin).map_or(i32::MAX, Message::first);
            let mine = scene.frames.iter().filter(|(id, _)| *id == message.request);
            let mine = mine.map(|(_, frame)| (frame.number, frame));
            let sent: BTreeMap<i32, &ParamFrame> = mine
                .filter(|(number, _)| (from..until).contains(number))
                .collect();
            let replaced = later.iter().filter(|m| matches!(m.mode, Mode::Replace(_)));
            let cut = replaced.map(Message::first).min().unwrap_or(i32::MAX);
            let others: HashSet<i32> = scene.frames.iter().map(|(_, f)| f.number).collect();

            let plans: Vec<Option<&Vec<Signal>>> = match &message.fml {
                None => vec![None],
                Some(fml) => {
                    let Plans { all, moving } = &PLANS[fml];
                    moving.iter().map(|plan| Some(&all[*plan])).collect()
                }
            };
            // Its start is known, so that a request appended does not wait again.
            let mode = match message.mode {
                Mode::Append => Mode::Blend,
                mode => mode,
            };
            // A fade that goes on, or arms at rest; `Body` below gives them exactly.
            let more = core == Core::Rust && message.fml.is_some();
            // A cancel left alone brings back to 0 what its rest pose does not set.
            let faded = message.first() + FADE;
            let returns = core == Core::Rust
                && message.fml.is_none()
                && later.iter().all(|m| m.first() > faded + 1);
            let at_rest = |rule: &BTreeMap<i32, ParamFrame>| {
                let channels = 1..=sent.values().next().map_or(0, |frame| frame.values.len());
                channels
                    .filter(|channel| rule.values().all(|f| f.value(*channel).is_none()))
                    .filter_map(|channel| sent.values().rev().find_map(|f| f.value(channel)))
                    .all(|last| last == 0)
            };
            let mut found: Vec<BTreeMap<i32, ParamFrame>> = Vec::new();
            let mut best: Option<(Count, Realizer)> = None;
            for start in message.starts(core) {
                for plan in &plans {
                    let mut after = realizer.clone();
                    let realized = realized(&mut after, *plan, mode, start);
                    let own = frames(&converter, &realized.keyframes, realized.absolute_start);
                    let first = own.first().map_or(0, |frame| frame.number);
                    let (rules, checked) = match mode {
                        Mode::Blend | Mode::Append => (vec![own], first),
                        // The Rust core begins its fade a frame later when the first one is out already.
                        Mode::Replace(Reaction::None) => {
                            (vec![own], first + FADE + i32::from(core == Core::Rust))
                        }
                        Mode::Replace(reaction) => {
                            let second = own[1].number;
                            let held = before.iter().rev().find(|f| f[0].contains_key(&second));
                            let mut poses: Vec<&ParamFrame> = Vec::new();
                            for frames in held.into_iter().flatten() {
                                if !poses.contains(&&frames[&second]) {
                                    poses.push(&frames[&second]);
                                }
                            }
                            let rule = |pose| interrupted(own.clone(), pose, reaction, holds);
                            // Without a pose the Rust core plays it as a `replace`.
                            match poses.is_empty() {
                                true => (vec![own.clone()], first + FADE + 1),
                                false => (poses.into_iter().map(rule).collect(), second),
                            }
                        }
                    };
                    for rule in rules {
                        let rule: BTreeMap<i32, ParamFrame> = rule
                            .into_iter()
                            .map(|frame| (frame.number, frame))
                            .collect();
                        // One that is not there was sent for another request, was cut off, or came too late.
                        let gone = |number: i32| {
                            others.contains(&number) || number >= cut - 1 || number <= first + 1
                        };
                        let complete = rule
                            .keys()
                            .all(|number| sent.contains_key(number) || gone(*number))
                            && (!returns || at_rest(&rule));
                        let compared = sent.range(checked..);
                        let frames = compared.clone().count();
                        let mut set = Some((0, 0));
                        for (number, sent) in compared {
                            let frame = rule.get(number).and_then(|rule| same(rule, sent, more));
                            set = set.zip(frame).map(|(a, b)| (a.0 + b.0, a.1 + b.1));
                        }
                        if let (true, Some((values, off))) = (complete, set) {
                            let count = Count {
                                requests: 1,
                                frames,
                                values,
                                off,
                            };
                            best.get_or_insert_with(|| (count, after.clone()));
                            if !found.contains(&rule) {
                                found.push(rule);
                            }
                        }
                    }
                }
            }
            if let Mode::Replace(Reaction::Overlap) = message.mode
                && core == Core::Java
            {
                holds = Holds { hold: 0, ..holds };
            }
            match best {
                Some((one, after)) => {
                    let count = counts.entry(message.kind()).or_default();
                    count.requests += one.requests;
                    count.frames += one.frames;
                    count.values += one.values;
                    count.off += one.off;
                    realizer = after;
                    before.push(found);
                }
                None => {
                    wrong.push(format!(
                        "{}: {message:?}, {} frames",
                        scene.name,
                        sent.len()
                    ));
                    before.push(vec![BTreeMap::new()]);
                }
            }
        }
    }
    for (kind, count) in counts {
        let Count {
            requests,
            frames,
            values,
            off,
        } = count;
        println!(
            "{core:?} {kind:8} {requests:3} requests, {frames:5} frames, {values:6} values, {off} off by 1"
        );
    }
    assert!(wrong.is_empty(), "no draw gives the frames of {wrong:#?}");
}

#[test]
#[ignore = "needs a capture of a running Greta"]
fn javas_rule_gives_javas_frames() {
    check_the_rule(Core::Java);
}

#[test]
#[ignore = "needs a capture of a running greta-core"]
fn javas_rule_gives_the_cores_frames() {
    check_the_rule(Core::Rust);
}

/// The core between two messages.
#[derive(Clone)]
struct State {
    body: Body,
    realizer: Realizer,
}

/// Performs the messages one after the other and gives out the frames in between, trying every plan, until they are the
/// ones the core sent; the core after them. `nearest` is what differs when most of them were right.
fn replay(
    messages: &[Message],
    sent: &[(String, ParamFrame)],
    state: &State,
    nearest: &mut (usize, String),
) -> Option<State> {
    let Some((message, later)) = messages.split_first() else {
        let mut state = state.clone();
        let given = state.body.due(FAR);
        return agrees(&given, sent, true, nearest).then_some(state);
    };
    let plans: Vec<Option<&Vec<Signal>>> = match &message.fml {
        None => vec![None],
        Some(fml) => PLANS[fml].all.iter().map(Some).collect(),
    };
    let append = message.mode == Mode::Append;
    let starts = match append {
        // It was performed when it came; or its start is that moment.
        true => vec![message.sent, message.audio.unwrap()],
        false => message.starts(Core::Rust),
    };
    let ends_matter = later.iter().any(|m| m.mode == Mode::Append);
    let mut tried = HashSet::new();
    for now in starts {
        // The frame of this moment may still have been waiting.
        for number in [0, -1, 1].map(|late| (now * FPS) as i32 + late) {
            let mut before = state.clone();
            let given = before.body.due((f64::from(number) + 0.5) / FPS);
            if !agrees(&given, sent, false, nearest) {
                continue;
            }
            let yaw = before.body.neck_yaw(now);
            for plan in &plans {
                let mut after = before.clone();
                let realized = match plan {
                    None => after.realizer.rest(now),
                    Some(signals) => {
                        let realized = after.realizer.compose(signals, message.mode, yaw, now);
                        realized.unwrap()
                    }
                };
                if message
                    .audio
                    .is_some_and(|start| start != realized.absolute_start)
                {
                    continue;
                }
                after.body.perform(&message.request, &realized);
                let mut hash = DefaultHasher::new();
                for (id, frame) in after.clone().body.due(FAR) {
                    (id, frame.number, frame.values).hash(&mut hash);
                }
                let end = if ends_matter {
                    realized.last_keyframe
                } else {
                    0.0
                };
                if tried.insert((given.len(), hash.finish(), end.to_bits()))
                    && let Some(end) = replay(later, &sent[given.len()..], &after, nearest)
                {
                    return Some(end);
                }
            }
        }
    }
    None
}

/// Whether the frames given are the next ones that were sent, or all of them.
fn agrees(
    given: &[(String, ParamFrame)],
    sent: &[(String, ParamFrame)],
    all: bool,
    nearest: &mut (usize, String),
) -> bool {
    let differs = given.iter().zip(sent).position(|(ours, core)| ours != core);
    let short = given.len().min(sent.len());
    let Some(at) =
        differs.or_else(|| (given.len() > short || (all && sent.len() > short)).then_some(short))
    else {
        return true;
    };
    let left = sent.len() - at;
    if left < nearest.0 {
        let one = |frames: &[(String, ParamFrame)]| {
            let frame = frames.get(at);
            frame.map(|(id, frame)| format!("{} of {id}", frame.number))
        };
        let channel = given
            .get(at)
            .zip(sent.get(at))
            .and_then(|((_, a), (_, b))| {
                let channel = (1..=a.values.len()).find(|c| a.value(*c) != b.value(*c))?;
                Some((channel, a.value(channel), b.value(channel)))
            });
        let (ours, core) = (one(given), one(sent));
        *nearest = (
            left,
            format!("frame {ours:?}, sent {core:?}; channel, ours, sent: {channel:?}"),
        );
    }
    false
}

#[test]
#[ignore = "needs a capture of a running greta-core"]
fn the_body_gives_the_cores_frames_again() {
    let character = camille();
    let body = Body::new(
        Converter::new(character.body.clone()).unwrap(),
        character.holds,
    );
    let mut state = State {
        body,
        realizer: Realizer::new(0.0, character.libraries.clone()),
    };
    let (mut scenes, mut frames, mut wrong) = (0, 0, Vec::new());
    for scene in captured(Core::Rust) {
        let mut nearest = (usize::MAX, String::new());
        scenes += 1;
        frames += scene.frames.len();
        match replay(&scene.messages, &scene.frames, &state, &mut nearest) {
            Some(end) => state = end,
            None => wrong.push(format!("{}: {}", scene.name, nearest.1)),
        }
    }
    println!("{scenes} scenarios, {frames} frames");
    assert!(wrong.is_empty(), "not given again: {wrong:#?}");
}
