//! The timeline of action units against `AUAPFrameInterpolator` (`tests/fixtures/face/`).

mod common;

use common::body::read;
use common::camille;
use common::face::{Units, action_units, comma_separated, listed, session};
use common::number;
use greta_bus::frames::ParamFrame;
use greta_core::face::timeline::Timeline;
use greta_core::face::units::{ActionUnits, Side};

/// 40 random scripts: requests blended at any moment into a timeline read 4 frames ahead of the clock.
#[test]
fn timeline_matches_java() {
    let mut timeline = Timeline::default();
    let (mut blends, mut reads, mut nothing) = (0, 0, 0);
    let mut script = String::new();
    for line in read("face/timeline.tsv").lines() {
        let words: Vec<&str> = line.split(' ').collect();
        match words[0] {
            "script" => {
                script = line.to_string();
                timeline = Timeline::default();
            }
            "blend" => {
                let keys = words[2..].iter().map(|key| {
                    let (frame, units) = key.split_once(':').unwrap();
                    (
                        frame.parse().unwrap(),
                        action_units(&comma_separated(units)),
                    )
                });
                let request = Some(words[1]).filter(|request| *request != "-");
                timeline.blend(keys.collect(), request);
                blends += 1;
            }
            "read" => {
                let frame = words[1].parse().unwrap();
                let rust = timeline.read(frame, number(words[2]));
                let java = (words[3] != "none").then(|| {
                    let request = Some(words[3]).filter(|request| *request != "-");
                    let units = words
                        .get(4)
                        .map_or(Vec::new(), |units| comma_separated(units));
                    (request.map(str::to_string), units)
                });
                let rust = rust.map(|(request, units)| (request, listed(&units)));
                assert_eq!(rust, java, "{script}: {line}");
                reads += 1;
                nothing += usize::from(java.is_none());
            }
            _ => panic!("{line}"),
        }
    }
    assert_eq!((blends, reads, nothing), (292, 2800, 1534));
}

fn left(unit: usize, value: i32) -> ActionUnits {
    let units: Units = vec![(unit, 'l', value)];
    action_units(&units)
}

/// Clearing takes the mark away, not the value (`AnimationParameter.setMask`): a later key between the two is mixed
/// with the 500 that is still there.
#[test]
fn a_cleared_unit_keeps_its_value() {
    let blended = || {
        let mut timeline = Timeline::default();
        timeline.blend(vec![(0, left(1, 500)), (10, ActionUnits::default())], None);
        let mut read = |frame| timeline.read(frame, 0.0).unwrap().1.get(1, Side::Left);
        assert_eq!([read(0), read(1), read(2)], [Some(500), Some(500), None]);
        timeline
    };
    let mut lower = blended();
    lower.blend(vec![(5, left(1, 100))], None);
    assert_eq!(lower.read(5, 0.0).unwrap().1.get(1, Side::Left), None);
    let mut higher = blended();
    higher.blend(vec![(5, left(1, 600))], None);
    assert_eq!(higher.read(3, 0.0).unwrap().1.get(1, Side::Left), Some(560));
}

/// `cleanEmptyKeys`, which the face generator uses on the eyes' keys.
#[test]
fn empty_keys_are_dropped_on_request() {
    let mut timeline = Timeline::default();
    timeline.blend(vec![(3, ActionUnits::default()), (1, left(1, 0))], None);
    let frames = |timeline: &Timeline| timeline.keys().map(|(frame, _)| frame).collect::<Vec<_>>();
    assert_eq!(frames(&timeline), [1, 3]);
    timeline.drop_empty();
    assert_eq!(frames(&timeline), [1], "a unit at 0 is set");
    timeline.blend(Vec::new(), None);
    assert_eq!(frames(&timeline), [1]);
}

/// The keyframes of each request, alone on the timeline, give the frames that Java's AU performer sent.
#[test]
fn face_frames_match_java() {
    let units = camille().units;
    let mut compared = 0;
    for name in ["pass1", "pass2", "pass3", "whole", "names", "faces"] {
        for request in session(name) {
            let mut timeline = Timeline::default();
            let keys = request.keys.iter().map(|(offset, units)| {
                let frame = ((offset + request.start) * 25.0) as i32;
                (frame, action_units(units))
            });
            timeline.blend(keys.collect(), Some(&request.name));
            let first = (request.start * 25.0) as i32;
            let mut frames = Vec::new();
            for number in first.. {
                let Some((_, read)) = timeline.read(number, request.clock) else {
                    break;
                };
                let values = units.faps(&read)[1..].to_vec();
                frames.push(ParamFrame { number, values });
            }
            for (rust, java) in frames.iter().zip(&request.face) {
                assert_eq!(rust, java, "{name} {}", request.name);
            }
            assert_eq!(frames.len(), request.face.len(), "{name} {}", request.name);
            compared += frames.len();
        }
    }
    assert!(compared > 5000, "{compared}");
}
