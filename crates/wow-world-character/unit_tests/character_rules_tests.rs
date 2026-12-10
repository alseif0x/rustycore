//! Session-free character creation, enumeration, and login support tests moved
//! from `wow-world` (`character_tests/*`) under #1441 T1.

use std::collections::BTreeSet;

use crate::character_creation::{
    default_character_power1_like_cpp, default_display_id, restored_saved_health_like_cpp,
    start_position, start_zone,
};
use crate::character_enumeration::{
    enum_character_flags_like_cpp, enum_character_pet_data_like_cpp,
};
use crate::character_handlers::{initial_character_rest_state_like_cpp, parse_equipment_cache};
use crate::character_login_support::{
    CharacterBattlegroundLoginDataLikeCpp, CharacterLoginLocationLikeCpp,
    LoginWorldStateTemplateLikeCpp, WORLDSTATE_ANY_MAP_LIKE_CPP,
    apply_pvp_season_world_states_like_cpp, battleground_login_fallback_location_like_cpp,
    build_initial_world_states_like_cpp, default_graveyard_safe_loc_ids_for_race_like_cpp,
    first_login_creation_homebind_like_cpp, login_bind_point_update_like_cpp,
    login_location_zone_area_like_cpp, usable_character_homebind_like_cpp,
    zone_and_area_from_area_id_like_cpp,
};
use crate::login_session::{motd_lines_like_cpp, void_storage_login_context_like_cpp};
use wow_constants::ItemContext;
use wow_constants::character::{
    AT_LOGIN_CHANGE_FACTION_LIKE_CPP, AT_LOGIN_CHANGE_RACE_LIKE_CPP, AT_LOGIN_CUSTOMIZE_LIKE_CPP,
    AT_LOGIN_FIRST_LIKE_CPP, AT_LOGIN_RENAME_LIKE_CPP, AT_LOGIN_RESURRECT_LIKE_CPP,
    CHAR_CUSTOMIZE_FLAG_CUSTOMIZE_LIKE_CPP, CHAR_CUSTOMIZE_FLAG_FACTION_LIKE_CPP,
    CHAR_CUSTOMIZE_FLAG_RACE_LIKE_CPP, CHARACTER_FLAG_DECLINED_LIKE_CPP,
    CHARACTER_FLAG_GHOST_LIKE_CPP, CHARACTER_FLAG_LOCKED_BY_BILLING_LIKE_CPP,
    CHARACTER_FLAG_RENAME_LIKE_CPP, CLASS_HUNTER_LIKE_CPP,
};
use wow_constants::rest::{REST_STATE_NORMAL_LIKE_CPP, REST_STATE_RAF_LINKED_LIKE_CPP};
use wow_core::Position;
use wow_data::{PlayerCreateInfoLikeCpp, PlayerCreatePositionLikeCpp};
use wow_world_core::session::PLAYER_FLAGS_GHOST_LIKE_CPP;

fn enum_pet_template_store(
    entry: u32,
    family: u32,
) -> wow_data::CreatureTemplateLifecycleStoreLikeCpp {
    wow_data::CreatureTemplateLifecycleStoreLikeCpp::from_templates([
        wow_data::CreatureTemplateLifecycleRecordLikeCpp {
            entry,
            name: String::new(),
            ai_name: String::new(),
            script_name: String::new(),
            required_expansion: 0,
            faction: 0,
            npc_flags: 0,
            speed_walk: 1.0,
            speed_run: 1.0,
            scale: 1.0,
            classification: 0,
            damage_school: 0,
            unit_flags: 0,
            unit_flags2: 0,
            unit_flags3: 0,
            creature_type: 0,
            family,
            trainer_class: 0,
            unit_class: 0,
            vehicle_id: 0,
            movement_type: 0,
            ground_movement_type: 1,
            swim_allowed: true,
            flight_movement_type: 0,
            rooted: false,
            chase_movement_type: 0,
            random_movement_type: 0,
            interaction_pause_timer_ms: 180_000,
            flags_extra: 0,
            string_id: String::new(),
            regen_health: true,
            base_variance: 0.0,
            spells: [0; wow_data::MAX_CREATURE_SPELLS_LIKE_CPP],
            models: Vec::new(),
        },
    ])
}

