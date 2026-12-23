//! The worker's stdin protocol and its event lines.

use std::io::{BufRead, Read};

/// A `synth` request: header fields and the raw body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Voice name, e.g. `en-GB-AdaMultilingualNeural`.
    pub voice: String,
    /// Audio file name asked for (only its last component is used).
    pub audio_name: String,
    /// Body bytes (fewer than announced if the stream ended early, as Python's `read(n)`).
    pub body: Vec<u8>,
}

/// What reading the next request gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// A well-formed request.
    Request(Request),
    /// A header that is not `synth <voice> <file> <nbytes>`: the line to answer.
    BadRequest(String),
    /// End of the input.
    End,
}

/// Reads the next request from `input`.
pub fn read_request(input: &mut impl BufRead) -> std::io::Result<Next> {
    let mut header = Vec::new();
    if input.read_until(b'\n', &mut header)? == 0 {
        return Ok(Next::End);
    }
    let bad = |header: &[u8]| {
        Next::BadRequest(format!("error bad request: {}", python_bytes_repr(header)))
    };
    let Ok(text) = std::str::from_utf8(&header) else {
        return Ok(bad(&header));
    };
    let parts: Vec<&str> = text.split_whitespace().collect();
    let ["synth", voice, audio_name, size] = parts[..] else {
        return Ok(bad(&header));
    };
    let Ok(size) = size.parse::<u64>() else {
        return Ok(bad(&header));
    };
    let mut body = Vec::new();
    input.by_ref().take(size).read_to_end(&mut body)?;
    Ok(Next::Request(Request {
        voice: voice.to_string(),
        audio_name: audio_name.to_string(),
        body,
    }))
}

/// Python's `repr()` of a `bytes` value, e.g. `b'hello\n'`.
pub fn python_bytes_repr(bytes: &[u8]) -> String {
    let quote = if bytes.contains(&b'\'') && !bytes.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut repr = format!("b{quote}");
    for &byte in bytes {
        match byte {
            b'\\' => repr.push_str("\\\\"),
            b'\t' => repr.push_str("\\t"),
            b'\n' => repr.push_str("\\n"),
            b'\r' => repr.push_str("\\r"),
            _ if char::from(byte) == quote => {
                repr.push('\\');
                repr.push(quote);
            }
            0x20..=0x7e => repr.push(char::from(byte)),
            _ => repr.push_str(&format!("\\x{byte:02x}")),
        }
    }
    repr.push(quote);
    repr
}

/// A timed event of a synthesis.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `viseme <offset ms> <id>`.
    Viseme {
        /// Offset from the start of the audio, milliseconds.
        offset_ms: f64,
        /// Azure viseme id.
        id: u32,
    },
    /// `bookmark <name> <offset ms>`.
    Bookmark {
        /// Mark name, e.g. `tm1`.
        name: String,
        /// Offset from the start of the audio, milliseconds.
        offset_ms: f64,
    },
    /// `voice <language> <rate>`: CereProc speaks, not Azure. The first event; only phones and marks follow.
    Voice {
        /// Such as `fr-FR`; what the names of the phones mean depends on it.
        language: String,
        /// Samples per second of the audio, which has no header to say so.
        rate: u32,
    },
    /// `phone <start> <end> <name>`, in seconds.
    Phone { start: f64, end: f64, name: String },
    /// `mark <start> <name>`, in seconds.
    Mark { start: f64, name: String },
}

impl Event {
    /// The event of an answer line, if it is one.
    pub fn parse(line: &str) -> Option<Event> {
        if let Some(rest) = line.strip_prefix("viseme ") {
            let (offset, id) = rest.split_once(' ')?;
            Some(Event::Viseme {
                offset_ms: offset.parse().ok()?,
                id: id.parse().ok()?,
            })
        } else if let Some(rest) = line.strip_prefix("bookmark ") {
            let (name, offset) = rest.rsplit_once(' ')?;
            Some(Event::Bookmark {
                name: name.to_string(),
                offset_ms: offset.parse().ok()?,
            })
        } else if let Some(rest) = line.strip_prefix("voice ") {
            let (language, rate) = rest.rsplit_once(' ')?;
            Some(Event::Voice {
                language: language.to_string(),
                rate: rate.parse().ok()?,
            })
        } else if let Some(rest) = line.strip_prefix("phone ") {
            let (start, rest) = rest.split_once(' ')?;
            let (end, name) = rest.split_once(' ')?;
            Some(Event::Phone {
                start: start.parse().ok()?,
                end: end.parse().ok()?,
                name: name.to_string(),
            })
        } else if let Some(rest) = line.strip_prefix("mark ") {
            let (start, name) = rest.split_once(' ')?;
            Some(Event::Mark {
                start: start.parse().ok()?,
                name: name.to_string(),
            })
        } else {
            None
        }
    }

