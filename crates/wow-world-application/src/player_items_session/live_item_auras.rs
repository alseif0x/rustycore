// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live equip/unequip/swap/break/repair reconciliation for item-set bonus auras,
//! `ITEM_SPELLTRIGGER_ON_EQUIP` equip-spell auras, equipped item enchantments,
//! and C++ `Unit::DealDamage` combat durability wear (`P2.205`).
//!
//! C++ references:
//! - `Player::_ApplyItemMods` (`Player.cpp:8228-8260`): broken items strip stats,
//!   equip spells, and enchantments, while `ItemSetEff` bonus auras stay active
//!   as long as the set pieces remain equipped (`Player.cpp:8234`).
//! - `Player::AddItemsSetItem` / `Player::RemoveItemsSetItem` (`Player.cpp:8012-8160`):
//!   equip/unequip/swap/equipment-set transitions add and remove set bonus auras.
//! - `Unit::DealDamage` (`Unit.cpp:1012-1054`) & `Player::DurabilityPointLossForEquipSlot`
//!   (`Player.cpp:4620-4627`): random combat durability wear on damage taken/done.

use wow_core::ObjectGuid;
use wow_entities::{EQUIPMENT_SLOT_END, INVENTORY_SLOT_BAG_END};
use wow_world_core::session::AFLAG_NOCASTER_LIKE_CPP;
use wow_world_inventory::{
    DurabilitySlotChangeLikeCpp, EquippedItemAuraSnapshotLikeCpp, VendorSessionHostLikeCpp,
    apply_represented_durability_point_loss_for_equip_slot_like_cpp,
    send_represented_item_bonus_player_stat_update_like_cpp,
};
use wow_world_spell::unit_owned_apply_aura_effect_mask_like_cpp;

use super::loaded_item_mods::{
    LoadedItemModsHostLikeCpp, apply_equipped_item_enchantments_with_update_like_cpp,
    remove_item_enchantment_effects_from_snapshot_like_cpp, session_aura_application_cx_like_cpp,
};
use crate::TrainerSessionHostLikeCpp;

