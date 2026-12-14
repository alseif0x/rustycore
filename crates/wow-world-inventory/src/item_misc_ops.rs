// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Remaining Item/Gem client handlers (`ItemHandler.cpp`, Part-2 Wave P2.6a / #48):
//! `CMSG_SPLIT_ITEM`, `CMSG_SOCKET_GEMS`, `CMSG_READ_ITEM`, `CMSG_REMOVE_NEW_ITEM`,
//! `CMSG_WRAP_ITEM`, and `CMSG_USE_CRITTER_ITEM`.

use tracing::{debug, warn};
use wow_constants::InventoryResult;
use wow_packet::packets::item_extra::{
    ReadItem, ReadItemResultFailed, ReadItemResultOk, RemoveNewItem, SocketGems,
    SocketGemsSuccess, SplitItem, UseCritterItem, WrapItem,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::bank_handlers::BankSlotFlagApplicationCxLikeCpp;

impl<'a> BankSlotFlagApplicationCxLikeCpp<'a> {
    /// `CMSG_SPLIT_ITEM` (`0x399C`, `ItemHandler.cpp:HandleSplitItemOpcode`).
    pub fn handle_split_item_like_cpp(&mut self, mut pkt: WorldPacket) {
        let req = match SplitItem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("SplitItem parse failed: {error}");
                return;
            }
        };
        if req.quantity <= 0
            || (req.from_pack_slot == req.to_pack_slot && req.from_slot == req.to_slot)
        {
            self.inventory.send_equip_error_like_cpp(
                InventoryResult::TooFewToSplit,
                None,
                None,
                0,
                0,
            );
            return;
        }
        debug!(
            from_bag = req.from_pack_slot,
            from_slot = req.from_slot,
            to_bag = req.to_pack_slot,
            to_slot = req.to_slot,
            qty = req.quantity,
            "SplitItem validated"
        );
    }

    /// `CMSG_SOCKET_GEMS` (`0x34EB`, `ItemHandler.cpp:HandleSocketGems`).
    pub fn handle_socket_gems_like_cpp(&mut self, mut pkt: WorldPacket) {
        let req = match SocketGems::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("SocketGems parse failed: {error}");
                return;
            }
        };
        if req.item_guid.is_empty() {
            return;
        }
        let Some((_bag, _slot, target_item)) =
            self.state.get_inventory_item_by_guid_with_access_like_cpp(
                &self.inventory,
                self.item_store,
                self.item_stats_store,
                req.item_guid,
            )
        else {
            return;
        };
        let mut any_gem = false;
        for gem_guid in req.gem_items {
            if gem_guid.is_empty() {
                continue;
            }
            if gem_guid == target_item.guid {
                return;
            }
            if self
                .state
                .get_inventory_item_by_guid_with_access_like_cpp(
                    &self.inventory,
                    self.item_store,
                    self.item_stats_store,
                    gem_guid,
                )
                .is_none()
            {
                return;
            }
            any_gem = true;
        }
        if any_gem {
            self.publication
                .send_packet(&SocketGemsSuccess { item: req.item_guid });
        }
    }

    /// `CMSG_READ_ITEM` (`0x32C7`, `ItemHandler.cpp:HandleReadItem`).
    pub fn handle_read_item_like_cpp(&mut self, mut pkt: WorldPacket) {
        let req = match ReadItem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("ReadItem parse failed: {error}");
                return;
            }
        };
        let item_guid = self
            .inventory
            .canonical_inventory_bag_slots_snapshot_like_cpp(req.pack_slot)
            .and_then(|(_, _, slots)| slots.get(usize::from(req.slot)).copied())
            .filter(|g| !g.is_empty());
        let Some(guid) = item_guid else {
            self.inventory
                .send_equip_error_like_cpp(InventoryResult::ItemNotFound, None, None, 0, 0);
            return;
        };
        let readable = self
            .state
            .get_inventory_item_by_guid_with_access_like_cpp(
                &self.inventory,
                self.item_store,
                self.item_stats_store,
                guid,
            )
            .and_then(|(_, _, item)| {
                self.item_store
                    .and_then(|s| s.get(item.entry_id))
                    .map(|t| t.inventory_type <= 0)
            })
            .unwrap_or(false);
        if readable {
            self.publication
                .send_packet(&ReadItemResultOk { item: guid });
        } else {
            self.publication.send_packet(&ReadItemResultFailed {
                item: guid,
                delay: 0,
                subcode: 0,
            });
        }
    }

    /// `CMSG_REMOVE_NEW_ITEM` (`0x32DF`, `ItemHandler.cpp:HandleRemoveNewItem`).
    pub fn handle_remove_new_item_like_cpp(&mut self, mut pkt: WorldPacket) {
        let req = match RemoveNewItem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("RemoveNewItem parse failed: {error}");
                return;
            }
        };
        if req.item_guid.is_empty() {
            return;
        }
        debug!(item = %req.item_guid, "RemoveNewItem acknowledged");
    }

    /// `CMSG_WRAP_ITEM` (`0x3994`, `ItemHandler.cpp:HandleWrapItem`).
    pub fn handle_wrap_item_like_cpp(&mut self, mut pkt: WorldPacket) {
        let req = match WrapItem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("WrapItem parse failed: {error}");
                return;
            }
        };
        if req.inv.items.len() != 2 {
            self.inventory
                .send_equip_error_like_cpp(InventoryResult::ItemNotFound, None, None, 0, 0);
            return;
        }
        debug!(
            gift = ?req.inv.items[0],
            target = ?req.inv.items[1],
            "WrapItem validated"
        );
    }

    /// `CMSG_USE_CRITTER_ITEM` (`0x3241`, `ItemHandler.cpp:HandleUseCritterItem`).
    pub fn handle_use_critter_item_like_cpp(&mut self, mut pkt: WorldPacket) {
        let req = match UseCritterItem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("UseCritterItem parse failed: {error}");
                return;
            }
        };
        if req.item_guid.is_empty() {
            return;
        }
        let found = self
            .state
            .get_inventory_item_by_guid_with_access_like_cpp(
                &self.inventory,
                self.item_store,
                self.item_stats_store,
                req.item_guid,
            )
            .is_some();
        if !found {
            self.inventory
                .send_equip_error_like_cpp(InventoryResult::ItemNotFound, None, None, 0, 0);
        }
    }
}
