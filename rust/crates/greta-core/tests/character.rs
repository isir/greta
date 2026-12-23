//! What a character's files give, over the default ones.

mod common;

use common::{camille, repo};
use greta_core::body::compose::Holds;
use greta_core::character::Character;

/// `INTERRUPTION_GESTURE_HOLD_DUR` and `INTERRUPTION_GESTURE_RETRACT_DUR`, in seconds; `default.ini` has neither.
#[test]
fn holds_come_from_the_ini() {
    let holds = |ini: &str| {
        let ini = format!("Common/Data/characters/{ini}.ini");
        let character = Character::load(&repo().join("bin"), ini.as_ref());
        character.unwrap().holds
    };
    let second = Holds {
        hold: 25,
        retract: 25,
    };
    assert_eq!(camille().holds, second);
    assert_eq!(holds("Alice"), Holds::default());
    assert_eq!(holds("default"), Holds::default());
}
