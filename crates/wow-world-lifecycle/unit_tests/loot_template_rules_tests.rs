//! Session-free loot template and stored-item rule tests moved from `wow-world` (#1441 T1).

use rand::{Rng, SeedableRng, rngs::StdRng};
use wow_constants::{ItemContext, ItemFieldFlags, ItemFlags, ItemUpdateState};
use wow_core::ObjectGuid;
use wow_entities::{Item, ItemCreateInfo, MAX_ITEM_SPELLS};
use wow_loot::{
    LootConditionRowLikeCpp, condition_compare_values_like_cpp,
    loot_conditions_allow_player_like_cpp_representable,
};
use wow_packet::packets::loot::{LootEntry, LootEntryFlags};

use crate::LootTemplateRow;
use crate::loot_template_rules::{
    ITEM_FLAGS_CU_FOLLOW_LOOT_RULES_LIKE_CPP, ITEM_FLAGS_CU_IGNORE_QUEST_STATUS_LIKE_CPP,
    ItemTemplateAddonLootMetadataLikeCpp, LOOT_MODE_DEFAULT_LIKE_CPP,
    add_loot_item_stacks_like_cpp, add_loot_template_row_item_like_cpp,
    apply_wrapped_gift_transform_like_cpp, item_loot_quest_status_allows_like_cpp,
    loot_entry_flags_for_row_metadata_like_cpp, loot_template_group_row_can_roll_like_cpp,
    loot_template_plain_row_can_roll_like_cpp, loot_template_reference_row_can_roll_like_cpp,
    normalize_item_money_loot_bounds_like_cpp, player_class_mask_like_cpp,
    player_quest_status_mask_like_cpp, player_race_mask_like_cpp,
    referenced_loot_max_count_like_cpp, roll_chance_with_rate_like_cpp,
    roll_group_loot_row_like_cpp,
};

fn condition(
    else_group: u32,
    condition_type_or_reference: i32,
    value1: u32,
    negative: bool,
) -> LootConditionRowLikeCpp {
    LootConditionRowLikeCpp {
        else_group,
        condition_type_or_reference,
        condition_target: 0,
        value1,
        value2: 0,
        value3: 0,
        string_value1: String::new(),
        negative,
        script_name: String::new(),
    }
}

#[test]
fn plain_item_loot_template_validation_matches_cpp_basic_guards() {
    assert!(loot_template_plain_row_can_roll_like_cpp(
        25, 100.0, false, 1, 1, 3, true, true
    ));
    assert!(!loot_template_plain_row_can_roll_like_cpp(
        0, 100.0, false, 1, 1, 3, true, true
    ));
    assert!(!loot_template_plain_row_can_roll_like_cpp(
        25, 0.0, false, 1, 1, 3, true, true
    ));
    assert!(loot_template_plain_row_can_roll_like_cpp(
        25, 100.0, true, 1, 1, 3, true, true
    ));
    assert!(!loot_template_plain_row_can_roll_like_cpp(
        25, 100.0, true, 1, 1, 3, true, false
    ));
    assert!(!loot_template_plain_row_can_roll_like_cpp(
        25, 100.0, false, 0, 1, 3, true, true
    ));
    assert!(!loot_template_plain_row_can_roll_like_cpp(
        25, 100.0, false, 1, 0, 3, true, true
    ));
    assert!(!loot_template_plain_row_can_roll_like_cpp(
        25, 100.0, false, 1, 4, 3, true, true
    ));
    assert!(!loot_template_plain_row_can_roll_like_cpp(
        25, 100.0, false, 1, 1, 3, false, true
    ));
}

