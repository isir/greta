//! The window, in a Godot of its own without a screen. Only when asked for, with the program in `GRETA_GODOT`:
//!     GRETA_GODOT=<godot 4.8> cargo test -p greta-avatar --test godot -- --ignored

mod common;

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::bones::{apart, figure, recorded};
use common::running::{Avatar, LONG, broker, camille_plays};
use common::{checkout, repo};
use greta_avatar::characters::{NAMES, convert};
use greta_avatar::figure::{Figure, Place};
use greta_avatar::wire::{Half, Message};
use greta_bus::messages::BusMessage;
use greta_core::math::{Quat, Vec3};
use serde_json::Value;

const FRAME: f64 = 0.04;

fn godot(project: &Path) -> Command {
    let program = std::env::var_os("GRETA_GODOT").expect("GRETA_GODOT names no Godot");
    let mut godot = Command::new(program);
    godot.arg("--headless").arg("--path").arg(project);
    // The last one counts.
    if let Some(sound) = loudspeaker() {
        godot.arg("--audio-driver").arg(sound);
    }
    godot
}

/// Without a screen Godot plays into nothing, and that runs about 4 % too slowly (measured with 4.8). With the name of
/// a real driver (`CoreAudio`, `WASAPI`, `PulseAudio`) in `GRETA_GODOT_SOUND` she is heard, and all of it is checked.
fn loudspeaker() -> Option<String> {
    std::env::var("GRETA_GODOT_SOUND").ok()
}

/// The client's files, copied into a checkout of the test's own, so that Godot writes nothing into the real one.
fn project(checkout: &Path) -> PathBuf {
    let (from, to) = (
        repo().join("renderer/godot"),
        checkout.join("renderer/godot"),
    );
    for folder in ["", "scripts", "shaders", "tests"] {
        std::fs::create_dir_all(to.join(folder)).unwrap();
        for file in std::fs::read_dir(from.join(folder)).unwrap() {
            let file = file.unwrap();
            if file.path().is_file() {
                std::fs::copy(file.path(), to.join(folder).join(file.file_name())).unwrap();
            }
        }
    }
    to
}

/// The window. It ends with this.
struct Window {
    godot: Child,
    log: PathBuf,
    said: PathBuf,
}

impl Window {
    /// For the bridge on this port.
    fn start(checkout: &Path, port: u16) -> Window {
        let (log, said) = (checkout.join("log.jsonl"), checkout.join("said.txt"));
        let output = std::fs::File::create(&said).unwrap();
        let godot = godot(&project(checkout))
            .args(["--", "--port", &port.to_string(), "--log"])
            .arg(&log)
            .stdin(Stdio::null())
            .stderr(output.try_clone().unwrap())
            .stdout(output)
            .spawn()
            .unwrap();
        Window { godot, log, said }
    }

    /// Connected to the test, which speaks to it in place of the bridge.
    fn open(checkout: &Path) -> (Window, Teller) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let window = Window::start(checkout, listener.local_addr().unwrap().port());
        listener.set_nonblocking(true).unwrap();
        let begun = Instant::now();
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(_) if begun.elapsed() < LONG => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => panic!(
                    "no window: {e}\n{}",
                    std::fs::read_to_string(&window.said).unwrap()
                ),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_nodelay(true).unwrap();
        (window, Teller(stream))
    }

    /// Ends it. What it has written into its log, unless it has found a fault.
    fn close(mut self) -> Vec<Value> {
        self.end();
        let said = std::fs::read_to_string(&self.said).unwrap();
        for line in said.lines() {
            // Godot says who it is, and nothing else.
            assert!(
                line.is_empty() || line.starts_with("Godot Engine v4.8"),
                "{said}"
            );
        }
        let log = std::fs::read_to_string(&self.log).unwrap();
        let whole = &log[..log.rfind('\n').map_or(0, |end| end + 1)];
        let lines = whole.lines();
        lines
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn end(&mut self) {
        let _ = self.godot.kill();
        let _ = self.godot.wait();
    }
}

struct Teller(TcpStream);

