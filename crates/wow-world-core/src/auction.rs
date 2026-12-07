// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Auction House runtime manager (`AuctionHouseMgrLikeCpp`, #39).
//!
//! Owns the 4 auction houses (`1` shared, `2` Alliance, `6` Horde, `7` Goblin),
//! per-auction in-flight concurrency guards (never holding the state mutex
//! across `.await`), commit-before-apply persistence via
//! [`AuctionHousePersistencePortLikeCpp`], and C++ 3.4.3 mail settlement
//! formatting matching `AuctionHouse/AuctionHouseMgr.{h,cpp}`.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::ItemContext;
use wow_constants::auction::{
    AUCTION_CANCEL_PENALTY_PCT_LIKE_CPP, AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
    AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP, AUCTION_HOUSE_HORDE_ID_LIKE_CPP,
    AUCTION_HOUSE_SHARED_ID_LIKE_CPP, AuctionMailTypeLikeCpp, AuctionResultLikeCpp,
    calculate_auction_house_cut_like_cpp, calculate_auction_min_increment_like_cpp,
};
use wow_constants::mail::{
    MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP, MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP, mail_check_mask,
    mail_message_type, mail_state, mail_stationery,
};
use wow_core::{GameTime, ObjectGuid};
use wow_entities::{Item, ItemCreateInfo, PlayerMailItemRecord, PlayerMailRecord};
use wow_packet::packets::auction::{
    AuctionBidderNotification, AuctionBucketKey, AuctionClosedNotification, AuctionItem,
    AuctionListItemsResult, AuctionOutbidNotification, AuctionOwnerBidNotification,
    AuctionOwnerNotification, AuctionReplicateResponse, AuctionWonNotification,
};
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::mail::{MailItemEnchantData, MailItemGemData};
use wow_packet::ServerPacket;
use wow_persistence::{
    AuctionBidPersistenceRequestLikeCpp, AuctionBuyoutPersistenceRequestLikeCpp,
    AuctionCancelPersistenceRequestLikeCpp, AuctionExpirePersistenceRequestLikeCpp,
    AuctionHousePersistencePortLikeCpp, AuctionPersistenceOutcomeLikeCpp,
    AuctionSellPersistenceRequestLikeCpp, MailInsertRowLikeCpp,
};

/// One live auction posting inside an auction house (`AuctionPosting`).
#[derive(Debug, Clone)]
pub struct AuctionPostingLikeCpp {
    pub id: u32,
    pub auction_house_id: u32,
    pub owner: ObjectGuid,
    pub owner_account_id: u32,
    pub bidder: ObjectGuid,
    pub min_bid: u64,
    pub buyout_or_unit_price: u64,
    pub deposit: u64,
    pub bid_amount: u64,
    pub start_time: i64,
    pub end_time: i64,
    pub server_flags: u8,
    pub item: Item,
    pub bidder_history: HashSet<ObjectGuid>,
}

/// One settled mail + optional attached item produced by an auction transition.
#[derive(Debug, Clone)]
pub struct AuctionMailDeliveryLikeCpp {
    pub receiver_guid: ObjectGuid,
    pub record: PlayerMailRecord,
    pub items: Vec<Item>,
    pub notify_delay_secs: f32,
}

/// One direct notification packet to send to an online participant.
#[derive(Debug, Clone)]
pub struct AuctionDirectPacketLikeCpp {
    pub receiver_guid: ObjectGuid,
    pub bytes: Vec<u8>,
}

/// Outcome of a committed bid or buyout.
#[derive(Debug, Clone)]
pub struct AuctionBidOutcomeLikeCpp {
    pub auction_id: u32,
    pub bought_out: bool,
    pub price_paid: u64,
    pub bidder_money_after: u64,
    pub mails: Vec<AuctionMailDeliveryLikeCpp>,
    pub notifications: Vec<AuctionDirectPacketLikeCpp>,
}

/// Outcome of a committed seller cancellation.
#[derive(Debug, Clone)]
pub struct AuctionCancelOutcomeLikeCpp {
    pub auction_id: u32,
    pub cancel_cost: u64,
    pub owner_money_after: Option<u64>,
    pub mails: Vec<AuctionMailDeliveryLikeCpp>,
}

/// Outcome of one expired auction settlement.
#[derive(Debug, Clone)]
pub struct AuctionExpireOutcomeLikeCpp {
    pub auction_id: u32,
    pub had_bidder: bool,
    pub mails: Vec<AuctionMailDeliveryLikeCpp>,
    pub notifications: Vec<AuctionDirectPacketLikeCpp>,
}

#[derive(Default)]
struct AuctionHouseStateLikeCpp {
    houses: BTreeMap<u32, BTreeMap<u32, AuctionPostingLikeCpp>>,
    in_flight: HashSet<u32>,
    replication_counter: u32,
}

struct AuctionInFlightGuardLikeCpp<'a> {
    state: &'a Mutex<AuctionHouseStateLikeCpp>,
    auction_id: u32,
}

