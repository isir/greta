//! The broker on its port, asked by real clients over TCP.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::ops::Range;
use std::time::Duration;

use greta_bus::broker::{Broker, Listen};
use greta_bus::client::BusClient;
use greta_bus::frames::ParamFrame;
use greta_bus::messages::{
    Audio, AudioFormat, BusMessage, Feedback, FeedbackKind, Topics, encode_audio, encode_bap,
    encode_fap, encode_feedback,
};
use greta_bus::requests::{RequestId, cancel_request, fml_request};

const PATIENCE: Duration = Duration::from_secs(20);

fn broker() -> Broker {
    Broker::start(Listen::ThisMachine, 0).unwrap()
}

/// A client whose bytes are written by hand.
struct Raw(BufReader<TcpStream>);

/// Command and headers as they came, and the body.
type Got = (String, Vec<u8>);

impl Raw {
    fn open(address: &str) -> Raw {
        let stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream.set_write_timeout(Some(PATIENCE)).unwrap();
        Raw(BufReader::new(stream))
    }

    fn connected(broker: &Broker) -> Raw {
        let mut raw = Raw::open(&broker.address());
        raw.write(b"CONNECT\naccept-version:1.2\n\n\0");
        assert!(raw.next().unwrap().0.starts_with("CONNECTED\n"));
        raw
    }

    /// Subscribed for certain once this returns.
    fn subscribed(broker: &Broker, topic: &str) -> Raw {
        let mut raw = Raw::connected(broker);
        raw.write(
            format!("SUBSCRIBE\nid:s\ndestination:/topic/{topic}\nreceipt:r\n\n\0").as_bytes(),
        );
        assert_eq!(raw.next().unwrap().0, "RECEIPT\nreceipt-id:r\n");
        raw
    }

    fn write(&mut self, bytes: &[u8]) {
        self.0.get_mut().write_all(bytes).unwrap();
    }

    fn send(&mut self, topic: &str, body: &[u8]) {
        let head = format!(
            "SEND\ndestination:/topic/{topic}\ncontent-length:{}\n\n",
            body.len()
        );
        self.write(&[head.as_bytes(), body, b"\0"].concat());
    }

    /// The next frame, or `None` once the connection has ended.
    fn next(&mut self) -> Option<Got> {
        let (mut head, mut body) = (String::new(), Vec::new());
        while !head.ends_with("\n\n") {
            match self.0.read_line(&mut head) {
                Ok(0) => return None,
                Err(e) if ended(e.kind()) => return None,
                read => read.unwrap(),
            };
        }
        head.pop();
        let length = head.lines().find_map(|l| l.strip_prefix("content-length:"));
        match length {
            Some(length) => {
                // Not `resize`: without optimisation it takes 4 ms for 1 MiB, more than the broker for all the rest.
                body = vec![0; length.parse::<usize>().unwrap() + 1];
                if self.0.read_exact(&mut body).is_err() {
                    return None;
                }
            }
            None => {
                self.0.read_until(0, &mut body).unwrap();
            }
        }
        assert_eq!(body.pop(), Some(0));
        Some((head, body))
    }
}

/// How a connection ends when the other side has gone with bytes unread.
fn ended(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe
    )
}

#[tokio::test]
async fn bus_clients_talk_through_it() {
    let broker = broker();
    let topics = Topics::default();
    let all = [
        &topics.fml,
        &topics.cancel,
        &topics.fap,
        &topics.bap,
        &topics.audio,
        &topics.feedback,
    ];
    let connect = |subscribe: Vec<String>| {
        let address = broker.address();
        async move {
            let client = BusClient::connect(&address, Topics::default(), &subscribe);
            client.await.unwrap()
        }
    };
    let mut reader = connect(all.map(String::clone).to_vec()).await;
    let mut writer = connect(Vec::new()).await;
    // Its own message comes back once it is subscribed.
    let ready = RequestId::new("ready").unwrap();
    reader.send(cancel_request(&topics, &ready)).await.unwrap();
    let is_ready = BusMessage::Cancel {
        request_id: "ready".to_string(),
    };
    assert_eq!(reader.next().await.unwrap().unwrap(), is_ready);

    let id = RequestId::new("r1").unwrap();
    let frame = ParamFrame {
        number: 12,
        values: vec![None, Some(-3), Some(400)],
    };
    let audio = Audio {
        request_id: "r1".to_string(),
        start_s: 1.5,
        format: AudioFormat {
            encoding: "PCM_SIGNED".to_string(),
            sample_rate: 16000.0,
            sample_size_bits: 16,
            channels: 1,
            frame_size: 2,
            frame_rate: 16000.0,
            big_endian: false,
        },
        pcm: (0..=255).cycle().take(200_000).collect(),
    };
    let feedback = Feedback {
        request_id: "r1".to_string(),
        kind: FeedbackKind::End,
        time_ms: 77,
    };
    let sent = [
        fml_request(&topics, &id, "<fml-apml>é €</fml-apml>").unwrap(),
        cancel_request(&topics, &id),
        encode_fap(&topics, "r1_2", &frame, 1000),
        encode_bap(&topics, "r1_2", &frame, 5, 1000),
        encode_audio(&topics, &audio, 3),
        encode_feedback(&topics, &feedback),
    ];
    for out in sent {
        writer.send(out).await.unwrap();
    }
    let mut got = Vec::new();
    for _ in 0..6 {
        got.push(reader.next().await.unwrap().unwrap());
    }
    let request_id = "r1".to_string();
    let expected = [
        BusMessage::Fml {
            content_id: Some("r1".to_string()),
            fml: "<fml-apml id=\"r1\">é €</fml-apml>".to_string(),
        },
        BusMessage::Cancel {
            request_id: request_id.clone(),
        },
        BusMessage::Fap {
            request_id: request_id.clone(),
            frames: vec![frame.clone()],
        },
        BusMessage::Bap {
            request_id,
            frames: vec![frame],
        },
        BusMessage::Audio(audio),
        BusMessage::Feedback(feedback),
    ];
    assert_eq!(got, expected);
}

