// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free persistence capability for the durable mail lifecycle (#37).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Mails/Mail.cpp` (`MailDraft::SendMailTo`, `SendReturnToSender`)
//! - `Handlers/MailHandler.cpp` (`HandleSendMail`, `HandleMailTakeMoney`,
//!   `HandleMailTakeItem`, `HandleMailReturnToSender`, `HandleMailDelete`,
//!   `HandleMailMarkAsRead`)

use crate::PersistenceFutureLikeCpp;

/// Lookup projection for an offline mail recipient (`MailHandler.cpp:318-331`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailRecipientLookupLikeCpp {
    pub guid_low: u64,
    pub account_id: u32,
    pub race: u8,
    pub level: u8,
    pub mail_count: u64,
}

/// Exact `CHAR_INS_MAIL` insert row (`Mail.cpp:223-238`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailInsertRowLikeCpp {
    pub mail_id: u64,
    pub message_type: u8,
    pub stationery: i8,
    pub mail_template_id: u16,
    pub sender: u64,
    pub receiver: u64,
    pub subject: String,
    pub body: String,
    pub has_items: bool,
    pub expire_time: i64,
    pub deliver_time: i64,
    pub money: u64,
    pub cod: u64,
    pub checked: u8,
}

/// Newly minted item created inside `MailDraft::prepareItems` (`Mail.cpp:125-128`)
/// that must be inserted into `item_instance` before `mail_items` links it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailCreatedItemInstanceLikeCpp {
    pub item_guid: u64,
    pub item_entry: u32,
    pub owner_guid: u64,
    pub count: u32,
    pub durability: u32,
    pub flags: u32,
    pub random_properties_id: i32,
    pub random_properties_seed: i32,
    pub context: u8,
}

/// Attached item row in `mail_items` plus optional inventory transfer or newly
/// created `item_instance` insertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSendItemTransferLikeCpp {
    pub item_guid: u64,
    pub from_owner_guid: u64,
    pub to_owner_guid: u64,
    pub delete_from_sender_inventory: bool,
    pub create_instance: Option<MailCreatedItemInstanceLikeCpp>,
}

/// Atomic send-mail transaction (`MailHandler.cpp:251-309`, `Mail.cpp:192-248`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSendPersistenceRequestLikeCpp {
    pub mail: MailInsertRowLikeCpp,
    pub items: Vec<MailSendItemTransferLikeCpp>,
    /// Optional sender post-postage/send-money balance (`CHAR_UPD_CHAR_MONEY`).
    pub sender_money_after: Option<(u64, u64)>,
}

/// Atomic take-money transaction (`MailHandler.cpp:549-552`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTakeMoneyPersistenceRequestLikeCpp {
    pub mail_id: u64,
    pub receiver_guid: u64,
    pub receiver_money_after: u64,
    pub has_items: bool,
    pub expire_time: i64,
    pub deliver_time: i64,
    pub cod: u64,
    pub checked: u8,
}

/// Atomic take-item transaction (`MailHandler.cpp:459-513`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTakeItemPersistenceRequestLikeCpp {
    pub mail_id: u64,
    pub receiver_guid: u64,
    pub item_guid: u64,
    /// Destination `(bag_guid, slot, count_after)` when the mail item (or its
    /// unmerged remainder) is stored into an empty inventory slot; `None` when
    /// the mail attachment merged completely into existing inventory stacks and
    /// its own `item_instance` row must be deleted instead of placed in a slot.
    pub store_destination: Option<(u64, u8, u32)>,
    /// Existing inventory stack updates `(target_item_guid, new_count)` from
    /// partial or full stack merges.
    pub merge_updates: Vec<(u64, u32)>,
    pub has_items_after: bool,
    pub expire_time: i64,
    pub deliver_time: i64,
    pub money_after: u64,
    pub checked: u8,
    /// Optional COD payment mail sent back to the original sender + receiver balance after COD debit.
    pub cod_payment_mail: Option<MailInsertRowLikeCpp>,
    pub receiver_money_after: Option<u64>,
}

/// Atomic return-to-sender transaction (`MailHandler.cpp:385-416`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailReturnPersistenceRequestLikeCpp {
    pub original_mail_id: u64,
    pub return_mail: Option<MailInsertRowLikeCpp>,
    pub item_guids: Vec<u64>,
}

/// Update or delete mail state (`MailHandler.cpp:348, 367, 626`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailStateUpdatePersistenceRequestLikeCpp {
    Update {
        mail_id: u64,
        has_items: bool,
        expire_time: i64,
        deliver_time: i64,
        money: u64,
        cod: u64,
        checked: u8,
    },
    Delete {
        mail_id: u64,
    },
}

/// Summary returned by `ObjectMgr::ReturnOrDeleteOldMails` (#37).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailExpirySweepSummaryLikeCpp {
    pub returned_count: u32,
    pub deleted_count: u32,
    pub skipped_online_count: u32,
}

/// Classified transactional commit result for mail mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailPersistenceOutcomeLikeCpp {
    Committed,
    DefinitelyRolledBack { reason: String },
    CommitOutcomeUnknown { reason: String },
}

/// SQLx-free durable mail persistence capability.
pub trait PlayerMailPersistencePortLikeCpp: Send + Sync {
    fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>>;

    fn lookup_recipient_by_name_like_cpp(
        &self,
        normalized_name: String,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<MailRecipientLookupLikeCpp>, String>>;

    fn persist_send_mail_like_cpp(
        &self,
        request: MailSendPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp>;

    fn persist_take_money_like_cpp(
        &self,
        request: MailTakeMoneyPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp>;

    fn persist_take_item_like_cpp(
        &self,
        request: MailTakeItemPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp>;

    fn persist_return_mail_like_cpp(
        &self,
        request: MailReturnPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp>;

    fn persist_update_mail_state_like_cpp(
        &self,
        request: MailStateUpdatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp>;

    /// Mirrors C++ `ObjectMgr::ReturnOrDeleteOldMails(bool serverUp)` (`ObjectMgr.cpp:6347-6468`).
    fn return_or_delete_old_mails_like_cpp(
        &self,
        now_unix_secs: i64,
        online_receiver_guids: Vec<u64>,
        server_up: bool,
    ) -> PersistenceFutureLikeCpp<'_, Result<MailExpirySweepSummaryLikeCpp, String>>;
}
