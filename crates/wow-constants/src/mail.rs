// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mail system constants and wire enums matching C++ 3.4.3
//! `Mails/Mail.h` and `Miscellaneous/SharedDefines.h:6404-6430`.

/// C++ `MAIL_BODY_ITEM_TEMPLATE` (`Mail.h:33`): plain letter item entry.
pub const MAIL_BODY_ITEM_TEMPLATE_LIKE_CPP: u32 = 8383;
/// C++ `MAX_CLIENT_MAIL_ITEMS` (`Mail.h:34`): max attachments a player can send.
pub const MAX_CLIENT_MAIL_ITEMS_LIKE_CPP: usize = 12;
/// C++ `MAX_MAIL_ITEMS` (`Mail.h:35`): max attachments in a single mail.
pub const MAX_MAIL_ITEMS_LIKE_CPP: usize = 16;
/// Hardcoded client postage cost per attachment (or base postage) in copper
/// (`MailHandler.cpp:130`).
pub const MAIL_POSTAGE_COST_COPPER_LIKE_CPP: u64 = 30;
/// Maximum inbox capacity before rejecting new sends (`MailHandler.cpp:153`).
pub const MAX_MAILBOX_CAPACITY_LIKE_CPP: usize = 100;
/// Maximum mails returned in one `SMSG_MAIL_LIST_RESULT` (`MailHandler.cpp:573`).
pub const MAIL_LIST_MAX_DISPLAY_LIKE_CPP: usize = 100;
/// Default delivery delay across different accounts in seconds (`CONFIG_MAIL_DELIVERY_DELAY = 3600`).
pub const MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP: u64 = 3600;
/// Seconds per day (`DAY`).
pub const MAIL_DAY_SECS_LIKE_CPP: u64 = 86_400;
/// Expiry delays in seconds (`Mail.cpp:208-217`).
pub const MAIL_EXPIRE_COD_SECS_LIKE_CPP: u64 = 3 * MAIL_DAY_SECS_LIKE_CPP;
pub const MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP: u64 = 30 * MAIL_DAY_SECS_LIKE_CPP;
pub const MAIL_EXPIRE_GM_SECS_LIKE_CPP: u64 = 90 * MAIL_DAY_SECS_LIKE_CPP;

/// C++ `MailMessageType` (`Mail.h:37-48`).
pub mod mail_message_type {
    pub const MAIL_NORMAL: u8 = 0;
    pub const MAIL_AUCTION: u8 = 2;
    pub const MAIL_CREATURE: u8 = 3;
    pub const MAIL_GAMEOBJECT: u8 = 4;
    pub const MAIL_CALENDAR: u8 = 5;
    pub const MAIL_BLACKMARKET: u8 = 6;
    pub const MAIL_COMMERCE_AUCTION: u8 = 7;
    pub const MAIL_AUCTION_2: u8 = 8;
    pub const MAIL_ARTISANS_CONSORTIUM: u8 = 9;
}

/// C++ `MailCheckMask` (`Mail.h:50-58`).
pub mod mail_check_mask {
    pub const MAIL_CHECK_MASK_NONE: u32 = 0x00;
    pub const MAIL_CHECK_MASK_READ: u32 = 0x01;
    pub const MAIL_CHECK_MASK_RETURNED: u32 = 0x02;
    pub const MAIL_CHECK_MASK_COPIED: u32 = 0x04;
    pub const MAIL_CHECK_MASK_COD_PAYMENT: u32 = 0x08;
    pub const MAIL_CHECK_MASK_HAS_BODY: u32 = 0x10;
}

/// C++ `MailStationery` (`Mail.h:61-70`).
pub mod mail_stationery {
    pub const MAIL_STATIONERY_TEST: i32 = 1;
    pub const MAIL_STATIONERY_DEFAULT: i32 = 41;
    pub const MAIL_STATIONERY_GM: i32 = 61;
    pub const MAIL_STATIONERY_AUCTION: i32 = 62;
    pub const MAIL_STATIONERY_VAL: i32 = 64;
    pub const MAIL_STATIONERY_CHR: i32 = 65;
    pub const MAIL_STATIONERY_ORP: i32 = 67;
}

/// C++ `MailState` (`Mail.h:72-77`).
pub mod mail_state {
    pub const MAIL_STATE_UNCHANGED: u8 = 1;
    pub const MAIL_STATE_CHANGED: u8 = 2;
    pub const MAIL_STATE_DELETED: u8 = 3;
}

/// C++ `MailResponseType` (`SharedDefines.h:6404-6412`).
pub mod mail_response_type {
    pub const MAIL_SEND: i32 = 0;
    pub const MAIL_MONEY_TAKEN: i32 = 1;
    pub const MAIL_ITEM_TAKEN: i32 = 2;
    pub const MAIL_RETURNED_TO_SENDER: i32 = 3;
    pub const MAIL_DELETED: i32 = 4;
    pub const MAIL_MADE_PERMANENT: i32 = 5;
}

/// C++ `MailResponseResult` (`SharedDefines.h:6414-6430`).
pub mod mail_response_result {
    pub const MAIL_OK: i32 = 0;
    pub const MAIL_ERR_EQUIP_ERROR: i32 = 1;
    pub const MAIL_ERR_CANNOT_SEND_TO_SELF: i32 = 2;
    pub const MAIL_ERR_NOT_ENOUGH_MONEY: i32 = 3;
    pub const MAIL_ERR_RECIPIENT_NOT_FOUND: i32 = 4;
    pub const MAIL_ERR_NOT_YOUR_TEAM: i32 = 5;
    pub const MAIL_ERR_INTERNAL_ERROR: i32 = 6;
    pub const MAIL_ERR_DISABLED_FOR_TRIAL_ACC: i32 = 14;
    pub const MAIL_ERR_RECIPIENT_CAP_REACHED: i32 = 15;
    pub const MAIL_ERR_CANT_SEND_WRAPPED_COD: i32 = 16;
    pub const MAIL_ERR_MAIL_AND_CHAT_SUSPENDED: i32 = 17;
    pub const MAIL_ERR_TOO_MANY_ATTACHMENTS: i32 = 18;
    pub const MAIL_ERR_MAIL_ATTACHMENT_INVALID: i32 = 19;
    pub const MAIL_ERR_ITEM_HAS_EXPIRED: i32 = 21;
}
