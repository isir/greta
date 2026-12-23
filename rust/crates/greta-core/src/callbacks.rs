//! When clients are told that a request starts and ends (`CallbackSender`). Times are seconds on the core's clock.

use greta_bus::messages::{Feedback, FeedbackKind};

#[derive(Debug, Clone)]
struct Timing {
    request: String,
    start: f64,
    end: f64,
}

/// The requests whose `start` or `end` is still to come.
#[derive(Debug, Clone, Default)]
pub struct Callbacks {
    pending: Vec<Timing>,
    started: Vec<Timing>,
}

impl Callbacks {
    /// Registers a request realized from `start` to `end` (`addAnimation`), and tells what to send at once when the
    /// clock is already past its start: `start`, or `dead` when it is past its end too, except for a request of zero
    /// length (a laugh), which starts.
    pub fn register(&mut self, request: &str, start: f64, end: f64, now: f64) -> Option<Feedback> {
        let timing = Timing {
            request: request.to_string(),
            start,
            end,
        };
        if now <= start {
            self.pending.push(timing);
            return None;
        }
        if now > end && end > start {
            return feedback(request, FeedbackKind::Dead, now);
        }
        self.started.push(timing);
        feedback(request, FeedbackKind::Start, now)
    }

    /// What to send at `now`, one pass of Java's callback thread: `start` of each request whose start is past, then
    /// `end` of each started one whose end is past, so both for a request of zero length.
    pub fn poll(&mut self, now: f64) -> Vec<Feedback> {
        let mut due = Vec::new();
        for timing in self.pending.extract_if(.., |t| now > t.start) {
            due.extend(feedback(&timing.request, FeedbackKind::Start, now));
            self.started.push(timing);
        }
        for timing in self.started.extract_if(.., |t| now > t.end) {
            due.extend(feedback(&timing.request, FeedbackKind::End, now));
        }
        due
    }

    /// Ends every request, for a `replace` (`stopAllAnims`): `dead` for those that wait for their start, then `stopped`
    /// for those that have started.
    pub fn stop_all(&mut self, now: f64) -> Vec<Feedback> {
        let dead = self.pending.drain(..).map(|t| (t, FeedbackKind::Dead));
        let stopped = self.started.drain(..).map(|t| (t, FeedbackKind::Stopped));
        dead.chain(stopped)
            .filter_map(|(timing, kind)| feedback(&timing.request, kind, now))
            .collect()
    }

    /// What to tell of a request that cannot be played: `dead`, where Java says nothing.
    pub fn refuse(&self, request: &str, now: f64) -> Option<Feedback> {
        feedback(request, FeedbackKind::Dead, now)
    }

    /// The time after which [`Callbacks::poll`] has something to do.
    pub fn next_due(&self) -> Option<f64> {
        let starts = self.pending.iter().map(|t| t.start);
        let ends = self.started.iter().map(|t| t.end);
        starts.chain(ends).min_by(f64::total_cmp)
    }
}

/// The feedback of `request`, unless its id is one Java never reports.
fn feedback(request: &str, kind: FeedbackKind, now: f64) -> Option<Feedback> {
    let silent = ["backchannel", "rest", "idle", "midSentence"]
        .iter()
        .any(|word| request.contains(word));
    (!silent).then(|| Feedback {
        request_id: request.to_string(),
        kind,
        // `(long)(callback.time() * 1000)` (`BMLCallbacksSender.java:49`).
        time_ms: (now * 1000.0) as i64,
    })
}
