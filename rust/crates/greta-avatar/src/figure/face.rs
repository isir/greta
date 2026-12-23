//! FAP → bones (`FapMapper`, and the distances of `AutodeskAgent`).

use greta_core::math::{Quat, Vec3};

use super::{Figure, Place, X, Y, Z};

/// The FAPs, with those of the left side; the right side has the next one.
const OPEN_JAW: usize = 3;
const STRETCH_CORNERLIP: usize = 6;
const LOWER_T_LIP: usize = 8;
const RAISE_B_LIP: usize = 10;
const THRUST_JAW: usize = 14;
const SHIFT_JAW: usize = 15;
const PUSH_B_LIP: usize = 16;
const PUSH_T_LIP: usize = 17;
const CLOSE_T_EYELID: usize = 19;
const CLOSE_B_EYELID: usize = 21;
const YAW_EYEBALL: usize = 23;
const PITCH_EYEBALL: usize = 25;
const RAISE_I_EYEBROW: usize = 31;
const RAISE_O_EYEBROW: usize = 35;
const SQUEEZE_EYEBROW: usize = 37;
const LIFT_CHEEK: usize = 41;
const STRETCH_CORNERLIP_O: usize = 53;
const LOWER_T_LIP_O: usize = 55;
const RAISE_B_LIP_O: usize = 57;
const RAISE_CORNERLIP_O: usize = 59;
const STRETCH_NOSE: usize = 61;

/// Radians for one unit of the jaw and of the inner lips; for one of the eyes.
const LIP_UNIT: f64 = 0.0008;
const EYE_UNIT: f64 = 1.0 / 100_000.0;

/// An eyeball turns by 45 degrees at most, to the side and up or down together. Java has no limit and turns it by 70 in
/// `15-regard`, where only the white is left to see (a known bug of Java's).
const EYE_LIMIT: f64 = std::f64::consts::FRAC_PI_4;

/// The value that moves a bone by the whole of a distance.
const WHOLE: f64 = 1024.0;

pub(super) struct Face {
    bones: Vec<Movable>,
    nostrils: usize,
    /// By how much the nostrils grow for one unit.
    flare: Vec3,
}

/// A bone and what a FAP does with it, in the frame of its parent.
struct Movable {
    bone: usize,
    /// FAP and the way for one unit.
    moves: Vec<(usize, Vec3)>,
    /// FAP, axis and radians for one unit; the first is turned first.
    turns: Vec<(usize, Vec3, f64)>,
    /// Radians that all its turns together may make.
    at_most: f64,
}

