//! DeepGram: when she listens to the user, and what of it goes to the counsellor (`DeepGramFrame.java`).

use greta_bus::messages::{Feedback, FeedbackKind};

/// How long the same sentence is taken for an echo of the last one, in seconds.
const ECHO: f64 = 3.0;
/// How long to wait after a failure, in seconds.
const PAUSE: f64 = 5.0;
/// How the ids of the counsellor's requests begin.
const ANSWERS: [&str; 2] = ["fml-mistral", "fml-endSentence"];
/// What the script writes when it does not listen, or not any more.
const FAILURES: [&str; 2] = ["Could not open socket", "Failed to connect to Deepgram"];

/// What is to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    Nothing,
    /// The script is to listen.
    Listen,
    /// The script is to stop.
    Stop,
    /// This goes to the counsellor, and the script is to stop.
    Send(String),
    /// A line for the output.
    Log(String),
}

#[derive(Debug)]
pub struct Ear {
    /// Listens by itself when she has answered.
    automatic: bool,
    /// Whether the script is there.
    there: bool,
    listening: bool,
    /// From the question to the end of the answer.
    speaking: bool,
    /// The last sentence sent, as [`plain`] text, and when.
    last: Option<(String, f64)>,
    /// When to try again after a failure.
    again: Option<f64>,
}

impl Ear {
    pub fn new(automatic: bool) -> Ear {
        Ear {
            automatic,
            there: false,
            listening: false,
            speaking: false,
            last: None,
            again: None,
        }
    }

    pub fn listens(&self) -> bool {
        self.listening
    }

    /// The script has connected, or has ended.
    pub fn connected(&mut self, there: bool) -> Do {
        let was_there = std::mem::replace(&mut self.there, there);
        if there {
            return self.by_itself();
        }
        self.again = None;
        let was_listening = std::mem::take(&mut self.listening);
        // One that ends before it connects would do so again and again.
        match was_there && was_listening {
            true => self.by_itself(),
            false => Do::Nothing,
        }
    }

    /// Reads a line of the script's output.
    pub fn heard(&mut self, line: &str, now: f64) -> Do {
        if FAILURES.iter().any(|failure| line.contains(failure)) {
            if std::mem::take(&mut self.listening) && self.automatic {
                self.again = Some(now + PAUSE);
            }
            return Do::Log(line.to_string());
        }
        // `Utterance End` is a pause: Java stops there when it listens by itself, and never listens again.
        let Some((_, text)) = line.split_once("Speech Final:") else {
            return Do::Nothing;
        };
        let text = text.trim();
        if !self.listening || !self.passes(text, now) {
            return Do::Nothing;
        }
        self.listening = false;
        Do::Send(text.to_string())
    }

    /// `DeepGramFrame.shouldSendTranscript` (`:167-194`). One sentence in a turn: it then listens no more.
    fn passes(&mut self, text: &str, now: f64) -> bool {
        if text.is_empty() {
            return false;
        }
        let said = plain(text);
        let echo = |(last, at): &(String, f64)| *last == said && now - at < ECHO;
        if self.last.as_ref().is_some_and(echo) {
            return false;
        }
        self.last = Some((said, now));
        true
    }

    /// She is asked for an answer: what the microphone hears until its end may be herself.
    pub fn answers(&mut self) -> Do {
        self.speaking = true;
        self.again = None;
        match std::mem::take(&mut self.listening) {
            true => Do::Stop,
            false => Do::Nothing,
        }
    }

    /// The feedback of any request.
    pub fn told(&mut self, feedback: &Feedback) -> Do {
        let id = &feedback.request_id;
        if !ANSWERS.iter().any(|start| id.starts_with(start)) {
            return Do::Nothing;
        }
        match feedback.kind {
            FeedbackKind::Start => self.answers(),
            // `dead` is for an end that was interrupted before it began. Java does not know it.
            FeedbackKind::End | FeedbackKind::Stopped | FeedbackKind::Dead => {
                self.speaking = false;
                self.by_itself()
            }
            FeedbackKind::Other(_) => Do::Nothing,
        }
    }

    /// The user asks to listen, or to stop.
    pub fn asked(&mut self, listen: bool) -> Do {
        self.again = None;
        match (listen, self.listening) {
            (true, false) => self.listen(),
            (false, true) => {
                self.listening = false;
                Do::Stop
            }
            (true, true) => Do::Log("it listens already".into()),
            (false, false) => Do::Log("it does not listen".into()),
        }
    }

    /// When to call [`Ear::poll`].
    pub fn next_due(&self) -> Option<f64> {
        self.again
    }

    /// Does what is due.
    pub fn poll(&mut self, now: f64) -> Do {
        match self.again {
            Some(again) if again <= now => self.by_itself(),
            _ => Do::Nothing,
        }
    }

    /// Listens if nobody has to ask for it, and she is silent.
    fn by_itself(&mut self) -> Do {
        match self.automatic && !self.listening && !self.speaking {
            true => self.listen(),
            false => Do::Nothing,
        }
    }

    fn listen(&mut self) -> Do {
        self.listening = true;
        self.again = None;
        Do::Listen
    }
}

/// Without accents, marks and capitals (`DeepGramFrame.normalizeFuzzy`, `:152-160`), for the letters of ISO-8859-1.
fn plain(text: &str) -> String {
    let letters = text.chars().flat_map(char::to_lowercase).map(|c| match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    });
    let kept = letters.filter(|c| c.is_ascii_alphanumeric() || *c == ' ');
    let kept: String = kept.collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    words.join(" ")
}
