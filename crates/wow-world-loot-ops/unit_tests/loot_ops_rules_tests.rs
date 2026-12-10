//! Session-free loot release, shared gameobject loot, master-loot mapping,
//! disenchant template, and roll-identity tests moved from `wow-world`
//! (`handlers/loot_tests/{gameobject_1,item_1,item_4,loot_3,loot_4}.rs`)
//! under #1441 T1.

use std::collections::HashSet;

use crate::{
    LOOT_MODE_DEFAULT_LIKE_CPP, direct_item_count_after_loot_release_like_cpp,
    disenchant_loot_template_frame_like_cpp, durable_loot_item_fanout_viewers_like_cpp,
    generated_shared_gameobject_loot_item_to_entry_like_cpp,
    master_loot_error_for_inventory_result_like_cpp,
    represented_disenchant_loot_plain_row_can_roll_like_cpp,
    represented_disenchant_loot_reference_row_can_roll_like_cpp,
    represented_loot_object_guid_like_cpp,
};
use rand::{Rng, SeedableRng, rngs::StdRng};
use wow_constants::{InventoryResult, ItemContext};
use wow_core::{ObjectGuid, guid::HighGuid};
use wow_loot::{
    CreatureLoot, GeneratedLootItem, LOOT_METHOD_GROUP_LIKE_CPP, LootEntry, LootEntryFlags,
    LootStoreItem, LootStoreItemContext, LootStoreKind, OwnedLootAuthority,
    ROLL_VOTE_GREED_LIKE_CPP, prepare_represented_shared_loot_generation_like_cpp,
};
use wow_packet::packets::loot::{
    LOOT_ERROR_MASTER_INV_FULL_LIKE_CPP, LOOT_ERROR_MASTER_OTHER_LIKE_CPP,
    LOOT_ERROR_MASTER_UNIQUE_ITEM_LIKE_CPP, LOOT_TYPE_CHEST_LIKE_CPP,
};
use wow_world_core::session::mailbox::{LootRollCommandIdentityLikeCpp, LootRollVoteCommand};
use wow_world_lifecycle::loot_template_rules::ItemTemplateAddonLootMetadataLikeCpp;

fn test_creature_guid(counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1, counter)
}

fn test_gameobject_guid(counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 1, counter)
}

fn represented_loot_entry(loot_list_id: u8, item_id: u32, looter: ObjectGuid) -> LootEntry {
    LootEntry {
        loot_list_id,
        item_id,
        quantity: 1,
        random_properties_id: 0,
        random_properties_seed: 0,
        item_context: 0,
        flags: LootEntryFlags {
            counted: true,
            ..LootEntryFlags::default()
        },
        allowed_looters: vec![looter],
        roll_winner: ObjectGuid::EMPTY,
        ffa_looted_by: Vec::new(),
        taken: false,
    }
}

#[test]
fn shared_gameobject_normal_item_with_two_looters_counts_once_like_cpp() {
    let first = ObjectGuid::create_player(1, 42);
    let second = ObjectGuid::create_player(1, 77);
    let mut entry = represented_loot_entry(0, 25, first);
    entry.allowed_looters = vec![first, second];
    let mut loot = CreatureLoot {
        loot_guid: represented_loot_object_guid_like_cpp(test_gameobject_guid(91_101)),
        coins: 0,
        unlooted_count: 0,
        loot_type: LOOT_TYPE_CHEST_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: LOOT_METHOD_GROUP_LIKE_CPP,
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: ObjectGuid::EMPTY,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: Vec::new(),
        items: vec![entry],
        looted_by_player: false,
    };

    prepare_represented_shared_loot_generation_like_cpp(&mut loot, &[first, second]);

    assert_eq!(loot.allowed_looters, vec![first, second]);
    assert_eq!(loot.items[0].allowed_looters, vec![first, second]);
    assert_eq!(loot.unlooted_count, 1);
    assert!(loot.items[0].flags.counted);
}

