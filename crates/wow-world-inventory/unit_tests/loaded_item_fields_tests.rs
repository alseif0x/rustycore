//! Session-free loaded item field, binding, and refund rule tests moved from
//! `wow-world` (`character_tests/{item_1,item_2,persistence}.rs`) under #1441 T1.

use crate::inventory_move_contracts::{
    bind_inventory_item_for_destination_like_cpp, item_dynamic_flags_changed_like_cpp,
    item_storage_mutable_persistence_like_cpp,
};
use crate::loaded_item_support::{
    apply_loaded_item_instance_fields_like_cpp, apply_loaded_item_storage_mutable_fields_like_cpp,
    loaded_item_effective_enchantments_like_cpp, loaded_item_enchantments_like_cpp,
    loaded_item_random_properties_like_cpp,
    loaded_item_slot_applies_equipped_enchantments_like_cpp, loaded_socketed_gems_like_cpp,
};
use crate::persistence::item_spell_charges_db_string;
use crate::vendor::{LoadedItemRefundDecision, loaded_item_refund_decision};
use wow_constants::{EnchantmentSlot, ItemBondingType, ItemFieldFlags};
use wow_entities::{
    EQUIPMENT_SLOT_MAINHAND, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END,
    INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_START, SocketedGem,
};

fn test_item_enchantments_db_string(entries: &[(usize, i32, u32, i16)]) -> String {
    let mut fields = vec!["0".to_string(); wow_entities::MAX_ENCHANTMENT_SLOT * 3];
    for &(slot, id, duration, charges) in entries {
        let base = slot * 3;
        fields[base] = id.to_string();
        fields[base + 1] = duration.to_string();
        fields[base + 2] = charges.to_string();
    }
    fields.join(" ")
}

#[test]
fn bank_storage_mutable_state_round_trips_loaded_expiration_and_charges_like_cpp() {
    let mut item = wow_entities::Item::default();
    assert!(!apply_loaded_item_storage_mutable_fields_like_cpp(
        &mut item,
        90_000,
        90_000,
        "5 -2 0 7 1 ",
        5,
    ));
    item.set_durability(44);
    item.set_create_played_time(55);

    let persisted = item_storage_mutable_persistence_like_cpp(
        7_777,
        &item,
        3,
        0x1234,
        "901 12000 2 ".to_string(),
        5,
    );

    assert_eq!(persisted.item_guid, 7_777);
    assert_eq!(persisted.count, 3);
    assert_eq!(persisted.expiration, 90_000);
    assert_eq!(persisted.charges, "5 -2 0 7 1 ");
    assert_eq!(persisted.flags, 0x1234);
    assert_eq!(persisted.enchantments, "901 12000 2 ");
    assert_eq!(persisted.durability, 44);
    assert_eq!(persisted.played_time, 55);
}

#[test]
fn loaded_item_storage_normalizes_template_duration_and_effect_charge_scope_like_cpp() {
    let mut item = wow_entities::Item::default();

    assert!(apply_loaded_item_storage_mutable_fields_like_cpp(
        &mut item,
        0,
        45_000,
        "7 -3 99 100 101 ",
        2,
    ));

    assert_eq!(item.data().expiration, 45_000);
    assert_eq!(item.data().spell_charges[0], 7);
    assert_eq!(item.data().spell_charges[1], -3);
    assert_eq!(item.data().spell_charges[2], 0);
    assert_eq!(
        item_spell_charges_db_string(&[7, -3, 99, 100, 101], 2),
        "7 -3 "
    );
}

