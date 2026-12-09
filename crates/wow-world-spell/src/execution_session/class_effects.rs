// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Class-critical C++ 3.4.3 spell effect chains and consumers (#34):
//! - Weapon damage (`SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL`, `WEAPON_PERCENT_DAMAGE`,
//!   `WEAPON_DAMAGE`, `NORMALIZED_WEAPON_DMG` — `SpellEffects.cpp:2738-2860`)
//! - Interrupt cast + school lockout (`SPELL_EFFECT_INTERRUPT_CAST` — `SpellEffects.cpp:2905-2936`,
//!   `CombatLogPackets.cpp:235-243`)
//! - Trigger spell / missile / with-value (`SPELL_EFFECT_TRIGGER_SPELL`,
//!   `TRIGGER_SPELL_2`, `TRIGGER_MISSILE`, `TRIGGER_SPELL_WITH_VALUE`,
//!   `TRIGGER_MISSILE_SPELL_WITH_VALUE` — `SpellEffects.cpp:576-660`)
//! - Mobility & knockback (`SPELL_EFFECT_CHARGE`, `CHARGE_DEST`, `KNOCK_BACK`,
//!   `KNOCK_BACK_DEST`, `LEAP`, `LEAP_BACK`, `JUMP`, `JUMP_DEST`, `JUMP_DEST_2`
//!   — `SpellEffects.cpp:3867-4024`, `Unit.cpp:11704-11743`)
//! - Summon creature/totem/guardian (`SPELL_EFFECT_SUMMON` — `SpellEffects.cpp:3140-3220`)

use std::sync::atomic::{AtomicU64, Ordering};

use tracing::debug;
use wow_constants::{
    SpellCastResult, UnitFlags, WeaponAttackType, movement::MovementFlag,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_entities::{CurrentSpellSlot, MapObjectRecord, SpellCastMetadata};
use wow_packet::ServerPacket;
use wow_packet::packets::movement::{
    MonsterMove, MonsterSplineJumpExtraData, MoveKnockBack, MoveKnockBackSpeeds, MoveTeleport,
    MoveUpdateTeleport, MovementInfo, MovementMonsterSpline, MovementSpline,
};
use wow_packet::packets::spell::{
    CastFailed, SpellCastVisual, SpellChannelUpdatePkt, SpellInterruptLogPkt, SpellTargetData,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;
use crate::effect_session::represented_spell_damage_bonus_done_like_cpp;

/// Maximum recursion depth for `SPELL_EFFECT_TRIGGER_SPELL*` chains.
pub const MAX_TRIGGER_SPELL_DEPTH_LIKE_CPP: u8 = 8;

/// C++ `SPEED_CHARGE` (`UnitDefines.h`: 42.0 yd/s).
const SPEED_CHARGE_LIKE_CPP: f32 = 42.0;
/// C++ `Movement::gravity` (`MoveSplineInitArgs.h`: 19.291105 yd/s^2).
const MOVEMENT_GRAVITY_LIKE_CPP: f32 = 19.291105;
/// C++ `Movement::MoveSplineFlag::Parabolic` (`MoveSplineFlag.h`).
const SPLINE_FLAG_PARABOLIC_LIKE_CPP: u32 = 0x0000_0800;

static NEXT_SPLINE_ID: AtomicU64 = AtomicU64::new(100_000);
static NEXT_SUMMON_GUID_COUNTER: AtomicU64 = AtomicU64::new(900_000);

fn next_spline_id() -> u32 {
    NEXT_SPLINE_ID.fetch_add(1, Ordering::Relaxed) as u32
}

/// True when `effect` is one of the 4 C++ `Spell::EffectWeaponDmg` variants.
#[inline]
pub(super) const fn is_weapon_damage_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
            | spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
            | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
            | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG
    )
}

/// True when `effect` is one of the C++ `Spell::EffectTriggerSpell` variants.
#[inline]
pub(super) const fn is_trigger_spell_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        spell_effect_types::SPELL_EFFECT_TRIGGER_MISSILE
            | spell_effect_types::SPELL_EFFECT_TRIGGER_SPELL
            | spell_effect_types::SPELL_EFFECT_TRIGGER_SPELL_WITH_VALUE
            | spell_effect_types::SPELL_EFFECT_TRIGGER_MISSILE_SPELL_WITH_VALUE
            | spell_effect_types::SPELL_EFFECT_TRIGGER_SPELL_2
    )
}

