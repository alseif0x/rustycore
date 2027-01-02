// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.30 canonical WotLK 3.4.3 Guild Bank vault storage, daily
//! withdrawal limits, bank event logs, and Guild/Officer chat permissions
//! (`Guild.h`, `Guild.cpp:48-55, 1630-1648, 2073, 3207-3245, 3591-3602`, L27 / #48).

use std::collections::{BTreeMap, VecDeque};

use wow_core::ObjectGuid;

use super::{
    GUILD_BANK_MAX_TABS, GUILD_RANK_GUILD_MASTER, GUILD_WITHDRAW_MONEY_UNLIMITED,
    GUILD_WITHDRAW_SLOT_UNLIMITED, Guild, GuildCommandError, GuildCommandType, GuildOpError,
    GuildRegistry, bank_rights, rank_rights,
};

/// C++ `GUILD_BANK_MAX_SLOTS` (`Guild.h:54`).
pub const GUILD_BANK_MAX_SLOTS_LIKE_CPP: u8 = 98;
/// C++ `GUILD_BANK_MONEY_LOGS_TAB` (`Guild.h:55`).
pub const GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP: u8 = 100;
/// C++ `GUILD_BANK_MONEY_LIMIT` (`Guild.h:67`: 10,000,000 gold in copper).
pub const GUILD_BANK_MONEY_LIMIT_LIKE_CPP: u64 = 100_000_000_000;
/// C++ `GUILD_BANK_MAX_LOGS` (`Guild.cpp`).
pub const GUILD_BANK_MAX_LOGS_LIKE_CPP: usize = 25;
/// C++ `GOLD` copper multiplier (`10_000`).
pub const GUILD_BANK_GOLD_COPPER_LIKE_CPP: u64 = 10_000;
/// C++ `GetGuildBankTabPrice` (`Guild.cpp:51`) in gold units for tabs `0..8`.
pub const GUILD_BANK_TAB_PRICES_GOLD_LIKE_CPP: [u64; GUILD_BANK_MAX_TABS] =
    [100, 250, 500, 1000, 2500, 5000, 0, 0];

/// Returns the copper price to unlock guild bank `tab_id` (`Guild.cpp:48-55, 1635`).
#[must_use]
pub const fn guild_bank_tab_price_copper_like_cpp(tab_id: u8) -> Option<u64> {
    let idx = tab_id as usize;
    if idx >= GUILD_BANK_MAX_TABS {
        return None;
    }
    Some(GUILD_BANK_TAB_PRICES_GOLD_LIKE_CPP[idx] * GUILD_BANK_GOLD_COPPER_LIKE_CPP)
}

/// C++ `GuildBankEventLogTypes` (`Guild.h:176-188`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum GuildBankEventLogTypeLikeCpp {
    DepositItem = 1,
    WithdrawItem = 2,
    MoveItem = 3,
    DepositMoney = 4,
    WithdrawMoney = 5,
    RepairMoney = 6,
    MoveItem2 = 7,
    BuySlot = 9,
    CashFlowDeposit = 10,
}

/// One circular guild bank log entry (`guild_bank_eventlog`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildBankLogEntryLikeCpp {
    pub log_guid: u32,
    pub tab_id: u8,
    pub event_type: GuildBankEventLogTypeLikeCpp,
    pub player_guid: ObjectGuid,
    pub item_or_money: u64,
    pub item_stack_count: u16,
    pub dest_tab_id: u8,
    pub timestamp: u64,
}

/// Stored item entry inside one guild bank tab slot (`0..98`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildBankSlotItemLikeCpp {
    pub item_guid: ObjectGuid,
    pub item_entry: u32,
    pub count: u32,
    pub max_stack: u32,
}