#[test]
fn loot_conditions_else_group_and_negative_match_cpp() {
    let conditions = vec![
        condition(0, 25, 100, false),
        condition(0, 25, 200, false),
        condition(1, 25, 300, true),
    ];

    assert!(loot_conditions_allow_player_like_cpp_representable(
        &conditions,
        |condition| Some(condition.value1 == 100 || condition.value1 == 200),
    ));
    assert!(loot_conditions_allow_player_like_cpp_representable(
        &conditions,
        |condition| Some(condition.value1 == 100),
    ));
    assert!(!loot_conditions_allow_player_like_cpp_representable(
        &conditions,
        |condition| Some(condition.value1 == 300),
    ));

    let mut scripted = condition(0, 25, 100, false);
    scripted.script_name = "npc_custom".to_string();
    assert!(!loot_conditions_allow_player_like_cpp_representable(
        &[scripted],
        |_| Some(true),
    ));
    assert!(loot_conditions_allow_player_like_cpp_representable(
        &[condition(0, -1, 100, false)],
        |_| Some(true),
    ));
}

#[test]
fn loot_condition_compare_and_quest_state_match_cpp_values() {
    assert_eq!(condition_compare_values_like_cpp(0, 10, 10), Some(true));
    assert_eq!(condition_compare_values_like_cpp(1, 11, 10), Some(true));
    assert_eq!(condition_compare_values_like_cpp(2, 9, 10), Some(true));
    assert_eq!(condition_compare_values_like_cpp(3, 10, 10), Some(true));
    assert_eq!(condition_compare_values_like_cpp(4, 10, 10), Some(true));
    assert_eq!(condition_compare_values_like_cpp(5, 10, 10), None);

    assert_eq!(player_quest_status_mask_like_cpp(None, false), 1);
    assert_eq!(player_quest_status_mask_like_cpp(Some(2), false), 2);
    assert_eq!(player_quest_status_mask_like_cpp(Some(1), false), 8);
    assert_eq!(player_quest_status_mask_like_cpp(Some(3), false), 32);
    assert_eq!(player_quest_status_mask_like_cpp(Some(1), true), 64);

    assert_eq!(player_class_mask_like_cpp(13), Some(1 << 12));
    assert_eq!(player_class_mask_like_cpp(14), None);
    assert_eq!(player_race_mask_like_cpp(34), Some(1 << 11));
    assert_eq!(player_race_mask_like_cpp(35), Some(1 << 12));
    assert_eq!(player_race_mask_like_cpp(52), Some(1 << 16));
    assert_eq!(player_race_mask_like_cpp(70), Some(1 << 15));
    assert_eq!(player_race_mask_like_cpp(33), None);
}

#[test]
fn add_loot_template_row_item_uses_caller_rng_like_cpp_urand_count() {
    let row = LootTemplateRow {
        item_id: 25,
        reference: 0,
        chance: 100.0,
        needs_quest: false,
        loot_mode: LOOT_MODE_DEFAULT_LIKE_CPP,
        group_id: 0,
        min_count: 2,
        max_count: 7,
        conditions: Vec::new(),
    };
    let mut expected_rng = StdRng::seed_from_u64(0x5151);
    let expected_count = expected_rng.gen_range(2..=7);

    let mut rng = StdRng::seed_from_u64(0x5151);
    let mut loot_items = Vec::new();
    add_loot_template_row_item_like_cpp(
        &mut loot_items,
        &row,
        Default::default(),
        |_| 20,
        &mut rng,
    );

    assert_eq!(loot_items.len(), 1);
    assert_eq!(loot_items[0].quantity, expected_count);
}

#[test]
fn reference_loot_template_validation_matches_cpp_basic_guards() {
    assert!(loot_template_reference_row_can_roll_like_cpp(
        10, 100.0, 1, 1
    ));
    assert!(loot_template_reference_row_can_roll_like_cpp(
        10, 0.0000001, 1, 1
    ));
    assert!(!loot_template_reference_row_can_roll_like_cpp(
        0, 100.0, 1, 1
    ));
    assert!(!loot_template_reference_row_can_roll_like_cpp(
        10, 0.0, 1, 1
    ));
    assert!(!loot_template_reference_row_can_roll_like_cpp(
        10, 100.0, 0, 1
    ));
    assert!(!loot_template_reference_row_can_roll_like_cpp(
        10, 100.0, 1, 0
    ));
}