/// C++ `Spell::EffectWeaponDmg` (`SpellEffects.cpp:2738-2860`).
///
/// Combines `WEAPON_PERCENT_DAMAGE`, `WEAPON_DAMAGE`, `WEAPON_DAMAGE_NOSCHOOL`,
/// and `NORMALIZED_WEAPON_DMG` into one canonical melee swing at the last
/// weapon-damage effect index of the spell.
#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_weapon_damage_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    direct_effect_index: u32,
    direct_effect_bonus_coefficient_from_ap: f32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual_id: u32,
    metadata: SpellCastMetadata,
) -> Result<u32, &'static str> {
    if target_guid.is_empty() {
        return Ok(0);
    }

    let mut has_normalized = false;
    let mut weapon_pct: f32 = 100.0;
    let mut flat_bonus: i32 = 0;

    if spell_info.effects().is_empty() {
        let bp = metadata
            .triggered_effect_base_points_override_like_cpp
            .unwrap_or(spell_info.effect_base_points);
        match spell_info.effect_type {
            spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE => {
                weapon_pct = bp.max(0) as f32;
            }
            spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                has_normalized = true;
                flat_bonus = flat_bonus.saturating_add(bp);
            }
            _ => {
                flat_bonus = flat_bonus.saturating_add(bp);
            }
        }
    } else {
        for eff in spell_info.effects() {
            if !is_weapon_damage_effect_like_cpp(eff.effect) {
                continue;
            }
            let bp = if eff.effect_index == 0 {
                metadata
                    .triggered_effect_base_points_override_like_cpp
                    .unwrap_or(eff.effect_base_points)
            } else {
                eff.effect_base_points
            };
            match eff.effect {
                spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE => {
                    weapon_pct = weapon_pct * (bp.max(0) as f32) / 100.0;
                }
                spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                    has_normalized = true;
                    flat_bonus = flat_bonus.saturating_add(bp);
                }
                spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL => {
                    flat_bonus = flat_bonus.saturating_add(bp);
                }
                _ => {}
            }
        }
    }

    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let (weapon_min, weapon_max, attack_time_ms, attack_power) =
        if caster_guid == player_guid && caster_guid.is_player() {
            host.core()
                .with_owned_player_like_cpp(|player| {
                    let unit = player.unit();
                    let mut dmg = unit.weapon_damage(WeaponAttackType::BaseAttack);
                    if dmg[0] <= 0.0 && dmg[1] <= 0.0 {
                        dmg = player.weapon_damage_like_cpp(WeaponAttackType::BaseAttack);
                    }
                    let speed_ms = unit.base_attack_speed()[WeaponAttackType::BaseAttack as usize];
                    let speed_ms = if speed_ms == 0 { 2000 } else { speed_ms };
                    let ap = player.total_attack_power_like_cpp();
                    (dmg[0].max(0.0), dmg[1].max(dmg[0].max(0.0)), speed_ms, ap)
                })
                .unwrap_or((1.0, 2.0, 2000, 0.0))
        } else {
            let core = host.core();
            core.player_handle_like_cpp
                .and_then(|handle| {
                    let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
                    let wow_map::PlayerResidenceLikeCpp::Active(key) =
                        manager.player_residence_like_cpp(handle)?
                    else {
                        return None;
                    };
                    let map = manager.find_map(key.map_id, key.instance_id)?.map();
                    let creature = map.get_typed_creature(caster_guid)?;
                    let dmg = creature.unit().weapon_damage(WeaponAttackType::BaseAttack);
                    let speed_ms = creature.base_attack_time_like_cpp() as u32;
                    Some((dmg[0].max(0.0), dmg[1].max(dmg[0].max(0.0)), speed_ms, 0.0))
                })
                .unwrap_or((1.0, 2.0, 2000, 0.0))
        };

    let base_weapon = (weapon_min + weapon_max) * 0.5;
    // C++ normalized weapon speed (`Unit.cpp:2505`): 2.4s default 1H speed.
    let speed_sec = if has_normalized {
        2.4_f32
    } else {
        (attack_time_ms as f32 / 1000.0).max(1.0)
    };
    let ap_bonus = (attack_power.max(0.0) / 14.0) * speed_sec;
    let raw_damage = ((base_weapon + ap_bonus) * (weapon_pct / 100.0) + flat_bonus as f32).max(0.0);
    let mut damage_amount = raw_damage.round() as u32;
    if damage_amount == 0 && (base_weapon > 0.0 || flat_bonus > 0) {
        damage_amount = 1;
    }

    if spell_info.effect_bonus_coefficient != 0.0 || direct_effect_bonus_coefficient_from_ap != 0.0 {
        damage_amount = represented_spell_damage_bonus_done_like_cpp(
            host,
            spell_id,
            direct_effect_index,
            caster_guid,
            target_guid,
            spell_info.effect_bonus_coefficient,
            direct_effect_bonus_coefficient_from_ap,
            damage_amount,
        );
    }

    if damage_amount > 0 {
        host.apply_damage_from_caster_like_cpp(
            item_guid_generator,
            Some(spell_id),
            caster_guid,
            target_guid,
            damage_amount,
            cast_id,
            spell_visual_id,
        )
        .await?;
    }

    Ok(damage_amount)
}