#[test]
fn loaded_item_instance_fields_preserve_enchantments_and_random_suffix_like_cpp() {
    let mut item = wow_entities::Item::default();
    let suffixes =
        wow_data::ItemRandomSuffixStore::from_entries([wow_data::ItemRandomSuffixEntry {
            id: 77,
            enchantments: [901, 902, 903, 0, 0],
            allocation_pct: [1000, 2000, 3000, 0, 0],
        }]);
    let enchantments = test_item_enchantments_db_string(&[
        (EnchantmentSlot::EnhancementPermanent as usize, 2673, 0, 0),
        (
            EnchantmentSlot::EnhancementTemporary as usize,
            3826,
            30_000,
            3,
        ),
        (EnchantmentSlot::Property2 as usize, 901, 0, 0),
    ]);
    let enchantments =
        loaded_item_enchantments_like_cpp(&enchantments).expect("valid C++ enchantment string");
    let random_properties = loaded_item_random_properties_like_cpp(-77, 456, None, Some(&suffixes));
    let effective_enchantments = loaded_item_effective_enchantments_like_cpp(
        Some(&enchantments),
        -77,
        None,
        Some(&suffixes),
    );

    apply_loaded_item_instance_fields_like_cpp(
        &mut item,
        &effective_enchantments,
        random_properties,
    );

    assert_eq!(item.data().random_properties_id, -77);
    assert_eq!(item.data().property_seed, 456);
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::EnhancementPermanent as usize].id,
        2673
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::EnhancementTemporary as usize].duration,
        30_000
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::EnhancementTemporary as usize].charges,
        3
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property2 as usize].id,
        901
    );
}

#[test]
fn loaded_item_instance_fields_ignore_short_enchantment_string_like_cpp() {
    let mut item = wow_entities::Item::default();
    let enchantments = loaded_item_enchantments_like_cpp("2673 0 0");
    assert!(enchantments.is_none());
    let effective_enchantments =
        loaded_item_effective_enchantments_like_cpp(enchantments.as_ref(), 0, None, None);

    apply_loaded_item_instance_fields_like_cpp(&mut item, &effective_enchantments, None);

    assert!(
        item.data()
            .enchantments
            .iter()
            .all(|enchantment| *enchantment == wow_entities::ItemEnchantment::default())
    );
    assert_eq!(item.data().random_properties_id, 0);
    assert_eq!(item.data().property_seed, 0);
}

#[test]
fn loaded_item_instance_fields_rebuild_random_suffix_slots_like_cpp() {
    let mut item = wow_entities::Item::default();
    let suffixes =
        wow_data::ItemRandomSuffixStore::from_entries([wow_data::ItemRandomSuffixEntry {
            id: 77,
            enchantments: [901, 902, 903, 904, 905],
            allocation_pct: [1000, 2000, 3000, 4000, 5000],
        }]);
    let effective_enchantments =
        loaded_item_effective_enchantments_like_cpp(None, -77, None, Some(&suffixes));
    let random_properties = loaded_item_random_properties_like_cpp(-77, 456, None, Some(&suffixes));

    apply_loaded_item_instance_fields_like_cpp(
        &mut item,
        &effective_enchantments,
        random_properties,
    );

    assert_eq!(item.data().random_properties_id, -77);
    assert_eq!(item.data().property_seed, 456);
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property0 as usize].id,
        901
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property1 as usize].id,
        902
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property2 as usize].id,
        903
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property3 as usize].id,
        0
    );
}

#[test]
fn loaded_item_instance_fields_rebuild_random_property_slots_like_cpp() {
    let mut item = wow_entities::Item::default();
    let properties =
        wow_data::ItemRandomPropertiesStore::from_entries([wow_data::ItemRandomPropertiesEntry {
            id: 77,
            enchantments: [1001, 1002, 1003, 1004, 1005],
        }]);
    let effective_enchantments =
        loaded_item_effective_enchantments_like_cpp(None, 77, Some(&properties), None);
    let random_properties = loaded_item_random_properties_like_cpp(77, 0, Some(&properties), None);

    apply_loaded_item_instance_fields_like_cpp(
        &mut item,
        &effective_enchantments,
        random_properties,
    );

    assert_eq!(item.data().random_properties_id, 77);
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property0 as usize].id,
        0
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property2 as usize].id,
        1001
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property3 as usize].id,
        1002
    );
    assert_eq!(
        item.data().enchantments[EnchantmentSlot::Property4 as usize].id,
        1003
    );
    assert_eq!(item.data().property_seed, 0);
}

