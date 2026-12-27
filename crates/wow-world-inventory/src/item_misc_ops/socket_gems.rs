// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Real C++ 3.4.3 `WorldSession::HandleSocketGems` (`ItemHandler.cpp:905-1098`,
//! `Item.cpp:1170-1203`, `ItemTemplate.cpp:24-32`).

use tracing::warn;
use wow_constants::item::EnchantmentSlot;
use wow_constants::{InventoryResult, ItemFlags, ItemUpdateState};
use wow_core::ObjectGuid;
use wow_entities::{
    ApplyEnchantmentArgs, EQUIPMENT_SLOT_END, INVENTORY_SLOT_BAG_0, ITEM_DATA_BITS,
    ITEM_DATA_DYNAMIC_FLAGS_BIT, ITEM_DATA_ENCHANTMENT_FIRST_BIT, ITEM_DATA_ENCHANTMENT_PARENT_BIT,
    ITEM_DATA_GEMS_BIT, ITEM_DATA_PARENT_BIT, ItemDataUpdate, ItemObjectUpdateLikeCpp,
    ItemValuesUpdate, PlayerInventoryItem, SocketedGem, TYPEID_ITEM, UpdateMask,
};
use wow_packet::packets::item_extra::{SocketGems, SocketGemsSuccess};
use wow_packet::packets::update::UpdateObject;
use wow_packet::{ClientPacket, WorldPacket};

use crate::ItemSessionHostLikeCpp;

const MAX_GEM_SOCKETS: usize = 3;
const SOCKET_COLOR_META: i32 = 0x01;
const SOCKET_COLOR_RED: i32 = 0x02;
const SOCKET_COLOR_YELLOW: i32 = 0x04;
const SOCKET_COLOR_BLUE: i32 = 0x08;
const SOCKET_COLOR_PRISMATIC: i32 = SOCKET_COLOR_RED | SOCKET_COLOR_YELLOW | SOCKET_COLOR_BLUE;

const SOCKET_ENCHANTMENT_SLOTS: [EnchantmentSlot; MAX_GEM_SOCKETS] = [
    EnchantmentSlot::EnhancementSocket,
    EnchantmentSlot::EnhancementSocket2,
    EnchantmentSlot::EnhancementSocket3,
];

/// C++ `SocketColorToGemTypeMask[6]` (`ItemTemplate.cpp:24-32`).
#[inline]
const fn socket_color_to_gem_type_mask(color: u8) -> i32 {
    match color {
        1 => SOCKET_COLOR_META,
        2 => SOCKET_COLOR_RED,
        3 => SOCKET_COLOR_YELLOW,
        4 => SOCKET_COLOR_BLUE,
        5 => SOCKET_COLOR_PRISMATIC,
        _ => 0,
    }
}

/// C++ `Item::HasAllSocketsFilledWithMatchingColors` (`Item.cpp:1170-1203`).
fn has_all_sockets_filled_with_matching_colors_like_cpp(
    socket_types: [u8; MAX_GEM_SOCKETS],
    gems: &[SocketedGem],
    item_stats_store: Option<&wow_data::ItemStatsStore>,
    gem_properties_store: Option<&wow_data::GemPropertiesStore>,
) -> bool {
    let gem_slots = socket_types.iter().filter(|&&c| c != 0).count();
    if gem_slots == 0 || gem_slots > gems.len() {
        return false;
    }
    for (slot_idx, gem) in gems.iter().take(MAX_GEM_SOCKETS).enumerate() {
        let color = socket_types[slot_idx];
        if color == 0 {
            continue;
        }
        let Ok(gem_item_id) = u32::try_from(gem.item_id) else {
            return false;
        };
        if gem_item_id == 0 {
            return false;
        }
        let gem_color = item_stats_store
            .and_then(|s| s.gem_properties(gem_item_id))
            .and_then(|gp_id| gem_properties_store?.get(u32::from(gp_id)))
            .map_or(0, |gp| gp.gem_type);
        if (gem_color & socket_color_to_gem_type_mask(color)) == 0 {
            return false;
        }
    }
    true
}

