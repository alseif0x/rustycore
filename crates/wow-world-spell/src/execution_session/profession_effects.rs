// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.18 WotLK 3.4.3 profession, enchantment, item, and currency
//! direct spell effects (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_CREATE_ITEM` (`24`, `SpellEffects.cpp:1389-1396`)
//! - `SPELL_EFFECT_OPEN_LOCK` (`33`, `SpellEffects.cpp:1556-1645`)
//! - `SPELL_EFFECT_ENCHANT_ITEM` (`53`, `SpellEffects.cpp:2346-2409`)
//! - `SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY` (`54`, `SpellEffects.cpp:2475-2528`)
//! - `SPELL_EFFECT_ENCHANT_HELD_ITEM` (`92`, `SpellEffects.cpp:3400-3446`)
//! - `SPELL_EFFECT_DISENCHANT` (`99`, `SpellEffects.cpp:3448-3460`)
//! - `SPELL_EFFECT_PROSPECTING` (`127`, `SpellEffects.cpp:4518-4543`)
//! - `SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC` (`156`, `SpellEffects.cpp:2411-2473`)
//! - `SPELL_EFFECT_CREATE_LOOT` (`157`, `SpellEffects.cpp:1398-1445`)
//! - `SPELL_EFFECT_MILLING` (`158`, `SpellEffects.cpp:4545-4570`)
//! - `SPELL_EFFECT_GIVE_CURRENCY` (`166`, `SpellEffects.cpp:5135-5145`)
//! - `SPELL_EFFECT_DESTROY_ITEM` (`169`, `SpellEffects.cpp:5392-5404`)

use wow_constants::item::{EnchantmentSlot, ItemFieldFlags};
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::spell::spell_effect_types as effect_types;
#[cfg(test)]
use wow_entities::{Item, PlayerInventoryItem};
use wow_entities::{Player, PlayerCurrency, PlayerCurrencyState, plan_remove_currency_like_cpp};
use wow_packet::packets::item::{
    ItemEnchantTimeUpdate, ItemInstance, ItemPushResult, ItemPushResultDisplayType,
};
use wow_packet::packets::misc::SetCurrency;
use wow_packet::packets::spell::SpellTargetData;

use super::SpellExecutionHostLikeCpp;
use super::profession_loot_signals::{
    apply_open_lock_full_like_cpp, apply_salvage_signal_like_cpp,
    create_item_in_player_inventory_like_cpp, publish_created_item_update_like_cpp,
};

/// C++ `EQUIPMENT_SLOT_MAINHAND` (`Player.h`).
const EQUIPMENT_SLOT_MAINHAND: u8 = 15;
/// C++ backpack range `INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END`.
#[cfg(test)]
const BACKPACK_SLOT_START: u8 = 23;
/// C++ `Spell::EffectEnchantHeldItem` special case for Venomhide Poison.
const VENOMHIDE_POISON_SPELL_ID: i32 = 14792;
const VENOMHIDE_POISON_DURATION_MS: u32 = 5 * 60 * 1000;
const DEFAULT_HELD_ENCHANT_DURATION_MS: u32 = 10 * 1000;

