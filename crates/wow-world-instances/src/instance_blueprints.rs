// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.33 concrete WotLK 3.4.3 dungeon & raid `InstanceScript`
//! blueprints (`Utgarde Keep`, `The Nexus`, `Naxxramas`, `Ulduar`,
//! `Trial of the Crusader`, and `Icecrown Citadel`, L15 / #48).
//!
//! Every header, boss count, `DungeonEncounterID`, and `DoorData` binding is
//! transcribed verbatim from `/home/server/woltk-trinity-legacy/src/server/scripts/Northrend/`.

use crate::instance_blueprints_more::{
    INSTANCE_MAP_AHNKAHET_LIKE_CPP, INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP,
    INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP, INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP,
    INSTANCE_MAP_EYE_OF_ETERNITY_LIKE_CPP, INSTANCE_MAP_FORGE_OF_SOULS_LIKE_CPP,
    INSTANCE_MAP_GUNDRAK_LIKE_CPP, INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP,
    INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP, INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP,
    INSTANCE_MAP_OBSIDIAN_SANCTUM_LIKE_CPP, INSTANCE_MAP_ONYXIAS_LAIR_LIKE_CPP,
    INSTANCE_MAP_PIT_OF_SARON_LIKE_CPP, INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP,
    INSTANCE_MAP_THE_OCULUS_LIKE_CPP, INSTANCE_MAP_TRIAL_OF_THE_CHAMPION_LIKE_CPP,
    INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP, INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP,
    INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP, create_remaining_wotlk_instance_script_like_cpp,
};
use crate::instance_script::{
    EncounterDoorBehaviorLikeCpp, InstanceDoorRuleLikeCpp, InstanceScriptStateLikeCpp,
    instance_script_ensure_registered_like_cpp,
};

/// Canonical WotLK 3.4.3 dungeon and raid map IDs with concrete `InstanceScript` blueprints.
pub const INSTANCE_MAP_NAXXRAMAS_LIKE_CPP: u16 = 533;
pub const INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP: u16 = 574;
pub const INSTANCE_MAP_THE_NEXUS_LIKE_CPP: u16 = 576;
pub const INSTANCE_MAP_ULDUAR_LIKE_CPP: u16 = 603;
pub const INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP: u16 = 631;
pub const INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP: u16 = 649;

const SUPPORTED_MAPS: &[u16] = &[
    INSTANCE_MAP_ONYXIAS_LAIR_LIKE_CPP,
    INSTANCE_MAP_NAXXRAMAS_LIKE_CPP,
    INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
    INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP,
    INSTANCE_MAP_THE_NEXUS_LIKE_CPP,
    INSTANCE_MAP_THE_OCULUS_LIKE_CPP,
    INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP,
    INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP,
    INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP,
    INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP,
    INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP,
    INSTANCE_MAP_ULDUAR_LIKE_CPP,
    INSTANCE_MAP_GUNDRAK_LIKE_CPP,
    INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP,
    INSTANCE_MAP_OBSIDIAN_SANCTUM_LIKE_CPP,
    INSTANCE_MAP_EYE_OF_ETERNITY_LIKE_CPP,
    INSTANCE_MAP_AHNKAHET_LIKE_CPP,
    INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP,
    INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
    INSTANCE_MAP_FORGE_OF_SOULS_LIKE_CPP,
    INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
    INSTANCE_MAP_TRIAL_OF_THE_CHAMPION_LIKE_CPP,
    INSTANCE_MAP_PIT_OF_SARON_LIKE_CPP,
    INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP,
    INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP,
];

#[must_use]
pub const fn supported_wotlk_instance_blueprint_maps_like_cpp() -> &'static [u16] {
    SUPPORTED_MAPS
}

pub(crate) fn build_from_table_like_cpp(
    map_id: u16,
    instance_id: u32,
    header: &[u8],
    boss_count: usize,
    encounters: &[(u32, u32)],
    doors: &[(u32, u32, EncounterDoorBehaviorLikeCpp)],
) -> InstanceScriptStateLikeCpp {
    let mut script =
        InstanceScriptStateLikeCpp::new_with_headers_like_cpp(map_id, instance_id, header, boss_count);
    for &(boss_id, encounter_id) in encounters {
        script.bind_dungeon_encounter_like_cpp(boss_id, encounter_id);
    }
    for &(go_entry, boss_id, behavior) in doors {
        script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
            go_entry,
            boss_id,
            behavior,
        });
    }
    script
}

