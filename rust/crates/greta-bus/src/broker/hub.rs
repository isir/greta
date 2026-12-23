//! What the broker answers, without sockets: who is connected, who reads what, and what each frame causes.

use std::collections::{HashMap, HashSet};

use bytes::Bytes;

use super::frame::{Frame, Version, quoted};

/// A connection, for as long as it lasts.
pub type ClientId = u64;

/// What a client gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Frame(Frame),
    /// The connection ends after this frame.
    Last(Frame),
    /// The connection ends.
    Close,
}

/// Every client and its subscriptions.
#[derive(Debug, Default)]
pub struct Hub {
    /// The version agreed on with each client, none before its `CONNECT`.
    clients: HashMap<ClientId, Option<Version>>,
    /// Oldest first.
    subscriptions: Vec<Subscription>,
    joined: u64,
    sent: u64,
}

#[derive(Debug)]
struct Subscription {
    client: ClientId,
    id: String,
    destination: String,
}

impl Hub {
    /// A new connection, which has not said `CONNECT` yet.
    pub fn join(&mut self) -> ClientId {
        self.joined += 1;
        self.clients.insert(self.joined, None);
        self.joined
    }

    /// The version agreed on with `client`; none before its `CONNECT`, and once it has left.
    pub fn version(&self, client: ClientId) -> Option<Version> {
        self.clients.get(&client).copied().flatten()
    }

    /// What `frame` of `client` causes, in the order in which it is to be sent. After a [`Reply::Last`] or a
    /// [`Reply::Close`] the client has left.
    pub fn receive(&mut self, client: ClientId, frame: Frame) -> Vec<(ClientId, Reply)> {
        if !self.clients.contains_key(&client) {
            return Vec::new();
        }
        let receipt = frame.header("receipt");
        let mut replies = match self.effect(client, &frame) {
            Ok(replies) => replies,
            Err(why) => {
                self.leave(client);
                return vec![(client, Reply::Last(error(&why, receipt)))];
            }
        };
        let receipt = receipt.map(|id| new_frame("RECEIPT", vec![("receipt-id", id)]));
        if frame.command == "DISCONNECT" {
            self.leave(client);
            replies.push((client, receipt.map_or(Reply::Close, Reply::Last)));
        } else if let Some(receipt) = receipt {
            replies.push((client, Reply::Frame(receipt)));
        }
        replies
    }

    /// The connection of `client` ended.
    pub fn leave(&mut self, client: ClientId) {
        self.clients.remove(&client);
        self.subscriptions.retain(|s| s.client != client);
    }

    /// The frames `frame` causes, but its receipt. An error is what the client is told.
    fn effect(
        &mut self,
        client: ClientId,
        frame: &Frame,
    ) -> Result<Vec<(ClientId, Reply)>, String> {
        let command = frame.command.as_str();
        let connects = matches!(command, "CONNECT" | "STOMP");
        match (connects, self.version(client)) {
            (true, None) => return Ok(vec![(client, self.connect(client, frame)?)]),
            (true, Some(_)) => return Err(format!("{command} on a connection that has one")),
            (false, None) => {
                return Err(format!(
                    "the first frame must be CONNECT or STOMP, not {}",
                    quoted(command)
                ));
            }
            (false, Some(_)) => {}
        }
        match command {
            "SEND" => return self.send(frame),
            "SUBSCRIBE" => self.subscribe(client, frame)?,
            "UNSUBSCRIBE" => self.unsubscribe(client, frame)?,
            "DISCONNECT" => {}
            "ACK" | "NACK" | "BEGIN" | "COMMIT" | "ABORT" => {
                return Err(format!("{command} is not supported"));
            }
            _ => return Err(format!("unknown command {}", quoted(command))),
        }
        Ok(Vec::new())
    }

    fn connect(&mut self, client: ClientId, frame: &Frame) -> Result<Reply, String> {
        let offered = frame.header("accept-version").unwrap_or("1.0");
        let offers = |version: &str| offered.split(',').any(|one| one.trim() == version);
        let (version, name) = if offers("1.2") {
            (Version::V1_2, "1.2")
        } else if offers("1.1") {
            (Version::V1_1, "1.1")
        } else {
            return Err(format!(
                "STOMP {} is not supported, only 1.1 and 1.2",
                quoted(offered)
            ));
        };
        self.clients.insert(client, Some(version));
        Ok(Reply::Frame(new_frame(
            "CONNECTED",
            vec![
                ("version", name),
                ("session", &client.to_string()),
                ("server", concat!("greta-bus/", env!("CARGO_PKG_VERSION"))),
                ("heart-beat", "0,0"),
            ],
        )))
    }

