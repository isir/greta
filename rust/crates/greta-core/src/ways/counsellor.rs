//! The counsellor: what a script is asked, and what its lines mean (`MICounselorRL.java`).

use crate::character::Language;

/// Between two parts of a request.
const SEPARATOR: &str = "#SEP#";

/// Lines of the script that begin like this are about itself.
const DIAGNOSTICS: [&str; 3] = [
    "[MICounselorIncrementalDA]",
    "DA_Server",
    "Error in client connection:",
];

/// The choices in Java's window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub condition: String,
    pub user_type: String,
    pub theme: String,
    pub system_prompt: String,
}

impl Settings {
    pub const CONDITIONS: [&str; 2] = ["Baseline", "RL"];
    pub const USER_TYPES: [&str; 3] = ["Resistant", "Hesitant", "Open"];
    pub const THEMES: [&str; 3] = ["Drinking", "Smoking", "Sport"];
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            condition: Settings::CONDITIONS[0].into(),
            user_type: Settings::USER_TYPES[0].into(),
            theme: Settings::THEMES[0].into(),
            system_prompt: String::new(),
        }
    }
}

/// What a line of the script means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// To be said: the first one instead of what is being said, the others after it.
    Sentence {
        first: bool,
        text: String,
    },
    /// The answer is complete.
    End,
    /// Not for the user.
    Log(String),
    Nothing,
}

pub struct Counsellor {
    language: Language,
    settings: Settings,
    /// Whether an answer is being written.
    answering: bool,
}

impl Counsellor {
    pub fn new(language: Language, settings: Settings) -> Counsellor {
        Counsellor {
            language,
            settings,
            answering: false,
        }
    }

    /// The request that begins a conversation. An error says why there is none.
    pub fn start(&mut self) -> Result<Vec<u8>, &'static str> {
        self.ask("LAUNCHCONV")
    }

    /// The request for an answer to `text`. An error says why there is none.
    pub fn ask(&mut self, text: &str) -> Result<Vec<u8>, &'static str> {
        if text.trim().is_empty() {
            return Err("nothing was said");
        }
        if self.answering {
            return Err("still answering");
        }
        Ok(self.request(text))
    }

    /// The request that ends a conversation, also while an answer is being written.
    pub fn stop(&mut self) -> Vec<u8> {
        self.request("STOPCONV")
    }

    /// A line in ISO-8859-1.
    fn request(&mut self, text: &str) -> Vec<u8> {
        self.answering = true;
        let language = match self.language {
            Language::En => "EN",
            Language::Fr => "FR",
        };
        let Settings {
            condition,
            user_type,
            theme,
            system_prompt,
        } = &self.settings;
        let parts = [
            "Online",
            language,
            condition,
            user_type,
            theme,
            text,
            system_prompt,
        ];
        let line = parts.join(SEPARATOR).replace("\r\n", " ");
        let line = line.chars().map(|c| match c {
            '\r' | '\n' => b' ',
            c => u8::try_from(c).unwrap_or(b'?'),
        });
        line.chain(*b"\n").collect()
    }

    /// Reads a line of the script's output.
    pub fn read(&mut self, line: &str) -> Answer {
        if line.trim() == "STOP" {
            self.answering = false;
            return Answer::End;
        }
        if DIAGNOSTICS.iter().any(|start| line.starts_with(start)) {
            return Answer::Log(line.into());
        }
        const FIRST: &str = "START:";
        let text = line.replace(FIRST, "");
        // Java's length, which leaves out a single letter.
        if text.encode_utf16().count() < 2 || text.trim().is_empty() {
            return Answer::Nothing;
        }
        let first = line.contains(FIRST);
        Answer::Sentence { first, text }
    }

    /// The script has ended: no answer is being written any more. Whether there was one.
    pub fn ended(&mut self) -> bool {
        std::mem::take(&mut self.answering)
    }
}
