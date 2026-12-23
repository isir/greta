//! What the AzureTTS worker does to the SSML it receives, reproduced exactly so that the keys of `tests/tts/` keep
//! working.

use sha2::{Digest, Sha256};

/// Python's `str.strip()`: removes leading and trailing whitespace as Python defines it (Unicode White_Space plus
/// the separators U+001C to U+001F, which Rust's `trim` keeps).
pub fn python_strip(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

/// `adapt_ssml`: `<mark name` → `<bookmark mark`; each match of `(<prosody ).+?(>)` (at least one character, not a
/// newline, then the first `>`) → `<voice name="<voice>">`; `</prosody>` → `</voice>`.
pub fn adapt(ssml: &str, voice: &str) -> String {
    const OPEN: &str = "<prosody ";
    let marks = ssml.replace("<mark name", "<bookmark mark");
    let voice_tag = format!("<voice name=\"{voice}\">");
    let mut out = String::with_capacity(marks.len());
    let mut rest = marks.as_str();
    while let Some(at) = rest.find(OPEN) {
        let after = &rest[at + OPEN.len()..];
        match prosody_end(after) {
            Some(end) => {
                out.push_str(&rest[..at]);
                out.push_str(&voice_tag);
                rest = &after[end..];
            }
            None => {
                // No match here: the regular expression tries again one character further.
                out.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("</prosody>", "</voice>")
}

/// Where `.+?>` ends at the start of `text`: one character or more, none a newline, up to the first `>` after the
/// first character. Byte index just after that `>`.
fn prosody_end(text: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    let (_, first) = chars.next()?;
    if first == '\n' {
        return None;
    }
    for (i, c) in chars {
        match c {
            '>' => return Some(i + 1),
            '\n' => return None,
            _ => {}
        }
    }
    None
}

/// The replay key: the first 16 hexadecimal digits of the SHA-256 of `adapted` in UTF-8.
pub fn key(adapted: &str) -> String {
    Sha256::digest(adapted.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `re.sub("<[^>]+>", "", ssml).strip()`: the text of the SSML, for the "no recording" error.
pub fn text_of(ssml: &str) -> String {
    let mut out = String::with_capacity(ssml.len());
    let mut rest = ssml;
    while let Some(lt) = rest.find('<') {
        let after = &rest[lt + 1..];
        match after.find('>') {
            Some(gt) if gt > 0 => {
                out.push_str(&rest[..lt]);
                rest = &after[gt + 1..];
            }
            _ => {
                out.push_str(&rest[..=lt]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    python_strip(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_like_python() {
        assert_eq!(python_strip("  \x1c\x1fhi\u{a0}\n"), "hi");
        assert_eq!(python_strip("\u{feff}x"), "\u{feff}x");
        assert_eq!(python_strip("\n<speak/>\n"), "<speak/>");
    }

    #[test]
    fn adapts_marks_and_prosody_to_the_voice() {
        assert_eq!(
            adapt(
                "<speak><prosody pitch=\"+0%\" rate=\"1.0\">Hi <mark name=\"tm1\"/>there</prosody></speak>",
                "V"
            ),
            "<speak><voice name=\"V\">Hi <bookmark mark=\"tm1\"/>there</voice></speak>"
        );
    }

    #[test]
    fn adapts_every_prosody() {
        assert_eq!(
            adapt(
                "<prosody a=\"1\">x</prosody><prosody b=\"2\">y</prosody>",
                "V"
            ),
            "<voice name=\"V\">x</voice><voice name=\"V\">y</voice>"
        );
    }

    #[test]
    fn a_prosody_tag_spanning_lines_is_left_as_it_is() {
        assert_eq!(
            adapt("<prosody \nrate=\"1\">x</prosody>", "V"),
            "<prosody \nrate=\"1\">x</voice>"
        );
    }

    #[test]
    fn the_non_greedy_match_takes_at_least_one_character() {
        assert_eq!(
            adapt("<prosody >x>y</prosody>", "V"),
            "<voice name=\"V\">y</voice>"
        );
    }

    #[test]
    fn other_tags_starting_with_prosody_are_left_alone() {
        assert_eq!(adapt("<prosodyx a=\"1\">", "V"), "<prosodyx a=\"1\">");
    }

    #[test]
    fn key_is_the_start_of_the_sha256_of_the_utf8_text() {
        assert_eq!(key("<speak>été</speak>"), "709e7272ea070eef");
    }

    #[test]
    fn text_removes_tags_and_strips() {
        assert_eq!(
            text_of("<a>I am <b x=\"1\">sorry</b>, ok</a>"),
            "I am sorry, ok"
        );
        assert_eq!(text_of("<>x<y"), "<>x<y");
        assert_eq!(text_of(" <s> a </s> "), "a");
    }
}