/// Returns whether `effect` is handled by the Wave P2.18 profession/item/currency dispatcher.
pub(super) const fn is_profession_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        effect_types::SPELL_EFFECT_CREATE_ITEM
            | effect_types::SPELL_EFFECT_OPEN_LOCK
            | effect_types::SPELL_EFFECT_ENCHANT_ITEM
            | effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY
            | effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM
            | effect_types::SPELL_EFFECT_DISENCHANT
            | effect_types::SPELL_EFFECT_PROSPECTING
            | effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC
            | effect_types::SPELL_EFFECT_CREATE_LOOT
            | effect_types::SPELL_EFFECT_MILLING
            | effect_types::SPELL_EFFECT_GIVE_CURRENCY
            | effect_types::SPELL_EFFECT_DESTROY_ITEM
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_profession_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    spell_id: i32,
    effect: u32,
    base_points: i32,
    misc_value_1: i32,
    effect_item_type: i32,
    cast_item_entry: Option<u32>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    direct_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) {
    let target_item_guid = if !direct_target_data.item.is_empty() {
        direct_target_data.item
    } else {
        fallback_target_data.item
    };

    match effect {
        effect_types::SPELL_EFFECT_CREATE_ITEM | effect_types::SPELL_EFFECT_CREATE_LOOT => {
            apply_create_item_effect_like_cpp(
                host,
                item_guid_generator,
                spell_id,
                effect_item_type,
                base_points,
                caster_guid,
                target_guid,
                player_guid,
            );
        }
        effect_types::SPELL_EFFECT_OPEN_LOCK => {
            apply_open_lock_full_like_cpp(
                host,
                spell_id,
                base_points,
                misc_value_1,
                target_item_guid,
                target_guid,
                caster_guid,
                player_guid,
                direct_target_data,
                fallback_target_data,
            );
        }
        effect_types::SPELL_EFFECT_ENCHANT_ITEM
        | effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY
        | effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM
        | effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC => {
            apply_enchant_item_effect_like_cpp(
                host,
                item_guid_generator,
                spell_id,
                effect,
                base_points,
                misc_value_1,
                effect_item_type,
                cast_item_entry,
                target_item_guid,
                caster_guid,
                target_guid,
                player_guid,
            );
        }
        effect_types::SPELL_EFFECT_DISENCHANT => {
            apply_salvage_signal_like_cpp(
                host,
                spell_id,
                effect,
                target_item_guid,
                1,
                caster_guid,
                player_guid,
            );
        }
        effect_types::SPELL_EFFECT_PROSPECTING | effect_types::SPELL_EFFECT_MILLING => {
            apply_salvage_signal_like_cpp(
                host,
                spell_id,
                effect,
                target_item_guid,
                5,
                caster_guid,
                player_guid,
            );
        }
        effect_types::SPELL_EFFECT_GIVE_CURRENCY => {
            apply_give_currency_effect_like_cpp(
                host,
                misc_value_1,
                base_points,
                target_guid,
                player_guid,
            );
        }
        effect_types::SPELL_EFFECT_DESTROY_ITEM => {
            apply_destroy_item_effect_like_cpp(
                host,
                effect_item_type,
                target_item_guid,
                target_guid,
                player_guid,
            );
        }
        _ => {}
    }
}

/// Core C++ `Spell::DoCreateItem` inventory mutation for backpack storage (unit-test wrapper).
#[cfg(test)]
fn create_item_in_player_backpack_like_cpp(
    player: &mut Player,
    item_guid_generator: &ObjectGuidGenerator,
    player_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    entry: u32,
    count: u32,
    max_stack: u32,
    inventory_type: Option<u8>,
) -> Option<(u8, ObjectGuid, i32)> {
    let p = create_item_in_player_inventory_like_cpp(
        player,
        item_guid_generator,
        player_guid,
        caster_guid,
        entry,
        count,
        max_stack,
        inventory_type,
        &[],
    )?;
    Some((p.slot_in_bag, p.item_guid, p.total_in_inventory))
}

