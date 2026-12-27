// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Real C++ 3.4.3 Item/Gem/Gift/Critter client handlers (`ItemHandler.cpp`,
//! Part-2 Wave P2.157 / #48):
//! - `CMSG_SPLIT_ITEM` (`ItemHandler.cpp:33-67`, `Player::SplitItem` `Player.cpp:12155-12265`)
//! - `CMSG_SOCKET_GEMS` (`ItemHandler.cpp:905-1098`, `Item.cpp:1170-1203`)
//! - `CMSG_READ_ITEM` (`ItemHandler.cpp:334-363`)
//! - `CMSG_REMOVE_NEW_ITEM` (`ItemHandler.cpp:1206-1220`)
//! - `CMSG_WRAP_ITEM` (`ItemHandler.cpp:775-903`)
//! - `CMSG_USE_CRITTER_ITEM` (`ItemHandler.cpp:1166-1183`)

use tracing::warn;
use wow_constants::{InventoryResult, ItemFieldFlags, ItemFlags, ItemUpdateState};
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_entities::{
    INVENTORY_SLOT_BAG_0, Item, ItemObjectUpdateLikeCpp, NULL_BAG, NULL_SLOT, PlayerInventoryItem,
    is_bank_pos, make_item_pos,
};
use wow_packet::packets::item_extra::{
    ReadItem, ReadItemResultOk, RemoveNewItem, SplitItem, UseCritterItem, WrapItem,
};
use wow_packet::packets::update::{
    ItemCreateData, ItemEnchantmentValuesUpdate, SocketedGemValuesUpdate, UpdateObject,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::{
    BattlePetSessionHostLikeCpp, ItemSessionHostLikeCpp, battle_pet_species_by_spell_like_cpp,
    battle_pet_try_add_pet_durable_like_cpp, can_use_current_bank_with_access_like_cpp,
};

mod socket_gems;
pub use socket_gems::handle_socket_gems_like_cpp;

use socket_gems::consume_single_inventory_item_like_cpp;

/// C++ `ItemSpelltriggerType::ITEM_SPELLTRIGGER_ON_LEARN` (`ItemTemplate.h`).
const ITEM_SPELLTRIGGER_ON_LEARN_LIKE_CPP: i8 = 6;
/// Default WotLK BattlePet breed/quality when rolling from a critter item.
const DEFAULT_CRITTER_BREED_LIKE_CPP: u16 = 3;
const DEFAULT_CRITTER_QUALITY_LIKE_CPP: u8 = 0;

/// C++ `WorldSession::HandleWrapItem` (`ItemHandler.cpp:867-887`):
/// maps wrapper paper entry ID to wrapped gift box entry ID.
#[inline]
const fn wrapped_gift_entry_for_wrapper_like_cpp(wrapper_entry: u32) -> u32 {
    match wrapper_entry {
        5042 => 5043,
        5048 => 5044,
        17303 => 17302,
        17304 => 17305,
        17307 => 17308,
        21830 => 21831,
        other => other,
    }
}

fn item_create_data_from_item(item: &Item, owner_guid: ObjectGuid) -> ItemCreateData {
    let mut enchantments = [ItemEnchantmentValuesUpdate::default(); 13];
    for (dst, src) in enchantments.iter_mut().zip(item.data().enchantments.iter()) {
        *dst = ItemEnchantmentValuesUpdate {
            item_enchantment_mask: 0,
            id: src.id,
            duration: src.duration,
            charges: src.charges,
            field_a: src.field_a,
            field_b: src.field_b,
        };
    }
    let gems = item
        .data()
        .gems
        .iter()
        .map(|g| {
            let mut bonus_list_ids = [0u16; 16];
            for (dst_b, &src_b) in bonus_list_ids.iter_mut().zip(g.bonus_list_ids.iter()) {
                *dst_b = src_b;
            }
            SocketedGemValuesUpdate {
                socketed_gem_mask: 0,
                item_id: g.item_id,
                bonus_list_ids,
                context: g.context,
            }
        })
        .collect();
    ItemCreateData {
        item_guid: item.object().guid(),
        entry_id: item.object().entry() as i32,
        owner_guid,
        contained_in: item.data().contained_in,
        stack_count: item.count(),
        dynamic_flags: item.item_flags_bits(),
        durability: item.data().durability,
        max_durability: item.data().max_durability,
        random_properties_seed: item.data().property_seed,
        random_properties_id: item.data().random_properties_id,
        enchantments,
        gems,
        context: u8::try_from(item.data().context).unwrap_or(0),
        container_slots: 0,
        container_item_guids: [ObjectGuid::EMPTY; 36],
    }
}

/// `CMSG_SPLIT_ITEM` (`0x399C`, `ItemHandler.cpp:33-67`, `Player::SplitItem` `Player.cpp:12155-12265`).
pub fn handle_split_item_like_cpp<H: ItemSessionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    mut pkt: WorldPacket,
) {
    let req = match SplitItem::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!("SplitItem parse failed: {error}");
            return;
        }
    };
    if !req.inv.items.is_empty() {
        warn!(
            count = req.inv.items.len(),
            "HandleSplitItemOpcode - Invalid ItemCount"
        );
        return;
    }
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    let src_pos = make_item_pos(req.from_pack_slot, req.from_slot);
    let dst_pos = make_item_pos(req.to_pack_slot, req.to_slot);
    if src_pos == dst_pos {
        return;
    }
    let Ok(count) = u32::try_from(req.quantity) else {
        return;
    };
    if count == 0 {
        return;
    }
    if !({
        let (state, hub) = host.split_inventory_ref();
        state.is_valid_inventory_pos_like_cpp(hub, req.from_pack_slot, req.from_slot, true)
    }) {
        host.core()
            .send_equip_error(InventoryResult::ItemNotFound, None, None, 0, 0);
        return;
    }
    if !({
        let (state, hub) = host.split_inventory_ref();
        state.is_valid_inventory_pos_like_cpp(hub, req.to_pack_slot, req.to_slot, false)
    }) {
        host.core()
            .send_equip_error(InventoryResult::WrongSlot, None, None, 0, 0);
        return;
    }
    if (is_bank_pos(req.from_pack_slot, req.from_slot)
        || is_bank_pos(req.to_pack_slot, req.to_slot))
        && !can_use_current_bank_with_access_like_cpp(
            host.interaction(),
            &host.hub_ref().trainer_npc_interaction_access_like_cpp(),
            &host.core().owned_inventory_access_like_cpp(),
        )
    {
        return;
    }

    let Some(src_inv) = ({
        let (state, hub) = host.split_inventory_ref();
        state.get_inventory_item_by_pos(hub, req.from_pack_slot, req.from_slot)
    }) else {
        host.core()
            .send_equip_error(InventoryResult::ItemNotFound, None, None, 0, 0);
        return;
    };
    let Some(src_obj) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_item_object_like_cpp(hub, src_inv.guid)
    }) else {
        host.core().send_equip_error(
            InventoryResult::ItemNotFound,
            Some(src_inv.guid),
            None,
            0,
            0,
        );
        return;
    };
    if src_obj.loot_generated() || src_obj.count() == count {
        host.core()
            .send_equip_error(InventoryResult::SplitFailed, Some(src_inv.guid), None, 0, 0);
        return;
    }
    if src_obj.count() < count {
        host.core().send_equip_error(
            InventoryResult::TooFewToSplit,
            Some(src_inv.guid),
            None,
            0,
            0,
        );
        return;
    }

    // Resolve destination (handle autostore NULL_BAG/NULL_SLOT).
    let (dst_bag, dst_slot) = if req.to_pack_slot == NULL_BAG || req.to_slot == NULL_SLOT {
        let empty = {
            let (state, hub) = host.split_inventory_ref();
            state
                .represented_empty_inventory_positions_like_cpp(hub)
                .and_then(|v| v.into_iter().next())
        };
        let Some(pos) = empty else {
            host.core()
                .send_equip_error(InventoryResult::InvFull, Some(src_inv.guid), None, 0, 0);
            return;
        };
        pos
    } else {
        (req.to_pack_slot, req.to_slot)
    };

    let map_id = host.core().player_map_id_like_cpp();
    let new_src_count = src_obj.count() - count;

    // Check if destination already holds an item -> merge branch.
    let existing_dst = {
        let (state, hub) = host.split_inventory_ref();
        state.get_inventory_item_by_pos(hub, dst_bag, dst_slot)
    };
    if let Some(dst_inv) = existing_dst {
        let Some(dst_obj) = ({
            let (state, hub) = host.split_inventory_ref();
            state.resolved_inventory_item_object_like_cpp(hub, dst_inv.guid)
        }) else {
            host.core().send_equip_error(
                InventoryResult::ItemNotFound,
                Some(src_inv.guid),
                Some(dst_inv.guid),
                0,
                0,
            );
            return;
        };
        let max_stack = host
            .hub_ref()
            .catalogs
            .items
            .stats_store
            .as_deref()
            .and_then(|s| s.sparse_template(src_inv.entry_id))
            .map_or(1, |t| t.max_stack_size());
        let Some(new_dst_count) = dst_obj.count().checked_add(count) else {
            host.core().send_equip_error(
                InventoryResult::CantStack,
                Some(src_inv.guid),
                Some(dst_inv.guid),
                0,
                0,
            );
            return;
        };
        if dst_inv.entry_id != src_inv.entry_id
            || dst_obj.is_wrapped()
            || dst_obj.loot_generated()
            || new_dst_count > max_stack
        {
            host.core().send_equip_error(
                InventoryResult::CantStack,
                Some(src_inv.guid),
                Some(dst_inv.guid),
                0,
                0,
            );
            return;
        }
        {
            let (state, mut hub) = host.split_inventory_mut();
            let _ = state.apply_inventory_item_object_updates_like_cpp(
                &mut hub,
                src_inv.guid,
                &[
                    ItemObjectUpdateLikeCpp::SetCount(new_src_count),
                    ItemObjectUpdateLikeCpp::SetState(ItemUpdateState::Changed),
                ],
            );
            let _ = state.apply_inventory_item_object_updates_like_cpp(
                &mut hub,
                dst_inv.guid,
                &[
                    ItemObjectUpdateLikeCpp::SetCount(new_dst_count),
                    ItemObjectUpdateLikeCpp::SetState(ItemUpdateState::Changed),
                ],
            );
        }
        host.send_packet(&UpdateObject::item_stack_count_update(
            src_inv.guid,
            map_id,
            new_src_count,
        ));
        host.send_packet(&UpdateObject::item_stack_count_update(
            dst_inv.guid,
            map_id,
            new_dst_count,
        ));
        return;
    }

    // Empty destination slot -> clone item with fresh ObjectGuid and store it.
    let container_guid = if dst_bag == INVENTORY_SLOT_BAG_0 {
        ObjectGuid::EMPTY
    } else {
        let Some(bag_inv) = ({
            let (state, hub) = host.split_inventory_ref();
            state.get_inventory_item_by_pos(hub, INVENTORY_SLOT_BAG_0, dst_bag)
        }) else {
            host.core().send_equip_error(
                InventoryResult::WrongSlot,
                Some(src_inv.guid),
                None,
                0,
                0,
            );
            return;
        };
        bag_inv.guid
    };

    let new_counter = item_guid_generator.generate();
    let new_guid = ObjectGuid::create_item(player_guid.realm_id(), new_counter);
    let mut cloned = src_obj.clone_item_for_store(new_guid, Some(player_guid), count);
    cloned.set_slot(dst_slot);
    if container_guid.is_empty() {
        cloned.set_contained_in(player_guid);
        cloned.set_container_guid(ObjectGuid::EMPTY);
    } else {
        cloned.set_contained_in(container_guid);
        cloned.set_container_guid_and_slot(container_guid, dst_bag);
    }
    let _ = cloned.set_state(ItemUpdateState::New);
    let create_data = item_create_data_from_item(&cloned, player_guid);

    {
        let (state, mut hub) = host.split_inventory_mut();
        let _ = state.apply_inventory_item_object_updates_like_cpp(
            &mut hub,
            src_inv.guid,
            &[
                ItemObjectUpdateLikeCpp::SetCount(new_src_count),
                ItemObjectUpdateLikeCpp::SetState(ItemUpdateState::Changed),
            ],
        );
        let _ = state.insert_inventory_item_object(&mut hub, cloned);
        if dst_bag == INVENTORY_SLOT_BAG_0 {
            let _ = state.insert_inventory_item_like_cpp(
                &mut hub,
                dst_slot,
                PlayerInventoryItem {
                    guid: new_guid,
                    db_guid: new_counter as u64,
                    entry_id: src_inv.entry_id,
                    inventory_type: src_inv.inventory_type,
                },
            );
        }
    }

    host.send_packet(&UpdateObject::item_stack_count_update(
        src_inv.guid,
        map_id,
        new_src_count,
    ));
    host.send_packet(&UpdateObject::create_items(vec![create_data], map_id));
    host.publish_inventory_position_changes_like_cpp(&[(dst_bag, dst_slot)]);
}

