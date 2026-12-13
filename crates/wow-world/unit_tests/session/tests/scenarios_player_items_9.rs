//! Session scenarios exercising the represented player items responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::make_inv_item_obj;

#[path = "scenarios_player_items_9/durability_scenarios.rs"]
mod durability_scenarios;
#[path = "scenarios_player_items_9/inventory_position_and_open_item.rs"]
mod inventory_position_and_open_item;
#[path = "scenarios_player_items_9/item_template_rules.rs"]
mod item_template_rules;

#[test]
fn represented_condition_total_avg_item_level_skips_can_use_rejected_candidates_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    let equipped_chest_item_id = 30_031_u32;
    let rejected_chest_item_id = 30_032_u32;
    let equipped_chest_guid = ObjectGuid::create_item(1, 30_031);
    let rejected_chest_guid = ObjectGuid::create_item(1, 30_032);
    let player_guid = ObjectGuid::create_player(1, 171);
    let canonical = shared_canonical_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "AverageItemLevelCanUseRejected".to_string(),
        Position::new(10.0, 10.0, 0.0, 0.0),
        0,
        1,
        1,
        80,
        0,
    ));
    let _ = ensure_world_map(&mut session);
    session.set_item_store(Arc::new(ItemStore::from_records([
        represented_test_item_record_like_cpp(
            equipped_chest_item_id,
            InventoryType::Chest,
            ItemClass::Armor,
            ItemSubClassArmor::Cloth as u8,
        ),
        represented_test_item_record_like_cpp(
            rejected_chest_item_id,
            InventoryType::Chest,
            ItemClass::Armor,
            ItemSubClassArmor::Cloth as u8,
        ),
    ])));
    session.set_item_stats_store(Arc::new(
        ItemStatsStore::from_sparse_and_random_property_templates(
            [
                (
                    equipped_chest_item_id,
                    sparse_template_for_inventory_type_like_cpp(InventoryType::Chest, 0),
                ),
                (
                    rejected_chest_item_id,
                    sparse_template_for_inventory_type_like_cpp(InventoryType::Chest, 0),
                ),
            ],
            [
                (
                    equipped_chest_item_id,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 100,
                        quality: ItemQuality::Epic as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
                (
                    rejected_chest_item_id,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 300,
                        quality: ItemQuality::Epic as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
            ],
        ),
    ));
    session.set_item_search_name_store(Arc::new(ItemSearchNameStore::from_entries([
        ItemSearchNameEntry {
            id: equipped_chest_item_id,
            allowable_race: 0,
            display: String::new(),
            overall_quality_id: ItemQuality::Epic as u8,
            expansion_id: 0,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: 0,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 100,
            flags: [0; 4],
        },
        ItemSearchNameEntry {
            id: rejected_chest_item_id,
            allowable_race: 0,
            display: String::new(),
            overall_quality_id: ItemQuality::Epic as u8,
            expansion_id: 0,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: 1 << 1,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 300,
            flags: [0; 4],
        },
    ])));
    equip_represented_test_item_like_cpp(
        &mut session,
        EQUIPMENT_SLOT_CHEST,
        equipped_chest_guid,
        equipped_chest_item_id,
        InventoryType::Chest,
    );
    equip_represented_test_item_like_cpp(
        &mut session,
        INVENTORY_SLOT_ITEM_START,
        rejected_chest_guid,
        rejected_chest_item_id,
        InventoryType::Chest,
    );

    let owned = session
        .represented_player_condition_context_like_cpp()
        .expect("fixture canonical inventory owner");
    let context = owned
        .as_context(&session)
        .expect("test Player condition owner");

    assert_eq!(
        context.avg_item_level, 6.25,
        "C++ UpdateAverageItemLevelTotal calls CanEquipItem for non-equipped candidates, and CanEquipItem rejects CanUseItem class/race failures before replacing the best slot"
    );
    assert_eq!(
        context.avg_equipped_item_level, 6.25,
        "C++ UpdateAverageItemLevelEquipped still uses only equipped items"
    );
}
#[test]
fn represented_condition_total_avg_item_level_skips_unique_limit_candidates_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    let equipped_chest_item_id = 30_033_u32;
    let rejected_chest_item_id = 30_034_u32;
    let equipped_chest_guid = ObjectGuid::create_item(1, 30_033);
    let rejected_chest_guid = ObjectGuid::create_item(1, 30_034);
    let limit_category_id = 44_u32;
    let player_guid = ObjectGuid::create_player(1, 172);
    let canonical = shared_canonical_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "AverageItemLevelUniqueLimitRejected".to_string(),
        Position::new(10.0, 10.0, 0.0, 0.0),
        0,
        1,
        1,
        80,
        0,
    ));
    let _ = ensure_world_map(&mut session);
    session.set_item_store(Arc::new(ItemStore::from_records([
        represented_test_item_record_like_cpp(
            equipped_chest_item_id,
            InventoryType::Chest,
            ItemClass::Armor,
            ItemSubClassArmor::Cloth as u8,
        ),
        represented_test_item_record_like_cpp(
            rejected_chest_item_id,
            InventoryType::Chest,
            ItemClass::Armor,
            ItemSubClassArmor::Cloth as u8,
        ),
    ])));

    let mut equipped_sparse = sparse_template_for_inventory_type_like_cpp(InventoryType::Chest, 0);
    equipped_sparse.limit_category = limit_category_id as u16;
    let mut rejected_sparse = sparse_template_for_inventory_type_like_cpp(InventoryType::Chest, 0);
    rejected_sparse.limit_category = limit_category_id as u16;
    session.set_item_stats_store(Arc::new(
        ItemStatsStore::from_sparse_and_random_property_templates(
            [
                (equipped_chest_item_id, equipped_sparse),
                (rejected_chest_item_id, rejected_sparse),
            ],
            [
                (
                    equipped_chest_item_id,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 100,
                        quality: ItemQuality::Epic as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
                (
                    rejected_chest_item_id,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 300,
                        quality: ItemQuality::Epic as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
            ],
        ),
    ));
    session.set_item_search_name_store(Arc::new(ItemSearchNameStore::from_entries([
        ItemSearchNameEntry {
            id: equipped_chest_item_id,
            allowable_race: 0,
            display: String::new(),
            overall_quality_id: ItemQuality::Epic as u8,
            expansion_id: 0,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: 0,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 100,
            flags: [0; 4],
        },
        ItemSearchNameEntry {
            id: rejected_chest_item_id,
            allowable_race: 0,
            display: String::new(),
            overall_quality_id: ItemQuality::Epic as u8,
            expansion_id: 0,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: 0,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 300,
            flags: [0; 4],
        },
    ])));
    session.set_item_limit_category_store(Arc::new(ItemLimitCategoryStore::from_entries([
        ItemLimitCategoryEntry {
            id: limit_category_id,
            name: String::new(),
            quantity: 1,
            flags: wow_entities::ITEM_LIMIT_CATEGORY_MODE_EQUIP,
        },
    ])));
    equip_represented_test_item_like_cpp(
        &mut session,
        EQUIPMENT_SLOT_CHEST,
        equipped_chest_guid,
        equipped_chest_item_id,
        InventoryType::Chest,
    );
    equip_represented_test_item_like_cpp(
        &mut session,
        INVENTORY_SLOT_ITEM_START,
        rejected_chest_guid,
        rejected_chest_item_id,
        InventoryType::Chest,
    );

    let owned = session
        .represented_player_condition_context_like_cpp()
        .expect("fixture canonical inventory owner");
    let context = owned
        .as_context(&session)
        .expect("test Player condition owner");

    assert_eq!(
        context.avg_item_level, 6.25,
        "C++ CanEquipItem calls CanEquipUniqueItem for non-equipped candidates, so an equip-limit category candidate cannot replace an already equipped item in the same limited category"
    );
    assert_eq!(
        context.avg_equipped_item_level, 6.25,
        "C++ UpdateAverageItemLevelEquipped still uses only equipped items"
    );
}
#[test]
fn represented_condition_total_avg_item_level_skips_socketed_gem_limit_candidates_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    let equipped_chest_item_id = 30_035_u32;
    let rejected_chest_item_id = 30_036_u32;
    let equipped_gem_item_id = 30_037_u32;
    let candidate_gem_item_id = 30_038_u32;
    let equipped_chest_guid = ObjectGuid::create_item(1, 30_035);
    let rejected_chest_guid = ObjectGuid::create_item(1, 30_036);
    let gem_limit_category_id = 45_u32;
    let player_guid = ObjectGuid::create_player(1, 173);
    let canonical = shared_canonical_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "AverageItemLevelSocketedGemLimitRejected".to_string(),
        Position::new(10.0, 10.0, 0.0, 0.0),
        0,
        1,
        1,
        80,
        0,
    ));
    let _ = ensure_world_map(&mut session);
    session.set_item_store(Arc::new(ItemStore::from_records([
        represented_test_item_record_like_cpp(
            equipped_chest_item_id,
            InventoryType::Chest,
            ItemClass::Armor,
            ItemSubClassArmor::Cloth as u8,
        ),
        represented_test_item_record_like_cpp(
            rejected_chest_item_id,
            InventoryType::Chest,
            ItemClass::Armor,
            ItemSubClassArmor::Cloth as u8,
        ),
        represented_test_item_record_like_cpp(
            equipped_gem_item_id,
            InventoryType::NonEquip,
            ItemClass::Gem,
            0,
        ),
        represented_test_item_record_like_cpp(
            candidate_gem_item_id,
            InventoryType::NonEquip,
            ItemClass::Gem,
            0,
        ),
    ])));

    let mut equipped_gem_sparse =
        sparse_template_for_inventory_type_like_cpp(InventoryType::NonEquip, 0);
    equipped_gem_sparse.limit_category = gem_limit_category_id as u16;
    let mut candidate_gem_sparse =
        sparse_template_for_inventory_type_like_cpp(InventoryType::NonEquip, 0);
    candidate_gem_sparse.limit_category = gem_limit_category_id as u16;
    session.set_item_stats_store(Arc::new(
        ItemStatsStore::from_sparse_and_random_property_templates(
            [
                (
                    equipped_chest_item_id,
                    sparse_template_for_inventory_type_like_cpp(InventoryType::Chest, 0),
                ),
                (
                    rejected_chest_item_id,
                    sparse_template_for_inventory_type_like_cpp(InventoryType::Chest, 0),
                ),
                (equipped_gem_item_id, equipped_gem_sparse),
                (candidate_gem_item_id, candidate_gem_sparse),
            ],
            [
                (
                    equipped_chest_item_id,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 100,
                        quality: ItemQuality::Epic as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
                (
                    rejected_chest_item_id,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 300,
                        quality: ItemQuality::Epic as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
            ],
        ),
    ));
    session.set_item_search_name_store(Arc::new(ItemSearchNameStore::from_entries([
        ItemSearchNameEntry {
            id: equipped_chest_item_id,
            allowable_race: 0,
            display: String::new(),
            overall_quality_id: ItemQuality::Epic as u8,
            expansion_id: 0,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: 0,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 100,
            flags: [0; 4],
        },
        ItemSearchNameEntry {
            id: rejected_chest_item_id,
            allowable_race: 0,
            display: String::new(),
            overall_quality_id: ItemQuality::Epic as u8,
            expansion_id: 0,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: 0,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 300,
            flags: [0; 4],
        },
    ])));
    session.set_item_limit_category_store(Arc::new(ItemLimitCategoryStore::from_entries([
        ItemLimitCategoryEntry {
            id: gem_limit_category_id,
            name: String::new(),
            quantity: 1,
            flags: wow_entities::ITEM_LIMIT_CATEGORY_MODE_EQUIP,
        },
    ])));
    let owner = session.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let mut equipped_chest = make_inv_item_obj(
        &session,
        equipped_chest_guid,
        equipped_chest_item_id,
        owner,
        1,
        0,
        ItemContext::None,
        EQUIPMENT_SLOT_CHEST,
    );
    equipped_chest.set_gems(vec![wow_entities::SocketedGem {
        item_id: equipped_gem_item_id as i32,
        context: 0,
        bonus_list_ids: Vec::new(),
    }]);
    insert_inv_item_obj(&mut session, equipped_chest);
    insert_inv_item(
        &mut session,
        EQUIPMENT_SLOT_CHEST,
        InventoryItem {
            guid: equipped_chest_guid,
            entry_id: equipped_chest_item_id,
            db_guid: equipped_chest_guid.counter() as u64,
            inventory_type: Some(InventoryType::Chest as u8),
        },
    );

    let mut candidate_chest = make_inv_item_obj(
        &session,
        rejected_chest_guid,
        rejected_chest_item_id,
        owner,
        1,
        0,
        ItemContext::None,
        INVENTORY_SLOT_ITEM_START,
    );
    candidate_chest.set_gems(vec![wow_entities::SocketedGem {
        item_id: candidate_gem_item_id as i32,
        context: 0,
        bonus_list_ids: Vec::new(),
    }]);
    insert_inv_item_obj(&mut session, candidate_chest);
    insert_inv_item(
        &mut session,
        INVENTORY_SLOT_ITEM_START,
        InventoryItem {
            guid: rejected_chest_guid,
            entry_id: rejected_chest_item_id,
            db_guid: rejected_chest_guid.counter() as u64,
            inventory_type: Some(InventoryType::Chest as u8),
        },
    );

    let owned = session
        .represented_player_condition_context_like_cpp()
        .expect("fixture canonical inventory owner");
    let context = owned
        .as_context(&session)
        .expect("test Player condition owner");

    assert_eq!(
        context.avg_item_level, 6.25,
        "C++ CanEquipUniqueItem checks socketed gems after the item template, so a candidate with a gem from an already-equipped limited category cannot replace the best slot"
    );
    assert_eq!(
        context.avg_equipped_item_level, 6.25,
        "C++ UpdateAverageItemLevelEquipped still uses only equipped items"
    );
}