/// What `stomp.py` 9.0.0 writes for `clients/python`.
#[test]
fn the_python_client_is_answered() {
    let broker = broker();
    let mut raw = Raw::open(&broker.address());
    raw.write(b"STOMP\naccept-version:1.1\n\n\0");
    let (head, _) = raw.next().unwrap();
    assert!(head.starts_with("CONNECTED\nversion:1.1\n"), "{head}");
    raw.write(b"SUBSCRIBE\nack:auto\ndestination:/topic/audio\nid:0\n\n\0");
    raw.write(b"SEND\ncontent-id:x\ndestination:/topic/audio\n\n<fml/>\0");
    let (head, body) = raw.next().unwrap();
    assert!(
        head.starts_with("MESSAGE\ndestination:/topic/audio\nsubscription:0\nmessage-id:"),
        "{head}"
    );
    assert!(head.ends_with("\ncontent-id:x\n"), "{head}");
    assert_eq!(body, b"<fml/>");
    raw.write(b"DISCONNECT\nreceipt:bye\n\n\0");
    assert_eq!(raw.next().unwrap().0, "RECEIPT\nreceipt-id:bye\n");
    assert_eq!(raw.next(), None);
}

/// On macOS a second program can bind `127.0.0.1` beside one that listens on every address, as ActiveMQ does.
#[test]
fn a_taken_port_is_refused() {
    for address in ["[::]:0", "0.0.0.0:0", "127.0.0.1:0", "[::1]:0"] {
        let Ok(other) = TcpListener::bind(address) else {
            continue; // no IPv6 here
        };
        let port = other.local_addr().unwrap().port();
        let why = match Broker::start(Listen::ThisMachine, port) {
            Err(why) => why,
            Ok(_) => panic!("started beside a listener on {address}"),
        };
        assert!(why.contains(&port.to_string()), "{why}");
    }
}

#[test]
fn a_restart_gets_the_port_at_once() {
    let first = broker();
    let port = first.port();
    let mut client = Raw::connected(&first);
    drop(first);
    let second = Broker::start(Listen::ThisMachine, port).unwrap();
    assert_eq!(second.port(), port);
    assert_eq!(client.next(), None);
    Raw::connected(&second);
}

#[test]
fn localhost_works_on_both_families() {
    let broker = broker();
    let mut addresses = vec!["127.0.0.1"];
    if TcpListener::bind("[::1]:0").is_ok() {
        addresses.push("[::1]");
    }
    for address in addresses {
        let mut raw = Raw::open(&format!("{address}:{}", broker.port()));
        raw.write(b"CONNECT\naccept-version:1.2\n\n\0");
        assert!(raw.next().unwrap().0.starts_with("CONNECTED\n"));
    }
}

/// A connection closed at once would make the system throw away what the client has not read yet.
#[test]
fn the_error_arrives_before_the_end() {
    let broker = broker();
    let mut raw = Raw::connected(&broker);
    raw.write(b"HELLO\n\n\0");
    raw.write(&vec![b'x'; 1024 * 1024]);
    let (head, _) = raw.next().unwrap();
    assert!(head.starts_with("ERROR\nmessage:"), "{head}");
    assert!(head.contains("HELLO"), "{head}");
    assert_eq!(raw.next(), None);
}