impl Drop for AuctionInFlightGuardLikeCpp<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.in_flight.remove(&self.auction_id);
        }
    }
}

/// Canonical Auction House manager shared across sessions (`AuctionHouseMgr`).
pub struct AuctionHouseMgrLikeCpp {
    state: Mutex<AuctionHouseStateLikeCpp>,
    persistence: Option<Arc<dyn AuctionHousePersistencePortLikeCpp>>,
    fallback_auction_id: AtomicU32,
    fallback_mail_id: AtomicU64,
    mail_delivery_delay_secs: u64,
}

impl Default for AuctionHouseMgrLikeCpp {
    fn default() -> Self {
        Self::new(None)
    }
}

impl AuctionHouseMgrLikeCpp {
    #[must_use]
    pub fn new(persistence: Option<Arc<dyn AuctionHousePersistencePortLikeCpp>>) -> Self {
        let mut houses = BTreeMap::new();
        for id in [
            AUCTION_HOUSE_SHARED_ID_LIKE_CPP,
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            AUCTION_HOUSE_HORDE_ID_LIKE_CPP,
            AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP,
        ] {
            houses.insert(id, BTreeMap::new());
        }
        Self {
            state: Mutex::new(AuctionHouseStateLikeCpp {
                houses,
                in_flight: HashSet::new(),
                replication_counter: 1,
            }),
            persistence,
            fallback_auction_id: AtomicU32::new(1),
            fallback_mail_id: AtomicU64::new(500_000_000),
            mail_delivery_delay_secs: MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP,
        }
    }

    #[must_use]
    pub fn with_mail_delivery_delay_secs(mut self, delay_secs: u64) -> Self {
        self.mail_delivery_delay_secs = delay_secs;
        self
    }

    async fn allocate_auction_id(&self) -> Result<u32, AuctionResultLikeCpp> {
        if let Some(ref port) = self.persistence {
            port.next_auction_id_like_cpp()
                .await
                .map_err(|_| AuctionResultLikeCpp::DatabaseError)
        } else {
            Ok(self.fallback_auction_id.fetch_add(1, Ordering::Relaxed))
        }
    }

    async fn allocate_mail_id(&self) -> Result<u64, AuctionResultLikeCpp> {
        if let Some(ref port) = self.persistence {
            port.next_mail_id_like_cpp()
                .await
                .map_err(|_| AuctionResultLikeCpp::DatabaseError)
        } else {
            Ok(self.fallback_mail_id.fetch_add(1, Ordering::Relaxed))
        }
    }