/// Construct a concrete WotLK 3.4.3 `InstanceScriptStateLikeCpp` for `map_id`, if supported.
#[must_use]
pub fn create_wotlk_instance_script_like_cpp(
    map_id: u16,
    instance_id: u32,
) -> Option<InstanceScriptStateLikeCpp> {
    use EncounterDoorBehaviorLikeCpp::{
        OpenWhenDone as Done, OpenWhenInProgress as InProg, OpenWhenNotInProgress as NotInProg,
    };
    match map_id {
        // Utgarde Keep (574) — instance_utgarde_keep.cpp / utgarde_keep.h
        INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"UK",
            3,
            &[(0, 2026), (1, 2024), (2, 2025)],
            &[(186_756, 2, Done), (186_694, 2, Done)],
        )),
        // The Nexus (576) — instance_nexus.cpp / nexus.h (`DungeonEncounterData` multi-difficulty IDs)
        INSTANCE_MAP_THE_NEXUS_LIKE_CPP => {
            let mut script = build_from_table_like_cpp(
                map_id,
                instance_id,
                b"NEX",
                5,
                &[(0, 519)],
                &[],
            );
            script.bind_dungeon_encounters_like_cpp(1, [520, 521, 2010, 0]);
            script.bind_dungeon_encounters_like_cpp(2, [522, 523, 2009, 0]);
            script.bind_dungeon_encounters_like_cpp(3, [524, 525, 2012, 0]);
            script.bind_dungeon_encounters_like_cpp(4, [526, 527, 2011, 0]);
            Some(script)
        }
        // Naxxramas (533) — instance_naxxramas.cpp / naxxramas.h
        INSTANCE_MAP_NAXXRAMAS_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"NAX",
            15,
            &[
                (0, 1107),  // Anub'Rekhan
                (1, 1110),  // Grand Widow Faerlina
                (2, 1116),  // Maexxna
                (3, 1117),  // Noth the Plaguebringer
                (4, 1112),  // Heigan the Unclean
                (5, 1115),  // Loatheb
                (6, 1118),  // Patchwerk
                (7, 1111),  // Grobbulus
                (8, 1108),  // Gluth
                (9, 1120),  // Thaddius
                (10, 1113), // Instructor Razuvious
                (11, 1109), // Gothik the Harvester
                (12, 1121), // The Four Horsemen
                (13, 1119), // Sapphiron
                (14, 1114), // Kel'Thuzad
            ],
            &[
                (181_126, 0, NotInProg),
                (181_195, 0, Done),
                (194_022, 1, Done),
                (181_209, 1, Done),
                (181_209, 2, NotInProg),
                (181_200, 3, NotInProg),
                (181_201, 3, Done),
                (181_202, 3, Done),
                (181_202, 4, NotInProg),
                (181_203, 4, Done),
                (181_241, 4, Done),
                (181_241, 5, NotInProg),
                (181_123, 6, Done),
                (181_123, 7, NotInProg),
                (181_120, 8, Done),
                (181_121, 8, Done),
                (181_121, 9, NotInProg),
                (181_124, 10, Done),
                (181_124, 11, NotInProg),
                (181_125, 11, Done),
                (181_119, 11, Done),
                (181_170, 11, NotInProg),
                (181_119, 12, NotInProg),
                (181_225, 13, Done),
                (181_228, 14, NotInProg),
                (181_212, 2, Done),
                (181_233, 2, Done),
                (181_211, 5, Done),
                (181_231, 5, Done),
                (181_210, 12, Done),
                (181_230, 12, Done),
                (181_213, 9, Done),
                (181_232, 9, Done),
            ],
        )),
        // Ulduar (603) — instance_ulduar.cpp / ulduar.h
        INSTANCE_MAP_ULDUAR_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"UU",
            17,
            &[
                (0, 1132),  // Flame Leviathan
                (1, 1136),  // Ignis the Furnace Master
                (2, 1139),  // Razorscale
                (3, 1142),  // XT-002 Deconstructor
                (4, 1140),  // Assembly of Iron
                (5, 1137),  // Kologarn
                (6, 1131),  // Auriaya
                (7, 1135),  // Hodir
                (8, 1141),  // Thorim
                (9, 1133),  // Freya
                (10, 1138), // Mimiron
                (11, 1134), // General Vezax
                (12, 1143), // Yogg-Saron
                (13, 1130), // Algalon the Observer
                (14, 1164), // Elder Brightleaf
                (15, 1165), // Elder Ironbranch
                (16, 1166), // Elder Stonebark
            ],
            &[
                (194_905, 0, NotInProg),
                (194_631, 3, NotInProg),
                (194_554, 4, NotInProg),
                (194_556, 4, Done),
                (194_442, 7, NotInProg),
                (194_634, 7, Done),
                (194_441, 7, Done),
                (194_774, 10, NotInProg),
                (194_775, 10, NotInProg),
                (194_776, 10, NotInProg),
                (194_559, 8, NotInProg),
                // Ancient Gate of the Keepers requires all 4 Keepers Done:
                (194_255, 7, Done),
                (194_255, 10, Done),
                (194_255, 8, Done),
                (194_255, 9, Done),
                (194_750, 11, Done),
                (194_773, 12, NotInProg),
                (194_910, 13, NotInProg),
                (194_715, 13, NotInProg),
                (194_716, 13, InProg),
                (194_148, 13, InProg),
                (194_253, 13, InProg),
            ],
        )),
        // Trial of the Crusader (649) — instance_trial_of_the_crusader.cpp / trial_of_the_crusader.h
        INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"TCR",
            6,
            &[
                (0, 1088), // Northrend Beasts
                (1, 1087), // Lord Jaraxxus
                (2, 1086), // Faction Champions
                (3, 1089), // Twin Val'kyr
                (5, 1085), // Anub'arak (index 4 = Lich King floor break event)
            ],
            &[
                (195_648, 0, NotInProg),
                (195_648, 1, NotInProg),
                (195_648, 2, NotInProg),
                (195_648, 3, NotInProg),
                (195_648, 4, NotInProg),
                (195_485, 5, NotInProg),
            ],
        )),
        // Icecrown Citadel (631) — instance_icecrown_citadel.cpp / icecrown_citadel.h
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP => Some(build_from_table_like_cpp(
            map_id,
            instance_id,
            b"ICCv1",
            13,
            &[
                (0, 1101),  // Lord Marrowgar
                (1, 1100),  // Lady Deathwhisper
                (2, 1099),  // Icecrown Gunship Battle
                (3, 1096),  // Deathbringer Saurfang
                (4, 1097),  // Festergut
                (5, 1104),  // Rotface
                (6, 1102),  // Professor Putricide
                (7, 1095),  // Blood Prince Council
                (8, 1103),  // Blood-Queen Lana'thel
                (9, 1098),  // Valithria Dreamwalker
                (10, 1105), // Sindragosa
                (11, 1106), // The Lich King (index 12 = Sister Svalna)
            ],
            &[
                (201_857, 0, NotInProg),
                (201_911, 0, Done),
                (201_910, 0, Done),
                (201_563, 1, NotInProg),
                (201_825, 3, Done),
                (201_371, 4, NotInProg),
                (201_370, 5, NotInProg),
                (201_372, 6, NotInProg),
                (201_376, 7, NotInProg),
                (201_378, 7, Done),
                (201_377, 7, Done),
                (201_746, 8, NotInProg),
                (201_755, 8, Done),
                (201_375, 12, Done),
                (201_375, 9, NotInProg),
                (201_374, 9, Done),
                (201_380, 9, InProg),
                (201_381, 9, InProg),
                (201_382, 9, InProg),
                (201_383, 9, InProg),
                (201_373, 10, NotInProg),
                (201_369, 10, Done),
                (201_379, 10, Done),
                (202_396, 10, NotInProg),
            ],
        )),
        other => create_remaining_wotlk_instance_script_like_cpp(other, instance_id),
    }
}

