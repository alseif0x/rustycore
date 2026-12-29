// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 live auto-repeat ranged combat (`CURRENT_AUTOREPEAT_SPELL`: Hunter
//! `Auto Shot` `75` & Wand `Shoot` `5019` + `SMSG_CANCEL_AUTO_REPEAT` `0x26DE`)
//! and on-next-swing melee spells (`CURRENT_MELEE_SPELL`: `Heroic Strike`,
//! `Cleave`, `Maul`, `Raptor Strike`, `Rune Strike`) for Wave P2.189.
//!
//! C++ anchors:
//! - `Unit.cpp:2185-2186` (`Unit::AttackerStateUpdate` `CURRENT_MELEE_SPELL`)
//! - `Unit.cpp:2840-2841, 2897-2930` (`Unit::_UpdateAutoRepeatSpell`)
//! - `Spell.cpp:7158-7168` (`GetMinMaxRange` `GetRangedModRange()`)
//! - `Spell.cpp:7666-7687` (`Spell::CheckItems` equipped ranged weapon / Thrown `NoAmmo`)
//! - `Spell.cpp:7906-7909` (`Spell::GetCurrentContainer`)
//! - `SpellHandler.cpp:362-367` (`HandleCancelAutoRepeatSpellOpcode`)
//! - `CombatPackets.cpp:130-135` (`CancelAutoRepeat`)

use std::time::Instant;

use wow_constants::{SpellCastResult, SpellState, UnitState, WeaponAttackType};
use wow_core::ObjectGuid;
use wow_data::spell::attributes;
use wow_entities::{
    ActiveAutoRepeatSpellLikeCpp, CurrentSpellRef, CurrentSpellSlot, EQUIPMENT_SLOT_RANGED,
    INVENTORY_SLOT_BAG_0, LineOfSightOptions, PendingNextMeleeSpellLikeCpp, SpellCastMetadata,
    TRIGGERED_IGNORE_GCD_LIKE_CPP,
};
use wow_packet::packets::combat::CancelAutoRepeatPkt;
use wow_packet::packets::spell::{CastFailed, SpellCastVisual, SpellTargetData};
use wow_world_core::session::HubMut;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::{SessionSpellState, SpellExecutionHostLikeCpp};

/// C++ Hunter `Auto Shot` spell ID (`Unit.cpp:2903, 2906, 2918`): pauses instead
/// of cancelling on movement, non-melee casts, or transient `CheckCast` errors.
pub const HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP: i32 = 75;
/// C++ Wand `Shoot` spell ID (auto-repeat ranged spell that cancels on move/cast/fail).
pub const WAND_SHOOT_SPELL_ID_LIKE_CPP: i32 = 5019;

const ITEM_SUBCLASS_WEAPON_THROWN_LIKE_CPP: u8 = 16;

/// True when `spell_id` carries `SPELL_ATTR2_AUTO_REPEAT` (`0x20`).
pub fn is_auto_repeat_ranged_spell_like_cpp(
    spell_store: Option<&wow_data::SpellStore>,
    spell_id: i32,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
) -> bool {
    spell_store.is_some_and(|store| {
        store
            .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
            .is_some_and(|attrs| attrs[2] & attributes::SPELL_ATTR2_AUTO_REPEAT != 0)
    })
}

/// True when `spell_id` carries `SPELL_ATTR0_ON_NEXT_SWING` (`0x400`) or
/// `SPELL_ATTR0_ON_NEXT_SWING_NO_DAMAGE` (`0x004`).
pub fn is_on_next_swing_melee_spell_like_cpp(
    spell_store: Option<&wow_data::SpellStore>,
    spell_id: i32,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
) -> bool {
    const NEXT_SWING_MASK: u32 =
        attributes::SPELL_ATTR0_ON_NEXT_SWING | attributes::SPELL_ATTR0_ON_NEXT_SWING_NO_DAMAGE;
    spell_store.is_some_and(|store| {
        store
            .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
            .is_some_and(|attrs| attrs[0] & NEXT_SWING_MASK != 0)
    })
}

/// Resolve `(entry_id, is_broken, stack_count)` for an equipped slot from canonical
/// `Player` inventory runtime (`get_item_by_pos` / `inventory_items` -> `item_objects`).
pub(crate) fn equipped_slot_item_state_like_cpp(
    player: &wow_entities::Player,
    slot: u8,
) -> Option<(u32, bool, u32)> {
    let inv_rt = player.inventory_runtime_like_cpp();
    let item_guid = player
        .get_item_by_pos(INVENTORY_SLOT_BAG_0, slot)
        .or_else(|| inv_rt.inventory_items().get(&slot).map(|i| i.guid))?;
    if let Some(obj) = inv_rt.item_objects().get(&item_guid) {
        Some((
            obj.object().entry(),
            obj.is_broken(),
            obj.data().stack_count,
        ))
    } else {
        inv_rt
            .inventory_items()
            .get(&slot)
            .map(|i| (i.entry_id, false, 1))
    }
}

