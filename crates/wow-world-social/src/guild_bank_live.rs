// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.209 live Guild Bank Vault protocol, tab administration,
//! COMMIT-fenced gold transfers, and vault event log publication
//! (`Guild.cpp:1612-1648, 2016-2100, 2198-2252, 2944-2955, 3496-3570`).
//!
//! Item transfers (inventory <-> vault and vault <-> vault) live in sibling
//! `guild_bank_live_transfers.rs` to stay well under the file-size ceiling.
//! All `GuildRegistry` (`DashMap`) and `MapManager` locks are leaf-scoped and
//! dropped strictly before any `.await` or packet delivery.

#[path = "guild_bank_live_helpers.rs"]
pub(crate) mod helpers;

use std::sync::atomic::Ordering;

use wow_core::ObjectGuid;
use wow_entities::MAX_MONEY_AMOUNT;
use wow_packet::ServerPacket;
use wow_packet::packets::guild::{
    GUILD_BANK_MAX_TABS_WIRE, GuildBankItemInfoWire, GuildBankLogEntryWire,
    GuildBankLogQueryResults, GuildBankQueryResults, GuildBankTabInfoWire,
    GuildBankTextQueryResult, GuildEventTabModified, GuildEventTabTextChanged, ItemGemDataWire,
};
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::misc::{
    GuildBankRemainingWithdrawMoney, GuildCommandResult, GuildEventBankMoneyChanged,
};
use wow_packet::packets::update::UpdateObject;
use wow_persistence::GuildBankEventLogPersistRowLikeCpp;
use wow_social::guild::{
    GUILD_BANK_MAX_TABS, GUILD_BANK_MONEY_LIMIT_LIKE_CPP, GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
    GuildBankEventLogTypeLikeCpp, bank_rights, rank_rights,
};
use wow_world_core::loot_persistence::DurableLootMoneySaveFenceLikeCpp;
use wow_world_core::session::connection_identity::unix_now;

use crate::guild_bank_handlers::GuildBankHandlerCxLikeCpp;
use crate::guild_bank_ops::{
    apply_and_broadcast_unlocked_guild_vault_tab_like_cpp, commit_unlock_guild_vault_tab_like_cpp,
    prepare_unlock_guild_vault_tab_like_cpp,
};

pub(crate) use self::helpers::guild_bank_vault_lock_like_cpp;

struct GuildBankPlayerMoneyFenceLikeCpp {
    _save_fence: DurableLootMoneySaveFenceLikeCpp,
    _mutation_lock: tokio::sync::OwnedMutexGuard<()>,
}

fn is_money_bank_event_like_cpp(ev: GuildBankEventLogTypeLikeCpp) -> bool {
    matches!(
        ev,
        GuildBankEventLogTypeLikeCpp::DepositMoney
            | GuildBankEventLogTypeLikeCpp::WithdrawMoney
            | GuildBankEventLogTypeLikeCpp::RepairMoney
            | GuildBankEventLogTypeLikeCpp::BuySlot
            | GuildBankEventLogTypeLikeCpp::CashFlowDeposit
    )
}

fn is_item_bank_event_like_cpp(ev: GuildBankEventLogTypeLikeCpp) -> bool {
    matches!(
        ev,
        GuildBankEventLogTypeLikeCpp::DepositItem
            | GuildBankEventLogTypeLikeCpp::WithdrawItem
            | GuildBankEventLogTypeLikeCpp::MoveItem
            | GuildBankEventLogTypeLikeCpp::MoveItem2
    )
}