#[test]
fn grouped_loot_template_roll_matches_cpp_explicit_then_equal_order() {
    assert!(loot_template_group_row_can_roll_like_cpp(
        25, 0.0, false, 1, 1, 1, true, true
    ));
    assert!(loot_template_group_row_can_roll_like_cpp(
        25, 0.0, true, 1, 1, 1, true, true
    ));
    assert!(!loot_template_group_row_can_roll_like_cpp(
        25, 0.0, true, 1, 1, 1, true, false
    ));
    assert!(!loot_template_group_row_can_roll_like_cpp(
        25, 0.0000001, false, 1, 1, 1, true, true
    ));

    let rows = vec![
        LootTemplateRow {
            item_id: 25,
            reference: 0,
            chance: 100.0,
            needs_quest: false,
            loot_mode: 1,
            group_id: 1,
            min_count: 1,
            max_count: 1,
            conditions: Vec::new(),
        },
        LootTemplateRow {
            item_id: 26,
            reference: 0,
            chance: 0.0,
            needs_quest: false,
            loot_mode: 1,
            group_id: 1,
            min_count: 1,
            max_count: 1,
            conditions: Vec::new(),
        },
    ];
    let mut rng = StdRng::seed_from_u64(0xBEEF);
    let selected =
        roll_group_loot_row_like_cpp(&rows, 1, |_| true, |_| true, |_| 1.0, &mut rng).unwrap();
    assert_eq!(selected.item_id, 25);

    let equal_rows = vec![
        LootTemplateRow {
            chance: 0.0,
            item_id: 25,
            ..rows[0].clone()
        },
        LootTemplateRow {
            chance: 0.0,
            item_id: 26,
            ..rows[1].clone()
        },
    ];
    let mut rng = StdRng::seed_from_u64(0xBEEF);
    let selected =
        roll_group_loot_row_like_cpp(&equal_rows, 1, |_| true, |_| true, |_| 1.0, &mut rng)
            .unwrap();
    assert!([25, 26].contains(&selected.item_id));
}

#[test]
fn open_item_wrapped_without_has_loot_uses_gift_row_like_cpp() {
    let item_guid = ObjectGuid::create_item(1, 900);
    let owner_guid = ObjectGuid::create_player(1, 42);
    let gift_creator = ObjectGuid::create_player(1, 77);
    let mut item = Item::new(0);
    item.initialize_created_state(ItemCreateInfo {
        guid: item_guid,
        item_id: 100,
        context: ItemContext::None,
        owner: Some(owner_guid),
        max_durability: 30,
        expiration: 0,
        spell_charges: [0; MAX_ITEM_SPELLS],
    });
    item.force_state(ItemUpdateState::Unchanged);
    item.set_gift_creator(gift_creator);
    item.replace_all_item_flags(ItemFieldFlags::WRAPPED);
    item.set_durability(25);

    let durability =
        apply_wrapped_gift_transform_like_cpp(&mut item, 200, ItemFieldFlags::SOULBOUND.bits(), 20);

    assert_eq!(durability, 25);
    assert_eq!(item.object().entry(), 200);
    assert_eq!(item.data().gift_creator, ObjectGuid::EMPTY);
    assert_eq!(item.item_flags_bits(), ItemFieldFlags::SOULBOUND.bits());
    assert_eq!(item.data().max_durability, 20);
    assert_eq!(item.data().durability, 25);
    assert_eq!(item.update_state(), ItemUpdateState::Changed);
    assert!(!item.is_wrapped());
}

#[test]
fn open_item_wrapped_gift_with_zero_durability_stays_zero_like_cpp() {
    let item_guid = ObjectGuid::create_item(1, 901);
    let owner_guid = ObjectGuid::create_player(1, 42);
    let mut item = Item::new(0);
    item.initialize_created_state(ItemCreateInfo {
        guid: item_guid,
        item_id: 100,
        context: ItemContext::None,
        owner: Some(owner_guid),
        max_durability: 30,
        expiration: 0,
        spell_charges: [0; MAX_ITEM_SPELLS],
    });
    item.force_state(ItemUpdateState::Unchanged);
    item.replace_all_item_flags(ItemFieldFlags::WRAPPED);
    item.set_durability(0);

    let durability =
        apply_wrapped_gift_transform_like_cpp(&mut item, 200, ItemFieldFlags::SOULBOUND.bits(), 20);

    assert_eq!(durability, 0);
    assert_eq!(item.data().max_durability, 20);
    assert_eq!(item.data().durability, 0);
    assert_eq!(item.update_state(), ItemUpdateState::Changed);
    assert!(!item.is_wrapped());
}