    /// The answer line, formatted like the Python worker (offsets with 2 decimals); CereProc's with all of them.
    pub fn line(&self) -> String {
        match self {
            Event::Viseme { offset_ms, id } => format!("viseme {offset_ms:.2} {id}"),
            Event::Bookmark { name, offset_ms } => format!("bookmark {name} {offset_ms:.2}"),
            Event::Voice { language, rate } => format!("voice {language} {rate}"),
            Event::Phone { start, end, name } => format!("phone {start} {end} {name}"),
            Event::Mark { start, name } => format!("mark {start} {name}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    #[test]
    fn reads_a_request_and_its_body() {
        let mut input = Cursor::new(b"synth en-GB-X output0.wav 5\n<a/>!synth".to_vec());
        assert_eq!(
            read_request(&mut input).unwrap(),
            Next::Request(Request {
                voice: "en-GB-X".into(),
                audio_name: "output0.wav".into(),
                body: b"<a/>!".to_vec(),
            })
        );
        let mut rest = String::new();
        input.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "synth");
    }

    #[test]
    fn a_short_body_is_read_as_far_as_it_goes() {
        let mut input = Cursor::new(b"synth v f.wav 10\nabc".to_vec());
        let Next::Request(req) = read_request(&mut input).unwrap() else {
            panic!()
        };
        assert_eq!(req.body, b"abc");
    }

    #[test]
    fn end_of_input_is_the_end() {
        assert_eq!(
            read_request(&mut Cursor::new(Vec::new())).unwrap(),
            Next::End
        );
    }

    #[test]
    fn a_bad_header_is_answered_with_its_python_repr() {
        let mut input = Cursor::new(b"hello\nsynth v f.wav 0\n".to_vec());
        assert_eq!(
            read_request(&mut input).unwrap(),
            Next::BadRequest("error bad request: b'hello\\n'".into())
        );
        assert!(matches!(
            read_request(&mut input).unwrap(),
            Next::Request(_)
        ));
        for bad in [
            &b"synth v f.wav\n"[..],
            b"synth v f.wav 1 2\n",
            b"speak v f.wav 1\n",
            b"synth v f.wav many\n",
            b"\xff synth\n",
        ] {
            assert!(
                matches!(
                    read_request(&mut Cursor::new(bad.to_vec())).unwrap(),
                    Next::BadRequest(_)
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn bytes_repr_matches_python() {
        // Expected values printed by Python 3 (repr of the bytes).
        assert_eq!(python_bytes_repr(b"hello\n"), "b'hello\\n'");
        assert_eq!(python_bytes_repr(b"it's\n"), "b\"it's\\n\"");
        assert_eq!(
            python_bytes_repr(b"both ' and \"\n"),
            "b'both \\' and \"\\n'"
        );
        assert_eq!(
            python_bytes_repr(b"\x00\xff\t\r\\\n"),
            "b'\\x00\\xff\\t\\r\\\\\\n'"
        );
        assert_eq!(python_bytes_repr("é \n".as_bytes()), "b'\\xc3\\xa9 \\n'");
    }

    #[test]
    fn parses_and_formats_events() {
        assert_eq!(
            Event::parse("viseme 87.50 11"),
            Some(Event::Viseme {
                offset_ms: 87.5,
                id: 11
            })
        );
        assert_eq!(
            Event::parse("bookmark tm2 850.00"),
            Some(Event::Bookmark {
                name: "tm2".into(),
                offset_ms: 850.0
            })
        );
        assert_eq!(Event::parse("done"), None);
        assert_eq!(Event::parse("viseme x 1"), None);
        assert_eq!(
            Event::Viseme {
                offset_ms: 1462.5,
                id: 15
            }
            .line(),
            "viseme 1462.50 15"
        );
        assert_eq!(
            Event::Bookmark {
                name: "end".into(),
                offset_ms: 3262.5
            }
            .line(),
            "bookmark end 3262.50"
        );
    }
}