    fn try_acquire_in_flight(
        &self,
        auction_id: u32,
    ) -> Result<AuctionInFlightGuardLikeCpp<'_>, AuctionResultLikeCpp> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
        if !guard.in_flight.insert(auction_id) {
            return Err(AuctionResultLikeCpp::AuctionHouseBusy);
        }
        Ok(AuctionInFlightGuardLikeCpp {
            state: &self.state,
            auction_id,
        })
    }

    /// Hydrate active auctions from the database on world startup (`AuctionHouseMgr::LoadAuctions`).
    pub async fn load_from_persistence_like_cpp(&self, realm_id: u16) -> Result<usize, String> {
        let Some(ref port) = self.persistence else {
            return Ok(0);
        };
        let rows = port.load_auctions_like_cpp().await?;
        let count = rows.len();
        let mut guard = self.state.lock().map_err(|_| "auction mutex poisoned")?;
        for row in rows {
            let owner = ObjectGuid::create_player(realm_id, row.owner_guid as i64);
            let bidder = if row.bidder_guid != 0 {
                ObjectGuid::create_player(realm_id, row.bidder_guid as i64)
            } else {
                ObjectGuid::EMPTY
            };
            let item_guid = ObjectGuid::create_item(realm_id, row.item_guid as i64);
            let mut item = Item::new(row.start_time);
            item.initialize_created_state(ItemCreateInfo {
                guid: item_guid,
                item_id: row.item_entry,
                context: ItemContext::None,
                owner: Some(owner),
                max_durability: 0,
                expiration: 0,
                spell_charges: [0; 5],
            });
            item.set_count(row.item_count.max(1));
            let bidder_history = row
                .bidder_history
                .into_iter()
                .map(|low| ObjectGuid::create_player(realm_id, low as i64))
                .collect();
            let posting = AuctionPostingLikeCpp {
                id: row.id,
                auction_house_id: row.auction_house_id,
                owner,
                owner_account_id: 0,
                bidder,
                min_bid: row.min_bid,
                buyout_or_unit_price: row.buyout_or_unit_price,
                deposit: row.deposit,
                bid_amount: row.bid_amount,
                start_time: row.start_time,
                end_time: row.end_time,
                server_flags: row.server_flags,
                item,
                bidder_history,
            };
            guard
                .houses
                .entry(row.auction_house_id)
                .or_default()
                .insert(row.id, posting);
        }
        Ok(count)
    }

    /// Snapshot one auction by house and ID (read-only).
    #[must_use]
    pub fn get_auction_like_cpp(
        &self,
        house_id: u32,
        auction_id: u32,
    ) -> Option<AuctionPostingLikeCpp> {
        let guard = self.state.lock().ok()?;
        guard.houses.get(&house_id)?.get(&auction_id).cloned()
    }

    /// Count active auctions in one house.
    #[must_use]
    pub fn house_auction_count_like_cpp(&self, house_id: u32) -> usize {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.houses.get(&house_id).map(BTreeMap::len))
            .unwrap_or(0)
    }

    /// Commit and publish a new auction (`CMSG_AUCTION_SELL_ITEM`).
    #[allow(clippy::too_many_arguments)]
    pub async fn sell_item_like_cpp(
        &self,
        house_id: u32,
        owner: ObjectGuid,
        owner_account_id: u32,
        owner_money_before: u64,
        item: Item,
        min_bid: u64,
        buyout_or_unit_price: u64,
        deposit: u64,
        runtime_minutes: u32,
    ) -> Result<(u32, u64), AuctionResultLikeCpp> {
        if owner_money_before < deposit {
            return Err(AuctionResultLikeCpp::NotEnoughMoney);
        }
        let owner_money_after = owner_money_before - deposit;
        let auction_id = self.allocate_auction_id().await?;
        let now = GameTime::now().as_secs() as i64;
        let end_time = now.saturating_add(i64::from(runtime_minutes) * 60);

        if let Some(ref port) = self.persistence {
            let req = AuctionSellPersistenceRequestLikeCpp {
                auction_id,
                auction_house_id: house_id,
                owner_guid: owner.counter() as u64,
                min_bid,
                buyout_or_unit_price,
                deposit,
                start_time: now,
                end_time,
                server_flags: 0,
                item_guid: item.object().guid().counter() as u64,
                owner_money_after,
            };
            match port.persist_auction_sell_like_cpp(req).await {
                AuctionPersistenceOutcomeLikeCpp::Committed => {}
                AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. }
                | AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                    return Err(AuctionResultLikeCpp::DatabaseError);
                }
            }
        }

        let posting = AuctionPostingLikeCpp {
            id: auction_id,
            auction_house_id: house_id,
            owner,
            owner_account_id,
            bidder: ObjectGuid::EMPTY,
            min_bid,
            buyout_or_unit_price,
            deposit,
            bid_amount: 0,
            start_time: now,
            end_time,
            server_flags: 0,
            item,
            bidder_history: HashSet::new(),
        };

        let mut guard = self
            .state
            .lock()
            .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
        guard.houses.entry(house_id).or_default().insert(auction_id, posting);
        guard.replication_counter = guard.replication_counter.wrapping_add(1);
        Ok((auction_id, owner_money_after))
    }

    /// Commit a bid or immediate buyout (`CMSG_AUCTION_PLACE_BID`), serialized
    /// per auction via an RAII in-flight guard so two concurrent buyers never
    /// double-buy or double-refund across `.await`.
    #[allow(clippy::too_many_arguments)]
    pub async fn place_bid_like_cpp(
        &self,
        house_id: u32,
        auction_id: u32,
        bidder: ObjectGuid,
        bidder_account_id: u32,
        bidder_money_before: u64,
        bid_amount: u64,
    ) -> Result<AuctionBidOutcomeLikeCpp, AuctionResultLikeCpp> {
        let _in_flight = self.try_acquire_in_flight(auction_id)?;

        let auction = {
            let guard = self
                .state
                .lock()
                .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
            guard
                .houses
                .get(&house_id)
                .and_then(|h| h.get(&auction_id))
                .cloned()
                .ok_or(AuctionResultLikeCpp::ItemNotFound)?
        };

        if auction.owner == bidder
            || (auction.owner_account_id != 0 && auction.owner_account_id == bidder_account_id)
        {
            return Err(AuctionResultLikeCpp::BidOwn);
        }

        let can_bid = auction.min_bid != 0;
        let can_buyout = auction.buyout_or_unit_price != 0;
        if !can_bid && bid_amount != auction.buyout_or_unit_price {
            return Err(AuctionResultLikeCpp::BidIncrement);
        }

        let min_required_bid = if auction.bid_amount != 0 {
            auction
                .bid_amount
                .saturating_add(calculate_auction_min_increment_like_cpp(auction.bid_amount).max(100))
        } else {
            auction.min_bid
        };
        let is_buyout = can_buyout && bid_amount >= auction.buyout_or_unit_price;
        if can_bid && !is_buyout && bid_amount < min_required_bid {
            return Err(AuctionResultLikeCpp::HigherBid);
        }

        let effective_bid = if is_buyout {
            auction.buyout_or_unit_price
        } else {
            bid_amount
        };

        let price_to_pay = if !auction.bidder.is_empty() && auction.bidder == bidder {
            effective_bid.saturating_sub(auction.bid_amount)
        } else {
            effective_bid
        };

        if bidder_money_before < price_to_pay {
            return Err(AuctionResultLikeCpp::NotEnoughMoney);
        }
        let bidder_money_after = bidder_money_before - price_to_pay;
        let now = GameTime::now().as_secs() as i64;

        let prev_bidder = (!auction.bidder.is_empty() && auction.bidder != bidder)
            .then_some((auction.bidder, auction.bid_amount));

        let mut mails = Vec::new();
        let mut notifications = Vec::new();

        let outbid_mail_row = if let Some((old_bidder, old_amount)) = prev_bidder {
            let outbid_mail_id = self.allocate_mail_id().await?;
            let subject = build_item_auction_mail_subject_like_cpp(
                AuctionMailTypeLikeCpp::Outbid,
                &auction,
            );
            let (row, delivery) = build_auction_mail_pair_like_cpp(
                outbid_mail_id,
                house_id,
                old_bidder,
                subject,
                String::new(),
                old_amount,
                Vec::new(),
                now,
                0,
            );
            mails.push(delivery);
            notifications.push(AuctionDirectPacketLikeCpp {
                receiver_guid: old_bidder,
                bytes: AuctionOutbidNotification {
                    info: AuctionBidderNotification {
                        auction_house_id: house_id as i32,
                        auction_id: auction.id as i32,
                        bidder,
                        item: item_instance_from_item(&auction.item),
                    },
                    bid_amount: effective_bid,
                    min_increment: calculate_auction_min_increment_like_cpp(effective_bid),
                }
                .to_bytes(),
            });
            Some(row)
        } else {
            None
        };

        if is_buyout {
            let won_mail_id = self.allocate_mail_id().await?;
            let sold_mail_id = self.allocate_mail_id().await?;
            let cut = calculate_auction_house_cut_like_cpp(house_id, effective_bid);
            let profit = effective_bid
                .saturating_add(auction.deposit)
                .saturating_sub(cut);

            let mut won_item = auction.item.clone();
            won_item.set_owner_guid(bidder);
            won_item.set_contained_in(bidder);

            let (won_row, won_delivery) = build_auction_mail_pair_like_cpp(
                won_mail_id,
                house_id,
                bidder,
                build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Won, &auction),
                build_auction_won_mail_body_like_cpp(
                    auction.owner,
                    effective_bid,
                    auction.buyout_or_unit_price,
                ),
                0,
                vec![won_item],
                now,
                0,
            );
            let (sold_row, sold_delivery) = build_auction_mail_pair_like_cpp(
                sold_mail_id,
                house_id,
                auction.owner,
                build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Sold, &auction),
                build_auction_sold_mail_body_like_cpp(
                    bidder,
                    effective_bid,
                    auction.buyout_or_unit_price,
                    auction.deposit,
                    cut,
                ),
                profit,
                Vec::new(),
                now,
                self.mail_delivery_delay_secs,
            );

            if let Some(ref port) = self.persistence {
                let req = AuctionBuyoutPersistenceRequestLikeCpp {
                    auction_id,
                    buyer_guid: bidder.counter() as u64,
                    buyer_money_after: bidder_money_after,
                    item_guid: auction.item.object().guid().counter() as u64,
                    won_mail: won_row,
                    sold_mail: sold_row,
                    outbid_refund_mail: outbid_mail_row,
                };
                match port.persist_auction_buyout_like_cpp(req).await {
                    AuctionPersistenceOutcomeLikeCpp::Committed => {}
                    AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. }
                    | AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                        return Err(AuctionResultLikeCpp::DatabaseError);
                    }
                }
            }

            {
                let mut guard = self
                    .state
                    .lock()
                    .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
                if let Some(h) = guard.houses.get_mut(&house_id) {
                    h.remove(&auction_id);
                }
                guard.replication_counter = guard.replication_counter.wrapping_add(1);
            }

            mails.push(won_delivery);
            mails.push(sold_delivery);
            notifications.push(AuctionDirectPacketLikeCpp {
                receiver_guid: bidder,
                bytes: AuctionWonNotification {
                    info: AuctionBidderNotification {
                        auction_house_id: house_id as i32,
                        auction_id: auction.id as i32,
                        bidder,
                        item: item_instance_from_item(&auction.item),
                    },
                }
                .to_bytes(),
            });
            notifications.push(AuctionDirectPacketLikeCpp {
                receiver_guid: auction.owner,
                bytes: AuctionClosedNotification {
                    info: AuctionOwnerNotification {
                        auction_id: auction.id as i32,
                        bid_amount: effective_bid,
                        item: item_instance_from_item(&auction.item),
                    },
                    proceeds_mail_delay: self.mail_delivery_delay_secs as f32,
                    sold: true,
                }
                .to_bytes(),
            });

            Ok(AuctionBidOutcomeLikeCpp {
                auction_id,
                bought_out: true,
                price_paid: price_to_pay,
                bidder_money_after,
                mails,
                notifications,
            })
        } else {
            let insert_history = !auction.bidder_history.contains(&bidder);
            if let Some(ref port) = self.persistence {
                let req = AuctionBidPersistenceRequestLikeCpp {
                    auction_id,
                    bidder_guid: bidder.counter() as u64,
                    bidder_money_after,
                    bid_amount: effective_bid,
                    server_flags: auction.server_flags,
                    insert_bidder_history: insert_history,
                    outbid_refund_mail: outbid_mail_row,
                };
                match port.persist_auction_bid_like_cpp(req).await {
                    AuctionPersistenceOutcomeLikeCpp::Committed => {}
                    AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. }
                    | AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                        return Err(AuctionResultLikeCpp::DatabaseError);
                    }
                }
            }

            {
                let mut guard = self
                    .state
                    .lock()
                    .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
                if let Some(live) = guard
                    .houses
                    .get_mut(&house_id)
                    .and_then(|h| h.get_mut(&auction_id))
                {
                    live.bidder = bidder;
                    live.bid_amount = effective_bid;
                    live.bidder_history.insert(bidder);
                }
                guard.replication_counter = guard.replication_counter.wrapping_add(1);
            }

            notifications.push(AuctionDirectPacketLikeCpp {
                receiver_guid: auction.owner,
                bytes: AuctionOwnerBidNotification {
                    info: AuctionOwnerNotification {
                        auction_id: auction.id as i32,
                        bid_amount: effective_bid,
                        item: item_instance_from_item(&auction.item),
                    },
                    min_increment: calculate_auction_min_increment_like_cpp(effective_bid),
                    bidder,
                }
                .to_bytes(),
            });

            Ok(AuctionBidOutcomeLikeCpp {
                auction_id,
                bought_out: false,
                price_paid: price_to_pay,
                bidder_money_after,
                mails,
                notifications,
            })
        }
    }

    /// Commit seller cancellation (`CMSG_AUCTION_REMOVE_ITEM`).
    ///
    /// Note: intentionally fixes TrinityCore's inverted `Bidder.IsEmpty()` check
    /// (`AuctionHouseHandler.cpp:511`): the 5% cancellation fee and bidder refund
    /// mail apply when `!auction.bidder.is_empty()`.
    pub async fn cancel_auction_like_cpp(
        &self,
        house_id: u32,
        auction_id: u32,
        requester: ObjectGuid,
        owner_money_before: u64,
    ) -> Result<AuctionCancelOutcomeLikeCpp, AuctionResultLikeCpp> {
        let _in_flight = self.try_acquire_in_flight(auction_id)?;

        let auction = {
            let guard = self
                .state
                .lock()
                .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
            guard
                .houses
                .get(&house_id)
                .and_then(|h| h.get(&auction_id))
                .cloned()
                .ok_or(AuctionResultLikeCpp::ItemNotFound)?
        };

        if auction.owner != requester {
            return Err(AuctionResultLikeCpp::DatabaseError);
        }

        let has_bidder = !auction.bidder.is_empty() && auction.bid_amount > 0;
        let cancel_cost = if has_bidder {
            (auction.bid_amount.saturating_mul(AUCTION_CANCEL_PENALTY_PCT_LIKE_CPP)) / 100
        } else {
            0
        };
        if owner_money_before < cancel_cost {
            return Err(AuctionResultLikeCpp::NotEnoughMoney);
        }
        let owner_money_after = (cancel_cost > 0).then(|| owner_money_before - cancel_cost);
        let now = GameTime::now().as_secs() as i64;

        let mut mails = Vec::new();
        let bidder_removed_row = if has_bidder {
            let bidder_mail_id = self.allocate_mail_id().await?;
            let (row, delivery) = build_auction_mail_pair_like_cpp(
                bidder_mail_id,
                house_id,
                auction.bidder,
                build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Removed, &auction),
                String::new(),
                auction.bid_amount,
                Vec::new(),
                now,
                0,
            );
            mails.push(delivery);
            Some(row)
        } else {
            None
        };

        let owner_mail_id = self.allocate_mail_id().await?;
        let mut returned_item = auction.item.clone();
        returned_item.set_owner_guid(auction.owner);
        returned_item.set_contained_in(auction.owner);
        let (owner_row, owner_delivery) = build_auction_mail_pair_like_cpp(
            owner_mail_id,
            house_id,
            auction.owner,
            build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Cancelled, &auction),
            String::new(),
            0,
            vec![returned_item],
            now,
            0,
        );
        mails.push(owner_delivery);

        if let Some(ref port) = self.persistence {
            let req = AuctionCancelPersistenceRequestLikeCpp {
                auction_id,
                owner_guid: auction.owner.counter() as u64,
                owner_money_after,
                item_guid: auction.item.object().guid().counter() as u64,
                owner_cancelled_mail: owner_row,
                bidder_removed_mail: bidder_removed_row,
            };
            match port.persist_auction_cancel_like_cpp(req).await {
                AuctionPersistenceOutcomeLikeCpp::Committed => {}
                AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. }
                | AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                    return Err(AuctionResultLikeCpp::DatabaseError);
                }
            }
        }

        {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
            if let Some(h) = guard.houses.get_mut(&house_id) {
                h.remove(&auction_id);
            }
            guard.replication_counter = guard.replication_counter.wrapping_add(1);
        }

        Ok(AuctionCancelOutcomeLikeCpp {
            auction_id,
            cancel_cost,
            owner_money_after,
            mails,
        })
    }

    /// Expire all due auctions (`end_time <= now`) across all 4 houses
    /// (`AuctionHouseMgr::Update`), settling won/sold or expired mails.
    pub async fn expire_due_auctions_like_cpp(&self, now: i64) -> Vec<AuctionExpireOutcomeLikeCpp> {
        let due: Vec<(u32, u32)> = {
            let Ok(guard) = self.state.lock() else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for (&house_id, auctions) in &guard.houses {
                for (&auction_id, posting) in auctions {
                    if posting.end_time <= now && !guard.in_flight.contains(&auction_id) {
                        out.push((house_id, auction_id));
                    }
                }
            }
            out
        };

        let mut settled = Vec::new();
        for (house_id, auction_id) in due {
            let Ok(_in_flight) = self.try_acquire_in_flight(auction_id) else {
                continue;
            };
            let Some(auction) = self.get_auction_like_cpp(house_id, auction_id) else {
                continue;
            };
            if auction.end_time > now {
                continue;
            }

            let had_bidder = !auction.bidder.is_empty() && auction.bid_amount > 0;
            let mut mails = Vec::new();
            let mut notifications = Vec::new();

            let Ok(item_mail_id) = self.allocate_mail_id().await else {
                continue;
            };

            let (item_mail_row, sold_mail_row, new_item_owner_guid) = if had_bidder {
                let Ok(sold_mail_id) = self.allocate_mail_id().await else {
                    continue;
                };
                let cut = calculate_auction_house_cut_like_cpp(house_id, auction.bid_amount);
                let profit = auction
                    .bid_amount
                    .saturating_add(auction.deposit)
                    .saturating_sub(cut);

                let mut won_item = auction.item.clone();
                won_item.set_owner_guid(auction.bidder);
                won_item.set_contained_in(auction.bidder);

                let (won_row, won_delivery) = build_auction_mail_pair_like_cpp(
                    item_mail_id,
                    house_id,
                    auction.bidder,
                    build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Won, &auction),
                    build_auction_won_mail_body_like_cpp(
                        auction.owner,
                        auction.bid_amount,
                        auction.buyout_or_unit_price,
                    ),
                    0,
                    vec![won_item],
                    now,
                    0,
                );
                let (sold_row, sold_delivery) = build_auction_mail_pair_like_cpp(
                    sold_mail_id,
                    house_id,
                    auction.owner,
                    build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Sold, &auction),
                    build_auction_sold_mail_body_like_cpp(
                        auction.bidder,
                        auction.bid_amount,
                        auction.buyout_or_unit_price,
                        auction.deposit,
                        cut,
                    ),
                    profit,
                    Vec::new(),
                    now,
                    self.mail_delivery_delay_secs,
                );
                mails.push(won_delivery);
                mails.push(sold_delivery);
                notifications.push(AuctionDirectPacketLikeCpp {
                    receiver_guid: auction.bidder,
                    bytes: AuctionWonNotification {
                        info: AuctionBidderNotification {
                            auction_house_id: house_id as i32,
                            auction_id: auction.id as i32,
                            bidder: auction.bidder,
                            item: item_instance_from_item(&auction.item),
                        },
                    }
                    .to_bytes(),
                });
                notifications.push(AuctionDirectPacketLikeCpp {
                    receiver_guid: auction.owner,
                    bytes: AuctionClosedNotification {
                        info: AuctionOwnerNotification {
                            auction_id: auction.id as i32,
                            bid_amount: auction.bid_amount,
                            item: item_instance_from_item(&auction.item),
                        },
                        proceeds_mail_delay: self.mail_delivery_delay_secs as f32,
                        sold: true,
                    }
                    .to_bytes(),
                });
                (won_row, Some(sold_row), Some(auction.bidder.counter() as u64))
            } else {
                let mut expired_item = auction.item.clone();
                expired_item.set_owner_guid(auction.owner);
                expired_item.set_contained_in(auction.owner);
                let (exp_row, exp_delivery) = build_auction_mail_pair_like_cpp(
                    item_mail_id,
                    house_id,
                    auction.owner,
                    build_item_auction_mail_subject_like_cpp(
                        AuctionMailTypeLikeCpp::Expired,
                        &auction,
                    ),
                    String::new(),
                    0,
                    vec![expired_item],
                    now,
                    0,
                );
                mails.push(exp_delivery);
                notifications.push(AuctionDirectPacketLikeCpp {
                    receiver_guid: auction.owner,
                    bytes: AuctionClosedNotification {
                        info: AuctionOwnerNotification {
                            auction_id: auction.id as i32,
                            bid_amount: 0,
                            item: item_instance_from_item(&auction.item),
                        },
                        proceeds_mail_delay: 0.0,
                        sold: false,
                    }
                    .to_bytes(),
                });
                (exp_row, None, None)
            };

            if let Some(ref port) = self.persistence {
                let req = AuctionExpirePersistenceRequestLikeCpp {
                    auction_id,
                    item_guid: auction.item.object().guid().counter() as u64,
                    new_item_owner_guid,
                    item_mail: item_mail_row,
                    sold_mail: sold_mail_row,
                };
                if !matches!(
                    port.persist_auction_expire_like_cpp(req).await,
                    AuctionPersistenceOutcomeLikeCpp::Committed
                ) {
                    continue;
                }
            }

            if let Ok(mut guard) = self.state.lock() {
                if let Some(h) = guard.houses.get_mut(&house_id) {
                    h.remove(&auction_id);
                }
                guard.replication_counter = guard.replication_counter.wrapping_add(1);
            }

            settled.push(AuctionExpireOutcomeLikeCpp {
                auction_id,
                had_bidder,
                mails,
                notifications,
            });
        }
        settled
    }

    /// Build `AuctionItem` list for `CMSG_AUCTION_LIST_OWNER_ITEMS`.
    #[must_use]
    pub fn build_owner_items_like_cpp(
        &self,
        house_id: u32,
        owner: ObjectGuid,
        now: i64,
    ) -> Vec<AuctionItem> {
        let Ok(guard) = self.state.lock() else {
            return Vec::new();
        };
        guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .filter(|p| p.owner == owner)
                    .map(|p| posting_to_auction_item(p, now, false))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Build `AuctionItem` list for `CMSG_AUCTION_LIST_BIDDER_ITEMS`.
    #[must_use]
    pub fn build_bidder_items_like_cpp(
        &self,
        house_id: u32,
        bidder: ObjectGuid,
        now: i64,
    ) -> Vec<AuctionItem> {
        let Ok(guard) = self.state.lock() else {
            return Vec::new();
        };
        guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .filter(|p| p.bidder == bidder || p.bidder_history.contains(&bidder))
                    .map(|p| posting_to_auction_item(p, now, false))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Build `AuctionReplicateResponse` for `CMSG_AUCTION_REPLICATE_ITEMS`.
    #[must_use]
    pub fn build_replicate_response_like_cpp(
        &self,
        house_id: u32,
        now: i64,
        max_count: u32,
    ) -> AuctionReplicateResponse {
        let Ok(guard) = self.state.lock() else {
            return AuctionReplicateResponse::default();
        };
        let limit = if max_count == 0 { 500 } else { max_count as usize };
        let items: Vec<AuctionItem> = guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .take(limit)
                    .map(|p| posting_to_auction_item(p, now, true))
                    .collect()
            })
            .unwrap_or_default();
        AuctionReplicateResponse {
            result: 0,
            desired_delay: 300,
            change_number_global: guard.replication_counter,
            change_number_cursor: guard.replication_counter,
            change_number_tombstone: 0,
            items,
        }
    }

    /// Build `AuctionListItemsResult` for all listings in one house.
    #[must_use]
    pub fn build_list_items_result_like_cpp(
        &self,
        house_id: u32,
        now: i64,
    ) -> AuctionListItemsResult {
        let Ok(guard) = self.state.lock() else {
            return AuctionListItemsResult::default();
        };
        let items: Vec<AuctionItem> = guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .take(50)
                    .map(|p| posting_to_auction_item(p, now, true))
                    .collect()
            })
            .unwrap_or_default();
        let total_count = guard
            .houses
            .get(&house_id)
            .map_or(0, |h| h.len() as u32);
        AuctionListItemsResult {
            total_count,
            desired_delay: 150,
            has_more_results: total_count as usize > items.len(),
            items,
            ..Default::default()
        }
    }
}