#[test]
fn loaded_item_instance_fields_preserve_valid_zero_db_enchantments_like_cpp() {
    let properties =
        wow_data::ItemRandomPropertiesStore::from_entries([wow_data::ItemRandomPropertiesEntry {
            id: 77,
            enchantments: [1001, 1002, 1003, 0, 0],
        }]);
    let enchantments = test_item_enchantments_db_string(&[]);
    let enchantments =
        loaded_item_enchantments_like_cpp(&enchantments).expect("valid C++ enchantment string");

    let effective_enchantments = loaded_item_effective_enchantments_like_cpp(
        Some(&enchantments),
        77,
        Some(&properties),
        None,
    );

    assert!(effective_enchantments.iter().all(|enchantment| {
        *enchantment == wow_packet::packets::update::ItemEnchantmentValuesUpdate::default()
    }));
}

#[test]
fn loaded_item_db_enchantments_override_random_property_slots_like_cpp() {
    let properties =
        wow_data::ItemRandomPropertiesStore::from_entries([wow_data::ItemRandomPropertiesEntry {
            id: 77,
            enchantments: [1001, 1002, 1003, 0, 0],
        }]);
    let enchantments =
        test_item_enchantments_db_string(&[(EnchantmentSlot::Property2 as usize, 555, 0, 0)]);
    let enchantments =
        loaded_item_enchantments_like_cpp(&enchantments).expect("valid C++ enchantment string");

    let effective_enchantments = loaded_item_effective_enchantments_like_cpp(
        Some(&enchantments),
        77,
        Some(&properties),
        None,
    );

    assert_eq!(
        effective_enchantments[EnchantmentSlot::Property2 as usize].id,
        555
    );
    assert_eq!(
        effective_enchantments[EnchantmentSlot::Property3 as usize].id,
        0
    );
}

#[test]
fn loaded_item_slots_apply_equipped_enchantments_for_cpp_apply_all_item_mods_range() {
    assert!(loaded_item_slot_applies_equipped_enchantments_like_cpp(
        wow_entities::EQUIPMENT_SLOT_END - 1
    ));
    assert!(loaded_item_slot_applies_equipped_enchantments_like_cpp(
        INVENTORY_SLOT_BAG_START
    ));
    assert!(loaded_item_slot_applies_equipped_enchantments_like_cpp(
        INVENTORY_SLOT_BAG_END - 1
    ));
    assert!(!loaded_item_slot_applies_equipped_enchantments_like_cpp(
        INVENTORY_SLOT_BAG_END
    ));
}

#[test]
fn loaded_socketed_gems_preserve_cpp_item_ids_context_and_bonus_lists() {
    assert_eq!(
        loaded_socketed_gems_like_cpp([
            (700, "11 12".to_string(), 3),
            (0, "13".to_string(), 4),
            (701, "bad 14".to_string(), 5),
        ]),
        vec![
            SocketedGem {
                item_id: 700,
                context: 3,
                bonus_list_ids: vec![11, 12],
            },
            SocketedGem::default(),
            SocketedGem {
                item_id: 701,
                context: 5,
                bonus_list_ids: vec![14],
            },
        ]
    );
}

#[test]
fn equip_destination_uses_visualize_binding_rule_like_cpp() {
    let mut equipped = wow_entities::Item::default();
    equipped.set_bonding(ItemBondingType::OnEquip);
    let unequipped = equipped.clone();
    bind_inventory_item_for_destination_like_cpp(
        &mut equipped,
        wow_entities::make_item_pos(INVENTORY_SLOT_BAG_0, EQUIPMENT_SLOT_MAINHAND),
    );
    assert!(
        equipped.is_soul_bound(),
        "C++ Player::VisualizeItem binds BIND_ON_EQUIP before EquipItem persistence"
    );
    assert!(
        item_dynamic_flags_changed_like_cpp(&unequipped, &equipped),
        "the equip path must publish ITEM_DATA_DYNAMIC_FLAGS after applying binding"
    );

    let mut backpack = wow_entities::Item::default();
    backpack.set_bonding(ItemBondingType::OnEquip);
    bind_inventory_item_for_destination_like_cpp(
        &mut backpack,
        wow_entities::make_item_pos(INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START),
    );
    assert!(
        !backpack.is_soul_bound(),
        "ordinary C++ _StoreItem destinations keep BIND_ON_EQUIP unbound"
    );

    let mut equipped_bag = wow_entities::Item::default();
    equipped_bag.set_bonding(ItemBondingType::OnEquip);
    bind_inventory_item_for_destination_like_cpp(
        &mut equipped_bag,
        wow_entities::make_item_pos(INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_START),
    );
    assert!(equipped_bag.is_soul_bound());
}