impl Teller {
    fn tell(&mut self, message: &Message) {
        self.0.write_all(&message.encode()).unwrap();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.end();
    }
}

fn hello(character: &str, glb: &Path, figure: &Figure) -> Message {
    Message::Hello {
        character: character.into(),
        glb: glb.to_str().unwrap().replace('\\', "/"),
        bones: figure
            .bones()
            .iter()
            .map(|bone| bone.name.clone())
            .collect(),
    }
}

fn poses(figure: &Figure, frame: i32, body: &[Option<i32>], face: &[Option<i32>]) -> [Message; 2] {
    [
        (Half::Body, figure.body(body)),
        (Half::Face, figure.face(face)),
    ]
    .map(|(half, bones)| Message::Pose { half, frame, bones })
}

/// What the skeleton holds in a line of the log.
fn held(line: &Value) -> Vec<Place> {
    let bones = line["bones"].as_array().unwrap().iter();
    let bone = |bone: &Value| {
        let n: Vec<f64> = bone
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_f64().unwrap())
            .collect();
        let vector = |at: usize| Vec3 {
            x: n[at],
            y: n[at + 1],
            z: n[at + 2],
        };
        Place {
            turn: Quat {
                x: n[0],
                y: n[1],
                z: n[2],
                w: n[3],
            },
            place: vector(4),
            size: vector(7),
        }
    };
    bones.map(bone).collect()
}

/// `way` of the way from one to the other, on the shortest arc.
fn between(a: Place, b: Place, way: f64) -> Place {
    let (p, q) = (a.turn, b.turn);
    let cosine = p.x * q.x + p.y * q.y + p.z * q.z + p.w * q.w;
    let angle = cosine.abs().min(1.0).acos();
    let (from, to) = if angle < 1e-6 {
        (1.0 - way, way)
    } else {
        let share = |part: f64| (part * angle).sin() / angle.sin();
        (share(1.0 - way), share(way))
    };
    let to = to * cosine.signum();
    Place {
        turn: Quat {
            x: from * p.x + to * q.x,
            y: from * p.y + to * q.y,
            z: from * p.z + to * q.z,
            w: from * p.w + to * q.w,
        },
        place: a.place + (b.place - a.place) * way,
        size: a.size + (b.size - a.size) * way,
    }
}

/// Every fourth frame of 05, in real time. In every picture that Godot makes, every bone is where it should be: at the
/// last pose, or on the way to the next one in the last 40 ms before it.
fn the_bones_it_is_told(character: &str) {
    let folder = format!("{character} dans Gréta été");
    let checkout = checkout(&folder, &character_files(character));
    let glb = convert(&checkout, character).unwrap();
    let figure = figure(character);
    let start: Vec<Place> = figure.start().to_vec();
    let kept = recorded(character).1;
    let kept: Vec<_> = kept
        .iter()
        .filter(|f| f.name.starts_with("kept-"))
        .collect();
    assert_eq!(kept.len(), 23);

    let (window, mut teller) = Window::open(&checkout);
    teller.tell(&hello(character, &glb, &figure));
    for message in poses(&figure, -1, &[], &[]) {
        teller.tell(&message);
    }
    // What the whole figure is at each frame.
    let mut frames = Vec::new();
    let begun = Instant::now();
    for (i, recorded) in kept.iter().enumerate() {
        let frame = 4 * i as i32;
        let due = Duration::from_secs_f64(f64::from(frame) * FRAME);
        std::thread::sleep(due.saturating_sub(begun.elapsed()));
        let mut whole = start.clone();
        for message in poses(&figure, frame, &recorded.body, &recorded.face) {
            teller.tell(&message);
            let Message::Pose { bones, .. } = message else {
                unreachable!()
            };
            for (bone, place) in bones {
                whole[usize::from(bone)] = place;
            }
        }
        frames.push((f64::from(frame), whole));
    }
    std::thread::sleep(Duration::from_millis(500));
    let log = window.close();

    let (mut still, mut moving, mut most) = (0, 0, 0.0f64);
    for line in &log {
        let frame = line["time"].as_f64().unwrap() / FRAME;
        let last = frames.iter().rposition(|(number, _)| *number <= frame);
        let next = frames.get(last.map_or(0, |at| at + 1));
        let last = last.map_or(&start, |at| &frames[at].1);
        let way = next.map_or(0.0, |(number, _)| (frame - (number - 1.0)).max(0.0));
        if way > 0.0 {
            moving += 1;
        } else {
            still += 1;
        }
        let found = held(line);
        assert_eq!(found.len(), start.len());
        for (bone, found) in found.into_iter().enumerate() {
            let expected = match next {
                Some((_, next)) if way > 0.0 => between(last[bone], next[bone], way),
                _ => last[bone],
            };
            let apart = apart(found, expected);
            let name = &figure.bones()[bone].name;
            assert!(apart <= 1e-5, "{name} at {frame}: {apart:e} apart");
            most = most.max(apart);
        }
    }
    println!("{character}: {still} pictures at a pose, {moving} between two, {most:e} apart");
    // Without a screen it may make thousands, or few on a slow computer.
    assert!(still > 20 && moving > 5, "{still} and {moving} pictures");
}