/// C++ `Spell::GetMinMaxRange` (`Spell.cpp:7158-7160`) ranged weapon range modifier
/// (`ranged->GetTemplate()->GetRangedModRange() * 0.01f`, defaulting to `1.0`).
pub fn ranged_mod_range_multiplier_like_cpp<H: SpellExecutionHostLikeCpp>(host: &H) -> f32 {
    let ranged_entry = host
        .core()
        .canonical_player_snapshot_like_cpp(|player| {
            equipped_slot_item_state_like_cpp(player, EQUIPMENT_SLOT_RANGED)
                .filter(|&(_, is_broken, _)| !is_broken)
                .map(|(entry, _, _)| entry)
        })
        .flatten();
    let Some(entry) = ranged_entry else {
        return 1.0;
    };
    host.hub_ref()
        .catalogs
        .items
        .stats_store
        .as_deref()
        .and_then(|s| s.ranged_mod_range_like_cpp(entry))
        .filter(|&v| v > 0.0)
        .map_or(1.0, |v| v * 0.01)
}

/// C++ `Spell::CheckItems` (`Spell.cpp:7666-7687`) for `SPELL_ATTR0_USES_RANGED_SLOT`:
/// - Requires a non-broken weapon in `EQUIPMENT_SLOT_RANGED` (if `ItemStore` is present
///   or player has equipment authority / equipped items); otherwise returns
///   `SpellCastResult::EquippedItem`.
/// - For `ITEM_SUBCLASS_WEAPON_THROWN`, checks `player->HasItemCount(entry)` ->
///   `SpellCastResult::NoAmmo` when stack count is `0`.
pub fn check_ranged_weapon_and_ammo_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    difficulty_id: u8,
) -> Result<(), SpellCastResult> {
    let uses_ranged = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        hub.catalogs.spell_store().is_some_and(|store| {
            store
                .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
                .is_some_and(|attrs| attrs[0] & attributes::SPELL_ATTR0_USES_RANGED_SLOT != 0)
        })
    };
    if !uses_ranged {
        return Ok(());
    }
    let Some(ranged_state) = host.core().canonical_player_snapshot_like_cpp(|player| {
        equipped_slot_item_state_like_cpp(player, EQUIPMENT_SLOT_RANGED)
    }) else {
        return Ok(());
    };
    let Some((entry, is_broken, stack_count)) = ranged_state else {
        return Err(SpellCastResult::EquippedItem);
    };
    if is_broken {
        return Err(SpellCastResult::EquippedItem);
    }
    let subclass = host
        .hub_ref()
        .catalogs
        .items
        .store
        .as_deref()
        .and_then(|s| s.get(entry))
        .map(|rec| rec.subclass_id);
    if subclass == Some(ITEM_SUBCLASS_WEAPON_THROWN_LIKE_CPP) && stack_count == 0 {
        return Err(SpellCastResult::NoAmmo);
    }
    Ok(())
}

/// Arm `CURRENT_AUTOREPEAT_SPELL` (`Auto Shot` / Wand `Shoot`). If `RANGED_ATTACK`
/// is ready immediately, fires the first shot right away like C++ `Spell::prepare`.
#[allow(clippy::too_many_arguments)]
pub async fn arm_auto_repeat_spell_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual: SpellCastVisual,
    target_data: SpellTargetData,
    metadata: SpellCastMetadata,
) -> Result<(), SpellCastResult> {
    let difficulty_id = metadata
        .actual_spell_difficulty_id_like_cpp
        .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp());
    check_ranged_weapon_and_ammo_like_cpp(host, spell_id, difficulty_id)?;

    let caster_guid = host.player_guid().ok_or(SpellCastResult::NotReady)?;
    if target_guid.is_empty() || target_guid == caster_guid {
        return Err(SpellCastResult::BadTargets);
    }

    let repeat = ActiveAutoRepeatSpellLikeCpp {
        spell_id,
        cast_id,
        target_guid,
        target_data: crate::spell_cast_adapter::retain_targets(target_data),
        spell_visual: crate::spell_cast_adapter::retain_visual(spell_visual),
        metadata,
        started_at: Instant::now(),
    };
    host.mutate_cast_execution_like_cpp(|state| {
        state.active_auto_repeat = Some(repeat);
    });
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        player.unit_mut().subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Autorepeat,
            CurrentSpellRef::new(spell_id as u32, Some(caster_guid), Some(cast_id))
                .with_state(SpellState::Idle),
        );
    });
    tick_auto_repeat_spell_with_diff_like_cpp(
        host,
        0,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;
    Ok(())
}

