//! The BAP frames of a request against those of Greta's own `AnimationKeyframePerformer` (`tests/fixtures/body/*.bap`):
//! the same numbers and channels, and every value within 1 (10⁻⁵ rad): Java cuts the decimals off, so that the last bit
//! of a `sin` can count for 1.

mod common;

use common::body::{Request, session};
use common::{camille, fml, tts};
use greta_bus::frames::ParamFrame;
use greta_core::body::frames::frames;
use greta_core::body::pose::Converter;
use greta_core::draw::RandomDraw;
use greta_core::fml::parse;
use greta_core::planner::plan;
use greta_core::realizer::{Keyframe, Part, Realizer};
use greta_core::spine::{Angle, Direction, HeadPose};

/// The joint and the axis of a BAP.
fn channel_name(channel: usize) -> String {
    use greta_core::body::joints::{JOINTS, channels, name};
    (0..JOINTS)
        .find_map(|joint| {
            let axis = channels(joint).iter().position(|c| *c == channel)?;
            Some(format!("{} {}", name(joint), ["x", "y", "z"][axis]))
        })
        .unwrap_or_else(|| format!("channel {channel}"))
}

fn channels(frame: &ParamFrame) -> Vec<usize> {
    (1..=frame.values.len())
        .filter(|channel| frame.value(*channel).is_some())
        .collect()
}

/// How many values were compared, and how many of them are 1 off.
fn assert_same(at: &str, rust: &[ParamFrame], request: &Request) -> (usize, usize) {
    assert_eq!(rust.len(), request.frame_count, "{at}: how many frames");
    let (mut compared, mut off) = (0, 0);
    for (rust, java) in rust.iter().step_by(request.every).zip(&request.frames) {
        let at = format!("{at}, frame {}", java.number);
        assert_eq!(rust.number, java.number, "{at}");
        assert_eq!(rust.values.len(), java.values.len(), "{at}");
        assert_eq!(channels(rust), channels(java), "{at}: which channels");
        for channel in channels(java) {
            let (ours, theirs) = (rust.value(channel).unwrap(), java.value(channel).unwrap());
            assert!(
                (ours - theirs).abs() <= 1,
                "{at}, {}: {ours}, Java {theirs}",
                channel_name(channel)
            );
            compared += 1;
            off += usize::from(ours != theirs);
        }
    }
    (compared, off)
}

/// Plays the session through one realizer; how many values were compared. Where they were recorded, on macOS, all of
/// them are equal; elsewhere a few may be 1 off, but not so many as if they were rounded otherwise.
fn compare(name: &str) -> usize {
    let character = camille();
    let converter = Converter::new(character.body).unwrap();
    let mut realizer = Realizer::new(0.0, character.libraries);
    let (mut compared, mut off) = (0, 0);
    for request in session(name) {
        let at = format!("{name} {}", request.name);
        let realized = realizer
            .realize(&request.signals, 0.0, request.clock)
            .unwrap_or_else(|e| panic!("{at}: {e}"));
        let ours = frames(&converter, &realized.keyframes, realized.absolute_start);
        let (values, ones) = assert_same(&at, &ours, &request);
        compared += values;
        off += ones;
    }
    assert!(
        off * 100 <= compared,
        "{name}: {off} of {compared} are 1 off"
    );
    compared
}

#[test]
fn recorded_frames_match_java() {
    assert_eq!(
        ["pass1", "pass2", "pass3"].map(compare),
        [56611, 55621, 58477]
    );
}

/// 20 ms into a frame, the sum of the 40 ms steps rounds up or down: Java loses frames, and so does the port (a known
/// bug of Java's).
#[test]
fn half_frame_starts_lose_the_same_frames() {
    assert_eq!(compare("half"), 55481);
    let count = |name: &str| -> usize { session(name).iter().map(|r| r.frame_count).sum() };
    assert_eq!((count("pass2"), count("half")), (1880, 1870));
}

/// Every gesture, head and torso of the lexicon, through the five ease functions.
#[test]
fn frames_of_the_lexicon_match_java() {
    assert_eq!(compare("sweep"), 184705);
}