/// C++ `AuctionHouseMgr::BuildItemAuctionMailSubject` (`AuctionHouseMgr.cpp:447-475`).
#[must_use]
pub fn build_item_auction_mail_subject_like_cpp(
    mail_type: AuctionMailTypeLikeCpp,
    auction: &AuctionPostingLikeCpp,
) -> String {
    format!(
        "{}:0:{}:{}:{}:0:0:0:0:0:{}",
        auction.item.object().entry(),
        mail_type as i32,
        auction.id,
        auction.item.count(),
        auction.item.data().context as u32
    )
}

/// C++ `AuctionHouseMgr::BuildAuctionWonMailBody` (`AuctionHouseMgr.cpp:477-480`).
#[must_use]
pub fn build_auction_won_mail_body_like_cpp(
    owner_guid: ObjectGuid,
    bid: u64,
    buyout: u64,
) -> String {
    format!("{}:{}:{}:0", owner_guid.counter(), bid, buyout)
}

/// C++ `AuctionHouseMgr::BuildAuctionSoldMailBody` (`AuctionHouseMgr.cpp:482-485`).
#[must_use]
pub fn build_auction_sold_mail_body_like_cpp(
    bidder_guid: ObjectGuid,
    bid: u64,
    buyout: u64,
    deposit: u64,
    consignment: u64,
) -> String {
    format!(
        "{}:{}:{}:{}:{}:0",
        bidder_guid.counter(),
        bid,
        buyout,
        deposit,
        consignment
    )
}

