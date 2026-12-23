//! What the topics mean for a window: frames become poses, and sounds go on. No sockets here.

use std::path::Path;

use bytes::Bytes;
use greta_bus::frames::ParamFrame;
use greta_bus::messages::{Audio, BusMessage, FeedbackKind};

use crate::figure::Figure;
use crate::wire::{Half, Message};

/// Seconds between two frames.
const FRAME: f64 = 0.04;

/// Before the first frame: a pose to show, but not at any time.
const NO_FRAME: i32 = -1;

pub struct Bridge {
    figure: Figure,
    hello: Message,
    /// The body's frame and the face's.
    now: [ParamFrame; 2],
    sounds: Vec<Sound>,
}

/// One that is not over yet.
struct Sound {
    request: String,
    /// On Greta's clock, in seconds.
    end: f64,
    message: Message,
}

impl Bridge {
    pub fn new(character: &str, figure: Figure, glb: &Path) -> Bridge {
        let bones = figure.bones().iter();
        let hello = Message::Hello {
            character: character.into(),
            glb: for_godot(glb),
            bones: bones.map(|bone| bone.name.clone()).collect(),
        };
        Bridge {
            figure,
            hello,
            now: [no_frame(), no_frame()],
            sounds: Vec::new(),
        }
    }

    /// For a window that has just connected: who she is, how she stands, and the sounds that are not over.
    pub fn greeting(&self) -> Vec<Message> {
        let mut greeting = vec![
            self.hello.clone(),
            self.pose(Half::Body),
            self.pose(Half::Face),
        ];
        let sounds = self.sounds.iter().map(|sound| sound.message.clone());
        greeting.extend(sounds);
        greeting
    }

    /// For all windows.
    pub fn handle(&mut self, message: BusMessage) -> Vec<Message> {
        match message {
            BusMessage::Bap { frames, .. } => self.frames(Half::Body, frames),
            BusMessage::Fap { frames, .. } => self.frames(Half::Face, frames),
            BusMessage::Audio(audio) => self.sound(audio),
            BusMessage::Feedback(told) => match told.kind {
                FeedbackKind::Stopped => {
                    self.forget(&told.request_id);
                    vec![Message::Stop {
                        request: told.request_id,
                    }]
                }
                FeedbackKind::End => {
                    self.forget(&told.request_id);
                    Vec::new()
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The core is gone. She stands still, and a window that comes now hears nothing any more.
    pub fn alone(&mut self) {
        self.sounds.clear();
    }

    /// The core is there again, and its clock is back at 0: for all windows.
    pub fn restart(&mut self) -> Vec<Message> {
        self.sounds.clear();
        self.now = [no_frame(), no_frame()];
        self.greeting()
    }

    fn frames(&mut self, half: Half, frames: Vec<ParamFrame>) -> Vec<Message> {
        let mut poses = Vec::new();
        for frame in frames {
            if self.take(half, frame) {
                poses.push(self.pose(half));
            }
        }
        let newest = self.now.iter().map(|now| now.number).max();
        let time = f64::from(newest.unwrap_or(NO_FRAME)) * FRAME;
        self.sounds.retain(|sound| time <= sound.end);
        poses
    }

    /// A channel that the frame does not set keeps its value. Java's `MPEG4Animatable` leaves out an older frame too.
    fn take(&mut self, half: Half, frame: ParamFrame) -> bool {
        let now = &mut self.now[half as usize];
        if frame.number < now.number {
            return false;
        }
        now.number = frame.number;
        let channels = now.values.len().max(frame.values.len());
        now.values.resize(channels, None);
        for (now, new) in now.values.iter_mut().zip(frame.values) {
            *now = new.or(*now);
        }
        true
    }

    fn pose(&self, half: Half) -> Message {
        let ParamFrame { number, values } = &self.now[half as usize];
        Message::Pose {
            half,
            frame: *number,
            bones: match half {
                Half::Body => self.figure.body(values),
                Half::Face => self.figure.face(values),
            },
        }
    }

    fn sound(&mut self, audio: Audio) -> Vec<Message> {
        let end = audio.start_s + audio.duration_s();
        let Some(message) = for_window(audio) else {
            return Vec::new();
        };
        if let Message::Sound { request, .. } = &message {
            self.sounds.push(Sound {
                request: request.clone(),
                end,
                message: message.clone(),
            });
        }
        vec![message]
    }

    fn forget(&mut self, request: &str) {
        self.sounds.retain(|sound| sound.request != request);
    }
}

fn no_frame() -> ParamFrame {
    ParamFrame {
        number: NO_FRAME,
        values: Vec::new(),
    }
}

/// Only what Godot plays, signed 16 bits in one or two channels: the rest is left out, and the user is told.
fn for_window(audio: Audio) -> Option<Message> {
    let format = &audio.format;
    let rate = format.sample_rate as u32;
    let known = format.encoding == "PCM_SIGNED"
        && format.sample_size_bits == 16
        && matches!(format.channels, 1 | 2)
        && rate > 0
        && f64::from(rate) == format.sample_rate;
    if !known {
        let request = &audio.request_id;
        eprintln!(
            "greta-avatar: no sound for {request}: {format:?} is not signed 16 bit PCM in one or two channels"
        );
        return None;
    }
    let channels = format.channels;
    let mut pcm = audio.pcm;
    if format.big_endian {
        for sample in pcm.as_chunks_mut::<2>().0 {
            sample.reverse();
        }
    }
    Some(Message::Sound {
        request: audio.request_id,
        start: audio.start_s,
        rate,
        channels,
        pcm: Bytes::from(pcm),
    })
}

/// Godot has `/` between folders on Windows too, and does not know `\\?\`, which stands before some paths there.
fn for_godot(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) {
        let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
        path.replace('\\', "/")
    } else {
        path.into()
    }
}
