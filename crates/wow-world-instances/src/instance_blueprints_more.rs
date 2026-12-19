// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.34 remaining 19 concrete WotLK 3.4.3 dungeon & raid
//! `InstanceScript` blueprints completing 100% of all 25 WotLK instances
//! (L15 / #48). Every header, boss count, `DungeonEncounterID`, and `DoorData`
//! binding is transcribed verbatim from `/home/server/woltk-trinity-legacy`.

use crate::instance_blueprints::build_from_table_like_cpp;
use crate::instance_script::{EncounterDoorBehaviorLikeCpp, InstanceScriptStateLikeCpp};

pub const INSTANCE_MAP_ONYXIAS_LAIR_LIKE_CPP: u16 = 249;
pub const INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP: u16 = 575;
pub const INSTANCE_MAP_THE_OCULUS_LIKE_CPP: u16 = 578;
pub const INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP: u16 = 595;
pub const INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP: u16 = 599;
pub const INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP: u16 = 600;
pub const INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP: u16 = 601;
pub const INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP: u16 = 602;
pub const INSTANCE_MAP_GUNDRAK_LIKE_CPP: u16 = 604;
pub const INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP: u16 = 608;
pub const INSTANCE_MAP_OBSIDIAN_SANCTUM_LIKE_CPP: u16 = 615;
pub const INSTANCE_MAP_EYE_OF_ETERNITY_LIKE_CPP: u16 = 616;
pub const INSTANCE_MAP_AHNKAHET_LIKE_CPP: u16 = 619;
pub const INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP: u16 = 624;
pub const INSTANCE_MAP_FORGE_OF_SOULS_LIKE_CPP: u16 = 632;
pub const INSTANCE_MAP_TRIAL_OF_THE_CHAMPION_LIKE_CPP: u16 = 650;
pub const INSTANCE_MAP_PIT_OF_SARON_LIKE_CPP: u16 = 658;
pub const INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP: u16 = 668;
pub const INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP: u16 = 724;

