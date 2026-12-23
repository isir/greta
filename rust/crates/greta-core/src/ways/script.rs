//! One of Greta's Python scripts: the core starts it, it connects to a port of the core for what it is asked, and
//! answers on its output.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread;

use greta_tts::child::{Program, Running, Talk, spawn};

use super::net::{Port, Said};
use super::say;

/// The least time between two starts, in seconds.
const APART: f64 = 5.0;

/// The Python that `variable` names in `value` (a path, relative to `repo`, or a name on the `PATH`), with `script`,
/// relative to `bin/Common/Data`, and the port that it connects to. An error says what to set.
pub fn program(
    variable: &str,
    value: Option<&OsStr>,
    script: &str,
    port: u16,
    repo: &Path,
) -> Result<Program, String> {
    let python = value.filter(|name| !name.is_empty()).map(Path::new);
    let python = python.ok_or_else(|| {
        format!("set {variable} to the Python of the environment in which {script} runs")
    })?;
    let script = repo.join("bin/Common/Data").join(script);
    Ok(Program {
        path: match python.components().count() {
            1 => python.into(),
            _ => repo.join(python),
        },
        args: vec!["-u".into(), script.clone().into(), port.to_string().into()],
        dir: script.parent().unwrap_or(repo).into(),
        env: vec![("PYTHONIOENCODING".into(), "utf-8".into())],
    })
}

/// Something that happened to a script.
#[derive(Debug)]
pub enum Did {
    /// At its port.
    Port(Said),
    /// A line of its output; `None` when that has ended.
    Output(Option<String>),
}

/// What that means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    /// It has connected.
    Came,
    /// A line of its output.
    Line(String),
    /// It has ended, and what it was asked is lost.
    Ended,
}

/// A script that is started again when it is needed. Dropping this ends it, and what it has started.
pub struct Script {
    /// For the lines on the output.
    name: &'static str,
    program: Program,
    // Before the port: an end of the connection is something that the scripts write about.
    running: Option<Runs>,
    port: Port,
    tell: Arc<dyn Fn(Did) + Send + Sync>,
    /// When it was last started.
    started: f64,
    connected: bool,
    /// The script has ended, and the end of its connection is still to be told: perhaps when the next one runs.
    leaving: bool,
    /// What it is asked before it has connected.
    waiting: Vec<Vec<u8>>,
}

struct Runs {
    /// `None` once it was ended; the end of its output is still to come.
    program: Option<Running>,
    /// Its input, on which nothing is said. It stays open, as in Java.
    _input: Sender<Vec<u8>>,
}

impl Script {
    /// Opens `port`, or any free one for 0, and starts the `program` for it, at the time 0. What happens is told to
    /// `tell`, and goes from there to [`Script::handle`].
    pub async fn open(
        name: &'static str,
        port: u16,
        program: impl FnOnce(u16) -> Result<Program, String>,
        tell: impl Fn(Did) + Send + Sync + 'static,
    ) -> Result<Script, String> {
        let tell: Arc<dyn Fn(Did) + Send + Sync> = Arc::new(tell);
        let told = tell.clone();
        let said = move |said| told(Did::Port(said));
        // What it says there, it says on its output too.
        let port = Port::open_unread(port, said).await?;
        let mut script = Script {
            name,
            program: program(port.port())?,
            running: None,
            port,
            tell,
            started: 0.0,
            connected: false,
            leaving: false,
            waiting: Vec::new(),
        };
        script.start(0.0)?;
        Ok(script)
    }

    pub fn port(&self) -> &Port {
        &self.port
    }

    fn start(&mut self, now: f64) -> Result<(), String> {
        self.started = now;
        let (program, Talk { requests, lines }) = spawn(&self.program)
            .map_err(|why| format!("{} cannot be started: {why}", self.program.path.display()))?;
        self.running = Some(Runs {
            program: Some(program),
            _input: requests,
        });
        let tell = self.tell.clone();
        thread::spawn(move || {
            for line in lines {
                let ended = line.is_none();
                tell(Did::Output(line));
                if ended {
                    break;
                }
            }
        });
        Ok(())
    }

    /// Asks it for something; `line` with its end. If it does not run it is started, but not before 5 s after its last
    /// start. False when that fails, and `line` is lost.
    pub fn send(&mut self, line: Vec<u8>, now: f64) -> bool {
        if self.connected && self.port.send(&line) {
            return true;
        }
        self.waiting.push(line);
        self.poll(now)
    }

    /// Tells it something that has no sense later, `line` with its end; whether it is there. If not, what it was to be
    /// asked is taken back: the script of DeepGram reads one line at a time, and would take two that wait for one.
    pub fn send_now(&mut self, line: &[u8]) -> bool {
        let sent = self.connected && self.port.send(line);
        if !sent {
            self.waiting.clear();
        }
        sent
    }

    /// When to call [`Script::poll`].
    pub fn next_due(&self) -> Option<f64> {
        let needed = self.running.is_none() && !self.waiting.is_empty();
        needed.then_some(self.started + APART)
    }

    /// Starts it if that is due. False when it cannot be started, and what it was asked is lost.
    pub fn poll(&mut self, now: f64) -> bool {
        if !self.next_due().is_some_and(|due| due <= now) {
            return true;
        }
        let Err(why) = self.start(now) else {
            return true;
        };
        self.waiting.clear();
        say(self.name, &why);
        false
    }

    pub fn handle(&mut self, did: Did, now: f64) -> Heard {
        match did {
            Did::Port(Said::Came) => {
                say(self.name, "connected");
                self.connected = true;
                for line in std::mem::take(&mut self.waiting) {
                    self.send(line, now);
                }
                Heard::Came
            }
            Did::Port(Said::Line(_)) => Heard::Nothing,
            Did::Port(Said::Left) => {
                if std::mem::take(&mut self.leaving) {
                    return Heard::Nothing;
                }
                self.connected = false;
                // The scripts connect once: one that goes on would not hear anything any more.
                if let Some(runs) = &mut self.running {
                    runs.program = None;
                }
                Heard::Nothing
            }
            Did::Output(Some(line)) => Heard::Line(line),
            Did::Output(None) => {
                say(self.name, "the script has ended");
                self.running = None;
                self.leaving |= std::mem::take(&mut self.connected);
                self.waiting.clear();
                Heard::Ended
            }
        }
    }
}
