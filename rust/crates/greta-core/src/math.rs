//! Vectors and quaternions of the body path (`greta.core.util.math.Vec3d` and `Quaternion`): only the methods it uses.
//!
//! The operations are in Java's order, so that the results are equal to the last bit wherever `sin`, `cos`, `acos`,
//! `asin` and `atan2` are.

use std::f64::consts::PI;
use std::ops::{Add, Mul, Sub};

/// Java's `Math.toRadians`: Rust's `to_radians` rounds otherwise.
pub fn to_radians(degrees: f64) -> f64 {
    degrees / 180.0 * PI
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn dot(self, other: Vec3) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    /// Of length 1; a null vector stays null.
    pub fn normalized(self) -> Vec3 {
        let length = self.length();
        if length > 0.0 {
            self.divided(length)
        } else {
            self
        }
    }

    fn divided(self, by: f64) -> Vec3 {
        Vec3 {
            x: self.x / by,
            y: self.y / by,
            z: self.z / by,
        }
    }
}

impl Add for Vec3 {
    type Output = Vec3;

    fn add(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }
}

impl Sub for Vec3 {
    type Output = Vec3;

    fn sub(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;

    fn mul(self, by: f64) -> Vec3 {
        Vec3 {
            x: self.x * by,
            y: self.y * by,
            z: self.z * by,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quat {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl Quat {
    pub const IDENTITY: Quat = Quat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    /// `setAxisAngle`: `angle` radians around `axis`, whose length does not matter; no rotation around a null axis.
    pub fn from_axis_angle(axis: Vec3, angle: f64) -> Quat {
        let norm = axis.length();
        if norm < 1e-8 {
            return Quat::IDENTITY;
        }
        let sin = (angle / 2.0).sin();
        Quat {
            x: sin * axis.x / norm,
            y: sin * axis.y / norm,
            z: sin * axis.z / norm,
            w: (angle / 2.0).cos(),
        }
        .normalized()
    }

    /// `fromEulerXYZByAngle`: `from_euler_xyz_radians`, in degrees.
    pub fn from_euler_xyz(degrees: [f32; 3]) -> Quat {
        Quat::from_euler_xyz_radians(degrees.map(|angle| to_radians(f64::from(angle))))
    }

    /// `fromEulerXYZ`: roll (X), pitch (Y) and yaw (Z), applied in this order around fixed axes.
    pub fn from_euler_xyz_radians(radians: [f64; 3]) -> Quat {
        let [r, p, y] = radians.map(|angle| angle / 2.0);
        let (sin_r, cos_r) = (r.sin(), r.cos());
        let (sin_p, cos_p) = (p.sin(), p.cos());
        let (sin_y, cos_y) = (y.sin(), y.cos());
        Quat {
            x: sin_r * cos_p * cos_y - cos_r * sin_p * sin_y,
            y: cos_r * sin_p * cos_y + sin_r * cos_p * sin_y,
            z: cos_r * cos_p * sin_y - sin_r * sin_p * cos_y,
            w: cos_r * cos_p * cos_y + sin_r * sin_p * sin_y,
        }
        .normalized()
    }

    /// `fromRotatedBasis`: the rotation that brings the basis `original` onto `rotated`.
    pub fn from_bases(rotated: [Vec3; 3], original: [Vec3; 3]) -> Quat {
        (Quat::from_basis(rotated) * Quat::from_basis(original).inverse()).normalized()
    }

    /// The rotation of the axes X, Y, Z onto `basis` (`setFromRotatedBasis`, `setFromRotationMatrix`).
    fn from_basis(basis: [Vec3; 3]) -> Quat {
        // Java divides by the length twice: `fromRotatedBasis` normalizes first.
        let [a, b, c] = basis.map(|v| {
            let unit = v.normalized();
            unit.divided(unit.length())
        });
        let one_plus_trace = 1.0 + a.x + b.y + c.z;
        if one_plus_trace > 1e-5 {
            let s = one_plus_trace.sqrt() * 2.0;
            Quat {
                x: (b.z - c.y) / s,
                y: (c.x - a.z) / s,
                z: (a.y - b.x) / s,
                w: 0.25 * s,
            }
        } else if a.x > b.y && a.x > c.z {
            let s = (1.0 + a.x - b.y - c.z).sqrt() * 2.0;
            Quat {
                x: 0.25 * s,
                y: (b.x + a.y) / s,
                z: (c.x + a.z) / s,
                w: (c.y - b.z) / s, // Java's sign, the wrong one
            }
        } else if b.y > c.z {
            let s = (1.0 + b.y - a.x - c.z).sqrt() * 2.0;
            Quat {
                x: (b.x + a.y) / s,
                y: 0.25 * s,
                z: (c.y + b.z) / s,
                w: (c.x - a.z) / s,
            }
        } else {
            let s = (1.0 + c.z - a.x - b.y).sqrt() * 2.0;
            Quat {
                x: -(c.x + a.z) / s,
                y: -(c.y + b.z) / s,
                z: -0.25 * s,
                w: (b.x - a.y) / s,
            }
        }
        .normalized()
    }

    pub fn inverse(self) -> Quat {
        let scale = 1.0 / self.dot(self);
        Quat {
            x: -self.x * scale,
            y: -self.y * scale,
            z: -self.z * scale,
            w: self.w * scale,
        }
    }

    pub fn normalized(self) -> Quat {
        let norm = self.dot(self).sqrt();
        Quat {
            x: self.x / norm,
            y: self.y / norm,
            z: self.z / norm,
            w: self.w / norm,
        }
    }

    /// From `self` (`t` = 0) to `to` (1), linear when they are close; `t` may leave [0, 1]. The shortest way needs
    /// `allow_flip`, which turns the sign of `self`.
    pub fn slerp(self, to: Quat, t: f64, allow_flip: bool) -> Quat {
        let cos = self.dot(to);
        let (mut from_part, to_part) = if 1.0 - cos.abs() < 0.01 {
            (1.0 - t, t)
        } else {
            let angle = cos.abs().acos();
            let sin = angle.sin();
            ((angle * (1.0 - t)).sin() / sin, (angle * t).sin() / sin)
        };
        if allow_flip && cos < 0.0 {
            from_part = -from_part;
        }
        Quat {
            x: from_part * self.x + to_part * to.x,
            y: from_part * self.y + to_part * to.y,
            z: from_part * self.z + to_part * to.z,
            w: from_part * self.w + to_part * to.w,
        }
        .normalized()
    }

    /// `getEulerAngleXYZ`: roll (X), pitch (Y) and yaw (Z) in radians, the inverse of `from_euler_xyz`; straight up or
    /// down, the yaw is 0 and the roll takes all.
    pub fn euler_xyz(self) -> Vec3 {
        let Quat { x, y, z, w } = self;
        let sin_half_pitch = w * y - z * x;
        let pitch = (2.0 * sin_half_pitch).clamp(-1.0, 1.0).asin();
        if sin_half_pitch >= 0.5 || sin_half_pitch <= -0.5 {
            return Vec3 {
                x: sin_half_pitch.signum() * 2.0 * x.atan2(w),
                y: pitch,
                z: 0.0,
            };
        }
        Vec3 {
            x: (2.0 * (w * x + y * z)).atan2(1.0 - 2.0 * (x * x + y * y)),
            y: pitch,
            z: (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z)),
        }
    }

    /// By how much a unit quaternion turns, radians from 0 to π.
    pub fn angle(self) -> f64 {
        let angle = 2.0 * self.w.acos();
        if angle <= PI { angle } else { 2.0 * PI - angle }
    }

    fn dot(self, other: Quat) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z + self.w * other.w
    }
}

/// `a * b` turns by `b` first, then by `a`.
impl Mul for Quat {
    type Output = Quat;

    fn mul(self, b: Quat) -> Quat {
        let a = self;
        Quat {
            x: a.w * b.x + b.w * a.x + a.y * b.z - a.z * b.y,
            y: a.w * b.y + b.w * a.y + a.z * b.x - a.x * b.z,
            z: a.w * b.z + b.w * a.z + a.x * b.y - a.y * b.x,
            w: a.w * b.w - b.x * a.x - a.y * b.y - a.z * b.z,
        }
    }
}
