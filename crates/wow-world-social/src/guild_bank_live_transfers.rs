// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.209 COMMIT-fenced Guild Bank inventory <-> vault and
//! vault <-> vault item transfers (`Guild.cpp:2916-2955`).
//!
//! All `GuildRegistry` (`DashMap`) and `MapManager` locks are leaf-scoped and
//! dropped strictly before any `.await` or packet delivery. Every mutation is
//! serialized per-guild via `guild_bank_vault_lock_like_cpp` and gated behind
//! durable `GuildPersistencePortLikeCpp` COMMIT.

use wow_constants::InventoryResult;
use wow_core::ObjectGuid;
use wow_entities::{
    INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END, INVENTORY_SLOT_BAG_START, NULL_SLOT,
};
use wow_packet::packets::guild::GuildEventBankContentsChanged;
use wow_packet::packets::update::UpdateObject;
use wow_persistence::GuildBankEventLogPersistRowLikeCpp;
use wow_social::guild::{
    GUILD_BANK_MAX_SLOTS_LIKE_CPP, GUILD_BANK_MAX_TABS, GuildBankEventLogTypeLikeCpp,
    GuildBankSlotItemLikeCpp, bank_rights,
};
use wow_world_core::session::connection_identity::unix_now;

use crate::guild_bank_handlers::GuildBankHandlerCxLikeCpp;
use crate::guild_bank_live::guild_bank_vault_lock_like_cpp;
use crate::guild_bank_live::helpers::{
    equipped_bag_info_like_cpp, find_bag_child_item_like_cpp,
    install_withdrawn_item_on_player_like_cpp, item_allowed_in_bag_like_cpp,
    item_create_data_with_metadata_like_cpp, resolve_withdraw_destination_like_cpp,
    snapshot_player_slot_item_like_cpp, validate_deposit_item_eligible_like_cpp,
};

