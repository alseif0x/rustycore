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

#[test]
fn death_knight_creation_spawns_level_55_in_acherus_map_609_like_cpp() {
    use crate::character_creation::{
        ACHERUS_MAP_ID_LIKE_CPP, ACHERUS_ZONE_ID_LIKE_CPP, CLASS_DEATH_KNIGHT_LIKE_CPP,
        is_valid_race_class_combination_like_cpp, start_level_for_class_like_cpp,
        start_position_for_race_class_like_cpp, start_zone_for_race_class_like_cpp,
    };

    assert_eq!(
        start_level_for_class_like_cpp(CLASS_DEATH_KNIGHT_LIKE_CPP),
        55
    );
    assert_eq!(start_level_for_class_like_cpp(1), 1);

    for race in [1u8, 2, 3, 4, 5, 6, 7, 8, 10, 11] {
        assert!(
            is_valid_race_class_combination_like_cpp(race, CLASS_DEATH_KNIGHT_LIKE_CPP),
            "race {race} must be allowed to create a Death Knight"
        );
        let (map_id, x, y, z, o) =
            start_position_for_race_class_like_cpp(race, CLASS_DEATH_KNIGHT_LIKE_CPP);
        assert_eq!(map_id, ACHERUS_MAP_ID_LIKE_CPP);
        assert_eq!(
            start_zone_for_race_class_like_cpp(race, CLASS_DEATH_KNIGHT_LIKE_CPP),
            ACHERUS_ZONE_ID_LIKE_CPP
        );
        assert!((2350.0..=2365.0).contains(&x), "unexpected DK x={x}");
        assert!((-5670.0..=-5655.0).contains(&y), "unexpected DK y={y}");
        assert!((420.0..=430.0).contains(&z), "unexpected DK z={z}");
        assert!(o > 3.0);
    }

    // Illegal WotLK 3.4.3 race/class combinations must be rejected.
    for (race, class) in [(7, 11), (5, 2), (1, 7), (2, 2), (10, 1), (6, 8), (99, 1)] {
        assert!(
            !is_valid_race_class_combination_like_cpp(race, class),
            "illegal (race={race}, class={class}) must be rejected"
        );
    }
}

