//! When each request's `start`, `end` and `dead` are sent.

use greta_bus::messages::{Feedback, FeedbackKind};
use greta_core::callbacks::Callbacks;

fn feedback(id: &str, kind: FeedbackKind, time_ms: i64) -> Feedback {
    Feedback {
        request_id: id.into(),
        kind,
        time_ms,
    }
}

#[test]
fn start_and_end_come_once_the_clock_is_past_them() {
    let mut callbacks = Callbacks::default();
    assert_eq!(callbacks.register("r1", 1.0, 3.5, 1.0), None);
    assert_eq!(callbacks.next_due(), Some(1.0));
    assert_eq!(callbacks.poll(1.0), []);
    assert_eq!(
        callbacks.poll(1.001),
        [feedback("r1", FeedbackKind::Start, 1000)]
    );
    assert_eq!(callbacks.next_due(), Some(3.5));
    assert_eq!(callbacks.poll(3.5), []);
    assert_eq!(
        callbacks.poll(3.502),
        [feedback("r1", FeedbackKind::End, 3502)]
    );
    assert_eq!(callbacks.next_due(), None);
    assert_eq!(callbacks.poll(9.0), []);
}

#[test]
fn a_request_registered_after_its_start_starts_at_once() {
    let mut callbacks = Callbacks::default();
    assert_eq!(
        callbacks.register("r1", 1.0, 2.0, 1.25),
        Some(feedback("r1", FeedbackKind::Start, 1250))
    );
    assert_eq!(
        callbacks.poll(2.25),
        [feedback("r1", FeedbackKind::End, 2250)]
    );
}

#[test]
fn a_request_registered_after_its_end_is_dead() {
    let mut callbacks = Callbacks::default();
    assert_eq!(
        callbacks.register("r1", 1.0, 2.0, 2.5),
        Some(feedback("r1", FeedbackKind::Dead, 2500))
    );
    assert_eq!(callbacks.next_due(), None);
}

/// A laugh starts and ends at the same time: `start` then `end`, whether the clock moved before it is registered
/// (fix of 2026-12-20) or not.
#[test]
fn a_zero_length_request_starts_and_ends_and_is_never_dead() {
    let mut late = Callbacks::default();
    assert_eq!(
        late.register("laugh", 1.0, 1.0, 1.5),
        Some(feedback("laugh", FeedbackKind::Start, 1500))
    );
    assert_eq!(late.poll(1.5), [feedback("laugh", FeedbackKind::End, 1500)]);

    let mut in_time = Callbacks::default();
    assert_eq!(in_time.register("laugh", 1.0, 1.0, 1.0), None);
    assert_eq!(
        in_time.poll(1.5),
        [
            feedback("laugh", FeedbackKind::Start, 1500),
            feedback("laugh", FeedbackKind::End, 1500)
        ]
    );
}

#[test]
fn overlapping_requests_each_get_their_own_feedback() {
    let mut callbacks = Callbacks::default();
    callbacks.register("r1", 0.0, 3.0, 0.0);
    callbacks.register("r2", 1.0, 2.0, 1.0);
    assert_eq!(callbacks.next_due(), Some(0.0));
    assert_eq!(
        callbacks.poll(1.5),
        [
            feedback("r1", FeedbackKind::Start, 1500),
            feedback("r2", FeedbackKind::Start, 1500)
        ]
    );
    assert_eq!(callbacks.next_due(), Some(2.0));
    assert_eq!(
        callbacks.poll(2.5),
        [feedback("r2", FeedbackKind::End, 2500)]
    );
    assert_eq!(
        callbacks.poll(3.5),
        [feedback("r1", FeedbackKind::End, 3500)]
    );
}

/// `CallbackSender` sends nothing for an id containing one of these, wherever it is, case included.
#[test]
fn some_ids_get_no_feedback() {
    for id in ["backchannel1", "rest", "forest", "idle-2", "midSentence"] {
        let mut callbacks = Callbacks::default();
        assert_eq!(callbacks.register(id, 1.0, 2.0, 1.5), None, "{id}");
        assert_eq!(callbacks.poll(2.5), [], "{id}");
        assert_eq!(callbacks.register(id, 1.0, 2.0, 2.5), None, "{id}: dead");
        assert_eq!(callbacks.next_due(), None, "{id}");
    }
    let mut callbacks = Callbacks::default();
    callbacks.register("Rest", 1.0, 2.0, 1.0);
    assert_eq!(callbacks.poll(2.5).len(), 2);
}

/// `CallbackSender.stopAllAnims` (`:189-197`): what waits for its start is told first.
#[test]
fn stopping_all_tells_the_waiting_first() {
    let mut callbacks = Callbacks::default();
    callbacks.register("r1", 0.0, 9.0, 0.5);
    callbacks.register("r2", 0.0, 3.0, 0.5);
    callbacks.register("r3", 9.0, 12.0, 0.5);
    callbacks.register("r4", 3.0, 5.0, 0.5);
    assert_eq!(
        callbacks.stop_all(1.5),
        [
            feedback("r3", FeedbackKind::Dead, 1500),
            feedback("r4", FeedbackKind::Dead, 1500),
            feedback("r1", FeedbackKind::Stopped, 1500),
            feedback("r2", FeedbackKind::Stopped, 1500)
        ]
    );
    assert_eq!(callbacks.next_due(), None);
    assert_eq!(callbacks.poll(20.0), []);
    assert_eq!(callbacks.stop_all(20.0), []);
}

#[test]
fn silent_ids_stop_silently() {
    let mut callbacks = Callbacks::default();
    callbacks.register("rest1", 0.0, 9.0, 0.5);
    callbacks.register("idle2", 5.0, 9.0, 0.5);
    assert_eq!(callbacks.stop_all(1.5), []);
    assert_eq!(callbacks.next_due(), None);
}

/// A request that cannot be played, which Java leaves without an answer.
#[test]
fn a_refused_request_is_dead() {
    let callbacks = Callbacks::default();
    let answer = callbacks.refuse("r1", 1.5);
    assert_eq!(answer, Some(feedback("r1", FeedbackKind::Dead, 1500)));
    assert_eq!(callbacks.refuse("backchannel-1", 1.5), None);
    assert_eq!(callbacks.next_due(), None);
}
