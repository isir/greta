//! The messages of Greta's bus: what each destination carries, its headers and its body.

use std::fmt;

use crate::frames::{self, ParamFrame};
use crate::requests::Outgoing;

/// Topic names (without `/topic/`), defaulting to the values of `bin/Modular.xml` and the supported configs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topics {
    /// FML requests to the Cancelable FML Receiver.
    pub fml: String,
    /// Cancel requests to the Cancelable FML Receiver.
    pub cancel: String,
    /// What the user asks for in a conversation; `greta-core` alone listens to it.
    pub conversation: String,
    /// Face frames of the FAP Sender.
    pub fap: String,
    /// Body frames of the BAP Sender.
    pub bap: String,
    /// Audio of the Audio Sender.
    pub audio: String,
    /// Feedback of the BML Callbacks Sender.
    pub feedback: String,
    /// SEMAINE commands sent around every FAP and BAP frame.
    pub command: String,
}

impl Default for Topics {
    fn default() -> Self {
        Topics {
            fml: "greta.input.FML".into(),
            cancel: "greta.input.cancel".into(),
            conversation: "greta.input.conversation".into(),
            fap: "semaine.data.synthesis.lowlevel.video.FAP".into(),
            bap: "BAP".into(),
            audio: "audio".into(),
            feedback: "greta.output.feedback.BML".into(),
            command: "semaine.data.synthesis.lowlevel.command".into(),
        }
    }
}

impl Topics {
    /// Topics for a Rust module running next to its Java counterpart: it receives the same requests (`fml`,
    /// `cancel`, `conversation`) and sends everything else under `greta.shadow.`, where no consumer of Greta listens.
    pub fn shadow() -> Self {
        let topics = Topics::default();
        let shadow = |name: String| format!("greta.shadow.{name}");
        Topics {
            fml: topics.fml,
            cancel: topics.cancel,
            conversation: topics.conversation,
            fap: shadow(topics.fap),
            bap: shadow(topics.bap),
            audio: shadow(topics.audio),
            feedback: shadow(topics.feedback),
            command: shadow(topics.command),
        }
    }
}

/// Format of the audio, from the Audio Sender's headers (`javax.sound.sampled.AudioFormat`).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioFormat {
    /// `encoding`, e.g. `PCM_SIGNED`.
    pub encoding: String,
    /// `sample rate`, Hz.
    pub sample_rate: f64,
    /// `sample size in bits`.
    pub sample_size_bits: u16,
    /// `channels`.
    pub channels: u16,
    /// `frame size`, bytes.
    pub frame_size: u16,
    /// `frame rate`, frames per second.
    pub frame_rate: f64,
    /// `is big endian`.
    pub big_endian: bool,
}

/// The audio of one request.
#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    /// Request id (`content-id` up to its first `_`).
    pub request_id: String,
    /// `start at`: start on Greta's clock, seconds.
    pub start_s: f64,
    /// Format of `pcm`.
    pub format: AudioFormat,
    /// Raw PCM.
    pub pcm: Vec<u8>,
}

impl Audio {
    /// Duration of `pcm` in seconds.
    pub fn duration_s(&self) -> f64 {
        let bytes_per_second = self.format.sample_rate
            * f64::from(self.format.channels)
            * f64::from(self.format.sample_size_bits / 8);
        if bytes_per_second > 0.0 {
            self.pcm.len() as f64 / bytes_per_second
        } else {
            0.0
        }
    }
}

/// `feedback-type` of a feedback message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedbackKind {
    /// The request starts.
    Start,
    /// The request ended normally.
    End,
    /// The request was cancelled.
    Stopped,
    /// Sent by the Realizer in cases the tests do not reach (`CallbackSender.java:89`, `:157`).
    Dead,
    /// Any other value, kept as it is.
    Other(String),
}

