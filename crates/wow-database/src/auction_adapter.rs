// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for the durable Auction House lifecycle (#39).
//!
//! Uses exact C++ `CharStatements`: `SEL_AUCTIONS`, `SEL_AUCTION_BIDDERS`,
//! `INS_AUCTION`, `INS_AUCTION_ITEMS`, `DEL_AUCTION`, `UPD_AUCTION_BID`,
//! `INS_AUCTION_BIDDER`, `DEL_CHAR_INVENTORY_ITEM`, `UPD_ITEM_OWNER`,
//! `UPD_CHAR_MONEY`, `INS_MAIL`, `INS_MAIL_ITEM`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use sqlx::Row;
use wow_persistence::{
    AuctionBidPersistenceRequestLikeCpp, AuctionBuyoutPersistenceRequestLikeCpp,
    AuctionCancelPersistenceRequestLikeCpp, AuctionExpirePersistenceRequestLikeCpp,
    AuctionHousePersistencePortLikeCpp, AuctionPersistenceOutcomeLikeCpp,
    AuctionSellPersistenceRequestLikeCpp, LoadedAuctionRowLikeCpp, MailInsertRowLikeCpp,
    PersistenceFutureLikeCpp,
};

use crate::mail_adapter::SharedMailIdGeneratorLikeCpp;
use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const SEED_MAX_AUCTION_ID_SQL: &str =
    "SELECT CAST(COALESCE(MAX(id), 0) AS UNSIGNED) FROM auctionhouse";
const LOAD_AUCTION_ITEMS_SQL: &str = "SELECT CAST(ai.auctionId AS UNSIGNED), CAST(ai.itemGuid AS UNSIGNED), \
     CAST(ii.itemEntry AS UNSIGNED), CAST(ii.count AS UNSIGNED) \
     FROM auction_items ai \
     INNER JOIN item_instance ii ON ai.itemGuid = ii.guid";

fn stmt(kind: CharStatements, bind: impl FnOnce(&mut PreparedStatement)) -> PreparedStatement {
    let mut s = PreparedStatement::for_statement(kind);
    bind(&mut s);
    s
}

fn push_ins_mail(out: &mut Vec<PreparedStatement>, mail: &MailInsertRowLikeCpp) {
    out.push(stmt(CharStatements::INS_MAIL, |s| {
        s.set_u64(0, mail.mail_id);
        s.set_u8(1, mail.message_type);
        s.set_i8(2, mail.stationery);
        s.set_u16(3, mail.mail_template_id);
        s.set_u64(4, mail.sender);
        s.set_u64(5, mail.receiver);
        s.set_string(6, &mail.subject);
        s.set_string(7, &mail.body);
        s.set_bool(8, mail.has_items);
        s.set_i64(9, mail.expire_time);
        s.set_i64(10, mail.deliver_time);
        s.set_u64(11, mail.money);
        s.set_u64(12, mail.cod);
        s.set_u8(13, mail.checked);
    }));
}

fn push_ins_mail_item(
    out: &mut Vec<PreparedStatement>,
    mail_id: u64,
    item_guid: u64,
    receiver: u64,
) {
    out.push(stmt(CharStatements::INS_MAIL_ITEM, |s| {
        s.set_u64(0, mail_id);
        s.set_u64(1, item_guid);
        s.set_u64(2, receiver);
    }));
}