#[test]
fn enum_character_pet_family_uses_creature_template_for_pet_classes_like_cpp() {
    let store = enum_pet_template_store(416, 8);

    assert_eq!(
        enum_character_pet_data_like_cpp(0, 0, CLASS_HUNTER_LIKE_CPP, 416, 1234, 27, Some(&store),),
        (1234, 27, 8)
    );
}

#[test]
fn enum_character_pet_data_stays_zero_for_ghost_non_pet_class_or_missing_template_like_cpp() {
    let store = enum_pet_template_store(416, 8);

    assert_eq!(
        enum_character_pet_data_like_cpp(
            PLAYER_FLAGS_GHOST_LIKE_CPP,
            0,
            CLASS_HUNTER_LIKE_CPP,
            416,
            1234,
            27,
            Some(&store),
        ),
        (0, 0, 0)
    );
    assert_eq!(
        enum_character_pet_data_like_cpp(0, 0, 1, 416, 1234, 27, Some(&store)),
        (0, 0, 0)
    );
    assert_eq!(
        enum_character_pet_data_like_cpp(0, 0, CLASS_HUNTER_LIKE_CPP, 999, 1234, 27, Some(&store)),
        (0, 0, 0)
    );
}

#[test]
fn init_world_states_builder_orders_realm_then_map_and_filters_area_like_cpp() {
    let area_store = wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 4395,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        },
        wow_data::AreaTableEntry {
            id: 4613,
            continent_id: 571,
            parent_area_id: 4395,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        },
    ]);
    let templates = [
        LoginWorldStateTemplateLikeCpp {
            id: 10,
            default_value: 1,
            map_ids: BTreeSet::new(),
            area_ids: BTreeSet::new(),
        },
        LoginWorldStateTemplateLikeCpp {
            id: 20,
            default_value: 2,
            map_ids: BTreeSet::from([571]),
            area_ids: BTreeSet::new(),
        },
        LoginWorldStateTemplateLikeCpp {
            id: 30,
            default_value: 3,
            map_ids: BTreeSet::from([571]),
            area_ids: BTreeSet::from([4395]),
        },
        LoginWorldStateTemplateLikeCpp {
            id: 40,
            default_value: 4,
            map_ids: BTreeSet::from([571]),
            area_ids: BTreeSet::from([9999]),
        },
        LoginWorldStateTemplateLikeCpp {
            id: 50,
            default_value: 5,
            map_ids: BTreeSet::from([WORLDSTATE_ANY_MAP_LIKE_CPP]),
            area_ids: BTreeSet::new(),
        },
    ];

    assert_eq!(
        build_initial_world_states_like_cpp(
            templates,
            [(20, 22), (999, 999)],
            571,
            4613,
            Some(&area_store),
        ),
        vec![(10, 1), (50, 5), (20, 22), (30, 3)]
    );
}

#[test]
fn enum_character_flags_do_not_map_resting_like_cpp() {
    let flags = enum_character_flags_like_cpp(0x20, 0, 0, None, false);

    assert_eq!(flags.flags, 0);
}

#[test]
fn enum_character_flags_map_ghost_rename_billing_and_declined_like_cpp() {
    let flags = enum_character_flags_like_cpp(
        PLAYER_FLAGS_GHOST_LIKE_CPP,
        AT_LOGIN_RENAME_LIKE_CPP,
        42,
        Some("Genitive"),
        true,
    );

    assert_eq!(
        flags.flags,
        CHARACTER_FLAG_GHOST_LIKE_CPP
            | CHARACTER_FLAG_RENAME_LIKE_CPP
            | CHARACTER_FLAG_LOCKED_BY_BILLING_LIKE_CPP
            | CHARACTER_FLAG_DECLINED_LIKE_CPP
    );
    assert_eq!(flags.flags2, 0);
    assert!(!flags.first_login);
}

#[test]
fn enum_character_flags_keep_declined_names_config_gated_like_cpp() {
    let disabled = enum_character_flags_like_cpp(0, 0, 0, Some("Genitive"), false);
    let empty = enum_character_flags_like_cpp(0, 0, 0, Some(""), true);
    let enabled = enum_character_flags_like_cpp(0, 0, 0, Some("Genitive"), true);

    assert_eq!(disabled.flags & CHARACTER_FLAG_DECLINED_LIKE_CPP, 0);
    assert_eq!(empty.flags & CHARACTER_FLAG_DECLINED_LIKE_CPP, 0);
    assert_eq!(
        enabled.flags & CHARACTER_FLAG_DECLINED_LIKE_CPP,
        CHARACTER_FLAG_DECLINED_LIKE_CPP
    );
}