fn character_files(name: &str) -> Vec<String> {
    let mut files = vec!["autodesk.material".to_string()];
    let own = ["body.mesh", "body.skeleton", "color.jpg", "hair_color.jpg"];
    let own = own.map(|file| format!("{name}/{file}"));
    let media = repo().join("bin/Player/Data/media");
    files.extend(own.into_iter().filter(|file| media.join(file).is_file()));
    files
}

#[test]
#[ignore = "needs Godot"]
fn godot_holds_the_bones_it_is_told_camille() {
    the_bones_it_is_told("camille");
}

#[test]
#[ignore = "needs Godot"]
fn godot_holds_the_bones_it_is_told_lena() {
    the_bones_it_is_told("lena");
}

/// How far the jaw is open, in radians.
fn opened(jaw: Place, shut: Place) -> f64 {
    let (a, b) = (jaw.turn, shut.turn);
    let cosine = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
    2.0 * cosine.abs().min(1.0).acos()
}

/// The whole chain, with the core and the bridge: Camille says something, and what Godot plays and shows belongs
/// together as in what the core has sent, to a frame.
async fn lips_and_voice(name: &str) {
    const OPEN: f64 = 0.02;
    let figure = figure("camille");
    let jaw = figure
        .bones()
        .iter()
        .position(|bone| bone.name == "Jaw")
        .unwrap();
    let shut = figure.start()[jaw];

    let checkout = checkout(&format!("lips {name}"), &character_files("camille"));
    convert(&checkout, "camille").unwrap();
    let broker = broker(0);
    let mut avatar = Avatar::start(&checkout, broker.port()).await;
    avatar.hears_the_core().await;
    let window = Window::start(&checkout, avatar.port());
    avatar.says("greta-avatar: a window has connected").await;

    // From the core: when the sound begins and how long it is, and how far the jaw is open at each frame.
    let (mut start, mut length, mut frames) = (None, 0.0, Vec::new());
    let mut channels = Vec::new();
    camille_plays(name, &broker, async |said| match said {
        BusMessage::Audio(audio) => {
            start = Some(audio.start_s);
            length = audio.pcm.len() as f64 / 2.0 / audio.format.sample_rate;
        }
        BusMessage::Fap { frames: sent, .. } => {
            for frame in sent {
                channels.resize(frame.values.len(), None);
                for (now, new) in channels.iter_mut().zip(frame.values) {
                    *now = new.or(*now);
                }
                let face = figure.face(&channels);
                let bone = face.iter().find(|(bone, _)| usize::from(*bone) == jaw);
                frames.push((f64::from(frame.number), opened(bone.unwrap().1, shut)));
            }
        }
        _ => {}
    })
    .await;
    let start = start.expect("no sound");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let log = window.close();
    let number = |line: &Value, key: &str| line[key].as_f64().unwrap();

    // From the first sound to the first open jaw, there and here.
    let next = frames
        .iter()
        .position(|(_, open)| *open > OPEN)
        .expect("the jaw stays shut");
    let ((before, a), (after, b)) = (frames[next - 1], frames[next]);
    assert_eq!(before + 1.0, after, "a gap in the frames");
    let sent = (before + (OPEN - a) / (b - a)) * FRAME - start;
    let open = log
        .iter()
        .find(|line| opened(held(line)[jaw], shut) > OPEN)
        .unwrap();
    let begins = log
        .iter()
        .find(|line| line["heard"]["r1"].is_number())
        .expect("no sound");
    let shown = number(open, "now") - (number(begins, "now") - number(&begins["heard"], "r1"));
    println!("{name}: the jaw opens {sent:.3} s after the sound begins; in Godot {shown:.3} s");
    assert!((shown - sent).abs() <= FRAME, "{shown} instead of {sent}");

    // And then, in every picture, the sound is where the picture is; without a loudspeaker it may fall behind.
    let slow = if loudspeaker().is_some() { 0.0 } else { 0.1 };
    let heard = |line: &Value| line["heard"]["r1"].as_f64();
    let playing: Vec<_> = log.iter().filter(|line| heard(line).is_some()).collect();
    let mut most = 0.0f64;
    for line in &playing {
        let shown = number(line, "time") - start;
        let apart = heard(line).unwrap() - shown;
        assert!(
            apart <= FRAME && -apart <= FRAME + slow * shown,
            "{apart} s apart at {shown}"
        );
        if apart.abs() > most.abs() {
            most = apart;
        }
    }
    let played = number(playing[playing.len() - 1], "now") - number(playing[0], "now");
    println!(
        "{name}: {played:.2} of {length:.2} s heard, at most {most:.4} s apart from the picture"
    );
    let whole = length - 0.2..=length * (1.0 + slow) + 0.2;
    assert!(whole.contains(&played), "{played} of {length} s heard");
}

