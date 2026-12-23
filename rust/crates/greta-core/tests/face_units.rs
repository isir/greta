//! Action units: what a face name means and which FAPs each unit moves, against every entry that Java reads
//! (`tests/fixtures/face/data.tsv`).

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use common::body::read;
use common::{camille, repo};
use greta_core::face::units::{Action, ActionUnits, AuLibrary, FaceLibrary, Fap, Side};

const SIDES: [(char, Side); 2] = [('r', Side::Right), ('l', Side::Left)];

fn lexicon(name: &str) -> PathBuf {
    repo()
        .join("bin/BehaviorRealizer/BehaviorLexicon")
        .join(name)
}

fn units(set: &[(usize, Side, f64)]) -> ActionUnits {
    let mut units = ActionUnits::default();
    for &(unit, side, intensity) in set {
        units.put(unit, side, intensity);
    }
    units
}

/// The FAPs a frame sets, `<fap>=<value>`.
fn listed(faps: &Fap) -> String {
    let set = faps.iter().enumerate();
    let set = set.filter_map(|(fap, value)| value.map(|value| format!("{fap}={value}")));
    set.collect::<Vec<_>>().join(" ")
}

/// The lines of `data.tsv` of this kind, without it.
fn data(kind: &str) -> Vec<Vec<String>> {
    let lines = read("face/data.tsv");
    let lines = lines
        .lines()
        .map(|line| line.split('\t').map(str::to_string));
    let lines = lines.map(Iterator::collect::<Vec<_>>);
    lines
        .filter(|words| words[0] == kind)
        .map(|words| words[1..].to_vec())
        .collect()
}

#[test]
fn expressions_are_javas() {
    let faces = camille().libraries.faces;
    let expected = data("expression");
    assert_eq!(expected.len(), 192);
    for words in &expected {
        let actions = faces
            .get(&words[0])
            .unwrap_or_else(|| panic!("no {}", words[0]));
        let mut listed = Vec::new();
        for Action {
            unit,
            side,
            intensity,
        } in actions
        {
            for (name, each) in SIDES {
                if side.is_none_or(|side| side == each) {
                    listed.push(format!("{unit}{name}={intensity:?}"));
                }
            }
        }
        assert_eq!(listed.join(" "), words[1], "{}", words[0]);
        assert_eq!(faces.get(&words[0].to_uppercase()), Some(actions));
    }
    assert_eq!(faces.get("faceexp=nobody"), None);
    assert_eq!(faces.get("joy"), None, "the class is part of the name");
}

#[test]
fn units_move_javas_faps() {
    let library = camille().units;
    let expected = data("unit");
    assert_eq!(expected.len(), 64 * 2 * 3);
    let mut seen = BTreeSet::new();
    for words in &expected {
        let (number, side) = words[0].split_at(words[0].len() - 1);
        let (_, side) = SIDES
            .into_iter()
            .find(|(name, _)| side.starts_with(*name))
            .unwrap();
        let value: i32 = words[1].parse().unwrap();
        let unit = units(&[(number.parse().unwrap(), side, f64::from(value) / 1000.0)]);
        let faps = library.faps(&unit);
        assert_eq!(listed(&faps), words[2], "{words:?}");
        seen.extend((0..faps.len()).filter(|&fap| faps[fap].is_some()));
    }
    assert!(seen.len() > 40, "{seen:?}");
}

/// `(int)(value · 1000)`, and a unit put twice has its last value.
#[test]
fn a_unit_has_a_value_per_side() {
    let mut both = units(&[(12, Side::Right, 0.5999), (12, Side::Left, 1.0)]);
    assert_eq!(both.get(12, Side::Right), Some(599));
    assert_eq!(both.get(12, Side::Left), Some(1000));
    assert_eq!(both.get(13, Side::Right), None);
    both.put(12, Side::Right, 0.0);
    assert_eq!(both.get(12, Side::Right), Some(0));
    assert!(!both.is_empty());
    assert!(ActionUnits::default().is_empty());
}

/// AU1 raises the inner eyebrow (300), AU2 as well (100), AU4 lowers it (-250); `SimpleAUPerformer.java:122-141`.
#[test]
fn both_signs_are_added() {
    let library = camille().units;
    let inner = |list: &[usize]| {
        let set: Vec<_> = list.iter().map(|&unit| (unit, Side::Left, 1.0)).collect();
        library.faps(&units(&set))[31]
    };
    assert_eq!(inner(&[1, 2]), Some(300), "the greatest");
    assert_eq!(inner(&[4]), Some(-250));
    assert_eq!(inner(&[1, 2, 4]), Some(300 - 250), "both");
}

/// AU9 is in the face library only.
#[test]
fn a_unit_of_no_library_moves_nothing() {
    let library = camille().units;
    let unit = units(&[(9, Side::Right, 1.0), (9, Side::Left, 1.0)]);
    assert_eq!(library.faps(&unit), [None; 70]);
}

/// `ParameterSet.get`: the character's own, else the default one. AU1 is in both, AU51 in the default only.
#[test]
fn camilles_units_come_first() {
    let own = lexicon("aulibrary_autodesk.xml");
    let default = lexicon("aulibrary.xml");
    let both = AuLibrary::load(&own, &default).unwrap();
    let default = AuLibrary::load(&default, &default).unwrap();
    let of = |library: &AuLibrary, unit| library.faps(&units(&[(unit, Side::Left, 1.0)]));
    assert_eq!(of(&both, 1)[31], Some(300));
    assert_eq!(of(&default, 1)[31], Some(370));
    assert_ne!(of(&both, 51), [None; 70]);
    assert_eq!(of(&both, 51), of(&default, 51));
}

#[test]
fn missing_file_is_an_error() {
    let missing = lexicon("nothing.xml");
    let there = lexicon("aulibrary.xml");
    let error = AuLibrary::load(&missing, &there).unwrap_err();
    assert!(error.contains("nothing.xml"), "{error}");
    let there = lexicon("facelibrary.xml");
    let error = FaceLibrary::load(&there, &missing).unwrap_err();
    assert!(error.contains("nothing.xml"), "{error}");
}
