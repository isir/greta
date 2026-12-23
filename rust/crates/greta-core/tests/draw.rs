//! The draws of the planner: Java's formulas (`MultimodalSignalSelector.java:157`, `:253`, `SignalItem.java:160-183`)
//! on a uniform number, the seeded source, and the replay used by the fixture tests.

use greta_core::draw::{Draw, RandomDraw, ReplayDraw, keeps, picks, shape_at};
use greta_core::lexicon::{BehaviorSet, Shape, SignalItem};

fn shape(name: &str, min: f64) -> Shape {
    Shape::new(name, min, f64::INFINITY)
}

/// The head item of `boundary-LL`: main 0.4 after the alternatives .2 .2 .1 .1, total 1.
fn head() -> SignalItem {
    let mut item = SignalItem::new("1", "head", shape("DOWN_LEFT", 0.0));
    for (name, p) in [
        ("DOWN_RIGHT", 0.2),
        ("DOWN_ASIDE_LEFT", 0.2),
        ("DOWN_ASIDE_RIGHT", 0.1),
        ("NEUTRAL", 0.1),
    ] {
        item.add_alternative(shape(name, 0.0), p);
    }
    item
}

#[test]
fn random_draw_follows_java_formulas() {
    // Keep: `Math.random() <= oac`.
    assert!(keeps(0.7, 0.7));
    assert!(!keeps(0.700_000_1, 0.7));
    assert!(keeps(0.999_999, 1.0));
    // Combination: `(int)(Math.random() * counter)`.
    assert_eq!(
        [
            picks(0.0, 2),
            picks(0.499_9, 2),
            picks(0.5, 2),
            picks(0.999_9, 2)
        ],
        [0, 0, 1, 1]
    );
    assert_eq!(picks(0.999_999, 3), 2);
    // Shape: `Math.random() * totalProb` against the cumulative probabilities, main shape first.
    let item = head();
    let main = item.shapes[0].probability;
    assert_eq!(shape_at(0.0, &item, 1.0), Some(0));
    assert_eq!(shape_at(main - 1e-9, &item, 1.0), Some(0));
    assert_eq!(shape_at(main + 1e-9, &item, 1.0), Some(1));
    assert_eq!(shape_at(main + 0.2 + 1e-9, &item, 1.0), Some(2));
    assert_eq!(shape_at(main + 0.4 + 1e-9, &item, 1.0), Some(3));
    assert_eq!(shape_at(0.999_999, &item, 1.0), Some(4));
}

/// A shape longer than the largest free hole is skipped; the main shape is the fallback, if it fits.
#[test]
fn shapes_too_long_for_the_hole_are_skipped() {
    let mut item = SignalItem::new("2", "gesture", shape("long", 0.5));
    item.add_alternative(shape("short", 0.0), 0.3);
    assert_eq!(item.min_duration, 0.0);
    assert_eq!(
        shape_at(0.1, &item, 0.3),
        Some(1),
        "main drawn but too long: the next one that fits"
    );
    let mut only_long = SignalItem::new("3", "gesture", shape("long", 0.5));
    only_long.add_alternative(shape("longer", 0.6), 0.3);
    assert_eq!(shape_at(0.1, &only_long, 0.3), None);
    assert_eq!(shape_at(0.1, &only_long, 0.5), Some(0));
}

/// SplitMix64 (Vigna), values computed independently in Python; uniform = top 53 bits.
#[test]
fn split_mix_64_matches_its_reference() {
    let mut draw = RandomDraw::new(1_234_567);
    assert_eq!(draw.next_u64(), 6_457_827_717_110_365_317);
    assert_eq!(draw.next_u64(), 3_203_168_211_198_807_973);
    assert_eq!(draw.next_uniform(), 0.532_207_304_062_419_2);
    let mut zero = RandomDraw::new(0);
    assert_eq!(zero.next_u64(), 16_294_208_416_658_607_535);
}