#[test]
fn shared_gameobject_item_evaluates_each_looter_after_roll_like_cpp() {
    let first = ObjectGuid::create_player(1, 42);
    let second = ObjectGuid::create_player(1, 77);
    let store_item_context = LootStoreItemContext {
        store_kind: LootStoreKind::Reference,
        entry: 900,
        item: LootStoreItem {
            item_id: 25,
            reference: 0,
            chance: 100.0,
            needs_quest: false,
            loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
            group_id: 0,
            min_count: 1,
            max_count: 1,
        },
    };
    let generated = GeneratedLootItem {
        item_id: 25,
        count: 1,
        loot_list_id: 0,
        random_properties_id: 0,
        random_properties_seed: 0,
        context: ItemContext::None as u8,
        store_item_context,
        free_for_all: false,
        follow_loot_rules: true,
        needs_quest: false,
        is_looted: false,
        is_blocked: false,
        is_under_threshold: false,
        is_counted: false,
    };
    let mut evaluated = Vec::new();

    let entry = generated_shared_gameobject_loot_item_to_entry_like_cpp(
        generated,
        ItemTemplateAddonLootMetadataLikeCpp::default(),
        &[first, second],
        |context, looter| {
            evaluated.push((context, looter));
            looter == second
        },
    );

    assert_eq!(
        evaluated,
        vec![(store_item_context, first), (store_item_context, second)]
    );
    assert_eq!(entry.item_id, 25, "the rolled candidate remains present");
    assert_eq!(entry.allowed_looters, vec![second]);
}

#[test]
fn prospecting_and_milling_release_consume_at_most_five_source_items_like_cpp() {
    assert_eq!(
        direct_item_count_after_loot_release_like_cpp(20, Some(5)),
        15
    );
    assert_eq!(direct_item_count_after_loot_release_like_cpp(5, Some(5)), 0);
    assert_eq!(direct_item_count_after_loot_release_like_cpp(3, Some(5)), 0);
    assert_eq!(direct_item_count_after_loot_release_like_cpp(20, None), 0);
}

#[test]
fn durable_item_fanout_uses_precommit_union_exact_commit_cut_like_cpp() {
    let before = ObjectGuid::create_player(1, 41);
    let during = ObjectGuid::create_player(1, 42);
    let after = ObjectGuid::create_player(1, 43);

    let viewers = durable_loot_item_fanout_viewers_like_cpp(&[before], &[before, during]);

    assert_eq!(viewers, HashSet::from([before, during]));
    assert!(
        !viewers.contains(&after),
        "a later authority sample must never expand the exact commit fanout"
    );
}

#[test]
fn master_loot_inventory_result_mapping_matches_cpp_errors() {
    assert_eq!(
        master_loot_error_for_inventory_result_like_cpp(InventoryResult::Ok),
        None
    );
    assert_eq!(
        master_loot_error_for_inventory_result_like_cpp(InventoryResult::ItemMaxCount),
        Some(LOOT_ERROR_MASTER_UNIQUE_ITEM_LIKE_CPP)
    );
    assert_eq!(
        master_loot_error_for_inventory_result_like_cpp(InventoryResult::InvFull),
        Some(LOOT_ERROR_MASTER_INV_FULL_LIKE_CPP)
    );
    assert_eq!(
        master_loot_error_for_inventory_result_like_cpp(InventoryResult::CantEquipEver),
        Some(LOOT_ERROR_MASTER_OTHER_LIKE_CPP)
    );
}

#[test]
fn represented_disenchant_loot_template_row_guards_match_cpp_shape() {
    let valid = LootStoreItem {
        item_id: 10940,
        reference: 0,
        chance: 100.0,
        needs_quest: false,
        loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
        group_id: 0,
        min_count: 1,
        max_count: 2,
    };
    assert!(represented_disenchant_loot_plain_row_can_roll_like_cpp(
        &valid, true
    ));

    let mut missing_item = valid;
    missing_item.item_id = 0;
    assert!(!represented_disenchant_loot_plain_row_can_roll_like_cpp(
        &missing_item,
        true
    ));

    let mut bad_count = valid;
    bad_count.max_count = 0;
    assert!(!represented_disenchant_loot_plain_row_can_roll_like_cpp(
        &bad_count, true
    ));

    let reference = LootStoreItem {
        item_id: 0,
        reference: 700,
        chance: 100.0,
        needs_quest: false,
        loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
        group_id: 0,
        min_count: 1,
        max_count: 1,
    };
    assert!(represented_disenchant_loot_reference_row_can_roll_like_cpp(
        &reference
    ));
}