impl GuildBankHandlerCxLikeCpp<'_> {
    /// Acquire the session's canonical exclusive player money fence (closing
    /// detached loot-money admission, waiting for and reconciling any in-flight
    /// loot-money completions, rejecting quarantined/indeterminate trackers, and
    /// acquiring the per-character money mutation mutex). Always acquired BEFORE
    /// `guild_bank_vault_lock_like_cpp` to keep lock ordering deadlock-free.
    async fn begin_guild_bank_player_money_fence_like_cpp(
        &self,
        player_guid: ObjectGuid,
    ) -> Option<Option<GuildBankPlayerMoneyFenceLikeCpp>> {
        let Some(tracker) = self
            .hub
            .shared()
            .core
            .player_registry
            .as_ref()
            .and_then(|reg| reg.player_money_persistence_tracker_like_cpp(player_guid))
        else {
            return Some(None);
        };
        let save_fence = tracker.close_admission_for_save_like_cpp();
        tracker.wait_until_idle_like_cpp().await;
        for completion in tracker.pending_completions_like_cpp() {
            if completion
                .applied
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                let _ = self
                    .hub
                    .shared()
                    .core
                    .with_owned_player_mut_like_cpp(|player| {
                        if let Some(next) = player
                            .money()
                            .checked_add(completion.durable_applied_amount)
                            .filter(|money| *money <= MAX_MONEY_AMOUNT)
                        {
                            player.set_money(next);
                        }
                    });
            }
        }
        if tracker.is_indeterminate_like_cpp() {
            return None;
        }
        let mutation_lock = tracker.lock_money_mutation_like_cpp().await;
        Some(Some(GuildBankPlayerMoneyFenceLikeCpp {
            _save_fence: save_fence,
            _mutation_lock: mutation_lock,
        }))
    }

    /// Allocate a fresh item `ObjectGuid` for guild bank stack splits from the
    /// session/registry canonical DB-seeded item GUID allocator.
    pub(crate) fn allocate_split_item_guid_like_cpp(&self, realm_id: u16) -> Option<ObjectGuid> {
        #[cfg(any(test, feature = "test-fixtures"))]
        if let Some(generator) = self
            .hub
            .shared()
            .core
            .item_guid_generator_like_cpp
            .as_deref()
        {
            return self
                .hub
                .shared()
                .core
                .allocate_item_instance_guids_with_generator_like_cpp(generator, 1)
                .and_then(|mut allocated| allocated.pop())
                .map(|(_, guid)| guid);
        }
        self.hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .map(|reg| reg.allocate_bank_item_guid_like_cpp(realm_id))
    }

    /// Publish a `ContainerData::Slots` delta for an equipped bag slot after
    /// adding or removing a nested item.
    pub(crate) fn publish_bag_slot_update_like_cpp(
        &self,
        bag_slot: u8,
        bag_guid: ObjectGuid,
        changed_slot: u8,
    ) {
        let hub = self.hub.shared();
        if hub
            .core
            .owned_inventory_access_like_cpp()
            .canonical_inventory_bag_slots_snapshot_like_cpp(bag_slot)
            .is_some()
        {
            self.inventory
                .send_bag_slot_values_update_like_cpp(hub, bag_slot, changed_slot);
        } else {
            self.inventory
                .send_bag_object_slot_values_update_like_cpp(hub, bag_guid, changed_slot);
        }
    }
    pub(crate) fn broadcast_guild_realm_packet_like_cpp<P: ServerPacket>(
        &self,
        member_guids: &[ObjectGuid],
        packet: &P,
    ) {
        let bytes = packet.to_bytes();
        if !wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
            self.hub.shared().core,
            member_guids,
            &bytes,
        ) {
            self.hub.shared().core.send_packet_realm(packet);
        }
    }

    fn set_canonical_player_money_and_publish_like_cpp(&self, new_money: u64) {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let _ = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| player.set_money(new_money));
        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        self.hub
            .shared()
            .core
            .send_packet(&UpdateObject::player_money_update(
                player_guid,
                map_id,
                new_money,
                None,
            ));
    }

    /// C++ `Guild::SendBankList` (`Guild.cpp:3496-3570`): send `SMSG_GUILD_BANK_QUERY_RESULTS`
    /// (`0x29DF`) on `CONNECTION_TYPE_REALM`.
    pub(crate) fn send_guild_bank_list_like_cpp(&self, tab_id: u8, full_update: bool) {
        let (Some(player_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.as_ref(),
        ) else {
            return;
        };
        let Some(guild) = reg.get_by_player(&player_guid) else {
            return;
        };
        if !guild.members.contains_key(&player_guid) {
            return;
        }
        let withdrawals_remaining = guild.member_remaining_tab_slots_like_cpp(&player_guid, tab_id);
        let tab_info = if full_update {
            guild
                .bank_tabs
                .iter()
                .take(usize::from(guild.bank_tabs_count))
                .enumerate()
                .map(|(i, tab)| GuildBankTabInfoWire {
                    tab_index: i as i32,
                    name: tab.name.clone(),
                    icon: tab.icon.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut item_info = Vec::new();
        if full_update
            && guild.member_has_tab_rights_like_cpp(&player_guid, tab_id, bank_rights::VIEW_TAB)
            && let Some(tab) = guild.bank_tabs.get(usize::from(tab_id))
        {
            for (&slot, item) in &tab.slots {
                let meta = tab.slot_metadata.get(&slot).cloned().unwrap_or_default();
                let socket_enchant = meta
                    .gems
                    .iter()
                    .map(|&(gem_slot, gem_id)| ItemGemDataWire {
                        slot: gem_slot,
                        item: ItemInstance {
                            item_id: gem_id as i32,
                            ..Default::default()
                        },
                    })
                    .collect();
                item_info.push(GuildBankItemInfoWire {
                    slot: i32::from(slot),
                    count: item.count.min(i32::MAX as u32) as i32,
                    enchantment_id: meta.enchantment_id,
                    charges: meta.charges,
                    on_use_enchantment_id: meta.on_use_enchantment_id,
                    flags: meta.dynamic_flags,
                    item: ItemInstance {
                        item_id: item.item_entry as i32,
                        random_properties_id: meta.random_properties_id,
                        random_properties_seed: meta.random_properties_seed,
                        ..Default::default()
                    },
                    socket_enchant,
                    locked: false,
                });
            }
        }

        let packet = GuildBankQueryResults {
            money: guild.bank_money,
            tab: i32::from(tab_id),
            withdrawals_remaining,
            tab_info,
            item_info,
            full_update,
        };
        self.hub.shared().core.send_packet_realm(&packet);
    }

    /// C++ `Guild::SendBankLog` (`Guild.cpp:2198-2219`): send `SMSG_GUILD_BANK_LOG_QUERY_RESULTS`
    /// (`0x29E0`) for item tabs `0..purchased_tabs` or money log (`tab == GUILD_BANK_MAX_TABS_WIRE = 6`
    /// in WotLK Classic `3.4.3.54261` (`0x141bc9eaf: cmp eax, 7`), `GUILD_BANK_MAX_TABS = 8`, or `100`).
    pub(crate) fn send_guild_bank_log_like_cpp(&self, tab: i32) {
        let Ok(tab_u8) = u8::try_from(tab) else {
            return;
        };
        let (Some(player_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.as_ref(),
        ) else {
            return;
        };
        let Some(guild) = reg.get_by_player(&player_guid) else {
            return;
        };
        let now = unix_now().max(0) as u64;
        let is_money_tab = usize::from(tab_u8) == GUILD_BANK_MAX_TABS_WIRE
            || usize::from(tab_u8) == GUILD_BANK_MAX_TABS
            || tab_u8 == GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP;
        let source_entries = if is_money_tab {
            &guild.bank_money_log
        } else if usize::from(tab_u8) < usize::from(guild.bank_tabs_count)
            && let Some(t) = guild.bank_tabs.get(usize::from(tab_u8))
        {
            &t.item_log
        } else {
            return;
        };

        let entries = source_entries
            .iter()
            .map(|e| {
                let has_item = is_item_bank_event_like_cpp(e.event_type);
                let item_moved = matches!(
                    e.event_type,
                    GuildBankEventLogTypeLikeCpp::MoveItem
                        | GuildBankEventLogTypeLikeCpp::MoveItem2
                );
                let has_stack = (has_item && e.item_stack_count > 1) || item_moved;
                let is_money = is_money_bank_event_like_cpp(e.event_type);
                GuildBankLogEntryWire {
                    player_guid: e.player_guid,
                    time_offset: now.saturating_sub(e.timestamp).min(u64::from(u32::MAX)) as u32,
                    entry_type: e.event_type as i8,
                    money: is_money.then_some(e.item_or_money),
                    item_id: has_item.then_some(e.item_or_money as i32),
                    count: has_stack.then_some(i32::from(e.item_stack_count)),
                    other_tab: item_moved.then_some(e.dest_tab_id as i8),
                }
            })
            .collect();

        self.hub
            .shared()
            .core
            .send_packet_realm(&GuildBankLogQueryResults {
                tab,
                entries,
                weekly_bonus_money: None,
            });
    }

    /// C++ `Guild::SendBankTabText` (`Guild.cpp:2221-2225`): send `SMSG_GUILD_BANK_TEXT_QUERY_RESULT`.
    pub(crate) fn send_guild_bank_text_like_cpp(&self, tab: i32) {
        let Ok(tab_u8) = u8::try_from(tab) else {
            return;
        };
        let (Some(player_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.as_ref(),
        ) else {
            return;
        };
        let Some(guild) = reg.get_by_player(&player_guid) else {
            return;
        };
        if let Some(bank_tab) = guild.bank_tabs.get(usize::from(tab_u8)) {
            self.hub
                .shared()
                .core
                .send_packet_realm(&GuildBankTextQueryResult {
                    tab,
                    text: bank_tab.text.clone(),
                });
        }
    }

    /// COMMIT-fenced live `CMSG_GUILD_BANK_BUY_TAB` (`Guild.cpp:1612-1648`).
    pub(crate) async fn handle_live_guild_bank_buy_tab_like_cpp(
        &mut self,
        banker: ObjectGuid,
        tab_id: u8,
    ) {
        if !banker.is_empty()
            && self
                .represented_guild_bank_gameobject_can_interact_like_cpp(banker)
                .is_none()
        {
            return;
        }
        let Some(guild_id) = self.resolved_represented_guild_id_like_cpp() else {
            return;
        };
        if guild_id == 0 {
            return;
        }

        let has_live_guild = self
            .hub
            .shared()
            .core
            .player_guid()
            .zip(self.hub.shared().core.directory.guild_registry.as_ref())
            .is_some_and(|(guid, reg)| reg.guild_id_for_player(&guid) == Some(guild_id));
        if !has_live_guild {
            let _ = self.guild_bank_buy_tab_like_cpp(banker, tab_id);
            return;
        }

        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(player_money_fence) = self
            .begin_guild_bank_player_money_fence_like_cpp(player_guid)
            .await
        else {
            return;
        };
        let vault_lock = guild_bank_vault_lock_like_cpp(guild_id);
        let vault_guard = vault_lock.lock_owned().await;

        let Some(player_money) = self
            .inventory
            .resolved_player_money_like_cpp(self.hub.shared())
        else {
            return;
        };
        let now_unix = unix_now().max(0) as u64;
        let Some(prepared) = prepare_unlock_guild_vault_tab_like_cpp(
            self.hub.shared(),
            player_guid,
            tab_id,
            player_money,
            now_unix,
        ) else {
            return;
        };

        // COMMIT fence strictly outside DashMap/MapManager locks.
        if !commit_unlock_guild_vault_tab_like_cpp(self.hub.shared(), &prepared).await {
            return;
        }

        if prepared.price_copper > 0 {
            self.set_canonical_player_money_and_publish_like_cpp(
                player_money.saturating_sub(prepared.price_copper),
            );
        }
        let unlocked = apply_and_broadcast_unlocked_guild_vault_tab_like_cpp(
            self.hub.shared(),
            player_guid,
            prepared.tab_id,
            now_unix,
        );
        drop(vault_guard);
        drop(player_money_fence);
        if unlocked {
            #[cfg(any(test, feature = "test-fixtures"))]
            if self.world_test_consumer {
                self.inventory
                    .record_represented_guild_bank_tab_action_like_cpp(
                        wow_world_inventory::RepresentedGuildBankTabActionLikeCpp {
                            banker: (!banker.is_empty()).then_some(banker),
                            guild_id,
                            tab: i32::from(tab_id),
                            action:
                                wow_world_inventory::RepresentedGuildBankTabActionKindLikeCpp::Buy,
                        },
                    );
            }
        }
    }

    /// COMMIT-fenced live `CMSG_GUILD_BANK_UPDATE_TAB` (`Guild.cpp:HandleSetBankTabInfo`).
    pub(crate) async fn handle_live_guild_bank_update_tab_like_cpp(
        &mut self,
        banker: ObjectGuid,
        tab_id: u8,
        name: String,
        icon: String,
    ) {
        if name.is_empty() || icon.is_empty() {
            return;
        }
        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return;
        };
        let has_live_guild = self
            .hub
            .shared()
            .core
            .player_guid()
            .zip(self.hub.shared().core.directory.guild_registry.as_ref())
            .is_some_and(|(guid, reg)| reg.guild_id_for_player(&guid) == Some(guild_id));
        if !has_live_guild {
            let _ = self.guild_bank_update_tab_like_cpp(banker, tab_id, name, icon);
            return;
        }

        let Some(actor_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let can_update = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_id(guild_id))
            .is_some_and(|g| {
                g.is_leader(&actor_guid) && usize::from(tab_id) < usize::from(g.bank_tabs_count)
            });
        if !can_update {
            return;
        }

        if !self
            .persist_bank_tab_info_committed_like_cpp(guild_id, tab_id, name.clone(), icon.clone())
            .await
        {
            return;
        }

        let member_guids =
            if let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() {
                if reg
                    .update_bank_tab_info_like_cpp(actor_guid, tab_id, name.clone(), icon.clone())
                    .is_err()
                {
                    return;
                }
                reg.get_by_id(guild_id)
                    .map(|g| g.members.keys().copied().collect::<Vec<_>>())
                    .unwrap_or_default()
            } else {
                return;
            };

        self.broadcast_guild_realm_packet_like_cpp(
            &member_guids,
            &GuildEventTabModified {
                tab: i32::from(tab_id),
                name: name.clone(),
                icon: icon.clone(),
            },
        );
        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_tab_action_like_cpp(
                    wow_world_inventory::RepresentedGuildBankTabActionLikeCpp {
                        banker: Some(banker),
                        guild_id,
                        tab: i32::from(tab_id),
                        action:
                            wow_world_inventory::RepresentedGuildBankTabActionKindLikeCpp::Update {
                                name,
                                icon,
                            },
                    },
                );
        }
    }

    /// COMMIT-fenced live `CMSG_GUILD_BANK_SET_TAB_TEXT` (`Guild.cpp:2944-2955`).
    pub(crate) async fn handle_live_guild_bank_set_tab_text_like_cpp(
        &mut self,
        tab: i32,
        text: String,
    ) {
        let Some(guild_id) = self.resolved_represented_guild_id_like_cpp() else {
            return;
        };
        if guild_id == 0 {
            return;
        }
        let Ok(tab_u8) = u8::try_from(tab) else {
            return;
        };
        let has_live_guild = self
            .hub
            .shared()
            .core
            .player_guid()
            .zip(self.hub.shared().core.directory.guild_registry.as_ref())
            .is_some_and(|(guid, reg)| reg.guild_id_for_player(&guid) == Some(guild_id));
        if !has_live_guild {
            let _ = self.guild_bank_set_tab_text_like_cpp(tab, text);
            return;
        }

        let Some(actor_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let can_set = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_id(guild_id))
            .is_some_and(|g| {
                usize::from(tab_u8) < usize::from(g.bank_tabs_count)
                    && g.member_has_tab_rights_like_cpp(
                        &actor_guid,
                        tab_u8,
                        bank_rights::UPDATE_TEXT,
                    )
            });
        if !can_set {
            return;
        }

        if !self
            .persist_bank_tab_text_committed_like_cpp(guild_id, tab_u8, text.clone())
            .await
        {
            return;
        }

        let member_guids =
            if let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() {
                if reg
                    .set_bank_tab_text_like_cpp(actor_guid, tab_u8, text.clone())
                    .is_err()
                {
                    return;
                }
                reg.get_by_id(guild_id)
                    .map(|g| g.members.keys().copied().collect::<Vec<_>>())
                    .unwrap_or_default()
            } else {
                return;
            };

        self.broadcast_guild_realm_packet_like_cpp(
            &member_guids,
            &GuildEventTabTextChanged { tab },
        );
        self.broadcast_guild_realm_packet_like_cpp(
            &member_guids,
            &GuildBankTextQueryResult {
                tab,
                text: text.clone(),
            },
        );
        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_tab_action_like_cpp(
                    wow_world_inventory::RepresentedGuildBankTabActionLikeCpp {
                        banker: None,
                        guild_id,
                        tab,
                        action:
                            wow_world_inventory::RepresentedGuildBankTabActionKindLikeCpp::SetText {
                                text,
                            },
                    },
                );
        }
    }

    /// COMMIT-fenced atomic `CMSG_GUILD_BANK_DEPOSIT_MONEY` and
    /// `CMSG_GUILD_BANK_WITHDRAW_MONEY` (`Guild.cpp:2016-2100`).
    pub(crate) async fn handle_live_guild_bank_money_move_like_cpp(
        &mut self,
        banker: ObjectGuid,
        deposit: bool,
        money: u64,
    ) {
        if money == 0 {
            return;
        }
        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return;
        };
        let has_live_guild = self
            .hub
            .shared()
            .core
            .player_guid()
            .zip(self.hub.shared().core.directory.guild_registry.as_ref())
            .is_some_and(|(guid, reg)| reg.guild_id_for_player(&guid) == Some(guild_id));
        if !has_live_guild {
            let _ = self.guild_bank_money_move_like_cpp(banker, deposit, money);
            return;
        }

        let Some(actor_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(player_money_fence) = self
            .begin_guild_bank_player_money_fence_like_cpp(actor_guid)
            .await
        else {
            return;
        };
        let vault_lock = guild_bank_vault_lock_like_cpp(guild_id);
        let vault_guard = vault_lock.lock_owned().await;

        let Some(player_money) = self
            .inventory
            .resolved_player_money_like_cpp(self.hub.shared())
        else {
            return;
        };
        let now_unix = unix_now().max(0) as u64;

        let pre = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return;
            };
            let Some(guild) = reg.get_by_id(guild_id) else {
                return;
            };
            let next_log_guid = guild
                .bank_money_log
                .back()
                .map_or(1, |e| e.log_guid.saturating_add(1));
            if deposit {
                if player_money < money {
                    return;
                }
                let Some(next_bank) = guild.bank_money.checked_add(money) else {
                    return;
                };
                if next_bank > GUILD_BANK_MONEY_LIMIT_LIKE_CPP {
                    drop(vault_guard);
                    drop(player_money_fence);
                    self.hub
                        .shared()
                        .core
                        .send_packet_realm(&GuildCommandResult {
                            command: 0,
                            name: String::new(),
                            result: wow_social::guild::GuildCommandError::TooMuchMoney as i32,
                        });
                    return;
                }
                (
                    next_bank,
                    player_money - money,
                    None,
                    GuildBankEventLogPersistRowLikeCpp {
                        log_guid: next_log_guid,
                        tab_id: GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
                        event_type: GuildBankEventLogTypeLikeCpp::DepositMoney as u8,
                        player_guid_low: actor_guid.counter() as u64,
                        item_or_money: money,
                        item_stack_count: 0,
                        dest_tab_id: 0,
                        timestamp: now_unix,
                    },
                )
            } else {
                if !guild.has_rank_right(&actor_guid, rank_rights::WITHDRAW_GOLD) {
                    return;
                }
                if guild.bank_money < money {
                    return;
                }
                let remaining = guild.member_remaining_money_like_cpp(&actor_guid);
                if remaining < (money.min(i64::MAX as u64) as i64) {
                    return;
                }
                let Some(next_player) = player_money.checked_add(money) else {
                    return;
                };
                if next_player > MAX_MONEY_AMOUNT {
                    return;
                }
                let prev_withdrawn = guild
                    .members
                    .get(&actor_guid)
                    .map_or(0, |m| m.bank_withdraw_money);
                (
                    guild.bank_money - money,
                    next_player,
                    Some((
                        actor_guid.counter() as u64,
                        prev_withdrawn.saturating_add(money),
                    )),
                    GuildBankEventLogPersistRowLikeCpp {
                        log_guid: next_log_guid,
                        tab_id: GUILD_BANK_MONEY_LOGS_TAB_LIKE_CPP,
                        event_type: GuildBankEventLogTypeLikeCpp::WithdrawMoney as u8,
                        player_guid_low: actor_guid.counter() as u64,
                        item_or_money: money,
                        item_stack_count: 0,
                        dest_tab_id: 0,
                        timestamp: now_unix,
                    },
                )
            }
        };

        let (planned_bank_money, next_player_money, withdraw_row, event_log) = pre;
        if !self
            .persist_bank_money_committed_like_cpp(
                guild_id,
                planned_bank_money,
                withdraw_row,
                Some(event_log),
            )
            .await
        {
            return;
        }

        let (new_bank_money, remaining_after, member_guids) = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return;
            };
            let op = if deposit {
                reg.deposit_bank_money_like_cpp(actor_guid, money, now_unix)
            } else {
                reg.withdraw_bank_money_like_cpp(actor_guid, money, false, now_unix)
            };
            let Ok(balance) = op else {
                return;
            };
            let Some(guild) = reg.get_by_id(guild_id) else {
                return;
            };
            let rem = guild.member_remaining_money_like_cpp(&actor_guid).max(0) as u64;
            let rem_capped = rem.min(guild.bank_money);
            let members: Vec<ObjectGuid> = guild.members.keys().copied().collect();
            (balance, rem_capped, members)
        };

        let _ = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| player.set_money(next_player_money));
        drop(vault_guard);
        drop(player_money_fence);

        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        self.hub
            .shared()
            .core
            .send_packet(&UpdateObject::player_money_update(
                actor_guid,
                map_id,
                next_player_money,
                None,
            ));
        self.broadcast_guild_realm_packet_like_cpp(
            &member_guids,
            &GuildEventBankMoneyChanged {
                money: new_bank_money,
            },
        );
        if !deposit {
            self.hub
                .shared()
                .core
                .send_packet_realm(&GuildBankRemainingWithdrawMoney {
                    remaining_withdraw_money: remaining_after.min(i64::MAX as u64) as i64,
                });
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        if self.world_test_consumer {
            self.inventory
                .record_represented_guild_bank_money_move_like_cpp(
                    wow_world_inventory::RepresentedGuildBankMoneyMoveLikeCpp {
                        banker,
                        guild_id,
                        deposit,
                        money,
                    },
                );
        }
    }
}

#[cfg(test)]
#[path = "../unit_tests/guild_bank_live_tests.rs"]
mod live_tests;
