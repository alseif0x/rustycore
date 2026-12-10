//! Session-free `PlayerInteractionDataLikeCpp` unit test moved from `wow-world`
//! (`session/tests/scenarios_misc_1.rs`) under #1441 T1.

use crate::PlayerInteractionDataLikeCpp;
use wow_core::{ObjectGuid, guid::HighGuid};

#[test]
fn player_interaction_data_has_one_exact_reset_and_match_owner_like_cpp() {
    let trainer_a = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 100, 1);
    let trainer_b = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 101, 1);
    let mut interaction = PlayerInteractionDataLikeCpp::default();

    assert!(interaction.source_guid.is_empty());
    assert_eq!(interaction.trainer_id, 0);
    assert!(!interaction.trainer_matches(trainer_a, 0));

    interaction.set_trainer(trainer_a, 10);
    assert!(interaction.trainer_matches(trainer_a, 10));
    assert!(!interaction.trainer_matches(trainer_b, 10));
    assert!(!interaction.trainer_matches(trainer_a, 11));

    interaction.set_trainer(trainer_a, u32::MAX);
    assert!(interaction.trainer_matches(trainer_a, -1));
    interaction.set_trainer(trainer_a, 0x8000_0000);
    assert!(interaction.trainer_matches(trainer_a, i32::MIN));

    interaction.set_source(trainer_b);
    assert_eq!(interaction.source_guid, trainer_b);
    assert_eq!(
        interaction.trainer_id, 0,
        "a generic C++ interaction replaces the complete prior trainer provenance"
    );
    assert!(
        !interaction.trainer_matches(trainer_b, 0),
        "a generic source with C++'s reset TrainerId=0 is not an active trainer window"
    );
    assert!(!interaction.reset_if_source(trainer_a));
    assert_eq!(interaction.source_guid, trainer_b);
    assert!(interaction.reset_if_source(trainer_b));
    assert_eq!(interaction, PlayerInteractionDataLikeCpp::default());
}