#[test]
fn same_seed_same_draws() {
    let item = head();
    let draws = |seed| {
        let mut draw = RandomDraw::new(seed);
        (0..50)
            .map(|_| draw.shape("s1b_0", &item, 1.0))
            .collect::<Vec<_>>()
    };
    assert_eq!(draws(7), draws(7));
    assert!(
        draws(7).contains(&Some(0)) && draws(7).contains(&Some(1)),
        "{:?}",
        draws(7)
    );
}

fn boundary() -> BehaviorSet {
    let mut face = SignalItem::new("2", "face", shape("faceexp=frown", 0.0));
    face.add_alternative(shape("faceexp=neutral", 0.0), 0.3);
    BehaviorSet::new("boundary-LL", vec![head(), face])
}

/// Told the shapes Java chose, by signal id (`<intention>_<position>`), the replay picks the combination whose items
/// carry those shapes at those positions, and the told shape.
#[test]
fn replay_draw_picks_the_recorded_choices() {
    let set = boundary();
    assert_eq!(set.combinations, [vec![0], vec![1], vec![0, 1]]);
    let mut replay = ReplayDraw::new(&[("s1b_0", "faceexp=frown"), ("d1_1", "DOWN_RIGHT")]);
    let ties: Vec<&[usize]> = vec![&[0], &[1]];
    assert_eq!(replay.combination("s1b", &ties, &set), 1);
    assert_eq!(replay.shape("s1b_0", &set.signals[1], 1.0), Some(0));
    assert_eq!(replay.shape("d1_1", &set.signals[0], 1.0), Some(1));
}

/// An item Java cannot drop (probability 1) is kept; one it can drop is kept only in the recorded combination, so that
/// a combination Java's draws removed (07, third pass: gesture OAC 0.7) is removed again.
#[test]
fn replay_draw_keeps_droppable_items_only_in_the_recorded_combination() {
    let set = boundary();
    let mut replay = ReplayDraw::new(&[("s1b_0", "faceexp=frown")]);
    assert!(replay.keep("s1b", &[0], &set, 1.0));
    assert!(replay.keep("s1b", &[1], &set, 0.3));
    assert!(!replay.keep("s1b", &[0], &set, 0.3));
    assert!(
        !replay.keep("s1b", &[0, 1], &set, 0.3),
        "the face is at position 1 here, not 0"
    );
}

/// The BML of the loopback config loses the gaze's shape: an item with one shape needs no telling.
#[test]
fn replay_draw_takes_the_only_shape_when_not_told() {
    let item = SignalItem::new("3", "gaze", shape("gaze=look_down", 0.0));
    assert_eq!(ReplayDraw::new(&[]).shape("e1_2", &item, 1.0), Some(0));
}

/// One option is no choice: an intention whose recorded signals all lost their shape (15's gaze) needs no telling.
#[test]
fn replay_draw_takes_the_only_combination_when_not_told() {
    let set = boundary();
    let only: Vec<&[usize]> = vec![&[1]];
    assert_eq!(ReplayDraw::new(&[]).combination("p1", &only, &set), 0);
}

#[test]
#[should_panic(expected = "no recorded signal for intention p1")]
fn replay_draw_panics_on_a_choice_it_was_not_told() {
    let set = boundary();
    let ties: Vec<&[usize]> = vec![&[0], &[1]];
    ReplayDraw::new(&[("s1b_0", "DOWN_LEFT")]).combination("p1", &ties, &set);
}

/// `GRETA_CORE_SEED` (decimal) when set and not empty, else the clock.
#[test]
fn seed_comes_from_greta_core_seed_or_the_clock() {
    use greta_core::draw::seed_from;
    use std::ffi::OsStr;
    assert_eq!(seed_from(Some(OsStr::new("42")), || 7), Ok(42));
    assert_eq!(seed_from(Some(OsStr::new(" 42 ")), || 7), Ok(42));
    assert_eq!(seed_from(None, || 7), Ok(7));
    assert_eq!(seed_from(Some(OsStr::new("")), || 7), Ok(7));
    assert!(seed_from(Some(OsStr::new("abc")), || 7).is_err());
}