#[tokio::test]
#[ignore = "needs Godot"]
async fn lips_and_voice_stay_together_01() {
    lips_and_voice("01-salutation").await;
}

#[tokio::test]
#[ignore = "needs Godot"]
async fn lips_and_voice_stay_together_05() {
    lips_and_voice("05-geste-iconique").await;
}

/// All nine load, one after the other in one window, and stand as in Ogre's file.
#[test]
#[ignore = "needs Godot"]
fn every_character_loads() {
    let files: Vec<String> = NAMES
        .iter()
        .flat_map(|name| character_files(name))
        .collect();
    let checkout = checkout("all nine", &files);
    let (window, mut teller) = Window::open(&checkout);
    for name in NAMES {
        let glb = convert(&checkout, name).unwrap();
        teller.tell(&hello(name, &glb, &figure(name)));
        for message in poses(&figure(name), 0, &[], &[]) {
            teller.tell(&message);
        }
        // Until a picture shows her: the last line of the log has her bones.
        let start = figure(name).start().to_vec();
        let begun = Instant::now();
        loop {
            let log = std::fs::read_to_string(&window.log).unwrap_or_default();
            let last = log
                .lines()
                .rev()
                .find_map(|line| serde_json::from_str(line).ok());
            let near = |line: &Value| {
                let held = held(line);
                let mut pairs = held.iter().zip(&start);
                held.len() == start.len() && pairs.all(|(a, b)| apart(*a, *b) <= 1e-5)
            };
            if last.as_ref().is_some_and(near) {
                break;
            }
            let said = std::fs::read_to_string(&window.said).unwrap();
            assert!(begun.elapsed() < LONG, "{name} does not come: {said}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    window.close();
}

/// The client's own tests (`renderer/godot/tests/run.gd`).
#[test]
#[ignore = "needs Godot"]
fn the_clients_own_tests() {
    let project = project(&checkout("client tests", &[] as &[&str]));
    let mut godot = godot(&project);
    let output = godot.args(["--script", "tests/run.gd"]).output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let said = text(&output.stdout) + &text(&output.stderr);
    println!("{said}");
    assert!(output.status.success() && said.contains(" 0 faults"));
    assert!(!said.contains("ERROR"));
}