pub(crate) fn auction_sell_statements_like_cpp(
    req: &AuctionSellPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    vec![
        stmt(CharStatements::DEL_CHAR_INVENTORY_ITEM, |s| {
            s.set_u64(0, req.owner_guid);
            s.set_u64(1, req.item_guid);
        }),
        stmt(CharStatements::INS_AUCTION, |s| {
            s.set_u32(0, req.auction_id);
            s.set_u32(1, req.auction_house_id);
            s.set_u64(2, req.owner_guid);
            s.set_u64(3, 0);
            s.set_u64(4, req.min_bid);
            s.set_u64(5, req.buyout_or_unit_price);
            s.set_u64(6, req.deposit);
            s.set_u64(7, 0);
            s.set_i64(8, req.start_time);
            s.set_i64(9, req.end_time);
            s.set_u8(10, req.server_flags);
        }),
        stmt(CharStatements::INS_AUCTION_ITEMS, |s| {
            s.set_u32(0, req.auction_id);
            s.set_u64(1, req.item_guid);
        }),
        stmt(CharStatements::UPD_CHAR_MONEY, |s| {
            s.set_u64(0, req.owner_money_after);
            s.set_u64(1, req.owner_guid);
        }),
    ]
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn auction_sell_split_statements_like_cpp(
    req: &AuctionSellPersistenceRequestLikeCpp,
    source_item_guid: u64,
    source_count_after: u32,
    item_entry: u32,
    creator_guid: u64,
    gift_creator_guid: u64,
    count: u32,
    expiration: u32,
    charges: &str,
    enchantments: &str,
    flags: u32,
    durability: u32,
    create_played_time: u32,
    random_properties_id: i32,
    property_seed: i32,
    context: u8,
) -> Vec<PreparedStatement> {
    vec![
        stmt(CharStatements::UPD_ITEM_INSTANCE_COUNT, |s| {
            s.set_u32(0, source_count_after);
            s.set_u64(1, source_item_guid);
        }),
        stmt(CharStatements::INS_ITEM_INSTANCE_CLONE, |s| {
            s.set_u64(0, req.item_guid);
            s.set_u32(1, item_entry);
            s.set_u64(2, req.owner_guid);
            s.set_u64(3, creator_guid);
            s.set_u64(4, gift_creator_guid);
            s.set_u32(5, count);
            s.set_u32(6, expiration);
            s.set_string(7, charges);
            s.set_string(8, enchantments);
            s.set_u32(9, flags);
            s.set_u32(10, durability);
            s.set_u32(11, create_played_time);
            s.set_i32(12, random_properties_id);
            s.set_i32(13, property_seed);
            s.set_u8(14, context);
        }),
        stmt(CharStatements::INS_AUCTION, |s| {
            s.set_u32(0, req.auction_id);
            s.set_u32(1, req.auction_house_id);
            s.set_u64(2, req.owner_guid);
            s.set_u64(3, 0);
            s.set_u64(4, req.min_bid);
            s.set_u64(5, req.buyout_or_unit_price);
            s.set_u64(6, req.deposit);
            s.set_u64(7, 0);
            s.set_i64(8, req.start_time);
            s.set_i64(9, req.end_time);
            s.set_u8(10, req.server_flags);
        }),
        stmt(CharStatements::INS_AUCTION_ITEMS, |s| {
            s.set_u32(0, req.auction_id);
            s.set_u64(1, req.item_guid);
        }),
        stmt(CharStatements::UPD_CHAR_MONEY, |s| {
            s.set_u64(0, req.owner_money_after);
            s.set_u64(1, req.owner_guid);
        }),
    ]
}

pub(crate) fn auction_bid_statements_like_cpp(
    req: &AuctionBidPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::new();
    if let Some(ref outbid) = req.outbid_refund_mail {
        push_ins_mail(&mut statements, outbid);
    }
    statements.push(stmt(CharStatements::UPD_AUCTION_BID, |s| {
        s.set_u64(0, req.bidder_guid);
        s.set_u64(1, req.bid_amount);
        s.set_u8(2, req.server_flags);
        s.set_u32(3, req.auction_id);
    }));
    if req.insert_bidder_history {
        statements.push(stmt(CharStatements::INS_AUCTION_BIDDER, |s| {
            s.set_u32(0, req.auction_id);
            s.set_u64(1, req.bidder_guid);
        }));
    }
    statements.push(stmt(CharStatements::UPD_CHAR_MONEY, |s| {
        s.set_u64(0, req.bidder_money_after);
        s.set_u64(1, req.bidder_guid);
    }));
    statements
}

pub(crate) fn auction_buyout_statements_like_cpp(
    req: &AuctionBuyoutPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::new();
    if let Some(ref outbid) = req.outbid_refund_mail {
        push_ins_mail(&mut statements, outbid);
    }
    statements.push(stmt(CharStatements::UPD_ITEM_OWNER, |s| {
        s.set_u64(0, req.buyer_guid);
        s.set_u64(1, req.item_guid);
    }));
    push_ins_mail(&mut statements, &req.won_mail);
    push_ins_mail_item(
        &mut statements,
        req.won_mail.mail_id,
        req.item_guid,
        req.won_mail.receiver,
    );
    push_ins_mail(&mut statements, &req.sold_mail);
    statements.push(stmt(CharStatements::DEL_AUCTION, |s| {
        s.set_u32(0, req.auction_id);
    }));
    statements.push(stmt(CharStatements::UPD_CHAR_MONEY, |s| {
        s.set_u64(0, req.buyer_money_after);
        s.set_u64(1, req.buyer_guid);
    }));
    statements
}

pub(crate) fn auction_cancel_statements_like_cpp(
    req: &AuctionCancelPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::new();
    if let Some(ref bidder_mail) = req.bidder_removed_mail {
        push_ins_mail(&mut statements, bidder_mail);
    }
    push_ins_mail(&mut statements, &req.owner_cancelled_mail);
    push_ins_mail_item(
        &mut statements,
        req.owner_cancelled_mail.mail_id,
        req.item_guid,
        req.owner_cancelled_mail.receiver,
    );
    statements.push(stmt(CharStatements::DEL_AUCTION, |s| {
        s.set_u32(0, req.auction_id);
    }));
    if let Some(money_after) = req.owner_money_after {
        statements.push(stmt(CharStatements::UPD_CHAR_MONEY, |s| {
            s.set_u64(0, money_after);
            s.set_u64(1, req.owner_guid);
        }));
    }
    statements
}

pub(crate) fn auction_expire_statements_like_cpp(
    req: &AuctionExpirePersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::new();
    if let Some(new_owner) = req.new_item_owner_guid {
        statements.push(stmt(CharStatements::UPD_ITEM_OWNER, |s| {
            s.set_u64(0, new_owner);
            s.set_u64(1, req.item_guid);
        }));
    }
    push_ins_mail(&mut statements, &req.item_mail);
    push_ins_mail_item(
        &mut statements,
        req.item_mail.mail_id,
        req.item_guid,
        req.item_mail.receiver,
    );
    if let Some(ref sold) = req.sold_mail {
        push_ins_mail(&mut statements, sold);
    }
    statements.push(stmt(CharStatements::DEL_AUCTION, |s| {
        s.set_u32(0, req.auction_id);
    }));
    statements
}

/// MariaDB adapter implementing [`AuctionHousePersistencePortLikeCpp`].
pub struct MariaDbAuctionHousePersistenceAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
    auction_id_seeded: AtomicBool,
    next_auction_id: AtomicU32,
    mail_ids: Arc<SharedMailIdGeneratorLikeCpp>,
}

