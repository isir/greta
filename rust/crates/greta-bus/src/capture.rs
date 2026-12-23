//! Recording one request the way `tests/reference.py` captures it: the FAP and BAP frames and the audio whose
//! request id is the request's, until its `end` or `stopped` feedback (and whatever still comes during the
//! settle time after it).
//!
//! Files written per request, for `compare_golden.py`:
//! - `faps.txt`, `baps.txt`: the frames in Greta's own text format ([`crate::frames::encode`]), absolute numbers;
//! - `audio.txt`: one line `<start s> <duration s>` per audio message;
//! - `end.txt`: `end`, `stopped` or `timeout`.

use std::path::Path;

use crate::frames::{self, ParamFrame};
use crate::messages::{BusMessage, Feedback, FeedbackKind};
use crate::requests::RequestId;

/// What has been received for one request so far.
#[derive(Debug, Clone)]
pub struct Recording {
    id: RequestId,
    fap: Vec<ParamFrame>,
    bap: Vec<ParamFrame>,
    audio: Vec<(f64, f64)>,
    end: Option<&'static str>,
}

impl Recording {
    /// An empty recording of request `id`.
    pub fn new(id: &RequestId) -> Self {
        Recording {
            id: id.clone(),
            fap: Vec::new(),
            bap: Vec::new(),
            audio: Vec::new(),
            end: None,
        }
    }

    /// Keeps `msg` if it belongs to the request. Returns whether the request has ended (`end` or `stopped`).
    pub fn feed(&mut self, msg: &BusMessage) -> bool {
        let id = self.id.as_str();
        match msg {
            BusMessage::Fap { request_id, frames } if request_id == id => {
                self.fap.extend(frames.iter().cloned())
            }
            BusMessage::Bap { request_id, frames } if request_id == id => {
                self.bap.extend(frames.iter().cloned())
            }
            BusMessage::Audio(audio) if audio.request_id == id => {
                self.audio.push((audio.start_s, audio.duration_s()))
            }
            BusMessage::Feedback(Feedback {
                request_id, kind, ..
            }) if request_id == id && self.end.is_none() => match kind {
                FeedbackKind::End => self.end = Some("end"),
                FeedbackKind::Stopped => self.end = Some("stopped"),
                _ => {}
            },
            _ => {}
        }
        self.end.is_some()
    }

