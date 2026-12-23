//! A service whose clock the test moves, with a voice that takes no time.

use std::cell::Cell;
use std::sync::Arc;

use greta_bus::frames::ParamFrame;
use greta_bus::messages::{BusMessage, Topics, decode};
use greta_bus::requests::Outgoing;
use greta_core::draw::Draw;
use greta_core::prepare::Preparer;
use greta_core::service::Service;
use greta_tts::protocol::Event;
use greta_tts::worker::{Synthesis, Synthesizer};

use super::body::{Request, session_with};
use super::{VOICE, camille};

/// What the voice of the fixtures says: everything between two markers takes a second, and the sound is silence.
pub struct SecondsLong;

impl Synthesizer for SecondsLong {
    fn synthesize(&mut self, ssml: &str, _: &str) -> Result<Synthesis, String> {
        let (mut end, mut events) = (0, Vec::new());
        for piece in ssml.split('<') {
            let (tag, text) = piece.split_once('>').unwrap_or((piece, ""));
            if tag.starts_with("bookmark") {
                events.push(Event::Bookmark {
                    name: tag.into(),
                    offset_ms: f64::from(end) * 1000.0,
                });
            }
            end += i32::from(!text.trim().is_empty());
        }
        let wav = vec![0; end as usize * 32_000];
        Ok(Synthesis { wav, events })
    }
}

/// A service whose clock the test moves.
pub struct Core {
    pub service: Service,
    pub preparer: Preparer,
    pub now: Cell<f64>,
    /// The body frames given out, each with its request.
    pub frames: Vec<(String, ParamFrame)>,
    /// The sounds, each with its start.
    pub sounds: Vec<(String, f64)>,
}

impl Core {
    pub fn new(draw: impl Draw + Send + 'static) -> Core {
        let character = Arc::new(camille());
        Core {
            service: Service::new(Topics::shadow(), &character, 0.0).unwrap(),
            preparer: Preparer::new(character, VOICE, Box::new(SecondsLong), Box::new(draw)),
            now: Cell::new(0.0),
            frames: Vec::new(),
            sounds: Vec::new(),
        }
    }

    fn keep(&mut self, published: Vec<Outgoing>) {
        for out in published {
            match decode(&Topics::shadow(), &out.destination, &out.headers, &out.body).unwrap() {
                BusMessage::Bap { request_id, frames } => {
                    let frames = frames.into_iter();
                    self.frames
                        .extend(frames.map(|frame| (request_id.clone(), frame)));
                }
                BusMessage::Audio(audio) => self.sounds.push((audio.request_id, audio.start_s)),
                _ => {}
            }
        }
    }

    /// Moves the clock from message to message until `now`.
    pub fn play_until(&mut self, now: f64) {
        while let Some(due) = self.service.next_due().filter(|due| due + 0.001 <= now) {
            let published = self.service.poll(due + 0.001);
            self.keep(published);
        }
        self.now.set(now);
    }

    pub fn act(&mut self, act: impl FnOnce(&mut Service, &dyn Fn() -> f64) -> Vec<Outgoing>) {
        let now = &self.now;
        let published = act(&mut self.service, &|| now.get());
        self.keep(published);
    }

    pub fn prepare(&mut self) {
        let intentions = self.service.next_job().unwrap();
        let signals = self.preparer.prepare(intentions);
        self.act(|service, clock| service.prepared(signals, clock));
    }

    /// The frames given out for the `nth` request, all of them being the core's own.
    pub fn frames_of(&self, nth: usize) -> Vec<&ParamFrame> {
        let id = format!("-{nth}");
        let own = self.frames.iter().filter(|(own, _)| own.ends_with(&id));
        own.map(|(_, frame)| frame).collect()
    }
}

pub fn session(name: &str) -> Vec<Request> {
    session_with(&format!("ways/{name}"), |_| String::new())
}

pub fn numbers<'a>(frames: impl IntoIterator<Item = &'a ParamFrame>) -> Vec<i32> {
    frames.into_iter().map(|frame| frame.number).collect()
}

pub fn same(ours: Option<i32>, java: Option<i32>) -> bool {
    match (ours, java) {
        (Some(ours), Some(java)) => (ours - java).abs() <= 1,
        (ours, java) => ours == java,
    }
}

/// The channels of the arms and legs, which HALT holds.
pub fn is_limb(channel: usize) -> bool {
    (4..=47).contains(&channel) || (123..=180).contains(&channel)
}