#[test]
fn item_money_loot_generation_matches_cpp_boundary_branches() {
    let mut rng = StdRng::seed_from_u64(0xC0FFEE);

    assert_eq!(
        wow_loot::generate_money_loot_with_rate_like_cpp(0, 0, 1.0, &mut rng),
        0
    );
    let swapped = normalize_item_money_loot_bounds_like_cpp(120, 100);
    assert_eq!(swapped, (100, 120));
    let swapped_roll =
        wow_loot::generate_money_loot_with_rate_like_cpp(swapped.0, swapped.1, 1.0, &mut rng);
    assert!((100..=120).contains(&swapped_roll));
    assert_eq!(
        wow_loot::generate_money_loot_with_rate_like_cpp(100, 100, 1.0, &mut rng),
        100
    );
    let swapped_rate_roll =
        wow_loot::generate_money_loot_with_rate_like_cpp(swapped.0, swapped.1, 2.5, &mut rng);
    assert!((250..=300).contains(&swapped_rate_roll));

    let small_range = wow_loot::generate_money_loot_with_rate_like_cpp(100, 200, 1.0, &mut rng);
    assert!((100..=200).contains(&small_range));

    let wide_range =
        wow_loot::generate_money_loot_with_rate_like_cpp(1_000, 100_000, 1.0, &mut rng);
    assert_eq!(wide_range & 0xFF, 0);
    assert!((((1_000 >> 8) << 8)..=((100_000 >> 8) << 8)).contains(&wide_range));
}

#[test]
fn loot_rate_helpers_match_cpp_roll_inputs() {
    let mut rng = StdRng::seed_from_u64(0xA11CE);
    assert!(roll_chance_with_rate_like_cpp(100.0, 0.0, &mut rng));
    assert!(roll_chance_with_rate_like_cpp(60.0, 2.0, &mut rng));
    assert_eq!(referenced_loot_max_count_like_cpp(3, 2.0), 6);
    assert_eq!(referenced_loot_max_count_like_cpp(3, 0.5), 1);
}

#[test]
fn item_loot_quest_status_custom_metadata_matches_cpp_gate() {
    assert!(item_loot_quest_status_allows_like_cpp(
        true, true, true, false
    ));
    assert!(item_loot_quest_status_allows_like_cpp(
        false, false, false, false
    ));
    assert!(!item_loot_quest_status_allows_like_cpp(
        false, true, false, false
    ));
    assert!(!item_loot_quest_status_allows_like_cpp(
        false, false, true, false
    ));
    assert!(item_loot_quest_status_allows_like_cpp(
        false, true, false, true
    ));

    let metadata = ItemTemplateAddonLootMetadataLikeCpp {
        flags_cu: ITEM_FLAGS_CU_IGNORE_QUEST_STATUS_LIKE_CPP,
        quest_log_item_id: 25,
    };
    assert!(metadata.ignores_quest_status());
    assert_eq!(metadata.quest_log_item_id, 25);
}

#[test]
fn loot_entry_follow_rules_metadata_matches_cpp_constructor() {
    let normal = loot_entry_flags_for_row_metadata_like_cpp(
        false,
        ItemFlags::empty(),
        ItemTemplateAddonLootMetadataLikeCpp::default(),
    );
    assert!(normal.follow_loot_rules);
    assert!(!normal.needs_quest);
    assert!(!normal.freeforall);

    let quest_only_without_custom = loot_entry_flags_for_row_metadata_like_cpp(
        true,
        ItemFlags::empty(),
        ItemTemplateAddonLootMetadataLikeCpp::default(),
    );
    assert!(!quest_only_without_custom.follow_loot_rules);
    assert!(quest_only_without_custom.needs_quest);

    let quest_only_following_rules = loot_entry_flags_for_row_metadata_like_cpp(
        true,
        ItemFlags::MULTI_DROP,
        ItemTemplateAddonLootMetadataLikeCpp {
            flags_cu: ITEM_FLAGS_CU_FOLLOW_LOOT_RULES_LIKE_CPP,
            quest_log_item_id: 0,
        },
    );
    assert!(quest_only_following_rules.follow_loot_rules);
    assert!(quest_only_following_rules.freeforall);
    assert!(quest_only_following_rules.needs_quest);
}

