//! The ports of the ways in: one program after the other, line by line.

use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use greta_core::ways::net::{LONGEST, Port, Reach, Said, admits};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(20);

/// A port that is open, and what its clients say.
struct Open {
    port: Port,
    said: UnboundedReceiver<Said>,
}

impl Open {
    async fn new(hello: Option<&'static str>) -> Open {
        let (tell, said) = unbounded_channel();
        let tell = move |said| drop(tell.send(said));
        let port = Port::open(0, Reach::Localhost, hello, tell).await.unwrap();
        Open { port, said }
    }

    async fn client(&self) -> TcpStream {
        connect(self.port.port()).await
    }

    async fn next(&mut self) -> Said {
        let next = timeout(PATIENCE, self.said.recv()).await;
        next.expect("nothing said").expect("the port is gone")
    }

    /// The next lines, as many as asked for.
    async fn lines(&mut self, count: usize) -> Vec<String> {
        let mut lines = Vec::new();
        while lines.len() < count {
            match self.next().await {
                Said::Line(line) => lines.push(line),
                other => panic!("{other:?} after {lines:?}"),
            }
        }
        lines
    }
}

async fn connect(port: u16) -> TcpStream {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap()
}

/// Everything that the client gets until its connection ends.
async fn everything(client: &mut TcpStream) -> String {
    let mut got = Vec::new();
    // A connection that is cut off may end with an error.
    let _ = timeout(PATIENCE, client.read_to_end(&mut got))
        .await
        .expect("it goes on");
    String::from_utf8(got).unwrap()
}

/// DeepGram.py sends each sentence there too, without an end.
#[tokio::test]
async fn what_nobody_reads_ends_nothing() {
    let (tell, mut said) = unbounded_channel();
    let tell = move |what| drop(tell.send(what));
    let port = Port::open_unread(0, tell).await.unwrap();
    let mut next = async || timeout(PATIENCE, said.recv()).await.expect("nothing said");
    let mut client = connect(port.port()).await;
    assert_eq!(next().await, Some(Said::Came));
    // More than the system keeps for a reader that is late.
    let much = vec![b'a'; 200 * LONGEST];
    let sent = timeout(PATIENCE, client.write_all(&much)).await;
    sent.expect("it is not read").unwrap();
    assert!(port.send(b"FR\n"));
    let mut got = [0; 3];
    client.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"FR\n");
    drop(client);
    assert_eq!(next().await, Some(Said::Left));
}

#[tokio::test]
async fn lines_arrive_whole() {
    let mut open = Open::new(None).await;
    let mut client = open.client().await;
    assert_eq!(open.next().await, Said::Came);
    client.set_nodelay(true).unwrap();
    let text = "un\ndeux\r\n\nété, \u{153}uf\nin\r side\nthe last one has no end";
    // One byte in a packet, the letters of two bytes cut in the middle.
    for byte in text.as_bytes() {
        client.write_all(&[*byte]).await.unwrap();
        tokio::task::yield_now().await;
    }
    client.shutdown().await.unwrap();
    let expected = ["un", "deux", "", "été, \u{153}uf", "in\r side"];
    assert_eq!(open.lines(5).await, expected);
    assert_eq!(open.next().await, Said::Left);

    // Several in one packet, one of them not in UTF-8.
    let mut client = open.client().await;
    assert_eq!(open.next().await, Said::Came);
    client.write_all(b"a\nb\nc\xe9\n").await.unwrap();
    assert_eq!(open.lines(3).await, ["a", "b", "c\u{fffd}"]);
}

#[tokio::test]
async fn it_says_hello_and_answers() {
    let mut open = Open::new(Some("ok\r\n")).await;
    assert!(!open.port.send(b"nobody is there\n"));
    let mut client = open.client().await;
    assert_eq!(open.next().await, Said::Came);
    assert!(open.port.send(b"one\n"));
    assert!(open.port.send(b"two\n"));
    client.shutdown().await.unwrap();
    assert_eq!(open.next().await, Said::Left);
    assert!(!open.port.send(b"it has left\n"));
    assert_eq!(everything(&mut client).await, "ok\r\none\ntwo\n");
}