/// Cancel `CURRENT_AUTOREPEAT_SPELL` from a `SpellExecutionHostLikeCpp` context
/// and publish `SMSG_CANCEL_AUTO_REPEAT` (`0x26DE`).
pub fn cancel_auto_repeat_spell_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id_filter: Option<i32>,
) -> bool {
    let cancelled = host
        .mutate_cast_execution_like_cpp(|state| state.take_interrupted_auto_repeat(spell_id_filter))
        .flatten()
        .is_some();
    if !cancelled {
        return false;
    }
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .clear_current_spell(CurrentSpellSlot::Autorepeat);
    });
    if let Some(guid) = host.player_guid() {
        host.send_packet(&CancelAutoRepeatPkt { guid });
    }
    true
}

/// Cancel `CURRENT_AUTOREPEAT_SPELL` from `spell_handlers.rs` (`CMSG_CANCEL_AUTO_REPEAT_SPELL`).
pub fn cancel_auto_repeat_spell_on_hub_like_cpp(
    hub: &mut HubMut<'_>,
    spell_state: &mut SessionSpellState,
    spell_id_filter: Option<i32>,
) -> bool {
    #[cfg(any(test, feature = "test-fixtures"))]
    let cancelled = if hub.shared().core.player_handle_like_cpp.is_none() {
        spell_state
            .mutate_cast_execution_fixture_like_cpp(|s| {
                s.take_interrupted_auto_repeat(spell_id_filter).is_some()
            })
            .unwrap_or(false)
    } else {
        hub.core
            .with_owned_player_mut_like_cpp(|player| {
                let spells = &mut player.unit_mut().subsystems_mut().spells;
                let took = spells
                    .execution
                    .take_interrupted_auto_repeat(spell_id_filter)
                    .is_some();
                if took {
                    spells.clear_current_spell(CurrentSpellSlot::Autorepeat);
                }
                took
            })
            .unwrap_or(false)
    };
    #[cfg(not(any(test, feature = "test-fixtures")))]
    let cancelled = {
        let _ = &spell_state;
        hub.core
            .with_owned_player_mut_like_cpp(|player| {
                let spells = &mut player.unit_mut().subsystems_mut().spells;
                let took = spells
                    .execution
                    .take_interrupted_auto_repeat(spell_id_filter)
                    .is_some();
                if took {
                    spells.clear_current_spell(CurrentSpellSlot::Autorepeat);
                }
                took
            })
            .unwrap_or(false)
    };
    if cancelled && let Some(guid) = hub.shared().core.player_guid() {
        hub.core.send_packet(&CancelAutoRepeatPkt { guid });
    }
    cancelled
}