#[test]
fn starting_items_include_hearthstone_bags_quiver_food_and_hunter_ammo_like_cpp() {
    use std::sync::Arc;
    use wow_core::{ObjectGuidGenerator, guid::HighGuid};
    use wow_data::character_progression::{
        CharacterLoadoutEntry, CharacterLoadoutItemEntry, CharacterLoadoutItemStore,
        CharacterLoadoutStore,
    };
    use wow_data::item::appearance::ItemAppearanceStore;
    use wow_data::item::modified_appearance::ItemModifiedAppearanceStore;
    use wow_data::item::stats::{ItemSparseTemplateEntry, ItemStatsStore};
    use wow_data::item::{ItemRecord, ItemStore};
    use wow_entities::{INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_START};
    use wow_world_core::session::CharacterCreationCatalogsLikeCpp;

    let mk_item = |id: u32, class_id: u8, subclass_id: u8, inventory_type: i8| ItemRecord {
        id,
        class_id,
        subclass_id,
        material: 0,
        inventory_type,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    };
    let mk_sparse =
        |inventory_type: i8, stackable: i32, vendor_stack_count: u32| ItemSparseTemplateEntry {
            flags: [0; 4],
            bag_family: 0,
            start_quest_id: 0,
            stackable,
            max_count: 0,
            lock_id: 0,
            required_reputation_rank: 0,
            sell_price: 0,
            buy_price: 0,
            vendor_stack_count,
            price_variance: 0.0,
            price_random_value: 0.0,
            max_durability: 0,
            other_faction_item_id: 0,
            content_tuning_id: 0,
            player_level_to_item_level_curve_id: 0,
            limit_category: 0,
            instance_bound: 0,
            zone_bound: [0; 2],
            required_reputation_faction: 0,
            allowable_class: -1,
            required_expansion: 0,
            bonding: 0,
            container_slots: if inventory_type == 18 || inventory_type == 27 {
                6
            } else {
                0
            },
            inventory_type,
        };

    // Orc Hunter (race=2, class=3): Hearthstone (6948), Light Quiver (2101),
    // Starter Bag (4496), Tough Jerky food (117), Rough Arrow ammo (2512),
    // Melee Axe (12282), and Worn Shortbow (2504).
    let items = ItemStore::from_records([
        mk_item(6948, 15, 0, 0),  // Hearthstone (NonEquip)
        mk_item(2101, 11, 2, 27), // Light Quiver (Quiver)
        mk_item(4496, 1, 0, 18),  // Small Brown Pouch (Bag)
        mk_item(117, 0, 5, 0),    // Tough Jerky (Consumable Food, NonEquip)
        mk_item(2512, 6, 2, 24),  // Rough Arrow (Ammo)
        mk_item(12282, 2, 0, 13), // Worn Battleaxe (Weapon)
        mk_item(2504, 2, 2, 15),  // Worn Shortbow (Ranged)
    ]);
    let item_stats = ItemStatsStore::from_sparse_templates([
        (6948, mk_sparse(0, 1, 1)),
        (2101, mk_sparse(27, 1, 1)),
        (4496, mk_sparse(18, 1, 1)),
        (117, mk_sparse(0, 20, 1)),
        (2512, mk_sparse(24, 1000, 200)),
        (12282, mk_sparse(13, 1, 1)),
        (2504, mk_sparse(15, 1, 1)),
    ]);
    let catalogs = CharacterCreationCatalogsLikeCpp {
        loadouts: Arc::new(CharacterLoadoutStore::from_entries([
            CharacterLoadoutEntry {
                id: 77,
                race_mask: 1i64 << 1, // Orc (race 2)
                chr_class_id: 3,      // Hunter
                purpose: 9,
                item_context: 0,
            },
        ])),
        loadout_items: Arc::new(CharacterLoadoutItemStore::from_entries([
            CharacterLoadoutItemEntry {
                id: 1,
                character_loadout_id: 77,
                item_id: 12282,
            },
            CharacterLoadoutItemEntry {
                id: 2,
                character_loadout_id: 77,
                item_id: 2504,
            },
            CharacterLoadoutItemEntry {
                id: 3,
                character_loadout_id: 77,
                item_id: 2101,
            },
            CharacterLoadoutItemEntry {
                id: 4,
                character_loadout_id: 77,
                item_id: 4496,
            },
            CharacterLoadoutItemEntry {
                id: 5,
                character_loadout_id: 77,
                item_id: 117,
            },
            CharacterLoadoutItemEntry {
                id: 6,
                character_loadout_id: 77,
                item_id: 2512,
            },
        ])),
        items: Arc::new(items),
        item_stats: Arc::new(item_stats),
        modified_appearances: Arc::new(ItemModifiedAppearanceStore::from_entries([])),
        appearances: Arc::new(ItemAppearanceStore::from_entries([])),
    };

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 50_000);
    let starting = crate::character_handler_families::build_starting_items_like_cpp(
        &catalogs, 2, 3, &item_gen,
    );

    let find = |entry: u32| starting.iter().find(|item| item.item_entry == entry);
    // Melee weapon in mainhand (15), bow in ranged (17)
    assert_eq!(find(12282).map(|i| i.slot), Some(15));
    assert_eq!(find(2504).map(|i| i.slot), Some(17));
    // Quiver & Bag equipped in bag slots 30 and 31
    assert_eq!(find(2101).map(|i| i.slot), Some(INVENTORY_SLOT_BAG_START));
    assert_eq!(
        find(4496).map(|i| i.slot),
        Some(INVENTORY_SLOT_BAG_START + 1)
    );
    // Food, Ammo (200 arrows!), and synthesized Hearthstone (6948) in backpack slots 35..
    let food = find(117).expect("starting food must be present");
    assert!(food.slot >= INVENTORY_SLOT_ITEM_START);
    assert_eq!(food.count, 4);
    let ammo = find(2512).expect("Hunter starting arrows must be present");
    assert!(ammo.slot >= INVENTORY_SLOT_ITEM_START);
    assert_eq!(ammo.count, 200);
    let hearthstone = find(6948).expect("Hearthstone 6948 must be present");
    assert!(hearthstone.slot >= INVENTORY_SLOT_ITEM_START);
    assert_eq!(hearthstone.count, 1);
}