/// Snapshot currently equipped items (including pre-transition `Item` data for
/// enchanted non-broken items so removal can still evaluate `ApplyEnchantment`
/// after unequip or break) and currently active `ItemSet` bonus spell IDs.
pub fn snapshot_equipped_items_like_cpp<H>(host: &H) -> EquippedItemAuraSnapshotLikeCpp
where
    H: TrainerSessionHostLikeCpp + VendorSessionHostLikeCpp,
{
    let (inventory, hub) = host.split_inventory_ref();
    let inventory_access = hub.core.owned_inventory_access_like_cpp();
    let mut equipped = inventory
        .resolved_inventory_item_objects_with_access_like_cpp(&inventory_access)
        .map(|items| {
            items
                .values()
                .filter(|item| {
                    item.container_guid().is_empty() && item.slot() < INVENTORY_SLOT_BAG_END
                })
                .map(|item| {
                    let is_broken = item.is_broken();
                    let has_enchant = item.data().enchantments.iter().any(|e| e.id != 0);
                    let item_copy = (!is_broken && has_enchant).then(|| item.clone());
                    (item.slot(), item.object().guid(), is_broken, item_copy)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    equipped.sort_by_key(|(slot, guid, _, _)| (*slot, guid.counter()));

    let active_item_set_spells = collect_active_item_set_bonus_spells_like_cpp(host, false);

    EquippedItemAuraSnapshotLikeCpp {
        equipped,
        active_item_set_spells,
    }
}

fn collect_active_item_set_bonus_spells_like_cpp<H>(
    host: &H,
    filter_for_apply: bool,
) -> Vec<i32>
where
    H: TrainerSessionHostLikeCpp + VendorSessionHostLikeCpp,
{
    let world_test = host.world_test_consumer_like_cpp();
    let (inventory, hub) = host.split_inventory_ref();
    let modifiers = hub.core.owned_item_modifiers_access_like_cpp();
    let item_sets = hub.owned_item_set_access_like_cpp();
    let Some(state) = inventory.player_item_modifier_runtime_snapshot_with_access_like_cpp(&modifiers)
    else {
        return Vec::new();
    };
    let primary_spec = item_sets.primary_specialization_id_like_cpp(world_test);
    let spell_store = hub.catalogs.spell_store().map(|store| store.as_ref());
    let form_store = hub.catalogs.spell_catalogs.spell_shapeshift_form_store();
    let mut spells = Vec::new();
    for effect in state.item_set_effects_like_cpp().values() {
        for item_set_spell in item_sets.item_set_spells_like_cpp(effect.item_set_id) {
            if !effect.set_bonuses.contains(&item_set_spell.id) {
                continue;
            }
            let Ok(spell_id) = i32::try_from(item_set_spell.spell_id) else {
                continue;
            };
            if spell_id <= 0 {
                continue;
            }
            if filter_for_apply {
                if item_set_spell.chr_spec_id != 0
                    && Some(u32::from(item_set_spell.chr_spec_id)) != primary_spec
                {
                    continue;
                }
                let fits = inventory.represented_equip_spell_fits_shapeshift_with_access_like_cpp(
                    &modifiers,
                    spell_store,
                    form_store.map(|v| &**v),
                    item_set_spell.spell_id,
                    #[cfg(any(test, feature = "test-fixtures"))]
                    &hub.fixtures.auras.represented_shapeshift_form_like_cpp,
                );
                if !fits {
                    continue;
                }
            }
            if !spells.contains(&spell_id) {
                spells.push(spell_id);
            }
        }
    }
    spells
}

/// Remove all visible player auras cast by `item_guid` (`ITEM_SPELLTRIGGER_ON_EQUIP`
/// and enchantment equip spells), emitting `SMSG_AURA_UPDATE` for each removed slot.
fn remove_player_auras_cast_by_item_like_cpp<H: TrainerSessionHostLikeCpp>(
    host: &mut H,
    item_guid: ObjectGuid,
) -> usize {
    let Some(visible_auras) = host.hub_ref().resolved_player_visible_auras_like_cpp() else {
        return 0;
    };
    let mut slots: Vec<u8> = visible_auras
        .values()
        .filter_map(|aura| (aura.caster_guid == item_guid).then_some(aura.slot))
        .collect();
    slots.sort_unstable();
    let mut removed = 0usize;
    for slot in slots {
        if session_aura_application_cx_like_cpp(host)
            .remove_aura_like_cpp(slot)
            .is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// Strip equip-spell auras and enchantment bonuses/auras for every equipped item
/// that transitioned from active (`!is_broken`) in `before` to unequipped or broken
/// (`is_broken`) now. Does NOT touch `ItemSetEff` bonus auras (`Player.cpp:8234`).
pub fn strip_removed_or_broken_equipped_item_auras_like_cpp<H>(
    host: &mut H,
    before: &EquippedItemAuraSnapshotLikeCpp,
) -> usize
where
    H: TrainerSessionHostLikeCpp + VendorSessionHostLikeCpp,
{
    let after = snapshot_equipped_items_like_cpp(host);
    let mut changed = 0usize;
    let mut enchant_stats_changed = false;

    for (_slot, guid, was_broken, before_item) in &before.equipped {
        if *was_broken {
            continue;
        }
        let still_active = after
            .equipped
            .iter()
            .any(|(_, after_guid, is_broken, _)| after_guid == guid && !*is_broken);
        if still_active {
            continue;
        }
        if let Some(item) = before_item {
            enchant_stats_changed |=
                remove_item_enchantment_effects_from_snapshot_like_cpp(host, item);
        }
        changed += remove_player_auras_cast_by_item_like_cpp(host, *guid);
    }

    if enchant_stats_changed {
        let _ = send_represented_item_bonus_player_stat_update_like_cpp(host);
    }
    changed
}

/// Reconcile live equip-spell auras (`ITEM_SPELLTRIGGER_ON_EQUIP`), equipped item
/// enchantments, and `ItemSet` bonus auras after any live equip, unequip, swap,
/// equipment-set switch, repair, or spirit-healer break.
pub fn sync_live_equipped_item_auras_and_sets_like_cpp<H>(
    host: &mut H,
    before: &EquippedItemAuraSnapshotLikeCpp,
) -> usize
where
    H: LoadedItemModsHostLikeCpp,
{
    let mut changed = strip_removed_or_broken_equipped_item_auras_like_cpp(host, before);
    let after = snapshot_equipped_items_like_cpp(host);
    let mut enchant_stats_changed = false;

    for (_slot, guid, is_broken, _) in &after.equipped {
        if *is_broken {
            continue;
        }
        let was_active = before
            .equipped
            .iter()
            .any(|(_, before_guid, was_broken, _)| before_guid == guid && !*was_broken);
        if was_active {
            continue;
        }
        changed += session_aura_application_cx_like_cpp(host)
            .apply_initial_item_equip_auras_like_cpp(*guid);
        let ench_outcome =
            apply_equipped_item_enchantments_with_update_like_cpp(host, *guid, true);
        enchant_stats_changed |= ench_outcome.send_stat_update;
        if !ench_outcome.effect_actions.is_empty() {
            changed += 1;
        }
    }

    if enchant_stats_changed {
        let _ = send_represented_item_bonus_player_stat_update_like_cpp(host);
    }

    // Reconcile `ItemSet` bonus auras (`Player::AddItemsSetItem` / `RemoveItemsSetItem`).
    // Notice broken items remain in `item_set_effects_like_cpp()` (`Player.cpp:8234`),
    // so set bonus auras persist on break and only toggle on actual equip/unequip.
    let after_item_set_spells = collect_active_item_set_bonus_spells_like_cpp(host, true);
    for &spell_id in &before.active_item_set_spells {
        if after_item_set_spells.contains(&spell_id) {
            continue;
        }
        if let Some(visible_auras) = host.hub_ref().resolved_player_visible_auras_like_cpp() {
            let mut slots: Vec<u8> = visible_auras
                .values()
                .filter_map(|aura| (aura.spell_id == spell_id).then_some(aura.slot))
                .collect();
            slots.sort_unstable();
            for slot in slots {
                if session_aura_application_cx_like_cpp(host)
                    .remove_aura_like_cpp(slot)
                    .is_ok()
                {
                    changed += 1;
                }
            }
        }
    }

    if let Some(player_guid) = host.player_guid() {
        for &spell_id in &after_item_set_spells {
            if host
                .hub_ref()
                .player_has_visible_aura_spell_like_cpp(spell_id)
                != Some(false)
            {
                continue;
            }
            let effect_mask = host
                .hub_ref()
                .catalogs
                .spell_store()
                .and_then(|store| store.get(spell_id))
                .map(unit_owned_apply_aura_effect_mask_like_cpp)
                .unwrap_or(0x0000_0001)
                .max(0x0000_0001);
            if session_aura_application_cx_like_cpp(host)
                .apply_aura_with_effect_mask_like_cpp(
                    spell_id,
                    player_guid,
                    0,
                    AFLAG_NOCASTER_LIKE_CPP | 0x0000_0100 | 0x0000_0200,
                    effect_mask,
                )
                .is_ok()
            {
                changed += 1;
            }
        }
    }

    changed
}

/// Apply C++ `Player::DurabilityPointLossForEquipSlot(slot)` (`Player.cpp:4620-4627`),
/// and if the item breaks (`>0 -> 0`), strip its equip-spell and enchantment auras
/// while preserving `ItemSet` bonuses (`Player.cpp:8234`).
pub fn apply_combat_durability_wear_for_slot_like_cpp<H>(
    host: &mut H,
    slot: u8,
) -> Option<DurabilitySlotChangeLikeCpp>
where
    H: TrainerSessionHostLikeCpp + VendorSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    let change = apply_represented_durability_point_loss_for_equip_slot_like_cpp(host, slot);
    if !change.changed {
        return None;
    }
    if change.became_broken {
        let _ = strip_removed_or_broken_equipped_item_auras_like_cpp(host, &before);
    }
    Some(change)
}

/// Roll C++ `Unit::DealDamage` (`Unit.cpp:1012-1054`) combat durability wear
/// (`roll_chance_f(sWorld->getRate(RATE_DURABILITY_LOSS_DAMAGE))` -> random equip
/// slot `0..EQUIPMENT_SLOT_END`).
pub fn roll_combat_durability_wear_like_cpp<H>(
    host: &mut H,
    spell_no_durability_loss: bool,
) -> Option<DurabilitySlotChangeLikeCpp>
where
    H: TrainerSessionHostLikeCpp + VendorSessionHostLikeCpp,
{
    if spell_no_durability_loss {
        return None;
    }
    let chance = host
        .hub_ref()
        .config
        .death_policy_like_cpp
        .durability_loss_damage_chance;
    if !chance.is_finite() || chance <= 0.0 {
        return None;
    }
    let hit = if chance >= 100.0 {
        true
    } else {
        (wow_core::urand_like_cpp(0, 99_999) as f32 / 1_000.0) < chance
    };
    if !hit {
        return None;
    }
    let slot = wow_core::urand_like_cpp(0, u32::from(EQUIPMENT_SLOT_END.saturating_sub(1))) as u8;
    apply_combat_durability_wear_for_slot_like_cpp(host, slot)
}

/// C++ `Unit::DealDamage` (`Unit.cpp:1036-1103`) nonlethal direct-damage hook on
/// a player victim: triggers cast/channel pushback or interruption and rolls
/// combat durability wear on hit taken.
pub fn on_player_direct_damage_taken_like_cpp<H>(
    host: &mut H,
    attacker_guid: ObjectGuid,
    damage_taken: u32,
) where
    H: TrainerSessionHostLikeCpp
        + VendorSessionHostLikeCpp
        + wow_world_spell::PlayerCastHostLikeCpp,
{
    let _ = wow_world_spell::apply_damage_pushback_and_interrupt_like_cpp(
        host,
        attacker_guid,
        damage_taken,
        None,
        false,
    );
    if damage_taken > 0 {
        let _ = roll_combat_durability_wear_like_cpp(host, false);
    }
}

/// Wrapper around `handle_repair_item_with_generator_like_cpp` that reconciles live
/// equip-spell and enchantment auras when broken items are repaired (`P2.205`).
pub async fn handle_repair_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    repair: wow_packet::packets::misc::RepairItem,
) where
    H: LoadedItemModsHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_repair_item_with_generator_like_cpp(
        host,
        item_guid_generator,
        repair,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_autobank_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    packet: wow_packet::packets::misc::AutoBankItem,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_autobank_item_with_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawns,
        packet,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_autostore_bank_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    packet: wow_packet::packets::misc::AutoStoreBankItem,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_autostore_bank_item_with_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawns,
        packet,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_swap_inv_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    swap: wow_packet::packets::item::SwapInvItem,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_swap_inv_item_with_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawns,
        swap,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_auto_equip_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    equip: wow_packet::packets::item::AutoEquipItem,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_auto_equip_item_with_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawns,
        equip,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_auto_equip_item_slot_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    equip: wow_packet::packets::item::AutoEquipItemSlot,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_auto_equip_item_slot_with_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawns,
        equip,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_swap_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    swap: wow_packet::packets::item::SwapItem,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_swap_item_with_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawns,
        swap,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_auto_store_bag_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    store: wow_packet::packets::item::AutoStoreBagItem,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_auto_store_bag_item_with_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawns,
        store,
    )
    .await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}

pub async fn handle_destroy_item_and_sync_auras_like_cpp<H>(
    host: &mut H,
    destroy: wow_packet::packets::item::DestroyItemPkt,
) where
    H: LoadedItemModsHostLikeCpp + wow_world_inventory::ItemSessionHostLikeCpp,
{
    let before = snapshot_equipped_items_like_cpp(host);
    wow_world_inventory::handle_destroy_item(host, destroy).await;
    sync_live_equipped_item_auras_and_sets_like_cpp(host, &before);
}