    /// `end` or `stopped` once the request has ended.
    pub fn end(&self) -> Option<&'static str> {
        self.end
    }

    /// Face frames, as Greta's frame text.
    pub fn faps_text(&self) -> String {
        frames::encode(&self.fap)
    }

    /// Body frames, as Greta's frame text.
    pub fn baps_text(&self) -> String {
        frames::encode(&self.bap)
    }

    /// Total duration of the request's audio, seconds.
    pub fn audio_s(&self) -> f64 {
        self.audio.iter().map(|(_, duration)| duration).sum()
    }

    /// One line `<start s> <duration s>` per audio message.
    pub fn audio_text(&self) -> String {
        self.audio
            .iter()
            .map(|(start, duration)| format!("{start} {duration}\n"))
            .collect()
    }

    /// Writes the four files into `dir` (created if needed); `end.txt` says `timeout` if the request never ended.
    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("faps.txt"), self.faps_text())?;
        std::fs::write(dir.join("baps.txt"), self.baps_text())?;
        std::fs::write(dir.join("audio.txt"), self.audio_text())?;
        std::fs::write(
            dir.join("end.txt"),
            format!("{}\n", self.end.unwrap_or("timeout")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{Audio, AudioFormat};

    fn id(s: &str) -> RequestId {
        RequestId::new(s).unwrap()
    }

    fn frame(number: i32, value: i32) -> ParamFrame {
        ParamFrame {
            number,
            values: vec![Some(value), None],
        }
    }

    fn fap(request: &str, number: i32, value: i32) -> BusMessage {
        BusMessage::Fap {
            request_id: request.into(),
            frames: vec![frame(number, value)],
        }
    }

    fn feedback(request: &str, kind: FeedbackKind) -> BusMessage {
        BusMessage::Feedback(Feedback {
            request_id: request.into(),
            kind,
            time_ms: 0,
        })
    }

    fn audio(request: &str, start_s: f64, bytes: usize) -> BusMessage {
        BusMessage::Audio(Audio {
            request_id: request.into(),
            start_s,
            format: AudioFormat {
                encoding: "PCM_SIGNED".into(),
                sample_rate: 16000.0,
                sample_size_bits: 16,
                channels: 1,
                frame_size: 2,
                frame_rate: 16000.0,
                big_endian: false,
            },
            pcm: vec![0; bytes],
        })
    }

    #[test]
    fn keeps_only_the_requests_frames_and_audio() {
        let mut rec = Recording::new(&id("r1"));
        assert!(!rec.feed(&fap("old", 9, 1)));
        assert!(!rec.feed(&fap("r1", 10, 5)));
        assert!(!rec.feed(&BusMessage::Bap {
            request_id: "r1".into(),
            frames: vec![frame(10, -7)],
        }));
        assert!(!rec.feed(&audio("r1", 0.4, 32_000)));
        assert!(!rec.feed(&audio("r2", 0.9, 16_000)));
        assert_eq!(rec.faps_text(), "\n1 0 \n10 5 \n");
        assert_eq!(rec.baps_text(), "\n1 0 \n10 -7 \n");
        assert_eq!(rec.audio_text(), "0.4 1\n");
        assert_eq!(rec.end(), None);
    }

    #[test]
    fn audio_duration_adds_up_the_requests_audio_messages() {
        let mut rec = Recording::new(&id("r1"));
        assert_eq!(rec.audio_s(), 0.0);
        rec.feed(&audio("r1", 0.4, 32_000));
        rec.feed(&audio("r2", 0.9, 16_000));
        rec.feed(&audio("r1", 1.4, 16_000));
        assert_eq!(rec.audio_s(), 1.5);
    }

    #[test]
    fn ends_on_its_own_end_or_stopped_feedback_only() {
        let mut rec = Recording::new(&id("r1"));
        assert!(!rec.feed(&feedback("r1", FeedbackKind::Start)));
        assert!(!rec.feed(&feedback("r2", FeedbackKind::End)));
        assert!(!rec.feed(&feedback("cancel-r1", FeedbackKind::End)));
        assert!(rec.feed(&feedback("r1", FeedbackKind::Stopped)));
        assert_eq!(rec.end(), Some("stopped"));

        let mut rec = Recording::new(&id("r1"));
        assert!(rec.feed(&feedback("r1", FeedbackKind::End)));
        assert_eq!(rec.end(), Some("end"));
    }

    #[test]
    fn keeps_recording_after_the_end_for_the_settle_time() {
        let mut rec = Recording::new(&id("r1"));
        rec.feed(&feedback("r1", FeedbackKind::End));
        assert!(rec.feed(&fap("r1", 11, 3)));
        assert_eq!(rec.faps_text(), "\n1 0 \n11 3 \n");
    }

    #[test]
    fn writes_the_four_files() {
        let dir = std::env::temp_dir().join(format!("greta-bus-capture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut rec = Recording::new(&id("r1"));
        rec.feed(&fap("r1", 10, 5));
        rec.write(&dir.join("never-ended")).unwrap();
        rec.feed(&feedback("r1", FeedbackKind::End));
        rec.write(&dir.join("ended")).unwrap();
        let read =
            |sub: &str, file: &str| std::fs::read_to_string(dir.join(sub).join(file)).unwrap();
        assert_eq!(read("never-ended", "end.txt"), "timeout\n");
        assert_eq!(read("ended", "end.txt"), "end\n");
        assert_eq!(read("ended", "faps.txt"), "\n1 0 \n10 5 \n");
        assert_eq!(read("ended", "baps.txt"), "\n");
        assert_eq!(read("ended", "audio.txt"), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
