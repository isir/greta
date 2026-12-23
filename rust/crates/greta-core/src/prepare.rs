//! What a request needs before it can play: its plan and its speech.

use std::sync::Arc;

use greta_tts::worker::Synthesizer;

use crate::character::Character;
use crate::draw::Draw;
use crate::fml::Intention;
use crate::planner::plan;
use crate::signals::Signal;

/// Plans requests for one character and speaks their sentences.
pub struct Preparer {
    character: Arc<Character>,
    voice: String,
    tts: Box<dyn Synthesizer + Send>,
    draw: Box<dyn Draw + Send>,
}

impl Preparer {
    pub fn new(
        character: Arc<Character>,
        voice: &str,
        tts: Box<dyn Synthesizer + Send>,
        draw: Box<dyn Draw + Send>,
    ) -> Preparer {
        Preparer {
            character,
            voice: voice.to_string(),
            tts,
            draw,
        }
    }

    /// The signals of a request, or why it cannot be played.
    pub fn prepare(&mut self, intentions: Vec<Intention>) -> Result<Vec<Signal>, String> {
        let signals = plan(
            intentions,
            &self.character,
            &self.voice,
            self.tts.as_mut(),
            self.draw.as_mut(),
        )?;
        for spoken in signals.iter().filter_map(|signal| signal.audio.as_ref()) {
            self.character.lips.check(&spoken.phonemes)?;
        }
        Ok(signals)
    }
}