/// Extended per-slot item metadata preserved in the guild vault (enchantments,
/// charges, flags, random properties, and socketed gems).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuildBankItemMetadataLikeCpp {
    pub enchantment_id: i32,
    pub on_use_enchantment_id: i32,
    pub charges: i32,
    pub dynamic_flags: i32,
    pub random_properties_id: i32,
    pub random_properties_seed: i32,
    pub gems: Vec<(u8, u32)>,
}

/// One guild bank tab (`Guild::BankTab`, `Guild.h`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuildBankTabLikeCpp {
    pub tab_id: u8,
    pub name: String,
    pub icon: String,
    pub text: String,
    pub slots: BTreeMap<u8, GuildBankSlotItemLikeCpp>,
    pub slot_metadata: BTreeMap<u8, GuildBankItemMetadataLikeCpp>,
    pub item_log: VecDeque<GuildBankLogEntryLikeCpp>,
}

impl Guild {
    /// C++ `Guild::_GetMemberRemainingSlots` (`Guild.cpp:3207-3221`).
    #[must_use]
    pub fn member_remaining_tab_slots_like_cpp(&self, guid: &ObjectGuid, tab_id: u8) -> i32 {
        let Some(member) = self.members.get(guid) else {
            return 0;
        };
        if member.rank_id == GUILD_RANK_GUILD_MASTER || self.is_leader(guid) {
            return GUILD_WITHDRAW_SLOT_UNLIMITED as i32;
        }
        let idx = usize::from(tab_id);
        if idx >= GUILD_BANK_MAX_TABS {
            return 0;
        }
        let Some(rank) = self.rank_by_id(member.rank_id) else {
            return 0;
        };
        let tab_right = rank.tab_rights[idx];
        if (tab_right.flags & bank_rights::VIEW_TAB) == 0 {
            return 0;
        }
        if tab_right.withdraw_item_limit == GUILD_WITHDRAW_SLOT_UNLIMITED {
            return GUILD_WITHDRAW_SLOT_UNLIMITED as i32;
        }
        let remaining = i64::from(tab_right.withdraw_item_limit)
            - i64::from(member.bank_withdraw_tab_slots[idx]);
        if remaining > 0 {
            remaining.min(i64::from(i32::MAX)) as i32
        } else {
            0
        }
    }

    /// C++ `Guild::_GetMemberRemainingMoney` (`Guild.cpp:3223-3236`).
    #[must_use]
    pub fn member_remaining_money_like_cpp(&self, guid: &ObjectGuid) -> i64 {
        let Some(member) = self.members.get(guid) else {
            return 0;
        };
        if member.rank_id == GUILD_RANK_GUILD_MASTER || self.is_leader(guid) {
            return i64::MAX;
        }
        let Some(rank) = self.rank_by_id(member.rank_id) else {
            return 0;
        };
        if (rank.rights & (rank_rights::WITHDRAW_REPAIR | rank_rights::WITHDRAW_GOLD)) == 0 {
            return 0;
        }
        if rank.bank_money_per_day == GUILD_WITHDRAW_MONEY_UNLIMITED {
            return i64::MAX;
        }
        // C++ stores `BankMoneyPerDay` in gold units (`Guild.cpp:1391`) or copper depending
        // on rank setter; treat non-zero `bank_money_per_day` in copper matching `GuildRankInfo`.
        let limit = u64::from(rank.bank_money_per_day);
        if limit > member.bank_withdraw_money {
            (limit - member.bank_withdraw_money).min(i64::MAX as u64) as i64
        } else {
            0
        }
    }

    /// C++ `Guild::_MemberHasTabRights` (`Guild.cpp:3244`).
    #[must_use]
    pub fn member_has_tab_rights_like_cpp(
        &self,
        guid: &ObjectGuid,
        tab_id: u8,
        rights: i8,
    ) -> bool {
        if self.is_leader(guid) {
            return true;
        }
        let Some(member) = self.members.get(guid) else {
            return false;
        };
        if member.rank_id == GUILD_RANK_GUILD_MASTER {
            return true;
        }
        let idx = usize::from(tab_id);
        if idx >= GUILD_BANK_MAX_TABS {
            return false;
        }
        self.rank_by_id(member.rank_id)
            .is_some_and(|rank| (rank.tab_rights[idx].flags & rights) == rights)
    }