#[test]
fn frames_of_squeezed_gestures_match_java() {
    assert_eq!(compare("squeezed"), 17522);
}

#[test]
fn frames_of_unusual_gazes_match_java() {
    assert_eq!(compare("gazes"), 27528);
}

#[test]
fn frames_of_overlapping_heads_and_turned_torsos_match_java() {
    assert_eq!(compare("spines"), 2706);
    assert_eq!(compare("unknown-head"), 7175);
}

#[test]
fn frames_of_chained_gestures_match_java() {
    assert_eq!(compare("chained"), 120776);
}

/// The spline of the first gesture moves the rest pose of the second one too: in Java they are one object.
#[test]
fn two_gestures_share_the_rest_pose() {
    assert_eq!(compare("two-gestures"), 13733);
}

/// 10: a laugh has keyframes but no pose, so its frames set nothing, as in its golden.
#[test]
fn laugh_gives_two_empty_frames() {
    let character = camille();
    let signals = plan(
        parse(&fml("10-rire")).unwrap(),
        &character,
        common::VOICE,
        &mut tts(),
        &mut RandomDraw::new(1),
    )
    .unwrap();
    let converter = Converter::new(character.body).unwrap();
    let mut realizer = Realizer::new(0.0, character.libraries);
    let realized = realizer.realize(&signals, 0.0, 2.013).unwrap();
    let frames = frames(&converter, &realized.keyframes, realized.absolute_start);
    let numbers: Vec<i32> = frames.iter().map(|f| f.number).collect();
    assert_eq!(numbers, [50, 51]);
    assert!(frames.iter().all(|f| channels(f).is_empty()));
}

/// A head turned left by `share` of what it can, `offset` seconds after the start.
fn head(offset: f64, share: f64) -> Keyframe {
    let still = Angle {
        value: 0.0,
        direction: None,
    };
    Keyframe {
        class: "HeadKeyframe",
        modality: "head",
        signal: "h".to_string(),
        offset,
        duration: None,
        part: Part::Head(HeadPose {
            sagittal: still,
            vertical: Angle {
                value: share,
                direction: Some(Direction::Leftward),
            },
            lateral: still,
            pwr: 0.0,
        }),
    }
}

/// The torsion of `vc1` in each frame of these heads, from second 0.
fn torsions(heads: &[Keyframe]) -> Vec<Option<i32>> {
    let converter = Converter::new(camille().body).unwrap();
    let frames = frames(&converter, heads, 0.0);
    frames.iter().map(|frame| frame.value(52)).collect()
}

/// `AnimationKeyframePerformer.java`: of two poses less than 0.01 s apart, the second one is left out.
#[test]
fn a_pose_right_after_another_is_left_out() {
    let alone = torsions(&[head(0.0, 0.0), head(0.1, 0.5), head(0.2, 0.0)]);
    let near = [
        head(0.0, 0.0),
        head(0.1, 0.5),
        head(0.109, 1.0),
        head(0.2, 0.0),
    ];
    assert_eq!(torsions(&near), alone);
    let apart = [
        head(0.0, 0.0),
        head(0.1, 0.5),
        head(0.111, 1.0),
        head(0.2, 0.0),
    ];
    assert_ne!(torsions(&apart), alone);
}

/// Java's conditions leave out the very time of a pose: nothing moves the head in that frame.
#[test]
fn a_frame_at_the_time_of_a_pose_sets_nothing() {
    let half = torsions(&[head(0.0, 1.0), head(0.04, 1.0), head(0.1, 1.0)]);
    let set: Vec<bool> = half.iter().map(Option::is_some).collect();
    assert_eq!(set, [false, false, true, true]);
}

#[test]
fn one_keyframe_gives_no_frame() {
    let character = camille();
    let request = &session("pass1")[0];
    let mut realizer = Realizer::new(0.0, character.libraries);
    let realized = realizer.realize(&request.signals, 0.0, 1.0).unwrap();
    let converter = Converter::new(character.body).unwrap();
    assert!(frames(&converter, &realized.keyframes[..1], 1.0).is_empty());
    assert!(frames(&converter, &[], 1.0).is_empty());
}
