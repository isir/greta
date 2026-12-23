//! STOMP 1.1 and 1.2 frames, from the bytes of a connection and back.

use bytes::{Buf, Bytes, BytesMut};
use tokio_util::codec::Decoder;

/// Command and headers of a frame, with the empty line after them.
pub const MAX_HEAD: usize = 64 * 1024;
/// Body of a frame.
pub const MAX_BODY: usize = 64 * 1024 * 1024;

/// The versions the broker speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    V1_1,
    V1_2,
}

/// A frame, its headers without their escapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub command: String,
    pub headers: Vec<(String, String)>,
    pub body: Bytes,
}

impl Frame {
    /// The value of the first header of that name.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        headers.find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

/// Reads the frames of one client.
#[derive(Debug, Default)]
pub struct Frames {
    /// The version agreed on, which decides the escapes; none before `CONNECT`.
    pub version: Option<Version>,
    /// The frame whose body is still to come, with its `content-length`.
    begun: Option<(Frame, Option<usize>)>,
    /// How many of the waiting bytes hold no end of what is being read: they are not searched again.
    searched: usize,
}

/// Why reading a client's frames ended.
#[derive(Debug)]
pub enum FrameError {
    Io(std::io::Error),
    /// What the client is told in an `ERROR`.
    Refused(String),
}

impl From<std::io::Error> for FrameError {
    fn from(e: std::io::Error) -> Self {
        FrameError::Io(e)
    }
}

impl Decoder for Frames {
    type Item = Frame;
    type Error = FrameError;

    fn decode(&mut self, bytes: &mut BytesMut) -> Result<Option<Frame>, FrameError> {
        if self.begun.is_none() {
            let Some(end) = self.end_of_head(bytes)? else {
                return Ok(None);
            };
            self.begun = Some(read_head(&bytes.split_to(end), self.version)?);
            self.searched = 0;
        }
        let Some((_, length)) = &self.begun else {
            return Ok(None);
        };
        let end = match *length {
            Some(length) if bytes.len() <= length => return Ok(None),
            Some(length) if bytes[length] != 0 => {
                return refuse(format!("no NUL after the {length} bytes of content-length"));
            }
            Some(length) => length,
            None => {
                let nul = bytes[self.searched..].iter().position(|b| *b == 0);
                let end = nul.map(|at| self.searched + at);
                if end.unwrap_or(bytes.len()) > MAX_BODY {
                    return refuse(format!("a body of more than {MAX_BODY} bytes"));
                }
                self.searched = bytes.len();
                match end {
                    Some(end) => end,
                    None => return Ok(None),
                }
            }
        };
        let body = bytes.split_to(end).freeze();
        bytes.advance(1);
        self.searched = 0;
        Ok(self.begun.take().map(|(frame, _)| Frame { body, ..frame }))
    }
}

impl Frames {
    /// Where the empty line of the next frame ends, once it is there. Line breaks before the frame are dropped.
    fn end_of_head(&mut self, bytes: &mut BytesMut) -> Result<Option<usize>, FrameError> {
        if self.searched == 0 {
            let breaks = bytes.iter().take_while(|b| matches!(b, b'\n' | b'\r'));
            let breaks = breaks.count();
            bytes.advance(breaks);
        }
        let head = &bytes[..bytes.len().min(MAX_HEAD)];
        for at in self.searched..head.len() {
            match &head[at..] {
                [0, ..] => return refuse("no empty line after the headers"),
                [b'\n', b'\n', ..] => return Ok(Some(at + 2)),
                [b'\n', b'\r', b'\n', ..] => return Ok(Some(at + 3)),
                _ => {}
            }
        }
        if head.len() == MAX_HEAD {
            return refuse(format!("headers of more than {MAX_HEAD} bytes"));
        }
        // The last two bytes may begin the empty line.
        self.searched = head.len().saturating_sub(2);
        Ok(None)
    }
}

/// Reads command and headers up to the empty line; the second value is the `content-length`.
fn read_head(bytes: &[u8], version: Option<Version>) -> Result<(Frame, Option<usize>), FrameError> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return refuse("the headers are not UTF-8");
    };
    let mut lines = text.lines().take_while(|line| !line.is_empty());
    let command = lines.next().unwrap_or_default();
    let connects = matches!(command, "CONNECT" | "STOMP");
    if version.is_none() && !connects {
        return refuse(format!(
            "the first frame must be CONNECT or STOMP, not {}",
            quoted(command)
        ));
    }
    let mut headers = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return refuse(format!("a header without a colon, {}", quoted(line)));
        };
        let (name, value) = match version {
            Some(version) if !connects => (unescape(name, version), unescape(value, version)),
            _ => (Some(name.to_string()), Some(value.to_string())),
        };
        let (Some(name), Some(value)) = (name, value) else {
            return refuse(format!("an undefined escape in {}", quoted(line)));
        };
        headers.push((name, value));
    }
    let frame = Frame {
        command: command.to_string(),
        headers,
        body: Bytes::new(),
    };
    let length = match frame.header("content-length") {
        None => None,
        Some(text) => match text.parse::<usize>() {
            Ok(length) if text.bytes().all(|b| b.is_ascii_digit()) => Some(length),
            _ => return refuse(format!("content-length {} is not a number", quoted(text))),
        },
    };
    if length > Some(MAX_BODY) {
        return refuse(format!("a body of more than {MAX_BODY} bytes"));
    }
    Ok((frame, length))
}