    fn send(&mut self, frame: &Frame) -> Result<Vec<(ClientId, Reply)>, String> {
        let destination = topic(frame)?;
        if frame.header("transaction").is_some() {
            return Err("a SEND with a transaction is not supported".to_string());
        }
        // The broker's own, or meant for the broker.
        let mut seen = HashSet::from(["destination", "subscription", "message-id", "receipt"]);
        let own = frame.headers.iter();
        let own: Vec<_> = own.filter(|(name, _)| seen.insert(name)).collect();
        let readers = self.subscriptions.iter();
        let readers = readers.filter(|s| s.destination == destination);
        Ok(readers
            .map(|reader| {
                self.sent += 1;
                let id = self.sent.to_string();
                let mut message = new_frame(
                    "MESSAGE",
                    vec![
                        ("destination", destination),
                        ("subscription", &reader.id),
                        ("message-id", &id),
                    ],
                );
                message.headers.extend(own.iter().copied().cloned());
                message.body = frame.body.clone();
                (reader.client, Reply::Frame(message))
            })
            .collect())
    }

    fn subscribe(&mut self, client: ClientId, frame: &Frame) -> Result<(), String> {
        let destination = topic(frame)?.to_string();
        let id = frame.header("id").ok_or("SUBSCRIBE without an id")?;
        match frame.header("ack") {
            None | Some("auto") => {}
            Some(other) => return Err(format!("ack {} is not supported", quoted(other))),
        }
        if frame.header("selector").is_some() {
            return Err("a SUBSCRIBE with a selector is not supported".to_string());
        }
        if self.position(client, id).is_some() {
            return Err(format!("the id {} is in use", quoted(id)));
        }
        self.subscriptions.push(Subscription {
            client,
            id: id.to_string(),
            destination,
        });
        Ok(())
    }

    fn unsubscribe(&mut self, client: ClientId, frame: &Frame) -> Result<(), String> {
        let id = frame.header("id").ok_or("UNSUBSCRIBE without an id")?;
        let at = self.position(client, id);
        self.subscriptions
            .remove(at.ok_or_else(|| format!("no subscription {}", quoted(id)))?);
        Ok(())
    }

    fn position(&self, client: ClientId, id: &str) -> Option<usize> {
        let mut subscriptions = self.subscriptions.iter();
        subscriptions.position(|s| s.client == client && s.id == id)
    }
}

/// The `ERROR` that ends a connection.
pub fn error(message: &str, receipt: Option<&str>) -> Frame {
    let mut headers = vec![("message", message)];
    headers.extend(receipt.map(|id| ("receipt-id", id)));
    new_frame("ERROR", headers)
}

/// The destination of `frame`, which must name one topic.
fn topic(frame: &Frame) -> Result<&str, String> {
    let destination = frame.header("destination");
    let destination =
        destination.ok_or_else(|| format!("{} without a destination", frame.command))?;
    match destination.strip_prefix("/topic/") {
        Some(name) if !name.is_empty() && !name.contains([',', '*', '>']) => Ok(destination),
        _ => Err(format!(
            "the destination {} is not /topic/ and one name",
            quoted(destination)
        )),
    }
}