impl GuildBankHandlerCxLikeCpp<'_> {
    /// Live COMMIT-fenced vault <-> player inventory item transfer (deposit,
    /// withdraw, merge, split, auto-store, and 2-way inventory/vault swap).
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn handle_live_guild_bank_inventory_transfer_like_cpp(
        &mut self,
        banker: ObjectGuid,
        to_char: bool,
        bank_tab: u8,
        bank_slot: u8,
        player_bag: u8,
        player_slot: u8,
        stack_count: u32,
    ) {
        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return;
        };
        let auto_store_to_char_slot =
            player_bag == INVENTORY_SLOT_BAG_0 && player_slot == NULL_SLOT;
        if !auto_store_to_char_slot && !wow_entities::is_inventory_pos(player_bag, player_slot) {
            self.hub.shared().core.send_equip_error(
                InventoryResult::InternalBagError,
                None,
                None,
                0,
                0,
            );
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
            let _ = self.guild_bank_inventory_move_like_cpp(
                banker,
                to_char,
                bank_tab,
                bank_slot,
                player_bag,
                player_slot,
                stack_count,
            );
            return;
        }

        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now_unix = unix_now().max(0) as u64;

        let ok = if !to_char {
            self.live_deposit_player_item_to_guild_bank_like_cpp(
                guild_id,
                player_guid,
                bank_tab,
                bank_slot,
                player_bag,
                player_slot,
                stack_count,
                now_unix,
            )
            .await
        } else {
            self.live_withdraw_or_swap_guild_bank_item_to_player_like_cpp(
                guild_id,
                player_guid,
                bank_tab,
                bank_slot,
                player_bag,
                player_slot,
                auto_store_to_char_slot,
                stack_count,
                now_unix,
            )
            .await
        };

        if ok {
            #[cfg(any(test, feature = "test-fixtures"))]
            if self.world_test_consumer {
                self.inventory
                    .record_represented_guild_bank_inventory_move_like_cpp(
                        wow_world_inventory::RepresentedGuildBankInventoryMoveLikeCpp {
                            banker,
                            guild_id,
                            to_char,
                            bank_tab,
                            bank_slot,
                            player_bag,
                            player_slot,
                            stack_count,
                        },
                    );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn live_deposit_player_item_to_guild_bank_like_cpp(
        &mut self,
        guild_id: u64,
        player_guid: ObjectGuid,
        bank_tab: u8,
        bank_slot: u8,
        player_bag: u8,
        player_slot: u8,
        stack_count: u32,
        now_unix: u64,
    ) -> bool {
        let vault_lock = guild_bank_vault_lock_like_cpp(guild_id);
        let vault_guard = vault_lock.lock_owned().await;

        let Some(snap) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                snapshot_player_slot_item_like_cpp(player, player_bag, player_slot)
            })
            .flatten()
        else {
            return false;
        };
        if let Err(equip_err) =
            validate_deposit_item_eligible_like_cpp(self.hub.shared().catalogs, &snap)
        {
            drop(vault_guard);
            self.hub
                .shared()
                .core
                .send_equip_error(equip_err, Some(snap.guid), None, 0, 0);
            return false;
        }

        let max_stack = self
            .hub
            .shared()
            .catalogs
            .item_storage_template(snap.entry)
            .map_or(1, |t| t.max_stack_size.max(1));
        let move_count = if stack_count == 0 || stack_count >= snap.count {
            snap.count
        } else {
            stack_count
        };
        let target_slot = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return false;
            };
            if bank_slot == NULL_SLOT {
                let Some(s) = reg.find_free_or_stackable_bank_slot_like_cpp(
                    guild_id, bank_tab, snap.entry, move_count, max_stack,
                ) else {
                    return false;
                };
                s
            } else {
                bank_slot
            }
        };
        if target_slot >= GUILD_BANK_MAX_SLOTS_LIKE_CPP {
            return false;
        }

        let pre_check = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return false;
            };
            let Some(g) = reg.get_by_id(guild_id) else {
                return false;
            };
            if usize::from(bank_tab) >= usize::from(g.bank_tabs_count)
                || !g.member_has_tab_rights_like_cpp(
                    &player_guid,
                    bank_tab,
                    bank_rights::DEPOSIT_ITEM,
                )
            {
                return false;
            }
            let next_log = g
                .bank_tabs
                .get(usize::from(bank_tab))
                .and_then(|t| t.item_log.back())
                .map_or(1, |e| e.log_guid.saturating_add(1));
            let target_existing = g
                .bank_tabs
                .get(usize::from(bank_tab))
                .and_then(|t| t.slots.get(&target_slot))
                .cloned();
            if let Some(ref existing) = target_existing
                && (existing.item_entry != snap.entry
                    || existing.count.saturating_add(move_count)
                        > existing.max_stack.max(max_stack))
            {
                return false;
            }
            (target_existing, next_log)
        };

        let (target_existing, next_log) = pre_check;
        let deposit_guid = if move_count < snap.count {
            let Some(guid) = self.allocate_split_item_guid_like_cpp(player_guid.realm_id()) else {
                return false;
            };
            guid
        } else {
            snap.guid
        };
        let persist_guid_low = target_existing
            .as_ref()
            .map_or(deposit_guid.counter() as u64, |e| {
                e.item_guid.counter() as u64
            });
        let event_log = GuildBankEventLogPersistRowLikeCpp {
            log_guid: next_log,
            tab_id: bank_tab,
            event_type: GuildBankEventLogTypeLikeCpp::DepositItem as u8,
            player_guid_low: player_guid.counter() as u64,
            item_or_money: u64::from(snap.entry),
            item_stack_count: move_count.min(u32::from(u16::MAX)) as u16,
            dest_tab_id: bank_tab,
            timestamp: now_unix,
        };
        if !self
            .persist_bank_item_committed_like_cpp(
                guild_id,
                bank_tab,
                target_slot,
                Some(persist_guid_low),
                None,
                Some(event_log),
            )
            .await
        {
            return false;
        }

        let member_guids = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return false;
            };
            if reg
                .deposit_bank_item_like_cpp(
                    player_guid,
                    bank_tab,
                    target_slot,
                    GuildBankSlotItemLikeCpp {
                        item_guid: deposit_guid,
                        item_entry: snap.entry,
                        count: move_count,
                        max_stack,
                    },
                    now_unix,
                )
                .is_err()
            {
                return false;
            }
            reg.set_bank_slot_metadata_like_cpp(guild_id, bank_tab, target_slot, snap.meta);
            reg.get_by_id(guild_id)
                .map(|g| g.members.keys().copied().collect::<Vec<_>>())
                .unwrap_or_default()
        };

        let remaining = snap.count.saturating_sub(move_count);
        let _ = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                if remaining == 0 {
                    if player_bag == INVENTORY_SLOT_BAG_0 {
                        player
                            .inventory_runtime_mut_like_cpp()
                            .remove_item_from_slot_like_cpp(player_slot);
                        let _ = player.remove_top_level_item(player_slot);
                    } else {
                        let _ = player.remove_bag_item(player_bag, player_slot);
                    }
                    player
                        .inventory_runtime_mut_like_cpp()
                        .remove_item_object_like_cpp(snap.guid);
                } else if let Some(obj) = player
                    .inventory_runtime_mut_like_cpp()
                    .item_objects_mut()
                    .get_mut(&snap.guid)
                {
                    obj.set_count(remaining);
                }
            });
        drop(vault_guard);

        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        if remaining == 0 {
            if player_bag == INVENTORY_SLOT_BAG_0 {
                let coinage = self
                    .inventory
                    .resolved_player_money_like_cpp(self.hub.shared())
                    .unwrap_or(0);
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::player_money_update(
                        player_guid,
                        map_id,
                        coinage,
                        Some((player_slot, ObjectGuid::EMPTY)),
                    ));
            } else if let Some(bag_guid) = snap.source_bag_guid {
                self.publish_bag_slot_update_like_cpp(player_bag, bag_guid, player_slot);
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::destroy_objects(vec![snap.guid], map_id));
            }
        } else {
            self.hub
                .shared()
                .core
                .send_packet(&UpdateObject::item_stack_count_update(
                    snap.guid, map_id, remaining,
                ));
        }

        self.send_guild_bank_list_like_cpp(bank_tab, true);
        self.broadcast_guild_realm_packet_like_cpp(&member_guids, &GuildEventBankContentsChanged);
        true
    }

    #[allow(clippy::too_many_arguments)]
    async fn live_withdraw_or_swap_guild_bank_item_to_player_like_cpp(
        &mut self,
        guild_id: u64,
        player_guid: ObjectGuid,
        bank_tab: u8,
        bank_slot: u8,
        player_bag: u8,
        player_slot: u8,
        auto_store_to_char_slot: bool,
        stack_count: u32,
        now_unix: u64,
    ) -> bool {
        let vault_lock = guild_bank_vault_lock_like_cpp(guild_id);
        let vault_guard = vault_lock.lock_owned().await;

        let pre_withdraw = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return false;
            };
            let Some(g) = reg.get_by_id(guild_id) else {
                return false;
            };
            if g.member_remaining_tab_slots_like_cpp(&player_guid, bank_tab) == 0 {
                return false;
            }
            let can_deposit =
                g.member_has_tab_rights_like_cpp(&player_guid, bank_tab, bank_rights::DEPOSIT_ITEM);
            let Some(tab) = g.bank_tabs.get(usize::from(bank_tab)) else {
                return false;
            };
            let Some(existing) = tab.slots.get(&bank_slot).cloned() else {
                return false;
            };
            let meta = tab
                .slot_metadata
                .get(&bank_slot)
                .cloned()
                .unwrap_or_default();
            let take_count = if stack_count == 0 || stack_count >= existing.count {
                existing.count
            } else {
                stack_count
            };
            let remaining_in_slot = existing.count.saturating_sub(take_count);
            let mut tabs_after = g
                .members
                .get(&player_guid)
                .map_or([0u32; GUILD_BANK_MAX_TABS], |m| m.bank_withdraw_tab_slots);
            if usize::from(bank_tab) < GUILD_BANK_MAX_TABS {
                tabs_after[usize::from(bank_tab)] =
                    tabs_after[usize::from(bank_tab)].saturating_add(1);
            }
            let next_log = tab
                .item_log
                .back()
                .map_or(1, |e| e.log_guid.saturating_add(1));
            (
                existing,
                meta,
                take_count,
                remaining_in_slot,
                tabs_after,
                next_log,
                can_deposit,
            )
        };
        let (existing, meta, take_count, remaining_in_slot, tabs_after, next_log, can_deposit) =
            pre_withdraw;

        let swap_incoming = if !auto_store_to_char_slot
            && stack_count == 0
            && (player_bag == INVENTORY_SLOT_BAG_0
                || (INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&player_bag))
        {
            let catalogs = self.hub.shared().catalogs;
            self.hub
                .shared()
                .core
                .with_owned_player_like_cpp(|player| {
                    if player_bag != INVENTORY_SLOT_BAG_0 {
                        let (_, bag_entry, bag_slots) =
                            equipped_bag_info_like_cpp(player, catalogs, player_bag)?;
                        if player_slot >= bag_slots
                            || !item_allowed_in_bag_like_cpp(
                                catalogs,
                                existing.item_entry,
                                bag_entry,
                            )
                        {
                            return None;
                        }
                    }
                    let snap = snapshot_player_slot_item_like_cpp(player, player_bag, player_slot)?;
                    if snap.entry == existing.item_entry
                        && snap.count.saturating_add(take_count) <= existing.max_stack.max(1)
                    {
                        return None;
                    }
                    Some(snap)
                })
                .flatten()
        } else {
            None
        };

        if let Some(in_snap) = swap_incoming {
            if let Err(equip_err) =
                validate_deposit_item_eligible_like_cpp(self.hub.shared().catalogs, &in_snap)
            {
                drop(vault_guard);
                self.hub
                    .shared()
                    .core
                    .send_equip_error(equip_err, Some(in_snap.guid), None, 0, 0);
                return false;
            }
            if !can_deposit {
                return false;
            }
            let in_max_stack = self
                .hub
                .shared()
                .catalogs
                .item_storage_template(in_snap.entry)
                .map_or(1, |t| t.max_stack_size.max(1));
            let event_log = GuildBankEventLogPersistRowLikeCpp {
                log_guid: next_log,
                tab_id: bank_tab,
                event_type: GuildBankEventLogTypeLikeCpp::WithdrawItem as u8,
                player_guid_low: player_guid.counter() as u64,
                item_or_money: u64::from(existing.item_entry),
                item_stack_count: existing.count.min(u32::from(u16::MAX)) as u16,
                dest_tab_id: bank_tab,
                timestamp: now_unix,
            };
            if !self
                .persist_bank_item_committed_like_cpp(
                    guild_id,
                    bank_tab,
                    bank_slot,
                    Some(in_snap.guid.counter() as u64),
                    Some((player_guid.counter() as u64, tabs_after)),
                    Some(event_log),
                )
                .await
            {
                return false;
            }
            let (extracted, ext_meta, member_guids) = {
                let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                    return false;
                };
                let Ok(Some((ext_item, ext_meta))) = reg.swap_bank_item_with_player_item_like_cpp(
                    player_guid,
                    bank_tab,
                    bank_slot,
                    Some((
                        GuildBankSlotItemLikeCpp {
                            item_guid: in_snap.guid,
                            item_entry: in_snap.entry,
                            count: in_snap.count,
                            max_stack: in_max_stack,
                        },
                        in_snap.meta,
                    )),
                    now_unix,
                ) else {
                    return false;
                };
                let members = reg
                    .get_by_id(guild_id)
                    .map(|g| g.members.keys().copied().collect::<Vec<_>>())
                    .unwrap_or_default();
                (ext_item, ext_meta, members)
            };

            let new_item_guid =
                ObjectGuid::create_item(player_guid.realm_id(), extracted.item_guid.counter());
            let _ = self
                .hub
                .shared()
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    if player_bag == INVENTORY_SLOT_BAG_0 {
                        player
                            .inventory_runtime_mut_like_cpp()
                            .remove_item_from_slot_like_cpp(player_slot);
                        let _ = player.remove_top_level_item(player_slot);
                    } else {
                        let _ = player.remove_bag_item(player_bag, player_slot);
                    }
                    player
                        .inventory_runtime_mut_like_cpp()
                        .remove_item_object_like_cpp(in_snap.guid);
                    install_withdrawn_item_on_player_like_cpp(
                        player,
                        player_guid,
                        player_bag,
                        player_slot,
                        in_snap.source_bag_guid,
                        new_item_guid,
                        extracted.item_entry,
                        extracted.count,
                        &ext_meta,
                    );
                });
            drop(vault_guard);

            let map_id = self.hub.shared().core.player_map_id_like_cpp();
            let contained_in = in_snap.source_bag_guid.unwrap_or(player_guid);
            self.hub
                .shared()
                .core
                .send_packet(&UpdateObject::create_stored_items(
                    vec![item_create_data_with_metadata_like_cpp(
                        new_item_guid,
                        extracted.item_entry,
                        player_guid,
                        contained_in,
                        extracted.count,
                        &ext_meta,
                    )],
                    map_id,
                ));
            if let Some(bag_guid) = in_snap.source_bag_guid {
                self.publish_bag_slot_update_like_cpp(player_bag, bag_guid, player_slot);
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::destroy_objects(vec![in_snap.guid], map_id));
            } else {
                let coinage = self
                    .inventory
                    .resolved_player_money_like_cpp(self.hub.shared())
                    .unwrap_or(0);
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::player_money_update(
                        player_guid,
                        map_id,
                        coinage,
                        Some((player_slot, new_item_guid)),
                    ));
            }
            self.send_guild_bank_list_like_cpp(bank_tab, true);
            self.broadcast_guild_realm_packet_like_cpp(
                &member_guids,
                &GuildEventBankContentsChanged,
            );
            return true;
        }

        let catalogs = self.hub.shared().catalogs;
        let dest = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                resolve_withdraw_destination_like_cpp(
                    player,
                    catalogs,
                    existing.item_entry,
                    take_count,
                    existing.max_stack,
                    player_bag,
                    player_slot,
                    auto_store_to_char_slot,
                )
            })
            .flatten();
        let Some((dest_bag, dest_slot, dest_bag_guid)) = dest else {
            drop(vault_guard);
            self.hub
                .shared()
                .core
                .send_equip_error(InventoryResult::InvFull, None, None, 0, 0);
            return false;
        };

        let split_item_guid = if remaining_in_slot > 0 {
            let Some(guid) = self.allocate_split_item_guid_like_cpp(player_guid.realm_id()) else {
                return false;
            };
            Some(guid)
        } else {
            None
        };

        let persist_slot_guid =
            (remaining_in_slot > 0).then_some(existing.item_guid.counter() as u64);
        let event_log = GuildBankEventLogPersistRowLikeCpp {
            log_guid: next_log,
            tab_id: bank_tab,
            event_type: GuildBankEventLogTypeLikeCpp::WithdrawItem as u8,
            player_guid_low: player_guid.counter() as u64,
            item_or_money: u64::from(existing.item_entry),
            item_stack_count: take_count.min(u32::from(u16::MAX)) as u16,
            dest_tab_id: bank_tab,
            timestamp: now_unix,
        };
        if !self
            .persist_bank_item_committed_like_cpp(
                guild_id,
                bank_tab,
                bank_slot,
                persist_slot_guid,
                Some((player_guid.counter() as u64, tabs_after)),
                Some(event_log),
            )
            .await
        {
            return false;
        }

        let (extracted, member_guids) = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return false;
            };
            let Ok(ext) = reg.withdraw_bank_item_like_cpp(
                player_guid,
                bank_tab,
                bank_slot,
                take_count,
                now_unix,
            ) else {
                return false;
            };
            let members = reg
                .get_by_id(guild_id)
                .map(|g| g.members.keys().copied().collect::<Vec<_>>())
                .unwrap_or_default();
            (ext, members)
        };

        let new_item_guid = split_item_guid.unwrap_or_else(|| {
            ObjectGuid::create_item(player_guid.realm_id(), extracted.item_guid.counter())
        });
        let placement = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                let existing_guid = if let Some(bag_guid) = dest_bag_guid {
                    find_bag_child_item_like_cpp(player, bag_guid, dest_slot)
                        .map(|i| i.object().guid())
                } else {
                    player
                        .inventory_runtime_like_cpp()
                        .inventory_items()
                        .get(&dest_slot)
                        .map(|rec| rec.guid)
                };
                if let Some(target_guid) = existing_guid
                    && let Some(obj) = player
                        .inventory_runtime_mut_like_cpp()
                        .item_objects_mut()
                        .get_mut(&target_guid)
                {
                    let next_c = obj.count().saturating_add(extracted.count);
                    obj.set_count(next_c);
                    return (false, target_guid, next_c);
                }
                install_withdrawn_item_on_player_like_cpp(
                    player,
                    player_guid,
                    dest_bag,
                    dest_slot,
                    dest_bag_guid,
                    new_item_guid,
                    extracted.item_entry,
                    extracted.count,
                    &meta,
                );
                (true, new_item_guid, extracted.count)
            });
        drop(vault_guard);

        if let Some((created_new, target_guid, count_now)) = placement {
            let map_id = self.hub.shared().core.player_map_id_like_cpp();
            if created_new {
                let contained_in = dest_bag_guid.unwrap_or(player_guid);
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::create_stored_items(
                        vec![item_create_data_with_metadata_like_cpp(
                            target_guid,
                            extracted.item_entry,
                            player_guid,
                            contained_in,
                            count_now,
                            &meta,
                        )],
                        map_id,
                    ));
                if let Some(bag_guid) = dest_bag_guid {
                    self.publish_bag_slot_update_like_cpp(dest_bag, bag_guid, dest_slot);
                } else {
                    let coinage = self
                        .inventory
                        .resolved_player_money_like_cpp(self.hub.shared())
                        .unwrap_or(0);
                    self.hub
                        .shared()
                        .core
                        .send_packet(&UpdateObject::player_money_update(
                            player_guid,
                            map_id,
                            coinage,
                            Some((dest_slot, target_guid)),
                        ));
                }
            } else {
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::item_stack_count_update(
                        target_guid,
                        map_id,
                        count_now,
                    ));
            }
        }

        self.send_guild_bank_list_like_cpp(bank_tab, true);
        self.broadcast_guild_realm_packet_like_cpp(&member_guids, &GuildEventBankContentsChanged);
        true
    }

    /// Live COMMIT-fenced vault <-> vault transfer (swap, move, merge, split).
    ///
    /// Serialized per-guild, pre-validates under a short read lock, persists
    /// both affected vault slots + event log BEFORE mutating memory, and aborts
    /// cleanly if persistence fails.
    pub(crate) async fn handle_live_guild_bank_vault_transfer_like_cpp(
        &mut self,
        banker: ObjectGuid,
        src_tab: u8,
        src_slot: u8,
        dst_tab: u8,
        dst_slot: u8,
        split_count: u32,
    ) {
        let Some(guild_id) = self.represented_guild_bank_can_interact_like_cpp(banker) else {
            return;
        };
        let Some(actor_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let vault_lock = guild_bank_vault_lock_like_cpp(guild_id);
        let vault_guard = vault_lock.lock_owned().await;

        let now_unix = unix_now().max(0) as u64;
        let Some(split_guid) = self.allocate_split_item_guid_like_cpp(actor_guid.realm_id()) else {
            return;
        };

        let plan = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return;
            };
            if reg.guild_id_for_player(&actor_guid) != Some(guild_id) {
                return;
            }
            match reg.plan_bank_to_bank_transfer_like_cpp(
                actor_guid,
                src_tab,
                src_slot,
                dst_tab,
                dst_slot,
                split_count,
                split_guid,
            ) {
                Ok(Some(plan)) => plan,
                Ok(None) | Err(_) => return,
            }
        };

        let log_row = GuildBankEventLogPersistRowLikeCpp {
            log_guid: plan.log_guid,
            tab_id: src_tab,
            event_type: plan.event_type as u8,
            player_guid_low: actor_guid.counter() as u64,
            item_or_money: u64::from(plan.item_entry),
            item_stack_count: plan.moved_count,
            dest_tab_id: dst_tab,
            timestamp: now_unix,
        };
        if !self
            .persist_bank_item_committed_like_cpp(
                guild_id,
                src_tab,
                src_slot,
                plan.src_after.map(|g| g.counter() as u64),
                None,
                Some(log_row),
            )
            .await
        {
            return;
        }
        if !self
            .persist_bank_item_committed_like_cpp(
                guild_id,
                dst_tab,
                dst_slot,
                plan.dst_after.map(|g| g.counter() as u64),
                None,
                None,
            )
            .await
        {
            return;
        }

        let applied = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return;
            };
            reg.transfer_bank_to_bank_items_like_cpp(
                actor_guid,
                src_tab,
                src_slot,
                dst_tab,
                dst_slot,
                split_count,
                split_guid,
                now_unix,
            )
            .is_ok()
        };
        drop(vault_guard);
        if !applied {
            return;
        }

        self.send_guild_bank_list_like_cpp(src_tab, true);
        if dst_tab != src_tab {
            self.send_guild_bank_list_like_cpp(dst_tab, true);
        }
        self.broadcast_guild_realm_packet_like_cpp(
            &plan.member_guids,
            &GuildEventBankContentsChanged,
        );
    }
}
