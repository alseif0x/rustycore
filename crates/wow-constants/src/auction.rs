// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Auction House constants, wire enums, and C++ 3.4.3 pricing/cut/deposit
//! formulas matching `AuctionHouse/AuctionHouseMgr.{h,cpp}`.

/// Shared/neutral auction house ID (`AuctionHouse.db2` ID 1).
pub const AUCTION_HOUSE_SHARED_ID_LIKE_CPP: u32 = 1;
/// Alliance auction house ID (`AuctionHouse.db2` ID 2).
pub const AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP: u32 = 2;
/// Horde auction house ID (`AuctionHouse.db2` ID 6).
pub const AUCTION_HOUSE_HORDE_ID_LIKE_CPP: u32 = 6;
/// Goblin / Blackwater neutral auction house ID (`AuctionHouse.db2` ID 7).
pub const AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP: u32 = 7;

/// Copper per silver (`SILVER = 100`).
pub const AUCTION_SILVER_LIKE_CPP: u64 = 100;
/// Minimum deposit in copper per 12h interval (`AH_MINIMUM_DEPOSIT = 100`).
pub const AUCTION_MINIMUM_DEPOSIT_LIKE_CPP: u64 = 100;

/// Allowed auction runtimes in minutes (`AuctionHouseHandler.cpp`).
pub const AUCTION_SHORT_TIME_MINUTES_LIKE_CPP: u32 = 12 * 60;
pub const AUCTION_MEDIUM_TIME_MINUTES_LIKE_CPP: u32 = 24 * 60;
pub const AUCTION_LONG_TIME_MINUTES_LIKE_CPP: u32 = 48 * 60;

/// Default consignment (cut) rate percentages from `AuctionHouse.db2`.
pub const AUCTION_STANDARD_CONSIGNMENT_RATE_PCT_LIKE_CPP: u64 = 5;
pub const AUCTION_GOBLIN_CONSIGNMENT_RATE_PCT_LIKE_CPP: u64 = 15;

/// Default deposit rate percentages from `AuctionHouse.db2`.
pub const AUCTION_STANDARD_DEPOSIT_RATE_PCT_LIKE_CPP: u64 = 15;
pub const AUCTION_GOBLIN_DEPOSIT_RATE_PCT_LIKE_CPP: u64 = 75;

/// Cancellation fee percentage charged when cancelling an auction with an active bidder (`5%`).
pub const AUCTION_CANCEL_PENALTY_PCT_LIKE_CPP: u64 = 5;

/// C++ `AuctionResult` (`AuctionHouseMgr.h:54-70`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuctionResultLikeCpp {
    Ok = 0,
    Inventory = 1,
    DatabaseError = 2,
    NotEnoughMoney = 3,
    ItemNotFound = 4,
    HigherBid = 5,
    BidIncrement = 7,
    BidOwn = 10,
    RestrictedAccountTrial = 13,
    HasRestriction = 17,
    AuctionHouseBusy = 18,
    AuctionHouseUnavailable = 19,
    CommodityPurchaseFailed = 21,
    ItemHasQuote = 23,
}

/// C++ `AuctionCommand` (`AuctionHouseMgr.h:72-77`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuctionCommandLikeCpp {
    SellItem = 0,
    Cancel = 1,
    PlaceBid = 2,
}

/// C++ `AuctionMailType` (`AuctionHouseMgr.h:79-88`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuctionMailTypeLikeCpp {
    Outbid = 0,
    Won = 1,
    Sold = 2,
    Expired = 3,
    Removed = 4,
    Cancelled = 5,
    Invoice = 6,
}

/// Consignment cut percentage for an auction house (`AuctionHouse.db2`).
#[must_use]
pub const fn auction_consignment_rate_pct_like_cpp(house_id: u32) -> u64 {
    if house_id == AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP {
        AUCTION_GOBLIN_CONSIGNMENT_RATE_PCT_LIKE_CPP
    } else {
        AUCTION_STANDARD_CONSIGNMENT_RATE_PCT_LIKE_CPP
    }
}

/// Deposit rate percentage for an auction house (`AuctionHouse.db2`).
#[must_use]
pub const fn auction_deposit_rate_pct_like_cpp(house_id: u32) -> u64 {
    if house_id == AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP {
        AUCTION_GOBLIN_DEPOSIT_RATE_PCT_LIKE_CPP
    } else {
        AUCTION_STANDARD_DEPOSIT_RATE_PCT_LIKE_CPP
    }
}

/// C++ `AuctionPosting::CalculateMinIncrement` (`AuctionHouseMgr.cpp:229-232`):
/// `CalculatePct(bidAmount / SILVER, 5) * SILVER`.
#[must_use]
pub const fn calculate_auction_min_increment_like_cpp(bid_amount: u64) -> u64 {
    let silver = bid_amount / AUCTION_SILVER_LIKE_CPP;
    ((silver * 5) / 100) * AUCTION_SILVER_LIKE_CPP
}

/// C++ `AuctionHouseObject::CalculateAuctionHouseCut` (`AuctionHouseMgr.cpp:1458-1461`).
#[must_use]
pub const fn calculate_auction_house_cut_like_cpp(house_id: u32, bid_amount: u64) -> u64 {
    (bid_amount.saturating_mul(auction_consignment_rate_pct_like_cpp(house_id))) / 100
}

/// C++ `AuctionHouseMgr::GetItemAuctionDeposit` (`AuctionHouseMgr.cpp:441-445`).
#[must_use]
pub fn calculate_item_auction_deposit_like_cpp(
    house_id: u32,
    sell_price_copper: u64,
    runtime_minutes: u32,
) -> u64 {
    let intervals = u64::from(runtime_minutes / AUCTION_SHORT_TIME_MINUTES_LIKE_CPP).max(1);
    let rate = auction_deposit_rate_pct_like_cpp(house_id) as f64 / 100.0;
    let raw = ((sell_price_copper as f64) * rate)
        .max(AUCTION_MINIMUM_DEPOSIT_LIKE_CPP as f64)
        .floor();
    let per_interval =
        (raw / (AUCTION_SILVER_LIKE_CPP as f64)).ceil() as u64 * AUCTION_SILVER_LIKE_CPP;
    per_interval.saturating_mul(intervals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auction_pricing_formulas_match_cpp() {
        assert_eq!(calculate_auction_min_increment_like_cpp(10_000), 500);
        assert_eq!(calculate_auction_min_increment_like_cpp(100), 0);
        assert_eq!(
            calculate_auction_house_cut_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, 10_000),
            500
        );
        assert_eq!(
            calculate_auction_house_cut_like_cpp(AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP, 10_000),
            1_500
        );
        // Minimum deposit is 1s per 12h interval.
        assert_eq!(calculate_item_auction_deposit_like_cpp(2, 0, 720), 100);
        assert_eq!(calculate_item_auction_deposit_like_cpp(2, 0, 1440), 200);
        assert_eq!(calculate_item_auction_deposit_like_cpp(2, 0, 2880), 400);
        // 10g vendor price * 15% = 1g 50s -> 15000 copper per 12h.
        assert_eq!(
            calculate_item_auction_deposit_like_cpp(2, 100_000, 720),
            15_000
        );
        assert_eq!(
            calculate_item_auction_deposit_like_cpp(7, 100_000, 720),
            75_000
        );
    }
}