pub(crate) fn create_remaining_wotlk_instance_script_like_cpp(
    map_id: u16,
    instance_id: u32,
) -> Option<InstanceScriptStateLikeCpp> {
    use EncounterDoorBehaviorLikeCpp::{
        OpenWhenDone as Done, OpenWhenNotInProgress as NotInProg,
    };
    match map_id {
        // Onyxia's Lair (249) — instance_onyxias_lair.cpp / onyxias_lair.h
        INSTANCE_MAP_ONYXIAS_LAIR_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"OL",
            1,
            &[(0, 1084)],
            &[],
        )),
        // Utgarde Pinnacle (575) — instance_utgarde_pinnacle.cpp
        INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"UP",
            4,
            &[(0, 2030), (1, 2027), (2, 2029), (3, 2028)],
            &[(192_173, 2, Done), (192_174, 3, Done)],
        )),
        // The Oculus (578) — instance_oculus.cpp (`DungeonEncounterData` multi-difficulty IDs)
        INSTANCE_MAP_THE_OCULUS_LIKE_CPP => {
            let mut script = build_from_table_like_cpp(
                map_id,
                instance_id,
                b"OC",
                4,
                &[],
                &[(193_995, 0, Done)],
            );
            script.bind_dungeon_encounters_like_cpp(0, [528, 529, 2016, 0]);
            script.bind_dungeon_encounters_like_cpp(1, [530, 531, 2015, 0]);
            script.bind_dungeon_encounters_like_cpp(2, [532, 533, 2014, 0]);
            script.bind_dungeon_encounters_like_cpp(3, [534, 535, 2013, 0]);
            Some(script)
        }
        // The Culling of Stratholme (595) — instance_culling_of_stratholme.cpp
        INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"CS",
            5,
            &[(0, 2002), (1, 2004), (2, 2003), (3, 2005)],
            &[(187_723, 3, NotInProg), (191_788, 3, Done)],
        )),
        // Halls of Stone (599) — instance_halls_of_stone.cpp
        INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"HOS",
            4,
            &[(0, 1994), (1, 1996), (2, 1995), (3, 1998)],
            &[(191_296, 2, Done)],
        )),
        // Drak'Tharon Keep (600) — instance_drak_tharon_keep.cpp
        INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"DTK",
            4,
            &[(0, 1974), (1, 1976), (2, 1977), (3, 1975)],
            &[],
        )),
        // Azjol-Nerub (601) — instance_azjol_nerub.cpp
        INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"AN",
            3,
            &[(0, 1971), (1, 1972), (2, 1973)],
            &[
                (192_395, 0, Done),
                (192_396, 2, NotInProg),
                (192_397, 2, NotInProg),
                (192_398, 2, NotInProg),
            ],
        )),
        // Halls of Lightning (602) — instance_halls_of_lightning.cpp
        INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"HOL",
            4,
            &[(0, 1987), (1, 1985), (2, 1984), (3, 1986)],
            &[(191_325, 1, Done), (191_326, 2, Done), (191_324, 3, Done)],
        )),
        // Gundrak (604) — instance_gundrak.cpp
        INSTANCE_MAP_GUNDRAK_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"GD",
            5,
            &[(0, 1978), (1, 1983), (2, 1980), (3, 1981), (4, 1988)],
            &[
                (193_208, 3, Done),
                (193_209, 3, Done),
                (192_568, 3, NotInProg),
                (192_632, 2, Done),
                (192_569, 4, Done),
            ],
        )),
        // The Violet Hold (608) — instance_violet_hold.cpp (`EncounterCount = 3 + 6`)
        INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"VH",
            9,
            &[(0, 2019), (1, 2018), (2, 2020)],
            &[],
        )),
        // The Obsidian Sanctum (615) — instance_obsidian_sanctum.cpp
        INSTANCE_MAP_OBSIDIAN_SANCTUM_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"OS",
            5,
            &[(0, 1090), (1, 1092), (2, 1091), (3, 1093)],
            &[],
        )),
        // The Eye of Eternity (616) — instance_eye_of_eternity.cpp
        INSTANCE_MAP_EYE_OF_ETERNITY_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"EOE",
            1,
            &[(0, 1094)],
            &[],
        )),
        // Ahn'kahet: The Old Kingdom (619) — instance_ahnkahet.cpp
        INSTANCE_MAP_AHNKAHET_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"AK",
            5,
            &[(0, 1969), (1, 1966), (2, 1967), (3, 1989), (4, 1968)],
            &[(192_236, 1, Done)],
        )),
        // Vault of Archavon (624) — instance_vault_of_archavon.cpp / vault_of_archavon.h
        INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"VA",
            4,
            &[(0, 1126), (1, 1127), (2, 1128), (3, 1129)],
            &[],
        )),
        // The Forge of Souls (632) — instance_forge_of_souls.cpp
        INSTANCE_MAP_FORGE_OF_SOULS_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"FOS",
            2,
            &[(0, 2006), (1, 2007)],
            &[],
        )),
        // Trial of the Champion (650) — instance_trial_of_the_champion.cpp
        INSTANCE_MAP_TRIAL_OF_THE_CHAMPION_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"TCv0.1",
            4,
            &[(0, 2022), (1, 2023), (2, 2023), (3, 2021)],
            &[],
        )),
        // Pit of Saron (658) — instance_pit_of_saron.cpp
        INSTANCE_MAP_PIT_OF_SARON_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"POS",
            3,
            &[(0, 1999), (1, 2001), (2, 2000)],
            &[],
        )),
        // Halls of Reflection (668) — instance_halls_of_reflection.cpp
        INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"HOR",
            3,
            &[(0, 1992), (1, 1993), (2, 1990)],
            &[],
        )),
        // The Ruby Sanctum (724) — instance_ruby_sanctum.cpp
        INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"RS",
            4,
            &[(0, 1147), (1, 1148), (2, 1149), (3, 1150)],
            &[
                (203_005, 0, Done),
                (203_006, 0, Done),
                (203_006, 2, Done),
                (203_006, 1, NotInProg),
                (203_007, 3, NotInProg),
                (203_624, 3, NotInProg),
            ],
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance_blueprints::{
        create_wotlk_instance_script_like_cpp, instance_script_register_for_map_like_cpp,
        supported_wotlk_instance_blueprint_maps_like_cpp,
    };
    use crate::instance_script::{
        EncounterStateLikeCpp, instance_script_clear_like_cpp,
        instance_script_register_door_on_map_like_cpp,
        instance_script_set_boss_state_on_map_like_cpp,
    };
    use wow_core::{ObjectGuid, Position};
    use wow_entities::{GameObject, GoState, MapObjectRecord};
    use wow_map::Map;

    #[test]
    fn all_25_wotlk_instances_construct_and_roundtrip_save_data() {
        let maps = supported_wotlk_instance_blueprint_maps_like_cpp();
        assert_eq!(maps.len(), 25);
        for &map_id in maps {
            let mut script = create_wotlk_instance_script_like_cpp(map_id, u32::from(map_id) + 1000)
                .unwrap_or_else(|| panic!("missing blueprint for map {map_id}"));
            assert!(!script.bosses.is_empty(), "map {map_id} has 0 bosses");
            assert!(!script.header.is_empty(), "map {map_id} has empty header");
            script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::Done);
            let saved = script.serialize_save_data_like_cpp();
            let mut reloaded =
                create_wotlk_instance_script_like_cpp(map_id, u32::from(map_id) + 2000).unwrap();
            assert!(reloaded.load_save_data_like_cpp(&saved), "reload failed for map {map_id}");
            assert_eq!(reloaded.boss_state_like_cpp(0), EncounterStateLikeCpp::Done);
        }
    }

    #[test]
    fn ruby_sanctum_conjunction_door_updates_live_map_gameobject_state() {
        let map_id = INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP;
        let instance_id = 72499;
        assert!(instance_script_register_for_map_like_cpp(map_id, instance_id));

        let mut map = Map::new(u32::from(map_id), instance_id, Default::default(), 300_000);
        // Flame Walls (203006) requires Baltharus (0) Done && Saviana (2) Done && Zarithrian (1) !InProgress.
        let door_guid = ObjectGuid::create_gameobject_like_cpp(1, map_id, 203_006, 9001);
        let mut door_go = GameObject::new();
        door_go.world_mut().object_mut().create(door_guid);
        door_go.world_mut().object_mut().set_entry(203_006);
        let _ = door_go.world_mut().set_map(u32::from(map_id), instance_id);
        door_go
            .world_mut()
            .relocate(Position::new(3150.0, 530.0, 72.0, 0.0));
        door_go.set_go_state(GoState::Ready);
        map.add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_game_object(door_go).expect("door"),
        )
        .expect("add door");

        // Initial registration syncs door to Ready (closed).
        assert_eq!(
            instance_script_register_door_on_map_like_cpp(
                &mut map,
                map_id,
                instance_id,
                203_006,
                door_guid
            ),
            Some(false)
        );
        assert_eq!(
            map.get_typed_game_object(door_guid)
                .unwrap()
                .data()
                .state,
            GoState::Ready as i8
        );

        // Defeating Baltharus (0) alone leaves Flame Walls closed.
        let (_, updated0) = instance_script_set_boss_state_on_map_like_cpp(
            &mut map,
            map_id,
            instance_id,
            0,
            EncounterStateLikeCpp::Done,
        )
        .unwrap();
        assert_eq!(updated0, 1);
        assert_eq!(
            map.get_typed_game_object(door_guid)
                .unwrap()
                .data()
                .state,
            GoState::Ready as i8
        );

        // Defeating Saviana (2) opens Flame Walls (GoState::Active) on the live Map!
        let (out2, updated2) = instance_script_set_boss_state_on_map_like_cpp(
            &mut map,
            map_id,
            instance_id,
            2,
            EncounterStateLikeCpp::Done,
        )
        .unwrap();
        assert_eq!(out2.dungeon_encounter_completed, Some(1149));
        assert_eq!(updated2, 1);
        assert_eq!(
            map.get_typed_game_object(door_guid)
                .unwrap()
                .data()
                .state,
            GoState::Active as i8
        );

        // Pulling General Zarithrian (1) closes Flame Walls again (GoState::Ready).
        let _ = instance_script_set_boss_state_on_map_like_cpp(
            &mut map,
            map_id,
            instance_id,
            1,
            EncounterStateLikeCpp::InProgress,
        );
        assert_eq!(
            map.get_typed_game_object(door_guid)
                .unwrap()
                .data()
                .state,
            GoState::Ready as i8
        );

        instance_script_clear_like_cpp(map_id, instance_id);
    }
}
