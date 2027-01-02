// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `Player` reward grant helpers for `LFGMgr::RewardDungeonDoneFor`
//! (`LFGMgr.cpp:1559-1575` -> `Player::RewardQuest`: XP, currencies/emblems, and items).

use std::sync::atomic::{AtomicI64, Ordering};

use wow_constants::{InventoryResult, ItemContext};
use wow_core::ObjectGuid;
use wow_entities::{
    BagTemplateRef, CanStoreItemArgs, INVENTORY_SLOT_BAG_0, Item, ItemCreateInfo, ItemSlotRef,
    ItemStorageRef, ItemStorageTemplate, MAX_ITEM_SPELLS, NULL_BAG, NULL_SLOT, Player,
    PlayerCurrency, PlayerCurrencyState, is_buyback_slot,
};

static LFG_REWARD_ITEM_GUID_COUNTER_LIKE_CPP: AtomicI64 = AtomicI64::new(0x5200_0000);

/// Currency/emblem grant applied directly onto canonical `Player::gameplay_state.currencies`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LfgGrantedCurrencyLikeCpp {
    pub currency_id: u32,
    pub amount: u32,
    pub total_quantity: u32,
    pub weekly_quantity: u32,
    pub tracked_quantity: u32,
    pub earned_quantity: u32,
}

/// Item grant stored directly into canonical `Player` inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LfgGrantedItemLikeCpp {
    pub item_id: u32,
    pub quantity: u32,
    pub quantity_in_inventory: u32,
    pub bag: u8,
    pub slot_in_bag: i32,
    pub item_guid: ObjectGuid,
}

/// Apply LFG reward quest XP onto canonical `Player` (`Player::GiveXP` semantics),
/// honoring `PLAYER_FLAGS_NO_XP_GAIN`, max-level cap, and level-up rollover when
/// `next_level_xp` is populated. Returns `true` when XP was applied.
pub fn grant_lfg_reward_xp_like_cpp(
    player: &mut Player,
    reward_xp: u32,
    max_player_level: u8,
) -> bool {
    if reward_xp == 0 {
        return false;
    }
    if (player.data().player_flags & wow_world_core::session::PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP) != 0
    {
        return false;
    }
    let mut cur_level = u8::try_from(player.unit().data().level.max(1)).unwrap_or(1);
    if cur_level >= max_player_level {
        return false;
    }
    let cur_xp = u32::try_from(player.active_data().xp.max(0)).unwrap_or(0);
    let mut total_xp = cur_xp.saturating_add(reward_xp);
    let mut next_xp = u32::try_from(player.active_data().next_level_xp.max(0))
        .unwrap_or(0)
        .max(player.player_xp_for_level_like_cpp(cur_level).unwrap_or(0));

    let mut leveled = false;
    while cur_level < max_player_level && next_xp > 0 && total_xp >= next_xp {
        total_xp -= next_xp;
        cur_level = cur_level.saturating_add(1);
        leveled = true;
        if cur_level >= max_player_level {
            total_xp = 0;
            next_xp = player.player_xp_for_level_like_cpp(cur_level).unwrap_or(0);
            break;
        }
        next_xp = player
            .player_xp_for_level_like_cpp(cur_level)
            .unwrap_or(next_xp);
    }

    if leveled {
        player.unit_mut().set_level(cur_level);
        player.set_next_level_xp(next_xp.min(i32::MAX as u32) as i32);
    }
    player.mark_xp_changed_like_cpp();
    player.set_xp(total_xp.min(i32::MAX as u32) as i32);
    true
}

/// Grant one LFG reward quest currency/emblem directly onto canonical `Player`
/// (`Player::RewardQuest` -> `Player::ModifyCurrency`).
pub(crate) fn grant_lfg_reward_currency_like_cpp(
    player: &mut Player,
    currency_id: u32,
    amount: u32,
) -> LfgGrantedCurrencyLikeCpp {
    let currency = player
        .gameplay_state_mut()
        .currencies
        .entry(currency_id)
        .or_insert(PlayerCurrency {
            state: PlayerCurrencyState::New,
            quantity: 0,
            weekly_quantity: 0,
            tracked_quantity: 0,
            increased_cap_quantity: 0,
            earned_quantity: 0,
            flags: 0,
        });
    if currency.state != PlayerCurrencyState::New {
        currency.state = PlayerCurrencyState::Changed;
    }
    currency.quantity = currency.quantity.saturating_add(amount);
    currency.weekly_quantity = currency.weekly_quantity.saturating_add(amount);
    currency.tracked_quantity = currency.tracked_quantity.saturating_add(amount);
    currency.earned_quantity = currency.earned_quantity.saturating_add(amount);
    LfgGrantedCurrencyLikeCpp {
        currency_id,
        amount,
        total_quantity: currency.quantity,
        weekly_quantity: currency.weekly_quantity,
        tracked_quantity: currency.tracked_quantity,
        earned_quantity: currency.earned_quantity,
    }
}

