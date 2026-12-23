//! FAP and BAP frames as the ActiveMQ FAP and BAP Senders write them.
//!
//! A message body is `"\n"` followed, for each frame, by a mask line (`"1 "` or `"0 "` for each parameter
//! from 1, then `"\n"`) and a value line (the frame number, `" "`, each set value followed by `" "`, then `"\n"`).

use std::fmt;

/// One FAP or BAP frame: its number on Greta's 40 ms clock and, for each parameter from 1, its value if set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamFrame {
    /// Frame number (Java `int`).
    pub number: i32,
    /// `values[i]` is parameter `i + 1`: `Some(value)` when set in the mask, `None` otherwise.
    pub values: Vec<Option<i32>>,
}

impl ParamFrame {
    /// Value of parameter `param` (numbered from 1, as in MPEG-4), if it is set.
    pub fn value(&self, param: usize) -> Option<i32> {
        param
            .checked_sub(1)
            .and_then(|i| self.values.get(i).copied().flatten())
    }
}

/// A body that is not frame text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameError(pub String);

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bad frame text: {}", self.0)
    }
}

impl std::error::Error for FrameError {}

/// Frames of a FAP or BAP message body.
pub fn decode(body: &str) -> Result<Vec<ParamFrame>, FrameError> {
    let lines: Vec<&str> = body.split('\n').filter(|l| !l.trim().is_empty()).collect();
    if !lines.len().is_multiple_of(2) {
        return Err(FrameError(format!(
            "{} lines: a mask line without its value line",
            lines.len()
        )));
    }
    lines
        .chunks(2)
        .map(|pair| decode_frame(pair[0], pair[1]))
        .collect()
}

fn decode_frame(mask_line: &str, value_line: &str) -> Result<ParamFrame, FrameError> {
    let mask = mask_line
        .split_whitespace()
        .map(|m| match m {
            "0" => Ok(false),
            "1" => Ok(true),
            _ => Err(FrameError(format!("mask entry {m:?}"))),
        })
        .collect::<Result<Vec<bool>, _>>()?;
    let mut numbers = value_line.split_whitespace().map(|n| {
        n.parse::<i32>()
            .map_err(|_| FrameError(format!("not an integer: {n:?}")))
    });
    let number = numbers
        .next()
        .ok_or_else(|| FrameError("empty value line".into()))??;
    let set: Vec<i32> = numbers.collect::<Result<_, _>>()?;
    let expected = mask.iter().filter(|&&m| m).count();
    if set.len() != expected {
        return Err(FrameError(format!(
            "frame {number}: {} values for {expected} set parameters",
            set.len()
        )));
    }
    let mut set = set.into_iter();
    let values = mask
        .into_iter()
        .map(|m| if m { set.next() } else { None })
        .collect();
    Ok(ParamFrame { number, values })
}

/// The message body for `frames`, byte for byte as the Java senders write it.
pub fn encode(frames: &[ParamFrame]) -> String {
    let mut body = String::from("\n");
    for frame in frames {
        for value in &frame.values {
            body.push_str(if value.is_some() { "1 " } else { "0 " });
        }
        body.push('\n');
        body.push_str(&frame.number.to_string());
        body.push(' ');
        for value in frame.values.iter().flatten() {
            body.push_str(&value.to_string());
            body.push(' ');
        }
        body.push('\n');
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(number: i32, values: &[Option<i32>]) -> ParamFrame {
        ParamFrame {
            number,
            values: values.to_vec(),
        }
    }

    #[test]
    fn decodes_mask_and_values_of_one_frame() {
        let frames = decode("\n1 0 1 \n7 5 -3 \n").unwrap();
        assert_eq!(frames, vec![frame(7, &[Some(5), None, Some(-3)])]);
    }

    #[test]
    fn value_is_numbered_from_one() {
        let f = frame(7, &[Some(5), None, Some(-3)]);
        assert_eq!(f.value(1), Some(5));
        assert_eq!(f.value(2), None);
        assert_eq!(f.value(3), Some(-3));
        assert_eq!(f.value(0), None);
        assert_eq!(f.value(4), None);
    }

    #[test]
    fn decodes_several_frames_of_one_body() {
        let frames = decode("\n0 1 \n10 4 \n1 1 \n11 -2 9 \n").unwrap();
        assert_eq!(
            frames,
            vec![frame(10, &[None, Some(4)]), frame(11, &[Some(-2), Some(9)])]
        );
    }

    #[test]
    fn decodes_a_frame_with_no_parameter_set() {
        let frames = decode("\n0 0 \n12 \n").unwrap();
        assert_eq!(frames, vec![frame(12, &[None, None])]);
    }

    #[test]
    fn encodes_like_the_java_senders() {
        let body = encode(&[
            frame(7, &[Some(5), None, Some(-3)]),
            frame(8, &[None, None, None]),
        ]);
        assert_eq!(body, "\n1 0 1 \n7 5 -3 \n0 0 0 \n8 \n");
    }

    #[test]
    fn rejects_a_value_count_that_differs_from_the_mask() {
        assert!(decode("\n1 1 \n7 5 \n").is_err());
        assert!(decode("\n1 0 \n7 5 6 \n").is_err());
    }

    #[test]
    fn rejects_a_mask_line_without_its_value_line() {
        assert!(decode("\n1 0 \n").is_err());
    }

    #[test]
    fn rejects_text_that_is_not_numbers() {
        assert!(decode("\n1 x \n7 5 6 \n").is_err());
        assert!(decode("\n1 \nseven 5 \n").is_err());
        assert!(decode("\n2 \n7 5 \n").is_err());
    }
}