/// `CMSG_READ_ITEM` (`0x32C7`, `ItemHandler.cpp:334-363`).
pub fn handle_read_item_like_cpp<H: ItemSessionHostLikeCpp>(host: &mut H, mut pkt: WorldPacket) {
    let req = match ReadItem::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!("ReadItem parse failed: {error}");
            return;
        }
    };
    let Some(item) = ({
        let (state, hub) = host.split_inventory_ref();
        state.get_inventory_item_by_pos(hub, req.pack_slot, req.slot)
    }) else {
        host.core()
            .send_equip_error(InventoryResult::ItemNotFound, None, None, 0, 0);
        return;
    };
    let readable = {
        let hub = host.hub_ref();
        let stats = hub.catalogs.items.stats_store.as_deref();
        if let Some(page_id) = stats.and_then(|s| s.page_id(item.entry_id)) {
            page_id != 0
        } else if stats
            .and_then(|s| s.sparse_template(item.entry_id))
            .is_some()
        {
            false
        } else {
            // Minimal synthetic fixtures without ItemSparse rows fall back to non-equip items.
            hub.catalogs
                .items
                .store
                .as_deref()
                .and_then(|s| s.get(item.entry_id))
                .is_some_and(|t| t.inventory_type <= 0)
        }
    };
    if readable {
        host.send_packet(&ReadItemResultOk { item: item.guid });
    } else {
        host.core()
            .send_equip_error(InventoryResult::ItemNotFound, None, None, 0, 0);
    }
}