/// C++ `Unit::_UpdateAutoRepeatSpell` (`Unit.cpp:2897-2930`):
/// advances `RANGED_ATTACK` timer by `diff_ms`, applies Hunter Auto Shot (`75`)
/// pause vs Wand Shoot (`5019`) cancel rules on movement/casting/errors, and
/// fires the ranged spell with `TRIGGERED_IGNORE_GCD` when `RANGED_ATTACK` is ready.
pub async fn tick_auto_repeat_spell_with_diff_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    if diff_ms > 0 {
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            let unit = player.unit_mut();
            let cur = unit.attack_timer(WeaponAttackType::RangedAttack);
            if cur > 0 {
                unit.set_attack_timer(WeaponAttackType::RangedAttack, cur.saturating_sub(diff_ms));
            }
        });
    }

    let snapshot = host
        .mutate_cast_execution_like_cpp(|state| {
            let repeat = state.active_auto_repeat.clone()?;
            let non_melee_busy = state.active.is_some() || state.active_channel.is_some();
            Some((repeat, non_melee_busy))
        })
        .flatten();
    let Some((repeat, non_melee_busy)) = snapshot else {
        return;
    };

    let difficulty_id = repeat
        .metadata
        .actual_spell_difficulty_id_like_cpp
        .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp());
    let is_auto_shot = repeat.spell_id == HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP;

    // 1. Check caster/target existence, alive state, movement, and ranged attack readiness.
    let status = (|| -> Option<(bool, bool, bool, bool, Option<f32>, bool)> {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map = manager.find_map(key.map_id, key.instance_id)?.map();
        let player = map.get_typed_player(handle.guid())?;
        let caster_alive = player.unit().is_alive();
        let moving = player
            .unit()
            .movement_flags_like_cpp()
            .intersects(wow_constants::MovementFlag::MASK_MOVING);
        let ready = player
            .unit()
            .is_attack_ready_like_cpp(WeaponAttackType::RangedAttack);
        let target_unit = if repeat.target_guid.is_player() {
            map.get_typed_player(repeat.target_guid).map(|p| p.unit())
        } else if repeat.target_guid.is_creature_or_vehicle() {
            map.get_typed_creature(repeat.target_guid).map(|c| c.unit())
        } else if repeat.target_guid.is_pet() {
            map.get_typed_pet(repeat.target_guid)
                .map(|p| p.creature().unit())
        } else {
            None
        };
        let (target_alive, dist, los_ok) = if let Some(tu) = target_unit {
            let alive = tu.is_alive() && tu.world().object().is_in_world();
            let d = player.unit().world().exact_distance(tu.world());
            let map_los = player.unit().world().is_within_los_in_map(
                tu.world(),
                map,
                LineOfSightOptions::default(),
            );
            let terrain_los = core.live_terrain.as_ref().is_none_or(|t| {
                t.is_within_los_like_cpp(key.map_id, player.unit().world(), tu.world())
            });
            (alive, Some(d), map_los && terrain_los)
        } else {
            (false, None, false)
        };
        Some((caster_alive, moving, ready, target_alive, dist, los_ok))
    })();

    let Some((caster_alive, is_moving, ranged_ready, target_alive, dist, los_ok)) = status else {
        cancel_auto_repeat_spell_like_cpp(host, Some(repeat.spell_id));
        return;
    };
    if !caster_alive || !target_alive {
        cancel_auto_repeat_spell_like_cpp(host, Some(repeat.spell_id));
        return;
    }

    // C++ `Unit.cpp:2903-2909`: movement (without CastWhileWalking) or non-melee
    // cast pauses Auto Shot (75) and cancels Wand Shoot / other auto-repeat spells.
    let moving_blocked = is_moving
        && !crate::player_can_cast_spell_while_moving_like_cpp(
            host,
            repeat.spell_id,
            difficulty_id,
        );
    if moving_blocked || non_melee_busy {
        if !is_auto_shot {
            cancel_auto_repeat_spell_like_cpp(host, Some(repeat.spell_id));
        }
        return;
    }

    if !ranged_ready {
        return;
    }

    // C++ `Unit.cpp:2915-2924`: ranged CheckCast (items/ammo, range with GetRangedModRange, LOS).
    let fail_reason =
        match check_ranged_weapon_and_ammo_like_cpp(host, repeat.spell_id, difficulty_id) {
            Err(reason) => Some(reason),
            Ok(()) => {
                if !los_ok {
                    Some(SpellCastResult::LineOfSight)
                } else if let Some(d) = dist {
                    let (min_r, max_r) = {
                        let hub = host.hub_ref();
                        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
                        let range_idx = hub
                            .catalogs
                            .spell_store()
                            .and_then(|s| {
                                s.range_index_for_difficulty_like_cpp(
                                    repeat.spell_id,
                                    difficulty_id,
                                    difficulties,
                                )
                            })
                            .unwrap_or(0);
                        hub.catalogs
                            .spell_catalogs
                            .spell_range_store
                            .as_deref()
                            .and_then(|rs| rs.get(u32::from(range_idx)))
                            .map_or((0.0_f32, 35.0_f32), |r| (r.range_min[0], r.range_max[0]))
                    };
                    let effective_max = max_r * ranged_mod_range_multiplier_like_cpp(host);
                    if effective_max > 0.0 && d > effective_max {
                        Some(SpellCastResult::OutOfRange)
                    } else if min_r > 0.0 && d < min_r {
                        Some(SpellCastResult::OutOfRange)
                    } else {
                        None
                    }
                } else {
                    Some(SpellCastResult::BadTargets)
                }
            }
        };

    if let Some(reason) = fail_reason {
        if !is_auto_shot {
            cancel_auto_repeat_spell_like_cpp(host, Some(repeat.spell_id));
        } else {
            host.send_packet(&CastFailed {
                cast_id: repeat.cast_id,
                spell_id: repeat.spell_id,
                visual: crate::spell_cast_adapter::present_visual(repeat.spell_visual),
                reason: reason as i32,
                fail_arg1: 0,
                fail_arg2: 0,
            });
        }
        return;
    }

    // Reset RANGED_ATTACK timer and fire shot (`Unit.cpp:2927-2928`: `TRIGGERED_IGNORE_GCD`).
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        player
            .unit_mut()
            .reset_attack_timer_like_cpp(WeaponAttackType::RangedAttack);
    });
    let mut shot_meta = repeat.metadata;
    shot_meta.trigger_cast_flags_like_cpp |= TRIGGERED_IGNORE_GCD_LIKE_CPP;
    shot_meta.server_normal_cast_like_cpp = false;
    let target_data = crate::spell_cast_adapter::present_targets(repeat.target_data);
    let spell_visual = crate::spell_cast_adapter::present_visual(repeat.spell_visual);
    let _ = Box::pin(
        crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            repeat.spell_id,
            repeat.target_guid,
            repeat.cast_id,
            spell_visual,
            target_data,
            shot_meta,
        ),
    )
    .await;
}

