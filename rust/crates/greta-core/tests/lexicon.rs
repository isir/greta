//! Character data as the test configuration resolves it: `bin/Common/Data/characters/Camille_deterministic.ini` over
//! `default.ini`.

use std::path::PathBuf;

use greta_core::character::Character;
use greta_core::lexicon::BehaviorSet;

fn camille() -> Character {
    let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../bin");
    Character::load(
        &bin,
        "Common/Data/characters/Camille_deterministic.ini".as_ref(),
    )
    .unwrap()
}

fn ids(set: &BehaviorSet) -> Vec<Vec<&str>> {
    set.combinations
        .iter()
        .map(|combination| {
            combination
                .iter()
                .map(|&i| set.signals[i].id.as_str())
                .collect()
        })
        .collect()
}

fn shapes(set: &BehaviorSet, item: usize) -> Vec<(&str, f64)> {
    set.signals[item]
        .shapes
        .iter()
        .map(|shape| (shape.name.as_str(), shape.probability))
        .collect()
}

/// `lexicon_Camille.xml:1544-1557`; probabilities as `SignalItem.addAlternative` leaves them.
#[test]
fn boundary_ll_alternatives() {
    let character = camille();
    let set = character.lexicon.get("boundary", "LL").unwrap();
    assert_eq!(set.name, "boundary-LL");
    assert_eq!(
        (
            set.signals[0].modality.as_str(),
            set.signals[1].modality.as_str()
        ),
        ("head", "face")
    );
    let head = shapes(set, 0);
    let names: Vec<&str> = head.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            "DOWN_LEFT",
            "DOWN_RIGHT",
            "DOWN_ASIDE_LEFT",
            "DOWN_ASIDE_RIGHT",
            "head=NeutralPosition"
        ]
    );
    assert_eq!(
        head[1..].iter().map(|(_, p)| *p).collect::<Vec<_>>(),
        [0.2, 0.2, 0.1, 0.1]
    );
    assert!(
        (head[0].1 - 0.4).abs() < 1e-12,
        "main shape keeps the rest: {}",
        head[0].1
    );
    assert!((set.signals[0].total_probability - 1.0).abs() < 1e-12);
    assert_eq!(shapes(set, 1)[1], ("faceexp=neutral", 0.3));
    assert!((shapes(set, 1)[0].1 - 0.7).abs() < 1e-12);
    assert_eq!(ids(set), [vec!["1"], vec!["2"], vec!["1", "2"]]);
    assert_eq!(
        (set.signals[0].shapes[0].min, set.signals[0].shapes[0].max),
        (0.0, f64::INFINITY)
    );
}

/// `emotion-sadness`: core item 4, implications 2 ⇒ 3 and 3 ⇒ 2; the combinations keep `BehaviorSet.add`'s order.
#[test]
fn sadness_rules() {
    let character = camille();
    let set = character.lexicon.get("emotion", "sadness").unwrap();
    assert_eq!(
        ids(set),
        [
            vec!["4"],
            vec!["1", "4"],
            vec!["2", "3", "4"],
            vec!["1", "2", "3", "4"]
        ]
    );
    let gesture = &set.signals[1];
    assert_eq!(
        (gesture.modality.as_str(), gesture.min_duration),
        ("gesture", 0.2)
    );
    assert_eq!(gesture.shapes[0].max, 10.0);
}

/// `Lexicon.fromIntentionToBehaviorSet`: `name-type`, then `name-*`; each in the character's lexicon, then in the
/// default one (`ParameterSet.get`); names ignore case.
#[test]
fn lookup_falls_back_to_star_then_to_the_default_lexicon() {
    let character = camille();
    assert_eq!(
        character.lexicon.get("theme", "anything").unwrap().name,
        "theme-*"
    );
    assert_eq!(
        character.lexicon.get("BOUNDARY", "ll").unwrap().name,
        "boundary-LL"
    );
    let only_default = character.lexicon.get("performative", "italian").unwrap();
    assert_eq!(only_default.name.to_lowercase(), "performative-italian");
    assert!(character.lexicon.get("nothing", "here").is_none());
}

#[test]
fn deterministic_baseline_oac_is_one() {
    let character = camille();
    let modalities: Vec<&str> = character
        .baseline
        .modalities
        .iter()
        .map(|(m, _)| m.as_str())
        .collect();
    assert_eq!(
        modalities,
        ["face", "gesture", "gaze", "torso", "head", "speech"]
    );
    for modality in modalities {
        let oac = character.baseline.parameter(modality, "OAC").unwrap();
        assert_eq!(
            (oac.value, oac.min, oac.max, oac.value_in(0.0, 1.0)),
            (1.0, 0.0, 1.0, 1.0),
            "{modality}"
        );
    }
    let head = character.baseline.parameter("head", "preference").unwrap();
    assert_eq!(head.value, 0.8);
    let tmp = character.baseline.parameter("head", "tmp").unwrap();
    assert_eq!((tmp.value, tmp.min, tmp.max), (-0.7, -1.0, 1.0));
}

/// `emotion-sadness` of `behaviorqualifiers.xml`: gesture OAC `SUB 0.3` then `LIM` to [0, 1].
#[test]
fn sadness_lowers_gesture_oac_to_0_7() {
    let character = camille();
    let line = character
        .qualifiers
        .apply(&character.baseline, "emotion", "sadness", 1.0);
    assert_eq!(line.parameter("gesture", "OAC").unwrap().value, 1.0 - 0.3);
    assert_eq!(
        line.parameter("face", "OAC").unwrap().value,
        1.0,
        "ADD 0.3 then LIM"
    );
    assert_eq!(
        character
            .baseline
            .parameter("gesture", "OAC")
            .unwrap()
            .value,
        1.0,
        "the baseline is not changed"
    );
}

/// `boundary-*` (found through `name-*`): head preference 0.8 + 0.7, limited to 1; face keeps 0.9.
#[test]
fn boundary_raises_head_preference_to_one() {
    let character = camille();
    let line = character
        .qualifiers
        .apply(&character.baseline, "boundary", "LL", 0.5);
    assert_eq!(line.parameter("head", "preference").unwrap().value, 1.0);
    assert_eq!(line.parameter("face", "preference").unwrap().value, 0.9);
}

#[test]
fn no_qualifier_leaves_the_line_as_it_is() {
    let character = camille();
    let line = character
        .qualifiers
        .apply(&character.baseline, "deictic", "youpoint", 1.0);
    assert_eq!(line, character.baseline);
}