/// C++ `Spell::EffectInterruptCast` (`SpellEffects.cpp:2905-2936`):
/// interrupts an active interruptible generic cast or channel on `target_guid`,
/// locks the interrupted spell's school in `SpellHistory`, cancels the cast/channel,
/// and broadcasts `SMSG_SPELL_INTERRUPT_LOG` (`0x2C1D`).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_interrupt_cast_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    direct_effect_base_points: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    spell_difficulty_id: u8,
) -> bool {
    let player_guid = match host.player_guid() {
        Some(guid) => guid,
        None => return false,
    };
    let victim_guid = if target_guid.is_empty() {
        player_guid
    } else {
        target_guid
    };

    // Resolve lockout duration from interrupting spell's SpellDuration (`GetDuration()`).
    let lockout_ms: u64 = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let duration_index = hub
            .catalogs
            .spell_store()
            .and_then(|store| {
                store.duration_index_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    difficulties,
                )
            })
            .unwrap_or(0);
        if duration_index != 0 {
            let db2_ms = wow_data::spell_duration_ms_like_cpp(
                u32::from(duration_index),
                hub.catalogs.spell_catalogs.spell_duration_store.as_deref(),
            );
            db2_ms.max(0) as u64
        } else if direct_effect_base_points > 0 {
            direct_effect_base_points as u64
        } else {
            0
        }
    };

    let resolve_school_mask = |host: &H, interrupted_spell_id: i32| -> u32 {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        hub.catalogs
            .spell_store()
            .and_then(|store| {
                store
                    .hit_metadata_for_difficulty_like_cpp(
                        interrupted_spell_id,
                        spell_difficulty_id,
                        difficulties,
                    )
                    .map(|meta| u32::from(meta.school_mask))
            })
            .filter(|&mask| mask != 0)
            .unwrap_or(0x01)
    };

    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();

    if victim_guid == player_guid {
        // Check active session cast first, then active channel, then canonical Unit current spell.
        let session_cast = host
            .mutate_cast_execution_like_cpp(|state| {
                if let Some(active) = state.active.as_ref() {
                    return Some((
                        CurrentSpellSlot::Generic,
                        active.spell_id,
                        active.cast_id,
                        crate::present_visual(active.spell_visual.clone()),
                    ));
                }
                if let Some(channel) = state.active_channel.as_ref() {
                    return Some((
                        CurrentSpellSlot::Channeled,
                        channel.spell_id,
                        channel.cast_id,
                        crate::present_visual(channel.spell_visual.clone()),
                    ));
                }
                None
            })
            .flatten();

        let (slot, interrupted_spell_id, interrupted_cast_id, interrupted_visual) =
            if let Some(found) = session_cast {
                // Respect CurrentSpellRef::interruptible if recorded on canonical Unit.
                let interruptible = host
                    .core()
                    .with_owned_player_like_cpp(|player| {
                        player
                            .unit()
                            .subsystems()
                            .spells
                            .current_spell(found.0)
                            .map(|c| c.interruptible)
                            .unwrap_or(true)
                    })
                    .unwrap_or(true);
                if !interruptible {
                    return false;
                }
                found
            } else {
                let unit_cast = host
                    .core()
                    .with_owned_player_like_cpp(|player| {
                        let spells = &player.unit().subsystems().spells;
                        for slot in [CurrentSpellSlot::Generic, CurrentSpellSlot::Channeled] {
                            if let Some(curr) = spells.current_spell(slot) {
                                if curr.interruptible && curr.spell_id != 0 {
                                    return Some((
                                        slot,
                                        curr.spell_id as i32,
                                        curr.cast_id.unwrap_or(ObjectGuid::EMPTY),
                                        SpellCastVisual::default(),
                                    ));
                                }
                            }
                        }
                        None
                    })
                    .flatten();
                let Some(found) = unit_cast else {
                    return false;
                };
                found
            };

        let school_mask = resolve_school_mask(host, interrupted_spell_id);

        if slot == CurrentSpellSlot::Channeled {
            if !super::channel_and_missile::finish_or_cancel_active_channel_like_cpp(
                host,
                Some(interrupted_spell_id),
            ) {
                let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                    player
                        .unit_mut()
                        .subsystems_mut()
                        .spells
                        .clear_current_spell(CurrentSpellSlot::Channeled);
                });
                host.send_packet(&SpellChannelUpdatePkt {
                    caster_guid: victim_guid,
                    time_remaining_ms: 0,
                });
            }
        } else {
            host.mutate_cast_execution_like_cpp(|state| {
                state.active = None;
            });
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                player
                    .unit_mut()
                    .subsystems_mut()
                    .spells
                    .clear_current_spell(CurrentSpellSlot::Generic);
            });
            host.send_packet(&CastFailed {
                cast_id: interrupted_cast_id,
                spell_id: interrupted_spell_id,
                visual: interrupted_visual,
                reason: SpellCastResult::Interrupted as i32,
                fail_arg1: 0,
                fail_arg2: 0,
            });
        }

        if lockout_ms > 0 {
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                player
                    .unit_mut()
                    .subsystems_mut()
                    .spells
                    .history
                    .lock_spell_school(school_mask, now_ms, lockout_ms);
            });
        }

        let log_pkt = SpellInterruptLogPkt {
            caster: caster_guid,
            victim: victim_guid,
            interrupted_spell_id,
            spell_id,
        };
        host.send_packet(&log_pkt);
        host.broadcast_creature_packet_to_visible_set_like_cpp(victim_guid, log_pkt.to_bytes());
        return true;
    }

    // Non-self target (creature, pet, or another player on the canonical map).
    let interrupted_info: Option<(CurrentSpellSlot, i32)> = {
        let core = host.core();
        core.player_handle_like_cpp.and_then(|handle| {
            let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
            let wow_map::PlayerResidenceLikeCpp::Active(key) =
                manager.player_residence_like_cpp(handle)?
            else {
                return None;
            };
            let map = manager.find_map(key.map_id, key.instance_id)?.map();
            let unit = if victim_guid.is_creature_or_vehicle() {
                map.get_typed_creature(victim_guid).map(|c| c.unit())
            } else if victim_guid.is_pet() {
                map.get_typed_pet(victim_guid).map(|p| p.creature().unit())
            } else if victim_guid.is_player() {
                map.get_typed_player(victim_guid).map(|p| p.unit())
            } else {
                None
            }?;
            for slot in [CurrentSpellSlot::Generic, CurrentSpellSlot::Channeled] {
                if let Some(curr) = unit.subsystems().spells.current_spell(slot) {
                    if curr.interruptible && curr.spell_id != 0 {
                        return Some((slot, curr.spell_id as i32));
                    }
                }
            }
            None
        })
    };

    let Some((slot, interrupted_spell_id)) = interrupted_info else {
        return false;
    };
    let school_mask = resolve_school_mask(host, interrupted_spell_id);

    {
        let core = host.core();
        if let Some(handle) = core.player_handle_like_cpp {
            if let Some(manager_lock) = core.canonical_map_manager.as_ref() {
                if let Ok(mut manager) = manager_lock.lock() {
                    if let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                        manager.player_residence_like_cpp(handle)
                    {
                        if let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id) {
                            let map = map_entry.map_mut();
                            let unit_mut = if victim_guid.is_creature_or_vehicle() {
                                map.get_typed_creature_mut(victim_guid)
                                    .map(|c| c.unit_mut())
                            } else if victim_guid.is_pet() {
                                map.get_typed_pet_mut(victim_guid)
                                    .map(|p| p.creature_mut().unit_mut())
                            } else if victim_guid.is_player() {
                                map.get_typed_player_mut(victim_guid).map(|p| p.unit_mut())
                            } else {
                                None
                            };
                            if let Some(unit) = unit_mut {
                                unit.subsystems_mut().spells.clear_current_spell(slot);
                                if lockout_ms > 0 {
                                    unit.subsystems_mut().spells.history.lock_spell_school(
                                        school_mask,
                                        now_ms,
                                        lockout_ms,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if slot == CurrentSpellSlot::Channeled {
        let chan_pkt = SpellChannelUpdatePkt {
            caster_guid: victim_guid,
            time_remaining_ms: 0,
        };
        host.send_packet(&chan_pkt);
        host.broadcast_creature_packet_to_visible_set_like_cpp(victim_guid, chan_pkt.to_bytes());
    }

    let log_pkt = SpellInterruptLogPkt {
        caster: caster_guid,
        victim: victim_guid,
        interrupted_spell_id,
        spell_id,
    };
    host.send_packet(&log_pkt);
    host.broadcast_creature_packet_to_visible_set_like_cpp(victim_guid, log_pkt.to_bytes());
    true
}

/// C++ `Spell::EffectTriggerSpell` (`SpellEffects.cpp:576-660`).
///
/// Executes `trigger_spell_id` as a server-triggered child cast with
/// `TRIGGERED_FULL_MASK`, a hard recursion cap (`MAX_TRIGGER_SPELL_DEPTH_LIKE_CPP`),
/// and optional `SPELLVALUE_BASE_POINT0` override for `TRIGGER_SPELL_WITH_VALUE`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_trigger_spell_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    trigger_spell_id: i32,
    base_points_override: Option<i32>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
) -> Result<(), &'static str> {
    if trigger_spell_id <= 0 {
        return Ok(());
    }
    if metadata.trigger_depth_like_cpp >= MAX_TRIGGER_SPELL_DEPTH_LIKE_CPP {
        debug!(
            trigger_spell_id,
            depth = metadata.trigger_depth_like_cpp,
            "Skipping SPELL_EFFECT_TRIGGER_SPELL because recursion cap was reached"
        );
        return Ok(());
    }

    let spell_exists = host
        .hub_ref()
        .catalogs
        .spell_store()
        .is_some_and(|store| store.get(trigger_spell_id).is_some());
    if !spell_exists {
        debug!(
            trigger_spell_id,
            "Skipping SPELL_EFFECT_TRIGGER_SPELL because triggered spell is absent from SpellStore"
        );
        return Ok(());
    }

    let child_metadata = SpellCastMetadata {
        from_client: false,
        trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
        caster_guid_override: Some(caster_guid),
        original_caster_guid: metadata.original_caster_guid.or(Some(caster_guid)),
        trigger_depth_like_cpp: metadata.trigger_depth_like_cpp.saturating_add(1),
        triggered_effect_base_points_override_like_cpp: base_points_override,
        ..SpellCastMetadata::default()
    };

    Box::pin(
        super::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            trigger_spell_id,
            target_guid,
            cast_id,
            SpellCastVisual::default(),
            target_data.clone(),
            child_metadata,
        ),
    )
    .await
}

fn read_unit_pos_and_radius<H: SpellExecutionHostLikeCpp>(
    host: &H,
    guid: ObjectGuid,
) -> Option<(Position, f32)> {
    let core = host.core();
    let handle = core.player_handle_like_cpp?;
    let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
    let wow_map::PlayerResidenceLikeCpp::Active(key) = manager.player_residence_like_cpp(handle)?
    else {
        return None;
    };
    let map = manager.find_map(key.map_id, key.instance_id)?.map();
    let unit = if guid.is_player() {
        map.get_typed_player(guid).map(|p| p.unit())
    } else if guid.is_creature_or_vehicle() {
        map.get_typed_creature(guid).map(|c| c.unit())
    } else if guid.is_pet() {
        map.get_typed_pet(guid).map(|p| p.creature().unit())
    } else {
        None
    }?;
    Some((
        unit.world().position(),
        unit.data().bounding_radius.max(0.0),
    ))
}

fn relocate_unit_on_current_map<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    guid: ObjectGuid,
    dest: Position,
) -> bool {
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return false;
    };
    let Some(manager_lock) = core.canonical_map_manager.as_ref() else {
        return false;
    };
    let Ok(mut manager) = manager_lock.lock() else {
        return false;
    };
    if guid == player_guid && guid.is_player() {
        return manager.relocate_player_like_cpp(handle, dest).is_ok();
    }
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return false;
    };
    let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id) else {
        return false;
    };
    map_entry
        .map_mut()
        .relocate_map_object_like_cpp(guid, dest)
        .is_ok()
}

