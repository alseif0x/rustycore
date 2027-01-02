// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for W3-6 Auction House stack listing, `CanBeTraded` / bag guards,
//! and split-stack persistence delegation.

use wow_constants::auction::{
    AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, AUCTION_SHORT_TIME_MINUTES_LIKE_CPP, AuctionResultLikeCpp,
    calculate_item_auction_deposit_like_cpp,
};
use wow_constants::{
    InventoryResult, ItemBondingType, ItemClass, ItemContext, ItemFieldFlags, ItemFlags,
};
use wow_core::ObjectGuid;
use wow_entities::{INVENTORY_SLOT_BAG_START, Item, ItemCreateInfo, ItemStorageTemplate, Player};
use wow_world_core::auction::AuctionHouseMgrLikeCpp;

use super::validate_auction_sell_item_like_cpp;

fn make_player_item(
    owner: ObjectGuid,
    item_guid: ObjectGuid,
    entry: u32,
    slot: u8,
    count: u32,
) -> Item {
    let mut item = Item::new(0);
    item.initialize_created_state(ItemCreateInfo {
        guid: item_guid,
        item_id: entry,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        expiration: 0,
        spell_charges: [0; 5],
    });
    item.set_slot(slot);
    item.set_count(count);
    item
}

#[test]
fn auction_sell_validation_accepts_full_and_partial_stacks_and_scales_deposit_like_cpp() {
    let owner = ObjectGuid::create_player(1, 500);
    let item_guid = ObjectGuid::create_item(1, 7001);
    let mut player = Player::new(Some(1), false);
    player.set_money(50_000);
    let item = make_player_item(owner, item_guid, 2589, 35, 20);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(item);

    let mut template = ItemStorageTemplate::regular_item(2589, 20);
    template.sell_price = 100;

    // Partial stack (5 of 20): accepted with deposit scaled by use_count = 5.
    let (money, validated_item, partial_deposit) = validate_auction_sell_item_like_cpp(
        &player,
        item_guid,
        5,
        AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
        AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        false,
        |_| Some(template),
    )
    .expect("partial stack should be valid for auction listing");
    assert_eq!(money, 50_000);
    assert_eq!(validated_item.count(), 20);
    assert_eq!(
        partial_deposit,
        calculate_item_auction_deposit_like_cpp(
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            500,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        )
    );

    // Full stack (20 of 20): accepted with deposit scaled by use_count = 20.
    let (_, _, full_deposit) = validate_auction_sell_item_like_cpp(
        &player,
        item_guid,
        20,
        AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
        AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        false,
        |_| Some(template),
    )
    .expect("full stack should be valid for auction listing");
    assert_eq!(
        full_deposit,
        calculate_item_auction_deposit_like_cpp(
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            2_000,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        )
    );

    // Zero or over-stack use_count rejected as ItemNotFound.
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            item_guid,
            0,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(template),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::ItemNotFound as i32
        )
    );
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            item_guid,
            21,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(template),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::ItemNotFound as i32
        )
    );
}

