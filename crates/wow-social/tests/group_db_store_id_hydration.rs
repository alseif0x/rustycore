// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Verifies that startup hydration of gapped `groups.guid` rows advances
//! `NEXT_GROUP_DB_STORE_ID` past the highest loaded ID so new groups never collide.

use std::collections::BTreeMap;

use wow_core::ObjectGuid;
use wow_social::group::{
    DIFFICULTY_10_N_LIKE_CPP, DIFFICULTY_NORMAL_LIKE_CPP, DIFFICULTY_NORMAL_RAID_LIKE_CPP,
    EMPTY_TARGET_ICON_RAW_LIKE_CPP, GroupDbRowLikeCpp, GroupDifficultyValidatorLikeCpp, GroupInfo,
    GroupMemberCharacterLikeCpp, GroupRegistry, ITEM_QUALITY_UNCOMMON_LIKE_CPP,
    TARGET_ICONS_COUNT_LIKE_CPP, get_group_by_db_store_id_like_cpp,
    load_groups_from_db_rows_like_cpp,
};
use wow_social::group_loot::LOOT_METHOD_GROUP_LIKE_CPP;

struct IdentityDifficultyValidator;

impl GroupDifficultyValidatorLikeCpp for IdentityDifficultyValidator {
    fn check_loaded_dungeon_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        difficulty
    }

    fn check_loaded_raid_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        difficulty
    }

    fn check_loaded_legacy_raid_difficulty_id_like_cpp(&self, difficulty: u32) -> u32 {
        difficulty
    }
}

fn group_row(leader_guid_low: u64, db_store_id: u32) -> GroupDbRowLikeCpp {
    GroupDbRowLikeCpp {
        leader_guid_low,
        loot_method: LOOT_METHOD_GROUP_LIKE_CPP,
        looter_guid_low: leader_guid_low,
        loot_threshold: ITEM_QUALITY_UNCOMMON_LIKE_CPP,
        target_icons: [EMPTY_TARGET_ICON_RAW_LIKE_CPP; TARGET_ICONS_COUNT_LIKE_CPP],
        group_flags: 0,
        dungeon_difficulty_id: DIFFICULTY_NORMAL_LIKE_CPP,
        raid_difficulty_id: DIFFICULTY_NORMAL_RAID_LIKE_CPP,
        legacy_raid_difficulty_id: DIFFICULTY_10_N_LIKE_CPP,
        master_looter_guid_low: 0,
        db_store_id,
        lfg_dungeon_id: None,
        lfg_state: None,
    }
}

#[test]
fn gapped_group_db_store_ids_advance_allocator_past_max() {
    let registry = GroupRegistry::default();
    let mut character_cache = BTreeMap::new();
    for guid_low in [101u64, 102] {
        character_cache.insert(
            guid_low,
            GroupMemberCharacterLikeCpp {
                name: format!("Leader{guid_low}"),
                race: 1,
                class: 1,
            },
        );
    }

    // Gap at ID 1 and IDs 3..=6: live rows sit at 2 and 7.
    let summary = load_groups_from_db_rows_like_cpp(
        &registry,
        [group_row(101, 2), group_row(102, 7)],
        [],
        &character_cache,
        &IdentityDifficultyValidator,
    );
    assert_eq!(summary.loaded_groups, 2);

    let first_new = GroupInfo::new(ObjectGuid::create_player(1, 201));
    let second_new = GroupInfo::new(ObjectGuid::create_player(1, 202));
    assert!(
        first_new.db_store_id > 7,
        "new group db_store_id {} must exceed highest hydrated gapped id 7",
        first_new.db_store_id
    );
    assert_eq!(second_new.db_store_id, first_new.db_store_id + 1);
    assert_eq!(
        get_group_by_db_store_id_like_cpp(&registry, 2)
            .expect("hydrated group 2")
            .db_store_id,
        2
    );
    assert_eq!(
        get_group_by_db_store_id_like_cpp(&registry, 7)
            .expect("hydrated group 7")
            .db_store_id,
        7
    );
}