/// Arm `CURRENT_MELEE_SPELL` (`Heroic Strike`, `Cleave`, `Maul`, `Raptor Strike`, `Rune Strike`).
/// Replaces any previously queued on-next-swing spell without consuming GCD.
#[allow(clippy::too_many_arguments)]
pub fn arm_on_next_swing_melee_spell_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual: SpellCastVisual,
    target_data: SpellTargetData,
    metadata: SpellCastMetadata,
) -> Result<(), SpellCastResult> {
    let caster_guid = host.player_guid().ok_or(SpellCastResult::NotReady)?;
    let pending = PendingNextMeleeSpellLikeCpp {
        spell_id,
        cast_id,
        target_guid,
        target_data: crate::spell_cast_adapter::retain_targets(target_data),
        spell_visual: crate::spell_cast_adapter::retain_visual(spell_visual),
        metadata,
        ready_for_execution: false,
        triggered_target_guid: None,
    };
    host.mutate_cast_execution_like_cpp(|state| {
        state.pending_melee_spell = Some(pending);
    });
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        let unit = player.unit_mut();
        unit.subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Melee,
            CurrentSpellRef::new(spell_id as u32, Some(caster_guid), Some(cast_id))
                .with_state(SpellState::Idle),
        );
        if !target_guid.is_empty() && target_guid != caster_guid {
            unit.add_unit_state(UnitState::MELEE_ATTACKING.bits());
        }
    });
    Ok(())
}

/// Cancel a queued `CURRENT_MELEE_SPELL` from `spell_handlers.rs` (`CMSG_CANCEL_CAST`).
pub fn cancel_on_next_swing_melee_spell_on_hub_like_cpp(
    hub: &mut HubMut<'_>,
    spell_state: &mut SessionSpellState,
    spell_id_filter: Option<i32>,
) -> bool {
    #[cfg(any(test, feature = "test-fixtures"))]
    if hub.shared().core.player_handle_like_cpp.is_none() {
        return spell_state
            .mutate_cast_execution_fixture_like_cpp(|s| {
                s.take_interrupted_melee_spell(spell_id_filter).is_some()
            })
            .unwrap_or(false);
    }
    #[cfg(not(any(test, feature = "test-fixtures")))]
    let _ = &spell_state;
    hub.core
        .with_owned_player_mut_like_cpp(|player| {
            let spells = &mut player.unit_mut().subsystems_mut().spells;
            let took = spells
                .execution
                .take_interrupted_melee_spell(spell_id_filter)
                .is_some();
            if took {
                spells.clear_current_spell(CurrentSpellSlot::Melee);
            }
            took
        })
        .unwrap_or(false)
}

/// Drain and execute a `CURRENT_MELEE_SPELL` that was consumed by a ready non-extra
/// `BASE_ATTACK` swing in `Unit::AttackerStateUpdate` (`player_melee_application.rs`).
pub async fn execute_ready_on_next_swing_melee_spell_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) -> bool {
    let Some(melee) = host
        .mutate_cast_execution_like_cpp(
            wow_entities::CastExecutionStateLikeCpp::take_ready_melee_spell,
        )
        .flatten()
    else {
        return false;
    };
    let effective_target = melee.triggered_target_guid.unwrap_or(melee.target_guid);
    let mut exec_meta = melee.metadata;
    exec_meta.trigger_cast_flags_like_cpp |= TRIGGERED_IGNORE_GCD_LIKE_CPP;
    exec_meta.server_normal_cast_like_cpp = false;
    let target_data = crate::spell_cast_adapter::present_targets(melee.target_data);
    let spell_visual = crate::spell_cast_adapter::present_visual(melee.spell_visual);
    let _ = crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        melee.spell_id,
        effective_target,
        melee.cast_id,
        spell_visual,
        target_data,
        exec_meta,
    )
    .await;
    true
}
