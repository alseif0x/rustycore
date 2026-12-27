// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `CMSG_USE_ITEM` (`0x3298`) — item-use admission and shared spell cast execution (#36).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Handlers/SpellHandler.cpp:46-64` (`WorldSession::HandleUseItemOpcode`)
//! - `Entities/Player/Player.cpp:29225-29311` (`Player::ProcessItemCast`)
//! - `Entities/Player/Player.cpp:8433-8501` (`Player::CastItemUseSpell`)
//! - `Entities/Player/Player.cpp:11069-11125` (`Player::CanUseItem`)
//! - `Spells/Spell.cpp:5310-5376` (`Spell::TakeCastItem`)
//! - `Spells/Spell.cpp:7214-7340` (`Spell::CheckItems`)

use tracing::{debug, warn};
use wow_constants::item::{
    InventoryResult, InventoryType, ItemBondingType, ItemClass, ItemFlags, ItemFlags2,
    ItemUpdateState,
};
use wow_constants::unit::UnitFlags;
use wow_constants::{ClientOpcodes, PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::spell::attributes::SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL;
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_ENERGIZE, SPELL_EFFECT_HEAL};
use wow_entities::{EQUIPMENT_SLOT_END, INVENTORY_SLOT_BAG_0, SpellCastMetadata};
use wow_packet::ClientPacket;
use wow_packet::packets::item::InventoryChangeFailure;
use wow_packet::packets::spell::{CastFailed, SpellCastVisual, UseItemRequest};
use wow_world_core::session::ProgressionCatalogsLikeCpp;
use wow_world_core::session::map_admission::PlayerGridLoadResolverLikeCpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::PlayerCastHostLikeCpp;

const ITEM_SPELLTRIGGER_ON_USE_LIKE_CPP: i8 = 0;
const TARGET_UNIT_PET_LIKE_CPP: u32 = 5;

fn send_use_item_equip_error_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &mut H,
    result: InventoryResult,
    item_guid: ObjectGuid,
    level: u32,
) {
    host.send_packet(&InventoryChangeFailure {
        bag_result: result,
        item: [item_guid, ObjectGuid::EMPTY],
        container_b_slot: 0,
        src_container: ObjectGuid::EMPTY,
        dst_container: ObjectGuid::EMPTY,
        src_slot: 0,
        level,
        limit_category: 0,
    });
}

fn send_use_item_cast_failed_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &mut H,
    cast_id: ObjectGuid,
    spell_id: i32,
    visual: SpellCastVisual,
    reason: SpellCastResult,
) {
    host.send_packet(&CastFailed {
        cast_id,
        spell_id,
        visual,
        reason: reason as i32,
        fail_arg1: 0,
        fail_arg2: 0,
    });
}

fn is_item_equipped_pos_like_cpp(pack_slot: u8, slot: u8) -> bool {
    pack_slot == INVENTORY_SLOT_BAG_0 && slot < EQUIPMENT_SLOT_END
}

fn power_type_from_misc_like_cpp(misc_value: i32) -> Option<PowerType> {
    match misc_value {
        0 => Some(PowerType::Mana),
        1 => Some(PowerType::Rage),
        2 => Some(PowerType::Focus),
        3 => Some(PowerType::Energy),
        4 => Some(PowerType::ComboPoints),
        5 => Some(PowerType::Runes),
        6 => Some(PowerType::RunicPower),
        _ => None,
    }
}

