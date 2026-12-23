//! The inverse kinematics of an arm (`ArmIKsolver.java`): two springs from the shoulder, which is fixed, to the elbow
//! and the wrist, which is drawn to its target until all is still or the loops run out. Only sums, products and square
//! roots decide how many loops there are, so they are Java's on every platform.

use super::data::Skeleton;
use crate::math::{Quat, Vec3};

/// The loops end when the masses accelerate by less than this in all.
const STILL: f64 = 0.001_f32 as f64;
const LOOPS: u32 = 150;
/// `MassSpringConstraint` and `PositionMassConstraint`: stiffness and damping.
const STIFFNESS: f64 = 0.3_f32 as f64;
const SPRING_DAMPING: f64 = 0.1_f32 as f64;
/// A spring this close to its length pulls no more.
const SLACK: f64 = 0.01_f32 as f64;
/// A wrist this close to its target is drawn no more.
const REACHED: f64 = 0.1_f32 as f64;
/// `Mass`: how much of the speed is lost in a loop, and how much of the acceleration counts.
const DAMPING: f64 = 0.2_f32 as f64;
const STEP: f64 = 0.25;
/// The elbow is pushed outwards by `openness` times this, during the first loops only.
const PUSH: f64 = 0.2_f32 as f64;
const PUSHED_LOOPS: u32 = 31;

/// One arm, at rest.
#[derive(Debug, Clone)]
pub struct ArmIk {
    shoulder: Vec3,
    elbow: Vec3,
    wrist: Vec3,
    /// The axes of the upper arm.
    basis: [Vec3; 3],
    /// Where the elbow is pushed.
    outwards: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solved {
    pub shoulder: Quat,
    pub elbow: Quat,
    /// How many loops it took; at 150 the arm was still moving.
    pub loops: u32,
}

/// A mass that moves (`Mass.move`, Verlet's integration).
struct Mass {
    position: Vec3,
    before: Vec3,
}

impl Mass {
    fn at(position: Vec3) -> Mass {
        Mass {
            position,
            before: position,
        }
    }

    fn accelerate(&mut self, acceleration: Vec3) {
        let speed = self.position - self.before;
        self.before = self.position;
        self.position = self.position + (speed + acceleration * STEP) * (1.0 - DAMPING);
    }
}

/// The force on a mass at `from` of a spring of that length to `to`.
fn spring(from: Vec3, to: Vec3, length: f64) -> Vec3 {
    let way = to - from;
    let stretch = way.length() - length;
    let force = if stretch.abs() < SLACK {
        0.0
    } else {
        STIFFNESS * stretch * (1.0 - SPRING_DAMPING)
    };
    way.normalized() * force
}

/// The axes of an upper arm: Y along it, X across the arm's plane, or the world's when the arm is straight.
fn basis(shoulder: Vec3, elbow: Vec3, wrist: Vec3) -> [Vec3; 3] {
    let y = (shoulder - elbow).normalized();
    let lower = (wrist - shoulder).normalized();
    let cos = y.dot(lower);
    let x = if cos > 0.99 || cos < -0.99 {
        Vec3 {
            x: 1.0,
            ..Vec3::ZERO
        }
    } else {
        y.cross(lower)
    };
    [x.normalized(), y, x.cross(y).normalized()]
}

impl ArmIk {
    pub fn new(skeleton: &Skeleton, left: bool) -> Result<ArmIk, String> {
        let bone = |name: &str| {
            let name = format!("{}_{name}", if left { "l" } else { "r" });
            skeleton
                .position(&name)
                .ok_or_else(|| format!("the skeleton has no {name}"))
        };
        let (shoulder, elbow, wrist) = (bone("shoulder")?, bone("elbow")?, bone("wrist")?);
        Ok(ArmIk {
            shoulder,
            elbow,
            wrist,
            basis: basis(shoulder, elbow, wrist),
            outwards: Vec3 {
                x: if left { 1.0 } else { -1.0 },
                ..Vec3::ZERO
            },
        })
    }

    /// Brings the wrist to `target`, the elbow away from the body by `openness`.
    pub fn solve(&self, target: Vec3, openness: f64) -> Solved {
        let shoulder = self.shoulder;
        let upper = (self.elbow - shoulder).length();
        let lower = (self.wrist - self.elbow).length();
        let mut elbow = Mass::at(self.elbow);
        let mut wrist = Mass::at(self.wrist);
        let mut loops = 0;
        let mut energy = f64::INFINITY;
        while energy > STILL && loops < LOOPS {
            let way = target - wrist.position;
            let drawn = if way.length() < REACHED {
                Vec3::ZERO
            } else {
                spring(wrist.position, target, 0.0)
            };
            let pushed = if loops < PUSHED_LOOPS {
                self.outwards * (PUSH * openness)
            } else {
                Vec3::ZERO
            };
            // Shoulder, elbow, wrist, each where the ones before have just moved. The shoulder weighs 2 and stays.
            let on_shoulder = spring(shoulder, elbow.position, upper) * 0.5;
            energy = on_shoulder.length();
            let on_elbow = pushed
                + spring(elbow.position, shoulder, upper)
                + spring(elbow.position, wrist.position, lower);
            energy += on_elbow.length();
            elbow.accelerate(on_elbow);
            let on_wrist = drawn + spring(wrist.position, elbow.position, lower);
            energy += on_wrist.length();
            wrist.accelerate(on_wrist);
            loops += 1;
        }
        let (elbow, wrist) = (elbow.position, wrist.position);
        let bend = (elbow - shoulder)
            .normalized()
            .dot((wrist - elbow).normalized())
            .clamp(-1.0, 1.0)
            .acos();
        let x = Vec3 {
            x: 1.0,
            ..Vec3::ZERO
        };
        Solved {
            shoulder: Quat::from_bases(basis(shoulder, elbow, wrist), self.basis),
            elbow: Quat::from_axis_angle(x, -bend),
            loops,
        }
    }
}
