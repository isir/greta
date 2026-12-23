//! What OpenFace sees of the user's face, passed on to the models that listen.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::task::JoinSet;
use tokio::time::sleep;
use zeromq::{Socket, SocketEvent, SocketOptions, SocketRecv, SubSocket, ZmqError};

use super::say;

/// How many lines wait for a model that reads too slowly, beside those that the system holds: two seconds of camera.
/// The oldest ones are dropped.
pub const WAITING: usize = 64;
/// How long after an attempt to connect the next one comes.
const AGAIN: Duration = Duration::from_secs(2);
const OPENFACE: &str = "OpenFace";

/// How many action units are passed on: the first ones by their names.
const UNITS: usize = 17;
/// What follows them.
const REST: [&str; 10] = [
    "gaze_angle_x",
    "gaze_angle_y",
    "gaze_0_x",
    "gaze_0_y",
    "pose_Rx",
    "pose_Ry",
    "pose_Rz",
    "pose_Tx",
    "pose_Ty",
    "pose_Tz",
];

/// Where the values of a frame are, by the last header.
#[derive(Debug, Clone, Default)]
pub struct Columns {
    count: usize,
    /// The time, the units and the rest; `None` for a column that OpenFace does not send, which is 0.
    places: Vec<Option<usize>>,
}

impl Columns {
    /// The line to pass on for a message of OpenFace, without its end; none for a header. An error if it is neither a
    /// header nor a frame that can be read; the header before then still counts.
    pub fn read(&mut self, message: &str) -> Result<Option<String>, String> {
        if let Some(names) = message.strip_prefix("HEADER:") {
            *self = Columns::of(names);
            return Ok(None);
        }
        let Some(values) = message.strip_prefix("DATA:") else {
            let begin: String = message.chars().take(20).collect();
            return Err(format!("neither a header nor data: {begin:?}"));
        };
        if self.count == 0 {
            return Err("data before the first header".into());
        }
        let values: Vec<&str> = values.split(',').map(str::trim).collect();
        if values.len() < self.count {
            let (got, count) = (values.len(), self.count);
            return Err(format!("{got} values for {count} columns"));
        }
        let mut line = String::new();
        for (i, place) in self.places.iter().enumerate() {
            let text = place.map_or("0", |place| values[place]);
            let value = text.parse().ok().filter(|value: &f64| value.is_finite());
            let value = value.ok_or_else(|| format!("not a number: {text:?}"))?;
            // OpenFace gives 0 to 5, the models want 0 to 1.
            let is_unit = (1..=UNITS).contains(&i);
            let value = if is_unit { value / 5.0 } else { value };
            let comma = if i == 0 { "" } else { "," };
            write!(line, "{comma}{value}").expect("a string takes everything");
        }
        Ok(Some(line))
    }

    fn of(names: &str) -> Columns {
        let names: Vec<&str> = names.split(',').map(str::trim).collect();
        let place: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let is_unit = |name: &str| {
            let number = name
                .strip_prefix("AU")
                .and_then(|name| name.strip_suffix("_r"));
            number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        };
        let units: BTreeMap<&str, usize> = place
            .iter()
            .map(|(name, place)| (*name, *place))
            .filter(|(name, _)| is_unit(name))
            .collect();
        let units = units.into_values().map(Some);
        let mut places = vec![place.get("timestamp").copied()];
        places.extend(units.chain([None; UNITS]).take(UNITS));
        places.extend(REST.map(|name| place.get(name).copied()));
        Columns {
            count: names.len(),
            places,
        }
    }
}

/// Reads OpenFace, and passes on what it says. Ends when dropped.
#[derive(Debug)]
pub struct Relay {
    _tasks: JoinSet<()>,
}

impl Relay {
    /// From the publisher at `from` to each model of `to`, all `host:port`. They can come and go in any order.
    pub fn start(from: &str, to: &[String]) -> Relay {
        let (lines, _) = broadcast::channel(WAITING);
        let mut tasks = JoinSet::new();
        for to in to {
            tasks.spawn(pass_on(to.clone(), lines.clone()));
        }
        tasks.spawn(read(from.to_string(), lines));
        Relay { _tasks: tasks }
    }
}

async fn read(from: String, lines: broadcast::Sender<Arc<str>>) {
    let mut columns = Columns::default();
    // Why there is no connection, and below, that a message was skipped: each is told once.
    let mut refused = String::new();
    say(OPENFACE, &format!("waiting for {from}"));
    loop {
        // The crate connects again by itself, but after a while only every 30 s.
        let mut options = SocketOptions::default();
        options.connect_timeout(AGAIN);
        let mut socket = SubSocket::with_options(options);
        let mut events = socket.monitor();
        let connected = async {
            socket.subscribe("").await?;
            socket.connect(&format!("tcp://{from}")).await
        };
        match connected.await {
            Ok(()) => {}
            // It is not there.
            Err(ZmqError::ConnectTimeout(_)) => continue,
            Err(e) => {
                let why = format!("{from} cannot be read: {e}");
                if why != refused {
                    say(OPENFACE, &why);
                    refused = why;
                }
                sleep(AGAIN).await;
                continue;
            }
        }
        say(OPENFACE, "connected");
        refused.clear();
        let mut skipped = false;
        loop {
            let message = tokio::select! {
                // First what it still said.
                biased;
                message = socket.recv() => message,
                event = events.next() => match event {
                    Some(SocketEvent::Disconnected(_)) | None => break,
                    Some(_) => continue,
                },
            };
            let Ok(message) = message else { break };
            for part in message.iter() {
                match columns.read(&String::from_utf8_lossy(part)) {
                    // Nobody may be there to get it.
                    Ok(Some(line)) => drop(lines.send(format!("{line}\n").into())),
                    Ok(None) => skipped = false,
                    Err(why) if !skipped => {
                        skipped = true;
                        say(OPENFACE, &format!("a message was skipped: {why}"));
                    }
                    Err(_) => {}
                }
            }
        }
        say(OPENFACE, "the connection has ended");
    }
}

/// Each line to the model at `to`, whenever it is there.
async fn pass_on(to: String, lines: broadcast::Sender<Arc<str>>) {
    loop {
        if let Ok(stream) = TcpStream::connect(&to).await {
            let next = lines.subscribe();
            say(OPENFACE, &format!("passed on to {to}"));
            deliver(stream, next).await;
            say(OPENFACE, &format!("{to} has left"));
        }
        sleep(AGAIN).await;
    }
}

/// Until the model leaves.
async fn deliver(stream: TcpStream, mut lines: broadcast::Receiver<Arc<str>>) {
    let _ = stream.set_nodelay(true);
    let (mut read, mut write) = stream.into_split();
    let send = async {
        loop {
            match lines.recv().await {
                Ok(line) => {
                    if write.write_all(line.as_bytes()).await.is_err() {
                        return;
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    };
    // It says nothing, but its end is seen here.
    let gone = async { while read.read(&mut [0; 1024]).await.is_ok_and(|n| n > 0) {} };
    tokio::select! {
        () = send => {}
        () = gone => {}
    }
}