/// Consume 1 unit of a gem stack from inventory (decrement or remove) and publish `UpdateObject`.
pub(super) fn consume_single_inventory_item_like_cpp<H: ItemSessionHostLikeCpp>(
    host: &mut H,
    bag: u8,
    slot: u8,
    item_guid: ObjectGuid,
) {
    let current_count = {
        let (state, hub) = host.split_inventory_ref();
        state
            .resolved_inventory_item_object_like_cpp(hub, item_guid)
            .map_or(1, |obj| obj.count())
    };
    let map_id = host.core().player_map_id_like_cpp();
    if current_count > 1 {
        let new_count = current_count - 1;
        let _ = {
            let (state, mut hub) = host.split_inventory_mut();
            state.apply_inventory_item_object_updates_like_cpp(
                &mut hub,
                item_guid,
                &[
                    ItemObjectUpdateLikeCpp::SetCount(new_count),
                    ItemObjectUpdateLikeCpp::SetState(ItemUpdateState::Changed),
                ],
            )
        };
        host.send_packet(&UpdateObject::item_stack_count_update(
            item_guid, map_id, new_count,
        ));
    } else {
        let _ = host.apply_committed_inventory_item_removal_like_cpp(bag, slot, item_guid);
        host.send_packet(&UpdateObject::destroy_objects(vec![item_guid], map_id));
        host.publish_inventory_position_changes_like_cpp(&[(bag, slot)]);
    }
}