impl FeedbackKind {
    /// The header's value.
    pub fn as_str(&self) -> &str {
        match self {
            FeedbackKind::Start => "start",
            FeedbackKind::End => "end",
            FeedbackKind::Stopped => "stopped",
            FeedbackKind::Dead => "dead",
            FeedbackKind::Other(other) => other,
        }
    }
}

/// A feedback message of the BML Callbacks Sender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feedback {
    /// `feedback-id`: the request id.
    pub request_id: String,
    /// `feedback-type`.
    pub kind: FeedbackKind,
    /// `feedback-time`: Greta's clock, milliseconds.
    pub time_ms: i64,
}

/// Body of a SEMAINE command message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `datatype:dataInfo`, sent before a frame.
    DataInfo {
        /// `HASAUDIO`.
        has_audio: bool,
        /// `HASFAP`.
        has_fap: bool,
        /// `HASBAP`.
        has_bap: bool,
    },
    /// `datatype:playCommand`, sent after a frame.
    Play {
        /// `STARTAT`.
        start_at: i64,
        /// `LIFETIME`.
        lifetime: i64,
        /// `PRIORITY`.
        priority: i64,
    },
}

/// A message of Greta's bus.
#[derive(Debug, Clone, PartialEq)]
pub enum BusMessage {
    /// An FML request, as the FML receiver gets it.
    Fml {
        /// `content-id` header, if any (the receiver prefers the root element's `id` attribute).
        content_id: Option<String>,
        /// The FML document.
        fml: String,
    },
    /// A cancel request.
    Cancel {
        /// Body, trimmed; the `content-id` header when the body is empty.
        request_id: String,
    },
    /// A command of the conversation, such as `start` or `send <text>`.
    Conversation {
        /// The body.
        text: String,
    },
    /// Face frames.
    Fap {
        /// Request id (`content-id` up to its first `_`).
        request_id: String,
        /// Frames of the message (one in every capture so far).
        frames: Vec<ParamFrame>,
    },
    /// Body frames.
    Bap {
        /// Request id (`content-id` up to its first `_`).
        request_id: String,
        /// Frames of the message.
        frames: Vec<ParamFrame>,
    },
    /// Audio of a request.
    Audio(Audio),
    /// Start, end or stop of a request.
    Feedback(Feedback),
    /// SEMAINE command around a frame.
    Command {
        /// Request id (`content-id` up to its first `_`).
        request_id: String,
        /// The command.
        command: Command,
    },
}

/// A message that is not in Greta's format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageError {
    /// Not one of the destinations of [`Topics`].
    UnknownDestination(String),
    /// A required header is missing.
    MissingHeader(&'static str),
    /// A header or body that cannot be read.
    Invalid(String),
}

impl fmt::Display for MessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MessageError::UnknownDestination(d) => write!(f, "unknown destination {d}"),
            MessageError::MissingHeader(h) => write!(f, "missing header {h:?}"),
            MessageError::Invalid(why) => write!(f, "invalid message: {why}"),
        }
    }
}

impl std::error::Error for MessageError {}

/// The request id inside a `content-id`: the part before the first `_` (Greta appends `_<number>`, and the FAP
/// and BAP Senders also the wall-clock milliseconds).
pub fn request_id_of(content_id: &str) -> &str {
    content_id.split('_').next().unwrap_or(content_id)
}