#[allow(clippy::too_many_arguments)]
fn build_auction_mail_pair_like_cpp(
    mail_id: u64,
    house_id: u32,
    receiver_guid: ObjectGuid,
    subject: String,
    body: String,
    money: u64,
    items: Vec<Item>,
    now: i64,
    deliver_delay_secs: u64,
) -> (MailInsertRowLikeCpp, AuctionMailDeliveryLikeCpp) {
    let deliver_time = now.saturating_add(deliver_delay_secs as i64);
    let expire_time = deliver_time.saturating_add(MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP as i64);
    let checked = mail_check_mask::MAIL_CHECK_MASK_COPIED
        | if body.is_empty() {
            0
        } else {
            mail_check_mask::MAIL_CHECK_MASK_HAS_BODY
        };
    let receiver_low = receiver_guid.counter() as u64;
    let row = MailInsertRowLikeCpp {
        mail_id,
        message_type: mail_message_type::MAIL_AUCTION,
        stationery: mail_stationery::MAIL_STATIONERY_AUCTION as i8,
        mail_template_id: 0,
        sender: u64::from(house_id),
        receiver: receiver_low,
        subject: subject.clone(),
        body: body.clone(),
        has_items: !items.is_empty(),
        expire_time,
        deliver_time,
        money,
        cod: 0,
        checked: checked as u8,
    };
    let item_records = items
        .iter()
        .map(|it| PlayerMailItemRecord {
            item_guid: it.object().guid().counter() as u64,
            item_entry: it.object().entry(),
        })
        .collect();
    let record = PlayerMailRecord {
        mail_id,
        message_type: mail_message_type::MAIL_AUCTION,
        sender: u64::from(house_id),
        receiver: receiver_low,
        template_id: None,
        deliver_time: deliver_time.max(0) as u64,
        expire_time: expire_time.max(0) as u64,
        checked_flags: checked,
        stationery_id: mail_stationery::MAIL_STATIONERY_AUCTION,
        subject,
        body,
        money,
        cod: 0,
        items: item_records,
        state: mail_state::MAIL_STATE_UNCHANGED,
    };
    (
        row,
        AuctionMailDeliveryLikeCpp {
            receiver_guid,
            record,
            items,
            notify_delay_secs: deliver_delay_secs as f32,
        },
    )
}