/// C++ `Spell::EffectCharge` / `Spell::EffectChargeDest` (`SpellEffects.cpp:3867-3962`).
#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_charge_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    effect_type: u32,
    trigger_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
) -> Result<(), &'static str> {
    let Some((start_pos, caster_radius)) = read_unit_pos_and_radius(host, caster_guid) else {
        return Ok(());
    };

    let dest = if effect_type == spell_effect_types::SPELL_EFFECT_CHARGE_DEST {
        let Some(dst_pos) = effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|l| l.position)
        else {
            return Ok(());
        };
        let dx = dst_pos.x - start_pos.x;
        let dy = dst_pos.y - start_pos.y;
        Position::new(dst_pos.x, dst_pos.y, dst_pos.z, dy.atan2(dx))
    } else {
        if target_guid.is_empty() || target_guid == caster_guid {
            return Ok(());
        }
        let Some((target_pos, target_radius)) = read_unit_pos_and_radius(host, target_guid) else {
            return Ok(());
        };
        let dx = target_pos.x - start_pos.x;
        let dy = target_pos.y - start_pos.y;
        let dist = (dx * dx + dy * dy).sqrt();
        let angle = if dist > 0.001 {
            dy.atan2(dx)
        } else {
            start_pos.orientation
        };
        let stop_dist = (caster_radius + target_radius + 0.5).min(dist);
        let travel = (dist - stop_dist).max(0.0);
        Position::new(
            start_pos.x + angle.cos() * travel,
            start_pos.y + angle.sin() * travel,
            target_pos.z,
            angle,
        )
    };

    relocate_unit_on_current_map(host, caster_guid, dest);

    let dist = start_pos.distance(&dest);
    let move_time_ms = ((dist / SPEED_CHARGE_LIKE_CPP) * 1000.0)
        .round()
        .clamp(100.0, 10_000.0) as u32;
    let pkt = MonsterMove::single_destination(
        caster_guid,
        start_pos,
        next_spline_id(),
        move_time_ms,
        0,
        dest,
    );
    host.send_packet(&pkt);
    host.broadcast_creature_packet_to_visible_set_like_cpp(caster_guid, pkt.to_bytes());

    if trigger_spell_id > 0 {
        apply_trigger_spell_effect_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            trigger_spell_id,
            None,
            caster_guid,
            target_guid,
            cast_id,
            effect_target_data,
            metadata,
        )
        .await?;
    }

    Ok(())
}