    /// C++ `Guild::ResetTimes` (`Guild.cpp:3591-3602`): resets every member's
    /// daily gold and per-tab item withdrawal counters.
    pub fn reset_daily_withdrawals_like_cpp(&mut self) {
        for member in self.members.values_mut() {
            member.bank_withdraw_money = 0;
            member.bank_withdraw_tab_slots = [0; GUILD_BANK_MAX_TABS];
        }
    }

    pub(super) fn ensure_tabs_initialized(&mut self) {
        while self.bank_tabs.len() < usize::from(self.bank_tabs_count) {
            let tab_id = self.bank_tabs.len() as u8;
            self.bank_tabs.push(GuildBankTabLikeCpp {
                tab_id,
                ..GuildBankTabLikeCpp::default()
            });
        }
    }

    pub(super) fn push_bank_log_like_cpp(
        &mut self,
        tab_id: u8,
        event_type: GuildBankEventLogTypeLikeCpp,
        player_guid: ObjectGuid,
        item_or_money: u64,
        item_stack_count: u16,
        dest_tab_id: u8,
        timestamp: u64,
    ) {
        let log_guid = self.next_bank_log_guid;
        self.next_bank_log_guid = self.next_bank_log_guid.wrapping_add(1).max(1);
        let entry = GuildBankLogEntryLikeCpp {
            log_guid,
            tab_id,
            event_type,
            player_guid,
            item_or_money,
            item_stack_count,
            dest_tab_id,
            timestamp,
        };
        if tab_id == GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP {
            if self.bank_money_log.len() >= GUILD_BANK_MAX_LOGS_LIKE_CPP {
                self.bank_money_log.pop_front();
            }
            self.bank_money_log.push_back(entry);
        } else if let Some(tab) = self.bank_tabs.get_mut(usize::from(tab_id)) {
            if tab.item_log.len() >= GUILD_BANK_MAX_LOGS_LIKE_CPP {
                tab.item_log.pop_front();
            }
            tab.item_log.push_back(entry);
        }
    }

    /// Hydrate loaded bank tabs, vaulted items, and bank event logs from startup MariaDB snapshot.
    pub fn hydrate_bank_state_like_cpp(
        &mut self,
        tabs: Vec<GuildBankTabLikeCpp>,
        money_log: VecDeque<GuildBankLogEntryLikeCpp>,
    ) {
        let mut max_log_guid = money_log.iter().map(|e| e.log_guid).max().unwrap_or(0);
        for tab in &tabs {
            if let Some(m) = tab.item_log.iter().map(|e| e.log_guid).max() {
                max_log_guid = max_log_guid.max(m);
            }
        }
        self.bank_tabs_count = tabs.len().min(GUILD_BANK_MAX_TABS) as u8;
        self.bank_tabs = tabs;
        self.bank_money_log = money_log;
        self.next_bank_log_guid = max_log_guid.saturating_add(1).max(1);
    }
}

impl GuildRegistry {
    /// Resolve online/offline guild members allowed to receive Guild or Officer chat
    /// (`ChatHandler.cpp` + `Guild::BroadcastToGuild`). Returns `None` if sender
    /// is not in a guild or lacks `GCHAT_SPEAK`/`OFFCHAT_SPEAK`.
    #[must_use]
    pub fn guild_chat_recipients_like_cpp(
        &self,
        sender_guid: &ObjectGuid,
        officer_chat: bool,
    ) -> Option<Vec<ObjectGuid>> {
        let guild_id = self.guild_id_for_player(sender_guid)?;
        let guild = self.guilds.get(&guild_id)?;
        let (speak_right, listen_right) = if officer_chat {
            (rank_rights::OFFCHAT_SPEAK, rank_rights::OFFCHAT_LISTEN)
        } else {
            (rank_rights::GCHAT_SPEAK, rank_rights::GCHAT_LISTEN)
        };
        if !guild.has_rank_right(sender_guid, speak_right) {
            return None;
        }
        let recipients = guild
            .members
            .keys()
            .copied()
            .filter(|guid| guild.has_rank_right(guid, listen_right))
            .collect();
        Some(recipients)
    }