/// `SPELL_EFFECT_CREATE_ITEM` (`24`) and `SPELL_EFFECT_CREATE_LOOT` (`157`).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_create_item_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    spell_id: i32,
    effect_item_type: i32,
    base_points: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(entry) = u32::try_from(effect_item_type) else {
        return;
    };
    if entry == 0 || (target_guid != player_guid && !target_guid.is_empty()) {
        return;
    }
    let count = u32::try_from(base_points).unwrap_or(1).max(1);
    let (max_stack, inventory_type, max_durability) = {
        let catalogs = &host.hub_ref().catalogs;
        let (ms, it) = catalogs
            .item_storage_template(entry)
            .map(|tpl| (tpl.max_stack_size.max(1), Some(tpl.inventory_type as u8)))
            .unwrap_or((1, None));
        let md = catalogs
            .items
            .stats_store
            .as_deref()
            .and_then(|s| s.sparse_template(entry))
            .map(|t| t.max_durability)
            .unwrap_or(0);
        (ms, it, md)
    };
    let bag_slot_counts: Vec<(u8, u8)> = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let inv = player.inventory_runtime_like_cpp();
            (19u8..23u8)
                .filter_map(|bag_slot| {
                    let rec = inv.inventory_items().get(&bag_slot)?;
                    let slots = host
                        .hub_ref()
                        .catalogs
                        .items
                        .stats_store
                        .as_deref()
                        .and_then(|s| s.sparse_template(rec.entry_id))
                        .map(|t| t.container_slots)
                        .unwrap_or(0);
                    (slots > 0).then_some((bag_slot, slots))
                })
                .collect()
        })
        .unwrap_or_default();

    let created = host.core().mutate_canonical_player_like_cpp(|player| {
        create_item_in_player_inventory_like_cpp(
            player,
            item_guid_generator,
            player_guid,
            caster_guid,
            entry,
            count,
            max_stack,
            inventory_type,
            &bag_slot_counts,
        )
    });

    if let Some(Some(placement)) = created {
        publish_created_item_update_like_cpp(host, player_guid, entry, max_durability, placement);
        host.send_packet(&ItemPushResult {
            player_guid,
            slot: placement.bag_slot,
            slot_in_bag: i32::from(placement.slot_in_bag),
            item: ItemInstance {
                item_id: entry as i32,
                ..Default::default()
            },
            quantity: count.min(i32::MAX as u32) as i32,
            quantity_in_inventory: placement.total_in_inventory,
            item_guid: placement.item_guid,
            pushed: true,
            created: true,
            display_text: ItemPushResultDisplayType::Normal,
            ..Default::default()
        });
        // C++ `Spell::DoCreateItem` (`SpellEffects.cpp:1395`): craft skill-up on item creation.
        if spell_id > 0 {
            let _ = host.hub_ref().update_craft_skill_like_cpp(spell_id);
        }
        // C++ `Player::StoreNewItem` (`Player.cpp:11186`): fire `AcquireItem` (`36`) on spell item creation.
        if entry > 0 && count > 0 {
            let _ = host
                .hub_ref()
                .update_achievement_criteria_with_asset_like_cpp(
                    wow_world_core::session::CriteriaTypeLikeCpp::AcquireItem,
                    entry,
                    u64::from(count),
                );
        }
    }
}

/// Core C++ `Spell::EffectOpenLock` item-unlock transition (unit-test helper).
#[cfg(test)]
fn unlock_player_item_like_cpp(player: &mut Player, item_guid: ObjectGuid) -> bool {
    if item_guid.is_empty() {
        return false;
    }
    let Some(item) = player
        .inventory_runtime_mut_like_cpp()
        .item_objects_mut()
        .get_mut(&item_guid)
    else {
        return false;
    };
    item.set_item_flag(ItemFieldFlags::UNLOCKED);
    true
}

