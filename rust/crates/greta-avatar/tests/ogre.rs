//! Ogre's files, against what the second reader found (`fixtures/bones/files.tsv`).

mod common;

use common::{NINE, fixture, media};
use greta_avatar::ogre::{Bone, mesh, pictures, skeleton};

/// The sum of `record.py`, `weighted`, and how large its terms are.
fn weighted(values: impl IntoIterator<Item = f64>) -> (f64, f64) {
    let (mut sum, mut size) = (0.0, 0.0);
    for (k, value) in values.into_iter().enumerate() {
        let term = (k % 97 + 1) as f64 * value;
        sum += term;
        size += term.abs();
    }
    (sum, size)
}

fn assert_sum(what: &str, read: impl IntoIterator<Item = f64>, expected: &str) {
    let expected: f64 = expected.parse().unwrap();
    let (sum, size) = weighted(read);
    assert!(
        (sum - expected).abs() <= 1e-9 * size,
        "{what}: {sum}, not {expected}"
    );
}

fn singles<const N: usize>(rows: &[[f32; N]]) -> impl Iterator<Item = f64> {
    rows.iter().flatten().map(|value| f64::from(*value))
}

fn bones(name: &str) -> Vec<Bone> {
    skeleton(&media(&format!("{name}/body.skeleton"))).unwrap()
}

#[test]
fn the_nine_are_read() {
    let table = std::fs::read_to_string(fixture("files.tsv")).unwrap();
    for name in NINE {
        let mut lines = table
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|cells| cells[0] == name);

        let bones = bones(name);
        let line = lines.next().unwrap();
        assert_eq!(line[1..3], ["bones", &bones.len().to_string()], "{name}");
        let parents = bones.iter().map(|b| b.parent.map_or(-1.0, |p| p as f64));
        assert_sum(&format!("{name}: parents"), parents, line[3]);
        let turns = bones.iter().map(|b| b.turn);
        let turns = turns.flat_map(|q| [q.x, q.y, q.z, q.w]);
        assert_sum(&format!("{name}: turns"), turns, line[4]);
        let places = bones.iter().flat_map(|b| [b.place.x, b.place.y, b.place.z]);
        assert_sum(&format!("{name}: places"), places, line[5]);
        let sizes = bones.iter().flat_map(|b| [b.size.x, b.size.y, b.size.z]);
        assert_sum(&format!("{name}: sizes"), sizes, line[6]);

        let parts = mesh(&media(&format!("{name}/body.mesh"))).unwrap();
        for (i, part) in parts.iter().enumerate() {
            let line = lines.next().unwrap();
            let what = format!("{name}, part {i}");
            let counts = [part.places.len(), part.triangles.len()].map(|n| n.to_string());
            assert_eq!(line[1..4], [&part.material, &counts[0], &counts[1]]);
            assert_eq!(part.normals.len(), part.places.len(), "{what}");
            assert_eq!(part.picture.len(), part.places.len(), "{what}");
            assert_eq!(part.weights.len(), part.places.len(), "{what}");
            let corners = part.triangles.iter().flatten().map(|i| f64::from(*i));
            assert_sum(&format!("{what}: triangles"), corners, line[4]);
            assert_sum(&format!("{what}: places"), singles(&part.places), line[5]);
            assert_sum(&format!("{what}: normals"), singles(&part.normals), line[6]);
            assert_sum(&format!("{what}: picture"), singles(&part.picture), line[7]);
            let pulls = part.weights.iter().map(|bones| {
                let each = bones
                    .iter()
                    .map(|(b, w)| (f64::from(*b) + 1.0) * f64::from(*w));
                each.sum()
            });
            assert_sum(&format!("{what}: weights"), pulls, line[8]);
        }
        assert_eq!(lines.next(), None, "{name}: a part is missing");
    }
}

#[test]
fn all_have_the_same_144_bones() {
    let of = |name| -> Vec<(String, Option<usize>)> {
        let bones = bones(name).into_iter();
        bones.map(|bone| (bone.name, bone.parent)).collect()
    };
    let lena = of("lena");
    assert_eq!(lena.len(), 144);
    assert_eq!(lena[0], ("master".into(), None));
    for (i, (name, parent)) in lena.iter().enumerate().skip(1) {
        assert!(parent.unwrap() < i, "{name} comes before its parent");
    }
    for name in NINE {
        assert_eq!(of(name), lena, "{name}");
    }
}

#[test]
fn each_vertex_hangs_on_bones_that_exist() {
    for part in mesh(&media("camille/body.mesh")).unwrap() {
        for (vertex, bones) in part.weights.iter().enumerate() {
            let sum: f32 = bones.iter().map(|(_, weight)| weight).sum();
            assert!((sum - 1.0).abs() < 1e-5, "vertex {vertex}: {bones:?}");
            assert!(bones.iter().all(|(bone, _)| *bone < 144));
        }
    }
}

/// An error that says where, or nothing of what was asked for is missing (what follows it is not read).
#[test]
fn a_file_cut_short_is_an_error() {
    let file = media("lena/body.mesh");
    let whole = mesh(&file).unwrap();
    let mut errors = 0;
    for i in 0..200 {
        match mesh(&file[..file.len() * i / 200]) {
            Ok(parts) => assert!(parts == whole, "cut at {i} of 200"),
            Err(why) => errors += i32::from(why.contains("ends")),
        }
    }
    assert!(errors > 100, "{errors} of 200");
    let file = media("lena/body.skeleton");
    let whole = skeleton(&file).unwrap();
    let mut errors = 0;
    for i in 0..file.len() {
        match skeleton(&file[..i]) {
            Ok(bones) => assert!(bones == whole, "cut at {i}"),
            Err(_) => errors += 1,
        }
    }
    assert!(errors > file.len() / 2, "{errors} of {}", file.len());
}

#[test]
fn another_file_is_refused() {
    let mesh_file = media("lena/body.mesh");
    let skeleton_file = media("lena/body.skeleton");
    assert!(
        mesh(&skeleton_file)
            .unwrap_err()
            .contains("MeshSerializer_v1.40")
    );
    assert!(
        skeleton(&mesh_file)
            .unwrap_err()
            .contains("Serializer_v1.10")
    );
    assert!(mesh(b"").is_err());
    // An index past the end of the vertices: byte for byte the file, but for one index of the first triangle.
    let name = b"Lena_Autodesk_Body\n";
    let at = mesh_file
        .windows(name.len())
        .position(|w| w == name)
        .unwrap();
    let mut wrong = mesh_file.clone();
    let first = at + name.len() + 6;
    wrong[first..first + 2].copy_from_slice(&[0xff, 0xff]);
    assert!(mesh(&wrong).unwrap_err().contains("65535"));
}

#[test]
fn a_material_names_its_picture() {
    let scripts = String::from_utf8(media("autodesk.material")).unwrap();
    let pictures = pictures(&scripts);
    assert_eq!(pictures["Lena_Autodesk_Body"], "lena/color.jpg");
    assert_eq!(pictures["Camille_Autodesk_Hair"], "camille/hair_color.jpg");
    assert_eq!(
        pictures["Camille_Patient_Autodesk_Body"],
        "camille/patient_color.jpg"
    );
    assert!(!pictures.contains_key("_Eye_trans"));
}