/// Checks C++ `Spell::CheckItems` (`Spell.cpp:7241-7289`) consumable full-health
/// and full-power short-circuits when targeting a unit.
fn check_consumable_full_vitals_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) -> Option<SpellCastResult> {
    let spell_store = host.hub_ref().catalogs.spell_store()?;
    let difficulty = host.core().current_map_difficulty_id_like_cpp();
    let difficulties = host
        .hub_ref()
        .catalogs
        .difficulty_store()
        .map(AsRef::as_ref);
    let effect_rows = wow_data::spell::resolve_spell_effect_rows(
        spell_store,
        spell_info.spell_id,
        difficulty,
        difficulties,
    )
    .ok();

    let (is_full_health, powers_full) = if target_guid == player_guid || target_guid.is_empty() {
        host.core()
            .with_owned_player_like_cpp(|player| {
                let unit = player.unit();
                let full_hp =
                    unit.data().health >= unit.data().max_health && unit.data().max_health > 0;
                let mut full_powers = [false; 7];
                for idx in 0..7 {
                    if let Some(pt) = power_type_from_misc_like_cpp(idx as i32) {
                        let max_p = unit.get_max_power(pt);
                        full_powers[idx] = max_p > 0 && unit.get_power(pt) >= max_p;
                    }
                }
                (full_hp, full_powers)
            })
            .unwrap_or((false, [false; 7]))
    } else {
        return None;
    };

    let mut fail_reason: Option<SpellCastResult> = None;
    if let Some(rows) = effect_rows
        && !rows.is_empty()
    {
        for eff in rows {
            if eff.implicit_target_1 == TARGET_UNIT_PET_LIKE_CPP {
                continue;
            }
            if eff.effect == SPELL_EFFECT_HEAL {
                if is_full_health {
                    fail_reason = Some(SpellCastResult::AlreadyAtFullHealth);
                    continue;
                } else {
                    return None;
                }
            }
            if eff.effect == SPELL_EFFECT_ENERGIZE {
                let idx = usize::try_from(eff.effect_misc_value_1).ok();
                let is_full = idx
                    .and_then(|i| powers_full.get(i).copied())
                    .unwrap_or(true);
                if is_full {
                    fail_reason = Some(SpellCastResult::AlreadyAtFullPower);
                    continue;
                } else {
                    return None;
                }
            }
        }
        return fail_reason;
    }

    // Fallback to primary SpellInfo effect when SpellEffect rows are absent in minimal test catalogs.
    if spell_info.effect_type == SPELL_EFFECT_HEAL && is_full_health {
        return Some(SpellCastResult::AlreadyAtFullHealth);
    }
    if spell_info.effect_type == SPELL_EFFECT_ENERGIZE && powers_full[0] {
        return Some(SpellCastResult::AlreadyAtFullPower);
    }
    None
}

/// Client opcode entry routed through the shared spell-cast catalog context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellCastEntryKindLikeCpp {
    /// `CMSG_CAST_SPELL` (`SpellHandler.cpp:228`).
    CastSpell,
    /// `CMSG_USE_ITEM` (`SpellHandler.cpp:46`).
    UseItem,
}

/// Dispatches `CMSG_CAST_SPELL` or `CMSG_USE_ITEM` using the same catalog bundle.
pub async fn handle_spell_cast_entry_with_catalogs_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &mut H,
    area_trigger_catalogs: &H::AreaTriggerCatalogsLikeCpp,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    progression: &ProgressionCatalogsLikeCpp,
    player_grid_loader: &PlayerGridLoadResolverLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    kind: SpellCastEntryKindLikeCpp,
    pkt: wow_packet::WorldPacket,
) {
    match kind {
        SpellCastEntryKindLikeCpp::CastSpell => {
            super::handle_cast_spell_with_catalogs_like_cpp(
                host,
                area_trigger_catalogs,
                creature_spawn_catalogs,
                progression,
                player_grid_loader,
                item_guid_generator,
                pkt,
            )
            .await
        }
        SpellCastEntryKindLikeCpp::UseItem => {
            handle_use_item_with_catalogs_like_cpp(
                host,
                area_trigger_catalogs,
                creature_spawn_catalogs,
                progression,
                player_grid_loader,
                item_guid_generator,
                pkt,
            )
            .await
        }
    }
    let _ = crate::aura_session::drain_and_execute_aura_trigger_spells_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;
}