fn new_frame(command: &str, headers: Vec<(&str, &str)>) -> Frame {
    let own = |(name, value): (&str, &str)| (name.to_string(), value.to_string());
    Frame {
        command: command.to_string(),
        headers: headers.into_iter().map(own).collect(),
        body: Bytes::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(command: &str, headers: &[(&str, &str)], body: &'static str) -> Frame {
        let own = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
        Frame {
            command: command.to_string(),
            headers: headers.iter().map(own).collect(),
            body: Bytes::from_static(body.as_bytes()),
        }
    }

    fn connect() -> Frame {
        frame("CONNECT", &[("accept-version", "1.2")], "")
    }

    fn connected(hub: &mut Hub) -> ClientId {
        let client = hub.join();
        let replies = hub.receive(client, connect());
        assert!(
            matches!(&replies[..], [(to, Reply::Frame(f))] if *to == client && f.command == "CONNECTED"),
            "{replies:?}"
        );
        client
    }

    fn subscribe(hub: &mut Hub, client: ClientId, id: &str, destination: &str) {
        let headers = [("id", id), ("destination", destination)];
        assert_eq!(hub.receive(client, frame("SUBSCRIBE", &headers, "")), []);
    }

    fn send(destination: &str, body: &'static str) -> Frame {
        frame("SEND", &[("destination", destination)], body)
    }

    /// Who got which body, by which subscription; everything must be a `MESSAGE`.
    fn got(replies: &[(ClientId, Reply)]) -> Vec<(ClientId, String, String)> {
        let one = |(client, reply): &(ClientId, Reply)| match reply {
            Reply::Frame(f) if f.command == "MESSAGE" => (
                *client,
                f.header("subscription").unwrap().to_string(),
                String::from_utf8(f.body.to_vec()).unwrap(),
            ),
            other => panic!("{other:?}"),
        };
        replies.iter().map(one).collect()
    }

    /// The only reply is an `ERROR` to `client`, which ends the connection: its message.
    fn error(replies: &[(ClientId, Reply)], client: ClientId) -> String {
        match replies {
            [(to, Reply::Last(f))] if *to == client && f.command == "ERROR" => {
                assert!(f.body.is_empty());
                f.header("message").unwrap().to_string()
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn k1_versions() {
        let mut hub = Hub::default();
        let mut answer = |command: &str, headers: &[(&str, &str)]| {
            let client = hub.join();
            let replies = hub.receive(client, frame(command, headers, ""));
            match &replies[..] {
                [(_, Reply::Frame(f))] => f.header("version").unwrap().to_string(),
                _ => error(&replies, client),
            }
        };
        let mut version =
            |offered: &str| answer("CONNECT", &[("accept-version", offered), ("host", "x")]);
        assert_eq!(version("1.1"), "1.1");
        assert_eq!(version("1.2"), "1.2");
        assert_eq!(version("1.0,1.1,1.2"), "1.2");
        assert_eq!(version("1.1, 1.0"), "1.1");
        for refused in ["1.0", "1.3", ""] {
            let why = version(refused);
            assert!(why.contains("1.1") && why.contains("1.2"), "{why}");
        }
        assert!(answer("CONNECT", &[]).contains("1.0"));
        assert_eq!(answer("STOMP", &[("accept-version", "1.1")]), "1.1");
        let login = [("accept-version", "1.2"), ("login", "x"), ("passcode", "y")];
        assert_eq!(answer("CONNECT", &login), "1.2");
    }

    #[test]
    fn k2_connected() {
        let mut hub = Hub::default();
        let mut sessions = HashSet::new();
        for _ in 0..3 {
            let client = hub.join();
            let replies = hub.receive(client, connect());
            let [(to, Reply::Frame(f))] = &replies[..] else {
                panic!("{replies:?}");
            };
            assert_eq!((*to, f.command.as_str()), (client, "CONNECTED"));
            assert_eq!(f.header("version"), Some("1.2"));
            assert_eq!(f.header("heart-beat"), Some("0,0"));
            assert!(f.header("server").unwrap().starts_with("greta-bus/"));
            sessions.insert(f.header("session").unwrap().to_string());
        }
        assert_eq!(sessions.len(), 3);
    }

    #[test]
    fn a_first_frame_must_connect() {
        let mut hub = Hub::default();
        let client = hub.join();
        let why = error(&hub.receive(client, send("/topic/t", "x")), client);
        assert!(why.contains("SEND"), "{why}");
    }

    #[test]
    fn k3_everybody_subscribed_gets_it() {
        let mut hub = Hub::default();
        let (a, b, c) = (
            connected(&mut hub),
            connected(&mut hub),
            connected(&mut hub),
        );
        subscribe(&mut hub, a, "1", "/topic/t");
        subscribe(&mut hub, b, "1", "/topic/t");
        subscribe(&mut hub, b, "2", "/topic/t");
        subscribe(&mut hub, c, "1", "/topic/T");
        subscribe(&mut hub, c, "2", "/topic/t.u");
        let one = |client, id: &str| (client, id.to_string(), "x".to_string());
        assert_eq!(
            got(&hub.receive(a, send("/topic/t", "x"))),
            [one(a, "1"), one(b, "1"), one(b, "2")]
        );
        assert_eq!(hub.receive(a, send("/topic/nobody", "x")), []);
    }

    #[test]
    fn k4_headers() {
        let mut hub = Hub::default();
        let client = connected(&mut hub);
        subscribe(&mut hub, client, "s", "/topic/t");
        let sent = frame(
            "SEND",
            &[
                ("zeta", "1"),
                ("destination", "/topic/t"),
                ("note", "first"),
                ("message-id", "mine"),
                ("receipt", "r"),
                ("subscription", "other"),
                ("note", "second"),
                ("alpha", ""),
            ],
            "x",
        );
        let mut ids = HashSet::new();
        for _ in 0..2 {
            let replies = hub.receive(client, sent.clone());
            let [(_, Reply::Frame(message)), (_, Reply::Frame(receipt))] = &replies[..] else {
                panic!("{replies:?}");
            };
            assert_eq!(receipt.command, "RECEIPT");
            let id = message.header("message-id").unwrap().to_string();
            let expected = [
                ("destination", "/topic/t"),
                ("subscription", "s"),
                ("message-id", &id),
                ("zeta", "1"),
                ("note", "first"),
                ("alpha", ""),
            ];
            assert_eq!(*message, frame("MESSAGE", &expected, "x"));
            assert_ne!(id, "mine");
            ids.insert(id);
        }
        assert_eq!(ids.len(), 2);
    }

    #[test]
    fn k5_content_length_as_sent() {
        let mut hub = Hub::default();
        let client = connected(&mut hub);
        subscribe(&mut hub, client, "s", "/topic/t");
        let mut sent = send("/topic/t", "he\0lo");
        for length in [None, Some("5")] {
            if let Some(length) = length {
                let header = ("content-length".to_string(), length.to_string());
                sent.headers.push(header);
            }
            match &hub.receive(client, sent.clone())[..] {
                [(_, Reply::Frame(f))] => {
                    assert_eq!((f.header("content-length"), &f.body), (length, &sent.body));
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// One frame has all its effects before the next: every reader sees the order in which the hub was told.
    #[test]
    fn k6_one_order() {
        let mut hub = Hub::default();
        let (a, b) = (connected(&mut hub), connected(&mut hub));
        for client in [a, b] {
            subscribe(&mut hub, client, "fml", "/topic/fml");
            subscribe(&mut hub, client, "cancel", "/topic/cancel");
        }
        let mut replies = hub.receive(a, send("/topic/fml", "1"));
        replies.extend(hub.receive(b, send("/topic/fml", "2")));
        replies.extend(hub.receive(a, send("/topic/cancel", "3")));
        for reader in [a, b] {
            let seen = got(&replies).into_iter().filter(|(to, ..)| *to == reader);
            assert_eq!(seen.map(|(.., body)| body).collect::<String>(), "123");
        }
    }

    #[test]
    fn k7_receipts() {
        let mut hub = Hub::default();
        let client = connected(&mut hub);
        let receipt = |id: &str| frame("RECEIPT", &[("receipt-id", id)], "");
        let asked = |command: &str, id: &str, headers: &[(&str, &str)]| {
            frame(command, &[headers, &[("receipt", id)]].concat(), "")
        };
        let place = [("id", "s"), ("destination", "/topic/t")];
        let replies = hub.receive(client, asked("SUBSCRIBE", "1", &place));
        assert_eq!(replies, [(client, Reply::Frame(receipt("1")))]);
        let replies = hub.receive(client, asked("SEND", "2", &place[1..]));
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[1], (client, Reply::Frame(receipt("2"))));
        let replies = hub.receive(client, asked("UNSUBSCRIBE", "3", &place[..1]));
        assert_eq!(replies, [(client, Reply::Frame(receipt("3")))]);
        assert_eq!(hub.receive(client, send("/topic/t", "x")), []);
        let replies = hub.receive(client, asked("DISCONNECT", "4", &[]));
        assert_eq!(replies, [(client, Reply::Last(receipt("4")))]);
    }

    #[test]
    fn a_disconnect_without_a_receipt_just_ends() {
        let mut hub = Hub::default();
        let client = connected(&mut hub);
        let replies = hub.receive(client, frame("DISCONNECT", &[], ""));
        assert_eq!(replies, [(client, Reply::Close)]);
    }

    #[test]
    fn k8_nothing_is_kept() {
        let mut hub = Hub::default();
        let (writer, reader) = (connected(&mut hub), connected(&mut hub));
        assert_eq!(hub.receive(writer, send("/topic/t", "early")), []);
        subscribe(&mut hub, reader, "s", "/topic/t");
        let late = got(&hub.receive(writer, send("/topic/t", "late")));
        assert_eq!(late, [(reader, "s".to_string(), "late".to_string())]);
    }

    /// Nothing reaches a client after its `ERROR`, and nothing it still sends counts.
    #[test]
    fn b4_every_error_ends_the_connection() {
        let mut hub = Hub::default();
        let (bad, good) = (connected(&mut hub), connected(&mut hub));
        subscribe(&mut hub, bad, "s", "/topic/t");
        subscribe(&mut hub, good, "s", "/topic/t");
        let mistake = frame("SEND", &[("receipt", "7")], "x");
        let replies = hub.receive(bad, mistake);
        error(&replies, bad);
        match &replies[0].1 {
            Reply::Last(f) => assert_eq!(f.header("receipt-id"), Some("7")),
            other => panic!("{other:?}"),
        }
        assert_eq!(hub.receive(bad, send("/topic/t", "after")), []);
        assert_eq!(hub.receive(good, send("/topic/t", "x")).len(), 1);
    }

    #[test]
    fn b6_no_heart_beats() {
        let mut hub = Hub::default();
        let client = hub.join();
        let asks = [("accept-version", "1.2"), ("heart-beat", "1000,1000")];
        match &hub.receive(client, frame("CONNECT", &asks, ""))[..] {
            [(_, Reply::Frame(f))] => assert_eq!(f.header("heart-beat"), Some("0,0")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn b7_what_is_refused() {
        let topic = ("destination", "/topic/t");
        let id = ("id", "a");
        for (command, headers, named) in [
            ("SEND", vec![], "destination"),
            ("SEND", vec![("destination", "/queue/q")], "/queue/q"),
            ("SEND", vec![("destination", "name")], "name"),
            ("SEND", vec![("destination", "/topic/")], "/topic/"),
            (
                "SEND",
                vec![("destination", "/topic/a,/topic/b")],
                "/topic/b",
            ),
            ("SEND", vec![("destination", "/topic/a.>")], "/topic/a.>"),
            ("SEND", vec![topic, ("transaction", "t1")], "transaction"),
            ("SUBSCRIBE", vec![id], "destination"),
            ("SUBSCRIBE", vec![topic], "id"),
            (
                "SUBSCRIBE",
                vec![id, ("destination", "/queue/q")],
                "/queue/q",
            ),
            ("SUBSCRIBE", vec![id, ("destination", "name")], "name"),
            (
                "SUBSCRIBE",
                vec![id, ("destination", "/topic/a.*.b")],
                "/topic/a.*.b",
            ),
            ("SUBSCRIBE", vec![id, topic, ("ack", "client")], "client"),
            (
                "SUBSCRIBE",
                vec![id, topic, ("selector", "a = 1")],
                "selector",
            ),
            ("SUBSCRIBE", vec![("id", "used"), topic], "used"),
            ("UNSUBSCRIBE", vec![topic], "id"),
            ("UNSUBSCRIBE", vec![("id", "unknown")], "unknown"),
            ("CONNECT", vec![("accept-version", "1.2")], "CONNECT"),
            ("STOMP", vec![("accept-version", "1.2")], "STOMP"),
            ("ACK", vec![id], "ACK"),
            ("NACK", vec![id], "NACK"),
            ("BEGIN", vec![("transaction", "t1")], "BEGIN"),
            ("COMMIT", vec![("transaction", "t1")], "COMMIT"),
            ("ABORT", vec![("transaction", "t1")], "ABORT"),
            ("HELLO", vec![], "HELLO"),
            ("send", vec![topic], "send"),
        ] {
            let mut hub = Hub::default();
            let client = connected(&mut hub);
            subscribe(&mut hub, client, "used", "/topic/u");
            let why = error(&hub.receive(client, frame(command, &headers, "")), client);
            assert!(why.contains(named), "{command} {headers:?}: {why}");
        }
        let mut hub = Hub::default();
        let client = connected(&mut hub);
        let auto = [id, topic, ("ack", "auto")];
        assert_eq!(hub.receive(client, frame("SUBSCRIBE", &auto, "")), []);
    }

    #[test]
    fn leaving_ends_the_subscriptions() {
        let mut hub = Hub::default();
        let (writer, reader) = (connected(&mut hub), connected(&mut hub));
        subscribe(&mut hub, reader, "s", "/topic/t");
        hub.leave(reader);
        hub.leave(reader);
        assert_eq!(hub.receive(writer, send("/topic/t", "x")), []);
        assert_ne!(connected(&mut hub), reader);
    }
}
