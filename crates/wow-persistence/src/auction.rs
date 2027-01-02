// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free persistence capability for the durable Auction House lifecycle (#39).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `AuctionHouse/AuctionHouseMgr.{h,cpp}` (`LoadAuctions`, `AddAuction`,
//!   `RemoveAuction`, `SendAuctionOutbid`, `SendAuctionWon`, `SendAuctionSold`,
//!   `SendAuctionExpired`, `SendAuctionRemoved`, `SendAuctionCancelledToBidder`)
//! - `Handlers/AuctionHouseHandler.cpp` (`HandleAuctionSellItem`,
//!   `HandleAuctionPlaceBid`, `HandleAuctionRemoveItem`)

use crate::{MailInsertRowLikeCpp, PersistenceFutureLikeCpp};

/// Hydrated row from `CHAR_SEL_AUCTIONS` + `auction_items` + `CHAR_SEL_AUCTION_BIDDERS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedAuctionRowLikeCpp {
    pub id: u32,
    pub auction_house_id: u32,
    pub owner_guid: u64,
    pub bidder_guid: u64,
    pub min_bid: u64,
    pub buyout_or_unit_price: u64,
    pub deposit: u64,
    pub bid_amount: u64,
    pub start_time: i64,
    pub end_time: i64,
    pub server_flags: u8,
    pub item_guid: u64,
    pub item_entry: u32,
    pub item_count: u32,
    pub bidder_history: Vec<u64>,
}

/// Atomic sell-item transaction (`INS_AUCTION`, `INS_AUCTION_ITEMS`,
/// `DEL_CHAR_INVENTORY_ITEM`, `UPD_CHAR_MONEY`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionSellPersistenceRequestLikeCpp {
    pub auction_id: u32,
    pub auction_house_id: u32,
    pub owner_guid: u64,
    pub min_bid: u64,
    pub buyout_or_unit_price: u64,
    pub deposit: u64,
    pub start_time: i64,
    pub end_time: i64,
    pub server_flags: u8,
    pub item_guid: u64,
    pub owner_money_after: u64,
}

/// Atomic bid transaction (`UPD_CHAR_MONEY`, `UPD_AUCTION_BID`, optional
/// `INS_AUCTION_BIDDER`, optional outbid refund mail).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionBidPersistenceRequestLikeCpp {
    pub auction_id: u32,
    pub bidder_guid: u64,
    pub bidder_money_after: u64,
    pub bid_amount: u64,
    pub server_flags: u8,
    pub insert_bidder_history: bool,
    pub outbid_refund_mail: Option<MailInsertRowLikeCpp>,
}

/// Atomic buyout transaction (`UPD_CHAR_MONEY`, `DEL_AUCTION`, `UPD_ITEM_OWNER`,
/// won mail + item attachment, sold mail, optional outbid refund mail).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionBuyoutPersistenceRequestLikeCpp {
    pub auction_id: u32,
    pub buyer_guid: u64,
    pub buyer_money_after: u64,
    pub item_guid: u64,
    pub won_mail: MailInsertRowLikeCpp,
    pub sold_mail: MailInsertRowLikeCpp,
    pub outbid_refund_mail: Option<MailInsertRowLikeCpp>,
}

/// Atomic cancel transaction (`DEL_AUCTION`, optional `UPD_CHAR_MONEY` cancel fee,
/// owner return mail + item attachment, optional bidder refund mail).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionCancelPersistenceRequestLikeCpp {
    pub auction_id: u32,
    pub owner_guid: u64,
    pub owner_money_after: Option<u64>,
    pub item_guid: u64,
    pub owner_cancelled_mail: MailInsertRowLikeCpp,
    pub bidder_removed_mail: Option<MailInsertRowLikeCpp>,
}

/// Atomic expiry transaction (`DEL_AUCTION`, optional `UPD_ITEM_OWNER`,
/// item mail + optional sold proceeds mail).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuctionExpirePersistenceRequestLikeCpp {
    pub auction_id: u32,
    pub item_guid: u64,
    pub new_item_owner_guid: Option<u64>,
    pub item_mail: MailInsertRowLikeCpp,
    pub sold_mail: Option<MailInsertRowLikeCpp>,
}

/// Classified transactional outcome for Auction House mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuctionPersistenceOutcomeLikeCpp {
    Committed,
    DefinitelyRolledBack { reason: String },
    CommitOutcomeUnknown { reason: String },
}

/// SQLx-free durable Auction House persistence capability.
pub trait AuctionHousePersistencePortLikeCpp: Send + Sync {
    fn next_auction_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u32, String>>;

    fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>>;

    fn load_auctions_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<LoadedAuctionRowLikeCpp>, String>>;

    fn persist_auction_sell_like_cpp(
        &self,
        request: AuctionSellPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp>;

    /// Atomic split-stack sell-item transaction (`UPD_ITEM_INSTANCE_COUNT`,
    /// `INS_ITEM_INSTANCE_CLONE`, `INS_AUCTION`, `INS_AUCTION_ITEMS`,
    /// `UPD_CHAR_MONEY`) when listing a partial stack (`use_count < count`).
    ///
    /// Defaults to [`Self::persist_auction_sell_like_cpp`] so test doubles
    /// implementing only whole-stack sell remain source-compatible.
    #[allow(clippy::too_many_arguments)]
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
        let _ = (
            source_item_guid,
            source_count_after,
            item_entry,
            creator_guid,
            gift_creator_guid,
            count,
            expiration,
            charges,
            enchantments,
            flags,
            durability,
            create_played_time,
            random_properties_id,
            property_seed,
            context,
        );
        self.persist_auction_sell_like_cpp(request)
    }

    fn persist_auction_bid_like_cpp(
        &self,
        request: AuctionBidPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp>;

    fn persist_auction_buyout_like_cpp(
        &self,
        request: AuctionBuyoutPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp>;

    fn persist_auction_cancel_like_cpp(
        &self,
        request: AuctionCancelPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp>;

    fn persist_auction_expire_like_cpp(
        &self,
        request: AuctionExpirePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp>;
}