/// `CMSG_REMOVE_NEW_ITEM` (`0x32DF`, `ItemHandler.cpp:1206-1220`).
pub fn handle_remove_new_item_like_cpp<H: ItemSessionHostLikeCpp>(
    host: &mut H,
    mut pkt: WorldPacket,
) {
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
    let has_new_flag = {
        let (state, hub) = host.split_inventory_ref();
        state
            .resolved_inventory_item_object_like_cpp(hub, req.item_guid)
            .is_some_and(|item| item.has_item_flag(ItemFieldFlags::NEW_ITEM))
    };
    if !has_new_flag {
        return;
    }
    let _ = {
        let (state, mut hub) = host.split_inventory_mut();
        state.apply_inventory_item_object_updates_like_cpp(
            &mut hub,
            req.item_guid,
            &[
                ItemObjectUpdateLikeCpp::RemoveItemFlag(ItemFieldFlags::NEW_ITEM),
                ItemObjectUpdateLikeCpp::SetState(ItemUpdateState::Changed),
            ],
        )
    };
    let (state, hub) = host.split_inventory_ref();
    state.send_item_dynamic_flags_values_update_like_cpp(hub, req.item_guid);
}

/// `CMSG_WRAP_ITEM` (`0x3994`, `ItemHandler.cpp:775-903`).
pub fn handle_wrap_item_like_cpp<H: ItemSessionHostLikeCpp>(host: &mut H, mut pkt: WorldPacket) {
    let req = match WrapItem::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!("WrapItem parse failed: {error}");
            return;
        }
    };
    if req.inv.items.len() != 2 {
        warn!(
            count = req.inv.items.len(),
            "HandleWrapItem - Invalid itemCount"
        );
        return;
    }
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    let (gift_bag, gift_slot) = req.inv.items[0];
    let (item_bag, item_slot) = req.inv.items[1];

    let Some(gift_inv) = ({
        let (state, hub) = host.split_inventory_ref();
        state.get_inventory_item_by_pos(hub, gift_bag, gift_slot)
    }) else {
        host.core()
            .send_equip_error(InventoryResult::ItemNotFound, None, None, 0, 0);
        return;
    };
    let is_wrapper = host
        .hub_ref()
        .catalogs
        .items
        .stats_store
        .as_deref()
        .and_then(|s| s.item_flags(gift_inv.entry_id))
        .is_some_and(|f| f.contains(ItemFlags::IS_WRAPPER));
    if !is_wrapper {
        host.core().send_equip_error(
            InventoryResult::ItemNotFound,
            Some(gift_inv.guid),
            None,
            0,
            0,
        );
        return;
    }

    let Some(target_inv) = ({
        let (state, hub) = host.split_inventory_ref();
        state.get_inventory_item_by_pos(hub, item_bag, item_slot)
    }) else {
        host.core()
            .send_equip_error(InventoryResult::ItemNotFound, None, None, 0, 0);
        return;
    };
    if target_inv.guid == gift_inv.guid {
        host.core().send_equip_error(
            InventoryResult::CantWrapWrapped,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    }
    if item_bag == INVENTORY_SLOT_BAG_0 && item_slot < wow_entities::EQUIPMENT_SLOT_END {
        host.core().send_equip_error(
            InventoryResult::CantWrapEquipped,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    }

    let Some(target_obj) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_item_object_like_cpp(hub, target_inv.guid)
    }) else {
        host.core().send_equip_error(
            InventoryResult::ItemNotFound,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    };
    if !target_obj.data().gift_creator.is_empty() || target_obj.is_wrapped() {
        host.core().send_equip_error(
            InventoryResult::CantWrapWrapped,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    }
    let (is_bag, max_stack, max_count) = {
        let hub = host.hub_ref();
        let sparse = hub
            .catalogs
            .items
            .stats_store
            .as_deref()
            .and_then(|s| s.sparse_template(target_inv.entry_id));
        let is_bag = sparse.is_some_and(|t| t.container_slots > 0)
            || hub
                .catalogs
                .items
                .store
                .as_deref()
                .and_then(|s| s.get(target_inv.entry_id))
                .is_some_and(|t| t.inventory_type == wow_constants::InventoryType::Bag as i8);
        let max_stack = sparse.map_or(1, |t| t.max_stack_size());
        let max_count = sparse.map_or(0, |t| t.max_count);
        (is_bag, max_stack, max_count)
    };
    if is_bag {
        host.core().send_equip_error(
            InventoryResult::CantWrapBags,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    }
    if target_obj.is_soul_bound() {
        host.core().send_equip_error(
            InventoryResult::CantWrapBound,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    }
    if max_stack != 1 {
        host.core().send_equip_error(
            InventoryResult::CantWrapStackable,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    }
    if max_count > 0 {
        host.core().send_equip_error(
            InventoryResult::CantWrapUnique,
            Some(target_inv.guid),
            None,
            0,
            0,
        );
        return;
    }

    let wrapped_entry = wrapped_gift_entry_for_wrapper_like_cpp(gift_inv.entry_id);
    let _ = {
        let (state, mut hub) = host.split_inventory_mut();
        let ok = state.apply_inventory_item_object_updates_like_cpp(
            &mut hub,
            target_inv.guid,
            &[
                ItemObjectUpdateLikeCpp::SetEntry(wrapped_entry),
                ItemObjectUpdateLikeCpp::SetGiftCreator(player_guid),
                ItemObjectUpdateLikeCpp::ReplaceAllItemFlags(ItemFieldFlags::WRAPPED),
                ItemObjectUpdateLikeCpp::SetState(ItemUpdateState::Changed),
            ],
        );
        if item_bag == INVENTORY_SLOT_BAG_0 {
            let _ = state.mutate_player_inventory_runtime_like_cpp(&mut hub, |rt| {
                rt.update_slot_item_metadata_like_cpp(
                    item_slot,
                    target_inv.guid,
                    wrapped_entry,
                    Some(0),
                )
            });
        }
        ok
    };

    // Publish wrapped target item (`entry`, `gift_creator`, `WRAPPED` flag) and consume 1 wrapper.
    if let Some(updated_item) = {
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_item_object_like_cpp(hub, target_inv.guid)
    } {
        let mut obj_mask = wow_entities::UpdateMask::new(wow_entities::OBJECT_DATA_BITS);
        obj_mask.set(wow_entities::OBJECT_DATA_ENTRY_ID_BIT);
        let mut item_mask = wow_entities::UpdateMask::new(wow_entities::ITEM_DATA_BITS);
        item_mask.set(wow_entities::ITEM_DATA_PARENT_BIT);
        item_mask.set(wow_entities::ITEM_DATA_GIFT_CREATOR_BIT);
        item_mask.set(wow_entities::ITEM_DATA_DYNAMIC_FLAGS_BIT);
        let values = wow_entities::ItemValuesUpdate {
            changed_object_type_mask: (1 << wow_entities::TYPEID_OBJECT)
                | (1 << wow_entities::TYPEID_ITEM),
            object_data: Some(wow_entities::ObjectDataUpdate {
                mask: obj_mask,
                values: wow_entities::ObjectDataValues {
                    entry_id: updated_item.object().entry() as i32,
                    dynamic_flags: updated_item.object().dynamic_flags(),
                    scale: updated_item.object().scale(),
                },
            }),
            item_data: Some(wow_entities::ItemDataUpdate {
                mask: item_mask,
                values: updated_item.data().clone(),
            }),
        };
        let _ = host
            .core()
            .packet_publication_access_like_cpp()
            .publish_item_values_update_like_cpp(target_inv.guid, &values);
    }
    consume_single_inventory_item_like_cpp(host, gift_bag, gift_slot, gift_inv.guid);
}

/// `CMSG_USE_CRITTER_ITEM` (`0x3241`, `ItemHandler.cpp:1166-1183`).
pub async fn handle_use_critter_item_like_cpp<
    H: ItemSessionHostLikeCpp + BattlePetSessionHostLikeCpp,
>(
    host: &mut H,
    mut pkt: WorldPacket,
) {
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
    let Some((bag, slot, item)) = ({
        let (state, hub) = host.split_inventory_ref();
        state.get_inventory_item_by_guid_like_cpp(hub, req.item_guid)
    }) else {
        return;
    };

    // C++ `ItemHandler.cpp:1172-1180`: iterate `ITEM_SPELLTRIGGER_ON_LEARN` item effects and
    // add each matching `BattlePetSpecies` to the account BattlePet journal.
    let learn_spell_ids: Vec<i32> = host
        .hub_ref()
        .catalogs
        .items
        .effect_store
        .as_deref()
        .map(|store| {
            store
                .item_effects_for_item_id_like_cpp(item.entry_id)
                .into_iter()
                .filter(|eff| eff.trigger_type == ITEM_SPELLTRIGGER_ON_LEARN_LIKE_CPP)
                .map(|eff| eff.spell_id)
                .collect()
        })
        .unwrap_or_default();

    let mut matched_species = Vec::new();
    for spell_id in learn_spell_ids {
        if let Some(species) = battle_pet_species_by_spell_like_cpp(host, spell_id) {
            matched_species.push(species);
        }
    }

    if !matched_species.is_empty() {
        if let Some((owner, lease_id)) = crate::battle_pet_account_owner_lease_like_cpp(host) {
            let _ = owner.try_acquire_lease_like_cpp(lease_id).await;
        }
        let base_key = req.item_guid.to_raw_bytes();
        for (idx, species) in matched_species.into_iter().enumerate() {
            let mut req_key = base_key;
            req_key[0] ^= idx as u8;
            let _ = battle_pet_try_add_pet_durable_like_cpp(
                host,
                req_key,
                species.id,
                species.creature_id.max(0) as u32,
                DEFAULT_CRITTER_BREED_LIKE_CPP,
                DEFAULT_CRITTER_QUALITY_LIKE_CPP,
                1,
            )
            .await;
        }
    }

    // C++ `ItemHandler.cpp:1182`: `_player->DestroyItem(item->GetBagSlot(), item->GetSlot(), true)`.
    let map_id = host.core().player_map_id_like_cpp();
    let _ = host.apply_committed_inventory_item_removal_like_cpp(bag, slot, item.guid);
    host.send_packet(&UpdateObject::destroy_objects(vec![item.guid], map_id));
    host.publish_inventory_position_changes_like_cpp(&[(bag, slot)]);
}