impl MariaDbAuctionHousePersistenceAdapterLikeCpp {
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self {
            char_db,
            auction_id_seeded: AtomicBool::new(false),
            next_auction_id: AtomicU32::new(1),
            mail_ids: Arc::new(SharedMailIdGeneratorLikeCpp::new()),
        }
    }

    /// Share the global `mail.id` allocator with [`crate::MariaDbPlayerMailPersistenceAdapterLikeCpp`]
    /// so player mail and Auction House settlement mail never allocate colliding IDs.
    #[must_use]
    pub fn with_shared_mail_ids(
        char_db: Arc<CharacterDatabase>,
        mail_ids: Arc<SharedMailIdGeneratorLikeCpp>,
    ) -> Self {
        Self {
            char_db,
            auction_id_seeded: AtomicBool::new(false),
            next_auction_id: AtomicU32::new(1),
            mail_ids,
        }
    }

    async fn commit_statements(
        &self,
        statements: Vec<PreparedStatement>,
    ) -> AuctionPersistenceOutcomeLikeCpp {
        let mut trans = SqlTransaction::new();
        for s in statements {
            trans.append(s);
        }
        match trans
            .commit_with_outcome_like_cpp(self.char_db.pool())
            .await
        {
            Ok(()) => AuctionPersistenceOutcomeLikeCpp::Committed,
            Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
                AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                    reason: err.to_string(),
                }
            }
            Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
                AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                    reason: err.to_string(),
                }
            }
        }
    }
}

impl AuctionHousePersistencePortLikeCpp for MariaDbAuctionHousePersistenceAdapterLikeCpp {
    fn next_auction_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u32, String>> {
        Box::pin(async move {
            if !self.auction_id_seeded.load(Ordering::Acquire) {
                let row = sqlx::query(SEED_MAX_AUCTION_ID_SQL)
                    .fetch_one(self.char_db.pool())
                    .await
                    .map_err(|err| err.to_string())?;
                let max_id: u64 = row
                    .try_get::<u64, _>(0)
                    .or_else(|_| row.try_get::<i64, _>(0).map(|v| v.max(0) as u64))
                    .map_err(|err| format!("failed to decode MAX(auctionhouse.id): {err}"))?;
                let _ = self
                    .next_auction_id
                    .fetch_max((max_id as u32).saturating_add(1), Ordering::AcqRel);
                self.auction_id_seeded.store(true, Ordering::Release);
            }
            Ok(self.next_auction_id.fetch_add(1, Ordering::AcqRel))
        })
    }

    fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        Box::pin(async move { self.mail_ids.next_mail_id(&self.char_db).await })
    }

    fn load_auctions_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<LoadedAuctionRowLikeCpp>, String>> {
        Box::pin(async move {
            let item_rows = sqlx::query(LOAD_AUCTION_ITEMS_SQL)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|err| err.to_string())?;
            let mut items_by_auction: HashMap<u32, (u64, u32, u32)> = HashMap::new();
            for row in item_rows {
                let auction_id: u32 = row
                    .try_get::<u64, _>(0)
                    .map(|v| v as u32)
                    .or_else(|_| row.try_get::<u32, _>(0))
                    .unwrap_or(0);
                let item_guid: u64 = row.try_get::<u64, _>(1).unwrap_or(0);
                let item_entry: u32 = row
                    .try_get::<u64, _>(2)
                    .map(|v| v as u32)
                    .or_else(|_| row.try_get::<u32, _>(2))
                    .unwrap_or(0);
                let item_count: u32 = row
                    .try_get::<u64, _>(3)
                    .map(|v| v as u32)
                    .or_else(|_| row.try_get::<u32, _>(3))
                    .unwrap_or(1);
                items_by_auction.insert(auction_id, (item_guid, item_entry, item_count));
            }

            let bidder_stmt = PreparedStatement::for_statement(CharStatements::SEL_AUCTION_BIDDERS);
            let mut bidders_by_auction: HashMap<u32, Vec<u64>> = HashMap::new();
            let mut bidder_res = self
                .char_db
                .query(&bidder_stmt)
                .await
                .map_err(|err| err.to_string())?;
            if !bidder_res.is_empty() {
                loop {
                    let auction_id: u32 = bidder_res.read(0);
                    let player_guid: u64 = bidder_res.read(1);
                    bidders_by_auction
                        .entry(auction_id)
                        .or_default()
                        .push(player_guid);
                    if !bidder_res.next_row() {
                        break;
                    }
                }
            }

            let auction_stmt = PreparedStatement::for_statement(CharStatements::SEL_AUCTIONS);
            let mut auction_res = self
                .char_db
                .query(&auction_stmt)
                .await
                .map_err(|err| err.to_string())?;
            let mut out = Vec::new();
            let mut max_id = 0u32;
            if !auction_res.is_empty() {
                loop {
                    let id: u32 = auction_res.read(0);
                    max_id = max_id.max(id);
                    if let Some(&(item_guid, item_entry, item_count)) = items_by_auction.get(&id) {
                        out.push(LoadedAuctionRowLikeCpp {
                            id,
                            auction_house_id: auction_res.read(1),
                            owner_guid: auction_res.read(2),
                            bidder_guid: auction_res.read(3),
                            min_bid: auction_res.read(4),
                            buyout_or_unit_price: auction_res.read(5),
                            deposit: auction_res.read(6),
                            bid_amount: auction_res.read(7),
                            start_time: auction_res.read(8),
                            end_time: auction_res.read(9),
                            server_flags: auction_res.read(10),
                            item_guid,
                            item_entry,
                            item_count,
                            bidder_history: bidders_by_auction.remove(&id).unwrap_or_default(),
                        });
                    }
                    if !auction_res.next_row() {
                        break;
                    }
                }
            }
            if max_id > 0 {
                let _ = self
                    .next_auction_id
                    .fetch_max(max_id.saturating_add(1), Ordering::AcqRel);
                self.auction_id_seeded.store(true, Ordering::Release);
            }
            Ok(out)
        })
    }

    fn persist_auction_sell_like_cpp(
        &self,
        request: AuctionSellPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(auction_sell_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_auction_sell_split_like_cpp(
        &self,
        request: AuctionSellPersistenceRequestLikeCpp,
        source_item_guid: u64,
        source_count_after: u32,
        item_entry: u32,
        creator_guid: u64,
        gift_creator_guid: u64,
        count: u32,
        expiration: u32,
        charges: String,
        enchantments: String,
        flags: u32,
        durability: u32,
        create_played_time: u32,
        random_properties_id: i32,
        property_seed: i32,
        context: u8,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statements = auction_sell_split_statements_like_cpp(
                &request,
                source_item_guid,
                source_count_after,
                item_entry,
                creator_guid,
                gift_creator_guid,
                count,
                expiration,
                &charges,
                &enchantments,
                flags,
                durability,
                create_played_time,
                random_properties_id,
                property_seed,
                context,
            );
            self.commit_statements(statements).await
        })
    }

    fn persist_auction_bid_like_cpp(
        &self,
        request: AuctionBidPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(auction_bid_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_auction_buyout_like_cpp(
        &self,
        request: AuctionBuyoutPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(auction_buyout_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_auction_cancel_like_cpp(
        &self,
        request: AuctionCancelPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(auction_cancel_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_auction_expire_like_cpp(
        &self,
        request: AuctionExpirePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(auction_expire_statements_like_cpp(&request))
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mail(id: u64, receiver: u64) -> MailInsertRowLikeCpp {
        MailInsertRowLikeCpp {
            mail_id: id,
            message_type: 2,
            stationery: 62,
            mail_template_id: 0,
            sender: 2,
            receiver,
            subject: "2589:0:1:10:5:0:0:0:0:0:0".into(),
            body: String::new(),
            has_items: true,
            expire_time: 1_700_000_000,
            deliver_time: 1_699_000_000,
            money: 0,
            cod: 0,
            checked: 4,
        }
    }

    #[test]
    fn auction_statement_builders_match_cpp_order() {
        let sell = auction_sell_statements_like_cpp(&AuctionSellPersistenceRequestLikeCpp {
            auction_id: 10,
            auction_house_id: 2,
            owner_guid: 1,
            min_bid: 1_000,
            buyout_or_unit_price: 5_000,
            deposit: 100,
            start_time: 100,
            end_time: 43_300,
            server_flags: 0,
            item_guid: 9001,
            owner_money_after: 900,
        });
        assert_eq!(sell.len(), 4);

        let bid = auction_bid_statements_like_cpp(&AuctionBidPersistenceRequestLikeCpp {
            auction_id: 10,
            bidder_guid: 2,
            bidder_money_after: 4_000,
            bid_amount: 1_500,
            server_flags: 0,
            insert_bidder_history: true,
            outbid_refund_mail: Some(sample_mail(50, 3)),
        });
        assert_eq!(bid.len(), 4);

        let buyout = auction_buyout_statements_like_cpp(&AuctionBuyoutPersistenceRequestLikeCpp {
            auction_id: 10,
            buyer_guid: 2,
            buyer_money_after: 1_000,
            item_guid: 9001,
            won_mail: sample_mail(51, 2),
            sold_mail: sample_mail(52, 1),
            outbid_refund_mail: Some(sample_mail(53, 3)),
        });
        assert_eq!(buyout.len(), 7);

        let cancel = auction_cancel_statements_like_cpp(&AuctionCancelPersistenceRequestLikeCpp {
            auction_id: 10,
            owner_guid: 1,
            owner_money_after: Some(950),
            item_guid: 9001,
            owner_cancelled_mail: sample_mail(54, 1),
            bidder_removed_mail: Some(sample_mail(55, 2)),
        });
        assert_eq!(cancel.len(), 5);

        let expire = auction_expire_statements_like_cpp(&AuctionExpirePersistenceRequestLikeCpp {
            auction_id: 10,
            item_guid: 9001,
            new_item_owner_guid: Some(2),
            item_mail: sample_mail(56, 2),
            sold_mail: Some(sample_mail(57, 1)),
        });
        assert_eq!(expire.len(), 5);

        let split_sell = auction_sell_split_statements_like_cpp(
            &AuctionSellPersistenceRequestLikeCpp {
                auction_id: 11,
                auction_house_id: 2,
                owner_guid: 1,
                min_bid: 500,
                buyout_or_unit_price: 2_000,
                deposit: 100,
                start_time: 100,
                end_time: 43_300,
                server_flags: 0,
                item_guid: 9002,
                owner_money_after: 900,
            },
            9001,
            15,
            2589,
            0,
            0,
            5,
            0,
            "",
            "",
            0,
            0,
            0,
            0,
            0,
            0,
        );
        use crate::statements::StatementDef;
        assert_eq!(split_sell.len(), 5);
        assert_eq!(
            split_sell[0].sql(),
            CharStatements::UPD_ITEM_INSTANCE_COUNT.sql()
        );
        assert_eq!(
            split_sell[1].sql(),
            CharStatements::INS_ITEM_INSTANCE_CLONE.sql()
        );
        assert_eq!(split_sell[2].sql(), CharStatements::INS_AUCTION.sql());
        assert_eq!(split_sell[3].sql(), CharStatements::INS_AUCTION_ITEMS.sql());
        assert_eq!(split_sell[4].sql(), CharStatements::UPD_CHAR_MONEY.sql());
    }
}
