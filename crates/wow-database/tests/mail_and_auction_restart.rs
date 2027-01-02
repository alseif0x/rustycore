// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Cross-process InnoDB durability and restart verification for #37 (Mail) and
//! #39 (Auction House) against a disposable MariaDB instance.
//!
//! Exercises real SQL execution of `MariaDbPlayerMailPersistenceAdapterLikeCpp`
//! (send, take-money, take-item + COD payment mail, return-to-sender,
//! `ReturnOrDeleteOldMails` online-skip/return/delete/startup-empty-delete) and
//! `MariaDbAuctionHousePersistenceAdapterLikeCpp` (sell, bid, buyout, cancel,
//! fresh-process restart hydration via `load_auctions_like_cpp`, and post-restart
//! expiry settlement).

use std::{env, process::Command, sync::Arc};

use anyhow::{Context, Result, ensure};
use sqlx::{MySqlPool, mysql::MySqlConnectOptions};
use wow_database::{
    CharacterDatabase, MariaDbAuctionHousePersistenceAdapterLikeCpp,
    MariaDbPlayerMailPersistenceAdapterLikeCpp,
};
use wow_persistence::{
    AuctionBidPersistenceRequestLikeCpp, AuctionBuyoutPersistenceRequestLikeCpp,
    AuctionCancelPersistenceRequestLikeCpp, AuctionExpirePersistenceRequestLikeCpp,
    AuctionHousePersistencePortLikeCpp, AuctionPersistenceOutcomeLikeCpp,
    AuctionSellPersistenceRequestLikeCpp, MailInsertRowLikeCpp, MailPersistenceOutcomeLikeCpp,
    MailReturnPersistenceRequestLikeCpp, MailSendItemTransferLikeCpp,
    MailSendPersistenceRequestLikeCpp, MailTakeItemPersistenceRequestLikeCpp,
    MailTakeMoneyPersistenceRequestLikeCpp, PlayerMailPersistencePortLikeCpp,
};

const TEST: &str = "mail_and_auction_lifecycle_survives_process_restart";
const SOCKET_ENV: &str = "RUSTYCORE_MAIL_AUCTION_TEST_SOCKET";
const EPOCH_ENV: &str = "RUSTYCORE_MAIL_AUCTION_TEST_EPOCH";
const SCHEMA_ENV: &str = "RUSTYCORE_MAIL_AUCTION_TEST_SCHEMA";

