// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `Player`-owned mail records and attached item storage
//! (`Mails/Mail.h`, `Player::m_mail` and `Player::mMitems`).

use wow_constants::mail::{mail_check_mask, mail_state, mail_stationery};

use crate::{Item, Player};

/// C++ `MailItemInfo` (`Mail.h:167-171`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerMailItemRecord {
    pub item_guid: u64,
    pub item_entry: u32,
}

/// Canonical C++ `Mail` entry owned by `Player` (`Mail.h:174-215`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerMailRecord {
    pub mail_id: u64,
    /// C++ `Mail::messageType`; non-normal mail uses the raw sender as the
    /// alternate sender identifier rather than a Player GUID.
    pub message_type: u8,
    pub sender: u64,
    pub receiver: u64,
    pub template_id: Option<u32>,
    pub deliver_time: u64,
    pub expire_time: u64,
    pub checked_flags: u32,
    pub stationery_id: i32,
    pub subject: String,
    pub body: String,
    pub money: u64,
    pub cod: u64,
    pub items: Vec<PlayerMailItemRecord>,
    pub state: u8,
}

impl Default for PlayerMailRecord {
    fn default() -> Self {
        Self {
            mail_id: 0,
            message_type: 0,
            sender: 0,
            receiver: 0,
            template_id: None,
            deliver_time: 0,
            expire_time: 0,
            checked_flags: mail_check_mask::MAIL_CHECK_MASK_NONE,
            stationery_id: mail_stationery::MAIL_STATIONERY_DEFAULT,
            subject: String::new(),
            body: String::new(),
            money: 0,
            cod: 0,
            items: Vec::new(),
            state: mail_state::MAIL_STATE_UNCHANGED,
        }
    }
}

impl PlayerMailRecord {
    pub fn has_items(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn is_deleted(&self) -> bool {
        self.state == mail_state::MAIL_STATE_DELETED
    }

    pub fn is_read(&self) -> bool {
        (self.checked_flags & mail_check_mask::MAIL_CHECK_MASK_READ) != 0
    }

    pub fn remove_item_guid(&mut self, item_guid: u64) -> bool {
        if let Some(pos) = self.items.iter().position(|it| it.item_guid == item_guid) {
            self.items.remove(pos);
            true
        } else {
            false
        }
    }
}

impl Player {
    pub fn mails_like_cpp(&self) -> &[PlayerMailRecord] {
        &self.gameplay_state().mails
    }

    pub fn mail_by_id_like_cpp(&self, mail_id: u64) -> Option<&PlayerMailRecord> {
        self.gameplay_state()
            .mails
            .iter()
            .find(|m| m.mail_id == mail_id)
    }

    pub fn mail_by_id_mut_like_cpp(&mut self, mail_id: u64) -> Option<&mut PlayerMailRecord> {
        self.gameplay_state_mut()
            .mails
            .iter_mut()
            .find(|m| m.mail_id == mail_id)
    }

    /// C++ `Player::AddMail` (`Mail.cpp:278`): inserts newest mail at the front.
    pub fn add_mail_like_cpp(&mut self, mail: PlayerMailRecord) {
        self.gameplay_state_mut().mails.insert(0, mail);
    }

    /// C++ `Player::RemoveMail` (`MailHandler.cpp:395`).
    pub fn remove_mail_like_cpp(&mut self, mail_id: u64) -> Option<PlayerMailRecord> {
        let mails = &mut self.gameplay_state_mut().mails;
        let pos = mails.iter().position(|m| m.mail_id == mail_id)?;
        Some(mails.remove(pos))
    }

    /// C++ `Player::GetMItem` (`MailPackets.cpp:114`, `MailHandler.cpp:453`).
    pub fn mail_item_like_cpp(&self, item_guid: u64) -> Option<&Item> {
        self.gameplay_state().mail_items.get(&item_guid)
    }

    /// C++ `Player::AddMItem` (`Mail.cpp:283`).
    pub fn add_mail_item_like_cpp(&mut self, item_guid: u64, item: Item) {
        self.gameplay_state_mut().mail_items.insert(item_guid, item);
    }

    /// C++ `Player::RemoveMItem` (`MailHandler.cpp:410, 505`).
    pub fn remove_mail_item_like_cpp(&mut self, item_guid: u64) -> Option<Item> {
        self.gameplay_state_mut().mail_items.remove(&item_guid)
    }

    /// Count of delivered, non-deleted, unread mails (`Player::UpdateNextMailTimeAndUnreads`).
    pub fn unread_mail_count_like_cpp(&self, now_unix: u64) -> usize {
        self.gameplay_state()
            .mails
            .iter()
            .filter(|m| !m.is_deleted() && !m.is_read() && m.deliver_time <= now_unix)
            .count()
    }
}