/// `CMSG_SOCKET_GEMS` (`0x34EB`, `ItemHandler.cpp:905-1098`).
pub fn handle_socket_gems_like_cpp<H: ItemSessionHostLikeCpp>(host: &mut H, mut pkt: WorldPacket) {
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

    // C++ `ItemHandler.cpp:910-913`: reject duplicate non-empty gem GUIDs.
    let g = req.gem_items;
    if (!g[0].is_empty() && (g[0] == g[1] || g[0] == g[2])) || (!g[1].is_empty() && g[1] == g[2]) {
        return;
    }

    let Some((target_bag, target_slot, target_inv_item)) = ({
        let (state, hub) = host.split_inventory_ref();
        state.get_inventory_item_by_guid_like_cpp(hub, req.item_guid)
    }) else {
        return;
    };
    let Some(target_obj) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_item_object_like_cpp(hub, req.item_guid)
    }) else {
        return;
    };
    let target_is_equipped = target_bag == INVENTORY_SLOT_BAG_0 && target_slot < EQUIPMENT_SLOT_END;

    // Resolve each requested gem item & its DB2 GemProperties entry.
    let mut gems: [Option<(u8, u8, PlayerInventoryItem, i32)>; MAX_GEM_SOCKETS] =
        [None, None, None];
    let mut gem_props: [Option<wow_data::GemPropertiesEntry>; MAX_GEM_SOCKETS] = [None, None, None];
    let mut any_gem = false;

    for i in 0..MAX_GEM_SOCKETS {
        let gem_guid = req.gem_items[i];
        if gem_guid.is_empty() {
            continue;
        }
        if gem_guid == req.item_guid {
            return;
        }
        let Some((g_bag, g_slot, g_item)) = ({
            let (state, hub) = host.split_inventory_ref();
            state.get_inventory_item_by_guid_like_cpp(hub, gem_guid)
        }) else {
            return;
        };
        let g_context = {
            let (state, hub) = host.split_inventory_ref();
            state
                .resolved_inventory_item_object_like_cpp(hub, gem_guid)
                .map_or(0, |obj| obj.data().context)
        };
        let gp = {
            let hub = host.hub_ref();
            let stats = hub.catalogs.items.stats_store.as_deref();
            let gp_store = hub.catalogs.gem_properties_store.as_deref();
            stats
                .and_then(|s| s.gem_properties(g_item.entry_id))
                .and_then(|gp_id| gp_store?.get(u32::from(gp_id)))
                .cloned()
        };
        gems[i] = Some((g_bag, g_slot, g_item, g_context));
        gem_props[i] = gp;
        any_gem = true;
    }
    if !any_gem {
        return;
    }

    let (socket_types, socket_bonus, has_prismatic) = {
        let hub = host.hub_ref();
        let stats = hub.catalogs.items.stats_store.as_deref();
        let types = stats
            .and_then(|s| s.socket_template(target_inv_item.entry_id))
            .map_or([0u8; MAX_GEM_SOCKETS], |t| t.socket_types);
        let bonus = stats
            .and_then(|s| s.socket_bonus(target_inv_item.entry_id))
            .unwrap_or(0);
        let prismatic =
            target_obj.data().enchantments[EnchantmentSlot::EnhancementSocketPrismatic as usize].id
                != 0;
        (types, bonus, prismatic)
    };

    // C++ `ItemHandler.cpp:948-976`: socket existence (incl. first prismatic) & color match.
    let first_prismatic = socket_types
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(MAX_GEM_SOCKETS);
    let has_gem_store = host.hub_ref().catalogs.gem_properties_store.is_some();
    for i in 0..MAX_GEM_SOCKETS {
        if gems[i].is_none() {
            continue;
        }
        let Some(ref gp) = gem_props[i] else {
            if has_gem_store {
                return;
            }
            continue;
        };
        let base_color = socket_types[i];
        let effective_color = if base_color != 0 {
            base_color
        } else if has_prismatic && i == first_prismatic {
            5 // SOCKET_COLOR_PRISMATIC
        } else {
            return;
        };
        let socket_mask = socket_color_to_gem_type_mask(effective_color);
        if socket_mask != gp.gem_type
            && ((socket_mask & SOCKET_COLOR_PRISMATIC) == 0
                || (gp.gem_type & SOCKET_COLOR_PRISMATIC) == 0)
        {
            return;
        }
    }

    // C++ `ItemHandler.cpp:978-1055`: UNIQUE_EQUIPPABLE & ItemLimitCategory validation.
    let old_gems = target_obj.data().gems.clone();
    {
        let hub = host.hub_ref();
        let stats = hub.catalogs.items.stats_store.as_deref();
        let limit_store = hub.catalogs.items.limit_category_store.as_deref();

        for i in 0..MAX_GEM_SOCKETS {
            let Some((_, _, ref gem_i, _)) = gems[i] else {
                continue;
            };
            let gem_flags = stats
                .and_then(|s| s.item_flags(gem_i.entry_id))
                .unwrap_or(ItemFlags::empty());

            if gem_flags.contains(ItemFlags::UNIQUE_EQUIPPABLE) {
                for j in 0..MAX_GEM_SOCKETS {
                    if i == j {
                        continue;
                    }
                    let other_entry = if let Some((_, _, ref gem_j, _)) = gems[j] {
                        Some(gem_j.entry_id)
                    } else {
                        old_gems
                            .get(j)
                            .and_then(|og| u32::try_from(og.item_id).ok())
                    };
                    if other_entry == Some(gem_i.entry_id) {
                        host.core().send_equip_error(
                            InventoryResult::ItemUniqueEquippableSocketed,
                            Some(req.item_guid),
                            None,
                            0,
                            0,
                        );
                        return;
                    }
                }
            }

            let limit_cat = stats
                .and_then(|s| s.sparse_template(gem_i.entry_id))
                .map_or(0, |t| t.limit_category);
            if limit_cat != 0
                && let Some(limit_entry) = limit_store.and_then(|s| s.get(u32::from(limit_cat)))
            {
                let mut count_on_target: u32 = 0;
                for j in 0..MAX_GEM_SOCKETS {
                    let entry_j = if let Some((_, _, ref gem_j, _)) = gems[j] {
                        Some(gem_j.entry_id)
                    } else {
                        old_gems
                            .get(j)
                            .and_then(|og| u32::try_from(og.item_id).ok())
                    };
                    if let Some(ej) = entry_j
                        && stats
                            .and_then(|s| s.sparse_template(ej))
                            .is_some_and(|t| t.limit_category == limit_cat)
                    {
                        count_on_target += 1;
                    }
                }
                if count_on_target > u32::from(limit_entry.quantity) {
                    host.core().send_equip_error(
                        InventoryResult::ItemUniqueEquippableSocketed,
                        Some(req.item_guid),
                        None,
                        0,
                        0,
                    );
                    return;
                }
            }

            // If target item is equipped, enforce unique-equippable / limit-category across
            // all other equipped items (`ItemHandler.cpp:1047-1054`).
            if target_is_equipped
                && (gem_flags.contains(ItemFlags::UNIQUE_EQUIPPABLE) || limit_cat != 0)
            {
                let (state, hub) = host.split_inventory_ref();
                let mut equipped_cat_count = 0u32;
                for eq_slot in 0..EQUIPMENT_SLOT_END {
                    if eq_slot == target_slot {
                        continue;
                    }
                    let Some(eq_inv) =
                        state.get_inventory_item_by_pos(hub, INVENTORY_SLOT_BAG_0, eq_slot)
                    else {
                        continue;
                    };
                    let Some(eq_obj) =
                        state.resolved_inventory_item_object_like_cpp(hub, eq_inv.guid)
                    else {
                        continue;
                    };
                    for eq_gem in &eq_obj.data().gems {
                        let Ok(eq_gem_id) = u32::try_from(eq_gem.item_id) else {
                            continue;
                        };
                        if gem_flags.contains(ItemFlags::UNIQUE_EQUIPPABLE)
                            && eq_gem_id == gem_i.entry_id
                        {
                            host.core().send_equip_error(
                                InventoryResult::ItemUniqueEquippableSocketed,
                                Some(req.item_guid),
                                None,
                                0,
                                0,
                            );
                            return;
                        }
                        if limit_cat != 0
                            && stats
                                .and_then(|s| s.sparse_template(eq_gem_id))
                                .is_some_and(|t| t.limit_category == limit_cat)
                        {
                            equipped_cat_count += 1;
                        }
                    }
                }
                if limit_cat != 0
                    && let Some(limit_entry) = limit_store.and_then(|s| s.get(u32::from(limit_cat)))
                    && equipped_cat_count.saturating_add(1) > u32::from(limit_entry.quantity)
                {
                    host.core().send_equip_error(
                        InventoryResult::ItemUniqueEquippableSocketed,
                        Some(req.item_guid),
                        None,
                        0,
                        0,
                    );
                    return;
                }
            }
        }
    }

    let had_socket_bonus_active = {
        let hub = host.hub_ref();
        has_all_sockets_filled_with_matching_colors_like_cpp(
            socket_types,
            &old_gems,
            hub.catalogs.items.stats_store.as_deref(),
            hub.catalogs.gem_properties_store.as_deref(),
        )
    };

    // C++ `ItemHandler.cpp:1062-1064`: remove existing socket enchantments before mutating gems.
    for slot in SOCKET_ENCHANTMENT_SLOTS {
        let (state, mut hub) = host.split_inventory_mut();
        let _ = state.apply_current_player_item_enchantment_plan_like_cpp(
            &mut hub,
            req.item_guid,
            slot,
            ApplyEnchantmentArgs::remove(),
        );
    }

    // Build updated gems array & enchantment updates, consuming 1 unit of each socketed gem.
    let mut new_gems = old_gems;
    let needed_len = gems
        .iter()
        .enumerate()
        .filter_map(|(idx, g)| g.as_ref().map(|_| idx + 1))
        .max()
        .unwrap_or(0)
        .max(new_gems.len());
    if new_gems.len() < needed_len {
        new_gems.resize_with(needed_len, SocketedGem::default);
    }

    let mut updates = Vec::new();
    let mut changed_ench_slots = Vec::new();
    let mut to_consume = Vec::new();
    for i in 0..MAX_GEM_SOCKETS {
        if let Some((g_bag, g_slot, ref g_item, g_context)) = gems[i] {
            new_gems[i] = SocketedGem {
                item_id: g_item.entry_id as i32,
                bonus_list_ids: Vec::new(),
                context: u8::try_from(g_context).unwrap_or(0),
            };
            if let Some(ref gp) = gem_props[i]
                && gp.enchant_id != 0
            {
                let ench_slot = SOCKET_ENCHANTMENT_SLOTS[i];
                updates.push(ItemObjectUpdateLikeCpp::SetEnchantment {
                    slot: ench_slot,
                    id: i32::from(gp.enchant_id),
                    duration: 0,
                    charges: 0,
                });
                changed_ench_slots.push(ench_slot);
            }
            to_consume.push((g_bag, g_slot, g_item.guid));
        }
    }
    updates.push(ItemObjectUpdateLikeCpp::SetGems(new_gems.clone()));
    updates.push(ItemObjectUpdateLikeCpp::ClearSoulboundTradeable);
    updates.push(ItemObjectUpdateLikeCpp::SetState(ItemUpdateState::Changed));

    let _ = {
        let (state, mut hub) = host.split_inventory_mut();
        state.apply_inventory_item_object_updates_like_cpp(&mut hub, req.item_guid, &updates)
    };

    for (g_bag, g_slot, g_guid) in to_consume {
        consume_single_inventory_item_like_cpp(host, g_bag, g_slot, g_guid);
    }

    // C++ `ItemHandler.cpp:1080-1090`: re-apply socket enchantments and toggle socket bonus.
    for slot in SOCKET_ENCHANTMENT_SLOTS {
        let (state, mut hub) = host.split_inventory_mut();
        let _ = state.apply_current_player_item_enchantment_plan_like_cpp(
            &mut hub,
            req.item_guid,
            slot,
            ApplyEnchantmentArgs::apply(),
        );
    }

    let socket_bonus_now = {
        let hub = host.hub_ref();
        has_all_sockets_filled_with_matching_colors_like_cpp(
            socket_types,
            &new_gems,
            hub.catalogs.items.stats_store.as_deref(),
            hub.catalogs.gem_properties_store.as_deref(),
        )
    };
    if had_socket_bonus_active != socket_bonus_now {
        {
            let (state, mut hub) = host.split_inventory_mut();
            let _ = state.apply_current_player_item_enchantment_plan_like_cpp(
                &mut hub,
                req.item_guid,
                EnchantmentSlot::EnhancementSocketBonus,
                ApplyEnchantmentArgs::remove(),
            );
            let bonus_id = if socket_bonus_now {
                i32::from(socket_bonus)
            } else {
                0
            };
            let _ = state.apply_inventory_item_object_updates_like_cpp(
                &mut hub,
                req.item_guid,
                &[ItemObjectUpdateLikeCpp::SetEnchantment {
                    slot: EnchantmentSlot::EnhancementSocketBonus,
                    id: bonus_id,
                    duration: 0,
                    charges: 0,
                }],
            );
            let _ = state.apply_current_player_item_enchantment_plan_like_cpp(
                &mut hub,
                req.item_guid,
                EnchantmentSlot::EnhancementSocketBonus,
                ApplyEnchantmentArgs::apply(),
            );
        }
        changed_ench_slots.push(EnchantmentSlot::EnhancementSocketBonus);
    }

    // Publish updated gems, enchantments & flags for target item.
    if let Some(updated_item) = {
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_item_object_like_cpp(hub, req.item_guid)
    } {
        let mut mask = UpdateMask::new(ITEM_DATA_BITS);
        mask.set(ITEM_DATA_PARENT_BIT);
        mask.set(ITEM_DATA_GEMS_BIT);
        mask.set(ITEM_DATA_DYNAMIC_FLAGS_BIT);
        if !changed_ench_slots.is_empty() {
            mask.set(ITEM_DATA_ENCHANTMENT_PARENT_BIT);
            for slot in &changed_ench_slots {
                mask.set(ITEM_DATA_ENCHANTMENT_FIRST_BIT + *slot as usize);
            }
        }
        let values = ItemValuesUpdate {
            changed_object_type_mask: 1 << TYPEID_ITEM,
            object_data: None,
            item_data: Some(ItemDataUpdate {
                mask,
                values: updated_item.data().clone(),
            }),
        };
        let _ = host
            .core()
            .packet_publication_access_like_cpp()
            .publish_item_values_update_like_cpp(req.item_guid, &values);
    }

    if target_is_equipped {
        crate::send_represented_item_bonus_player_stat_update_like_cpp(host);
    }
    host.send_packet(&SocketGemsSuccess {
        item: req.item_guid,
    });
}
