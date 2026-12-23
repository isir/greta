//! A STOMP 1.2 client of Greta's embedded broker (port 61613), on `async-stomp`.

use std::collections::VecDeque;
use std::fmt;

use async_stomp::FromServer;
use async_stomp::client::{ClientTransport, Connector, Subscriber};
use futures::{SinkExt, StreamExt};

use crate::messages::{BusMessage, MessageError, Topics};
use crate::requests::Outgoing;
use crate::stomp::{decode_frame, send_frame};

/// Why the bus failed.
#[derive(Debug)]
pub enum BusError {
    /// Connection or protocol error from `async-stomp`.
    Stomp(String),
    /// A message that is not in Greta's format.
    Message(MessageError),
    /// An ERROR frame from the broker.
    Server(String),
}

impl fmt::Display for BusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BusError::Stomp(e) => write!(f, "STOMP: {e}"),
            BusError::Message(e) => write!(f, "{e}"),
            BusError::Server(e) => write!(f, "broker error: {e}"),
        }
    }
}

impl std::error::Error for BusError {}

/// A connection to Greta's broker, subscribed to some of its topics.
pub struct BusClient {
    transport: ClientTransport,
    topics: Topics,
    /// What came while it still waited for the last subscription.
    early: VecDeque<FromServer>,
}

impl BusClient {
    /// Connects to the broker's STOMP port at `addr` (e.g. `127.0.0.1:61613`) and subscribes to each topic name
    /// of `subscribe` (never a wildcard). Once this returns, the broker has
    /// subscribed it: what another client sends from then on reaches it.
    pub async fn connect(
        addr: &str,
        topics: Topics,
        subscribe: &[String],
    ) -> Result<Self, BusError> {
        let mut transport = Connector::builder()
            .server(addr.to_string())
            .virtualhost("localhost")
            .connect()
            .await
            .map_err(stomp_error)?;
        for (i, name) in subscribe.iter().enumerate() {
            let subscription = Subscriber::builder()
                .destination(format!("/topic/{name}"))
                .id(format!("s{i}"))
                .headers(vec![("receipt".into(), format!("s{i}"))])
                .subscribe();
            transport.send(subscription).await.map_err(stomp_error)?;
        }
        let mut client = BusClient {
            transport,
            topics,
            early: VecDeque::new(),
        };
        for _ in subscribe {
            client.subscribed().await?;
        }
        Ok(client)
    }

    /// Waits until the broker has done one more subscription.
    async fn subscribed(&mut self) -> Result<(), BusError> {
        loop {
            let frame = self.transport.next().await;
            let frame = frame.ok_or_else(|| stomp_error("the broker closed the connection"))?;
            match frame.map_err(stomp_error)?.content {
                FromServer::Receipt { .. } => return Ok(()),
                FromServer::Error { message, .. } => return Err(refused(message)),
                other => self.early.push_back(other),
            }
        }
    }

    /// The topic names this client reads messages with.
    pub fn topics(&self) -> &Topics {
        &self.topics
    }

    /// Publishes `out`.
    pub async fn send(&mut self, out: Outgoing) -> Result<(), BusError> {
        self.transport
            .send(send_frame(out))
            .await
            .map_err(stomp_error)
    }

    /// The next Greta message. Frames that carry none (receipts) are skipped; an ERROR frame is an error;
    /// `None` once the connection is closed.
    pub async fn next(&mut self) -> Option<Result<BusMessage, BusError>> {
        loop {
            let frame = match self.early.pop_front() {
                Some(early) => early,
                None => match self.transport.next().await? {
                    Ok(frame) => frame.content,
                    Err(e) => return Some(Err(stomp_error(e))),
                },
            };
            if let FromServer::Error { message, .. } = frame {
                return Some(Err(refused(message)));
            }
            if let Some(decoded) = decode_frame(&self.topics, &frame) {
                return Some(decoded.map_err(BusError::Message));
            }
        }
    }
}

/// What an ERROR frame says.
fn refused(message: Option<String>) -> BusError {
    BusError::Server(message.unwrap_or_default())
}

fn stomp_error(e: impl fmt::Display) -> BusError {
    BusError::Stomp(e.to_string())
}