fn refuse<T>(why: impl Into<String>) -> Result<T, FrameError> {
    Err(FrameError::Refused(why.into()))
}

/// The beginning of `text`, for a message.
pub(super) fn quoted(text: &str) -> String {
    format!("{:?}", text.chars().take(100).collect::<String>())
}

/// Undoes the escapes of a header's name or value; `None` if one is undefined.
fn unescape(text: &str, version: Version) -> Option<String> {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        plain.push(match c {
            '\\' => match chars.next()? {
                'n' => '\n',
                'c' => ':',
                '\\' => '\\',
                'r' if version == Version::V1_2 => '\r',
                _ => return None,
            },
            c => c,
        });
    }
    Some(plain)
}

/// A frame's command and headers as they are sent, up to the empty line.
pub fn head(command: &str, headers: &[(String, String)], version: Version) -> Vec<u8> {
    let mut text = format!("{command}\n");
    for (name, value) in headers {
        if command == "CONNECTED" {
            text += &format!("{name}:{value}\n");
        } else {
            text += &format!("{}:{}\n", escape(name, version), escape(value, version));
        }
    }
    text.push('\n');
    text.into_bytes()
}

fn escape(text: &str, version: Version) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace(':', "\\c");
    match version {
        Version::V1_1 => escaped,
        Version::V1_2 => escaped.replace('\r', "\\r"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(command: &str, headers: &[(&str, &str)], body: &'static [u8]) -> Frame {
        Frame {
            command: command.to_string(),
            headers: owned(headers),
            body: Bytes::from_static(body),
        }
    }

    fn owned(headers: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |(name, value): &(&str, &str)| (name.to_string(), value.to_string());
        headers.iter().map(own).collect()
    }

    /// The frames in `pieces`, which come one after the other.
    fn read<'a>(
        version: Version,
        pieces: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<Vec<Frame>, FrameError> {
        let mut frames = Frames {
            version: Some(version),
            ..Frames::default()
        };
        let (mut buffer, mut got) = (BytesMut::new(), Vec::new());
        for piece in pieces {
            buffer.extend_from_slice(piece);
            while let Some(frame) = frames.decode(&mut buffer)? {
                got.push(frame);
            }
        }
        Ok(got)
    }

    fn refused(version: Version, bytes: &[u8]) -> String {
        match read(version, [bytes]) {
            Err(FrameError::Refused(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn frames_come_in_any_pieces() {
        let bytes = b"\n\r\nSUBSCRIBE\nid:a\ndestination:/topic/t\n\n\0\n\
            SEND\ndestination:/topic/t\ncontent-length:5\n\nhe\0lo\0SEND\nd:1\n\nhey\0\n";
        let expected = [
            frame(
                "SUBSCRIBE",
                &[("id", "a"), ("destination", "/topic/t")],
                b"",
            ),
            frame(
                "SEND",
                &[("destination", "/topic/t"), ("content-length", "5")],
                b"he\0lo",
            ),
            frame("SEND", &[("d", "1")], b"hey"),
        ];
        for cut in 0..=bytes.len() {
            let (first, second) = bytes.split_at(cut);
            assert_eq!(read(Version::V1_2, [first, second]).unwrap(), expected);
        }
        assert_eq!(read(Version::V1_2, bytes.chunks(1)).unwrap(), expected);
    }

    #[test]
    fn escapes_by_version() {
        let value = |version, bytes: &[u8]| read(version, [bytes]).unwrap()[0].headers.clone();
        let bytes = b"SEND\nn\\cote:a\\cb\\\\c\\nd\n\n\0";
        let headers = owned(&[("n:ote", "a:b\\c\nd")]);
        for version in [Version::V1_1, Version::V1_2] {
            assert_eq!(value(version, bytes), headers);
            assert_eq!([head("SEND", &headers, version), vec![0]].concat(), bytes);
        }
        let headers = owned(&[("note", "a\rb")]);
        assert_eq!(value(Version::V1_2, b"SEND\nnote:a\\rb\n\n\0"), headers);
        assert_eq!(value(Version::V1_1, b"SEND\nnote:a\rb\n\n\0"), headers);
        assert_eq!(
            head("SEND", &headers, Version::V1_2),
            b"SEND\nnote:a\\rb\n\n"
        );
        assert_eq!(
            head("SEND", &headers, Version::V1_1),
            b"SEND\nnote:a\rb\n\n"
        );
    }

    /// STOMP 1.2, "Value Encoding": for the sake of 1.0.
    #[test]
    fn connecting_is_not_escaped() {
        let headers = owned(&[("login", "a\\cb")]);
        for command in ["CONNECT", "STOMP"] {
            let bytes = format!("{command}\nlogin:a\\cb\n\n\0");
            let mut frames = Frames::default();
            let read = frames.decode(&mut BytesMut::from(bytes.as_bytes()));
            assert_eq!(read.unwrap().unwrap().headers, headers);
        }
        assert_eq!(
            head("CONNECTED", &headers, Version::V1_2),
            b"CONNECTED\nlogin:a\\cb\n\n"
        );
    }

    #[test]
    fn spaces_and_empty_values_are_kept() {
        let bytes = "SEND\nnote: a \nnone:\nurl:http://x\né:é\n\n\0".as_bytes();
        let frames = read(Version::V1_2, [bytes]).unwrap();
        let expected = [
            ("note", " a "),
            ("none", ""),
            ("url", "http://x"),
            ("é", "é"),
        ];
        assert_eq!(frames, [frame("SEND", &expected, b"")]);
        assert_eq!(frames[0].header("note"), Some(" a "));
        assert_eq!(frames[0].header("nothing"), None);
    }

    #[test]
    fn the_first_header_of_a_name_counts() {
        let bytes = b"SEND\nnote:first\nnote:second\ncontent-length:1\ncontent-length:9\n\nx\0";
        let frames = read(Version::V1_2, [&bytes[..]]).unwrap();
        assert_eq!(frames[0].header("note"), Some("first"));
        assert_eq!(frames[0].body, "x");
    }

    #[test]
    fn carriage_returns_before_line_breaks_go() {
        let bytes = b"SEND\r\nnote:a\r\n\r\nx\r\n\0";
        for version in [Version::V1_1, Version::V1_2] {
            let frames = read(version, bytes.chunks(1)).unwrap();
            assert_eq!(frames, [frame("SEND", &[("note", "a")], b"x\r\n")]);
        }
    }

    #[test]
    fn a_header_line_without_a_colon_is_refused() {
        let why = refused(Version::V1_2, b"SEND\nnocolon\n\n\0");
        assert!(why.contains("nocolon"), "{why}");
    }

    #[test]
    fn an_undefined_escape_is_refused() {
        for (version, value) in [
            (Version::V1_1, "a\\tb"),
            (Version::V1_2, "a\\tb"),
            (Version::V1_1, "a\\rb"),
            (Version::V1_2, "a\\"),
        ] {
            let why = refused(version, format!("SEND\nnote:{value}\n\n\0").as_bytes());
            assert!(why.contains("note"), "{why}");
        }
    }

    #[test]
    fn a_wrong_content_length_is_refused() {
        for (length, body) in [
            ("abc", "x"),
            ("", "x"),
            ("-1", "x"),
            ("+1", "x"),
            ("1", "xyz"),
        ] {
            let bytes = format!("SEND\ncontent-length:{length}\n\n{body}\0");
            let why = refused(Version::V1_2, bytes.as_bytes());
            assert!(why.contains("content-length"), "{why}");
        }
    }

    #[test]
    fn a_head_that_is_not_text_or_does_not_end_is_refused() {
        refused(Version::V1_2, b"SEND\nnote:\xff\n\n\0");
        refused(Version::V1_2, b"DISCONNECT\n\0");
    }

    /// So a web page that posts to the port is answered at once, whatever follows.
    #[test]
    fn nothing_is_read_before_connect() {
        let mut frames = Frames::default();
        let mut bytes = BytesMut::from(&b"POST / HTTP/1.1\r\nHost: localhost\r\n\r\nSEND"[..]);
        match frames.decode(&mut bytes) {
            Err(FrameError::Refused(why)) => assert!(why.contains("POST / HTTP/1.1"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn too_much_is_refused() {
        // `SEND`, `n:` and the line breaks take 9 bytes.
        let head = |length: usize| format!("SEND\nn:{}\n\n\0", "x".repeat(length - 9));
        assert_eq!(
            read(Version::V1_2, [head(MAX_HEAD).as_bytes()])
                .unwrap()
                .len(),
            1
        );
        refused(Version::V1_2, head(MAX_HEAD + 1).as_bytes());
        refused(Version::V1_2, &vec![b'x'; MAX_HEAD + 1]);
        let announced = format!("SEND\ncontent-length:{}\n\n", MAX_BODY + 1);
        refused(Version::V1_2, announced.as_bytes());
        let mut body = b"SEND\n\n".to_vec();
        body.resize(body.len() + MAX_BODY + 1, b'x');
        refused(Version::V1_2, &body);
    }

    #[test]
    fn a_body_of_64_mib_passes() {
        for announced in [format!("content-length:{MAX_BODY}\n"), String::new()] {
            let mut bytes = format!("SEND\n{announced}\n").into_bytes();
            bytes.resize(bytes.len() + MAX_BODY, b'x');
            bytes.push(0);
            let frames = read(Version::V1_2, bytes.chunks(8 * 1024 * 1024)).unwrap();
            assert_eq!(frames[0].body.len(), MAX_BODY);
        }
    }
}
