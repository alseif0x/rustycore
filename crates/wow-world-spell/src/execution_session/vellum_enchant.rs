// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.218 Enchanting Vellum scroll checks and execution
//! (`Spell.cpp:7472-7489`, `SpellEffects.cpp:2358-2375`, `Item.cpp:1064-1096`).

use wow_constants::{InventoryResult, ItemUpdateState, SpellCastResult};
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::spell::spell_effect_types as effect_types;
use wow_entities::{
    INVENTORY_SLOT_BAG_END, INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_START, SpellCastMetadata,
};
use wow_packet::packets::item::InventoryChangeFailure;
use wow_packet::packets::spell::{CastFailed, SpellCastVisual, SpellTargetData};
use wow_packet::packets::update::UpdateObject;

use super::SpellExecutionHostLikeCpp;
use super::profession_effects::apply_create_item_effect_like_cpp;
use super::profession_loot_signals::player_backpack_slot_end_like_cpp;

fn item_is_vellum_like_cpp<H: SpellExecutionHostLikeCpp>(host: &H, item_entry: u32) -> bool {
    host.hub_ref()
        .catalogs
        .items
        .stats_store
        .as_deref()
        .and_then(|store| store.sparse_template(item_entry))
        .is_some_and(|tpl| tpl.is_vellum_like_cpp())
}

fn item_has_no_reagent_cost_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    item_entry: u32,
) -> bool {
    host.hub_ref()
        .catalogs
        .items
        .stats_store
        .as_deref()
        .and_then(|store| store.sparse_template(item_entry))
        .is_some_and(|tpl| tpl.has_no_reagent_cost_like_cpp())
}

/// C++ `Spell::EffectEnchantItemPerm` (`SpellEffects.cpp:2374-2375`):
/// grant craft skill-up on permanent enchantment unless cast from a scroll (`ITEM_FLAG_NO_REAGENT_COST`).
#[must_use]
pub(super) fn should_award_perm_enchant_craft_skill_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    cast_item_entry: Option<u32>,
) -> bool {
    !cast_item_entry.is_some_and(|entry| item_has_no_reagent_cost_like_cpp(host, entry))
}

/// Check whether the player has room to store `1` crafted enchant scroll of `item_entry`
/// across 3.4.3 backpack (`INVENTORY_SLOT_ITEM_START..backpack_end`, default `35..51`)
/// and equipped bags (`INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END`, `30..34`),
/// matching `create_item_in_player_inventory_like_cpp`.
fn can_store_new_enchant_scroll_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    item_entry: u32,
) -> bool {
    let max_stack = host
        .hub_ref()
        .catalogs
        .item_storage_template(item_entry)
        .map(|tpl| tpl.max_stack_size.max(1))
        .unwrap_or(1);
    let bag_slot_counts: Vec<(u8, u8)> = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let inv = player.inventory_runtime_like_cpp();
            (INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END)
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

    host.core()
        .with_owned_player_like_cpp(|player| {
            let backpack_end = player_backpack_slot_end_like_cpp(player);
            let inv = player.inventory_runtime_like_cpp();
            if max_stack > 1 {
                for obj in inv.item_objects().values() {
                    if obj.update_state() != ItemUpdateState::Removed
                        && obj.object().entry() == item_entry
                        && obj.count() < max_stack
                    {
                        return true;
                    }
                }
            }
            for slot in INVENTORY_SLOT_ITEM_START..backpack_end {
                if player
                    .get_item_by_pos(wow_entities::INVENTORY_SLOT_BAG_0, slot)
                    .is_none()
                    && !inv.inventory_items().contains_key(&slot)
                {
                    return true;
                }
            }
            for &(bag_slot, slot_count) in &bag_slot_counts {
                let Some(bag_rec) = inv.inventory_items().get(&bag_slot) else {
                    continue;
                };
                let bag_guid = bag_rec.guid;
                for sub_slot in 0..slot_count {
                    let occupied = inv.item_objects().values().any(|obj| {
                        obj.update_state() != ItemUpdateState::Removed
                            && obj.data().contained_in == bag_guid
                            && obj.slot() == sub_slot
                    });
                    if !occupied {
                        return true;
                    }
                }
            }
            false
        })
        .unwrap_or(true)
}

