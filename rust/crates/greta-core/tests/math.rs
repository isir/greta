//! The vectors and quaternions of the body path against Java's (`greta.core.util.math.Vec3d`, `Quaternion`): every line
//! of `tests/fixtures/body/math.tsv`, computed by Greta's own classes.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use greta_core::math::{Quat, Vec3};

/// Java's and Rust's `sin`, `cos`, `acos`, `asin` and `atan2` may differ in the last bit; the methods without them,
/// made of `+ − × ÷ √`, may not differ at all.
const TOLERANCE: f64 = 1e-12;
const EXACT: [&str; 3] = ["from_bases", "inverse", "mul"];

fn vec3(v: &[f64]) -> Vec3 {
    Vec3 {
        x: v[0],
        y: v[1],
        z: v[2],
    }
}

fn quat(q: &[f64]) -> Quat {
    Quat {
        x: q[0],
        y: q[1],
        z: q[2],
        w: q[3],
    }
}

fn numbers(text: &str) -> Vec<f64> {
    text.split(' ').map(|n| n.parse().unwrap()).collect()
}

/// The shorter way round, whatever the sign of the quaternion.
#[test]
fn angle_is_at_most_a_half_turn() {
    let axis = vec3(&[1.0, 2.0, -2.0]);
    for (turn, angle) in [(0.0, 0.0), (1.0, 1.0), (5.0, 2.0 * PI - 5.0)] {
        let q = Quat::from_axis_angle(axis, turn);
        assert!(
            (q.angle() - angle).abs() < TOLERANCE,
            "{turn}: {}",
            q.angle()
        );
    }
}

#[test]
fn quaternions_match_java() {
    let path = format!(
        "{}/tests/fixtures/body/math.tsv",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut compared: BTreeMap<String, usize> = BTreeMap::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let [method, inputs, expected] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let (inputs, flip) = match inputs.rsplit_once(' ') {
            Some((rest, flag @ ("true" | "false"))) => (numbers(rest), flag == "true"),
            _ => (numbers(inputs), false),
        };
        let of_quat = |q: Quat| vec![q.x, q.y, q.z, q.w];
        let result = match method {
            "from_axis_angle" => of_quat(Quat::from_axis_angle(vec3(&inputs), inputs[3])),
            "from_euler_xyz" => {
                let degrees = [0, 1, 2].map(|i| inputs[i] as f32);
                of_quat(Quat::from_euler_xyz(degrees))
            }
            "from_bases" => {
                let basis = |at: usize| [0, 3, 6].map(|i| vec3(&inputs[at + i..]));
                of_quat(Quat::from_bases(basis(0), basis(9)))
            }
            "mul" => of_quat(quat(&inputs) * quat(&inputs[4..])),
            "inverse" => of_quat(quat(&inputs).inverse()),
            "slerp" => {
                let (from, to) = (quat(&inputs), quat(&inputs[4..]));
                of_quat(from.slerp(to, inputs[8], flip))
            }
            "euler_xyz" => {
                let angles = quat(&inputs).euler_xyz();
                vec![angles.x, angles.y, angles.z]
            }
            other => panic!("{other}"),
        };
        let expected = numbers(expected);
        let tolerance = if EXACT.contains(&method) {
            0.0
        } else {
            TOLERANCE
        };
        assert_eq!(result.len(), expected.len(), "{line}");
        for (ours, java) in result.iter().zip(&expected) {
            assert!((ours - java).abs() <= tolerance, "{line}\nours: {result:?}");
        }
        *compared.entry(method.to_string()).or_default() += 1;
    }
    let expected = [
        ("euler_xyz", 72),
        ("from_axis_angle", 52),
        ("from_bases", 63),
        ("from_euler_xyz", 59),
        ("inverse", 55),
        ("mul", 54),
        ("slerp", 756),
    ];
    assert_eq!(compared, expected.map(|(m, n)| (m.to_string(), n)).into());
}

#[test]
fn vectors_as_in_java() {
    let (a, b) = (vec3(&[1.0, 2.0, 2.0]), vec3(&[0.5, -1.0, 4.0]));
    assert_eq!(a + b, vec3(&[1.5, 1.0, 6.0]));
    assert_eq!(a - b, vec3(&[0.5, 3.0, -2.0]));
    assert_eq!(a * 0.5, vec3(&[0.5, 1.0, 1.0]));
    assert_eq!((a.length(), a.dot(b)), (3.0, 6.5));
    assert_eq!(a.cross(b), vec3(&[10.0, -3.0, -2.0]));
    assert_eq!(a.normalized(), vec3(&[1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0]));
    // `Vec3d.normalized`: a null vector stays null instead of becoming NaN.
    let null = vec3(&[0.0; 3]);
    assert_eq!(null.normalized(), null);
}

/// The performer normalizes after each product (`Frame.java:54`).
#[test]
fn quaternions_normalize() {
    let q = quat(&[2.0, -4.0, 4.0, 8.0]);
    assert_eq!(q.normalized(), quat(&[0.2, -0.4, 0.4, 0.8]));
    assert_eq!(Quat::IDENTITY, quat(&[0.0, 0.0, 0.0, 1.0]));
}
