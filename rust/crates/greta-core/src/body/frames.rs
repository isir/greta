//! From the keyframes of a request to its BAP frames (`AnimationKeyframePerformer.performKeyframes`), all at once.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;

use greta_bus::frames::ParamFrame;

use super::joints::{JointId, channels, joint};
use super::pose::{Converter, Joints};
use crate::gesture::HandPose;
use crate::math::{Quat, Vec3};
use crate::realizer::{Keyframe, Part};

/// How many BAP a frame has, `null_bap` aside.
pub(super) const BAPS: usize = 295;
pub(crate) const FRAMES_PER_SECOND: f64 = 25.0;
const FRAME: f64 = 1.0 / FRAMES_PER_SECOND;
/// Of two keyframes of the same part closer than this, the second is left out.
const TOO_CLOSE: f64 = 0.01;
/// The BAP's unit: 10⁻⁵ rad.
pub(super) const PER_RADIAN: f64 = 100_000.0;

/// The joints of one part of the body at one time, and how to get there from the pose before.
struct KeyPose {
    time: f64,
    joints: Joints,
    ease: Ease,
}

#[derive(Debug, Clone, Copy)]
enum Ease {
    Linear,
    InOutSine,
    OutQuad,
    /// Goes a little too far.
    OutBack,
    OutBounce,
}

impl Ease {
    /// `AnimationKeyframePerformer.getFunction`.
    fn of(pwr: f64, stroke_end: bool) -> Ease {
        if stroke_end {
            Ease::OutBack
        } else if pwr < 0.1 {
            Ease::Linear
        } else if pwr < 0.3 {
            Ease::InOutSine
        } else if pwr < 0.7 {
            Ease::OutQuad
        } else if pwr < 0.95 {
            Ease::OutBack
        } else {
            Ease::OutBounce
        }
    }

    fn at(self, x: f64) -> f64 {
        match self {
            Ease::Linear => x,
            Ease::InOutSine => -0.5 * ((PI * x).cos() - 1.0),
            Ease::OutQuad => -x * (x - 2.0),
            Ease::OutBack => {
                let s = 0.20158;
                let x = x - 1.0;
                x * x * ((s + 1.0) * x + s) + 1.0
            }
            Ease::OutBounce => bounce(x),
        }
    }
}

/// `EaseOutBounce`, with bounces of 0.1.
fn bounce(x: f64) -> f64 {
    let bounced = |x: f64, floor: f64| -0.1 * (1.0 - (7.5625 * x * x + floor)) + 1.0;
    if x < 4.0 / 11.0 {
        7.5625 * x * x
    } else if x < 8.0 / 11.0 {
        bounced(x - 6.0 / 11.0, 0.75)
    } else if x < 10.0 / 11.0 {
        bounced(x - 9.0 / 11.0, 0.9375)
    } else {
        bounced(x - 21.0 / 22.0, 0.984375)
    }
}

/// The keyframes of one part that count: `pick` finds its pose in a keyframe.
fn kept<'a, P>(
    keyframes: &'a [Keyframe],
    start: f64,
    pick: impl Fn(&'a Part) -> Option<&'a P>,
) -> Vec<(f64, &'a P)> {
    let mut kept: Vec<(f64, &P)> = Vec::new();
    for keyframe in keyframes {
        let time = keyframe.offset + start;
        if let Some(pose) = pick(&keyframe.part)
            && kept
                .last()
                .is_none_or(|last| (last.0 - time).abs() >= TOO_CLOSE)
        {
            kept.push((time, pose));
        }
    }
    kept
}

/// The frames of `keyframes`, whose offsets count from `start` on Greta's clock: one every 40 ms from the first
/// keyframe to the last, whatever they move, and one more. A number comes twice when the steps round so: the last one
/// counts (a known bug of Java's).
pub fn frames(converter: &Converter, keyframes: &[Keyframe], start: f64) -> Vec<ParamFrame> {
    let [first, .., last] = keyframes else {
        return Vec::new();
    };
    let hands = |left| {
        kept(keyframes, start, move |part| match part {
            Part::Hand(hand) if hand.left == left => Some(hand),
            _ => None,
        })
    };
    let torso = kept(keyframes, start, |part| match part {
        Part::Torso(torso) => Some(torso),
        _ => None,
    });
    let head = kept(keyframes, start, |part| match part {
        Part::Head(head) => Some(head),
        _ => None,
    });
    // In this order: `vt6`, which both arms turn, is the right one's in the end.
    let parts: [Vec<KeyPose>; 4] = [
        arm(converter, &hands(true)),
        arm(converter, &hands(false)),
        torso
            .into_iter()
            .map(|(time, torso)| KeyPose {
                time,
                joints: converter.torso(torso),
                ease: Ease::of(torso.pwr, false),
            })
            .collect(),
        head.into_iter()
            .map(|(time, head)| KeyPose {
                time,
                joints: converter.head(head),
                ease: Ease::of(head.pwr, false),
            })
            .collect(),
    ];
    let end = last.offset + start + FRAME;
    let mut time = first.offset + start;
    let mut frames: Vec<ParamFrame> = Vec::new();
    while time <= end {
        let mut joints = Joints::new();
        for part in &parts {
            pose_at(part, time, &mut joints);
        }
        let frame = write(time, &joints);
        if frames.last().is_some_and(|f| f.number == frame.number) {
            frames.pop();
        }
        frames.push(frame);
        time += FRAME;
    }
    frames
}