fn send_enchant_cast_failed<H: SpellExecutionHostLikeCpp>(
    host: &H,
    cast_id: ObjectGuid,
    spell_id: i32,
    visual: &SpellCastVisual,
    reason: SpellCastResult,
) {
    host.send_packet(&CastFailed {
        cast_id,
        spell_id,
        visual: visual.clone(),
        reason: reason as i32,
        fail_arg1: 0,
        fail_arg2: 0,
    });
}

/// C++ `Spell::CheckCast` enchant/vellum gates (`Spell.cpp:7472-7525`) and
/// `Item::IsFitToSpellRequirements` (`Item.cpp:1064-1096`).
#[allow(clippy::too_many_arguments)]
pub(super) fn check_enchant_item_cast_prerequisites_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    cast_id: ObjectGuid,
    visual: &SpellCastVisual,
    target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
) -> bool {
    if metadata.trigger_cast_flags_like_cpp & wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP != 0 {
        return true;
    }
    if target_data.item.is_empty() {
        return true;
    }

    let difficulty_id = metadata
        .actual_spell_difficulty_id_like_cpp
        .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp());

    let mut perm_enchant_item_type: Option<i32> = None;
    let mut is_enchant_spell = false;
    let effects = host
        .hub_ref()
        .catalogs
        .spell_store()
        .and_then(|store| {
            store.effects_for_difficulty_like_cpp(
                spell_info.spell_id,
                difficulty_id,
                host.hub_ref()
                    .catalogs
                    .difficulty_store()
                    .map(AsRef::as_ref),
            )
        })
        .unwrap_or_else(|| spell_info.effects());

    for (idx, eff) in effects.iter().enumerate() {
        match eff.effect {
            effect_types::SPELL_EFFECT_ENCHANT_ITEM => {
                is_enchant_spell = true;
                let item_type = host
                    .hub_ref()
                    .catalogs
                    .spell_store()
                    .map(|s| {
                        s.effect_item_type_like_cpp(spell_info.spell_id, difficulty_id, idx as u32)
                    })
                    .unwrap_or(0);
                if perm_enchant_item_type.is_none() {
                    perm_enchant_item_type = Some(item_type);
                }
            }
            effect_types::SPELL_EFFECT_ENCHANT_ITEM_TEMPORARY
            | effect_types::SPELL_EFFECT_ENCHANT_ITEM_PRISMATIC => {
                is_enchant_spell = true;
            }
            _ => {}
        }
    }

    if !is_enchant_spell {
        return true;
    }

    let owned_target_entry = host.core().with_owned_player_like_cpp(|player| {
        player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&target_data.item)
            .map(|item| item.object().entry())
    });

    let Some(Some(target_entry)) = owned_target_entry else {
        return true;
    };

    let target_is_vellum = item_is_vellum_like_cpp(host, target_entry);

    if let Some(effect_item_type) = perm_enchant_item_type
        && effect_item_type > 0
        && target_is_vellum
    {
        // C++ `Spell.cpp:7479-7481`: cannot enchant a vellum from a scroll (`ITEM_FLAG_NO_REAGENT_COST`).
        if metadata
            .cast_item_entry
            .is_some_and(|entry| item_has_no_reagent_cost_like_cpp(host, entry))
        {
            send_enchant_cast_failed(
                host,
                cast_id,
                spell_info.spell_id,
                visual,
                SpellCastResult::TotemCategory,
            );
            return false;
        }
        // C++ `Spell.cpp:7482-7488`: verify inventory capacity before consuming vellum.
        if let Ok(scroll_entry) = u32::try_from(effect_item_type)
            && !can_store_new_enchant_scroll_like_cpp(host, scroll_entry)
        {
            host.send_packet(&InventoryChangeFailure {
                bag_result: InventoryResult::InvFull,
                item: [ObjectGuid::EMPTY, ObjectGuid::EMPTY],
                container_b_slot: 0,
                src_container: ObjectGuid::EMPTY,
                dst_container: ObjectGuid::EMPTY,
                src_slot: 0,
                level: 0,
                limit_category: 0,
            });
            send_enchant_cast_failed(
                host,
                cast_id,
                spell_info.spell_id,
                visual,
                SpellCastResult::DontReport,
            );
            return false;
        }
    }

    // C++ `Item::IsFitToSpellRequirements` (`Item.cpp:1064-1096`): vellum bypasses equipment class/invtype.
    if let Some(equipped) = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_equipped_items_store
        .as_deref()
        .and_then(|store| {
            store
                .entry_for_spell_id_like_cpp(spell_info.spell_id)
                .cloned()
        })
        && host.hub_ref().catalogs.item_store().is_some()
        && !host
            .hub_ref()
            .catalogs
            .represented_item_fits_enchant_spell_requirements_like_cpp(
                target_entry,
                &equipped,
                true,
            )
    {
        send_enchant_cast_failed(
            host,
            cast_id,
            spell_info.spell_id,
            visual,
            SpellCastResult::BadTargets,
        );
        return false;
    }

    true
}