/// Reads a message received on `destination` (`/topic/<name>`), with its STOMP headers and body.
pub fn decode(
    topics: &Topics,
    destination: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<BusMessage, MessageError> {
    let unknown = || MessageError::UnknownDestination(destination.to_string());
    let name = destination.strip_prefix("/topic/").ok_or_else(unknown)?;
    if name == topics.fml {
        Ok(BusMessage::Fml {
            content_id: optional_header(headers, "content-id").map(str::to_string),
            fml: text(body)?.to_string(),
        })
    } else if name == topics.cancel {
        let in_body = text(body)?.trim();
        let request_id = if in_body.is_empty() {
            optional_header(headers, "content-id").unwrap_or("")
        } else {
            in_body
        };
        if request_id.is_empty() {
            return Err(MessageError::Invalid("cancel without a request id".into()));
        }
        Ok(BusMessage::Cancel {
            request_id: request_id.to_string(),
        })
    } else if name == topics.conversation {
        Ok(BusMessage::Conversation {
            text: text(body)?.to_string(),
        })
    } else if name == topics.fap || name == topics.bap {
        let request_id = request_id_of(header(headers, "content-id")?).to_string();
        let frames =
            frames::decode(text(body)?).map_err(|e| MessageError::Invalid(e.to_string()))?;
        Ok(if name == topics.fap {
            BusMessage::Fap { request_id, frames }
        } else {
            BusMessage::Bap { request_id, frames }
        })
    } else if name == topics.audio {
        Ok(BusMessage::Audio(Audio {
            request_id: request_id_of(header(headers, "content-id")?).to_string(),
            start_s: parsed(headers, "start at")?,
            format: AudioFormat {
                encoding: header(headers, "encoding")?.to_string(),
                sample_rate: parsed(headers, "sample rate")?,
                sample_size_bits: parsed(headers, "sample size in bits")?,
                channels: parsed(headers, "channels")?,
                frame_size: parsed(headers, "frame size")?,
                frame_rate: parsed(headers, "frame rate")?,
                big_endian: parsed(headers, "is big endian")?,
            },
            pcm: body.to_vec(),
        }))
    } else if name == topics.feedback {
        let kind = match header(headers, "feedback-type")? {
            "start" => FeedbackKind::Start,
            "end" => FeedbackKind::End,
            "stopped" => FeedbackKind::Stopped,
            "dead" => FeedbackKind::Dead,
            other => FeedbackKind::Other(other.to_string()),
        };
        Ok(BusMessage::Feedback(Feedback {
            request_id: header(headers, "feedback-id")?.to_string(),
            kind,
            time_ms: parsed(headers, "feedback-time")?,
        }))
    } else if name == topics.command {
        let request_id = request_id_of(header(headers, "content-id")?).to_string();
        let fields = command_fields(text(body)?)?;
        let field = |key: &str| {
            fields
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| *v)
                .ok_or_else(|| MessageError::Invalid(format!("command without {key}")))
        };
        let command = match header(headers, "datatype")? {
            "dataInfo" => Command::DataInfo {
                has_audio: field("HASAUDIO")? != 0,
                has_fap: field("HASFAP")? != 0,
                has_bap: field("HASBAP")? != 0,
            },
            "playCommand" => Command::Play {
                start_at: field("STARTAT")?,
                lifetime: field("LIFETIME")?,
                priority: field("PRIORITY")?,
            },
            other => return Err(MessageError::Invalid(format!("command datatype {other:?}"))),
        };
        Ok(BusMessage::Command {
            request_id,
            command,
        })
    } else {
        Err(unknown())
    }
}

/// The message of the Audio Sender for `audio`. `number` is what Greta's `IDProvider` appends to the request id in
/// `content-id` (`<id>_<number>`). `content-length` is always given, so that ActiveMQ delivers a JMS BytesMessage as
/// Greta's own. Over STOMP every header is a string, where the Java sender sets typed JMS properties.
pub fn encode_audio(topics: &Topics, audio: &Audio, number: u64) -> Outgoing {
    let format = &audio.format;
    // `{:?}` keeps the `.0` of a whole double, as Java prints it (`16000.0`).
    let headers = [
        ("content-id", format!("{}_{number}", audio.request_id)),
        ("datatype", "AUDIO".to_string()),
        ("start at", format!("{:?}", audio.start_s)),
        ("encoding", format.encoding.clone()),
        ("sample rate", format!("{:?}", format.sample_rate)),
        ("sample size in bits", format.sample_size_bits.to_string()),
        ("channels", format.channels.to_string()),
        ("frame size", format.frame_size.to_string()),
        ("frame rate", format!("{:?}", format.frame_rate)),
        ("is big endian", format.big_endian.to_string()),
        ("content-length", audio.pcm.len().to_string()),
    ];
    outgoing(&topics.audio, headers, audio.pcm.clone())
}

