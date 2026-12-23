//! What waits for a window that is slower than the core.

use std::collections::VecDeque;

use bytes::Bytes;

use crate::wire::{Half, Message};

/// How many poses of each half may wait: one second.
pub const WAITING: usize = 25;

/// One for each window.
#[derive(Default)]
pub struct Outbox {
    waiting: VecDeque<(Option<Half>, Bytes)>,
}

impl Outbox {
    /// A pose too many takes the place of the oldest of its half. A hello takes that of everything.
    pub fn put(&mut self, message: &Message) {
        let half = match message {
            Message::Pose { half, .. } => Some(*half),
            _ => None,
        };
        if let Message::Hello { .. } = message {
            self.waiting.clear();
        }
        let same = |(waiting, _): &(Option<Half>, Bytes)| half.is_some() && *waiting == half;
        if self.waiting.iter().filter(|one| same(one)).count() == WAITING {
            let oldest = self.waiting.iter().position(same);
            self.waiting
                .remove(oldest.expect("one of those just counted"));
        }
        self.waiting.push_back((half, message.encode()));
    }

    /// The next one, in the order in which they were put.
    pub fn take(&mut self) -> Option<Bytes> {
        self.waiting.pop_front().map(|(_, message)| message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(half: Half, frame: i32) -> Message {
        Message::Pose {
            half,
            frame,
            bones: vec![],
        }
    }

    fn sound(request: &str) -> Message {
        Message::Sound {
            request: request.into(),
            start: 0.0,
            rate: 16_000,
            channels: 1,
            pcm: Bytes::from_static(&[0; 64]),
        }
    }

    fn hello(character: &str) -> Message {
        Message::Hello {
            character: character.into(),
            glb: "x".into(),
            bones: vec![],
        }
    }

    fn all(mut outbox: Outbox) -> Vec<Message> {
        let taken = std::iter::from_fn(|| outbox.take());
        taken
            .map(|bytes| Message::decode(bytes[4], &bytes[5..]).unwrap())
            .collect()
    }

    #[test]
    fn poses_give_way_and_sound_does_not() {
        let mut outbox = Outbox::default();
        outbox.put(&hello("lena"));
        let mut expected = vec![hello("lena")];
        for frame in 0..1000 {
            if let 100 | 500 | 990 = frame {
                let sound = sound(&frame.to_string());
                outbox.put(&sound);
                expected.push(sound);
            }
            for half in [Half::Body, Half::Face] {
                outbox.put(&pose(half, frame));
                if frame >= 975 {
                    expected.push(pose(half, frame));
                }
            }
        }
        assert_eq!(expected.len(), 1 + 3 + 2 * WAITING);
        assert_eq!(all(outbox), expected);
    }

    #[test]
    fn a_new_hello_drops_what_waited() {
        let mut outbox = Outbox::default();
        for message in [hello("lena"), sound("one"), pose(Half::Body, 7)] {
            outbox.put(&message);
        }
        outbox.put(&hello("tom"));
        outbox.put(&pose(Half::Body, 0));
        assert_eq!(all(outbox), [hello("tom"), pose(Half::Body, 0)]);
    }
}