/// Core C++ enchantment mutation across permanent (`53`), temporary (`54`),
/// held-item (`92`), and prismatic socket (`156`) spell effects.
///
/// Mirrors `Spell::EffectEnchantItemPerm` (`SpellEffects.cpp:2346-2409`),
/// `EffectEnchantItemPrismatic` (`2411-2473`), `EffectEnchantItemTmp`
/// (`2475-2525`), and `EffectEnchantHeldItem` (`3400-3446`):
/// removes old equipped modifiers (`ApplyEnchantment(false)`), sets the slot +
/// registers `Player::AddEnchantmentDuration` for timed enchants, applies new
/// equipped modifiers (`ApplyEnchantment(true)`), and returns publication facts.
#[allow(clippy::too_many_arguments)]
fn enchant_player_item_like_cpp(
    player: &mut Player,
    spell_id: i32,
    effect: u32,
    enchant_id: i32,
    base_points: i32,
    spell_duration_ms: Option<u32>,
    target_item_guid: ObjectGuid,
    enchant_store: Option<&wow_data::SpellItemEnchantmentStore>,
) -> Option<(
    ObjectGuid,
    u32,
    EnchantmentSlot,
    i32,
    u32,
    wow_entities::ItemValuesUpdate,
)> {
    if enchant_id <= 0 {
        return None;
    }
    let item_guid = {
        let inv = player.inventory_runtime_like_cpp();
        if effect == effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM {
            inv.inventory_items()
                .get(&EQUIPMENT_SLOT_MAINHAND)
                .map(|record| record.guid)
                .unwrap_or(target_item_guid)
        } else {
            target_item_guid
        }
    };
    if item_guid.is_empty() {
        return None;
    }

    let mut item = player
        .inventory_runtime_mut_like_cpp()
        .remove_item_object_like_cpp(item_guid)?;

    let (slot, duration_ms) = match effect {
        effect_types::SPELL_EFFECT_ENCHANT_ITEM => (EnchantmentSlot::EnhancementPermanent, 0u32),
        effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC => {
            (EnchantmentSlot::EnhancementSocketPrismatic, 0u32)
        }
        effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY => {
            let secs = u32::try_from(base_points).unwrap_or(0);
            (
                EnchantmentSlot::EnhancementTemporary,
                secs.saturating_mul(1000),
            )
        }
        effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM => {
            let existing =
                item.data().enchantments[EnchantmentSlot::EnhancementTemporary as usize].id;
            if existing != 0 && existing != enchant_id {
                player
                    .inventory_runtime_mut_like_cpp()
                    .store_item_object_like_cpp(item);
                return None;
            }
            // C++ `Spell::EffectEnchantHeldItem` (`SpellEffects.cpp:3422-3429`):
            // GetDuration() -> base_points -> 10_000 ms, then Venomhide Poison (14792) -> 5 min.
            let duration = if spell_id == VENOMHIDE_POISON_SPELL_ID {
                VENOMHIDE_POISON_DURATION_MS
            } else if let Some(dur) = spell_duration_ms.filter(|&d| d > 0) {
                dur
            } else if base_points > 0 {
                u32::try_from(base_points).unwrap_or(DEFAULT_HELD_ENCHANT_DURATION_MS)
            } else {
                DEFAULT_HELD_ENCHANT_DURATION_MS
            };
            (EnchantmentSlot::EnhancementTemporary, duration)
        }
        _ => {
            player
                .inventory_runtime_mut_like_cpp()
                .store_item_object_like_cpp(item);
            return None;
        }
    };

    let item_id = item.object().entry();
    let old_enchant_id = item.data().enchantments[slot as usize].id;

    // 1) Remove old equipped enchantment modifiers (`ApplyEnchantment(item, slot, false)`).
    if old_enchant_id != 0 {
        let old_template = wow_world_core::session::apply_enchantment_template_from_store_like_cpp(
            enchant_store,
            old_enchant_id,
            0,
            true,
        );
        let _ = player.apply_enchantment_plan(
            Some(&mut item),
            slot,
            old_template,
            wow_entities::ApplyEnchantmentArgs::remove(),
        );
    }

    // 2) Mutate ItemData::Enchantment[slot] + register duration tracking (`Player::AddEnchantmentDuration`).
    item.set_enchantment(slot, enchant_id, duration_ms, 0);
    if effect == effect_types::SPELL_EFFECT_ENCHANT_ITEM {
        item.remove_item_flag(ItemFieldFlags::BOP_TRADEABLE);
    }
    if matches!(
        effect,
        effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY
            | effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM
    ) {
        let _ = player.add_enchantment_duration(&mut item, slot, duration_ms);
    }

    // 3) Apply new equipped enchantment modifiers (`ApplyEnchantment(item, slot, true)`).
    let new_template = wow_world_core::session::apply_enchantment_template_from_store_like_cpp(
        enchant_store,
        enchant_id,
        0,
        true,
    );
    let _ = player.apply_enchantment_plan(
        Some(&mut item),
        slot,
        new_template,
        wow_entities::ApplyEnchantmentArgs::apply(),
    );

    let values_update =
        wow_world_inventory::build_item_enchantment_values_update_like_cpp(&item, slot);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(item);

    Some((
        item_guid,
        item_id,
        slot,
        old_enchant_id,
        duration_ms,
        values_update,
    ))
}