#[test]
fn loot_entry_free_for_all_view_metadata_matches_cpp() {
    let player_guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 43);
    let normal = LootEntry {
        loot_list_id: 0,
        item_id: 25,
        quantity: 1,
        random_properties_id: 0,
        random_properties_seed: 0,
        item_context: 0,
        flags: LootEntryFlags::default(),
        allowed_looters: vec![player_guid],
        roll_winner: ObjectGuid::EMPTY,
        ffa_looted_by: Vec::new(),
        taken: false,
    };
    assert_eq!(normal.free_for_all_ui_type_like_cpp(), 4);
    assert!(normal.is_over_threshold_like_cpp());
    assert!(normal.visible_in_represented_free_for_all_view_like_cpp(player_guid));
    assert!(!normal.visible_in_represented_free_for_all_view_like_cpp(other_guid));

    let ffa = LootEntry {
        flags: LootEntryFlags {
            freeforall: true,
            needs_quest: true,
            ..Default::default()
        },
        ..normal.clone()
    };
    assert_eq!(ffa.free_for_all_ui_type_like_cpp(), 4);
    assert!(!ffa.is_over_threshold_like_cpp());
    assert!(ffa.flags.needs_quest);
    assert!(!ffa.is_looted_for_player_like_cpp(player_guid));
    let mut looted_ffa = ffa.clone();
    looted_ffa.add_allowed_looter_like_cpp(other_guid);
    looted_ffa.mark_looted_for_player_like_cpp(player_guid);
    assert!(!looted_ffa.taken);
    assert!(looted_ffa.is_looted_for_player_like_cpp(player_guid));
    assert!(!looted_ffa.is_looted_for_player_like_cpp(other_guid));
    assert!(!looted_ffa.fully_looted_like_cpp());
    looted_ffa.mark_looted_for_player_like_cpp(other_guid);
    assert!(looted_ffa.fully_looted_like_cpp());

    let under_threshold = LootEntry {
        flags: LootEntryFlags {
            under_threshold: true,
            ..Default::default()
        },
        ..normal
    };
    assert!(!under_threshold.is_over_threshold_like_cpp());

    let taken = LootEntry {
        taken: true,
        ..under_threshold
    };
    assert!(!taken.visible_in_represented_free_for_all_view_like_cpp(player_guid));
}

#[test]
fn add_loot_item_stacks_caps_like_cpp_max_nr_loot_items() {
    let mut loot_items = Vec::new();
    add_loot_item_stacks_like_cpp(&mut loot_items, 25, 45, 20, Default::default());
    assert_eq!(loot_items.len(), 3);
    assert_eq!(loot_items[0].quantity, 20);
    assert_eq!(loot_items[1].quantity, 20);
    assert_eq!(loot_items[2].quantity, 5);
    assert_eq!(loot_items[2].loot_list_id, 2);
    assert_eq!(loot_items[2].random_properties_id, 0);
    assert_eq!(loot_items[2].random_properties_seed, 0);
    assert_eq!(loot_items[2].item_context, 0);

    let mut capped = Vec::new();
    add_loot_item_stacks_like_cpp(&mut capped, 25, 100, 1, Default::default());
    assert_eq!(capped.len(), 18);
    assert_eq!(capped[17].loot_list_id, 17);
}

#[test]
fn stored_item_money_completion_applies_db_delta_to_divergent_runtime_base_like_cpp() {
    let (db_after, durable_delta) =
        crate::loot_delivery_contracts::loot_money_durable_outcome_like_cpp(100, 7);
    let runtime_before = 500;
    let runtime_after = runtime_before + durable_delta;

    assert_eq!(db_after, 107);
    assert_eq!(runtime_after, 507);
    assert_ne!(runtime_after, db_after);
}