/// Sets the joints of a part at `time`: between the last pose before it and the next one, or as the last one of all
/// leaves them; none before the first pose, or right on the next one.
fn pose_at(poses: &[KeyPose], time: f64, joints: &mut Joints) {
    let next = poses.partition_point(|pose| pose.time < time);
    let Some(from) = next.checked_sub(1).map(|i| &poses[i]) else {
        return;
    };
    let Some(to) = poses.get(next) else {
        joints.extend(from.joints.iter());
        return;
    };
    if to.time > time {
        let ratio = to.ease.at((time - from.time) / (to.time - from.time));
        let both: BTreeSet<&JointId> = from.joints.keys().chain(to.joints.keys()).collect();
        for joint in both {
            let of = |pose: &KeyPose| pose.joints.get(joint).copied().unwrap_or(Quat::IDENTITY);
            let turned = of(from).slerp(of(to), ratio, true).normalized();
            joints.insert(*joint, turned);
        }
    }
}

/// The number of the frame nearest to `time`.
pub(super) fn number_at(time: f64) -> i32 {
    (time * FRAMES_PER_SECOND + 0.5) as i32
}

/// `writeBAPFrame`.
fn write(time: f64, joints: &Joints) -> ParamFrame {
    let mut values = vec![None; BAPS];
    for (joint, rotation) in joints {
        let angles = rotation.euler_xyz();
        for (channel, radians) in channels(*joint)
            .into_iter()
            .zip([angles.x, angles.y, angles.z])
        {
            if channel > 0 {
                values[channel - 1] = Some((radians * PER_RADIAN) as i32);
            }
        }
    }
    ParamFrame {
        number: number_at(time),
        values,
    }
}

/// The poses of one arm: positions smoothed, brought to rotations, and the back turned after the hand.
fn arm(converter: &Converter, hands: &[(f64, &HandPose)]) -> Vec<KeyPose> {
    let positions = smoothed(hands);
    let mut before: Option<Vec3> = None;
    let mut poses = Vec::new();
    for ((time, hand), position) in hands.iter().zip(positions) {
        let (mut joints, target) = converter.arm(&HandPose {
            position,
            ..(*hand).clone()
        });
        if let Some(before) = before {
            follow(&mut joints, target - before);
        }
        before = Some(target);
        poses.push(KeyPose {
            time: *time,
            joints,
            ease: Ease::of(hand.pwr, hand.stroke_end),
        });
    }
    poses
}

/// `applyPropagation`: the back turns with the hand's way since its last pose.
fn follow(joints: &mut Joints, way: Vec3) {
    let scale = if way.z.abs() > 1.0 || way.x.abs() > 1.0 {
        170.0
    } else {
        1.0
    };
    let axis = |x, y| Vec3 { x, y, z: 0.0 };
    let forward = Quat::from_axis_angle(axis(1.0, 0.0), way.z * 0.1 / scale);
    let sideways = Quat::from_axis_angle(axis(0.0, 1.0), way.x * 0.1 / scale);
    let back = joint("vt6").expect("a joint");
    joints.insert(back, (forward * sideways).normalized());
}

/// `applyTCB`: with more than 4 poses, each but the first two and the last two moves towards a spline through its
/// neighbours, by its FLD. The poses that share a hand move together: the last one to be written counts.
fn smoothed(hands: &[(f64, &HandPose)]) -> Vec<Vec3> {
    let mut moved: HashMap<usize, Vec3> = HashMap::new();
    for window in hands.windows(5) {
        let [a, b, hand, c, d] = window else {
            unreachable!("windows of 5")
        };
        let spline = spline(a.1.position, b.1.position, c.1.position, d.1.position);
        let fld = hand.1.fld;
        let position = hand.1.position * (1.0 - fld) + spline * fld;
        moved.insert(hand.1.object, position);
    }
    hands
        .iter()
        .map(|(_, hand)| moved.get(&hand.object).copied().unwrap_or(hand.position))
        .collect()
}

/// `TCB.computePosition` half-way between `b` and `c`, with tension, continuity and bias 0.5.
fn spline(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> Vec3 {
    let tangent = |one: Vec3, of_one: f64, other: Vec3, of_other: f64| {
        let half = |way: Vec3, share: f64| Vec3 {
            x: share * way.x / 2.0,
            y: share * way.y / 2.0,
            z: share * way.z / 2.0,
        };
        half(one, of_one) + half(other, of_other)
    };
    let leaving = tangent(b - a, 1.125, c - b, 0.125);
    let arriving = tangent(c - b, 0.375, d - c, 0.375);
    b * 0.5 + c * 0.5 + leaving * 0.125 + arriving * -0.125
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_is_reached_according_to_its_power() {
        // Half-way there, the five ways differ.
        let half = |pwr| Ease::of(pwr, false).at(0.5);
        for (from, to, expected) in [
            (0.0, 0.099, 0.5),
            (0.1, 0.299, 0.5),
            (0.3, 0.699, 0.75),
            (0.7, 0.949, 0.9001975),
            (0.95, 1.0, 0.976_562_5),
        ] {
            for pwr in [from, to] {
                assert!((half(pwr) - expected).abs() < 1e-12, "{pwr}: {}", half(pwr));
            }
        }
        // A quarter of the way tells the first two apart; the end of a stroke goes too far whatever its power.
        assert_eq!(Ease::of(0.0, false).at(0.25), 0.25);
        assert!((Ease::of(0.1, false).at(0.25) - 0.146_446_609_406_726_2).abs() < 1e-12);
        assert_eq!(Ease::of(0.0, true).at(0.5), half(0.7));
        for pwr in [0.0, 0.1, 0.3, 0.7, 1.0] {
            assert!((Ease::of(pwr, false).at(1.0) - 1.0).abs() < 1e-12);
        }
    }
}