#[test]
fn enum_character_flags_suppress_ghost_by_resurrect_like_cpp() {
    let flags = enum_character_flags_like_cpp(
        PLAYER_FLAGS_GHOST_LIKE_CPP,
        AT_LOGIN_RESURRECT_LIKE_CPP,
        0,
        None,
        false,
    );

    assert_eq!(flags.flags & CHARACTER_FLAG_GHOST_LIKE_CPP, 0);
}

#[test]
fn enum_character_flags2_use_cpp_customize_values_and_priority() {
    let customize = enum_character_flags_like_cpp(0, AT_LOGIN_CUSTOMIZE_LIKE_CPP, 0, None, false);
    let faction = enum_character_flags_like_cpp(
        0,
        AT_LOGIN_CHANGE_FACTION_LIKE_CPP | AT_LOGIN_CHANGE_RACE_LIKE_CPP,
        0,
        None,
        false,
    );
    let race = enum_character_flags_like_cpp(0, AT_LOGIN_CHANGE_RACE_LIKE_CPP, 0, None, false);
    let first = enum_character_flags_like_cpp(0, AT_LOGIN_FIRST_LIKE_CPP, 0, None, false);

    assert_eq!(customize.flags2, CHAR_CUSTOMIZE_FLAG_CUSTOMIZE_LIKE_CPP);
    assert_eq!(faction.flags2, CHAR_CUSTOMIZE_FLAG_FACTION_LIKE_CPP);
    assert_eq!(race.flags2, CHAR_CUSTOMIZE_FLAG_RACE_LIKE_CPP);
    assert!(first.first_login);
}

#[test]
fn raw_player_flags_not_passed_directly() {
    let flags = enum_character_flags_like_cpp(0x02, 0, 0, None, false);

    assert_eq!(flags.flags, 0);
}

#[test]
fn pvp_season_world_states_match_cpp_world_state_mgr() {
    // In-progress arena season 32 -> current(3191)=32, previous(3901)=31. Matches the
    // captured C++ INIT_WORLD_STATES (World.cpp:1363-1364). Existing ids stay untouched
    // and the 3191/3901 values are overridden in place (not duplicated).
    let mut states = vec![(3191, 0), (3901, 0), (1000, 5)];
    apply_pvp_season_world_states_like_cpp(&mut states, 32, true);
    assert_eq!(states, vec![(3191, 32), (3901, 31), (1000, 5)]);

    // Default (season not in progress): current=0, previous=season_id.
    let mut states = vec![(3191, 0), (3901, 0)];
    apply_pvp_season_world_states_like_cpp(&mut states, 32, false);
    assert_eq!(states, vec![(3191, 0), (3901, 32)]);

    // Absent ids are appended rather than dropped.
    let mut states: Vec<(i32, i32)> = Vec::new();
    apply_pvp_season_world_states_like_cpp(&mut states, 10, true);
    assert_eq!(states, vec![(3191, 10), (3901, 9)]);
}

#[test]
fn motd_split_preserves_cpp_empty_and_trailing_lines() {
    assert_eq!(
        motd_lines_like_cpp("first@@third@"),
        vec!["first", "", "third", ""]
    );
}