#[test]
fn loaded_positive_random_property_ignores_stale_seed_like_cpp() {
    let mut item = wow_entities::Item::default();
    let properties =
        wow_data::ItemRandomPropertiesStore::from_entries([wow_data::ItemRandomPropertiesEntry {
            id: 77,
            enchantments: [1001, 1002, 1003, 0, 0],
        }]);
    let effective_enchantments =
        [wow_packet::packets::update::ItemEnchantmentValuesUpdate::default();
            wow_entities::MAX_ENCHANTMENT_SLOT];
    let random_properties =
        loaded_item_random_properties_like_cpp(77, 456, Some(&properties), None);

    apply_loaded_item_instance_fields_like_cpp(
        &mut item,
        &effective_enchantments,
        random_properties,
    );

    assert_eq!(item.data().random_properties_id, 77);
    assert_eq!(item.data().property_seed, 0);
}

#[test]
fn loaded_missing_random_property_records_are_rejected_like_cpp() {
    let properties = wow_data::ItemRandomPropertiesStore::from_entries([]);
    let suffixes = wow_data::ItemRandomSuffixStore::from_entries([]);

    assert_eq!(
        loaded_item_random_properties_like_cpp(77, 456, Some(&properties), Some(&suffixes)),
        None
    );
    assert_eq!(
        loaded_item_random_properties_like_cpp(-77, 456, Some(&properties), Some(&suffixes)),
        None
    );
}

#[test]
fn loaded_refund_metadata_matches_cpp_load_cleanup() {
    let refundable_flags = (ItemFieldFlags::SOULBOUND | ItemFieldFlags::REFUNDABLE).bits();
    assert_eq!(
        loaded_item_refund_decision(refundable_flags, 7_200, Some(123), Some(45)),
        LoadedItemRefundDecision::Valid {
            paid_money: 123,
            paid_extended_cost: 45,
        }
    );
    assert_eq!(
        loaded_item_refund_decision(refundable_flags, 7_201, Some(123), Some(45)),
        LoadedItemRefundDecision::Clear {
            new_flags: ItemFieldFlags::SOULBOUND.bits(),
        }
    );
    assert_eq!(
        loaded_item_refund_decision(refundable_flags, 10, None, Some(45)),
        LoadedItemRefundDecision::Clear {
            new_flags: ItemFieldFlags::SOULBOUND.bits(),
        }
    );
    assert_eq!(
        loaded_item_refund_decision(ItemFieldFlags::SOULBOUND.bits(), 10, Some(123), Some(45)),
        LoadedItemRefundDecision::None
    );
}

