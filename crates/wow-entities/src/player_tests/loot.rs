//! Loot scenarios for [`super`].
//!
//! Split out of player_tests.rs under #628; assertions and
//! registrations are unchanged and shared fixtures stay in the parent module.

use super::*;

#[test]
fn player_flags_and_loot_guid_mark_playerdata_bits() {
    let mut player = Player::new(None, false);

    player.set_player_flag(0x20);
    player.set_player_flag_ex(0x04);
    player.set_loot_guid(ObjectGuid::new(9, 3));
    player.set_bank_bag_slot_count(6);
    player.set_primary_specialization(62);
    player.set_honor_level_like_cpp(3);

    assert!(player.has_player_flag(0x20));
    assert!(player.has_player_flag_ex(0x04));
    assert_eq!(player.data().loot_target_guid, ObjectGuid::new(9, 3));
    assert_eq!(player.data().num_bank_slots, 6);
    assert_eq!(player.data().current_spec_id, 62);
    assert_eq!(player.data().honor_level, 3);
    assert!(
        player
            .player_data_changes_mask()
            .is_set(PLAYER_DATA_PARENT_BIT)
    );
    assert!(
        player
            .player_data_changes_mask()
            .is_set(PLAYER_DATA_FLAGS_BIT)
    );
    assert!(
        player
            .player_data_changes_mask()
            .is_set(PLAYER_DATA_FLAGS_EX_BIT)
    );
    assert!(
        player
            .player_data_changes_mask()
            .is_set(PLAYER_DATA_LOOT_TARGET_GUID_BIT)
    );
    assert!(
        player
            .player_data_changes_mask()
            .is_set(PLAYER_DATA_NUM_BANK_SLOTS_BIT)
    );
    assert!(
        player
            .player_data_changes_mask()
            .is_set(PLAYER_DATA_CURRENT_SPEC_ID_BIT)
    );
    assert!(
        player
            .player_data_changes_mask()
            .is_set(PLAYER_DATA_HONOR_LEVEL_BIT)
    );

    player.remove_player_flag(0x20);
    player.remove_player_flag_ex(0x04);
    assert!(!player.has_player_flag(0x20));
    assert!(!player.has_player_flag_ex(0x04));
}
#[test]
fn money_matches_cpp_modify_clamps_and_active_playerdata_coinage_bit() {
    let mut player = Player::new(None, false);

    player.set_money(100);
    assert_eq!(player.active_data().coinage, 100);
    assert!(
        player
            .active_player_data_changes_mask()
            .is_set(ACTIVE_PLAYER_DATA_COINAGE_BIT)
    );

    assert!(player.modify_money(-150));
    assert_eq!(player.active_data().coinage, 0);

    player.set_money(MAX_MONEY_AMOUNT - 1);
    assert!(!player.modify_money(2));
    assert_eq!(player.active_data().coinage, MAX_MONEY_AMOUNT - 1);
    assert!(!player.modify_money(i64::MAX));
    assert_eq!(player.active_data().coinage, MAX_MONEY_AMOUNT - 1);

    assert!(player.modify_money(1));
    assert_eq!(player.active_data().coinage, MAX_MONEY_AMOUNT);
}