/// C++ `Spell::EffectKnockBack` (`SpellEffects.cpp:3964-4006`) and
/// `Unit::KnockbackFrom` (`Unit.cpp:11704-11743`).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_knock_back_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    effect_type: u32,
    misc_value_1: i32,
    base_points: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) -> bool {
    if target_guid.is_empty() {
        return false;
    }

    let speed_xy = misc_value_1 as f32 * 0.1;
    let speed_z = base_points as f32 * 0.1;
    if speed_xy.abs() < 0.01 && speed_z.abs() < 0.01 {
        return false;
    }

    let origin = if effect_type == spell_effect_types::SPELL_EFFECT_KNOCK_BACK_DEST {
        match effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|l| l.position)
        {
            Some(pos) => pos,
            None => return false,
        }
    } else {
        match read_unit_pos_and_radius(host, caster_guid) {
            Some((pos, _)) => pos,
            None => return false,
        }
    };

    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);

    // Check C++ boss and ROOT|STUNNED immunities (`SpellEffects.cpp:3972-3979`).
    let target_state = {
        let core = host.core();
        core.player_handle_like_cpp.and_then(|handle| {
            let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
            let wow_map::PlayerResidenceLikeCpp::Active(key) =
                manager.player_residence_like_cpp(handle)?
            else {
                return None;
            };
            let map = manager.find_map(key.map_id, key.instance_id)?.map();
            if target_guid.is_creature_or_vehicle() {
                let creature = map.get_typed_creature(target_guid)?;
                let unit = creature.unit();
                Some((
                    unit.world().position(),
                    creature.is_world_boss_like_cpp(),
                    unit.unit_flags_like_cpp(),
                    unit.movement_flags_like_cpp(),
                ))
            } else if target_guid.is_player() {
                let player = map.get_typed_player(target_guid)?;
                let unit = player.unit();
                Some((
                    unit.world().position(),
                    false,
                    unit.unit_flags_like_cpp(),
                    unit.movement_flags_like_cpp(),
                ))
            } else if target_guid.is_pet() {
                let pet = map.get_typed_pet(target_guid)?;
                let unit = pet.creature().unit();
                Some((
                    unit.world().position(),
                    false,
                    unit.unit_flags_like_cpp(),
                    unit.movement_flags_like_cpp(),
                ))
            } else {
                None
            }
        })
    };

    let Some((target_pos, is_boss, unit_flags, movement_flags)) = target_state else {
        return false;
    };

    if caster_guid.is_player() && is_boss {
        return false;
    }
    if unit_flags.contains(UnitFlags::STUNNED) || movement_flags.contains(MovementFlag::ROOT) {
        return false;
    }

    // C++ `SpellEffects.cpp:3982-3983`: interrupt non-melee casts without school lockout.
    if target_guid == player_guid {
        let _ = super::channel_and_missile::finish_or_cancel_active_channel_like_cpp(host, None);
        host.mutate_cast_execution_like_cpp(|state| {
            state.active = None;
        });
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            let spells = &mut player.unit_mut().subsystems_mut().spells;
            spells.clear_current_spell(CurrentSpellSlot::Generic);
            spells.clear_current_spell(CurrentSpellSlot::Channeled);
        });
    } else if let Some(handle) = host.core().player_handle_like_cpp {
        if let Some(manager_lock) = host.core().canonical_map_manager.as_ref() {
            if let Ok(mut manager) = manager_lock.lock() {
                if let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                    manager.player_residence_like_cpp(handle)
                {
                    if let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id) {
                        let map = map_entry.map_mut();
                        if let Some(creature) = map.get_typed_creature_mut(target_guid) {
                            let spells = &mut creature.unit_mut().subsystems_mut().spells;
                            spells.clear_current_spell(CurrentSpellSlot::Generic);
                            spells.clear_current_spell(CurrentSpellSlot::Channeled);
                        }
                    }
                }
            }
        }
    }

    let dx = target_pos.x - origin.x;
    let dy = target_pos.y - origin.y;
    let dist = (dx * dx + dy * dy).sqrt();
    let mut angle = if dist > 0.001 {
        dy.atan2(dx)
    } else {
        target_pos.orientation + std::f32::consts::PI
    };
    let mut actual_speed_xy = speed_xy;
    if actual_speed_xy < 0.0 {
        actual_speed_xy = -actual_speed_xy;
        angle -= std::f32::consts::PI;
    }
    let vcos = angle.cos();
    let vsin = angle.sin();

    let flight_time_s = if speed_z > 0.0 {
        (2.0 * speed_z / MOVEMENT_GRAVITY_LIKE_CPP).max(0.25)
    } else {
        0.5
    };
    let travel = actual_speed_xy * flight_time_s;
    let dest = Position::new(
        target_pos.x + vcos * travel,
        target_pos.y + vsin * travel,
        target_pos.z,
        target_pos.orientation,
    );

    relocate_unit_on_current_map(host, target_guid, dest);

    if target_guid == player_guid && target_guid.is_player() {
        let seq = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                player.unit_mut().next_movement_counter_like_cpp()
            })
            .unwrap_or(0);
        // C++ `Unit::KnockbackFrom` (`Unit.cpp:11741`): `SendMoveKnockBack(player, speedXY, -speedZ, vcos, vsin)`.
        let pkt = MoveKnockBack {
            mover_guid: target_guid,
            sequence_index: seq,
            direction_x: vcos,
            direction_y: vsin,
            speeds: MoveKnockBackSpeeds {
                horz_speed: actual_speed_xy,
                vert_speed: -speed_z,
            },
        };
        host.send_packet(&pkt);
    } else {
        let move_time_ms = (flight_time_s * 1000.0).round().clamp(150.0, 5_000.0) as u32;
        let pkt = MonsterMove {
            mover_guid: target_guid,
            current_pos: target_pos,
            spline: MovementMonsterSpline {
                id: next_spline_id(),
                destination: dest,
                movement: MovementSpline {
                    flags: SPLINE_FLAG_PARABOLIC_LIKE_CPP,
                    move_time: move_time_ms,
                    points: vec![dest],
                    jump_extra: Some(MonsterSplineJumpExtraData {
                        jump_gravity: MOVEMENT_GRAVITY_LIKE_CPP,
                        start_time: 0,
                        duration: move_time_ms,
                    }),
                    ..MovementSpline::default()
                },
                ..MovementMonsterSpline::default()
            },
        };
        host.send_packet(&pkt);
        host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, pkt.to_bytes());
    }

    true
}

