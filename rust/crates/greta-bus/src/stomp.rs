//! Between `async-stomp` frames and Greta's messages.

use async_stomp::{FromServer, Message, ToServer};

use crate::messages::{self, BusMessage, MessageError, Topics};
use crate::requests::Outgoing;

/// Greta's message in a frame received from the broker, or `None` for a frame that is not a MESSAGE
/// (CONNECTED, RECEIPT, ERROR).
pub fn decode_frame(
    topics: &Topics,
    frame: &FromServer,
) -> Option<Result<BusMessage, MessageError>> {
    match frame {
        FromServer::Message {
            destination,
            headers,
            body,
            ..
        } => Some(messages::decode(
            topics,
            destination,
            headers,
            body.as_deref().unwrap_or_default(),
        )),
        _ => None,
    }
}

/// The SEND frame of `out`. No `content-length` header is added for a text body, so ActiveMQ delivers a JMS
/// TextMessage, which Greta's text receivers need.
pub fn send_frame(out: Outgoing) -> Message<ToServer> {
    ToServer::Send {
        destination: out.destination,
        transaction: None,
        headers: Some(out.headers),
        body: Some(out.body),
    }
    .into()
}