/// Instantiate and register a concrete WotLK 3.4.3 `InstanceScript` in the live registry
/// if not already registered for `(map_id, instance_id)`.
/// Returns `true` if `map_id` has a supported blueprint.
pub fn instance_script_register_for_map_like_cpp(map_id: u16, instance_id: u32) -> bool {
    let Some(script) = create_wotlk_instance_script_like_cpp(map_id, instance_id) else {
        return false;
    };
    let _ = instance_script_ensure_registered_like_cpp(script);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance_script::{
        EncounterStateLikeCpp, instance_script_clear_like_cpp,
        instance_script_completed_encounters_mask_like_cpp, instance_script_set_boss_state_like_cpp,
    };

    #[test]
    fn ulduar_ancient_gate_of_the_keepers_requires_all_four_keepers_done() {
        let mut uld = create_wotlk_instance_script_like_cpp(INSTANCE_MAP_ULDUAR_LIKE_CPP, 60301)
            .expect("Ulduar blueprint");
        assert_eq!(uld.bosses.len(), 17);
        assert_eq!(uld.header, b"UU");
        // Ancient Gate of the Keepers (194255) starts closed.
        assert_eq!(uld.is_door_open_like_cpp(194_255), Some(false));

        for keeper in [7u32, 8, 9] {
            let out = uld.set_boss_state_like_cpp(keeper, EncounterStateLikeCpp::Done);
            assert!(out.transitioned);
            assert_eq!(uld.is_door_open_like_cpp(194_255), Some(false));
        }
        // 4th keeper (Mimiron = 10, encounter 1138) opens the Ancient Gate!
        let out = uld.set_boss_state_like_cpp(10, EncounterStateLikeCpp::Done);
        assert_eq!(out.dungeon_encounter_completed, Some(1138));
        assert_eq!(uld.is_door_open_like_cpp(194_255), Some(true));
    }

    #[test]
    fn icc_naxx_toc_uk_and_nexus_blueprints_preserve_cpp_headers_doors_and_save_load() {
        // ICC: 5-byte header "ICCv1", Sister Svalna (12) + Valithria (9) conjunction door 201375.
        let mut icc =
            create_wotlk_instance_script_like_cpp(INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, 63101)
                .expect("ICC blueprint");
        assert_eq!(icc.bosses.len(), 13);
        assert_eq!(icc.is_door_open_like_cpp(201_375), Some(false));
        icc.set_boss_state_like_cpp(12, EncounterStateLikeCpp::Done);
        assert_eq!(icc.is_door_open_like_cpp(201_375), Some(true));
        icc.set_boss_state_like_cpp(9, EncounterStateLikeCpp::InProgress);
        assert_eq!(icc.is_door_open_like_cpp(201_375), Some(false));
        let lich_king = icc.set_boss_state_like_cpp(11, EncounterStateLikeCpp::Done);
        assert_eq!(lich_king.dungeon_encounter_completed, Some(1106));

        let saved = icc.serialize_save_data_like_cpp();
        assert!(saved.starts_with("I C C v 1 "));
        let mut icc_restored =
            create_wotlk_instance_script_like_cpp(INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, 63102)
                .expect("ICC blueprint");
        assert!(icc_restored.load_save_data_like_cpp(&saved));
        assert_eq!(
            icc_restored.boss_state_like_cpp(11),
            EncounterStateLikeCpp::Done
        );
        // InProgress boss (Valithria=9) resets to NotStarted on reload like C++.
        assert_eq!(
            icc_restored.boss_state_like_cpp(9),
            EncounterStateLikeCpp::NotStarted
        );

        // Naxxramas: 15 bosses, header "NAX", Maexxna room door 181209 (Faerlina Done && Maexxna !InProgress).
        let mut nax =
            create_wotlk_instance_script_like_cpp(INSTANCE_MAP_NAXXRAMAS_LIKE_CPP, 53301)
                .expect("Naxx blueprint");
        assert_eq!(nax.bosses.len(), 15);
        assert_eq!(nax.is_door_open_like_cpp(181_209), Some(false));
        nax.set_boss_state_like_cpp(1, EncounterStateLikeCpp::Done);
        assert_eq!(nax.is_door_open_like_cpp(181_209), Some(true));
        nax.set_boss_state_like_cpp(2, EncounterStateLikeCpp::InProgress);
        assert_eq!(nax.is_door_open_like_cpp(181_209), Some(false));

        // ToC: East Portcullis (195648) starts open and closes during any Coliseum fight.
        let mut toc = create_wotlk_instance_script_like_cpp(
            INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
            64901,
        )
        .expect("ToC blueprint");
        assert_eq!(toc.is_door_open_like_cpp(195_648), Some(true));
        toc.set_boss_state_like_cpp(2, EncounterStateLikeCpp::InProgress);
        assert_eq!(toc.is_door_open_like_cpp(195_648), Some(false));

        // Registry factory helper for Utgarde Keep (574) & The Nexus (576).
        assert!(instance_script_register_for_map_like_cpp(
            INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
            57499
        ));
        let ingvar = instance_script_set_boss_state_like_cpp(
            INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
            57499,
            2,
            EncounterStateLikeCpp::Done,
        )
        .expect("UK registered");
        assert_eq!(ingvar.dungeon_encounter_completed, Some(2025));
        assert_eq!(ingvar.door_states, vec![(186_756, true), (186_694, true)]);
        assert_eq!(
            instance_script_completed_encounters_mask_like_cpp(
                INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
                57499
            ),
            1 << 2
        );
        instance_script_clear_like_cpp(INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP, 57499);
        assert!(create_wotlk_instance_script_like_cpp(INSTANCE_MAP_THE_NEXUS_LIKE_CPP, 57601).is_some());
        assert!(create_wotlk_instance_script_like_cpp(0, 1).is_none());
    }
}
