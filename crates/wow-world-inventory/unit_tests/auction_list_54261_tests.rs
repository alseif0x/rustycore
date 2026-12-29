// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for `3.4.3.54261` Auction House browse filtering, sorting,
//! pagination, owner/bidder listing, and pending sales serialization.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use wow_constants::ItemContext;
use wow_constants::ServerOpcodes;
use wow_constants::auction::{
    AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, AUCTION_HOUSE_HORDE_ID_LIKE_CPP,
    AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
};
use wow_constants::mail::{mail_check_mask, mail_message_type, mail_state, mail_stationery};
use wow_core::ObjectGuid;
use wow_data::{ItemRecord, ItemSearchNameEntry, ItemSearchNameStore, ItemStore};
use wow_entities::{Item, ItemCreateInfo, Player, PlayerMailRecord};
use wow_packet::packets::auction::AuctionItem;
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::misc::{
    AuctionListBidderItemsRequest, AuctionListFilterClass, AuctionListFilterSubClass,
    AuctionListItemsRequest,
};
use wow_packet::{ServerPacket, WorldPacket};
use wow_world_core::auction::AuctionHouseMgrLikeCpp;
use wow_world_core::catalogs::item::ItemCatalogsLikeCpp;

use super::{
    AUCTION_LIST_PAGE_SIZE_LIKE_CPP, AuctionUsablePlayerContextLikeCpp,
    build_bidder_items_with_outbids_like_cpp, build_pending_sales_result_like_cpp,
    filter_sort_page_browse_items_like_cpp, paginate_owner_items_like_cpp,
};