/// C++ `Spell::EffectEnchantItemPerm` vellum branch (`SpellEffects.cpp:2359-2370`):
/// if `target_item_guid` is a vellum and `effect_item_type > 0`, consumes 1 vellum,
/// publishes the stack decrement or out-of-range destroy update, creates 1 scroll via
/// `apply_create_item_effect_like_cpp` (which triggers `UpdateCraftSkill` & `AcquireItem`),
/// and returns `true` so permanent enchanting is skipped.
#[allow(clippy::too_many_arguments)]
pub(super) fn try_execute_vellum_enchant_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &ObjectGuidGenerator,
    spell_id: i32,
    effect_item_type: i32,
    target_item_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
) -> bool {
    if effect_item_type <= 0 || target_item_guid.is_empty() || caster_guid != player_guid {
        return false;
    }

    let Some(Some(target_entry)) = host.core().with_owned_player_like_cpp(|player| {
        player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&target_item_guid)
            .map(|item| item.object().entry())
    }) else {
        return false;
    };

    if !item_is_vellum_like_cpp(host, target_entry) {
        return false;
    }

    // Consume 1 vellum from the target stack (`Player::DestroyItemCount(itemTarget, 1, true)`).
    enum VellumConsumeOutcome {
        Decremented(u32),
        Destroyed(wow_entities::PlayerValuesUpdate),
    }
    let consumed = host.core().mutate_canonical_player_like_cpp(|player| {
        let inv = player.inventory_runtime_mut_like_cpp();
        let current_count = inv
            .item_objects()
            .get(&target_item_guid)
            .map(|item| item.count())
            .unwrap_or(0);
        if current_count == 0 {
            return None;
        }
        let remaining = current_count - 1;
        if remaining == 0 {
            let bag_and_slot = inv
                .item_objects()
                .get(&target_item_guid)
                .map(|item| (item.container_guid(), item.bag_slot(), item.slot()));
            let slot = inv
                .inventory_items()
                .iter()
                .find_map(|(&slot, rec)| (rec.guid == target_item_guid).then_some(slot));
            if let Some(slot) = slot {
                inv.remove_item_from_slot_like_cpp(slot);
            }
            inv.remove_item_object_like_cpp(target_item_guid);
            if let Some(slot) = slot {
                let _ = player.remove_top_level_item(slot);
            } else if let Some((container_guid, bag_slot, inner_slot)) = bag_and_slot
                && !container_guid.is_empty()
            {
                let _ = player.remove_bag_item(bag_slot, inner_slot);
            }
            Some(VellumConsumeOutcome::Destroyed(player.values_update(true)))
        } else {
            if let Some(item) = inv.item_objects_mut().get_mut(&target_item_guid) {
                item.set_count(remaining);
                if item.update_state() != ItemUpdateState::New {
                    item.set_state(ItemUpdateState::Changed);
                }
            }
            Some(VellumConsumeOutcome::Decremented(remaining))
        }
    });

    let Some(Some(outcome)) = consumed else {
        return true;
    };

    let map_id = host.core().player_map_id_like_cpp();
    match outcome {
        VellumConsumeOutcome::Decremented(remaining) => {
            host.send_packet(&UpdateObject::item_stack_count_update(
                target_item_guid,
                map_id,
                remaining,
            ));
        }
        VellumConsumeOutcome::Destroyed(values_update) => {
            host.core()
                .send_player_values_update_like_cpp(&values_update);
            host.send_packet(&UpdateObject::out_of_range_objects(
                vec![target_item_guid],
                map_id,
            ));
        }
    }

    apply_create_item_effect_like_cpp(
        host,
        item_guid_generator,
        spell_id,
        effect_item_type,
        1,
        caster_guid,
        player_guid,
        player_guid,
    );
    true
}
