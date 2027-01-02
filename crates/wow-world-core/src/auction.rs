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
use wow_packet::ServerPacket;
use wow_packet::packets::auction::{
    AuctionBidderNotification, AuctionBucketKey, AuctionClosedNotification, AuctionItem,
    AuctionListItemsResult, AuctionOutbidNotification, AuctionOwnerBidNotification,
    AuctionOwnerNotification, AuctionReplicateResponse, AuctionWonNotification,
};
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::mail::{MailItemEnchantData, MailItemGemData};
use wow_persistence::{
    AuctionBidPersistenceRequestLikeCpp, AuctionBuyoutPersistenceRequestLikeCpp,
    AuctionCancelPersistenceRequestLikeCpp, AuctionExpirePersistenceRequestLikeCpp,
    AuctionHousePersistencePortLikeCpp, AuctionPersistenceOutcomeLikeCpp,
    AuctionSellPersistenceRequestLikeCpp, MailInsertRowLikeCpp,
};

mod expiry_and_queries;
use self::expiry_and_queries::{build_auction_mail_pair_like_cpp, item_instance_from_item};
pub use self::expiry_and_queries::{
    build_auction_sold_mail_body_like_cpp, build_auction_won_mail_body_like_cpp,
    build_item_auction_mail_subject_like_cpp,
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
    /// Auctions whose DB transaction returned `CommitOutcomeUnknown`; kept
    /// permanently excluded from subsequent mutations and expiry until restart
    /// or reconciliation so double-settlement is impossible.
    quarantined: HashSet<u32>,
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
    fallback_split_item_id: AtomicU64,
    item_guid_generator: std::sync::OnceLock<Arc<wow_core::ObjectGuidGenerator>>,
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
                quarantined: HashSet::new(),
                replication_counter: 1,
            }),
            persistence,
            fallback_auction_id: AtomicU32::new(1),
            fallback_mail_id: AtomicU64::new(500_000_000),
            fallback_split_item_id: AtomicU64::new(900_000_000),
            item_guid_generator: std::sync::OnceLock::new(),
            mail_delivery_delay_secs: MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP,
        }
    }

    /// Install the DB-seeded canonical `HighGuid::Item` generator for production split-stack listings.
    pub fn set_item_guid_generator_like_cpp(&self, generator: Arc<wow_core::ObjectGuidGenerator>) {
        let _ = self.item_guid_generator.set(generator);
    }

    /// Allocate a fresh item GUID for split-stack auction listings.
    #[must_use]
    pub fn allocate_split_item_guid_like_cpp(&self, realm_id: u16) -> Option<ObjectGuid> {
        if let Some(generator) = self.item_guid_generator.get() {
            return Some(ObjectGuid::create_item(
                realm_id,
                generator.generate() as i64,
            ));
        }
        (!self.has_persistence_port_like_cpp())
            .then(|| self.allocate_fallback_split_item_guid_like_cpp(realm_id))
    }

    #[must_use]
    pub fn has_persistence_port_like_cpp(&self) -> bool {
        self.persistence.is_some()
    }

    #[must_use]
    pub fn allocate_fallback_split_item_guid_like_cpp(&self, realm_id: u16) -> ObjectGuid {
        let db_id = self.fallback_split_item_id.fetch_add(1, Ordering::Relaxed) as i64;
        ObjectGuid::create_item(realm_id, db_id)
    }

    /// Returns whether any live auction currently holds `item_guid`
    /// (`AuctionHouseMgr::GetAItem`, `AuctionHouseHandler.cpp:893`).
    #[must_use]
    pub fn has_item_guid_like_cpp(&self, item_guid: ObjectGuid) -> bool {
        self.state.lock().map_or(true, |guard| {
            guard.houses.values().any(|house| {
                house
                    .values()
                    .any(|posting| posting.item.object().guid() == item_guid)
            })
        })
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

    pub(self) fn quarantine_auction_like_cpp(&self, auction_id: u32) {
        if let Ok(mut guard) = self.state.lock() {
            guard.quarantined.insert(auction_id);
        }
    }

    /// Returns whether `auction_id` is permanently quarantined following an
    /// ambiguous persistence outcome (`CommitOutcomeUnknown`).
    #[must_use]
    pub fn is_auction_quarantined_like_cpp(&self, auction_id: u32) -> bool {
        self.state
            .lock()
            .map_or(true, |guard| guard.quarantined.contains(&auction_id))
    }

    fn try_acquire_in_flight(
        &self,
        auction_id: u32,
    ) -> Result<AuctionInFlightGuardLikeCpp<'_>, AuctionResultLikeCpp> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| AuctionResultLikeCpp::DatabaseError)?;
        if guard.quarantined.contains(&auction_id) {
            return Err(AuctionResultLikeCpp::DatabaseError);
        }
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
        self.sell_item_checked_like_cpp(
            house_id,
            owner,
            owner_account_id,
            owner_money_before,
            item,
            min_bid,
            buyout_or_unit_price,
            deposit,
            runtime_minutes,
        )
        .await
        .map_err(|(err, _)| err)
    }

    /// Like [`Self::sell_item_like_cpp`], also reporting whether an error came
    /// from an ambiguous `CommitOutcomeUnknown` so the caller can quarantine
    /// the player's exclusive money persistence tracker.
    #[allow(clippy::too_many_arguments)]
    pub async fn sell_item_checked_like_cpp(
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
    ) -> Result<(u32, u64), (AuctionResultLikeCpp, bool)> {
        if owner_money_before < deposit {
            return Err((AuctionResultLikeCpp::NotEnoughMoney, false));
        }
        let owner_money_after = owner_money_before - deposit;
        let auction_id = self
            .allocate_auction_id()
            .await
            .map_err(|err| (err, false))?;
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
                AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. } => {
                    return Err((AuctionResultLikeCpp::DatabaseError, false));
                }
                AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                    self.quarantine_auction_like_cpp(auction_id);
                    return Err((AuctionResultLikeCpp::DatabaseError, true));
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
            .map_err(|_| (AuctionResultLikeCpp::DatabaseError, false))?;
        guard
            .houses
            .entry(house_id)
            .or_default()
            .insert(auction_id, posting);
        guard.replication_counter = guard.replication_counter.wrapping_add(1);
        Ok((auction_id, owner_money_after))
    }

    /// Commit a split-stack auction sale (`use_count < source.count()`),
    /// atomically persisting `UPD_ITEM_INSTANCE_COUNT` + `INS_ITEM_INSTANCE_CLONE`
    /// + `INS_AUCTION` + `INS_AUCTION_ITEMS` + `UPD_CHAR_MONEY` before adding the
    /// posting to memory, with identical `CommitOutcomeUnknown` quarantine rules.
    #[allow(clippy::too_many_arguments)]
    pub async fn sell_split_item_checked_like_cpp(
        &self,
        house_id: u32,
        owner: ObjectGuid,
        owner_account_id: u32,
        owner_money_before: u64,
        source_item_guid: ObjectGuid,
        source_count_after: u32,
        cloned_item: Item,
        charges: String,
        enchantments: String,
        min_bid: u64,
        buyout_or_unit_price: u64,
        deposit: u64,
        runtime_minutes: u32,
    ) -> Result<(u32, u64), (AuctionResultLikeCpp, bool)> {
        if owner_money_before < deposit {
            return Err((AuctionResultLikeCpp::NotEnoughMoney, false));
        }
        let owner_money_after = owner_money_before - deposit;
        let auction_id = self
            .allocate_auction_id()
            .await
            .map_err(|err| (err, false))?;
        let now = GameTime::now().as_secs() as i64;
        let end_time = now.saturating_add(i64::from(runtime_minutes) * 60);

        if let Some(ref port) = self.persistence {
            let cloned_data = cloned_item.data();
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
                item_guid: cloned_item.object().guid().counter() as u64,
                owner_money_after,
            };
            match port
                .persist_auction_sell_split_like_cpp(
                    req,
                    source_item_guid.counter() as u64,
                    source_count_after,
                    cloned_item.object().entry(),
                    cloned_data.creator.counter() as u64,
                    cloned_data.gift_creator.counter() as u64,
                    cloned_item.count(),
                    cloned_data.expiration,
                    charges,
                    enchantments,
                    cloned_data.dynamic_flags,
                    cloned_data.durability,
                    cloned_data.create_played_time,
                    cloned_data.random_properties_id,
                    cloned_data.property_seed,
                    u8::try_from(cloned_data.context).unwrap_or(0),
                )
                .await
            {
                AuctionPersistenceOutcomeLikeCpp::Committed => {}
                AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. } => {
                    return Err((AuctionResultLikeCpp::DatabaseError, false));
                }
                AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                    self.quarantine_auction_like_cpp(auction_id);
                    return Err((AuctionResultLikeCpp::DatabaseError, true));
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
            item: cloned_item,
            bidder_history: HashSet::new(),
        };

        let mut guard = self
            .state
            .lock()
            .map_err(|_| (AuctionResultLikeCpp::DatabaseError, false))?;
        guard
            .houses
            .entry(house_id)
            .or_default()
            .insert(auction_id, posting);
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
            auction.bid_amount.saturating_add(
                calculate_auction_min_increment_like_cpp(auction.bid_amount).max(100),
            )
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
            let subject =
                build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Outbid, &auction);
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
                    AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. } => {
                        return Err(AuctionResultLikeCpp::DatabaseError);
                    }
                    AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                        self.quarantine_auction_like_cpp(auction_id);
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
                    AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. } => {
                        return Err(AuctionResultLikeCpp::DatabaseError);
                    }
                    AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                        self.quarantine_auction_like_cpp(auction_id);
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
            (auction
                .bid_amount
                .saturating_mul(AUCTION_CANCEL_PENALTY_PCT_LIKE_CPP))
                / 100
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
                AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. } => {
                    return Err(AuctionResultLikeCpp::DatabaseError);
                }
                AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                    self.quarantine_auction_like_cpp(auction_id);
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
}