fn make_catalogs() -> ItemCatalogsLikeCpp {
    let items = vec![
        ItemRecord {
            id: 1001,
            class_id: 2,    // Weapon
            subclass_id: 7, // Sword
            material: 1,
            inventory_type: 13, // One-Hand
            sheathe_type: 3,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
        ItemRecord {
            id: 1002,
            class_id: 4,    // Armor
            subclass_id: 1, // Cloth
            material: 7,
            inventory_type: 20, // Robe (matches Chest bit 5!)
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
        ItemRecord {
            id: 1003,
            class_id: 7,    // Trade Goods
            subclass_id: 5, // Cloth
            material: 7,
            inventory_type: 0,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
    ];
    let search_entries = vec![
        ItemSearchNameEntry {
            id: 1001,
            allowable_race: -1,
            display: "Cobalt Blade".to_string(),
            overall_quality_id: 3, // Rare
            expansion_id: 2,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: 1 << 0, // Warrior only
            required_level: 72,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 160,
            flags: [0; 4],
        },
        ItemSearchNameEntry {
            id: 1002,
            allowable_race: 1 << 0, // Human only
            display: "Frostweave Robe".to_string(),
            overall_quality_id: 2, // Uncommon
            expansion_id: 2,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: -1,
            required_level: 78,
            required_skill: 197, // Tailoring
            required_skill_rank: 350,
            required_ability: 0,
            item_level: 175,
            flags: [0; 4],
        },
        ItemSearchNameEntry {
            id: 1003,
            allowable_race: -1,
            display: "Frostweave".to_string(),
            overall_quality_id: 1, // Common
            expansion_id: 2,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: -1,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 75,
            flags: [0; 4],
        },
    ];
    ItemCatalogsLikeCpp {
        store: Some(Arc::new(ItemStore::from_records(items))),
        search_name_store: Some(Arc::new(ItemSearchNameStore::from_entries(search_entries))),
        ..Default::default()
    }
}

fn make_auction_item(
    auction_id: i32,
    item_id: i32,
    count: i32,
    min_bid: u64,
    buyout: u64,
    duration_left: i32,
) -> AuctionItem {
    AuctionItem {
        item: Some(ItemInstance {
            item_id,
            ..Default::default()
        }),
        count,
        auction_id,
        owner: ObjectGuid::create_player(1, auction_id as i64),
        min_bid: Some(min_bid),
        buyout_price: (buyout > 0).then_some(buyout),
        duration_left,
        censor_server_side_info: true,
        censor_bid_info: false,
        ..Default::default()
    }
}

fn make_real_item(guid_counter: i64, entry: u32, count: u32, owner: ObjectGuid) -> Item {
    let mut item = Item::new(1_700_000_000);
    item.initialize_created_state(ItemCreateInfo {
        guid: ObjectGuid::create_item(1, guid_counter),
        item_id: entry,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        expiration: 0,
        spell_charges: [0; 5],
    });
    item.set_count(count);
    item
}

#[test]
fn browse_filters_by_name_exact_match_level_quality_and_class_inv_type() {
    let catalogs = make_catalogs();
    let pool = vec![
        make_auction_item(1, 1001, 1, 5_000, 12_000, 10_000),
        make_auction_item(2, 1002, 1, 2_000, 6_000, 20_000),
        make_auction_item(3, 1003, 20, 1_000, 4_000, 30_000),
    ];

    // Substring match (case-insensitive) matches both Frostweave items.
    let sub_req = AuctionListItemsRequest {
        quality: -1,
        name: "frostweave".to_string(),
        exact_match: false,
        ..Default::default()
    };
    let sub_res = filter_sort_page_browse_items_like_cpp(
        pool.clone(),
        &catalogs,
        &sub_req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(sub_res.total_count, 2);
    assert_eq!(
        sub_res
            .items
            .iter()
            .map(|i| i.auction_id)
            .collect::<Vec<_>>(),
        vec![2, 3]
    );

    // Exact match matches ONLY "Frostweave" (item 1003), not "Frostweave Robe".
    let exact_req = AuctionListItemsRequest {
        quality: -1,
        name: "FROSTWEAVE".to_string(),
        exact_match: true,
        ..Default::default()
    };
    let exact_res = filter_sort_page_browse_items_like_cpp(
        pool.clone(),
        &catalogs,
        &exact_req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(exact_res.total_count, 1);
    assert_eq!(exact_res.items[0].auction_id, 3);

    // Level range [70..=75] + quality >= 3 matches only Cobalt Blade (req_level 72, Rare=3).
    let lvl_req = AuctionListItemsRequest {
        min_level: 70,
        max_level: 75,
        quality: 3,
        ..Default::default()
    };
    let lvl_res = filter_sort_page_browse_items_like_cpp(
        pool.clone(),
        &catalogs,
        &lvl_req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(lvl_res.total_count, 1);
    assert_eq!(lvl_res.items[0].auction_id, 1);

    // ClassFilter: Armor (4) / Cloth (1) / Chest mask (1 << 5) matches Robe (inv_type 20)!
    let chest_req = AuctionListItemsRequest {
        quality: -1,
        class_filters: vec![AuctionListFilterClass {
            item_class: 4,
            sub_class_filters: vec![AuctionListFilterSubClass {
                inv_type_mask: 1u64 << 5,
                item_subclass: 1,
            }],
        }],
        ..Default::default()
    };
    let chest_res = filter_sort_page_browse_items_like_cpp(
        pool,
        &catalogs,
        &chest_req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(chest_res.total_count, 1);
    assert_eq!(chest_res.items[0].auction_id, 2);
}

#[test]
fn browse_only_usable_checks_level_class_race_and_skill_rank() {
    let catalogs = make_catalogs();
    let pool = vec![
        make_auction_item(1, 1001, 1, 5_000, 12_000, 10_000), // lvl 72, Warrior
        make_auction_item(2, 1002, 1, 2_000, 6_000, 20_000),  // lvl 78, Human, Tailoring 350
        make_auction_item(3, 1003, 20, 1_000, 4_000, 30_000), // unrestricted
    ];

    let req = AuctionListItemsRequest {
        quality: -1,
        only_usable: true,
        ..Default::default()
    };

    // Level 75 Orc (race=2) Warrior (class=1), no Tailoring: can use Cobalt Blade + Cloth, NOT Robe.
    let warrior = AuctionUsablePlayerContextLikeCpp {
        level: 75,
        class: 1,
        race: 2,
        skills: HashMap::new(),
        known_spells: HashSet::new(),
    };
    let res_warrior = filter_sort_page_browse_items_like_cpp(
        pool.clone(),
        &catalogs,
        &req,
        Some(&warrior),
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert!(res_warrior.only_usable);
    assert_eq!(
        res_warrior
            .items
            .iter()
            .map(|i| i.auction_id)
            .collect::<Vec<_>>(),
        vec![1, 3]
    );

    // Level 80 Human (race=1) Mage (class=8) with Tailoring 375: can use Robe + Cloth, NOT Blade.
    let mut skills = HashMap::new();
    skills.insert(197, 375);
    let mage = AuctionUsablePlayerContextLikeCpp {
        level: 80,
        class: 8,
        race: 1,
        skills,
        known_spells: HashSet::new(),
    };
    let res_mage = filter_sort_page_browse_items_like_cpp(
        pool,
        &catalogs,
        &req,
        Some(&mage),
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(
        res_mage
            .items
            .iter()
            .map(|i| i.auction_id)
            .collect::<Vec<_>>(),
        vec![2, 3]
    );
}

#[test]
fn browse_sorts_and_paginates_50_item_window_and_get_all_full_list() {
    let catalogs = make_catalogs();
    let pool: Vec<AuctionItem> = (1..=65)
        .map(|i| {
            make_auction_item(
                i,
                1003,
                1,
                u64::from(i as u32) * 100,
                u64::from((66 - i) as u32) * 100,
                10_000,
            )
        })
        .collect();

    // Sort by Buyout (col=2) ascending (reverse=0), page 1 (offset=50).
    let req = AuctionListItemsRequest {
        quality: -1,
        offset: 50,
        sort_count: 1,
        data: vec![2, 0],
        ..Default::default()
    };
    let page2 = filter_sort_page_browse_items_like_cpp(
        pool.clone(),
        &catalogs,
        &req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(page2.total_count, 65);
    assert_eq!(page2.items.len(), 15);
    assert_eq!(page2.items[0].buyout_price, Some(5_100));
    assert_eq!(page2.items[14].buyout_price, Some(6_500));

    // Full list mode (`page_limit = None`, e.g. get_all) returns all 65 sorted rows.
    let req_all = AuctionListItemsRequest {
        quality: -1,
        offset: 0,
        sort_count: 1,
        data: vec![2, 1], // Buyout descending
        ..Default::default()
    };
    let all = filter_sort_page_browse_items_like_cpp(pool, &catalogs, &req_all, None, None);
    assert_eq!(all.total_count, 65);
    assert_eq!(all.items.len(), 65);
    assert_eq!(all.items[0].buyout_price, Some(6_500));
    assert_eq!(all.items[64].buyout_price, Some(100));
}

#[tokio::test]
async fn owner_and_bidder_lists_honor_house_isolation_and_outbid_ids() {
    let mgr = AuctionHouseMgrLikeCpp::new(None);
    let alice = ObjectGuid::create_player(1, 10);
    let bob = ObjectGuid::create_player(1, 11);
    let charlie = ObjectGuid::create_player(1, 12);

    let (a1, _) = mgr
        .sell_item_like_cpp(
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            alice,
            101,
            50_000,
            make_real_item(9001, 1001, 1, alice),
            1_000,
            10_000,
            100,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        )
        .await
        .unwrap();
    let (a2, _) = mgr
        .sell_item_like_cpp(
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            alice,
            101,
            50_000,
            make_real_item(9002, 1002, 1, alice),
            2_000,
            20_000,
            100,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        )
        .await
        .unwrap();
    let (_horde_id, _) = mgr
        .sell_item_like_cpp(
            AUCTION_HOUSE_HORDE_ID_LIKE_CPP,
            alice,
            101,
            50_000,
            make_real_item(9003, 1003, 5, alice),
            500,
            5_000,
            100,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        )
        .await
        .unwrap();

    // Bob bids on a1; Charlie only asks for a2 via outbid_ids.
    mgr.place_bid_like_cpp(
        AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
        a1,
        bob,
        102,
        50_000,
        1_000,
    )
    .await
    .unwrap();

    let now = 1_700_000_010;
    let owner_all = mgr.build_owner_items_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, alice, now);
    let owner_res = paginate_owner_items_like_cpp(owner_all, 0);
    assert_eq!(owner_res.total_count, 2);
    assert_eq!(owner_res.items.len(), 2);
    // Verify 0x287C wire header: items.len=2, total_count=2, desired_delay=0.
    let owner_bytes = owner_res.to_bytes();
    let mut or = WorldPacket::from_bytes(&owner_bytes);
    assert_eq!(
        or.read_uint16().unwrap(),
        ServerOpcodes::AuctionListOwnerItemsResult as u16
    );
    assert_eq!(or.read_uint32().unwrap(), 2);
    assert_eq!(or.read_uint32().unwrap(), 2);
    assert_eq!(or.read_uint32().unwrap(), 0);

    // Bob's bidder list includes active bid a1 + requested outbid a2 without duplicates.
    let bidder_req = AuctionListBidderItemsRequest {
        auctioneer: ObjectGuid::EMPTY,
        offset: 0,
        tainted_by: None,
        outbid_ids: vec![a1, a2, 999_999],
    };
    let bidder_res = build_bidder_items_with_outbids_like_cpp(
        &mgr,
        AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
        bob,
        &bidder_req,
        now,
    );
    assert_eq!(bidder_res.total_count, 2);
    assert_eq!(
        bidder_res
            .items
            .iter()
            .map(|i| i.auction_id as u32)
            .collect::<Vec<_>>(),
        vec![a1, a2]
    );
    let bidder_bytes = bidder_res.to_bytes();
    let mut br = WorldPacket::from_bytes(&bidder_bytes);
    assert_eq!(
        br.read_uint16().unwrap(),
        ServerOpcodes::AuctionListBidderItemsResult as u16
    );
    assert_eq!(br.read_uint32().unwrap(), 2);
    assert_eq!(br.read_uint32().unwrap(), 2);
    assert_eq!(br.read_uint32().unwrap(), 0);

    // Charlie's bidder list gets a2 via outbid_ids even without prior bid_history.
    let charlie_res = build_bidder_items_with_outbids_like_cpp(
        &mgr,
        AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
        charlie,
        &AuctionListBidderItemsRequest {
            outbid_ids: vec![a2],
            ..Default::default()
        },
        now,
    );
    assert_eq!(charlie_res.total_count, 1);
    assert_eq!(charlie_res.items[0].auction_id as u32, a2);
}

#[test]
fn pending_sales_selects_only_delayed_auction_sold_mails_and_encodes_0x26f5() {
    let mut player = Player::new(Some(1), false);
    let now = 1_700_000_000i64;
    player.hydrate_mails_like_cpp(vec![
        // Included: delayed MAIL_AUCTION Sold mail (1 hour until delivery).
        PlayerMailRecord {
            mail_id: 501,
            message_type: mail_message_type::MAIL_AUCTION,
            sender: AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP as u64,
            receiver: 10,
            template_id: None,
            deliver_time: (now + 3600) as u64,
            expire_time: (now + 3600 + 30 * 86_400) as u64,
            checked_flags: mail_check_mask::MAIL_CHECK_MASK_COPIED
                | mail_check_mask::MAIL_CHECK_MASK_HAS_BODY,
            stationery_id: mail_stationery::MAIL_STATIONERY_AUCTION,
            subject: "1001:0:2:88:1:0:0:0:0:0:0".to_string(),
            body: "11:12000:12000:100:600:0".to_string(),
            money: 11_500,
            cod: 0,
            items: Vec::new(),
            state: mail_state::MAIL_STATE_UNCHANGED,
        },
        // Excluded: already delivered (deliver_time <= now).
        PlayerMailRecord {
            mail_id: 502,
            message_type: mail_message_type::MAIL_AUCTION,
            sender: AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP as u64,
            receiver: 10,
            deliver_time: now as u64,
            expire_time: (now + 30 * 86_400) as u64,
            stationery_id: mail_stationery::MAIL_STATIONERY_AUCTION,
            subject: "1002:0:2:89:1:0:0:0:0:0:0".to_string(),
            body: "11:6000:6000:100:300:0".to_string(),
            money: 5_800,
            ..Default::default()
        },
        // Excluded: deleted pending sale mail.
        PlayerMailRecord {
            mail_id: 503,
            message_type: mail_message_type::MAIL_AUCTION,
            sender: AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP as u64,
            receiver: 10,
            deliver_time: (now + 3600) as u64,
            expire_time: (now + 30 * 86_400) as u64,
            subject: "1003:0:2:90:1:0:0:0:0:0:0".to_string(),
            money: 1_000,
            state: mail_state::MAIL_STATE_DELETED,
            ..Default::default()
        },
        // Excluded: normal player mail (not MAIL_AUCTION).
        PlayerMailRecord {
            mail_id: 504,
            message_type: mail_message_type::MAIL_NORMAL,
            sender: 11,
            receiver: 10,
            deliver_time: (now + 3600) as u64,
            expire_time: (now + 30 * 86_400) as u64,
            subject: "Hello".to_string(),
            money: 500,
            ..Default::default()
        },
    ]);

    let result = build_pending_sales_result_like_cpp(&player, now);
    assert_eq!(result.total_num_records, 1);
    assert_eq!(result.mails.len(), 1);
    assert_eq!(result.mails[0].mail_id, 501);
    assert_eq!(
        result.mails[0].alt_sender_id,
        AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP
    );
    assert_eq!(result.mails[0].sent_money, 11_500);
    assert!((result.mails[0].days_left - (3600.0 / 86_400.0)).abs() < 1e-6);

    let bytes = result.to_bytes();
    let mut r = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        r.read_uint16().unwrap(),
        ServerOpcodes::AuctionListPendingSalesResult as u16
    );
    assert_eq!(r.read_uint32().unwrap(), 1);
    assert_eq!(r.read_uint32().unwrap(), 1);
    assert_eq!(r.read_uint64().unwrap(), 501);
}

#[test]
fn browse_falls_back_to_item_sparse_display_when_absent_from_item_search_name() {
    // WoW 3.4.3 ItemSearchName.db2 omits trade goods & consumables such as Linen Cloth (2589);
    // Auction House BrowseName filtering must fall back to ItemSparse.db2 Display/metadata.
    let mut catalogs = make_catalogs();
    let stats_store = wow_data::ItemStatsStore::from_random_property_templates([(
        2589,
        wow_data::ItemRandomPropertyTemplateEntry {
            item_level: 5,
            quality: 1,
            inventory_type: 0,
        },
    )])
    .with_browse_entries([(
        2589,
        wow_data::ItemSparseBrowseEntry {
            display: "Linen Cloth".to_string(),
            allowable_race: -1,
            required_ability: 0,
            required_level: 0,
        },
    )]);
    catalogs.stats_store = Some(Arc::new(stats_store));

    let pool = vec![
        make_auction_item(10, 2589, 5, 100, 200, 10_000),
        make_auction_item(11, 1001, 1, 5_000, 12_000, 10_000),
    ];

    let sub_req = AuctionListItemsRequest {
        quality: -1,
        name: "linen cloth".to_string(),
        exact_match: false,
        ..Default::default()
    };
    let sub_res = filter_sort_page_browse_items_like_cpp(
        pool.clone(),
        &catalogs,
        &sub_req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(sub_res.total_count, 1);
    assert_eq!(sub_res.items[0].auction_id, 10);

    let exact_req = AuctionListItemsRequest {
        quality: -1,
        name: "LINEN CLOTH".to_string(),
        exact_match: true,
        ..Default::default()
    };
    let exact_res = filter_sort_page_browse_items_like_cpp(
        pool.clone(),
        &catalogs,
        &exact_req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(exact_res.total_count, 1);
    assert_eq!(exact_res.items[0].auction_id, 10);

    let miss_req = AuctionListItemsRequest {
        quality: -1,
        name: "Wool Cloth".to_string(),
        exact_match: false,
        ..Default::default()
    };
    let miss_res = filter_sort_page_browse_items_like_cpp(
        pool,
        &catalogs,
        &miss_req,
        None,
        Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
    );
    assert_eq!(miss_res.total_count, 0);
}