#[test]
fn represented_disenchant_loot_template_frame_splits_group_rows_like_cpp() {
    let rows = vec![
        LootStoreItem {
            item_id: 10940,
            reference: 0,
            chance: 100.0,
            needs_quest: false,
            loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
            group_id: 0,
            min_count: 1,
            max_count: 1,
        },
        LootStoreItem {
            item_id: 10978,
            reference: 0,
            chance: 0.0,
            needs_quest: false,
            loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
            group_id: 2,
            min_count: 1,
            max_count: 1,
        },
        LootStoreItem {
            item_id: 0,
            reference: 700,
            chance: 100.0,
            needs_quest: false,
            loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
            group_id: 2,
            min_count: 1,
            max_count: 1,
        },
    ];

    let frame = disenchant_loot_template_frame_like_cpp(rows, 0);

    assert_eq!(frame.template.entries().len(), 2);
    assert_eq!(frame.template.groups().len(), 2);
    assert_eq!(frame.template.groups()[1].equal_chanced().len(), 1);
    assert_eq!(frame.template.entries()[1].reference, 700);
    assert_eq!(frame.template.entries()[1].group_id, 2);
}

#[test]
fn represented_disenchant_group_roll_uses_caller_rng_like_cpp_count() {
    let rows = vec![LootStoreItem {
        item_id: 10940,
        reference: 0,
        chance: 100.0,
        needs_quest: false,
        loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
        group_id: 1,
        min_count: 2,
        max_count: 7,
    }];
    let frame = disenchant_loot_template_frame_like_cpp(rows, 1);
    let group = &frame.template.groups()[0];

    let mut expected_rng = StdRng::seed_from_u64(0xD15E);
    let _expected_group =
        group.roll_like_cpp(LOOT_MODE_DEFAULT_LIKE_CPP, &mut expected_rng, |_| true);
    let expected_count = expected_rng.gen_range(2..=7);

    let mut rng = StdRng::seed_from_u64(0xD15E);
    let row = group
        .roll_like_cpp(LOOT_MODE_DEFAULT_LIKE_CPP, &mut rng, |_| true)
        .expect("group should roll the guaranteed disenchant row");
    let count = rng.gen_range(u32::from(row.min_count)..=u32::from(row.max_count));

    assert_eq!(row.item_id, 10940);
    assert_eq!(count, expected_count);
}

#[test]
fn loot_roll_vote_command_accepts_exact_enqueued_roll_identity_like_cpp() {
    let loot_object = represented_loot_object_guid_like_cpp(test_creature_guid(19_062));
    let authority = OwnedLootAuthority::new();
    let roll_identity = LootRollCommandIdentityLikeCpp::new_like_cpp(loot_object, 0, authority, 7);
    let command = LootRollVoteCommand {
        voter_guid: ObjectGuid::create_player(1, 77),
        loot_obj: loot_object,
        loot_list_id: 0,
        roll_type: ROLL_VOTE_GREED_LIKE_CPP,
        pass_on_group_loot: false,
        roll_identity: roll_identity.clone(),
    };

    assert!(command.targets_identity_like_cpp(&roll_identity));
}

#[test]
fn queued_loot_roll_vote_rejects_replacement_with_same_key_and_generation_like_cpp() {
    let loot_object = represented_loot_object_guid_like_cpp(test_creature_guid(19_063));
    let authority = OwnedLootAuthority::new();
    let stale_identity =
        LootRollCommandIdentityLikeCpp::new_like_cpp(loot_object, 0, authority.clone(), 7);
    let replacement_identity =
        LootRollCommandIdentityLikeCpp::new_like_cpp(loot_object, 0, authority, 7);
    let stale_command = LootRollVoteCommand {
        voter_guid: ObjectGuid::create_player(1, 77),
        loot_obj: loot_object,
        loot_list_id: 0,
        roll_type: ROLL_VOTE_GREED_LIKE_CPP,
        pass_on_group_loot: false,
        roll_identity: stale_identity,
    };

    assert!(
        !stale_command.targets_identity_like_cpp(&replacement_identity),
        "a command queued for the destroyed C++ LootRoll* must not vote on its replacement"
    );
}
