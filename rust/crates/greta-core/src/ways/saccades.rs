//! Microsaccades: small movements of the eyes, so that she does not stare (`MicrosaccadeFrame.java`).

use crate::draw::{RandomDraw, picks};
use crate::face::Direction;

/// The angles of the movements, one after the other and then again.
const DEGREES: [f64; 8] = [1.0, 2.0, 3.0, 4.0, 4.0, 3.0, 2.0, 1.0];
/// The shortest pause from one to the next, and how many whole milliseconds are added at most, less one.
const PAUSE_MS: usize = 300;
const MORE_MS: usize = 200;

/// When the eyes move, and where.
#[derive(Debug)]
pub struct Saccades {
    draw: RandomDraw,
    next: f64,
    count: usize,
}

impl Saccades {
    /// The first one is due at `now`.
    pub fn new(draw: RandomDraw, now: f64) -> Saccades {
        Saccades {
            draw,
            next: now,
            count: 0,
        }
    }

    pub fn next_due(&self) -> f64 {
        self.next
    }

    /// The direction and the angle, in degrees, of the movement that is due. Those that were missed are left out.
    pub fn due(&mut self, now: f64) -> Option<(Direction, f64)> {
        if now < self.next {
            return None;
        }
        let mut drawn = |count| picks(self.draw.next_uniform(), count);
        let direction = Direction::ALL[drawn(Direction::ALL.len())];
        self.next = now + (PAUSE_MS + drawn(MORE_MS)) as f64 / 1000.0;
        let degrees = DEGREES[self.count % DEGREES.len()];
        self.count += 1;
        Some((direction, degrees))
    }
}