#[test]
fn invalid_homebind_repair_selects_cpp_create_mode_and_graveyard_order() {
    let normal = PlayerCreatePositionLikeCpp {
        map_id: 0,
        position: Position::new(-8_946.0, -246.0, 59.0, 0.0),
        transport_guid: None,
    };
    let npe = PlayerCreatePositionLikeCpp {
        map_id: 2_175,
        position: Position::new(1.0, 2.0, 3.0, 4.0),
        transport_guid: None,
    };
    let info = PlayerCreateInfoLikeCpp {
        create_position: normal,
        create_position_npe: Some(npe),
    };
    assert_eq!(
        first_login_creation_homebind_like_cpp(info, wow_data::PLAYER_CREATE_MODE_NORMAL_LIKE_CPP,),
        Some(CharacterLoginLocationLikeCpp {
            map_id: normal.map_id,
            bind_area_id: None,
            position: normal.position,
        })
    );
    assert_eq!(
        first_login_creation_homebind_like_cpp(info, wow_data::PLAYER_CREATE_MODE_NPE_LIKE_CPP,)
            .map(|homebind| homebind.position),
        Some(npe.position)
    );
    assert_eq!(
        first_login_creation_homebind_like_cpp(
            PlayerCreateInfoLikeCpp {
                create_position_npe: None,
                ..info
            },
            wow_data::PLAYER_CREATE_MODE_NPE_LIKE_CPP,
        )
        .map(|homebind| homebind.position),
        Some(normal.position),
        "C++ falls back to the normal class/race creation position when NPE data is invalid"
    );
    assert_eq!(
        first_login_creation_homebind_like_cpp(
            PlayerCreateInfoLikeCpp {
                create_position_npe: Some(PlayerCreatePositionLikeCpp {
                    transport_guid: Some(29),
                    ..npe
                }),
                ..info
            },
            wow_data::PLAYER_CREATE_MODE_NPE_LIKE_CPP,
        ),
        None,
        "C++ does not bind first-login transport offsets and falls through to graveyard"
    );

    assert_eq!(
        default_graveyard_safe_loc_ids_for_race_like_cpp(1),
        [Some(4), None]
    );
    assert_eq!(
        default_graveyard_safe_loc_ids_for_race_like_cpp(2),
        [Some(10), None]
    );
    assert_eq!(
        default_graveyard_safe_loc_ids_for_race_like_cpp(24),
        [Some(4), Some(3295)]
    );

    let area_store = wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 12,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: 0,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        },
        wow_data::AreaTableEntry {
            id: 13,
            continent_id: 0,
            parent_area_id: 12,
            area_bit: 0,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0x4000_0000,
        },
    ]);
    assert_eq!(
        zone_and_area_from_area_id_like_cpp(13, Some(&area_store)),
        (12, 13)
    );

    let scenario_garrison_store = wow_data::MapStore::from_entries([wow_data::MapEntry {
        id: 1_151,
        instance_type: wow_data::map::MAP_SCENARIO,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: wow_data::map::MAP_FLAG_GARRISON,
        flags2: 0,
    }]);
    assert!(!usable_character_homebind_like_cpp(
        CharacterLoginLocationLikeCpp {
            map_id: 1_151,
            bind_area_id: Some(12),
            position: Position::ZERO,
        },
        Some(&scenario_garrison_store),
        2,
    ));
}

#[test]
fn create_character_seeds_valid_cpp_rest_state_for_raf_roles() {
    assert_eq!(
        initial_character_rest_state_like_cpp(false, 0),
        REST_STATE_NORMAL_LIKE_CPP
    );
    assert_eq!(
        initial_character_rest_state_like_cpp(false, 7),
        REST_STATE_RAF_LINKED_LIKE_CPP
    );
    assert_eq!(
        initial_character_rest_state_like_cpp(true, 0),
        REST_STATE_RAF_LINKED_LIKE_CPP
    );
}

#[test]
fn default_character_power1_seeds_energy_classes_like_cpp() {
    assert_eq!(
        default_character_power1_like_cpp(4, 0),
        100,
        "C++ level-1 rogues enter with full base Energy, not zeroed mana"
    );
    assert_eq!(default_character_power1_like_cpp(5, 160), 160);
    assert_eq!(default_character_power1_like_cpp(1, 0), 0);
}

#[test]
fn start_positions_are_valid() {
    for race in [1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 22] {
        let (map, x, y, z, _o) = start_position(race);
        assert!(map >= 0, "Race {race} has invalid map");
        // Positions should be non-zero (except possibly orientation)
        assert!(
            x != 0.0 || y != 0.0 || z != 0.0,
            "Race {race} has zero position"
        );
    }
}

#[test]
fn display_ids_are_valid() {
    for race in [1, 2, 3, 4, 5, 6, 7, 8, 10, 11] {
        for sex in [0u8, 1] {
            let id = default_display_id(race, sex);
            assert!(id > 0, "Race {race} sex {sex} has zero display ID");
        }
    }
}

#[test]
fn start_zones_are_valid() {
    for race in [1, 2, 3, 4, 5, 6, 7, 8, 10, 11] {
        let zone = start_zone(race);
        assert!(zone > 0, "Race {race} has invalid zone");
    }
}