/// Handle `CMSG_USE_ITEM` (`0x3298`).
///
/// Validates the physical item at `(pack_slot, slot)` (`Player::ProcessItemCast`),
/// enforces `CanUseItem`, combat/arena/binding/charges/consumable-vitals gates,
/// resolves the `ITEM_SPELLTRIGGER_ON_USE` spell (`Player::CastItemUseSpell`),
/// and executes through the shared normal cast pipeline (`prepare_client_item_use_like_cpp`
/// + `server_normal_pre_go_like_cpp` + `take_server_normal_cast_item_like_cpp`).
pub async fn handle_use_item_with_catalogs_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &mut H,
    area_trigger_catalogs: &H::AreaTriggerCatalogsLikeCpp,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    progression: &ProgressionCatalogsLikeCpp,
    player_grid_loader: &PlayerGridLoadResolverLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    mut pkt: wow_packet::WorldPacket,
) {
    let Some(player_guid) = host.player_guid() else {
        warn!("handle_use_item: no player_guid");
        return;
    };

    let req = match UseItemRequest::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!(
                account = host.core().account_id,
                "Failed to parse CMSG_USE_ITEM: {error}"
            );
            return;
        }
    };

    // C++ `SpellHandler.cpp:49`: ignore while controlling another unit.
    if host.core().player_is_possessing_like_cpp() {
        return;
    }

    // C++ `SpellHandler.cpp:53-58`: skip invalid spell IDs right away.
    if host
        .hub_ref()
        .catalogs
        .spell_store()
        .and_then(|store| store.get(req.cast.spell_id))
        .is_none()
    {
        warn!(
            account = host.core().account_id,
            spell_id = req.cast.spell_id,
            "HandleUseItemOpcode: attempted to cast non-existing spell"
        );
        return;
    }

    debug!(
        account = host.core().account_id,
        pack_slot = req.pack_slot,
        slot = req.slot,
        cast_item = ?req.cast_item,
        spell_id = req.cast.spell_id,
        "CMSG_USE_ITEM"
    );

    if let Some(move_update) = req.cast.move_update.clone() {
        wow_world_entities::handle_movement_info_with_catalogs_like_cpp(
            host,
            area_trigger_catalogs,
            creature_spawn_catalogs,
            progression,
            player_grid_loader,
            Some(ClientOpcodes::MoveStop),
            move_update,
            item_guid_generator,
        )
        .await;
    }

    // 1. Resolve physical item at (pack_slot, slot) and verify GUID match (`Player.cpp:29227-29238`).
    let item_snapshot = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let found_guid = player.get_item_by_pos(req.pack_slot, req.slot)?;
            if found_guid != req.cast_item {
                return None;
            }
            let item = player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&found_guid)?;
            if item.owner_guid() != player.guid()
                || item.is_in_trade()
                || item.update_state() == ItemUpdateState::Removed
            {
                return None;
            }
            let unit = player.unit();
            let in_combat = (unit.data().flags & UnitFlags::IN_COMBAT.bits()) != 0
                || unit.subsystems().combat.has_combat();
            Some((
                found_guid,
                item.object().entry(),
                item.data().spell_charges,
                item.is_soul_bound(),
                unit.is_alive(),
                in_combat,
            ))
        })
        .flatten();

    let Some((
        item_guid,
        item_entry,
        item_spell_charges,
        is_soul_bound,
        player_alive,
        player_in_combat,
    )) = item_snapshot
    else {
        send_use_item_equip_error_like_cpp(
            host,
            InventoryResult::ItemNotFound,
            ObjectGuid::EMPTY,
            0,
        );
        return;
    };
    let player_level = host.hub_ref().player_level_like_cpp();
    let player_race = host.hub_ref().player_race_like_cpp();
    let player_class = host.hub_ref().player_class_like_cpp();

    // 2. Lookup item template + sparse/search metadata (`Player.cpp:29240-29260`).
    let Some(template) = host.hub_ref().catalogs.item_storage_template(item_entry) else {
        send_use_item_equip_error_like_cpp(host, InventoryResult::ItemNotFound, item_guid, 0);
        return;
    };

    // Equipped-only items cannot be used from bags (`Player.cpp:29248`).
    if template.inventory_type != InventoryType::NonEquip
        && !is_item_equipped_pos_like_cpp(req.pack_slot, req.slot)
    {
        send_use_item_equip_error_like_cpp(host, InventoryResult::ItemNotFound, item_guid, 0);
        return;
    }

    // `Player::CanUseItem` core gates (`Player.cpp:11069-11125`).
    if !player_alive {
        send_use_item_equip_error_like_cpp(host, InventoryResult::PlayerDead, item_guid, 0);
        return;
    }

    let sparse_template = host
        .hub_ref()
        .catalogs
        .items
        .stats_store
        .as_ref()
        .and_then(|s| s.sparse_template(item_entry))
        .copied();
    let search_template = host
        .hub_ref()
        .catalogs
        .items
        .search_name_store
        .as_ref()
        .and_then(|s| s.get(item_entry))
        .cloned();
    let item_level = host
        .hub_ref()
        .catalogs
        .items
        .stats_store
        .as_ref()
        .and_then(|s| s.random_property_template(item_entry))
        .map(|r| u32::from(r.item_level))
        .unwrap_or(0);

    if let Some(search) = search_template {
        if search.required_level > 0 {
            let req_lvl = u8::try_from(search.required_level).unwrap_or(u8::MAX);
            if player_level < req_lvl {
                send_use_item_equip_error_like_cpp(
                    host,
                    InventoryResult::CantEquipLevelI,
                    item_guid,
                    u32::from(req_lvl),
                );
                return;
            }
        }
        if search.allowable_race != 0 && search.allowable_race != -1 {
            let race_mask = player_race
                .checked_sub(1)
                .and_then(|shift| 1i64.checked_shl(u32::from(shift)))
                .unwrap_or(0);
            if (search.allowable_race & race_mask) == 0 {
                send_use_item_equip_error_like_cpp(
                    host,
                    InventoryResult::CantEquipEver,
                    item_guid,
                    0,
                );
                return;
            }
        }
    }

    if let Some(sparse) = sparse_template {
        if sparse.allowable_class != 0 && sparse.allowable_class != -1 {
            let class_mask = player_class
                .checked_sub(1)
                .and_then(|shift| 1i16.checked_shl(u32::from(shift)))
                .unwrap_or(0);
            if (sparse.allowable_class & class_mask) == 0 {
                send_use_item_equip_error_like_cpp(
                    host,
                    InventoryResult::CantEquipEver,
                    item_guid,
                    0,
                );
                return;
            }
        }
        if (sparse.flags[1] & (ItemFlags2::InternalItem as u32)) != 0 {
            send_use_item_equip_error_like_cpp(host, InventoryResult::CantEquipEver, item_guid, 0);
            return;
        }
    }

    // 3. Resolve `ITEM_SPELLTRIGGER_ON_USE` effect (`Player::CastItemUseSpell`, `Player.cpp:8435-8465`).
    let is_legacy = template.flags.contains(ItemFlags::LEGACY);
    let on_use_effect = if is_legacy {
        None
    } else {
        host.hub_ref()
            .catalogs
            .items
            .effect_store
            .as_ref()
            .and_then(|store| {
                store
                    .item_effects_for_item_id_like_cpp(item_entry)
                    .into_iter()
                    .find(|eff| eff.trigger_type == ITEM_SPELLTRIGGER_ON_USE_LIKE_CPP)
            })
    };

    let Some(on_use_effect) = on_use_effect else {
        send_use_item_cast_failed_like_cpp(
            host,
            req.cast.cast_id,
            req.cast.spell_id,
            req.cast.visual,
            SpellCastResult::CantDoThatRightNow,
        );
        return;
    };

    let effective_spell_id = on_use_effect.spell_id;
    let Some(spell_info) = host
        .hub_ref()
        .catalogs
        .spell_store()
        .and_then(|store| store.get(effective_spell_id))
        .cloned()
    else {
        warn!(
            account = host.core().account_id,
            item_entry,
            spell_id = effective_spell_id,
            "Player::CastItemUseSpell: item has unknown ON_USE spell"
        );
        return;
    };

    // 4. Combat restriction (`Player.cpp:29275-29288`).
    if player_in_combat {
        let not_in_combat = host.hub_ref().catalogs.spell_store().is_some_and(|store| {
            store.has_attribute0_like_cpp(
                effective_spell_id,
                SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL,
            )
        });
        if not_in_combat {
            send_use_item_equip_error_like_cpp(host, InventoryResult::NotInCombat, item_guid, 0);
            return;
        }
    }

    // 5. Remaining item charges check (`Spell::CheckItems`).
    if on_use_effect.charges != 0 {
        let charge_slot = usize::from(on_use_effect.legacy_slot_index);
        if charge_slot < item_spell_charges.len() && item_spell_charges[charge_slot] == 0 {
            send_use_item_cast_failed_like_cpp(
                host,
                req.cast.cast_id,
                effective_spell_id,
                req.cast.visual,
                SpellCastResult::NoChargesRemain,
            );
            return;
        }
    }

    // 6. Consumable full-health / full-power check (`Spell.cpp:7241-7289`).
    let target_guid = if req.cast.target.unit.is_empty() {
        player_guid
    } else {
        req.cast.target.unit
    };
    if template.class_id == ItemClass::Consumable
        && let Some(full_reason) =
            check_consumable_full_vitals_like_cpp(host, &spell_info, target_guid, player_guid)
    {
        send_use_item_cast_failed_like_cpp(
            host,
            req.cast.cast_id,
            effective_spell_id,
            req.cast.visual,
            full_reason,
        );
        return;
    }

    // 7. Bind-on-use / BoA / Quest binding (`Player.cpp:29291-29299`).
    if !is_soul_bound
        && matches!(
            template.bonding,
            ItemBondingType::OnUse | ItemBondingType::OnAcquire | ItemBondingType::Quest
        )
    {
        let _ = host.core().with_owned_player_mut_like_cpp(|player| {
            if let Some(item) = player
                .inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&item_guid)
            {
                item.set_binding(true);
                item.set_state(ItemUpdateState::Changed);
            }
        });
    }

    // 8. Enter shared cast preparation and execution (`Player::CastItemUseSpell`).
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let metadata = SpellCastMetadata {
        from_client: true,
        misc: req.cast.misc,
        cast_item_guid: Some(item_guid),
        cast_item_entry: Some(item_entry),
        cast_item_level: Some(item_level),
        request_has_trajectory_like_cpp: req.cast.has_trajectory_like_cpp,
        request_trajectory_pitch_like_cpp: req.cast.trajectory_pitch_like_cpp,
        request_trajectory_speed_like_cpp: req.cast.trajectory_speed_like_cpp,
        ..SpellCastMetadata::default()
    };
    let target_data = crate::spell_cast_adapter::retain_targets(req.cast.target);

    match crate::player_cast::prepare_client_item_use_like_cpp(
        host,
        effective_spell_id,
        difficulty_id,
        req.cast.cast_id,
        target_guid,
        target_data,
        metadata,
    ) {
        crate::player_cast::ServerNormalPrepareOutcomeLikeCpp::Rejected => {}
        crate::player_cast::ServerNormalPrepareOutcomeLikeCpp::Unavailable(reason) => {
            warn!(
                account = host.core().account_id,
                item_entry,
                spell_id = effective_spell_id,
                reason,
                "CMSG_USE_ITEM preparation unavailable"
            );
        }
        crate::player_cast::ServerNormalPrepareOutcomeLikeCpp::Started => {
            // Timed item cast (e.g. Hearthstone) stays installed on Player for the cast driver.
        }
        crate::player_cast::ServerNormalPrepareOutcomeLikeCpp::Instant => {
            let Some(cast) = super::take_ready_player_cast_like_cpp(host) else {
                warn!(
                    account = host.core().account_id,
                    spell_id = effective_spell_id,
                    "Instant item-use cast disappeared before execution"
                );
                return;
            };
            if let Err(reason) = crate::execution_session::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                cast.spell_id,
                cast.target_guid,
                cast.cast_id,
                crate::spell_cast_adapter::present_visual(cast.spell_visual.clone()),
                crate::spell_cast_adapter::present_targets(cast.target_data),
                cast.metadata,
            )
            .await
            {
                warn!(
                    account = host.core().account_id,
                    spell_id = cast.spell_id,
                    reason,
                    "Instant item-use spell execution failed"
                );
            }
        }
        crate::player_cast::ServerNormalPrepareOutcomeLikeCpp::Direct(cast) => {
            let _ = crate::execution_session::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                cast.spell_id,
                cast.target_guid,
                cast.cast_id,
                crate::spell_cast_adapter::present_visual(cast.spell_visual),
                crate::spell_cast_adapter::present_targets(cast.target_data),
                cast.metadata,
            )
            .await;
        }
    }
}
