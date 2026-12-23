//! A voice that says any sentence at once, and can write what it said as recordings.

use std::collections::BTreeMap;
use std::path::Path;

use greta_tts::protocol::Event;
use greta_tts::ssml::key;
use greta_tts::worker::{Synthesis, Synthesizer};

const CHARACTER_MS: f64 = 40.0;
/// Azure's first viseme.
const LEAD_MS: f64 = 50.0;

/// Makes up a recording for any sentence, and keeps it with its SSML, by key.
#[derive(Default)]
pub struct MadeUp {
    pub said: BTreeMap<String, (String, Synthesis)>,
}

impl MadeUp {
    /// Writes its recordings into `folder`, for `GRETA_TTS_REPLAY`; how long they last, in milliseconds.
    pub fn write(&self, folder: &Path) -> Result<usize, String> {
        let mut lasts = 0;
        for (key, (ssml, synthesis)) in &self.said {
            lasts += synthesis.wav.len() / 32;
            let events = synthesis.events.iter().map(|event| event.line() + "\n");
            for (kind, content) in [
                ("wav", synthesis.wav.clone()),
                ("events", events.collect::<String>().into_bytes()),
                ("ssml", format!("{ssml}\n").into_bytes()),
            ] {
                let path = folder.join(format!("{key}.{kind}"));
                std::fs::write(&path, content).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        Ok(lasts)
    }
}

impl Synthesizer for MadeUp {
    fn synthesize(&mut self, ssml: &str, _voice: &str) -> Result<Synthesis, String> {
        let mut at = LEAD_MS;
        let mut events = vec![Event::Viseme {
            offset_ms: at,
            id: 0,
        }];
        let mut words = 0;
        let mut rest = ssml;
        while !rest.is_empty() {
            if let Some((tag, after)) = rest.strip_prefix('<').and_then(|tag| tag.split_once('>')) {
                let value = |name: &str| {
                    let value = tag.strip_prefix(name)?.split('"').next()?;
                    Some(value.to_string())
                };
                if let Some(name) = value("bookmark mark=\"") {
                    events.push(Event::Bookmark {
                        name,
                        offset_ms: at,
                    });
                }
                if let Some(time) = value("break time=\"") {
                    at += time.trim_end_matches("ms").parse::<f64>().unwrap_or(0.0);
                }
                rest = after;
                continue;
            }
            // A `<` that opens no tag is read out, with the rest.
            let end = rest.find('<').filter(|&at| at > 0).unwrap_or(rest.len());
            for word in rest[..end].split_inclusive(char::is_whitespace) {
                if !word.trim().is_empty() {
                    // Goes through all the visemes, 1 to 21.
                    events.push(Event::Viseme {
                        offset_ms: at,
                        id: 1 + words * 8 % 21,
                    });
                    words += 1;
                }
                at += CHARACTER_MS * word.chars().count() as f64;
            }
            rest = &rest[end..];
        }
        let key = key(ssml);
        // 16 kHz, 16 bits, mono, as Azure's.
        let mut sound = vec![0; at as usize * 32];
        sound[..key.len()].copy_from_slice(key.as_bytes());
        let synthesis = Synthesis {
            wav: wav(&sound),
            events,
        };
        self.said.insert(key, (ssml.to_string(), synthesis.clone()));
        Ok(synthesis)
    }
}

/// A file with the header of Azure's, 46 bytes.
fn wav(sound: &[u8]) -> Vec<u8> {
    let mut file = b"RIFF".to_vec();
    file.extend((sound.len() as u32 + 38).to_le_bytes());
    file.extend(b"WAVEfmt \x12\0\0\0\x01\0\x01\0");
    file.extend(16_000u32.to_le_bytes());
    file.extend(32_000u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0\0\0data");
    file.extend((sound.len() as u32).to_le_bytes());
    file.extend(sound);
    file
}