#[test]
fn store_bag_item_object_mutates_bag_branch_like_cpp_storeitem() {
    let owner = ObjectGuid::create_player(1, 42);
    let bag_guid = ObjectGuid::create_item(1, 800);
    let item_guid = ObjectGuid::create_item(1, 801);
    let mut player = Player::new(None, false);
    let mut bag = Bag::default();
    let mut item = Item::default();

    player.unit_mut().world_mut().object_mut().create(owner);
    bag.try_initialize_created_state(crate::BagCreateInfo {
        guid: bag_guid,
        item_id: 100,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        container_slots: 4,
    })
    .unwrap();
    bag.item_mut().set_slot(INVENTORY_SLOT_BAG_START);
    bag.item_mut().force_state(ItemUpdateState::Unchanged);
    bag.clear_container_data_changes();
    item.object_mut().create(item_guid);
    item.set_bonding(ItemBondingType::Quest);
    item.force_state(ItemUpdateState::Unchanged);

    player
        .register_bag_storage(INVENTORY_SLOT_BAG_START, bag_guid, 4)
        .unwrap();
    player
        .store_bag_item_object(INVENTORY_SLOT_BAG_START, &mut bag, 2, &mut item, 3)
        .unwrap();

    assert_eq!(
        player.get_item_by_pos(INVENTORY_SLOT_BAG_START, 2),
        Some(item_guid)
    );
    assert_eq!(bag.item_by_pos(2), Some(item_guid));
    assert_eq!(item.count(), 3);
    assert_eq!(item.data().contained_in, bag_guid);
    assert_eq!(item.owner_guid(), owner);
    assert_eq!(item.container_guid(), bag_guid);
    assert_eq!(item.bag_slot(), INVENTORY_SLOT_BAG_START);
    assert_eq!(item.slot(), 2);
    assert!(item.is_soul_bound());
    assert_eq!(item.update_state(), ItemUpdateState::Changed);
    assert_eq!(bag.item().update_state(), ItemUpdateState::Changed);
    assert!(
        bag.container_data_changes_mask()
            .is_set(crate::CONTAINER_DATA_SLOTS_FIRST_BIT + 2)
    );
}
#[test]
fn store_bag_item_object_rejects_mismatched_or_occupied_bag_slot() {
    let owner = ObjectGuid::create_player(1, 42);
    let registered_bag = ObjectGuid::create_item(1, 810);
    let actual_bag = ObjectGuid::create_item(1, 811);
    let existing = ObjectGuid::create_item(1, 812);
    let mut player = Player::new(None, false);
    let mut bag = Bag::default();
    let mut item = Item::default();

    bag.try_initialize_created_state(crate::BagCreateInfo {
        guid: actual_bag,
        item_id: 100,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        container_slots: 4,
    })
    .unwrap();
    item.object_mut().create(ObjectGuid::create_item(1, 813));
    player
        .register_bag_storage(INVENTORY_SLOT_BAG_START, registered_bag, 4)
        .unwrap();

    assert_eq!(
        player.store_bag_item_object(INVENTORY_SLOT_BAG_START, &mut bag, 2, &mut item, 1),
        Err(PlayerStorageError::MismatchedBagGuid {
            bag: INVENTORY_SLOT_BAG_START,
            expected: registered_bag,
            actual: actual_bag,
        })
    );

    player
        .register_bag_storage(INVENTORY_SLOT_BAG_START + 1, actual_bag, 4)
        .unwrap();
    player
        .store_bag_item(INVENTORY_SLOT_BAG_START + 1, 2, existing)
        .unwrap();
    assert_eq!(
        player.store_bag_item_object(INVENTORY_SLOT_BAG_START + 1, &mut bag, 2, &mut item, 1),
        Err(PlayerStorageError::OccupiedBagItemSlot {
            bag: INVENTORY_SLOT_BAG_START + 1,
            slot: 2,
        })
    );
    assert_eq!(item.count(), 0);
    assert_eq!(bag.item_by_pos(2), None);
}
#[test]
fn store_cloned_bag_item_object_keeps_source_and_stores_clone_like_cpp_storeitem_clone() {
    let owner = ObjectGuid::create_player(1, 42);
    let bag_guid = ObjectGuid::create_item(1, 860);
    let source_guid = ObjectGuid::create_item(1, 861);
    let clone_guid = ObjectGuid::create_item(1, 862);
    let mut player = Player::new(None, false);
    let mut bag = Bag::default();
    let mut source = Item::default();

    player.unit_mut().world_mut().object_mut().create(owner);
    bag.try_initialize_created_state(crate::BagCreateInfo {
        guid: bag_guid,
        item_id: 100,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        container_slots: 4,
    })
    .unwrap();
    bag.item_mut().set_slot(INVENTORY_SLOT_BAG_START);
    source.object_mut().create(source_guid);
    source.object_mut().set_entry(6948);
    source.set_count(8);
    source.set_bonding(ItemBondingType::OnEquip);
    source.set_item_flag(ItemFieldFlags::REFUNDABLE | ItemFieldFlags::BOP_TRADEABLE);
    source.force_state(ItemUpdateState::Unchanged);

    player
        .register_bag_storage(INVENTORY_SLOT_BAG_START, bag_guid, 4)
        .unwrap();
    let cloned = player
        .store_cloned_bag_item_object(
            INVENTORY_SLOT_BAG_START,
            &mut bag,
            2,
            &source,
            clone_guid,
            3,
        )
        .unwrap();

    assert_eq!(source.object().guid(), source_guid);
    assert_eq!(source.count(), 8);
    assert!(source.is_refundable());
    assert!(source.is_bop_tradeable());
    assert_eq!(source.update_state(), ItemUpdateState::Unchanged);
    assert_eq!(
        player.get_item_by_pos(INVENTORY_SLOT_BAG_START, 2),
        Some(clone_guid)
    );
    assert_eq!(bag.item_by_pos(2), Some(clone_guid));
    assert_eq!(cloned.object().guid(), clone_guid);
    assert_eq!(cloned.object().entry(), 6948);
    assert_eq!(cloned.count(), 3);
    assert_eq!(cloned.owner_guid(), owner);
    assert!(!cloned.is_soul_bound());
    assert!(!cloned.is_refundable());
    assert!(!cloned.is_bop_tradeable());
    assert_eq!(cloned.container_guid(), bag_guid);
    assert_eq!(cloned.bag_slot(), INVENTORY_SLOT_BAG_START);
    assert_eq!(cloned.slot(), 2);
    assert_eq!(cloned.update_state(), ItemUpdateState::New);
}
#[test]
fn split_item_to_empty_bag_item_object_matches_cpp_split_allocation() {
    let owner = ObjectGuid::create_player(1, 42);
    let bag_guid = ObjectGuid::create_item(1, 870);
    let source_guid = ObjectGuid::create_item(1, 871);
    let clone_guid = ObjectGuid::create_item(1, 872);
    let mut player = Player::new(None, false);
    let mut bag = Bag::default();
    let mut source = Item::default();

    player.unit_mut().world_mut().object_mut().create(owner);
    bag.try_initialize_created_state(crate::BagCreateInfo {
        guid: bag_guid,
        item_id: 100,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        container_slots: 4,
    })
    .unwrap();
    bag.item_mut().set_slot(INVENTORY_SLOT_BAG_START);
    source.object_mut().create(source_guid);
    source.object_mut().set_entry(6948);
    source.set_count(8);
    source.set_item_flag(ItemFieldFlags::REFUNDABLE | ItemFieldFlags::BOP_TRADEABLE);
    bag.store_item(1, &mut source);
    source.force_state(ItemUpdateState::Unchanged);

    player
        .register_bag_storage(INVENTORY_SLOT_BAG_START, bag_guid, 4)
        .unwrap();
    player
        .store_bag_item(INVENTORY_SLOT_BAG_START, 1, source_guid)
        .unwrap();
    let cloned = player
        .split_item_to_empty_bag_item_object(
            INVENTORY_SLOT_BAG_START,
            &mut bag,
            2,
            &mut source,
            clone_guid,
            3,
        )
        .unwrap();

    assert_eq!(source.count(), 5);
    assert_eq!(source.update_state(), ItemUpdateState::Changed);
    assert_eq!(
        player.get_item_by_pos(INVENTORY_SLOT_BAG_START, 1),
        Some(source_guid)
    );
    assert_eq!(
        player.get_item_by_pos(INVENTORY_SLOT_BAG_START, 2),
        Some(clone_guid)
    );
    assert_eq!(bag.item_by_pos(1), Some(source_guid));
    assert_eq!(bag.item_by_pos(2), Some(clone_guid));
    assert_eq!(cloned.object().guid(), clone_guid);
    assert_eq!(cloned.count(), 3);
    assert!(!cloned.is_refundable());
    assert!(!cloned.is_bop_tradeable());
    assert_eq!(cloned.update_state(), ItemUpdateState::New);
}
#[test]
fn split_item_rejects_zero_all_or_too_many_like_cpp_guards() {
    let mut player = Player::new(None, false);
    let mut source = Item::default();
    source.object_mut().create(ObjectGuid::create_item(1, 880));
    source.set_count(8);

    assert_eq!(
        player.split_item_to_empty_top_level_object(
            INVENTORY_SLOT_ITEM_START,
            &mut source,
            ObjectGuid::create_item(1, 881),
            0,
        ),
        Err(PlayerStorageError::InvalidSplitCount {
            available: 8,
            requested: 0,
        })
    );
    assert_eq!(
        player.split_item_to_empty_top_level_object(
            INVENTORY_SLOT_ITEM_START,
            &mut source,
            ObjectGuid::create_item(1, 882),
            8,
        ),
        Err(PlayerStorageError::InvalidSplitCount {
            available: 8,
            requested: 8,
        })
    );
    assert_eq!(
        player.split_item_to_empty_top_level_object(
            INVENTORY_SLOT_ITEM_START,
            &mut source,
            ObjectGuid::create_item(1, 883),
            9,
        ),
        Err(PlayerStorageError::TooFewItemsToSplit {
            available: 8,
            requested: 9,
        })
    );
    assert_eq!(source.count(), 8);
    assert_eq!(source.update_state(), ItemUpdateState::New);
}
#[test]
fn split_item_rejects_loot_and_trade_states_in_cpp_order() {
    let mut player = Player::new(None, false);
    let mut source = Item::default();
    source.object_mut().create(ObjectGuid::create_item(1, 884));
    source.set_count(8);
    source.set_loot_generated(true);
    source.set_in_trade(true);

    assert_eq!(
        player.split_item_to_empty_top_level_object(
            INVENTORY_SLOT_ITEM_START,
            &mut source,
            ObjectGuid::create_item(1, 885),
            8,
        ),
        Err(PlayerStorageError::SplitItemLootGenerated)
    );

    source.set_loot_generated(false);
    assert_eq!(
        player.split_item_to_empty_top_level_object(
            INVENTORY_SLOT_ITEM_START,
            &mut source,
            ObjectGuid::create_item(1, 886),
            8,
        ),
        Err(PlayerStorageError::InvalidSplitCount {
            available: 8,
            requested: 8,
        })
    );
    assert_eq!(
        player.split_item_to_empty_top_level_object(
            INVENTORY_SLOT_ITEM_START,
            &mut source,
            ObjectGuid::create_item(1, 887),
            3,
        ),
        Err(PlayerStorageError::SplitItemInTrade)
    );
    assert_eq!(source.count(), 8);
    assert_eq!(source.update_state(), ItemUpdateState::New);
}
#[test]
fn merge_top_level_item_stack_object_matches_cpp_existing_stack_branch() {
    let owner = ObjectGuid::create_player(1, 42);
    let existing_guid = ObjectGuid::create_item(1, 820);
    let incoming_guid = ObjectGuid::create_item(1, 821);
    let mut player = Player::new(None, false);
    let mut existing = Item::default();
    let mut incoming = Item::default();

    player.unit_mut().world_mut().object_mut().create(owner);
    existing.object_mut().create(existing_guid);
    existing.set_bonding(ItemBondingType::OnEquip);
    existing.set_count(5);
    existing.force_state(ItemUpdateState::Unchanged);
    incoming.object_mut().create(incoming_guid);
    incoming.set_item_flag(ItemFieldFlags::REFUNDABLE | ItemFieldFlags::BOP_TRADEABLE);
    incoming.set_refund_recipient(ObjectGuid::create_player(1, 99));
    incoming.set_paid_money(10);
    incoming.set_paid_extended_cost(20);
    incoming.force_state(ItemUpdateState::Unchanged);

    player
        .store_top_level_item(INVENTORY_SLOT_BAG_START, existing_guid)
        .unwrap();
    player
        .merge_top_level_item_stack_object(
            INVENTORY_SLOT_BAG_START,
            &mut existing,
            &mut incoming,
            3,
        )
        .unwrap();

    assert_eq!(existing.count(), 8);
    assert!(existing.is_soul_bound());
    assert_eq!(existing.update_state(), ItemUpdateState::Changed);
    assert_eq!(incoming.owner_guid(), owner);
    assert!(!incoming.is_refundable());
    assert!(!incoming.is_bop_tradeable());
    assert_eq!(incoming.refund_recipient(), ObjectGuid::EMPTY);
    assert_eq!(incoming.paid_money(), 0);
    assert_eq!(incoming.paid_extended_cost(), 0);
    assert_eq!(incoming.update_state(), ItemUpdateState::Removed);
}
#[test]
fn merge_top_level_item_stack_object_rejects_empty_or_mismatched_slot() {
    let expected = ObjectGuid::create_item(1, 830);
    let actual = ObjectGuid::create_item(1, 831);
    let mut player = Player::new(None, false);
    let mut existing = Item::default();
    let mut incoming = Item::default();
    existing.object_mut().create(actual);

    assert_eq!(
        player.merge_top_level_item_stack_object(
            INVENTORY_SLOT_ITEM_START,
            &mut existing,
            &mut incoming,
            1,
        ),
        Err(PlayerStorageError::EmptyPlayerSlot(
            INVENTORY_SLOT_ITEM_START
        ))
    );

    player
        .store_top_level_item(INVENTORY_SLOT_ITEM_START, expected)
        .unwrap();
    assert_eq!(
        player.merge_top_level_item_stack_object(
            INVENTORY_SLOT_ITEM_START,
            &mut existing,
            &mut incoming,
            1,
        ),
        Err(PlayerStorageError::MismatchedItemGuid {
            slot: INVENTORY_SLOT_ITEM_START,
            expected,
            actual,
        })
    );
}
#[test]
fn merge_bag_item_stack_object_matches_cpp_existing_stack_branch() {
    let owner = ObjectGuid::create_player(1, 42);
    let bag_guid = ObjectGuid::create_item(1, 840);
    let existing_guid = ObjectGuid::create_item(1, 841);
    let incoming_guid = ObjectGuid::create_item(1, 842);
    let mut player = Player::new(None, false);
    let mut bag = Bag::default();
    let mut existing = Item::default();
    let mut incoming = Item::default();

    player.unit_mut().world_mut().object_mut().create(owner);
    bag.try_initialize_created_state(crate::BagCreateInfo {
        guid: bag_guid,
        item_id: 100,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        container_slots: 4,
    })
    .unwrap();
    bag.item_mut().set_slot(INVENTORY_SLOT_BAG_START);
    bag.item_mut().force_state(ItemUpdateState::Unchanged);
    existing.object_mut().create(existing_guid);
    existing.set_bonding(ItemBondingType::OnEquip);
    existing.set_count(5);
    existing.force_state(ItemUpdateState::Unchanged);
    incoming.object_mut().create(incoming_guid);
    incoming.set_item_flag(ItemFieldFlags::REFUNDABLE | ItemFieldFlags::BOP_TRADEABLE);
    incoming.set_refund_recipient(ObjectGuid::create_player(1, 99));
    incoming.set_paid_money(10);
    incoming.set_paid_extended_cost(20);
    incoming.force_state(ItemUpdateState::Unchanged);
    bag.store_item(2, &mut existing);

    player
        .register_bag_storage(INVENTORY_SLOT_BAG_START, bag_guid, 4)
        .unwrap();
    player
        .store_bag_item(INVENTORY_SLOT_BAG_START, 2, existing_guid)
        .unwrap();
    player
        .merge_bag_item_stack_object(
            INVENTORY_SLOT_BAG_START,
            &bag,
            2,
            &mut existing,
            &mut incoming,
            3,
        )
        .unwrap();

    assert_eq!(
        player.get_item_by_pos(INVENTORY_SLOT_BAG_START, 2),
        Some(existing_guid)
    );
    assert_eq!(bag.item_by_pos(2), Some(existing_guid));
    assert_eq!(existing.count(), 8);
    assert!(!existing.is_soul_bound());
    assert_eq!(existing.update_state(), ItemUpdateState::Changed);
    assert_eq!(bag.item().update_state(), ItemUpdateState::Unchanged);
    assert_eq!(incoming.owner_guid(), owner);
    assert!(!incoming.is_refundable());
    assert!(!incoming.is_bop_tradeable());
    assert_eq!(incoming.refund_recipient(), ObjectGuid::EMPTY);
    assert_eq!(incoming.paid_money(), 0);
    assert_eq!(incoming.paid_extended_cost(), 0);
    assert_eq!(incoming.update_state(), ItemUpdateState::Removed);
}