/// The message of the BAP Sender for one frame. `request` is the request's id with its number, as Java's `ID` prints it
/// (`fx03_2`); `clock_ms` is Greta's clock and `wall_ms` the wall clock, which Java puts right behind the id.
pub fn encode_bap(
    topics: &Topics,
    request: &str,
    frame: &ParamFrame,
    clock_ms: u64,
    wall_ms: u64,
) -> Outgoing {
    encode_frame(&topics.bap, "BAP", request, frame, clock_ms, wall_ms)
}

/// The message of the FAP Sender for one frame. `request` is the request's id with its number (`fx03_2`); both times
/// are the wall clock's, unlike the BAP Sender's.
pub fn encode_fap(topics: &Topics, request: &str, frame: &ParamFrame, wall_ms: u64) -> Outgoing {
    let topic = &topics.fap;
    encode_frame(topic, "FAP", request, frame, wall_ms, wall_ms)
}

/// The message of the BML Callbacks Sender for `feedback`: headers only, an empty text body.
pub fn encode_feedback(topics: &Topics, feedback: &Feedback) -> Outgoing {
    let headers = [
        ("feedback-type", feedback.kind.as_str().to_string()),
        ("feedback-id", feedback.request_id.clone()),
        ("feedback-time", feedback.time_ms.to_string()),
    ];
    outgoing(&topics.feedback, headers, Vec::new())
}

fn encode_frame(
    topic: &str,
    datatype: &str,
    request: &str,
    frame: &ParamFrame,
    user_ms: u64,
    wall_ms: u64,
) -> Outgoing {
    let headers = [
        ("content-id", format!("{request}{wall_ms}")),
        ("datatype", datatype.to_string()),
        ("content-type", "utterance".to_string()),
        ("source", "Greta".to_string()),
        ("event", "single".to_string()),
        ("usertime", user_ms.to_string()),
        ("content-creation-time", wall_ms.to_string()),
    ];
    let body = frames::encode(std::slice::from_ref(frame));
    outgoing(topic, headers, body.into_bytes())
}

fn outgoing<const N: usize>(topic: &str, headers: [(&str, String); N], body: Vec<u8>) -> Outgoing {
    Outgoing {
        destination: format!("/topic/{topic}"),
        headers: headers
            .map(|(name, value)| (name.to_string(), value))
            .into(),
        body,
    }
}

fn optional_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn header<'a>(
    headers: &'a [(String, String)],
    name: &'static str,
) -> Result<&'a str, MessageError> {
    optional_header(headers, name).ok_or(MessageError::MissingHeader(name))
}

fn parsed<T: std::str::FromStr>(
    headers: &[(String, String)],
    name: &'static str,
) -> Result<T, MessageError> {
    let value = header(headers, name)?;
    value
        .parse()
        .map_err(|_| MessageError::Invalid(format!("header {name:?}: {value:?}")))
}

fn text(body: &[u8]) -> Result<&str, MessageError> {
    std::str::from_utf8(body).map_err(|e| MessageError::Invalid(format!("body is not UTF-8: {e}")))
}