#[tokio::test]
async fn a_second_client_waits() {
    let mut open = Open::new(Some("hello\n")).await;
    let mut first = open.client().await;
    assert_eq!(open.next().await, Said::Came);
    let mut second = open.client().await;
    second.write_all(b"second\n").await.unwrap();
    first.write_all(b"first\n").await.unwrap();
    assert_eq!(open.lines(1).await, ["first"]);
    assert!(open.port.send(b"to the first\n"));
    drop(first);
    assert_eq!(open.next().await, Said::Left);
    assert_eq!(open.next().await, Said::Came);
    assert_eq!(open.lines(1).await, ["second"]);
    second.shutdown().await.unwrap();
    assert_eq!(everything(&mut second).await, "hello\n");
}

#[tokio::test]
async fn a_client_can_come_back() {
    let mut open = Open::new(None).await;
    for visit in ["one", "two", "three"] {
        let mut client = open.client().await;
        assert_eq!(open.next().await, Said::Came);
        client.write_all(visit.as_bytes()).await.unwrap();
        client.write_all(b"\n").await.unwrap();
        assert_eq!(open.lines(1).await, [visit]);
        drop(client);
        assert_eq!(open.next().await, Said::Left);
    }
}

#[tokio::test]
async fn a_taken_port_is_an_error() {
    let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = other.local_addr().unwrap().port();
    for reach in [Reach::Localhost, Reach::Machine] {
        let refused = Port::open(port, reach, None, |_| {}).await;
        let why = refused.expect_err("two programs on one port");
        assert!(why.contains(&port.to_string()), "{why}");
    }
}

#[tokio::test]
async fn a_line_without_end_ends_the_connection() {
    let mut open = Open::new(None).await;
    let mut client = open.client().await;
    assert_eq!(open.next().await, Said::Came);
    // The longest one is still read.
    let mut line = vec![b'x'; LONGEST];
    line.push(b'\n');
    client.write_all(&line).await.unwrap();
    assert_eq!(open.lines(1).await[0].len(), LONGEST);
    // It may be cut off before everything is sent.
    let _ = client.write_all(&vec![b'x'; 2 * LONGEST]).await;
    assert_eq!(open.next().await, Said::Left);
    assert_eq!(everything(&mut client).await, "");
    // The next one is welcome.
    let _next = open.client().await;
    assert_eq!(open.next().await, Said::Came);
}

/// The one that it is for reads nothing: the core goes on.
#[tokio::test]
async fn a_client_that_does_not_read_is_cut_off() {
    let mut open = Open::new(None).await;
    let _client = open.client().await;
    assert_eq!(open.next().await, Said::Came);
    let line = [&[b'x'; 65_535][..], b"\n"].concat();
    let sent = (0..10_000).take_while(|_| open.port.send(&line)).count();
    assert!(sent < 10_000, "655 MB went somewhere");
    assert_eq!(open.next().await, Said::Left);
    assert!(!open.port.send(&line));
}

/// The turn manager's model connects to the name of the machine, so its ports are open to all; who comes from
/// elsewhere is sent away.
#[test]
fn other_machines_are_refused() {
    let [local, own, other, six] =
        ["127.0.0.1", "192.168.1.5", "192.168.1.6", "::1"].map(|address| address.parse().unwrap());
    let mapped = "::ffff:127.0.0.1".parse().unwrap();
    for (peer, here, admitted) in [
        (local, local, true),
        (six, six, true),
        (mapped, mapped, true),
        (own, own, true),
        (other, own, false),
        (own, other, false),
    ] {
        assert_eq!(admits(peer, here), admitted, "{peer} on {here}");
    }
}

#[tokio::test]
async fn the_machine_reaches_a_port_open_to_it() {
    let (tell, mut said) = unbounded_channel();
    let tell = move |said| drop(tell.send(said));
    let port = Port::open(0, Reach::Machine, None, tell).await.unwrap();
    let _client = connect(port.port()).await;
    assert_eq!(said.recv().await, Some(Said::Came));
}

#[tokio::test]
async fn dropping_it_frees_the_port() {
    let mut open = Open::new(None).await;
    let mut client = open.client().await;
    assert_eq!(open.next().await, Said::Came);
    let port = open.port.port();
    drop(open);
    assert_eq!(everything(&mut client).await, "");
    let again = async {
        // The old one is closed by the task that is told to end.
        while let Err(why) = Port::open(port, Reach::Localhost, None, |_| {}).await {
            assert!(why.contains("taken"), "{why}");
            tokio::task::yield_now().await;
        }
    };
    timeout(PATIENCE, again).await.expect("still taken");
}
