//! What FAP and BAP make of a character's bones, as Java's `AutodeskAgent` does it.

mod body;
mod face;

use std::f64::consts::PI;

use greta_core::math::{Quat, Vec3, to_radians};

use crate::ogre::Bone;

const X: Vec3 = Vec3 {
    x: 1.0,
    ..Vec3::ZERO
};
const Y: Vec3 = Vec3 {
    y: 1.0,
    ..Vec3::ZERO
};
const Z: Vec3 = Vec3 {
    z: 1.0,
    ..Vec3::ZERO
};

/// Where a bone is, relative to its parent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub turn: Quat,
    pub place: Vec3,
    pub size: Vec3,
}

/// A character's bones and what moves them.
pub struct Figure {
    bones: Vec<Bone>,
    start: Vec<Place>,
    root: usize,
    body: Vec<body::Main>,
    face: face::Face,
}

impl Figure {
    /// From the bones of `ogre::skeleton`, parents first. An error names the first bone that is missing.
    pub fn new(bones: Vec<Bone>) -> Result<Figure, String> {
        let find = |name: &str| {
            let found = bones.iter().position(|bone| bone.name == name);
            found.ok_or_else(|| format!("the skeleton has no bone {name}"))
        };
        let root = find("master")?;
        let mut start: Vec<Place> = bones
            .iter()
            .map(|bone| Place {
                turn: bone.turn.normalized(),
                place: bone.place,
                size: bone.size,
            })
            .collect();
        for (name, turn) in arms_down() {
            let bone = &mut start[find(name)?];
            bone.turn = (turn * bone.turn).normalized();
        }
        let mut in_figure: Vec<Quat> = Vec::with_capacity(bones.len());
        for (bone, place) in bones.iter().zip(&start) {
            let parent = bone.parent.map_or(Quat::IDENTITY, |at| in_figure[at]);
            in_figure.push((parent * place.turn).normalized());
        }
        let hinge = |name: &str| {
            let bone = find(name)?;
            let parent = bones[bone].parent;
            let parent = parent.map_or(Quat::IDENTITY, |at| in_figure[at]);
            Ok(Hinge {
                bone,
                before: in_figure[bone],
                after: parent.inverse().normalized(),
            })
        };
        let body = body::mains(hinge)?;
        let face = face::Face::new(find, &start)?;
        Ok(Figure {
            root,
            body,
            face,
            start,
            bones,
        })
    }

    pub fn bones(&self) -> &[Bone] {
        &self.bones
    }

    /// Java's pose before the first frame, in the order of the bones.
    pub fn start(&self) -> &[Place] {
        &self.start
    }
}

/// The characters stand with their arms out, in their files.
fn arms_down() -> [(&'static str, Quat); 6] {
    let about = Quat::from_axis_angle;
    let shoulder = PI / 20.0;
    let arm = about(Y, -(PI / 2.0 - shoulder));
    let thumb =
        about(Z, to_radians(-33.0)) * about(Y, to_radians(20.0)) * about(X, to_radians(15.0));
    [
        ("RightShoulder", about(Y, -shoulder)),
        ("LeftShoulder", about(Y, shoulder)),
        ("RightArm", arm),
        ("LeftArm", arm),
        ("RightHandThumb1", thumb),
        ("LeftHandThumb1", thumb),
    ]
}

/// A bone that turns about the axes of the room, from its start pose.
struct Hinge {
    bone: usize,
    before: Quat,
    after: Quat,
}

impl Hinge {
    fn turned(&self, by: Quat) -> Quat {
        (self.after * by * self.before).normalized()
    }
}