fn item_instance_from_item(item: &Item) -> ItemInstance {
    let data = item.data();
    ItemInstance {
        item_id: item.object().entry() as i32,
        random_properties_seed: data.property_seed,
        random_properties_id: data.random_properties_id,
        item_bonus: None,
        modifications: wow_packet::packets::item::ItemModList::default(),
    }
}

fn posting_to_auction_item(
    posting: &AuctionPostingLikeCpp,
    now: i64,
    censor_server_side: bool,
) -> AuctionItem {
    let data = posting.item.data();
    let enchantments = data
        .enchantments
        .iter()
        .enumerate()
        .filter(|(_, e)| e.id != 0)
        .map(|(slot, e)| MailItemEnchantData {
            id: e.id,
            expiration: e.duration,
            charges: i32::from(e.charges),
            slot: slot as u8,
        })
        .collect();
    let gems = data
        .gems
        .iter()
        .enumerate()
        .filter(|(_, g)| g.item_id != 0)
        .map(|(slot, g)| MailItemGemData {
            slot: slot as u8,
            item: ItemInstance {
                item_id: g.item_id as i32,
                ..Default::default()
            },
        })
        .collect();
    let duration_left = (posting.end_time - now).max(0) as i32;
    let has_bid = !posting.bidder.is_empty() && posting.bid_amount > 0;
    AuctionItem {
        item: Some(item_instance_from_item(&posting.item)),
        count: posting.item.count() as i32,
        charges: data.spell_charges[0],
        flags: 0,
        auction_id: posting.id as i32,
        owner: posting.owner,
        min_bid: (posting.min_bid > 0).then_some(posting.min_bid),
        min_increment: has_bid
            .then(|| calculate_auction_min_increment_like_cpp(posting.bid_amount)),
        buyout_price: (posting.buyout_or_unit_price > 0).then_some(posting.buyout_or_unit_price),
        unit_price: None,
        duration_left,
        delete_reason: 0,
        censor_server_side_info: censor_server_side,
        censor_bid_info: false,
        item_guid: posting.item.object().guid(),
        owner_account_id: ObjectGuid::EMPTY,
        end_time: posting.end_time as i32,
        bidder: has_bid.then_some(posting.bidder),
        bid_amount: has_bid.then_some(posting.bid_amount),
        enchantments,
        gems,
        auction_bucket_key: Some(AuctionBucketKey {
            item_id: posting.item.object().entry(),
            item_level: 0,
            battle_pet_species_id: None,
            suffix_item_name_description_id: None,
        }),
        creator: (!data.creator.is_empty()).then_some(data.creator),
    }
}
