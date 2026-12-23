//! What goes to a window: messages over TCP, on this computer only. Each is its length without these four bytes (u32),
//! its kind (u8), and the rest; numbers are little-endian.
//!
//! | Kind | The rest |
//! |---|---|
//! | 1 hello | JSON: `version`, `character`, `glb` (the whole path), `bones` (names, in the order that poses use). Everything before it is forgotten |
//! | 2 pose | part (u8: 0 body, 1 face), frame (i32), count (u16), then for each bone its number (u16) and ten f32: rotation x y z w, place x y z, size x y z, relative to its parent |
//! | 3 sound | length of the JSON (u32); JSON: `request`, `start` (seconds on Greta's clock), `rate`, `channels`; then the samples, signed, 16 bits |
//! | 4 stop | JSON: `request`, whose sound ends now |
//!
//! A pose holds every bone that its part can move, so none depends on the one before it. A window that connects late gets
//! hello, the current pose of both parts, and the sounds that are not over.

use std::io;

use bytes::{BufMut, Bytes, BytesMut};
use greta_core::math::{Quat, Vec3};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::figure::Place;

/// The part of the figure that a pose is of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Half {
    Body = 0,
    Face = 1,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Message {
    Hello {
        character: String,
        glb: String,
        bones: Vec<String>,
    },
    Pose {
        half: Half,
        frame: i32,
        bones: Vec<(u16, Place)>,
    },
    Sound {
        request: String,
        start: f64,
        rate: u32,
        channels: u16,
        pcm: Bytes,
    },
    Stop {
        request: String,
    },
}

const HELLO: u8 = 1;
const POSE: u8 = 2;
const SOUND: u8 = 3;
const STOP: u8 = 4;

/// Of these messages; a window that knows another one says so.
const VERSION: u32 = 1;

impl Message {
    /// With its length and its kind.
    pub fn encode(&self) -> Bytes {
        let mut out = BytesMut::new();
        out.put_u32_le(0); // the length, once it is known
        match self {
            Message::Hello {
                character,
                glb,
                bones,
            } => {
                out.put_u8(HELLO);
                let json = json!({
                    "version": VERSION,
                    "character": character,
                    "glb": glb,
                    "bones": bones,
                });
                out.put_slice(json.to_string().as_bytes());
            }
            Message::Pose { half, frame, bones } => {
                out.put_u8(POSE);
                out.put_u8(*half as u8);
                out.put_i32_le(*frame);
                out.put_u16_le(bones.len() as u16);
                for (bone, place) in bones {
                    out.put_u16_le(*bone);
                    for number in numbers(place) {
                        out.put_f32_le(number as f32);
                    }
                }
            }
            Message::Sound {
                request,
                start,
                rate,
                channels,
                pcm,
            } => {
                out.put_u8(SOUND);
                let json = json!({
                    "request": request,
                    "start": start,
                    "rate": rate,
                    "channels": channels,
                });
                let json = json.to_string();
                out.put_u32_le(json.len() as u32);
                out.put_slice(json.as_bytes());
                out.put_slice(pcm);
            }
            Message::Stop { request } => {
                out.put_u8(STOP);
                out.put_slice(json!({ "request": request }).to_string().as_bytes());
            }
        }
        let length = (out.len() - 4) as u32;
        out[..4].copy_from_slice(&length.to_le_bytes());
        out.freeze()
    }

    /// What follows the length: the kind and the rest.
    pub fn decode(kind: u8, rest: &[u8]) -> Result<Message, String> {
        match kind {
            HELLO => {
                let json = parse(rest)?;
                if json["version"] != VERSION {
                    return Err(format!("version {}, not {VERSION}", json["version"]));
                }
                let bones = json["bones"].as_array().ok_or("a hello without bones")?;
                Ok(Message::Hello {
                    character: text(&json["character"])?,
                    glb: text(&json["glb"])?,
                    bones: bones.iter().map(text).collect::<Result<_, _>>()?,
                })
            }
            POSE => pose(rest).ok_or_else(|| "a pose of another length or half".into()),
            SOUND => {
                let (length, rest) = rest.split_first_chunk().ok_or("a sound that is cut")?;
                let length = u32::from_le_bytes(*length) as usize;
                let (json, pcm) = rest.split_at_checked(length).ok_or("a sound that is cut")?;
                let json = parse(json)?;
                let number = |name: &str| json[name].as_u64();
                Ok(Message::Sound {
                    request: text(&json["request"])?,
                    start: json["start"].as_f64().ok_or("a sound without a start")?,
                    rate: number("rate")
                        .and_then(|rate| rate.try_into().ok())
                        .ok_or("a sound without a rate")?,
                    channels: number("channels")
                        .and_then(|channels| channels.try_into().ok())
                        .ok_or("a sound without channels")?,
                    pcm: Bytes::copy_from_slice(pcm),
                })
            }
            STOP => Ok(Message::Stop {
                request: text(&parse(rest)?["request"])?,
            }),
            _ => Err(format!("a message of the unknown kind {kind}")),
        }
    }
}

