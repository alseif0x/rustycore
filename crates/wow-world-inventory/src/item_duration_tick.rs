// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.233 live item-duration & soulbound-trade timer ticks (`Player.cpp:960-966,
//! 12883-12922`, `Item.cpp:364-381, 1535-1559`) and login offline `REAL_DURATION` (`Player.cpp:17754`).

use wow_constants::{ItemFlags, ItemUpdateState};
use wow_core::ObjectGuid;
use wow_entities::{
    EQUIPMENT_SLOT_END, INVENTORY_SLOT_BAG_0, ITEM_DATA_BITS, ITEM_DATA_DYNAMIC_FLAGS_BIT,
    ITEM_DATA_EXPIRATION_BIT, ITEM_DATA_PARENT_BIT, Item, ItemDataUpdate, ItemDurationRef,
    ItemValuesUpdate, Player, PlayerEnchantTimeUpdate, PlayerItemTimeUpdate,
    SoulboundTradeableItemRef, TYPEID_ITEM, UpdateItemDurationAction, UpdateMask, is_buyback_slot,
};
use wow_packet::packets::item::{ItemExpirePurchaseRefund, ItemTimeUpdate};
use wow_packet::packets::update::{ItemCreateData, UpdateObject};
use wow_persistence::{
    InventoryDestroyNodePersistenceLikeCpp, InventoryGraphDestroyPersistenceLikeCpp,
    PlayerInventoryPersistenceRequestLikeCpp,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemDurationTickOutcomeLikeCpp {
    pub expired_items: usize,
    pub expired_trade_timers: usize,
    pub time_updates_sent: usize,
}

struct RemovedExpiredItem {
    item_guid: ObjectGuid,
    bag: u8,
    slot: u8,
    was_refundable: bool,
}

fn advance_ms_accumulator_secs(accum_ms: &mut u32, diff_ms: u32) -> u32 {
    *accum_ms = accum_ms.saturating_add(diff_ms);
    let secs = *accum_ms / 1_000;
    *accum_ms -= secs * 1_000;
    secs
}

fn build_item_field_values_update(item: &Item, field_bit: usize) -> ItemValuesUpdate {
    let mut mask = UpdateMask::new(ITEM_DATA_BITS);
    mask.set(ITEM_DATA_PARENT_BIT);
    mask.set(field_bit);
    let values = item.data().clone();
    ItemValuesUpdate {
        changed_object_type_mask: 1 << TYPEID_ITEM,
        object_data: None,
        item_data: Some(ItemDataUpdate { mask, values }),
    }
}

fn locate_item_slot(player: &Player, guid: ObjectGuid) -> Option<(u8, u8)> {
    let rt = player.inventory_runtime_like_cpp();
    let top = rt.inventory_items().iter().find(|(_, i)| i.guid == guid);
    if let Some((&slot, _)) =
        top.or_else(|| rt.buyback_items().iter().find(|(_, i)| i.guid == guid))
    {
        return Some((INVENTORY_SLOT_BAG_0, slot));
    }
    let item = rt.item_objects().get(&guid)?;
    let is_top = item.container_guid().is_empty();
    Some((
        if is_top {
            INVENTORY_SLOT_BAG_0
        } else {
            item.bag_slot()
        },
        item.slot(),
    ))
}

fn remove_expired_item_graph(player: &mut Player, root: ObjectGuid) -> Vec<RemovedExpiredItem> {
    if !player
        .inventory_runtime_like_cpp()
        .item_objects()
        .contains_key(&root)
    {
        let mut stale = Item::default();
        stale.object_mut().create(root);
        while player.remove_item_durations(&stale) {}
        return Vec::new();
    }
    let objs = player.inventory_runtime_like_cpp().item_objects();
    let mut kids: Vec<_> = objs
        .values()
        .filter(|i| i.container_guid() == root)
        .map(|i| (i.slot(), i.object().guid()))
        .collect();
    kids.sort_by_key(|&(s, g)| (s, g.counter()));
    let mut order: Vec<ObjectGuid> = kids.into_iter().map(|(_, g)| g).collect();
    order.push(root);
    let mut out = Vec::with_capacity(order.len());
    for guid in order {
        let Some((bag, slot)) = locate_item_slot(player, guid) else {
            continue;
        };
        let rt = player.inventory_runtime_mut_like_cpp();
        let Some(mut item) = rt.remove_item_object_like_cpp(guid) else {
            continue;
        };
        let was_refundable = item.is_refundable();
        let _ = player.remove_enchantment_durations(&mut item);
        while player.remove_item_durations(&item) {}
        player.remove_tradeable_item(&item);
        if bag == INVENTORY_SLOT_BAG_0 && is_buyback_slot(slot) {
            let _ = player
                .inventory_runtime_mut_like_cpp()
                .remove_buyback_item_from_slot_like_cpp(slot);
            player.set_inv_slot(slot as usize, ObjectGuid::EMPTY);
        } else if bag == INVENTORY_SLOT_BAG_0 {
            let rt = player.inventory_runtime_mut_like_cpp();
            if rt
                .inventory_items()
                .get(&slot)
                .is_some_and(|i| i.guid == guid)
            {
                let _ = rt.remove_item_from_slot_like_cpp(slot);
            }
            if player
                .get_item_by_pos(INVENTORY_SLOT_BAG_0, slot)
                .is_none_or(|g| g == guid)
            {
                let _ = player.remove_top_level_item(slot);
            }
        } else if player.get_item_by_pos(bag, slot) == Some(guid) {
            let _ = player.remove_bag_item(bag, slot);
        }
        out.push(RemovedExpiredItem {
            item_guid: guid,
            bag,
            slot,
            was_refundable,
        });
    }
    out
}

fn plan_item_duration_step(
    player: &mut Player,
    elapsed_secs: u32,
    realtime_only: bool,
    is_real: impl Fn(u32) -> bool,
) -> (
    Vec<(ObjectGuid, Option<u8>)>,
    Vec<(ObjectGuid, u32, ItemValuesUpdate)>,
) {
    if elapsed_secs == 0 || player.item_durations().is_empty() {
        return (Vec::new(), Vec::new());
    }
    let objs = player.inventory_runtime_like_cpp().item_objects();
    let refs: Vec<_> = player
        .item_durations()
        .iter()
        .filter_map(|&g| {
            let i = objs.get(&g)?;
            let real = is_real(i.object().entry());
            Some(ItemDurationRef::new(g, i.data().expiration, real))
        })
        .collect();
    let actions = player.update_item_duration_plan(&refs, elapsed_secs, realtime_only);
    let (mut to_expire, mut time_updates) = (Vec::new(), Vec::new());
    for action in actions {
        match action {
            UpdateItemDurationAction::MissingItem { item_guid } => {
                let mut stale = Item::default();
                stale.object_mut().create(item_guid);
                while player.remove_item_durations(&stale) {}
            }
            UpdateItemDurationAction::UpdateExpiration {
                item_guid,
                expiration,
            } if !time_updates.iter().any(|(g, _, _)| *g == item_guid) => {
                let objs = player.inventory_runtime_mut_like_cpp().item_objects_mut();
                if let Some(item) = objs.get_mut(&item_guid) {
                    item.set_expiration(expiration);
                    let _ = item.set_state(ItemUpdateState::Changed);
                    let upd = build_item_field_values_update(item, ITEM_DATA_EXPIRATION_BIT);
                    time_updates.push((item_guid, expiration, upd));
                }
            }
            UpdateItemDurationAction::Expire { item_guid }
                if !to_expire.iter().any(|(g, _)| *g == item_guid) =>
            {
                let eq = locate_item_slot(player, item_guid)
                    .filter(|&(b, s)| b == INVENTORY_SLOT_BAG_0 && s < EQUIPMENT_SLOT_END)
                    .map(|(_, s)| s);
                to_expire.push((item_guid, eq));
            }
            _ => {}
        }
    }
    (to_expire, time_updates)
}

fn apply_soulbound_trade_expiry_on_player(
    player: &mut Player,
    total_played_time: u32,
) -> Vec<(ObjectGuid, ItemValuesUpdate, Option<Item>)> {
    if player.soulbound_tradeable_items().is_empty() {
        return Vec::new();
    }
    let owner = player.guid();
    let objs = player.inventory_runtime_like_cpp().item_objects();
    let refs: Vec<_> = player
        .soulbound_tradeable_items()
        .iter()
        .filter_map(|&g| {
            Some(SoulboundTradeableItemRef::from_item(
                objs.get(&g)?,
                total_played_time,
            ))
        })
        .collect();
    let mut removed = player.update_soulbound_trade_items(&refs);
    removed.sort_unstable();
    let objs = player.inventory_runtime_mut_like_cpp().item_objects_mut();
    let mut out = Vec::new();
    for guid in removed {
        let Some(item) = objs.get_mut(&guid) else {
            continue;
        };
        if item.owner_guid() != owner || !item.is_soulbound_trade_expired(total_played_time) {
            continue;
        }
        let had_flag = item.is_bop_tradeable();
        let had_guids = item.clear_soulbound_tradeable();
        if had_flag || had_guids {
            let _ = item.set_state(ItemUpdateState::Changed);
            let upd = build_item_field_values_update(item, ITEM_DATA_DYNAMIC_FLAGS_BIT);
            out.push((guid, upd, had_guids.then(|| item.clone())));
        }
    }
    out
}

/// C++ `Player::Update` (`Player.cpp:960-966`) -> `UpdateItemDuration` + `UpdateSoulboundTradeItems`.
pub fn tick_player_item_durations_and_soulbound_trade_like_cpp<
    H: crate::VendorSessionHostLikeCpp,
>(
    host: &mut H,
    diff_ms: u32,
) -> ItemDurationTickOutcomeLikeCpp {
    if diff_ms == 0 {
        return ItemDurationTickOutcomeLikeCpp::default();
    }
    let (total_played_time, _) = host.lifecycle().current_played_time_values_like_cpp();
    let (map_id, player_guid) = (host.core().player_map_id_like_cpp(), host.player_guid());
    let Some((to_expire, time_updates, mut trade_updates, defer_trade)) = ({
        let hub = host.hub_ref();
        hub.core.with_owned_player_mut_like_cpp(|player| {
            let gs = player.gameplay_state_mut();
            let elapsed =
                advance_ms_accumulator_secs(&mut gs.item_duration_accum_ms_like_cpp, diff_ms);
            let run_trade =
                advance_ms_accumulator_secs(&mut gs.soulbound_trade_accum_ms_like_cpp, diff_ms) > 0;
            let is_real = |e| {
                hub.catalogs
                    .item_template_flags(e)
                    .is_some_and(|f| f.contains(ItemFlags::REAL_DURATION))
            };
            let (to_expire, time_updates) =
                plan_item_duration_step(player, elapsed, false, is_real);
            let trade = if run_trade && to_expire.is_empty() {
                apply_soulbound_trade_expiry_on_player(player, total_played_time)
            } else {
                Vec::new()
            };
            let run_trade_after_expire = run_trade && !to_expire.is_empty();
            (to_expire, time_updates, trade, run_trade_after_expire)
        })
    }) else {
        return ItemDurationTickOutcomeLikeCpp::default();
    };

    let mut removed = Vec::new();
    if !to_expire.is_empty() {
        for &(guid, eq_slot) in &to_expire {
            if let Some(slot) = eq_slot {
                let _ = crate::record_represented_items_set_item_events_like_cpp(host, guid, false);
                let _ = crate::record_represented_item_mods_like_cpp(host, guid, slot, false);
            }
        }
        if let Some((rem, trade)) = host.core().with_owned_player_mut_like_cpp(|player| {
            let mut rem = Vec::new();
            for &(g, _) in &to_expire {
                rem.extend(remove_expired_item_graph(player, g));
            }
            let trade = if defer_trade {
                apply_soulbound_trade_expiry_on_player(player, total_played_time)
            } else {
                Vec::new()
            };
            (rem, trade)
        }) {
            (removed, trade_updates) = (rem, trade);
        }
    }

    let mut outcome = ItemDurationTickOutcomeLikeCpp::default();
    if !removed.is_empty() {
        outcome.expired_items = removed.len();
        host.sync_player_registry_state_like_cpp();
        let guids = removed.iter().map(|r| r.item_guid).collect();
        host.send_packet(&UpdateObject::destroy_objects(guids, map_id));
        let (mut inv, mut vis, mut virt, mut bags, mut eq) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), false);
        for r in &removed {
            if r.was_refundable {
                host.send_packet(&ItemExpirePurchaseRefund {
                    item_guid: r.item_guid,
                });
            }
            if r.bag == INVENTORY_SLOT_BAG_0 {
                inv.push((r.slot, ObjectGuid::EMPTY));
                eq |= r.slot < EQUIPMENT_SLOT_END;
                if (r.slot as usize) < 19 {
                    vis.push((r.slot, 0, 0, 0));
                }
                if (15..=17).contains(&r.slot) {
                    virt.push((r.slot - 15, 0, 0, 0));
                }
            } else if !removed
                .iter()
                .any(|p| p.bag == INVENTORY_SLOT_BAG_0 && p.slot == r.bag)
            {
                bags.push((r.bag, r.slot));
            }
        }
        if !inv.is_empty() {
            host.send_player_values_update_from_entity_bridge(&inv, &vis, &virt, &[], None);
        }
        for (bag, slot) in bags {
            let (s, h) = host.split_inventory_ref();
            s.send_bag_slot_values_update_like_cpp(h, bag, slot);
        }
        if eq {
            let _ = crate::send_represented_item_bonus_player_stat_update_like_cpp(host);
        }
    }
    for (item_guid, duration_left, values) in time_updates {
        let pub_acc = host.core().packet_publication_access_like_cpp();
        let _ = pub_acc.publish_item_values_update_like_cpp(item_guid, &values);
        host.send_packet(&ItemTimeUpdate {
            item_guid,
            duration_left,
        });
        outcome.time_updates_sent += 1;
    }
    for (item_guid, values, app_item) in trade_updates {
        let _ = host
            .core()
            .packet_publication_access_like_cpp()
            .publish_item_values_update_like_cpp(item_guid, &values);
        if let Some(item) = app_item
            && let Some(owner) = player_guid
            && let Some(upd) = crate::add_item_appearance_for_runtime_item_like_cpp(host, &item)
        {
            let _ = host
                .core()
                .packet_publication_access_like_cpp()
                .publish_player_values_update_like_cpp(owner, &upd);
        }
        outcome.expired_trade_timers += 1;
    }
    outcome
}