fn command_fields(body: &str) -> Result<Vec<(&str, i64)>, MessageError> {
    body.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut parts = line.split_whitespace();
            match (
                parts.next(),
                parts.next().map(str::parse::<i64>),
                parts.next(),
            ) {
                (Some(key), Some(Ok(value)), None) => Ok((key, value)),
                _ => Err(MessageError::Invalid(format!("command line {line:?}"))),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requests::conversation_request;

    fn h(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn topic(name: &str) -> String {
        format!("/topic/{name}")
    }

    #[test]
    fn request_id_is_the_content_id_up_to_the_first_underscore() {
        assert_eq!(request_id_of("fx03_21797772003270"), "fx03");
        assert_eq!(request_id_of("fx03_2"), "fx03");
        assert_eq!(request_id_of("fx03"), "fx03");
        assert_eq!(
            request_id_of("gc-607d88cc3611_11797772001240"),
            "gc-607d88cc3611"
        );
    }

    #[test]
    fn decodes_a_fap_message() {
        let msg = decode(
            &Topics::default(),
            &topic("semaine.data.synthesis.lowlevel.video.FAP"),
            &h(&[("content-id", "fx03_21797772003270"), ("datatype", "FAP")]),
            b"\n1 0 \n342 8 \n",
        )
        .unwrap();
        let BusMessage::Fap { request_id, frames } = msg else {
            panic!("not a FAP message: {msg:?}")
        };
        assert_eq!(request_id, "fx03");
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].number, 342);
        assert_eq!(frames[0].value(1), Some(8));
    }

    #[test]
    fn decodes_a_bap_message() {
        let msg = decode(
            &Topics::default(),
            &topic("BAP"),
            &h(&[("content-id", "fx03_21797772003299")]),
            b"\n0 1 \n343 -62163 \n",
        )
        .unwrap();
        let BusMessage::Bap { request_id, frames } = msg else {
            panic!("not a BAP message: {msg:?}")
        };
        assert_eq!(request_id, "fx03");
        assert_eq!(frames[0].value(2), Some(-62163));
    }

    #[test]
    fn decodes_audio_headers_and_keeps_the_pcm() {
        let headers = h(&[
            ("sample size in bits", "16"),
            ("start at", "13.671"),
            ("content-id", "fx03_2"),
            ("encoding", "PCM_SIGNED"),
            ("channels", "1"),
            ("frame rate", "16000.0"),
            ("datatype", "AUDIO"),
            ("is big endian", "false"),
            ("frame size", "2"),
            ("sample rate", "16000.0"),
        ]);
        let pcm = vec![1u8; 64_000];
        let msg = decode(&Topics::default(), &topic("audio"), &headers, &pcm).unwrap();
        let BusMessage::Audio(audio) = msg else {
            panic!("not audio: {msg:?}")
        };
        assert_eq!(audio.request_id, "fx03");
        assert_eq!(audio.start_s, 13.671);
        assert_eq!(
            audio.format,
            AudioFormat {
                encoding: "PCM_SIGNED".into(),
                sample_rate: 16000.0,
                sample_size_bits: 16,
                channels: 1,
                frame_size: 2,
                frame_rate: 16000.0,
                big_endian: false,
            }
        );
        assert_eq!(audio.pcm.len(), 64_000);
        assert_eq!(audio.duration_s(), 2.0);
    }

    #[test]
    fn audio_without_its_start_is_an_error() {
        let headers = h(&[("content-id", "fx03_2"), ("sample rate", "16000.0")]);
        assert_eq!(
            decode(&Topics::default(), &topic("audio"), &headers, b""),
            Err(MessageError::MissingHeader("start at"))
        );
    }

    #[test]
    fn decodes_each_feedback_type() {
        for (value, kind) in [
            ("start", FeedbackKind::Start),
            ("end", FeedbackKind::End),
            ("stopped", FeedbackKind::Stopped),
            ("dead", FeedbackKind::Dead),
            ("later", FeedbackKind::Other("later".into())),
        ] {
            let headers = h(&[
                ("feedback-type", value),
                ("feedback-id", "cancel-fx11"),
                ("feedback-time", "80375"),
            ]);
            let msg = decode(
                &Topics::default(),
                &topic("greta.output.feedback.BML"),
                &headers,
                b"",
            )
            .unwrap();
            assert_eq!(
                msg,
                BusMessage::Feedback(Feedback {
                    request_id: "cancel-fx11".into(),
                    kind,
                    time_ms: 80375,
                })
            );
        }
    }

    #[test]
    fn decodes_both_commands() {
        let info = decode(
            &Topics::default(),
            &topic("semaine.data.synthesis.lowlevel.command"),
            &h(&[
                ("content-id", "fx03_21797772003262"),
                ("datatype", "dataInfo"),
            ]),
            b"HASAUDIO 0\nHASFAP 0\nHASBAP 1\n",
        )
        .unwrap();
        assert_eq!(
            info,
            BusMessage::Command {
                request_id: "fx03".into(),
                command: Command::DataInfo {
                    has_audio: false,
                    has_fap: false,
                    has_bap: true
                },
            }
        );
        let play = decode(
            &Topics::default(),
            &topic("semaine.data.synthesis.lowlevel.command"),
            &h(&[("content-id", "fx03_2179"), ("datatype", "playCommand")]),
            b"STARTAT 0\nLIFETIME 10000\nPRIORITY 1\n",
        )
        .unwrap();
        assert_eq!(
            play,
            BusMessage::Command {
                request_id: "fx03".into(),
                command: Command::Play {
                    start_at: 0,
                    lifetime: 10000,
                    priority: 1
                },
            }
        );
    }

    #[test]
    fn decodes_fml_and_cancel() {
        let fml = decode(
            &Topics::default(),
            &topic("greta.input.FML"),
            &h(&[("content-id", "fx03")]),
            "<fml-apml id=\"fx03\"/>".as_bytes(),
        )
        .unwrap();
        assert_eq!(
            fml,
            BusMessage::Fml {
                content_id: Some("fx03".into()),
                fml: "<fml-apml id=\"fx03\"/>".into(),
            }
        );
        let by_body = decode(
            &Topics::default(),
            &topic("greta.input.cancel"),
            &h(&[("content-id", "other")]),
            b" fx11\n",
        )
        .unwrap();
        assert_eq!(
            by_body,
            BusMessage::Cancel {
                request_id: "fx11".into()
            }
        );
        let by_header = decode(
            &Topics::default(),
            &topic("greta.input.cancel"),
            &h(&[("content-id", "fx11")]),
            b"",
        )
        .unwrap();
        assert_eq!(
            by_header,
            BusMessage::Cancel {
                request_id: "fx11".into()
            }
        );
    }

    #[test]
    fn a_command_of_the_conversation_is_text() {
        let topics = Topics::default();
        assert_eq!(topics.conversation, "greta.input.conversation");
        assert_eq!(Topics::shadow().conversation, topics.conversation);
        let sent = conversation_request(&topics, "send Ça va ?");
        assert_eq!(sent.destination, "/topic/greta.input.conversation");
        let read = decode(&topics, &sent.destination, &sent.headers, &sent.body);
        let text = "send Ça va ?".to_string();
        assert_eq!(read, Ok(BusMessage::Conversation { text }));
        let broken = decode(&topics, &sent.destination, &[], b"\xe9");
        assert!(
            matches!(broken, Err(MessageError::Invalid(_))),
            "{broken:?}"
        );
    }

    #[test]
    fn follows_renamed_topics() {
        let topics = Topics {
            bap: "greta.shadow.BAP".into(),
            ..Topics::default()
        };
        let msg = decode(
            &topics,
            &topic("greta.shadow.BAP"),
            &h(&[("content-id", "x_1")]),
            b"\n1 \n1 2 \n",
        );
        assert!(matches!(msg, Ok(BusMessage::Bap { .. })));
        assert_eq!(
            decode(&topics, &topic("BAP"), &h(&[]), b""),
            Err(MessageError::UnknownDestination("/topic/BAP".into()))
        );
    }

    #[test]
    fn a_frame_message_without_content_id_is_an_error() {
        assert_eq!(
            decode(&Topics::default(), &topic("BAP"), &h(&[]), b"\n1 \n1 2 \n"),
            Err(MessageError::MissingHeader("content-id"))
        );
    }
}