/// `SPELL_EFFECT_ENCHANT_ITEM` (`53`), `ENCHANT_ITEM_TEMPORARY` (`54`),
/// `ENCHANT_HELD_ITEM` (`92`), and `ENCHANT_ITEM_PRISMATIC` (`156`).
#[allow(clippy::too_many_arguments)]
fn apply_enchant_item_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    spell_id: i32,
    effect: u32,
    base_points: i32,
    misc_value_1: i32,
    effect_item_type: i32,
    cast_item_entry: Option<u32>,
    target_item_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    // C++ `Spell::EffectEnchantItemPerm` (`SpellEffects.cpp:2359-2370`): Enchanting Vellum creates a scroll.
    if effect == effect_types::SPELL_EFFECT_ENCHANT_ITEM
        && super::vellum_enchant::try_execute_vellum_enchant_like_cpp(
            host,
            item_guid_generator,
            spell_id,
            effect_item_type,
            target_item_guid,
            caster_guid,
            player_guid,
        )
    {
        return;
    }
    if misc_value_1 <= 0 {
        return;
    }
    if effect == effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM {
        if target_guid != player_guid && !target_guid.is_empty() {
            return;
        }
    } else if caster_guid != player_guid {
        return;
    }

    let spell_duration_ms = if effect == effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM {
        u32::try_from(spell_id).ok().and_then(|sid| {
            let sc = &host.hub_ref().catalogs.spell_catalogs;
            let dur_idx = sc
                .spell_misc_store
                .as_deref()?
                .entry_for_spell_difficulty_like_cpp(sid, 0)?
                .duration_index;
            let dur = sc
                .spell_duration_store
                .as_deref()?
                .get(u32::from(dur_idx))?
                .duration;
            u32::try_from(dur).ok().filter(|&d| d > 0)
        })
    } else {
        None
    };
    let enchant_store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_item_enchantment_store
        .clone();

    let applied = host.core().mutate_canonical_player_like_cpp(|player| {
        enchant_player_item_like_cpp(
            player,
            spell_id,
            effect,
            misc_value_1,
            base_points,
            spell_duration_ms,
            target_item_guid,
            enchant_store.as_deref(),
        )
    });

    if let Some(Some((item_guid, item_id, slot, old_enchant_id, duration_ms, values_update))) =
        applied
    {
        let hub = host.hub_ref();
        // C++ `Item::SetEnchantment` (`Item.cpp:1108-1113`): log removed old enchant
        // (caster = EMPTY) and applied new enchant (caster = caster_guid), honoring DO_NOT_LOG.
        if old_enchant_id != 0 {
            wow_world_inventory::send_enchantment_log_if_allowed_like_cpp(
                hub.core,
                hub.catalogs,
                player_guid,
                ObjectGuid::EMPTY,
                item_guid,
                item_id,
                old_enchant_id,
                slot,
            );
        }
        wow_world_inventory::send_enchantment_log_if_allowed_like_cpp(
            hub.core,
            hub.catalogs,
            player_guid,
            caster_guid,
            item_guid,
            item_id,
            misc_value_1,
            slot,
        );
        let _ = host
            .core()
            .packet_publication_access_like_cpp()
            .publish_item_values_update_like_cpp(item_guid, &values_update);

        if effect == effect_types::SPELL_EFFECT_ENCHANT_ITEM
            && spell_id > 0
            && super::vellum_enchant::should_award_perm_enchant_craft_skill_like_cpp(
                host,
                cast_item_entry,
            )
        {
            let _ = host.hub_ref().update_craft_skill_like_cpp(spell_id);
        }
        if matches!(
            effect,
            effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY
                | effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM
        ) && duration_ms > 0
        {
            host.send_packet(&ItemEnchantTimeUpdate {
                owner_guid: player_guid,
                item_guid,
                duration_left: duration_ms / 1000,
                slot: slot as u32,
            });
        }
    }
}