impl Face {
    pub(super) fn new(
        find: impl Fn(&str) -> Result<usize, String>,
        start: &[Place],
    ) -> Result<Face, String> {
        let at = |name: &str| Ok::<Vec3, String>(start[find(name)?].place);
        let (left_eye, right_eye) = (at("LeftEye")?, at("RightEye")?);
        let (left_corner, right_corner) = (at("LipCornerL")?, at("LipCornerR")?);
        let nostrils = at("Nostrils")?;
        let between_eyes = (left_eye - right_eye).length();
        let eyes_to_nose = ((left_eye + right_eye) * 0.5 - nostrils).length();
        let mouth_width = (left_corner - right_corner).length();
        let mouth_to_nose = ((left_corner + right_corner) * 0.5 - nostrils).length();

        // Up is X, forwards is -Y, and to her right is Z.
        let up = |distance: f64| X * (distance / WHOLE);
        let forwards = |distance: f64| Y * (-distance / WHOLE);
        let to_the_right = |distance: f64| Z * (distance / WHOLE);

        let mut bones = vec![Movable {
            bone: find("Jaw")?,
            moves: vec![(THRUST_JAW, forwards(mouth_to_nose))],
            turns: vec![
                (OPEN_JAW, Z * -1.0, LIP_UNIT),
                (SHIFT_JAW, X * -1.0, LIP_UNIT),
            ],
            at_most: f64::INFINITY,
        }];
        for (right, side, eye, outwards) in [(0, "L", "LeftEye", -1.0), (1, "R", "RightEye", 1.0)] {
            let mut bone = |name: &str, moves, turns| {
                let bone = find(&format!("{name}{side}"))?;
                bones.push(Movable {
                    bone,
                    moves,
                    turns,
                    at_most: f64::INFINITY,
                });
                Ok::<(), String>(())
            };
            let lids = (at(&format!("UpperLid{side}"))? - at(&format!("LowerLid{side}"))?).length();
            bone(
                "UpperLid",
                vec![(CLOSE_T_EYELID + right, up(-lids))],
                vec![],
            )?;
            bone("LowerLid", vec![(CLOSE_B_EYELID + right, up(lids))], vec![])?;
            let inwards = to_the_right(-outwards * between_eyes) + forwards(between_eyes / 2.0);
            let brow = vec![
                (RAISE_I_EYEBROW + right, up(eyes_to_nose)),
                (SQUEEZE_EYEBROW + right, inwards),
            ];
            bone("BrowInner", brow, vec![])?;
            let brow = up(eyes_to_nose) + forwards(-between_eyes / 4.0);
            bone("BrowOuter", vec![(RAISE_O_EYEBROW + right, brow)], vec![])?;
            bone(
                "Cheek",
                vec![(LIFT_CHEEK + right, up(eyes_to_nose))],
                vec![],
            )?;
            let stretch = |share: f64| {
                let way = to_the_right(outwards * mouth_width * share);
                (STRETCH_CORNERLIP_O + right, way)
            };
            let raise = (RAISE_CORNERLIP_O + right, up(mouth_to_nose));
            let turn = (STRETCH_CORNERLIP + right, X * -outwards, LIP_UNIT);
            bone("LipCorner", vec![stretch(1.0), raise], vec![turn])?;
            let moves = vec![
                (RAISE_B_LIP_O + right, up(mouth_to_nose)),
                (PUSH_B_LIP, forwards(mouth_to_nose)),
                stretch(0.25),
            ];
            bone("LipLower", moves, vec![(RAISE_B_LIP + right, Z, LIP_UNIT)])?;
            let moves = vec![
                (LOWER_T_LIP_O + right, up(-mouth_to_nose)),
                (PUSH_T_LIP, forwards(mouth_to_nose)),
                stretch(0.25),
            ];
            let turn = (LOWER_T_LIP + right, Z * -1.0, LIP_UNIT);
            bone("LipUpper", moves, vec![turn])?;
            bones.push(Movable {
                bone: find(eye)?,
                moves: vec![],
                turns: vec![
                    (PITCH_EYEBALL + right, Z * -1.0, EYE_UNIT),
                    (YAW_EYEBALL + right, X, EYE_UNIT),
                ],
                at_most: EYE_LIMIT,
            });
        }
        Ok(Face {
            bones,
            nostrils: find("Nostrils")?,
            flare: Vec3 {
                x: eyes_to_nose / 32.0,
                y: eyes_to_nose / 256.0,
                z: eyes_to_nose / 512.0,
            },
        })
    }
}

impl Figure {
    /// The bones of the face, always the same ones. `values[0]` is FAP 1, as in `ParamFrame`; `None` counts as 0.
    pub fn face(&self, values: &[Option<i32>]) -> Vec<(u16, Place)> {
        let set = |fap: usize| values.get(fap - 1).copied().flatten().map(f64::from);
        let value = |fap: usize| set(fap).unwrap_or(0.0);
        let mut bones: Vec<(u16, Place)> = Vec::with_capacity(self.face.bones.len() + 1);
        for movable in &self.face.bones {
            let Movable {
                bone, moves, turns, ..
            } = movable;
            let mut place = self.start[*bone];
            for (fap, way) in moves {
                place.place = place.place + *way * value(*fap);
            }
            let turn = turns
                .iter()
                .fold(Quat::IDENTITY, |turn, (fap, axis, unit)| {
                    Quat::from_axis_angle(*axis, value(*fap) * unit) * turn
                });
            place.turn = (held_back(turn, movable.at_most) * place.turn).normalized();
            bones.push((*bone as u16, place));
        }
        let mut nostrils = self.start[self.face.nostrils];
        // The larger of those that are set. Java leaves the nose still when it is the right one alone.
        let flare = set(STRETCH_NOSE).into_iter().chain(set(STRETCH_NOSE + 1));
        let flare = flare.reduce(f64::max).unwrap_or(0.0);
        nostrils.size = nostrils.size + self.face.flare * flare;
        bones.push((self.face.nostrils as u16, nostrils));
        bones
    }
}

/// The same way, but by `at_most` radians.
fn held_back(turn: Quat, at_most: f64) -> Quat {
    // In this order: for a turn of almost nothing, `angle` may be no number at all.
    if turn.angle() > at_most {
        let Quat { x, y, z, w } = turn;
        // `q` and `-q` are the same turn; the one with a positive `w` goes the short way.
        Quat::from_axis_angle(Vec3 { x, y, z } * w.signum(), at_most)
    } else {
        turn
    }
}