#[test]
fn parse_equipment_cache_empty() {
    let eq = parse_equipment_cache("");
    for slot in &eq {
        assert_eq!(slot.display_id, 0);
        assert_eq!(slot.inv_type, 0);
    }
}

#[test]
fn parse_equipment_cache_real_data() {
    // Real data from DB: first slot has inv_type=0, next few slots have gear
    let cache = "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 4 2470 0 0 0 20 33257 0 1 0";
    let eq = parse_equipment_cache(cache);
    // Slot 0: all zeros
    assert_eq!(eq[0].display_id, 0);
    // Slot 3: inv_type=4, display_id=2470
    assert_eq!(eq[3].inv_type, 4);
    assert_eq!(eq[3].display_id, 2470);
    // Slot 4: inv_type=20, display_id=33257, subclass=1
    assert_eq!(eq[4].inv_type, 20);
    assert_eq!(eq[4].display_id, 33257);
    assert_eq!(eq[4].subclass, 1);
}

#[test]
fn void_storage_login_context_preserves_cpp_field_five_bug() {
    let selected_context_column = ItemContext::Timewalking as u8;

    assert_eq!(
        void_storage_login_context_like_cpp(29, selected_context_column),
        29
    );
    assert_ne!(29, selected_context_column);
}

#[test]
fn battleground_login_fallback_prefers_valid_entry_point_then_homebind_like_cpp() {
    let map_store = wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 1,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        wow_data::MapEntry {
            id: 0,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]);
    let entry_point = CharacterLoginLocationLikeCpp {
        map_id: 1,
        bind_area_id: None,
        position: Position::new(10.0, 20.0, 30.0, 1.0),
    };
    let homebind = CharacterLoginLocationLikeCpp {
        map_id: 0,
        bind_area_id: Some(12),
        position: Position::new(-1.0, -2.0, 3.0, 0.0),
    };
    let bg_data = CharacterBattlegroundLoginDataLikeCpp { entry_point };

    assert!(usable_character_homebind_like_cpp(
        homebind,
        Some(&map_store),
        2,
    ));
    assert!(!usable_character_homebind_like_cpp(
        entry_point,
        Some(&map_store),
        2,
    ));

    assert_eq!(
        login_location_zone_area_like_cpp(entry_point, |map_id, position| {
            assert_eq!(map_id, 1);
            assert_eq!(position, entry_point.position);
            Ok((34, 56))
        })
        .unwrap(),
        (34, 56)
    );
    assert_eq!(
        login_location_zone_area_like_cpp(homebind, |map_id, position| {
            assert_eq!(map_id, 0);
            assert_eq!(position, homebind.position);
            Ok((78, 90))
        })
        .unwrap(),
        (78, 90)
    );
    let bind_update = login_bind_point_update_like_cpp(homebind);
    assert_eq!(bind_update.x, homebind.position.x);
    assert_eq!(bind_update.y, homebind.position.y);
    assert_eq!(bind_update.z, homebind.position.z);
    assert_eq!(bind_update.map_id, homebind.map_id);
    assert_eq!(bind_update.area_id, 12);

    assert_eq!(
        battleground_login_fallback_location_like_cpp(
            Some(bg_data),
            Some(homebind),
            Some(&map_store),
        ),
        Some(entry_point)
    );
    assert_eq!(
        battleground_login_fallback_location_like_cpp(
            Some(CharacterBattlegroundLoginDataLikeCpp {
                entry_point: CharacterLoginLocationLikeCpp {
                    map_id: u32::from(u16::MAX),
                    bind_area_id: None,
                    position: Position::ZERO,
                },
                ..bg_data
            }),
            Some(homebind),
            Some(&map_store),
        ),
        Some(homebind)
    );
    assert_eq!(
        battleground_login_fallback_location_like_cpp(
            None,
            Some(CharacterLoginLocationLikeCpp {
                position: Position::new(f32::NAN, 0.0, 0.0, 0.0),
                ..homebind
            }),
            Some(&map_store),
        ),
        None
    );
}

#[test]
fn restored_saved_health_preserves_dead_zero_like_cpp() {
    assert_eq!(restored_saved_health_like_cpp(Some(0), 110), 0);
}

#[test]
fn restored_saved_health_clamps_to_recomputed_max_like_cpp() {
    assert_eq!(restored_saved_health_like_cpp(Some(500), 110), 110);
    assert_eq!(restored_saved_health_like_cpp(Some(77), 110), 77);
}