async fn create_schema_tables(pool: &MySqlPool) -> Result<()> {
    let ddls = [
        "CREATE TABLE `characters` (
            `guid` bigint unsigned NOT NULL DEFAULT '0',
            `account` int unsigned NOT NULL DEFAULT '0',
            `name` varchar(12) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
            `race` tinyint unsigned NOT NULL DEFAULT '1',
            `level` tinyint unsigned NOT NULL DEFAULT '80',
            `money` bigint unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`guid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `character_inventory` (
            `guid` bigint unsigned NOT NULL DEFAULT '0',
            `bag` bigint unsigned NOT NULL DEFAULT '0',
            `slot` tinyint unsigned NOT NULL DEFAULT '0',
            `item` bigint unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`item`),
            UNIQUE KEY `guid` (`guid`,`bag`,`slot`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `item_instance` (
            `guid` bigint unsigned NOT NULL DEFAULT '0',
            `itemEntry` int unsigned NOT NULL DEFAULT '0',
            `owner_guid` bigint unsigned NOT NULL DEFAULT '0',
            `count` int unsigned NOT NULL DEFAULT '1',
            PRIMARY KEY (`guid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `item_instance_gems` (
            `itemGuid` bigint unsigned NOT NULL,
            PRIMARY KEY (`itemGuid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `item_instance_transmog` (
            `itemGuid` bigint unsigned NOT NULL,
            PRIMARY KEY (`itemGuid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `mail` (
            `id` bigint unsigned NOT NULL DEFAULT '0',
            `messageType` tinyint unsigned NOT NULL DEFAULT '0',
            `stationery` tinyint NOT NULL DEFAULT '41',
            `mailTemplateId` smallint unsigned NOT NULL DEFAULT '0',
            `sender` bigint unsigned NOT NULL DEFAULT '0',
            `receiver` bigint unsigned NOT NULL DEFAULT '0',
            `subject` longtext,
            `body` longtext,
            `has_items` tinyint unsigned NOT NULL DEFAULT '0',
            `expire_time` bigint NOT NULL DEFAULT '0',
            `deliver_time` bigint NOT NULL DEFAULT '0',
            `money` bigint unsigned NOT NULL DEFAULT '0',
            `cod` bigint unsigned NOT NULL DEFAULT '0',
            `checked` tinyint unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`id`),
            KEY `idx_receiver` (`receiver`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `mail_items` (
            `mail_id` bigint unsigned NOT NULL DEFAULT '0',
            `item_guid` bigint unsigned NOT NULL DEFAULT '0',
            `receiver` bigint unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`item_guid`),
            KEY `idx_mail_id` (`mail_id`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `auctionhouse` (
            `id` int unsigned NOT NULL DEFAULT '0',
            `auctionHouseId` int unsigned NOT NULL DEFAULT '0',
            `owner` bigint unsigned NOT NULL DEFAULT '0',
            `bidder` bigint unsigned NOT NULL DEFAULT '0',
            `minBid` bigint unsigned NOT NULL DEFAULT '0',
            `buyoutOrUnitPrice` bigint unsigned NOT NULL DEFAULT '0',
            `deposit` bigint unsigned NOT NULL DEFAULT '0',
            `bidAmount` bigint unsigned NOT NULL DEFAULT '0',
            `startTime` bigint NOT NULL DEFAULT '0',
            `endTime` bigint NOT NULL DEFAULT '0',
            `serverFlags` tinyint unsigned NOT NULL DEFAULT '0',
            PRIMARY KEY (`id`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `auction_items` (
            `auctionId` int unsigned NOT NULL,
            `itemGuid` bigint unsigned NOT NULL,
            PRIMARY KEY (`auctionId`,`itemGuid`),
            UNIQUE KEY `idx_itemGuid` (`itemGuid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "CREATE TABLE `auction_bidders` (
            `auctionId` int unsigned NOT NULL,
            `playerGuid` bigint unsigned NOT NULL,
            PRIMARY KEY (`auctionId`,`playerGuid`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    ];
    for ddl in ddls {
        sqlx::query(ddl).execute(pool).await?;
    }
    Ok(())
}

async fn seed_world_rows(pool: &MySqlPool) -> Result<()> {
    for (guid, acc, name, money) in [
        (101u64, 10u32, "Alice", 50_000u64),
        (102u64, 11u32, "Bob", 50_000u64),
        (103u64, 12u32, "Charlie", 50_000u64),
    ] {
        sqlx::query(
            "INSERT INTO characters (guid, account, name, race, level, money) VALUES (?, ?, ?, 1, 80, ?)",
        )
        .bind(guid)
        .bind(acc)
        .bind(name)
        .bind(money)
        .execute(pool)
        .await?;
    }
    for (item_guid, entry, owner, count, slot) in [
        (9001u64, 2589u32, 101u64, 3u32, 23u8),
        (9002, 2589, 103, 1, 23),
        (9003, 2589, 101, 2, 24),
        (9004, 2589, 101, 2, 25),
        (9005, 2589, 102, 1, 23),
        (9101, 2589, 101, 5, 26),
        (9102, 2589, 101, 4, 27),
        (9103, 2589, 101, 1, 28),
    ] {
        sqlx::query(
            "INSERT INTO item_instance (guid, itemEntry, owner_guid, count) VALUES (?, ?, ?, ?)",
        )
        .bind(item_guid)
        .bind(entry)
        .bind(owner)
        .bind(count)
        .execute(pool)
        .await?;
        sqlx::query("INSERT INTO character_inventory (guid, bag, slot, item) VALUES (?, 0, ?, ?)")
            .bind(owner)
            .bind(slot)
            .bind(item_guid)
            .execute(pool)
            .await?;
    }
    Ok(())
}

async fn write_epoch(
    db: Arc<CharacterDatabase>,
    mail_port: Arc<MariaDbPlayerMailPersistenceAdapterLikeCpp>,
    auction_port: Arc<MariaDbAuctionHousePersistenceAdapterLikeCpp>,
) -> Result<()> {
    create_schema_tables(db.pool()).await?;
    seed_world_rows(db.pool()).await?;

    // --- 1. Mail send, lookup, take-money, take-item + COD payment mail ---
    let bob = mail_port
        .lookup_recipient_by_name_like_cpp("Bob".into())
        .await
        .map_err(anyhow::Error::msg)?
        .context("Bob must exist")?;
    ensure!(bob.guid_low == 102 && bob.account_id == 11 && bob.mail_count == 0);

    let m1 = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(m1 == 1);
    let send_res = mail_port
        .persist_send_mail_like_cpp(MailSendPersistenceRequestLikeCpp {
            mail: MailInsertRowLikeCpp {
                mail_id: m1,
                message_type: 0,
                stationery: 41,
                mail_template_id: 0,
                sender: 101,
                receiver: 102,
                subject: "COD Cloth".into(),
                body: "Enjoy".into(),
                has_items: true,
                expire_time: 9_000_000,
                deliver_time: 1_000,
                money: 500,
                cod: 1_200,
                checked: 0x10,
            },
            items: vec![MailSendItemTransferLikeCpp {
                item_guid: 9001,
                from_owner_guid: 101,
                to_owner_guid: 102,
                delete_from_sender_inventory: true,
                create_instance: None,
            }],
            sender_money_after: Some((101, 49_470)),
        })
        .await;
    ensure!(send_res == MailPersistenceOutcomeLikeCpp::Committed);

    let take_money_res = mail_port
        .persist_take_money_like_cpp(MailTakeMoneyPersistenceRequestLikeCpp {
            mail_id: m1,
            receiver_guid: 102,
            receiver_money_after: 50_500,
            has_items: true,
            expire_time: 9_000_000,
            deliver_time: 1_000,
            cod: 1_200,
            checked: 0x11,
        })
        .await;
    ensure!(take_money_res == MailPersistenceOutcomeLikeCpp::Committed);

    let cod_mail_id = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    let take_item_res = mail_port
        .persist_take_item_like_cpp(MailTakeItemPersistenceRequestLikeCpp {
            mail_id: m1,
            receiver_guid: 102,
            item_guid: 9001,
            store_destination: Some((0, 24, 3)),
            merge_updates: Vec::new(),
            has_items_after: false,
            expire_time: 9_000_000,
            deliver_time: 1_000,
            money_after: 0,
            checked: 0x11,
            cod_payment_mail: Some(MailInsertRowLikeCpp {
                mail_id: cod_mail_id,
                message_type: 0,
                stationery: 41,
                mail_template_id: 0,
                sender: 102,
                receiver: 101,
                subject: "COD Payment: COD Cloth".into(),
                body: String::new(),
                has_items: false,
                expire_time: 9_000_000,
                deliver_time: 1_000,
                money: 1_200,
                cod: 0,
                checked: 0x08,
            }),
            receiver_money_after: Some(49_300),
        })
        .await;
    ensure!(take_item_res == MailPersistenceOutcomeLikeCpp::Committed);

    // --- 2. Mail return-to-sender ---
    let m2 = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        mail_port
            .persist_send_mail_like_cpp(MailSendPersistenceRequestLikeCpp {
                mail: MailInsertRowLikeCpp {
                    mail_id: m2,
                    message_type: 0,
                    stationery: 41,
                    mail_template_id: 0,
                    sender: 103,
                    receiver: 101,
                    subject: "Return me".into(),
                    body: "Please".into(),
                    has_items: true,
                    expire_time: 9_000_000,
                    deliver_time: 1_000,
                    money: 0,
                    cod: 0,
                    checked: 0,
                },
                items: vec![MailSendItemTransferLikeCpp {
                    item_guid: 9002,
                    from_owner_guid: 103,
                    to_owner_guid: 101,
                    delete_from_sender_inventory: true,
                    create_instance: None,
                }],
                sender_money_after: None,
            })
            .await
            == MailPersistenceOutcomeLikeCpp::Committed
    );
    let m2_ret = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        mail_port
            .persist_return_mail_like_cpp(MailReturnPersistenceRequestLikeCpp {
                original_mail_id: m2,
                return_mail: Some(MailInsertRowLikeCpp {
                    mail_id: m2_ret,
                    message_type: 0,
                    stationery: 41,
                    mail_template_id: 0,
                    sender: 101,
                    receiver: 103,
                    subject: "Return me".into(),
                    body: "Please".into(),
                    has_items: true,
                    expire_time: 9_000_000,
                    deliver_time: 1_000,
                    money: 0,
                    cod: 0,
                    checked: 0x02,
                }),
                item_guids: vec![9002],
            })
            .await
            == MailPersistenceOutcomeLikeCpp::Committed
    );

    // --- 3. Mail expiry sweeper (ObjectMgr::ReturnOrDeleteOldMails) ---
    let exp_ret_id = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    let exp_skip_id = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    let exp_ah_id = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    let exp_empty_id = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    for (id, mtype, sender, receiver, item_guid, body, has_items) in [
        (
            exp_ret_id,
            0u8,
            101u64,
            103u64,
            Some(9003u64),
            "old player",
            true,
        ),
        (exp_skip_id, 0, 101, 102, Some(9004), "old online", true),
        (exp_ah_id, 2, 2, 102, Some(9005), "old ah", true),
        (exp_empty_id, 0, 101, 103, None, "", false),
    ] {
        let items = item_guid
            .map(|g| {
                vec![MailSendItemTransferLikeCpp {
                    item_guid: g,
                    from_owner_guid: sender,
                    to_owner_guid: receiver,
                    delete_from_sender_inventory: true,
                    create_instance: None,
                }]
            })
            .unwrap_or_default();
        ensure!(
            mail_port
                .persist_send_mail_like_cpp(MailSendPersistenceRequestLikeCpp {
                    mail: MailInsertRowLikeCpp {
                        mail_id: id,
                        message_type: mtype,
                        stationery: 41,
                        mail_template_id: 0,
                        sender,
                        receiver,
                        subject: "Expired".into(),
                        body: body.into(),
                        has_items,
                        expire_time: 1_000,
                        deliver_time: 500,
                        money: 0,
                        cod: 0,
                        checked: 0,
                    },
                    items,
                    sender_money_after: None,
                })
                .await
                == MailPersistenceOutcomeLikeCpp::Committed
        );
    }
    // Live pass with Bob (102) online: skips exp_skip_id & exp_ah_id (receiver 102),
    // returns exp_ret_id (receiver 103 -> sender 101), deletes exp_empty_id (receiver 103).
    let live_sweep = mail_port
        .return_or_delete_old_mails_like_cpp(2_000, vec![102], true)
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        live_sweep.returned_count == 1
            && live_sweep.deleted_count == 1
            && live_sweep.skipped_online_count == 2,
        "unexpected live sweep summary: {live_sweep:?}"
    );
    // Startup pass (server_up = false): returns exp_skip_id (102 -> 101) and deletes exp_ah_id + item 9005!
    let startup_sweep = mail_port
        .return_or_delete_old_mails_like_cpp(2_000, vec![], false)
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        startup_sweep.returned_count == 1 && startup_sweep.deleted_count == 1,
        "unexpected startup sweep summary: {startup_sweep:?}"
    );

    // --- 4. Auction House: sell A (survives restart), sell+buyout B, sell+cancel C ---
    let a_id = auction_port
        .next_auction_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        auction_port
            .persist_auction_sell_like_cpp(AuctionSellPersistenceRequestLikeCpp {
                auction_id: a_id,
                auction_house_id: 2,
                owner_guid: 101,
                item_guid: 9101,
                min_bid: 1_000,
                buyout_or_unit_price: 5_000,
                deposit: 200,
                start_time: 1_000,
                end_time: 5_000,
                server_flags: 0,
                owner_money_after: 49_270,
            })
            .await
            == AuctionPersistenceOutcomeLikeCpp::Committed
    );
    ensure!(
        auction_port
            .persist_auction_bid_like_cpp(AuctionBidPersistenceRequestLikeCpp {
                auction_id: a_id,
                bidder_guid: 102,
                bid_amount: 1_500,
                server_flags: 0,
                bidder_money_after: 47_800,
                insert_bidder_history: true,
                outbid_refund_mail: None,
            })
            .await
            == AuctionPersistenceOutcomeLikeCpp::Committed
    );

    let b_id = auction_port
        .next_auction_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        auction_port
            .persist_auction_sell_like_cpp(AuctionSellPersistenceRequestLikeCpp {
                auction_id: b_id,
                auction_house_id: 2,
                owner_guid: 101,
                item_guid: 9102,
                min_bid: 1_000,
                buyout_or_unit_price: 4_000,
                deposit: 150,
                start_time: 1_000,
                end_time: 5_000,
                server_flags: 0,
                owner_money_after: 49_120,
            })
            .await
            == AuctionPersistenceOutcomeLikeCpp::Committed
    );
    let won_b_mail = auction_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    let sold_b_mail = auction_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        auction_port
            .persist_auction_buyout_like_cpp(AuctionBuyoutPersistenceRequestLikeCpp {
                auction_id: b_id,
                buyer_guid: 103,
                buyer_money_after: 46_000,
                item_guid: 9102,
                outbid_refund_mail: None,
                won_mail: MailInsertRowLikeCpp {
                    mail_id: won_b_mail,
                    message_type: 2,
                    stationery: 62,
                    mail_template_id: 0,
                    sender: 2,
                    receiver: 103,
                    subject: "2589:0:2".into(),
                    body: String::new(),
                    has_items: true,
                    expire_time: 9_000_000,
                    deliver_time: 2_000,
                    money: 0,
                    cod: 0,
                    checked: 0,
                },
                sold_mail: MailInsertRowLikeCpp {
                    mail_id: sold_b_mail,
                    message_type: 2,
                    stationery: 62,
                    mail_template_id: 0,
                    sender: 2,
                    receiver: 101,
                    subject: "2589:0:1".into(),
                    body: String::new(),
                    has_items: false,
                    expire_time: 9_000_000,
                    deliver_time: 2_000,
                    money: 3_950,
                    cod: 0,
                    checked: 0,
                },
            })
            .await
            == AuctionPersistenceOutcomeLikeCpp::Committed
    );

    let c_id = auction_port
        .next_auction_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        auction_port
            .persist_auction_sell_like_cpp(AuctionSellPersistenceRequestLikeCpp {
                auction_id: c_id,
                auction_house_id: 7,
                owner_guid: 101,
                item_guid: 9103,
                min_bid: 2_000,
                buyout_or_unit_price: 0,
                deposit: 300,
                start_time: 1_000,
                end_time: 5_000,
                server_flags: 0,
                owner_money_after: 48_820,
            })
            .await
            == AuctionPersistenceOutcomeLikeCpp::Committed
    );
    let cancel_mail = auction_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        auction_port
            .persist_auction_cancel_like_cpp(AuctionCancelPersistenceRequestLikeCpp {
                auction_id: c_id,
                owner_guid: 101,
                owner_money_after: None,
                item_guid: 9103,
                bidder_removed_mail: None,
                owner_cancelled_mail: MailInsertRowLikeCpp {
                    mail_id: cancel_mail,
                    message_type: 2,
                    stationery: 62,
                    mail_template_id: 0,
                    sender: 7,
                    receiver: 101,
                    subject: "2589:0:3".into(),
                    body: String::new(),
                    has_items: true,
                    expire_time: 9_000_000,
                    deliver_time: 2_000,
                    money: 0,
                    cod: 0,
                    checked: 0,
                },
            })
            .await
            == AuctionPersistenceOutcomeLikeCpp::Committed
    );

    Ok(())
}

async fn restart_verify_epoch(
    db: Arc<CharacterDatabase>,
    mail_port: Arc<MariaDbPlayerMailPersistenceAdapterLikeCpp>,
    auction_port: Arc<MariaDbAuctionHousePersistenceAdapterLikeCpp>,
) -> Result<()> {
    // 1. Fresh-process Auction House hydration loads ONLY surviving Auction A
    let loaded = auction_port
        .load_auctions_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        loaded.len() == 1,
        "expected 1 surviving auction, got {}",
        loaded.len()
    );
    let a = &loaded[0];
    ensure!(
        a.auction_house_id == 2
            && a.owner_guid == 101
            && a.bidder_guid == 102
            && a.bid_amount == 1_500
            && a.item_guid == 9101
            && a.item_entry == 2589
            && a.item_count == 5
            && a.bidder_history == vec![102],
        "unexpected hydrated auction row: {a:?}"
    );

    // 2. Fresh-process ID allocators seed strictly above persisted maxima
    let next_ah_id = auction_port
        .next_auction_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(next_ah_id > a.id);
    let next_mail_id = mail_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(next_mail_id > 10);

    // 3. Verify mail durability & expiry side effects across restart
    let item_9001_owner: u64 =
        sqlx::query_scalar("SELECT owner_guid FROM item_instance WHERE guid = 9001")
            .fetch_one(db.pool())
            .await?;
    ensure!(item_9001_owner == 102);

    let item_9002_owner: u64 =
        sqlx::query_scalar("SELECT owner_guid FROM item_instance WHERE guid = 9002")
            .fetch_one(db.pool())
            .await?;
    ensure!(item_9002_owner == 103);

    // Returned expired player mails transferred items 9003 and 9004 back to sender 101
    for returned_item in [9003u64, 9004u64] {
        let owner: u64 = sqlx::query_scalar("SELECT owner_guid FROM item_instance WHERE guid = ?")
            .bind(returned_item)
            .fetch_one(db.pool())
            .await?;
        ensure!(
            owner == 101,
            "expired item {returned_item} should return to sender 101"
        );
    }
    // Expired auction mail item 9005 was deleted from item_instance & mail_items
    let item_9005_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM item_instance WHERE guid = 9005")
            .fetch_one(db.pool())
            .await?;
    ensure!(
        item_9005_count == 0,
        "expired auction item 9005 must be deleted"
    );

    // Buyout item 9102 is owned by buyer 103 in mail_items
    let item_9102_mail_receiver: u64 =
        sqlx::query_scalar("SELECT receiver FROM mail_items WHERE item_guid = 9102")
            .fetch_one(db.pool())
            .await?;
    ensure!(item_9102_mail_receiver == 103);

    // Cancelled item 9103 is returned to seller 101 in mail_items
    let item_9103_mail_receiver: u64 =
        sqlx::query_scalar("SELECT receiver FROM mail_items WHERE item_guid = 9103")
            .fetch_one(db.pool())
            .await?;
    ensure!(item_9103_mail_receiver == 101);

    // 4. Expire surviving Auction A after restart and confirm tables drain to 0
    let exp_won = auction_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    let exp_sold = auction_port
        .next_mail_id_like_cpp()
        .await
        .map_err(anyhow::Error::msg)?;
    ensure!(
        auction_port
            .persist_auction_expire_like_cpp(AuctionExpirePersistenceRequestLikeCpp {
                auction_id: a.id,
                item_guid: 9101,
                new_item_owner_guid: Some(102),
                item_mail: MailInsertRowLikeCpp {
                    mail_id: exp_won,
                    message_type: 2,
                    stationery: 62,
                    mail_template_id: 0,
                    sender: 2,
                    receiver: 102,
                    subject: "2589:0:2".into(),
                    body: String::new(),
                    has_items: true,
                    expire_time: 9_000_000,
                    deliver_time: 5_001,
                    money: 0,
                    cod: 0,
                    checked: 0,
                },
                sold_mail: Some(MailInsertRowLikeCpp {
                    mail_id: exp_sold,
                    message_type: 2,
                    stationery: 62,
                    mail_template_id: 0,
                    sender: 2,
                    receiver: 101,
                    subject: "2589:0:1".into(),
                    body: String::new(),
                    has_items: false,
                    expire_time: 9_000_000,
                    deliver_time: 5_001,
                    money: 1_625,
                    cod: 0,
                    checked: 0,
                }),
            })
            .await
            == AuctionPersistenceOutcomeLikeCpp::Committed
    );

    let remaining_auctions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auctionhouse")
        .fetch_one(db.pool())
        .await?;
    let remaining_items: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auction_items")
        .fetch_one(db.pool())
        .await?;
    let remaining_bidders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auction_bidders")
        .fetch_one(db.pool())
        .await?;
    ensure!(remaining_auctions == 0 && remaining_items == 0 && remaining_bidders == 0);

    let item_9101_mail_receiver: u64 =
        sqlx::query_scalar("SELECT receiver FROM mail_items WHERE item_guid = 9101")
            .fetch_one(db.pool())
            .await?;
    ensure!(item_9101_mail_receiver == 102);

    Ok(())
}

#[tokio::test]
#[ignore = "requires a disposable MariaDB Unix socket in RUSTYCORE_MAIL_AUCTION_TEST_SOCKET"]
async fn mail_and_auction_lifecycle_survives_process_restart() -> Result<()> {
    let socket = env::var(SOCKET_ENV).context("supply a disposable MariaDB Unix socket")?;
    let user = env::var("USER")?;
    if let Ok(epoch) = env::var(EPOCH_ENV) {
        let schema = env::var(SCHEMA_ENV)?;
        let url = wow_database::database::build_connection_string_with_ssl_like_cpp(
            "localhost",
            &socket,
            &user,
            "",
            &schema,
            false,
        );
        let db = Arc::new(CharacterDatabase::open(&url).await?);
        let mail_port = Arc::new(MariaDbPlayerMailPersistenceAdapterLikeCpp::new(Arc::clone(
            &db,
        )));
        let auction_port = Arc::new(
            MariaDbAuctionHousePersistenceAdapterLikeCpp::with_shared_mail_ids(
                Arc::clone(&db),
                mail_port.shared_mail_ids(),
            ),
        );
        return match epoch.as_str() {
            "write" => write_epoch(db, mail_port, auction_port).await,
            "restart_verify" => restart_verify_epoch(db, mail_port, auction_port).await,
            other => anyhow::bail!("unknown epoch {other}"),
        };
    }

    let server =
        MySqlPool::connect_with(MySqlConnectOptions::new().username(&user).socket(&socket)).await?;
    let schema = format!("rustycore_mail_auction_it_{}", std::process::id());
    sqlx::query(&format!("CREATE DATABASE `{schema}`"))
        .execute(&server)
        .await?;
    let result = (|| -> Result<()> {
        for epoch in ["write", "restart_verify"] {
            let status = Command::new(env::current_exe()?)
                .args(["--ignored", "--exact", TEST, "--nocapture"])
                .env(EPOCH_ENV, epoch)
                .env(SCHEMA_ENV, &schema)
                .status()?;
            ensure!(status.success(), "{epoch} process exited with {status}");
        }
        Ok(())
    })();
    sqlx::query(&format!("DROP DATABASE `{schema}`"))
        .execute(&server)
        .await?;
    result
}