#[test]
fn send_new_item_plan_maps_entity_fields_to_item_push_result_like_cpp() {
    use crate::item_push_result_from_send_new_item_plan;
    use wow_core::ObjectGuid;
    use wow_entities::{
        SendNewItemDelivery, SendNewItemDisplayText, SendNewItemInstancePlan, SendNewItemModifier,
        SendNewItemPlan,
    };
    use wow_packet::packets::item::{ItemMod, ItemPushResultDisplayType};

    let plan = SendNewItemPlan {
        player_guid: ObjectGuid::create_player(1, 42),
        item_guid: ObjectGuid::create_item(1, 500),
        item_entry: 9001,
        item_instance: SendNewItemInstancePlan {
            item_id: 9001,
            random_properties_seed: 456,
            random_properties_id: -77,
            modifications: vec![
                SendNewItemModifier {
                    value: 123,
                    modifier_type: 3,
                },
                SendNewItemModifier {
                    value: 25,
                    modifier_type: 5,
                },
            ],
        },
        slot: 4,
        slot_in_bag: 7,
        quest_log_item_id: 777,
        quantity: 3,
        quantity_in_inventory: 9,
        battle_pet_species_id: 123,
        battle_pet_breed_id: 0xBC,
        battle_pet_breed_quality: 0x1A,
        battle_pet_level: 25,
        pushed: true,
        created: false,
        display_text: SendNewItemDisplayText::EncounterLoot,
        dungeon_encounter_id: 615,
        is_encounter_loot: true,
        delivery: SendNewItemDelivery::Direct,
    };
    let packet = item_push_result_from_send_new_item_plan(&plan);

    assert_eq!(packet.player_guid, plan.player_guid);
    assert_eq!(packet.item_guid, plan.item_guid);
    assert_eq!(packet.slot, 4);
    assert_eq!(packet.slot_in_bag, 7);
    assert_eq!(packet.quest_log_item_id, 777);
    assert_eq!(packet.quantity, 3);
    assert_eq!(packet.quantity_in_inventory, 9);
    assert_eq!(packet.dungeon_encounter_id, 615);
    assert_eq!(
        packet.display_text,
        ItemPushResultDisplayType::EncounterLoot
    );
    assert!(packet.pushed);
    assert!(!packet.created);
    assert!(!packet.is_bonus_roll);
    assert!(packet.is_encounter_loot);
    assert_eq!(packet.item.item_id, 9001);
    assert_eq!(packet.item.random_properties_seed, 456);
    assert_eq!(packet.item.random_properties_id, -77);
    assert!(packet.item.item_bonus.is_none());
    assert_eq!(
        packet.item.modifications.values,
        vec![ItemMod::new(123, 3), ItemMod::new(25, 5)]
    );
}

#[test]
fn bank_move_quest_removal_follows_opcode_not_direction_like_cpp() {
    use crate::{
        InventoryStorageQuestChecksLikeCpp, InventoryStorageTargetLikeCpp,
        autostore_bank_quest_checks_like_cpp,
    };

    assert_eq!(
        autostore_bank_quest_checks_like_cpp(InventoryStorageTargetLikeCpp::Bank),
        InventoryStorageQuestChecksLikeCpp::None,
        "C++ AutoStore inventory-to-bank must select no quest check even though its target is Bank"
    );
    assert_eq!(
        autostore_bank_quest_checks_like_cpp(InventoryStorageTargetLikeCpp::Inventory),
        InventoryStorageQuestChecksLikeCpp::AutoStoreBankItemAdded
    );
}

#[test]
fn item_purchase_contents_skip_season_earned_currency_like_cpp() {
    use crate::vendor::item_purchase_contents_from_extended_cost;
    use wow_constants::ItemExtendedCostFlags;
    use wow_data::item::extended_cost::ItemExtendedCostEntry;

    let extended_cost = ItemExtendedCostEntry {
        id: 1,
        required_arena_rating: 0,
        arena_bracket: 0,
        flags: ItemExtendedCostFlags::REQUIRE_SEASON_EARNED_2,
        min_faction_id: 0,
        min_reputation: 0,
        required_achievement: 0,
        item_id: [100, 0, 0, 0, 0],
        item_count: [2, 0, 0, 0, 0],
        currency_id: [390, 391, 0, 0, 0],
        currency_count: [5, 7, 0, 0, 0],
    };

    let contents = item_purchase_contents_from_extended_cost(&extended_cost, 123);
    assert_eq!(contents.money, 123);
    assert_eq!(contents.items[0].item_id, 100);
    assert_eq!(contents.items[0].item_count, 2);
    assert_eq!(contents.currencies[0].currency_id, 390);
    assert_eq!(contents.currencies[0].currency_count, 5);
    assert_eq!(contents.currencies[1].currency_id, 0);
    assert_eq!(contents.currencies[1].currency_count, 0);
}