/// Grant one LFG reward quest item directly into canonical `Player` inventory
/// (`Player::RewardQuest` -> `Player::StoreNewItem`).
pub(crate) fn grant_lfg_reward_item_like_cpp(
    player: &mut Player,
    player_guid: ObjectGuid,
    item_id: u32,
    qty: u32,
) -> Option<LfgGrantedItemLikeCpp> {
    if item_id == 0 || qty == 0 {
        return None;
    }
    let proto = ItemStorageTemplate::regular_item(item_id, qty.max(1));
    let mut dest = Vec::new();
    let outcome = {
        let runtime = player.inventory_runtime_like_cpp();
        let objects = runtime.item_objects();
        let mut positioned = Vec::new();
        for (&slot, record) in runtime.inventory_items() {
            if is_buyback_slot(slot) {
                continue;
            }
            if let Some(item) = objects.get(&record.guid) {
                positioned.push((INVENTORY_SLOT_BAG_0, slot, item));
            }
        }
        for item in objects.values() {
            if !item.container_guid().is_empty() {
                positioned.push((item.bag_slot(), item.slot(), item));
            }
        }
        let slot_items: Vec<ItemSlotRef<'_>> = positioned
            .iter()
            .map(|(bag, slot, item)| ItemSlotRef::new(*bag, *slot, item))
            .collect();
        let stored_items: Vec<ItemStorageRef<'_>> = positioned
            .iter()
            .map(|(bag, slot, item)| {
                let item_proto = (item.object().entry() == item_id).then_some(&proto);
                ItemStorageRef::new(*bag, *slot, item, item_proto)
            })
            .collect();
        let bag_templates: Vec<BagTemplateRef<'_>> = Vec::new();
        player.can_store_item(
            &mut dest,
            CanStoreItemArgs {
                bag: NULL_BAG,
                slot: NULL_SLOT,
                entry: item_id,
                count: qty,
                proto: Some(&proto),
                source_item: None,
                source_is_not_empty_bag: false,
                source_bop_trade_allowed_for_player: false,
                swap: false,
                limit_category: None,
                slot_items: &slot_items,
                stored_items: &stored_items,
                bag_templates: &bag_templates,
            },
        )
    };
    if outcome.result != InventoryResult::Ok || dest.is_empty() {
        return None;
    }

    let realm_id = player_guid.realm_id();
    let inv_type_u8 = Some(proto.inventory_type as u8);
    let mut stored_count: u32 = 0;
    let mut last_stored: Option<(u8, u8, ObjectGuid, u32)> = None;
    for pos_count in &dest {
        let bag = (pos_count.pos >> 8) as u8;
        let slot = (pos_count.pos & 0xFF) as u8;
        if let Some(existing) = player.trade_item_at_like_cpp(bag, slot) {
            let target_guid = existing.object().guid();
            let new_count = existing.count().saturating_add(pos_count.count);
            if player.trade_set_stack_count_like_cpp(target_guid, new_count) {
                stored_count = stored_count.saturating_add(pos_count.count);
                last_stored = Some((bag, slot, target_guid, new_count));
            }
        } else {
            let db_id = LFG_REWARD_ITEM_GUID_COUNTER_LIKE_CPP.fetch_add(1, Ordering::Relaxed);
            let item_guid = ObjectGuid::create_item(realm_id, db_id);
            let mut item = Item::new(0);
            item.initialize_created_state(ItemCreateInfo {
                guid: item_guid,
                item_id,
                context: ItemContext::None,
                owner: Some(player_guid),
                max_durability: 0,
                expiration: 0,
                spell_charges: [0; MAX_ITEM_SPELLS],
            });
            item.set_count(pos_count.count.max(1));
            item.set_durability(0);
            item.set_slot(slot);
            item.set_container_guid(ObjectGuid::EMPTY);
            if player.trade_store_item_like_cpp(item, db_id.max(0) as u64, inv_type_u8, bag, slot) {
                stored_count = stored_count.saturating_add(pos_count.count);
                last_stored = Some((bag, slot, item_guid, pos_count.count));
            }
        }
    }

    let (bag, slot, item_guid, final_stack_count) = last_stored?;
    let total_in_inventory = player
        .inventory_item_counts_like_cpp()
        .get(&item_id)
        .copied()
        .unwrap_or(stored_count);
    let slot_in_bag = if final_stack_count == stored_count {
        i32::from(slot)
    } else {
        -1
    };
    Some(LfgGrantedItemLikeCpp {
        item_id,
        quantity: stored_count,
        quantity_in_inventory: total_in_inventory,
        bag,
        slot_in_bag,
        item_guid,
    })
}