/// C++ `Spell::EffectLeap` (`29`, Blink), `Spell::EffectLeapBack` (`138`, Disengage),
/// and `Spell::EffectJump` / `EffectJumpDest` (`41`, `42`, `213`).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_leap_or_jump_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    effect_type: u32,
    effect_index: u32,
    misc_value_1: i32,
    base_points: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) -> bool {
    let Some((start_pos, _)) = read_unit_pos_and_radius(host, caster_guid) else {
        return false;
    };
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);

    match effect_type {
        spell_effect_types::SPELL_EFFECT_LEAP => {
            let dest = effect_target_data
                .dst_location
                .as_ref()
                .or(fallback_target_data.dst_location.as_ref())
                .map(|l| l.position)
                .unwrap_or_else(|| {
                    let dist = if base_points > 0 {
                        base_points as f32
                    } else {
                        20.0
                    };
                    Position::new(
                        start_pos.x + start_pos.orientation.cos() * dist,
                        start_pos.y + start_pos.orientation.sin() * dist,
                        start_pos.z,
                        start_pos.orientation,
                    )
                });
            relocate_unit_on_current_map(host, caster_guid, dest);
            if caster_guid == player_guid && caster_guid.is_player() {
                let seq = host
                    .core()
                    .mutate_canonical_player_like_cpp(|player| {
                        player.unit_mut().next_movement_counter_like_cpp()
                    })
                    .unwrap_or(0);
                host.send_packet(&MoveTeleport {
                    mover_guid: caster_guid,
                    position: dest,
                    facing: dest.orientation,
                    sequence_index: seq,
                    preload_world: 0,
                    transport_guid: None,
                });
                let update_pkt = MoveUpdateTeleport {
                    status: MovementInfo {
                        guid: caster_guid,
                        position: dest,
                        ..MovementInfo::default()
                    },
                };
                host.broadcast_creature_packet_to_visible_set_like_cpp(
                    caster_guid,
                    update_pkt.to_bytes(),
                );
            }
            true
        }
        spell_effect_types::SPELL_EFFECT_LEAP_BACK => {
            let speed_xy = misc_value_1 as f32 * 0.1;
            let speed_z = base_points as f32 * 0.1;
            if speed_xy.abs() < 0.01 && speed_z.abs() < 0.01 {
                return false;
            }
            let facing_offset = spell_info
                .effects()
                .iter()
                .find(|eff| eff.effect_index == effect_index)
                .map(|eff| eff.position_facing)
                .filter(|&f| f.abs() > 0.001)
                .unwrap_or(std::f32::consts::PI);
            let angle = start_pos.orientation + facing_offset;
            let vcos = angle.cos();
            let vsin = angle.sin();
            let flight_time_s = if speed_z > 0.0 {
                (2.0 * speed_z / MOVEMENT_GRAVITY_LIKE_CPP).max(0.25)
            } else {
                0.5
            };
            let travel = speed_xy * flight_time_s;
            let dest = Position::new(
                start_pos.x + vcos * travel,
                start_pos.y + vsin * travel,
                start_pos.z,
                start_pos.orientation,
            );
            relocate_unit_on_current_map(host, caster_guid, dest);
            if caster_guid == player_guid && caster_guid.is_player() {
                let seq = host
                    .core()
                    .mutate_canonical_player_like_cpp(|player| {
                        player.unit_mut().next_movement_counter_like_cpp()
                    })
                    .unwrap_or(0);
                host.send_packet(&MoveKnockBack {
                    mover_guid: caster_guid,
                    sequence_index: seq,
                    direction_x: vcos,
                    direction_y: vsin,
                    speeds: MoveKnockBackSpeeds {
                        horz_speed: speed_xy,
                        vert_speed: -speed_z,
                    },
                });
            }
            true
        }
        spell_effect_types::SPELL_EFFECT_JUMP
        | spell_effect_types::SPELL_EFFECT_JUMP_DEST
        | spell_effect_types::SPELL_EFFECT_JUMP_DEST_2 => {
            let dest = effect_target_data
                .dst_location
                .as_ref()
                .or(fallback_target_data.dst_location.as_ref())
                .map(|l| l.position)
                .or_else(|| {
                    if !target_guid.is_empty() && target_guid != caster_guid {
                        read_unit_pos_and_radius(host, target_guid).map(|(p, _)| p)
                    } else {
                        None
                    }
                });
            let Some(dest) = dest else {
                return false;
            };
            relocate_unit_on_current_map(host, caster_guid, dest);
            let dist = start_pos.distance(&dest);
            let speed_xy = (misc_value_1 as f32).max(15.0);
            let move_time_ms = ((dist / speed_xy) * 1000.0)
                .round()
                .clamp(200.0, 5_000.0) as u32;
            let pkt = MonsterMove {
                mover_guid: caster_guid,
                current_pos: start_pos,
                spline: MovementMonsterSpline {
                    id: next_spline_id(),
                    destination: dest,
                    movement: MovementSpline {
                        flags: SPLINE_FLAG_PARABOLIC_LIKE_CPP,
                        move_time: move_time_ms,
                        points: vec![dest],
                        jump_extra: Some(MonsterSplineJumpExtraData {
                            jump_gravity: MOVEMENT_GRAVITY_LIKE_CPP,
                            start_time: 0,
                            duration: move_time_ms,
                        }),
                        ..MovementSpline::default()
                    },
                    ..MovementMonsterSpline::default()
                },
            };
            host.send_packet(&pkt);
            host.broadcast_creature_packet_to_visible_set_like_cpp(caster_guid, pkt.to_bytes());
            true
        }
        _ => false,
    }
}