    /// Buy the next sequential guild bank tab (`Guild::HandleBuyBankTab`, `Guild.cpp:1625-1648`).
    /// Returns the copper price deducted on success.
    pub fn buy_bank_tab_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        tab_id: u8,
        now_unix: u64,
    ) -> Result<u64, GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        guild.ensure_tabs_initialized();
        if tab_id != guild.bank_tabs_count || usize::from(tab_id) >= GUILD_BANK_MAX_TABS {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let price_copper = guild_bank_tab_price_copper_like_cpp(tab_id).unwrap_or(0);
        guild.bank_tabs.push(GuildBankTabLikeCpp {
            tab_id,
            ..GuildBankTabLikeCpp::default()
        });
        guild.bank_tabs_count = guild.bank_tabs_count.saturating_add(1);
        guild.push_bank_log_like_cpp(
            GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
            GuildBankEventLogTypeLikeCpp::BuySlot,
            actor_guid,
            price_copper,
            0,
            tab_id,
            now_unix,
        );
        Ok(price_copper)
    }

    /// Update guild bank tab name & icon (`Guild::HandleSetBankTabInfo`).
    pub fn update_bank_tab_info_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        tab_id: u8,
        name: String,
        icon: String,
    ) -> Result<(), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        guild.ensure_tabs_initialized();
        let Some(tab) = guild.bank_tabs.get_mut(usize::from(tab_id)) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        };
        tab.name = name;
        tab.icon = icon;
        Ok(())
    }

    /// Update guild bank tab text (`Guild::SetBankTabText`).
    pub fn set_bank_tab_text_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        tab_id: u8,
        text: String,
    ) -> Result<(), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.member_has_tab_rights_like_cpp(&actor_guid, tab_id, bank_rights::UPDATE_TEXT) {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        guild.ensure_tabs_initialized();
        let Some(tab) = guild.bank_tabs.get_mut(usize::from(tab_id)) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        };
        tab.text = text;
        Ok(())
    }

    /// Deposit copper into guild bank (`Guild::HandleMemberDepositMoney`).
    pub fn deposit_bank_money_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        amount: u64,
        now_unix: u64,
    ) -> Result<u64, GuildOpError> {
        if amount == 0 {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::NotEnoughMoney,
                "",
            ));
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        let Some(next) = guild.bank_money.checked_add(amount) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::TooMuchMoney,
                "",
            ));
        };
        if next > GUILD_BANK_MONEY_LIMIT_LIKE_CPP {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::TooMuchMoney,
                "",
            ));
        }
        guild.bank_money = next;
        guild.push_bank_log_like_cpp(
            GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
            GuildBankEventLogTypeLikeCpp::DepositMoney,
            actor_guid,
            amount,
            0,
            0,
            now_unix,
        );
        Ok(next)
    }

    /// Withdraw copper from guild bank enforcing C++ daily money limit (`Guild.cpp:2073, 3223-3236`).
    pub fn withdraw_bank_money_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        amount: u64,
        is_repair: bool,
        now_unix: u64,
    ) -> Result<u64, GuildOpError> {
        if amount == 0 {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::NotEnoughMoney,
                "",
            ));
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if guild.bank_money < amount {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::NotEnoughMoney,
                "",
            ));
        }
        let remaining = guild.member_remaining_money_like_cpp(&actor_guid);
        if remaining < (amount.min(i64::MAX as u64) as i64) {
            return Err(GuildOpError::new(
                GuildCommandType::ViewTab,
                GuildCommandError::WithdrawLimit,
                "",
            ));
        }
        guild.bank_money -= amount;
        if let Some(member) = guild.members.get_mut(&actor_guid) {
            member.bank_withdraw_money = member.bank_withdraw_money.saturating_add(amount);
        }
        let log_type = if is_repair {
            GuildBankEventLogTypeLikeCpp::RepairMoney
        } else {
            GuildBankEventLogTypeLikeCpp::WithdrawMoney
        };
        let balance = guild.bank_money;
        guild.push_bank_log_like_cpp(
            GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
            log_type,
            actor_guid,
            amount,
            0,
            0,
            now_unix,
        );
        Ok(balance)
    }

    /// Deposit an item into `(tab_id, slot)` enforcing `bank_rights::DEPOSIT_ITEM`.
    pub fn deposit_bank_item_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        tab_id: u8,
        slot: u8,
        item: GuildBankSlotItemLikeCpp,
        now_unix: u64,
    ) -> Result<(), GuildOpError> {
        if slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.member_has_tab_rights_like_cpp(&actor_guid, tab_id, bank_rights::DEPOSIT_ITEM) {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        guild.ensure_tabs_initialized();
        self.advance_fallback_item_guid_like_cpp(item.item_guid);
        let entry_id = item.item_entry;
        let stack_count = item.count.min(u32::from(u16::MAX)) as u16;
        let Some(tab) = guild.bank_tabs.get_mut(usize::from(tab_id)) else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        };
        if let Some(existing) = tab.slots.get_mut(&slot) {
            if existing.item_entry != item.item_entry
                || existing.count.saturating_add(item.count) > existing.max_stack.max(1)
            {
                return Err(GuildOpError::new(
                    GuildCommandType::MoveItem,
                    GuildCommandError::PermissionsOrLeaderLeave,
                    "",
                ));
            }
            existing.count += item.count;
        } else {
            tab.slots.insert(slot, item);
        }
        guild.push_bank_log_like_cpp(
            tab_id,
            GuildBankEventLogTypeLikeCpp::DepositItem,
            actor_guid,
            u64::from(entry_id),
            stack_count,
            tab_id,
            now_unix,
        );
        Ok(())
    }

    /// Withdraw up to `count` items from `(tab_id, slot)` enforcing C++ daily tab slot cap.
    pub fn withdraw_bank_item_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        tab_id: u8,
        slot: u8,
        count: u32,
        now_unix: u64,
    ) -> Result<GuildBankSlotItemLikeCpp, GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        let remaining = guild.member_remaining_tab_slots_like_cpp(&actor_guid, tab_id);
        if remaining == 0 {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::WithdrawLimit,
                "",
            ));
        }
        guild.ensure_tabs_initialized();
        let extracted = {
            let Some(tab) = guild.bank_tabs.get_mut(usize::from(tab_id)) else {
                return Err(GuildOpError::new(
                    GuildCommandType::MoveItem,
                    GuildCommandError::PermissionsOrLeaderLeave,
                    "",
                ));
            };
            let Some(existing) = tab.slots.get_mut(&slot) else {
                return Err(GuildOpError::new(
                    GuildCommandType::MoveItem,
                    GuildCommandError::PermissionsOrLeaderLeave,
                    "",
                ));
            };
            let take_count = if count == 0 || count >= existing.count {
                existing.count
            } else {
                count
            };
            if take_count >= existing.count {
                tab.slots.remove(&slot).expect("slot verified")
            } else {
                existing.count -= take_count;
                GuildBankSlotItemLikeCpp {
                    item_guid: existing.item_guid,
                    item_entry: existing.item_entry,
                    count: take_count,
                    max_stack: existing.max_stack,
                }
            }
        };
        if let Some(member) = guild.members.get_mut(&actor_guid)
            && usize::from(tab_id) < GUILD_BANK_MAX_TABS
        {
            member.bank_withdraw_tab_slots[usize::from(tab_id)] =
                member.bank_withdraw_tab_slots[usize::from(tab_id)].saturating_add(1);
        }
        guild.push_bank_log_like_cpp(
            tab_id,
            GuildBankEventLogTypeLikeCpp::WithdrawItem,
            actor_guid,
            u64::from(extracted.item_entry),
            extracted.count.min(u32::from(u16::MAX)) as u16,
            tab_id,
            now_unix,
        );
        Ok(extracted)
    }

    /// Move or swap items between two guild bank slots (`Guild::SwapItemsWithInventory` / bank-to-bank).
    pub fn swap_bank_items_like_cpp(
        &self,
        actor_guid: ObjectGuid,
        src_tab: u8,
        src_slot: u8,
        dst_tab: u8,
        dst_slot: u8,
        now_unix: u64,
    ) -> Result<(), GuildOpError> {
        if src_slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP || dst_slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if src_tab == dst_tab && src_slot == dst_slot {
            return Ok(());
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.member_has_tab_rights_like_cpp(&actor_guid, src_tab, bank_rights::DEPOSIT_ITEM)
            || !guild.member_has_tab_rights_like_cpp(
                &actor_guid,
                dst_tab,
                bank_rights::DEPOSIT_ITEM,
            )
        {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        guild.ensure_tabs_initialized();
        if usize::from(src_tab) >= guild.bank_tabs.len()
            || usize::from(dst_tab) >= guild.bank_tabs.len()
        {
            return Err(GuildOpError::new(
                GuildCommandType::MoveItem,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let src_item = guild.bank_tabs[usize::from(src_tab)]
            .slots
            .remove(&src_slot);
        let dst_item = guild.bank_tabs[usize::from(dst_tab)]
            .slots
            .remove(&dst_slot);
        let moved_entry = src_item.as_ref().map_or(0, |i| i.item_entry);
        let moved_count = src_item
            .as_ref()
            .map_or(0, |i| i.count.min(u32::from(u16::MAX)) as u16);
        if let Some(item) = src_item {
            guild.bank_tabs[usize::from(dst_tab)]
                .slots
                .insert(dst_slot, item);
        }
        if let Some(item) = dst_item {
            guild.bank_tabs[usize::from(src_tab)]
                .slots
                .insert(src_slot, item);
        }
        let log_type = if src_tab == dst_tab {
            GuildBankEventLogTypeLikeCpp::MoveItem
        } else {
            GuildBankEventLogTypeLikeCpp::MoveItem2
        };
        guild.push_bank_log_like_cpp(
            src_tab,
            log_type,
            actor_guid,
            u64::from(moved_entry),
            moved_count,
            dst_tab,
            now_unix,
        );
        Ok(())
    }

    /// Daily reset of every guild's member withdrawal limits (`GuildMgr::ResetTimes`).
    pub fn reset_all_daily_withdrawals_like_cpp(&self) {
        for mut entry in self.guilds.iter_mut() {
            entry.value_mut().reset_daily_withdrawals_like_cpp();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guild::{GuildBankTabRight, GuildMemberSeed};

    fn make_seed(low: i64, name: &str) -> GuildMemberSeed {
        GuildMemberSeed {
            guid: ObjectGuid::create_player(1, low),
            account_id: low as u32,
            name: name.to_owned(),
            level: 80,
            class_id: 1,
            race_id: 1,
            gender: 0,
            area_id: 12,
            online: true,
            now_unix: 1000,
        }
    }

    #[test]
    fn guild_bank_tabs_money_item_daily_limits_and_chat_rights_match_cpp_343() {
        let reg = GuildRegistry::new();
        let gm = make_seed(1, "GM");
        let member = make_seed(2, "Member");
        let guild = reg.create_guild("Bankers", gm.clone(), 1000).unwrap();

        // Add member (starts at lowest rank = 4).
        reg.invite_member(gm.guid, member.guid, &member.name, true, 1000)
            .unwrap();
        reg.accept_invite(member.clone()).unwrap();

        // Configure rank 4 with 50_000 copper/day gold limit and 1 slot/day on tab 0.
        let mut tabs = [GuildBankTabRight::default(); GUILD_BANK_MAX_TABS];
        tabs[0] = GuildBankTabRight {
            flags: bank_rights::DEPOSIT_ITEM,
            withdraw_item_limit: 1,
        };
        reg.set_rank_permissions(
            gm.guid,
            4,
            "Initiate",
            rank_rights::GCHAT_LISTEN | rank_rights::GCHAT_SPEAK | rank_rights::WITHDRAW_GOLD,
            50_000,
            tabs,
        )
        .unwrap();

        // Buy tab 0 (100g = 1_000_000 copper) & tab 1 (250g = 2_500_000 copper).
        assert_eq!(
            reg.buy_bank_tab_like_cpp(gm.guid, 0, 1010).unwrap(),
            1_000_000
        );
        assert_eq!(
            reg.buy_bank_tab_like_cpp(gm.guid, 1, 1011).unwrap(),
            2_500_000
        );

        // Deposit 200_000 copper, member withdraws 50_000 (hits daily cap), 2nd withdraw fails.
        assert_eq!(
            reg.deposit_bank_money_like_cpp(gm.guid, 200_000, 1020)
                .unwrap(),
            200_000
        );
        assert_eq!(
            reg.withdraw_bank_money_like_cpp(member.guid, 50_000, false, 1021)
                .unwrap(),
            150_000
        );
        let err = reg
            .withdraw_bank_money_like_cpp(member.guid, 1, false, 1022)
            .unwrap_err();
        assert_eq!(err.error, GuildCommandError::WithdrawLimit);

        // Deposit 2 items into tab 0, member withdraws 1 (hits 1-slot/day cap), 2nd fails.
        reg.deposit_bank_item_like_cpp(
            gm.guid,
            0,
            0,
            GuildBankSlotItemLikeCpp {
                item_guid: ObjectGuid::create_item(1, 501),
                item_entry: 4306,
                count: 20,
                max_stack: 20,
            },
            1030,
        )
        .unwrap();
        reg.deposit_bank_item_like_cpp(
            gm.guid,
            0,
            1,
            GuildBankSlotItemLikeCpp {
                item_guid: ObjectGuid::create_item(1, 502),
                item_entry: 4306,
                count: 10,
                max_stack: 20,
            },
            1031,
        )
        .unwrap();
        let taken = reg
            .withdraw_bank_item_like_cpp(member.guid, 0, 0, 5, 1032)
            .unwrap();
        assert_eq!(taken.count, 5);
        assert_eq!(
            reg.withdraw_bank_item_like_cpp(member.guid, 0, 1, 1, 1033)
                .unwrap_err()
                .error,
            GuildCommandError::WithdrawLimit
        );

        // Daily reset restores both money and slot withdrawal allowances.
        reg.reset_all_daily_withdrawals_like_cpp();
        assert_eq!(
            reg.withdraw_bank_money_like_cpp(member.guid, 10_000, false, 2000)
                .unwrap(),
            140_000
        );
        assert_eq!(
            reg.withdraw_bank_item_like_cpp(member.guid, 0, 1, 10, 2001)
                .unwrap()
                .count,
            10
        );

        // Guild chat recipients include both GM and Member; Officer chat only includes GM.
        let gchat = reg
            .guild_chat_recipients_like_cpp(&member.guid, false)
            .unwrap();
        assert_eq!(gchat.len(), 2);
        assert!(
            reg.guild_chat_recipients_like_cpp(&member.guid, true)
                .is_none()
        );
        let ochat = reg.guild_chat_recipients_like_cpp(&gm.guid, true).unwrap();
        assert_eq!(ochat, vec![gm.guid]);
        let _ = guild;
    }
}