/// The next message; `None`: the other end has closed between two messages.
pub async fn read(from: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<Message>> {
    let mut length = [0; 4];
    let first = from.read(&mut length).await?;
    if first == 0 {
        return Ok(None);
    }
    from.read_exact(&mut length[first..]).await?;
    let length = u32::from_le_bytes(length);
    // It grows with what comes, not with what is promised.
    let mut message = Vec::new();
    from.take(length.into()).read_to_end(&mut message).await?;
    if message.len() < length as usize {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let bad = |why| io::Error::new(io::ErrorKind::InvalidData, why);
    let (kind, rest) = message
        .split_first()
        .ok_or_else(|| bad("an empty message".into()))?;
    Message::decode(*kind, rest).map(Some).map_err(bad)
}

fn numbers(at: &Place) -> [f64; 10] {
    let Place { turn, place, size } = at;
    [
        turn.x, turn.y, turn.z, turn.w, place.x, place.y, place.z, size.x, size.y, size.z,
    ]
}

fn pose(rest: &[u8]) -> Option<Message> {
    let (head, bones) = rest.split_first_chunk::<7>()?;
    let [half, frame @ .., low, high] = head;
    let half = match half {
        0 => Half::Body,
        1 => Half::Face,
        _ => return None,
    };
    let (bones, []) = bones.as_chunks::<{ 2 + 10 * 4 }>() else {
        return None;
    };
    if bones.len() != usize::from(u16::from_le_bytes([*low, *high])) {
        return None;
    }
    let bone = |bytes: &[u8; 42]| {
        let (floats, _) = bytes[2..].as_chunks();
        let [qx, qy, qz, qw, px, py, pz, sx, sy, sz] =
            std::array::from_fn(|i| f64::from(f32::from_le_bytes(floats[i])));
        let vector = |x, y, z| Vec3 { x, y, z };
        let place = Place {
            turn: Quat {
                x: qx,
                y: qy,
                z: qz,
                w: qw,
            },
            place: vector(px, py, pz),
            size: vector(sx, sy, sz),
        };
        (u16::from_le_bytes([bytes[0], bytes[1]]), place)
    };
    Some(Message::Pose {
        half,
        frame: i32::from_le_bytes(*frame),
        bones: bones.iter().map(bone).collect(),
    })
}

fn parse(json: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(json).map_err(|e| e.to_string())
}

fn text(value: &Value) -> Result<String, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{value} is no text"))?;
    Ok(text.into())
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt;

    use super::*;

    fn place(first: f64) -> Place {
        let at = |i: i32| first + f64::from(i) / 8.0;
        Place {
            turn: Quat {
                x: at(0),
                y: at(1),
                z: at(2),
                w: at(3),
            },
            place: Vec3 {
                x: at(4),
                y: at(5),
                z: at(6),
            },
            size: Vec3 {
                x: at(7),
                y: at(8),
                z: at(9),
            },
        }
    }

    fn one_of_each() -> [Message; 4] {
        [
            Message::Hello {
                character: "lena".into(),
                glb: "/été/lena.glb".into(),
                bones: vec!["master".into(), "Hips".into()],
            },
            Message::Pose {
                half: Half::Face,
                frame: -1,
                bones: vec![(12, place(0.0)), (300, place(-2.0))],
            },
            Message::Sound {
                request: "one".into(),
                start: 1.5,
                rate: 16_000,
                channels: 1,
                pcm: Bytes::from_static(&[1, 0, 0xff, 0x7f]),
            },
            Message::Stop {
                request: "one".into(),
            },
        ]
    }

    /// Length, kind, rest.
    fn framed(kind: u8, rest: &[u8]) -> Vec<u8> {
        let mut bytes = (rest.len() as u32 + 1).to_le_bytes().to_vec();
        bytes.push(kind);
        bytes.extend(rest);
        bytes
    }

    #[test]
    fn each_message_byte_for_byte() {
        let [hello, pose, sound, stop] = one_of_each();

        let json =
            r#"{"bones":["master","Hips"],"character":"lena","glb":"/été/lena.glb","version":1}"#;
        assert_eq!(hello.encode(), framed(1, json.as_bytes()));

        let mut rest = vec![1, 0xff, 0xff, 0xff, 0xff, 2, 0];
        for (bone, first) in [([12, 0], 0.0f32), ([0x2c, 0x01], -2.0)] {
            rest.extend(bone);
            rest.extend((0..10).flat_map(|i| (first + i as f32 / 8.0).to_le_bytes()));
        }
        assert_eq!(pose.encode(), framed(2, &rest));

        let json = br#"{"channels":1,"rate":16000,"request":"one","start":1.5}"#;
        let mut rest = vec![json.len() as u8, 0, 0, 0];
        rest.extend(json);
        rest.extend([1, 0, 0xff, 0x7f]);
        assert_eq!(sound.encode(), framed(3, &rest));

        assert_eq!(stop.encode(), framed(4, br#"{"request":"one"}"#));
    }

    #[test]
    fn they_come_back() {
        for message in one_of_each() {
            let bytes = message.encode();
            assert_eq!(Message::decode(bytes[4], &bytes[5..]), Ok(message));
        }
    }

    #[tokio::test]
    async fn a_message_in_pieces() {
        let messages = one_of_each();
        let bytes: Vec<u8> = messages.iter().flat_map(Message::encode).collect();
        let (mut from, mut to) = tokio::io::duplex(1);
        let sent = tokio::spawn(async move { to.write_all(&bytes).await });
        for message in messages {
            assert_eq!(read(&mut from).await.unwrap(), Some(message));
        }
        assert_eq!(read(&mut from).await.unwrap(), None);
        sent.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn what_is_cut_or_not_known_is_an_error() {
        let whole = one_of_each()[1].encode();
        for end in 1..whole.len() {
            assert!(read(&mut &whole[..end]).await.is_err(), "{end}");
        }
        for (kind, rest) in [
            (0, &b""[..]),
            (5, b"{}"),
            (1, b"{}"),
            (1, b"x"),
            (2, &[2, 0, 0, 0, 0, 0, 0]),
            (2, &[0, 0, 0, 0, 0, 1, 0]),
            (3, &[9, 0, 0, 0, b'{', b'}']),
            (4, b"[]"),
        ] {
            assert!(Message::decode(kind, rest).is_err(), "{kind} {rest:?}");
        }
        assert!(read(&mut &[0u8; 4][..]).await.is_err(), "no kind");
    }
}
