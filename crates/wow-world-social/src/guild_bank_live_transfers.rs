// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.209 COMMIT-fenced Guild Bank inventory <-> vault and
//! vault <-> vault item transfers (`Guild.cpp:2916-2955`).
//!
//! All `GuildRegistry` (`DashMap`) and `MapManager` locks are leaf-scoped and
//! dropped strictly before any `.await` or packet delivery. Every mutation is
//! gated behind durable `GuildPersistencePortLikeCpp` COMMIT.

use wow_constants::InventoryResult;
use wow_constants::item::ItemFieldFlags;
use wow_core::ObjectGuid;
use wow_entities::{
    INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START, Item, NULL_SLOT,
    PlayerInventoryItem,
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
use crate::guild_bank_live::{
    apply_item_metadata_like_cpp, extract_item_metadata_like_cpp,
    item_create_data_with_metadata_like_cpp, next_split_item_db_guid_like_cpp,
};

impl GuildBankHandlerCxLikeCpp<'_> {
    /// Live COMMIT-fenced vault <-> player inventory item transfer (deposit,
    /// withdraw, merge, split, auto-store, and 2-way backpack/vault swap).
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
        let inv_item_info = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let inv = player.inventory_runtime_like_cpp();
                let item = if player_bag == INVENTORY_SLOT_BAG_0 {
                    let rec = inv.inventory_items().get(&player_slot)?;
                    inv.item_objects().get(&rec.guid)?
                } else {
                    let bag_guid = inv.inventory_items().get(&player_bag)?.guid;
                    inv.item_objects()
                        .values()
                        .find(|i| i.data().contained_in == bag_guid && i.slot() == player_slot)?
                };
                Some((
                    item.object().guid(),
                    item.object().entry(),
                    item.count(),
                    item.has_item_flag(ItemFieldFlags::SOULBOUND),
                    extract_item_metadata_like_cpp(item),
                ))
            })
            .flatten();
        let Some((item_guid, item_entry, current_count, is_soulbound, meta)) = inv_item_info else {
            return false;
        };
        if is_soulbound {
            self.hub.shared().core.send_equip_error(
                InventoryResult::DropBoundItem,
                Some(item_guid),
                None,
                0,
                0,
            );
            return false;
        }
        let max_stack = self
            .hub
            .shared()
            .catalogs
            .item_storage_template(item_entry)
            .map(|t| t.max_stack_size.max(1))
            .unwrap_or(1);
        let move_count = if stack_count == 0 || stack_count >= current_count {
            current_count
        } else {
            stack_count
        };
        let target_slot = {
            let Some(reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return false;
            };
            if bank_slot == NULL_SLOT {
                let Some(s) = reg.find_free_or_stackable_bank_slot_like_cpp(
                    guild_id, bank_tab, item_entry, move_count, max_stack,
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

        let deposit_guid = if move_count < current_count {
            ObjectGuid::create_item(player_guid.realm_id(), next_split_item_db_guid_like_cpp())
        } else {
            item_guid
        };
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
                && (existing.item_entry != item_entry
                    || existing.count.saturating_add(move_count)
                        > existing.max_stack.max(max_stack))
            {
                return false;
            }
            let persist_guid_low = target_existing
                .as_ref()
                .map_or(deposit_guid.counter() as u64, |e| {
                    e.item_guid.counter() as u64
                });
            (persist_guid_low, next_log)
        };

        let (persist_guid_low, next_log) = pre_check;
        let event_log = GuildBankEventLogPersistRowLikeCpp {
            log_guid: next_log,
            tab_id: bank_tab,
            event_type: GuildBankEventLogTypeLikeCpp::DepositItem as u8,
            player_guid_low: player_guid.counter() as u64,
            item_or_money: u64::from(item_entry),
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
                        item_entry,
                        count: move_count,
                        max_stack,
                    },
                    now_unix,
                )
                .is_err()
            {
                return false;
            }
            reg.set_bank_slot_metadata_like_cpp(guild_id, bank_tab, target_slot, meta);
            reg.get_by_id(guild_id)
                .map(|g| g.members.keys().copied().collect::<Vec<_>>())
                .unwrap_or_default()
        };

        let remaining = current_count.saturating_sub(move_count);
        let _ = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                let inv = player.inventory_runtime_mut_like_cpp();
                if remaining == 0 {
                    if player_bag == INVENTORY_SLOT_BAG_0 {
                        inv.remove_item_from_slot_like_cpp(player_slot);
                    }
                    inv.remove_item_object_like_cpp(item_guid);
                } else if let Some(obj) = inv.item_objects_mut().get_mut(&item_guid) {
                    obj.set_count(remaining);
                }
            });
        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        if remaining == 0 && player_bag == INVENTORY_SLOT_BAG_0 {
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
        } else if remaining > 0 {
            self.hub
                .shared()
                .core
                .send_packet(&UpdateObject::item_stack_count_update(
                    item_guid, map_id, remaining,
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

        // Check for true 2-way backpack <-> vault swap (`CMSG_SWAP_ITEM_WITH_GUILD_BANK_ITEM`)
        // when target backpack slot holds a different non-soulbound item and full stack is swapped.
        let swap_incoming =
            if !auto_store_to_char_slot && stack_count == 0 && player_bag == INVENTORY_SLOT_BAG_0 {
                self.hub
                    .shared()
                    .core
                    .with_owned_player_like_cpp(|player| {
                        let inv = player.inventory_runtime_like_cpp();
                        let rec = inv.inventory_items().get(&player_slot)?;
                        let obj = inv.item_objects().get(&rec.guid)?;
                        if rec.entry_id == existing.item_entry
                            && obj.count().saturating_add(take_count) <= existing.max_stack.max(1)
                        {
                            return None;
                        }
                        Some((
                            obj.object().guid(),
                            obj.object().entry(),
                            obj.count(),
                            obj.has_item_flag(ItemFieldFlags::SOULBOUND),
                            extract_item_metadata_like_cpp(obj),
                        ))
                    })
                    .flatten()
            } else {
                None
            };

        if let Some((in_guid, in_entry, in_count, in_soulbound, in_meta)) = swap_incoming {
            if in_soulbound {
                self.hub.shared().core.send_equip_error(
                    InventoryResult::DropBoundItem,
                    Some(in_guid),
                    None,
                    0,
                    0,
                );
                return false;
            }
            if !can_deposit {
                return false;
            }
            let in_max_stack = self
                .hub
                .shared()
                .catalogs
                .item_storage_template(in_entry)
                .map(|t| t.max_stack_size.max(1))
                .unwrap_or(1);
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
                    Some(in_guid.counter() as u64),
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
                            item_guid: in_guid,
                            item_entry: in_entry,
                            count: in_count,
                            max_stack: in_max_stack,
                        },
                        in_meta,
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

            let new_db_guid = extracted.item_guid.counter();
            let new_item_guid = ObjectGuid::create_item(player_guid.realm_id(), new_db_guid);
            let _ = self
                .hub
                .shared()
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    let inv = player.inventory_runtime_mut_like_cpp();
                    inv.remove_item_from_slot_like_cpp(player_slot);
                    inv.remove_item_object_like_cpp(in_guid);
                    let mut item = Item::new(0);
                    item.object_mut().create(new_item_guid);
                    item.object_mut().set_entry(extracted.item_entry);
                    item.set_owner_guid(player_guid);
                    item.set_contained_in(player_guid);
                    item.set_slot(player_slot);
                    item.set_count(extracted.count);
                    apply_item_metadata_like_cpp(&mut item, &ext_meta);
                    inv.store_item_object_like_cpp(item);
                    inv.store_item_in_slot_like_cpp(
                        player_slot,
                        PlayerInventoryItem {
                            guid: new_item_guid,
                            entry_id: extracted.item_entry,
                            db_guid: new_db_guid as u64,
                            inventory_type: None,
                        },
                    );
                });
            let map_id = self.hub.shared().core.player_map_id_like_cpp();
            let coinage = self
                .inventory
                .resolved_player_money_like_cpp(self.hub.shared())
                .unwrap_or(0);
            self.hub
                .shared()
                .core
                .send_packet(&UpdateObject::create_stored_items(
                    vec![item_create_data_with_metadata_like_cpp(
                        new_item_guid,
                        extracted.item_entry,
                        player_guid,
                        extracted.count,
                        &ext_meta,
                    )],
                    map_id,
                ));
            self.hub
                .shared()
                .core
                .send_packet(&UpdateObject::player_money_update(
                    player_guid,
                    map_id,
                    coinage,
                    Some((player_slot, new_item_guid)),
                ));
            self.send_guild_bank_list_like_cpp(bank_tab, true);
            self.broadcast_guild_realm_packet_like_cpp(
                &member_guids,
                &GuildEventBankContentsChanged,
            );
            return true;
        }

        // Standard withdraw / auto-store / split / merge to player backpack.
        let dest_backpack_slot = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let inv = player.inventory_runtime_like_cpp();
                if auto_store_to_char_slot {
                    (INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END)
                        .find(|s| {
                            inv.inventory_items().get(s).is_some_and(|rec| {
                                rec.entry_id == existing.item_entry
                                    && inv.item_objects().get(&rec.guid).is_some_and(|obj| {
                                        obj.count().saturating_add(take_count)
                                            <= existing.max_stack.max(1)
                                    })
                            })
                        })
                        .or_else(|| {
                            (INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END)
                                .find(|s| !inv.inventory_items().contains_key(s))
                        })
                } else if player_bag == INVENTORY_SLOT_BAG_0 {
                    let occupied_compat =
                        inv.inventory_items().get(&player_slot).is_none_or(|rec| {
                            rec.entry_id == existing.item_entry
                                && inv.item_objects().get(&rec.guid).is_some_and(|obj| {
                                    obj.count().saturating_add(take_count)
                                        <= existing.max_stack.max(1)
                                })
                        });
                    occupied_compat.then_some(player_slot)
                } else {
                    None
                }
            })
            .flatten();
        let Some(dest_slot) = dest_backpack_slot else {
            self.hub
                .shared()
                .core
                .send_equip_error(InventoryResult::InvFull, None, None, 0, 0);
            return false;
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

        let new_db_guid = if remaining_in_slot > 0 {
            next_split_item_db_guid_like_cpp()
        } else {
            extracted.item_guid.counter()
        };
        let new_item_guid = ObjectGuid::create_item(player_guid.realm_id(), new_db_guid);
        let placement = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                let inv = player.inventory_runtime_mut_like_cpp();
                if let Some(rec) = inv.inventory_items().get(&dest_slot).cloned()
                    && let Some(obj) = inv.item_objects_mut().get_mut(&rec.guid)
                {
                    let next_c = obj.count().saturating_add(extracted.count);
                    obj.set_count(next_c);
                    return (false, rec.guid, next_c);
                }
                let mut item = Item::new(0);
                item.object_mut().create(new_item_guid);
                item.object_mut().set_entry(extracted.item_entry);
                item.set_owner_guid(player_guid);
                item.set_contained_in(player_guid);
                item.set_slot(dest_slot);
                item.set_count(extracted.count);
                apply_item_metadata_like_cpp(&mut item, &meta);
                inv.store_item_object_like_cpp(item);
                inv.store_item_in_slot_like_cpp(
                    dest_slot,
                    PlayerInventoryItem {
                        guid: new_item_guid,
                        entry_id: extracted.item_entry,
                        db_guid: new_db_guid as u64,
                        inventory_type: None,
                    },
                );
                (true, new_item_guid, extracted.count)
            });
        if let Some((created_new, target_guid, count_now)) = placement {
            let map_id = self.hub.shared().core.player_map_id_like_cpp();
            if created_new {
                let coinage = self
                    .inventory
                    .resolved_player_money_like_cpp(self.hub.shared())
                    .unwrap_or(0);
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::create_stored_items(
                        vec![item_create_data_with_metadata_like_cpp(
                            target_guid,
                            extracted.item_entry,
                            player_guid,
                            count_now,
                            &meta,
                        )],
                        map_id,
                    ));
                self.hub
                    .shared()
                    .core
                    .send_packet(&UpdateObject::player_money_update(
                        player_guid,
                        map_id,
                        coinage,
                        Some((dest_slot, target_guid)),
                    ));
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
    /// Pre-validates under a short read lock, persists both affected vault slots
    /// + event log BEFORE mutating memory, and aborts cleanly if persistence fails.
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
        let now_unix = unix_now().max(0) as u64;
        let split_guid =
            ObjectGuid::create_item(actor_guid.realm_id(), next_split_item_db_guid_like_cpp());

        // 1. Read-only pre-validation & persistence plan (no memory mutation yet).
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

        // 2. COMMIT fence BEFORE mutating canonical guild memory.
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

        // 3. Apply canonical state mutation after DB commit succeeded.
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
