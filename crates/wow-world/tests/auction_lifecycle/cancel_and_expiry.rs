// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[tokio::test]
async fn cancel_auction_with_bidder_charges_penalty_refunds_bidder_and_returns_item_like_cpp() {
    let world = AuctionWorldFixture::new();
    let mut alice = world.spawn_player(401, 40, "Alice", 5_000);
    let mut bob = world.spawn_player(402, 41, "Bob", 5_000);
    let item_guid = ObjectGuid::create_item(1, 9401);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item_guid, 2589, alice.guid, 2, false),
            9401,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.alliance_auctioneer,
            min_bid: 2_000,
            buyout_price: 5_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item_guid,
                use_count: 1,
            }],
        })
        .await;
    let auction_id = alice.find_auction_command_result().unwrap().0;
    let alice_after_deposit = world.with_player(alice.guid, Player::money);

    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            bid_amount: 2_000,
            tainted_by: None,
        })
        .await;
    let _ = bob.drain_packets();
    let _ = alice.drain_packets();

    // Alice cancels with active bidder (2_000) -> 5% cancel cost = 100c!
    alice
        .cx()
        .handle_auction_remove_item(AuctionRemoveItem {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            tainted_by: None,
        })
        .await;
    let cancel_cmd = alice.find_auction_command_result().unwrap();
    assert_eq!(cancel_cmd.1, AuctionCommandLikeCpp::Cancel as i32);
    assert_eq!(cancel_cmd.2, AuctionResultLikeCpp::Ok as i32);
    assert_eq!(
        world.with_player(alice.guid, Player::money),
        alice_after_deposit - 100
    );

    // Bob got his 2_000 bid refunded via mail; Alice got her item back via mail.
    world.with_player(bob.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        assert_eq!(p.mails_like_cpp()[0].money, 2_000);
    });
    world.with_player(alice.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        assert_eq!(p.mails_like_cpp()[0].items[0].item_guid, 9401);
    });
}

#[tokio::test]
async fn expire_due_auctions_goblin_cut_validation_and_startup_load_like_cpp() {
    let world = AuctionWorldFixture::new();
    let mut alice = world.spawn_player(501, 50, "Alice", 50_000);
    let mut bob = world.spawn_player(502, 51, "Bob", 50_000);

    // 1. Soulbound item rejected on sell
    let bound_guid = ObjectGuid::create_item(1, 9500);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(bound_guid, 6948, alice.guid, 1, true),
            9500,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.goblin_auctioneer,
            min_bid: 1_000,
            buyout_price: 2_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: bound_guid,
                use_count: 1,
            }],
        })
        .await;
    let bound_cmd = alice.find_auction_command_result().unwrap();
    assert_eq!(bound_cmd.2, AuctionResultLikeCpp::Inventory as i32);
    assert_eq!(bound_cmd.3, InventoryResult::TradeBoundItem as i32);

    // 2. List two auctions on Goblin house (15% cut!): one bid by Bob, one unbid.
    let item1 = ObjectGuid::create_item(1, 9501);
    let item2 = ObjectGuid::create_item(1, 9502);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item1, 2589, alice.guid, 1, false),
            9501,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START + 1
        ));
        assert!(p.trade_store_item_like_cpp(
            make_item(item2, 2589, alice.guid, 1, false),
            9502,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START + 2
        ));
    });
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.goblin_auctioneer,
            min_bid: 10_000,
            buyout_price: 20_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item1,
                use_count: 1,
            }],
        })
        .await;
    let a1 = alice.find_auction_command_result().unwrap().0;

    // Own bid rejected -> BidOwn
    alice
        .cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.goblin_auctioneer,
            auction_id: a1,
            bid_amount: 10_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        alice.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::BidOwn as i32
    );

    // Low bid rejected -> HigherBid
    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.goblin_auctioneer,
            auction_id: a1,
            bid_amount: 5_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        bob.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::HigherBid as i32
    );

    // Valid bid by Bob on a1
    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.goblin_auctioneer,
            auction_id: a1,
            bid_amount: 10_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        bob.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::Ok as i32
    );

    // Unbid auction a2
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.goblin_auctioneer,
            min_bid: 1_000,
            buyout_price: 2_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item2,
                use_count: 1,
            }],
        })
        .await;
    let _a2 = alice.find_auction_command_result().unwrap().0;

    // Expire both auctions!
    let future_now = GameTime::now().as_secs() as i64 + 100_000;
    let expired = world
        .auction_house
        .expire_due_auctions_like_cpp(future_now)
        .await;
    assert_eq!(expired.len(), 2);
    assert_eq!(
        world
            .auction_house
            .house_auction_count_like_cpp(AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP),
        0
    );

    let goblin_deposit = calculate_item_auction_deposit_like_cpp(
        AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP,
        1_000,
        AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
    );
    let goblin_cut = calculate_auction_house_cut_like_cpp(AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP, 10_000);
    assert_eq!(goblin_cut, 1_500);

    let won_settle = expired.iter().find(|e| e.had_bidder).expect("won settle");
    assert_eq!(won_settle.mails.len(), 2);
    assert_eq!(won_settle.mails[0].receiver_guid, bob.guid);
    assert_eq!(won_settle.mails[1].receiver_guid, alice.guid);
    assert_eq!(
        won_settle.mails[1].record.money,
        10_000 + goblin_deposit - goblin_cut
    );

    let unbid_settle = expired
        .iter()
        .find(|e| !e.had_bidder)
        .expect("unbid settle");
    assert_eq!(unbid_settle.mails.len(), 1);
    assert_eq!(unbid_settle.mails[0].receiver_guid, alice.guid);
    assert_eq!(unbid_settle.mails[0].items[0].object().guid(), item2);

    // 3. Startup DB hydration loads persisted auctions cleanly!
    world
        .port
        .loaded_rows
        .lock()
        .unwrap()
        .push(LoadedAuctionRowLikeCpp {
            id: 777,
            auction_house_id: AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            owner_guid: 501,
            bidder_guid: 502,
            min_bid: 1_000,
            buyout_or_unit_price: 5_000,
            deposit: 100,
            bid_amount: 1_500,
            start_time: 100,
            end_time: 99_999,
            server_flags: 0,
            item_guid: 9777,
            item_entry: 2589,
            item_count: 3,
            bidder_history: vec![502],
        });
    let hydrated = AuctionHouseMgrLikeCpp::new(Some(
        world.port.clone() as Arc<dyn AuctionHousePersistencePortLikeCpp>
    ));
    assert_eq!(hydrated.load_from_persistence_like_cpp(1).await.unwrap(), 1);
    let loaded = hydrated
        .get_auction_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, 777)
        .expect("hydrated auction 777");
    assert_eq!(loaded.bid_amount, 1_500);
    assert_eq!(loaded.item.count(), 3);
}