/// Core C++ consumption helper for Disenchant (`99`, 1), Prospecting (`127`, 5),
/// and Milling (`158`, 5) (unit-test helper).
#[cfg(test)]
fn consume_salvage_item_stack_like_cpp(
    player: &mut Player,
    target_item_guid: ObjectGuid,
    required_count: u32,
) -> bool {
    if target_item_guid.is_empty() || required_count == 0 {
        return false;
    }
    let inv = player.inventory_runtime_mut_like_cpp();
    let Some(current_count) = inv
        .item_objects()
        .get(&target_item_guid)
        .map(|item| item.count())
    else {
        return false;
    };
    if current_count < required_count {
        return false;
    }
    let remaining = current_count - required_count;
    if remaining == 0 {
        let slot = inv
            .inventory_items()
            .iter()
            .find_map(|(&slot, record)| (record.guid == target_item_guid).then_some(slot));
        if let Some(slot) = slot {
            inv.remove_item_from_slot_like_cpp(slot);
        }
        inv.remove_item_object_like_cpp(target_item_guid);
    } else if let Some(item) = inv.item_objects_mut().get_mut(&target_item_guid) {
        item.set_count(remaining);
    }
    true
}

/// Core C++ `Spell::EffectDestroyItem` (`169`, `SpellEffects.cpp:5392-5404`).
fn destroy_player_item_by_entry_like_cpp(
    player: &mut Player,
    entry: u32,
    preferred_item_guid: ObjectGuid,
) -> bool {
    if entry == 0 {
        return false;
    }
    let inv = player.inventory_runtime_mut_like_cpp();
    let matching = inv
        .inventory_items()
        .iter()
        .find_map(|(&slot, record)| {
            (record.entry_id == entry && record.guid == preferred_item_guid)
                .then_some((slot, record.guid))
        })
        .or_else(|| {
            inv.inventory_items().iter().find_map(|(&slot, record)| {
                (record.entry_id == entry).then_some((slot, record.guid))
            })
        });
    let Some((slot, guid)) = matching else {
        return false;
    };
    inv.remove_item_from_slot_like_cpp(slot);
    inv.remove_item_object_like_cpp(guid);
    true
}

fn apply_destroy_item_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    effect_item_type: i32,
    target_item_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(entry) = u32::try_from(effect_item_type) else {
        return;
    };
    if entry == 0 || (target_guid != player_guid && !target_guid.is_empty()) {
        return;
    }
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        destroy_player_item_by_entry_like_cpp(player, entry, target_item_guid)
    });
}

/// Core C++ `Player::ModifyCurrency` delta transition used by
/// `SPELL_EFFECT_GIVE_CURRENCY` (`166`, `SpellEffects.cpp:5135-5145`).
fn modify_player_currency_like_cpp(
    player: &mut Player,
    currency_id: u32,
    delta: i32,
) -> Option<PlayerCurrency> {
    if currency_id == 0 || delta == 0 {
        return None;
    }
    let currencies = &mut player.gameplay_state_mut().currencies;
    if delta > 0 {
        let add = delta as u32;
        let entry = currencies.entry(currency_id).or_insert(PlayerCurrency {
            state: PlayerCurrencyState::New,
            quantity: 0,
            weekly_quantity: 0,
            tracked_quantity: 0,
            increased_cap_quantity: 0,
            earned_quantity: 0,
            flags: 0,
        });
        entry.quantity = entry.quantity.saturating_add(add);
        entry.weekly_quantity = entry.weekly_quantity.saturating_add(add);
        entry.earned_quantity = entry.earned_quantity.saturating_add(add);
        if entry.state != PlayerCurrencyState::New {
            entry.state = PlayerCurrencyState::Changed;
        }
        Some(*entry)
    } else {
        if !plan_remove_currency_like_cpp(currencies, currency_id, delta.unsigned_abs()) {
            return None;
        }
        currencies.get(&currency_id).copied()
    }
}