/// C++ `Spell::EffectSummonType` (`SPELL_EFFECT_SUMMON = 28`, `SpellEffects.cpp:3140-3220`):
/// spawns a canonical creature/totem/guardian on the caster's current map, records
/// `UnitDataValues::summon` on the caster, and refreshes visibility.
#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_summon_creature_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    creature_entry: u32,
    caster_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) -> Option<ObjectGuid> {
    if creature_entry == 0 {
        return None;
    }

    let realm_id = host.core().realm_id as u16;
    let spawned_guid = {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        let (caster_pos, caster_level, caster_faction, caster_phase) = {
            let unit = if caster_guid.is_player() {
                map.get_typed_player(caster_guid).map(|p| p.unit())
            } else if caster_guid.is_creature_or_vehicle() {
                map.get_typed_creature(caster_guid).map(|c| c.unit())
            } else {
                None
            }?;
            (
                unit.world().position(),
                unit.data().level.max(1) as u8,
                unit.data().faction_template.max(0) as u32,
                unit.world().phase_shift().clone(),
            )
        };

        let spawn_pos = effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|l| l.position)
            .unwrap_or_else(|| {
                Position::new(
                    caster_pos.x + caster_pos.orientation.cos() * 2.0,
                    caster_pos.y + caster_pos.orientation.sin() * 2.0,
                    caster_pos.z,
                    caster_pos.orientation,
                )
            });

        let counter = NEXT_SUMMON_GUID_COUNTER.fetch_add(1, Ordering::Relaxed) as i64;
        let guid = ObjectGuid::create_world_object(
            HighGuid::Creature,
            0,
            realm_id,
            key.map_id as u16,
            key.instance_id,
            creature_entry,
            counter,
        );

        let mut creature = wow_entities::Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(creature_entry);
        let _ = creature
            .unit_mut()
            .world_mut()
            .set_map(key.map_id, key.instance_id);
        creature.unit_mut().world_mut().relocate(spawn_pos);
        *creature.unit_mut().world_mut().phase_shift_mut() = caster_phase;
        creature.unit_mut().set_level(caster_level);
        let max_hp = u64::from(caster_level).saturating_mul(100).max(100);
        creature.unit_mut().set_max_health(max_hp);
        creature.unit_mut().set_health(max_hp);
        creature.set_ai_identity_runtime(creature_entry, caster_faction, 0, 0);

        let record = MapObjectRecord::new_creature(creature).ok()?;
        map.add_map_object_record_to_map_like_cpp(record).ok()?;

        if caster_guid.is_player() {
            if let Some(player) = map.get_typed_player_mut(caster_guid) {
                player.unit_mut().set_minion_guid_like_cpp(Some(guid));
            }
        }
        Some(guid)
    }?;

    host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
        .await;
    Some(spawned_guid)
}