/// A mistake in the frame itself, found before the hub sees it.
#[test]
fn a_broken_frame_is_answered() {
    let broker = broker();
    let mut raw = Raw::open(&broker.address());
    raw.write(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    let (head, _) = raw.next().unwrap();
    assert!(head.starts_with("ERROR\nmessage:"), "{head}");
    assert_eq!(raw.next(), None);
}

#[test]
fn a_client_that_breaks_off_disturbs_nobody() {
    let broker = broker();
    let broken = Raw::subscribed(&broker, "t");
    let mut good = Raw::subscribed(&broker, "t");
    let mut writer = Raw::connected(&broker);
    drop(broken);
    for n in 0..50 {
        writer.send("t", format!("{n}").as_bytes());
    }
    for n in 0..50 {
        assert_eq!(good.next().unwrap().1, format!("{n}").as_bytes());
    }
}

/// Sends the messages `numbers` of `size` bytes to the topic `t`, each beginning with its number.
fn write_numbers(writer: &mut Raw, numbers: Range<u32>, size: usize) {
    let mut body = vec![b'x'; size];
    for n in numbers {
        body[..4].copy_from_slice(&n.to_be_bytes());
        writer.send("t", &body);
    }
}

/// The numbers of the messages `reader` still gets, up to `count` of them.
fn read_numbers(reader: &mut Raw, count: u32) -> Vec<u32> {
    let number = |body: Vec<u8>| u32::from_be_bytes(body[..4].try_into().unwrap());
    let messages = std::iter::from_fn(|| reader.next());
    let messages = messages.take(count as usize);
    messages.map(|(_, body)| number(body)).collect()
}

#[test]
fn a_stalled_reader_holds_up_nobody() {
    let broker = broker();
    let mut stalled = Raw::subscribed(&broker, "t");
    let mut good = Raw::subscribed(&broker, "t");
    let count = 640; // of 64 KiB: 40 MiB
    let all: Vec<u32> = (0..count).collect();
    write_numbers(&mut Raw::connected(&broker), 0..count, 65536);
    assert_eq!(read_numbers(&mut good, count), all);
    assert_eq!(read_numbers(&mut stalled, count), all);
}

/// More than 64 MiB wait for it, whatever the system keeps for it besides. The other one reads every 10 MiB.
#[test]
fn a_stalled_reader_is_cut_off() {
    let broker = broker();
    let mut stalled = Raw::subscribed(&broker, "t");
    let mut good = Raw::subscribed(&broker, "t");
    let mut writer = Raw::connected(&broker);
    for start in (0..100).step_by(10) {
        let ten = start..start + 10;
        write_numbers(&mut writer, ten.clone(), 1024 * 1024);
        assert_eq!(read_numbers(&mut good, 10), ten.collect::<Vec<_>>());
    }
    let got = read_numbers(&mut stalled, 100);
    assert!(got.len() < 100, "{} messages", got.len());
    assert!(got.iter().copied().eq(0..got.len() as u32), "{got:?}");
}

#[test]
fn dropping_it_ends_the_connections() {
    let broker = broker();
    let address = broker.address();
    let mut clients = [Raw::connected(&broker), Raw::subscribed(&broker, "t")];
    drop(broker);
    for client in &mut clients {
        assert_eq!(client.next(), None);
    }
    assert!(TcpStream::connect(address).is_err());
}

/// A server that is slow to subscribe: the client waits for it, and keeps what comes in the meantime.
#[tokio::test(flavor = "multi_thread")]
async fn connecting_waits_for_the_subscriptions() {
    const SLOW: Duration = Duration::from_millis(300);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        let mut client = Raw(BufReader::new(server.accept().unwrap().0));
        client.next().unwrap();
        client.write(b"CONNECTED\nversion:1.2\n\n\0");
        let mut receipts = Vec::new();
        for _ in 0..2 {
            let (head, _) = client.next().unwrap();
            let receipt = head.lines().find_map(|line| line.strip_prefix("receipt:"));
            receipts.extend(receipt.map(str::to_string));
        }
        let cancel = Topics::default().cancel;
        client.write(
            format!(
                "MESSAGE\nsubscription:s1\nmessage-id:1\ndestination:/topic/{cancel}\n\nearly\0"
            )
            .as_bytes(),
        );
        std::thread::sleep(SLOW);
        for receipt in receipts {
            client.write(format!("RECEIPT\nreceipt-id:{receipt}\n\n\0").as_bytes());
        }
        client
    });
    let topics = Topics::default();
    let asked = std::time::Instant::now();
    let subscribe = [topics.fml.clone(), topics.cancel.clone()];
    let mut client = BusClient::connect(&address, topics, &subscribe)
        .await
        .unwrap();
    assert!(asked.elapsed() >= SLOW, "{:?}", asked.elapsed());
    let early = BusMessage::Cancel {
        request_id: "early".into(),
    };
    assert_eq!(client.next().await.unwrap().unwrap(), early);
    drop(server.join().unwrap());
}

/// A server that ends the connection, or refuses the subscription, instead of answering.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_subscription_is_an_error() {
    for (answer, expected) in [
        ("ERROR\nmessage:no such topic\n\n\0", "no such topic"),
        ("", "closed"),
    ] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let mut client = Raw(BufReader::new(server.accept().unwrap().0));
            client.next().unwrap();
            client.write(b"CONNECTED\nversion:1.2\n\n\0");
            client.next().unwrap();
            client.write(answer.as_bytes());
        });
        let topics = Topics::default();
        let subscribe = [topics.fml.clone()];
        let connected = BusClient::connect(&address, topics, &subscribe).await;
        let why = connected.err().expect("it connected").to_string();
        assert!(why.contains(expected), "{why}");
        server.join().unwrap();
    }
}
