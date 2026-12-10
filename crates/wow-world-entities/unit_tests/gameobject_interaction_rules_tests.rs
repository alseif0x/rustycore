//! Session-free GameObject interaction distance, display-box, and icon rule
//! tests moved from `wow-world` (`handlers/{loot_tests/gameobject_2,entities/tests/gameobject}.rs`)
//! under #1441 T1.

use crate::gameobject_interaction::{
    represented_gameobject_display_box_contains_like_cpp,
    represented_gameobject_interaction_distance_like_cpp,
};
use crate::gameobject_use_dispatch::represented_gameobject_icon_allows_interaction_like_cpp;
use wow_core::Position;
use wow_entities::{
    GAMEOBJECT_TYPE_AREADAMAGE, GAMEOBJECT_TYPE_BINDER, GAMEOBJECT_TYPE_CHAIR,
    GAMEOBJECT_TYPE_CHEST, GAMEOBJECT_TYPE_DOOR, GAMEOBJECT_TYPE_FISHING_HOLE,
    GAMEOBJECT_TYPE_FISHING_NODE, GAMEOBJECT_TYPE_GUILD_BANK, GAMEOBJECT_TYPE_QUESTGIVER,
};

#[test]
fn gameobject_interaction_distance_uses_cpp_type_branches() {
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_CHEST as u8),
            Some(725)
        ),
        7.25
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_AREADAMAGE as u8),
            None
        ),
        0.0
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_QUESTGIVER as u8),
            None
        ),
        5.5555553
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_BINDER as u8),
            None
        ),
        10.0
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_CHAIR as u8),
            None
        ),
        3.0
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_FISHING_NODE as u8),
            None
        ),
        100.0
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_FISHING_HOLE as u8),
            None
        ),
        20.0 + wow_movement::CONTACT_DISTANCE_LIKE_CPP
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_DOOR as u8),
            None
        ),
        5.0
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(
            Some(GAMEOBJECT_TYPE_GUILD_BANK as u8),
            None
        ),
        10.0
    );
    assert_eq!(
        represented_gameobject_interaction_distance_like_cpp(None, None),
        5.0
    );
}

#[test]
fn gameobject_display_box_interaction_matches_cpp_contains_branch() {
    let display_info = wow_data::GameObjectDisplayInfoEntry {
        id: 77,
        model_name: "test".to_string(),
        geo_box_min: wow_data::Db2Pos3 {
            x: -2.0,
            y: -1.0,
            z: -0.5,
        },
        geo_box_max: wow_data::Db2Pos3 {
            x: 2.0,
            y: 1.0,
            z: 0.5,
        },
        file_data_id: 0,
        object_effect_package_id: 0,
        override_loot_effect_scale: 0.0,
        override_name_scale: 0.0,
    };
    let go_position = Position::ZERO;

    assert!(represented_gameobject_display_box_contains_like_cpp(
        go_position,
        Position::xyz(6.9, 0.0, 0.0),
        &display_info,
        1.0,
        [0.0, 0.0, 0.0, 1.0],
        5.0,
    ));
    assert!(!represented_gameobject_display_box_contains_like_cpp(
        go_position,
        Position::xyz(7.1, 0.0, 0.0),
        &display_info,
        1.0,
        [0.0, 0.0, 0.0, 1.0],
        5.0,
    ));
}

#[test]
fn gameobject_point_icon_is_not_interactable_like_cpp() {
    assert!(!represented_gameobject_icon_allows_interaction_like_cpp(
        "Point"
    ));
    assert!(represented_gameobject_icon_allows_interaction_like_cpp(
        "Gossip"
    ));
    assert!(represented_gameobject_icon_allows_interaction_like_cpp(""));
}
