//! What OpenFace sees of the user, passed on to the models.

use std::net::Ipv4Addr;
use std::time::Duration;

use greta_core::ways::openface::{Columns, Relay, WAITING};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use zeromq::{PubSocket, Socket, SocketSend};

const PATIENCE: Duration = Duration::from_secs(30);

fn fixture(name: &str) -> String {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ways/");
    std::fs::read_to_string(format!("{folder}{name}")).unwrap()
}

fn numbers(line: &str) -> Vec<f64> {
    line.split(',')
        .map(|field| field.parse().unwrap())
        .collect()
}

/// As both models read them, with `float()`.
#[test]
fn frames_give_javas_lines() {
    let mut columns = Columns::default();
    let messages = fixture("openface.messages");
    let read = messages.lines().map(|message| columns.read(message));
    let lines: Vec<String> = read.filter_map(|line| line.unwrap()).collect();
    let java = fixture("openface.lines");
    assert_eq!(lines.len(), 50);
    assert_eq!(java.lines().count(), 50);
    for (i, (line, java)) in lines.iter().zip(java.lines()).enumerate() {
        assert_eq!(numbers(line).len(), 28, "frame {i}");
        assert_eq!(numbers(line), numbers(java), "frame {i}");
    }
}

/// The names of the 28 columns that are passed on, and as many values.
const HEADER: &str = "HEADER:timestamp, AU01_r, AU02_r, AU04_r, AU05_r, AU06_r, AU07_r, AU09_r, AU10_r, AU12_r, \
    AU14_r, AU15_r, AU17_r, AU20_r, AU23_r, AU25_r, AU26_r, AU45_r, gaze_angle_x, gaze_angle_y, gaze_0_x, gaze_0_y, \
    pose_Rx, pose_Ry, pose_Rz, pose_Tx, pose_Ty, pose_Tz";

/// A frame whose time is `time`, all else 0.
fn data(time: &str) -> String {
    format!("DATA:{time}{}", ", 0".repeat(27))
}

/// The line that a model gets for it.
fn line(time: &str) -> String {
    format!("{time}{}", ",0".repeat(27))
}

#[test]
fn what_cannot_be_read_is_an_error() {
    let mut columns = Columns::default();
    let why = columns.read(&data("1")).unwrap_err();
    assert!(why.contains("header"), "{why}");
    assert_eq!(columns.read(HEADER), Ok(None));
    assert_eq!(columns.read(&data("1")), Ok(Some(line("1"))));
    for bad in [
        "",
        "hello",
        "DATA:",
        "DATA:1,2,3",
        &data("nan"),
        &data("inf"),
        &data("x"),
    ] {
        assert!(columns.read(bad).is_err(), "{bad:?}");
    }
    // And the next one is read again.
    assert_eq!(columns.read(&data("2")), Ok(Some(line("2"))));
}

#[test]
fn a_new_header_counts() {
    let mut columns = Columns::default();
    columns.read(HEADER).unwrap();
    // A column that is not there is 0, and fewer units than 17 are filled up, as in Java.
    columns
        .read("HEADER:AU12_r,confidence,timestamp,AU01_r,AU01_c")
        .unwrap();
    let read = columns.read("DATA:5,0.9,7,2.5,1").unwrap().unwrap();
    let mut expected = vec![0.0; 28];
    (expected[0], expected[1], expected[2]) = (7.0, 0.5, 1.0);
    assert_eq!(numbers(&read), expected);
}

/// A model, which listens as the Python ones do.
struct Model {
    listener: TcpListener,
}

impl Model {
    async fn new() -> Model {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        Model { listener }
    }

    fn address(&self) -> String {
        self.listener.local_addr().unwrap().to_string()
    }

    async fn connected(&self) -> Lines<BufReader<TcpStream>> {
        let accepted = timeout(PATIENCE, self.listener.accept()).await;
        let (stream, _) = accepted.expect("the core did not connect").unwrap();
        BufReader::new(stream).lines()
    }
}

async fn next(model: &mut Lines<BufReader<TcpStream>>) -> String {
    let next = timeout(PATIENCE, model.next_line()).await;
    next.expect("no line").unwrap().expect("closed")
}

/// OpenFace, on a port of its own.
struct OpenFace {
    socket: PubSocket,
    address: String,
}

impl OpenFace {
    async fn new(port: u16) -> OpenFace {
        let mut socket = PubSocket::new();
        let bound = socket.bind(&format!("tcp://127.0.0.1:{port}")).await;
        let address = bound.unwrap().to_string();
        let address = address.strip_prefix("tcp://").unwrap().to_string();
        OpenFace { socket, address }
    }

    async fn say(&mut self, message: &str) {
        self.socket.send(message.into()).await.unwrap();
    }