#[test]
fn auction_sell_validation_enforces_can_be_traded_and_bag_guards_like_cpp() {
    let owner = ObjectGuid::create_player(1, 501);
    let mut player = Player::new(Some(1), false);
    let regular = ItemStorageTemplate::regular_item(2589, 20);

    // Already listed in AuctionHouseMgr.
    let g_listed = ObjectGuid::create_item(1, 8001);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(make_player_item(owner, g_listed, 2589, 35, 1));
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_listed,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            true,
            |_| Some(regular),
        )
        .unwrap_err(),
        (AuctionResultLikeCpp::DatabaseError, 0)
    );

    // Equipped armor slot.
    let g_equipped = ObjectGuid::create_item(1, 8002);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(make_player_item(owner, g_equipped, 2589, 4, 1));
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_equipped,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(regular),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::CantSwap as i32
        )
    );

    // Soulbound, refundable, loot-generated, and limited-duration items.
    let g_bound = ObjectGuid::create_item(1, 8003);
    let mut bound_item = make_player_item(owner, g_bound, 2589, 36, 1);
    bound_item.set_binding(true);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(bound_item);
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_bound,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(regular),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::TradeBoundItem as i32
        )
    );

    let g_refund = ObjectGuid::create_item(1, 8004);
    let mut refund_item = make_player_item(owner, g_refund, 2589, 37, 1);
    refund_item.set_item_flag(ItemFieldFlags::REFUNDABLE);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(refund_item);
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_refund,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(regular),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::TradeBoundItem as i32
        )
    );

    let g_loot = ObjectGuid::create_item(1, 8005);
    let mut loot_item = make_player_item(owner, g_loot, 2589, 38, 1);
    loot_item.set_loot_generated(true);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(loot_item);
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_loot,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(regular),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::TradeBoundItem as i32
        )
    );

    let g_timed = ObjectGuid::create_item(1, 8006);
    let mut timed_item = make_player_item(owner, g_timed, 2589, 39, 1);
    timed_item.set_expiration(3600);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(timed_item);
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_timed,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(regular),
        )
        .unwrap_err(),
        (AuctionResultLikeCpp::DatabaseError, 0)
    );

    // Conjured, account-bound, and quest templates.
    for mut bad_template in [
        {
            let mut t = regular;
            t.flags = ItemFlags::CONJURED;
            t
        },
        {
            let mut t = regular;
            t.flags = ItemFlags::IS_BOUND_TO_ACCOUNT;
            t
        },
        {
            let mut t = regular;
            t.bonding = ItemBondingType::Quest;
            t
        },
        {
            let mut t = regular;
            t.class_id = ItemClass::Quest;
            t
        },
    ] {
        bad_template.entry = 2589;
        assert_eq!(
            validate_auction_sell_item_like_cpp(
                &player,
                g_listed,
                1,
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
                false,
                |_| Some(bad_template),
            )
            .unwrap_err(),
            (
                AuctionResultLikeCpp::Inventory,
                InventoryResult::TradeBoundItem as i32
            )
        );
    }

    // Equipped empty bag (slot 30) rejected (`Item::CanBeTraded` `IsBagPos`), and
    // non-empty bag rejected with `DestroyNonemptyBag`.
    let g_bag = ObjectGuid::create_item(1, 8007);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(make_player_item(
            owner,
            g_bag,
            4500,
            INVENTORY_SLOT_BAG_START,
            1,
        ));
    player
        .register_bag_storage(INVENTORY_SLOT_BAG_START, g_bag, 16)
        .expect("equipped bag storage registration should succeed");
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_bag,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(regular),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::CantSwap as i32
        )
    );
    let g_child = ObjectGuid::create_item(1, 8008);
    player
        .store_bag_item(INVENTORY_SLOT_BAG_START, 0, g_child)
        .expect("storing child item into equipped bag should succeed");
    assert_eq!(
        validate_auction_sell_item_like_cpp(
            &player,
            g_bag,
            1,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            false,
            |_| Some(regular),
        )
        .unwrap_err(),
        (
            AuctionResultLikeCpp::Inventory,
            InventoryResult::DestroyNonemptyBag as i32
        )
    );
}

#[test]
fn auction_split_stack_sell_persists_clone_and_tracks_item_guid_like_cpp() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let mgr = AuctionHouseMgrLikeCpp::new(None);
        let owner = ObjectGuid::create_player(1, 600);
        let src_guid = ObjectGuid::create_item(1, 9001);
        let source = make_player_item(owner, src_guid, 2589, 35, 20);
        let clone_guid = mgr.allocate_fallback_split_item_guid_like_cpp(1);
        let clone = source.clone_item_for_store(clone_guid, Some(owner), 5);

        let (auction_id, money_after) = mgr
            .sell_split_item_checked_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                owner,
                10,
                10_000,
                src_guid,
                15,
                clone,
                String::new(),
                String::new(),
                500,
                2_000,
                100,
                AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            )
            .await
            .expect("split stack listing should succeed");

        assert_eq!(money_after, 9_900);
        assert!(mgr.has_item_guid_like_cpp(clone_guid));
        assert!(!mgr.has_item_guid_like_cpp(src_guid));
        let posting = mgr
            .get_auction_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, auction_id)
            .expect("split auction posting should exist");
        assert_eq!(posting.item.object().guid(), clone_guid);
        assert_eq!(posting.item.count(), 5);
    });
}