/// `SPELL_EFFECT_GIVE_CURRENCY` (`166`, `SpellEffects.cpp:5135-5145`).
fn apply_give_currency_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    misc_value_1: i32,
    base_points: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(currency_id) = u32::try_from(misc_value_1) else {
        return;
    };
    if currency_id == 0
        || base_points == 0
        || (target_guid != player_guid && !target_guid.is_empty())
    {
        return;
    }
    let updated = host.core().mutate_canonical_player_like_cpp(|player| {
        modify_player_currency_like_cpp(player, currency_id, base_points)
    });
    if let Some(Some(currency)) = updated {
        host.send_packet(&SetCurrency {
            type_id: currency_id as i32,
            quantity: currency.quantity.min(i32::MAX as u32) as i32,
            flags: u32::from(currency.flags),
            weekly_quantity: Some(currency.weekly_quantity.min(i32::MAX as u32) as i32),
            tracked_quantity: Some(currency.tracked_quantity.min(i32::MAX as u32) as i32),
            max_quantity: None,
            total_earned: Some(currency.earned_quantity.min(i32::MAX as u32) as i32),
            suppress_chat_log: false,
            quantity_change: Some(base_points),
            quantity_gain_source: None,
            quantity_lost_source: None,
            first_craft_operation_id: None,
            next_recharge_time: None,
            recharge_cycle_start_time: None,
            overflown_currency_id: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_core::guid::HighGuid;

    fn test_player() -> (Player, ObjectGuid) {
        let guid = ObjectGuid::create_player(1, 42);
        let player = Player::new(None, false);
        (player, guid)
    }

    #[test]
    fn create_item_stacks_and_allocates_backpack_slots_like_cpp() {
        let (mut player, guid) = test_player();
        let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 100);

        let (slot1, item1, total1) = create_item_in_player_backpack_like_cpp(
            &mut player,
            &guid_gen,
            guid,
            guid,
            2589,
            4,
            20,
            None,
        )
        .expect("first item creation succeeds");
        assert_eq!(slot1, BACKPACK_SLOT_START);
        assert_eq!(total1, 4);

        // Second create merges into the same stack because 4 + 6 <= 20.
        let (slot2, item2, total2) = create_item_in_player_backpack_like_cpp(
            &mut player,
            &guid_gen,
            guid,
            guid,
            2589,
            6,
            20,
            None,
        )
        .expect("stack merge succeeds");
        assert_eq!(slot2, slot1);
        assert_eq!(item2, item1);
        assert_eq!(total2, 10);

        // Overflowing max_stack allocates the next backpack slot.
        let (slot3, item3, total3) = create_item_in_player_backpack_like_cpp(
            &mut player,
            &guid_gen,
            guid,
            guid,
            2589,
            15,
            20,
            None,
        )
        .expect("overflow slot allocation succeeds");
        assert_eq!(slot3, BACKPACK_SLOT_START + 1);
        assert_ne!(item3, item1);
        assert_eq!(total3, 25);
    }

    #[test]
    fn enchant_open_lock_salvage_destroy_and_currency_match_cpp() {
        let (mut player, guid) = test_player();
        let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 500);

        // Create a main-hand weapon and install it into EQUIPMENT_SLOT_MAINHAND.
        let weapon_guid = ObjectGuid::create_item(1, guid_gen.generate());
        let mut weapon = Item::new(0);
        weapon.object_mut().create(weapon_guid);
        weapon.object_mut().set_entry(19019);
        weapon.set_count(1);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(weapon);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_in_slot_like_cpp(
                EQUIPMENT_SLOT_MAINHAND,
                PlayerInventoryItem {
                    guid: weapon_guid,
                    entry_id: 19019,
                    db_guid: 500,
                    inventory_type: Some(21),
                },
            );

        // Permanent enchant (53) + Prismatic socket (156) + Temporary held enchant (92).
        let (eg, _, slot, _, dur, _) = enchant_player_item_like_cpp(
            &mut player,
            27984,
            effect_types::SPELL_EFFECT_ENCHANT_ITEM,
            2673,
            0,
            None,
            weapon_guid,
            None,
        )
        .expect("permanent enchant applied");
        assert_eq!(eg, weapon_guid);
        assert_eq!(slot, EnchantmentSlot::EnhancementPermanent);
        assert_eq!(dur, 0);

        let (_, _, pslot, _, _, _) = enchant_player_item_like_cpp(
            &mut player,
            55628,
            effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC,
            3717,
            0,
            None,
            weapon_guid,
            None,
        )
        .expect("prismatic enchant applied");
        assert_eq!(pslot, EnchantmentSlot::EnhancementSocketPrismatic);

        let (_, _, tslot, _, tdur, _) = enchant_player_item_like_cpp(
            &mut player,
            VENOMHIDE_POISON_SPELL_ID,
            effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM,
            1900,
            0,
            None,
            ObjectGuid::EMPTY,
            None,
        )
        .expect("held enchant applied to main-hand");
        assert_eq!(tslot, EnchantmentSlot::EnhancementTemporary);
        assert_eq!(tdur, VENOMHIDE_POISON_DURATION_MS);

        // Different temp enchant does not overwrite existing held enchant (C++ rule).
        assert!(
            enchant_player_item_like_cpp(
                &mut player,
                8024,
                effect_types::SPELL_EFFECT_ENCHANT_HELD_ITEM,
                1901,
                30_000,
                None,
                ObjectGuid::EMPTY,
                None,
            )
            .is_none()
        );

        // OpenLock sets ItemFieldFlags::UNLOCKED.
        assert!(unlock_player_item_like_cpp(&mut player, weapon_guid));
        assert!(
            player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&weapon_guid)
                .unwrap()
                .has_item_flag(ItemFieldFlags::UNLOCKED)
        );

        // Prospecting/Milling requires >= 5; Disenchant consumes 1; DestroyItem removes entry.
        let (_, ore_guid, _) = create_item_in_player_backpack_like_cpp(
            &mut player,
            &guid_gen,
            guid,
            guid,
            36909,
            6,
            20,
            None,
        )
        .unwrap();
        assert!(consume_salvage_item_stack_like_cpp(
            &mut player,
            ore_guid,
            5
        ));
        assert_eq!(
            player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&ore_guid)
                .unwrap()
                .count(),
            1
        );
        assert!(!consume_salvage_item_stack_like_cpp(
            &mut player,
            ore_guid,
            5
        ));
        assert!(consume_salvage_item_stack_like_cpp(
            &mut player,
            ore_guid,
            1
        ));
        assert!(
            !player
                .inventory_runtime_like_cpp()
                .item_objects()
                .contains_key(&ore_guid)
        );

        assert!(destroy_player_item_by_entry_like_cpp(
            &mut player,
            19019,
            ObjectGuid::EMPTY
        ));
        assert!(
            !player
                .inventory_runtime_like_cpp()
                .inventory_items()
                .contains_key(&EQUIPMENT_SLOT_MAINHAND)
        );

        // GiveCurrency positive + negative.
        let added = modify_player_currency_like_cpp(&mut player, 395, 250).unwrap();
        assert_eq!(added.quantity, 250);
        assert_eq!(added.state, PlayerCurrencyState::New);
        let removed = modify_player_currency_like_cpp(&mut player, 395, -100).unwrap();
        assert_eq!(removed.quantity, 150);
    }
}