    /// Says the header and time 0 over and over until each of `models` has got a line: a subscriber that is not there
    /// yet misses what is said.
    async fn begin(&mut self, models: &mut [&mut Lines<BufReader<TcpStream>>]) {
        for model in models {
            let begun = async {
                loop {
                    self.say(HEADER).await;
                    self.say(&data("0")).await;
                    let wait = Duration::from_millis(20);
                    if let Ok(got) = timeout(wait, model.next_line()).await {
                        assert_eq!(got.unwrap().unwrap(), line("0"));
                        return;
                    }
                }
            };
            timeout(PATIENCE, begun).await.expect("nothing came");
        }
    }
}

/// The first line of `model` that is not of the beginning.
async fn after_the_beginning(model: &mut Lines<BufReader<TcpStream>>) -> String {
    loop {
        let got = next(model).await;
        if got != line("0") {
            return got;
        }
    }
}

#[tokio::test]
async fn every_model_gets_every_line() {
    let mut openface = OpenFace::new(0).await;
    let (first, second) = (Model::new().await, Model::new().await);
    let to = [first.address(), second.address()];
    let _relay = Relay::start(&openface.address, &to);
    let (mut first, mut second) = (first.connected().await, second.connected().await);
    openface.begin(&mut [&mut first, &mut second]).await;
    for time in 1..=40 {
        openface.say(&data(&time.to_string())).await;
    }
    for model in [&mut first, &mut second] {
        assert_eq!(after_the_beginning(model).await, line("1"));
        for time in 2..=40 {
            assert_eq!(next(model).await, line(&time.to_string()));
        }
    }
}

#[tokio::test]
async fn a_model_that_comes_late_gets_the_next_line() {
    let mut openface = OpenFace::new(0).await;
    let here = Model::new().await;
    // Nobody listens there yet.
    let late = Model::new().await;
    let address = late.address();
    drop(late);
    let _relay = Relay::start(&openface.address, &[here.address(), address.clone()]);
    let mut here = here.connected().await;
    openface.begin(&mut [&mut here]).await;
    openface.say(&data("1")).await;
    assert_eq!(after_the_beginning(&mut here).await, line("1"));
    let late = Model {
        listener: TcpListener::bind(address).await.unwrap(),
    };
    let mut late = late.connected().await;
    // It is connected here before the relay knows.
    openface.begin(&mut [&mut late]).await;
    openface.say(&data("2")).await;
    assert_eq!(after_the_beginning(&mut late).await, line("2"));
}

#[tokio::test]
async fn a_model_that_leaves_can_come_back() {
    let mut openface = OpenFace::new(0).await;
    let model = Model::new().await;
    let _relay = Relay::start(&openface.address, &[model.address()]);
    for time in ["1", "2", "3"] {
        // Nothing is sent while it is away: that it has left is seen all the same.
        let mut connected = model.connected().await;
        openface.begin(&mut [&mut connected]).await;
        openface.say(&data(time)).await;
        assert_eq!(after_the_beginning(&mut connected).await, line(time));
    }
}

/// One reads nothing: the other gets every line, and the slow one the last ones when it goes on.
#[tokio::test]
async fn a_slow_model_holds_up_nobody() {
    let mut openface = OpenFace::new(0).await;
    let (quick, slow) = (Model::new().await, Model::new().await);
    let to = [quick.address(), slow.address()];
    let _relay = Relay::start(&openface.address, &to);
    let (mut quick, mut slow) = (quick.connected().await, slow.connected().await);
    openface.begin(&mut [&mut quick, &mut slow]).await;
    // 34 MB, more than what the systems hold for a connection.
    let long = |time: usize| format!("DATA:{time}{}", ", 1e300".repeat(27));
    let count = 4000;
    for time in 1..=count {
        openface.say(&long(time)).await;
        let got = after_the_beginning(&mut quick).await;
        assert_eq!(numbers(&got)[0], time as f64);
    }
    let mut last = 0.0;
    let mut got = 0;
    while last < count as f64 {
        let time = numbers(&after_the_beginning(&mut slow).await)[0];
        assert!(time > last, "{time} after {last}");
        (last, got) = (time, got + 1);
    }
    assert!((WAITING..count).contains(&got), "{got} of {count}");
}

#[tokio::test]
async fn a_publisher_that_comes_late_is_found() {
    let model = Model::new().await;
    let free = Model::new().await;
    let address = free.address();
    let port = free.listener.local_addr().unwrap().port();
    drop(free);
    let _relay = Relay::start(&address, &[model.address()]);
    let mut model = model.connected().await;
    // Longer than one attempt to connect.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    for time in ["1", "2"] {
        let mut openface = OpenFace::new(port).await;
        openface.begin(&mut [&mut model]).await;
        openface.say(&data(time)).await;
        assert_eq!(after_the_beginning(&mut model).await, line(time));
        openface.socket.close().await;
    }
}

#[tokio::test]
async fn it_ends_when_dropped() {
    let mut openface = OpenFace::new(0).await;
    let model = Model::new().await;
    let relay = Relay::start(&openface.address, &[model.address()]);
    let mut connected = model.connected().await;
    openface.begin(&mut [&mut connected]).await;
    drop(relay);
    let ended = async { while let Ok(Some(_)) = connected.next_line().await {} };
    timeout(PATIENCE, ended).await.expect("it goes on");
}