/// C++ `Player::LoadFromDB` (`Player.cpp:17754`): `UpdateItemDuration(time_diff, true)` for
/// loaded `ItemFlags::REAL_DURATION` (`0x10000`) items before login create/time packets.
#[allow(clippy::too_many_arguments)]
pub fn apply_offline_real_duration_on_login_like_cpp<H: crate::VendorSessionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    offline_secs: u32,
    visible_items: &mut [(i32, u16, u16); 19],
    inv_slots: &mut [ObjectGuid; 141],
    item_creates: &mut Vec<ItemCreateData>,
    loaded_equipped_guids: &mut Vec<ObjectGuid>,
    loaded_time_updates: &mut Vec<PlayerItemTimeUpdate>,
    loaded_enchant_updates: &mut Vec<PlayerEnchantTimeUpdate>,
) -> Option<PlayerInventoryPersistenceRequestLikeCpp> {
    if offline_secs == 0 {
        return None;
    }
    let (expired, updated) = {
        let hub = host.hub_ref();
        hub.core.with_owned_player_mut_like_cpp(|player| {
            if player.guid() != player_guid {
                return (Vec::new(), Vec::new());
            }
            let is_real = |e| {
                hub.catalogs
                    .item_template_flags(e)
                    .is_some_and(|f| f.contains(ItemFlags::REAL_DURATION))
            };
            let (to_expire, time_updates) =
                plan_item_duration_step(player, offline_secs, true, is_real);
            let mut expired = Vec::new();
            for (root, _) in to_expire {
                for r in remove_expired_item_graph(player, root) {
                    if !expired.contains(&r.item_guid) {
                        expired.push(r.item_guid);
                    }
                }
            }
            (
                expired,
                time_updates
                    .into_iter()
                    .map(|(g, exp, _)| (g, exp))
                    .collect::<Vec<_>>(),
            )
        })?
    };
    for (guid, exp) in updated {
        for u in loaded_time_updates.iter_mut() {
            if u.item_guid == guid {
                u.expiration = exp;
            }
        }
    }
    if expired.is_empty() {
        return None;
    }
    for (slot, guid) in inv_slots.iter_mut().enumerate() {
        if expired.contains(guid) {
            *guid = ObjectGuid::EMPTY;
            if slot < visible_items.len() {
                visible_items[slot] = (0, 0, 0);
            }
        }
    }
    item_creates.retain(|c| !expired.contains(&c.item_guid));
    for c in item_creates.iter_mut() {
        for g in &mut c.container_item_guids {
            if expired.contains(g) {
                *g = ObjectGuid::EMPTY;
            }
        }
    }
    loaded_equipped_guids.retain(|g| !expired.contains(g));
    loaded_time_updates.retain(|u| !expired.contains(&u.item_guid));
    loaded_enchant_updates.retain(|u| !expired.contains(&u.item_guid));
    let nodes = expired
        .into_iter()
        .map(|g| InventoryDestroyNodePersistenceLikeCpp {
            item_guid: g.counter() as u64,
            expected_owner_db_guid: None,
        })
        .collect();
    Some(PlayerInventoryPersistenceRequestLikeCpp::GraphDestroy(
        InventoryGraphDestroyPersistenceLikeCpp {
            owner_guid: player_guid.counter() as u64,
            nodes,
            quest_statuses: Vec::new(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_entities::{BOP_TRADEABLE_DURATION_SECS, PlayerInventoryItem};

    fn mk_item(guid: ObjectGuid, owner: ObjectGuid, entry: u32, slot: u8, exp: u32) -> Item {
        let mut item = Item::new(0);
        item.object_mut().create(guid);
        item.object_mut().set_entry(entry);
        item.set_owner_guid(owner);
        item.set_contained_in(owner);
        item.set_slot(slot);
        item.set_expiration(exp);
        let _ = item.set_state(ItemUpdateState::Unchanged);
        item
    }

    #[test]
    fn ms_accumulator_preserves_subsecond_remainder() {
        let mut acc = 0;
        assert_eq!((advance_ms_accumulator_secs(&mut acc, 400), acc), (0, 400));
        assert_eq!((advance_ms_accumulator_secs(&mut acc, 750), acc), (1, 150));
        assert_eq!(
            (advance_ms_accumulator_secs(&mut acc, 2_200), acc),
            (2, 350)
        );
    }

    #[test]
    fn soulbound_trade_expiry_clears_bop_flag_allowed_guids_and_values() {
        let owner = ObjectGuid::create_player(1, 10);
        let looter = ObjectGuid::create_player(1, 11);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(owner);
        let (g_keep, g_exp) = (
            ObjectGuid::create_item(1, 100),
            ObjectGuid::create_item(1, 101),
        );
        let base_slot = wow_entities::INVENTORY_SLOT_ITEM_START;
        for (g, entry, slot, played) in [
            (g_keep, 5000, base_slot, 500),
            (g_exp, 5001, base_slot + 1, 100),
        ] {
            let mut item = mk_item(g, owner, entry, slot, 0);
            item.set_create_played_time(played);
            item.set_soulbound_tradeable([owner, looter]);
            player.add_tradeable_item(&item);
            player
                .inventory_runtime_mut_like_cpp()
                .store_item_object_like_cpp(item);
        }
        let now_played = 100 + BOP_TRADEABLE_DURATION_SECS + 1;
        let upds = apply_soulbound_trade_expiry_on_player(&mut player, now_played);
        assert_eq!(upds.len(), 1);
        assert_eq!(upds[0].0, g_exp);
        let mask = &upds[0].1.item_data.as_ref().unwrap().mask;
        assert!(mask.is_set(ITEM_DATA_PARENT_BIT) && mask.is_set(ITEM_DATA_DYNAMIC_FLAGS_BIT));
        let exp = &player.inventory_runtime_like_cpp().item_objects()[&g_exp];
        assert!(!exp.is_bop_tradeable() && exp.soulbound_trade_allowed_guids().is_empty());
        assert_eq!(exp.update_state(), ItemUpdateState::Changed);
        assert!(player.soulbound_tradeable_items().contains(&g_keep));
        assert!(!player.soulbound_tradeable_items().contains(&g_exp));
    }

    #[test]
    fn real_duration_plan_and_graph_removal_match_cpp() {
        let owner = ObjectGuid::create_player(1, 20);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(owner);
        let g_exp = ObjectGuid::create_item(1, 200);
        let g_surv = ObjectGuid::create_item(1, 201);
        let g_play = ObjectGuid::create_item(1, 202);
        let base_slot = wow_entities::INVENTORY_SLOT_ITEM_START;
        for (slot, guid, entry, exp) in [
            (base_slot, g_exp, 9001, 60),
            (base_slot + 1, g_surv, 9002, 300),
            (base_slot + 2, g_play, 9003, 60),
        ] {
            let item = mk_item(guid, owner, entry, slot, exp);
            let _ = player.add_item_durations(&item);
            let rt = player.inventory_runtime_mut_like_cpp();
            let db_guid = guid.counter() as u64;
            rt.store_item_in_slot_like_cpp(
                slot,
                PlayerInventoryItem {
                    guid,
                    entry_id: entry,
                    db_guid,
                    inventory_type: None,
                },
            );
            rt.store_item_object_like_cpp(item);
        }
        let (exp, upds) =
            plan_item_duration_step(&mut player, 120, true, |e| e == 9001 || e == 9002);
        assert_eq!(
            (exp, upds.len(), upds[0].0, upds[0].1),
            (vec![(g_exp, None)], 1, g_surv, 180)
        );
        let removed = remove_expired_item_graph(&mut player, g_exp);
        assert_eq!(
            (removed.len(), removed[0].item_guid, removed[0].slot),
            (1, g_exp, base_slot)
        );
        let objs = player.inventory_runtime_like_cpp().item_objects();
        assert!(
            !objs.contains_key(&g_exp)
                && objs[&g_surv].data().expiration == 180
                && objs[&g_play].data().expiration == 60
        );
    }
}
