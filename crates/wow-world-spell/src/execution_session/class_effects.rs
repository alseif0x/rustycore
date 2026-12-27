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
use wow_constants::{SpellCastResult, UnitFlags, WeaponAttackType, movement::MovementFlag};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_entities::{CurrentSpellSlot, SpellCastMetadata};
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
use crate::effect_session::represented_melee_damage_bonus_done_like_cpp;

/// Maximum recursion depth for `SPELL_EFFECT_TRIGGER_SPELL*` chains.
pub const MAX_TRIGGER_SPELL_DEPTH_LIKE_CPP: u8 = 8;

/// C++ `SPEED_CHARGE` (`UnitDefines.h`: 42.0 yd/s).
const SPEED_CHARGE_LIKE_CPP: f32 = 42.0;
/// C++ `Movement::gravity` (`MoveSplineInitArgs.h`: 19.291105 yd/s^2).
pub(super) const MOVEMENT_GRAVITY_LIKE_CPP: f32 = 19.291105;
/// C++ `Movement::MoveSplineFlag::Parabolic` (`MoveSplineFlag.h`).
pub(super) const SPLINE_FLAG_PARABOLIC_LIKE_CPP: u32 = 0x0000_0800;

static NEXT_SPLINE_ID: AtomicU64 = AtomicU64::new(100_000);

pub(super) fn next_spline_id() -> u32 {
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

/// True when `effect` is one of the C++ `Spell::EffectTriggerSpell` or
/// `Spell::EffectForceCast` variants.
#[inline]
pub(super) const fn is_trigger_spell_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        spell_effect_types::SPELL_EFFECT_TRIGGER_MISSILE
            | spell_effect_types::SPELL_EFFECT_TRIGGER_SPELL
            | spell_effect_types::SPELL_EFFECT_TRIGGER_SPELL_WITH_VALUE
            | spell_effect_types::SPELL_EFFECT_TRIGGER_MISSILE_SPELL_WITH_VALUE
            | spell_effect_types::SPELL_EFFECT_TRIGGER_SPELL_2
            | spell_effect_types::SPELL_EFFECT_FORCE_CAST
            | spell_effect_types::SPELL_EFFECT_FORCE_CAST_WITH_VALUE
            | spell_effect_types::SPELL_EFFECT_FORCE_CAST_2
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
    apply_weapon_damage_effects_scaled_like_cpp(
        host,
        item_guid_generator,
        spell_info,
        spell_id,
        direct_effect_index,
        direct_effect_bonus_coefficient_from_ap,
        caster_guid,
        target_guid,
        cast_id,
        spell_visual_id,
        metadata,
        1.0,
        1,
        false,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_weapon_damage_effects_scaled_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    direct_effect_index: u32,
    _direct_effect_bonus_coefficient_from_ap: f32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual_id: u32,
    metadata: SpellCastMetadata,
    chain_multiplier: f32,
    target_count: usize,
    apply_aoe_cap: bool,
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
            let raw_bp = if eff.effect_index == 0 {
                metadata
                    .triggered_effect_base_points_override_like_cpp
                    .unwrap_or(eff.effect_base_points)
            } else {
                eff.effect_base_points
            };
            let bp = super::combo_and_duration::calc_combo_scaled_effect_base_points_like_cpp(
                host,
                spell_info,
                spell_id,
                metadata
                    .actual_spell_difficulty_id_like_cpp
                    .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp()),
                eff.effect_index,
                raw_bp,
                caster_guid,
                metadata,
            );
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

    let is_ranged = {
        let hub = host.hub_ref();
        let diff_id = host.core().current_map_difficulty_id_like_cpp();
        let diffs = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        hub.catalogs.spell_store().is_some_and(|store| {
            store.spell_dmg_class_for_difficulty_like_cpp(spell_id, diff_id, diffs)
                == Some(crate::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP)
                || store
                    .misc_attributes_for_difficulty_like_cpp(spell_id, diff_id, diffs)
                    .is_some_and(|a| {
                        a[0] & wow_data::spell::attributes::SPELL_ATTR0_USES_RANGED_SLOT != 0
                    })
        })
    };
    let attack_type = if is_ranged {
        WeaponAttackType::RangedAttack
    } else {
        WeaponAttackType::BaseAttack
    };
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let (weapon_min, weapon_max, attack_time_ms, attack_power, equipped_weapon_entry) =
        if caster_guid == player_guid && caster_guid.is_player() {
            host.core()
                .with_owned_player_like_cpp(|player| {
                    let unit = player.unit();
                    let mut dmg = unit.weapon_damage(attack_type);
                    if dmg[0] <= 0.0 && dmg[1] <= 0.0 {
                        dmg = player.weapon_damage_like_cpp(attack_type);
                    }
                    let speed_ms = unit.base_attack_speed()[attack_type as usize];
                    let speed_ms = if speed_ms == 0 { 2000 } else { speed_ms };
                    let ap = if is_ranged {
                        player.total_ranged_attack_power_like_cpp()
                    } else {
                        player.total_attack_power_like_cpp()
                    };
                    let equip_slot = if is_ranged {
                        wow_entities::EQUIPMENT_SLOT_RANGED
                    } else {
                        wow_entities::EQUIPMENT_SLOT_MAINHAND
                    };
                    let entry = crate::player_cast_session::equipped_slot_item_state_like_cpp(
                        player, equip_slot,
                    )
                    .filter(|&(_, is_broken, _)| !is_broken)
                    .map(|(entry, _, _)| entry);
                    (
                        dmg[0].max(0.0),
                        dmg[1].max(dmg[0].max(0.0)),
                        speed_ms,
                        ap,
                        entry,
                    )
                })
                .unwrap_or((1.0, 2.0, 2000, 0.0, None))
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
                    let dmg = creature.unit().weapon_damage(attack_type);
                    let speed_ms = creature.base_attack_time_like_cpp() as u32;
                    Some((
                        dmg[0].max(0.0),
                        dmg[1].max(dmg[0].max(0.0)),
                        speed_ms,
                        0.0,
                        None,
                    ))
                })
                .unwrap_or((1.0, 2.0, 2000, 0.0, None))
        };

    let base_weapon = (weapon_min + weapon_max) * 0.5;
    // C++ `Unit::GetAPMultiplier(attType, normalized)` (`Unit.cpp:10269-10305`):
    // 2H = 3.3s, 1H = 2.4s, Dagger = 1.7s, Thrown = 2.0s, Bow/Gun/Crossbow =
    // actual weapon delay (`item_delay / 1000.0`, fallback `attack_time_ms / 1000.0`).
    let speed_sec = {
        let hub = host.hub_ref();
        let weapon_delay_sec = equipped_weapon_entry
            .and_then(|e| {
                hub.catalogs
                    .items
                    .stats_store
                    .as_deref()?
                    .weapon_template(e)
            })
            .filter(|w| w.item_delay > 0)
            .map(|w| f32::from(w.item_delay) / 1000.0)
            .unwrap_or_else(|| (attack_time_ms as f32 / 1000.0).max(0.25));
        if !has_normalized {
            weapon_delay_sec.max(0.25)
        } else if let Some(subclass) = equipped_weapon_entry
            .and_then(|e| hub.catalogs.items.store.as_deref()?.get(e))
            .map(|rec| rec.subclass_id)
        {
            match subclass {
                1 | 5 | 6 | 8 | 10 | 20 => 3.3_f32, // 2H Axe/Mace/Polearm/Sword/Staff/FishingPole
                0 | 4 | 7 | 9 | 11 | 12 | 13 => 2.4_f32, // 1H Axe/Mace/Sword/Warglaive/Exotic/Fist
                15 => 1.7_f32,                      // Dagger
                16 => 2.0_f32,                      // Thrown
                _ => weapon_delay_sec.max(0.25),    // Bow/Gun/Crossbow/Wand: actual delay in 3.4.3
            }
        } else if is_ranged {
            weapon_delay_sec.max(0.25)
        } else {
            2.4_f32
        }
    };
    let ap_bonus = (attack_power.max(0.0) / 14.0) * speed_sec;
    let raw_damage = ((base_weapon + ap_bonus) * (weapon_pct / 100.0) + flat_bonus as f32).max(0.0);
    let mut damage_amount = raw_damage.round() as u32;
    if damage_amount == 0 && (base_weapon > 0.0 || flat_bonus > 0) {
        damage_amount = 1;
    }

    // C++ `Spell::EffectWeaponDmg` (`SpellEffects.cpp:2860`): weapon damage spells
    // pass through `Unit::MeleeDamageBonusDone` (never `SpellDamageBonusDone`).
    damage_amount = represented_melee_damage_bonus_done_like_cpp(
        host,
        spell_id,
        direct_effect_index,
        caster_guid,
        target_guid,
        is_ranged,
        speed_sec,
        damage_amount,
    );
    damage_amount = super::area_targets::scale_multi_target_amount_like_cpp(
        damage_amount,
        chain_multiplier,
        target_count,
        apply_aoe_cap,
    );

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
                                let _ = unit.finish_spell(slot);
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

/// C++ `Spell::EffectInebriate` Drunken Vomit (`67468`) trigger (`SpellEffects.cpp:3474-3479`).
#[allow(clippy::too_many_arguments)]
pub(super) async fn maybe_trigger_drunken_vomit_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    player_guid: ObjectGuid,
    target_guid: ObjectGuid,
    damage: i32,
    cast_id: ObjectGuid,
    metadata: SpellCastMetadata,
) {
    let Some(cur) = super::player_drunk_value_before_inebriate_like_cpp(host, target_guid) else {
        return;
    };
    if super::should_trigger_drunken_vomit_like_cpp(
        cur,
        damage,
        rand::Rng::gen_range(&mut rand::thread_rng(), 0_u8..100),
    ) {
        let self_target = SpellTargetData {
            unit: player_guid,
            ..SpellTargetData::default()
        };
        let _ = apply_trigger_spell_effect_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            super::SPELL_DRUNKEN_VOMIT_LIKE_CPP,
            None,
            player_guid,
            player_guid,
            cast_id,
            &self_target,
            metadata,
        )
        .await;
    }
}

/// C++ `Spell::EffectTaunt` Hand of Reckoning (`62124` -> `67485`) trigger (`SpellEffects.cpp:2716-2718`).
#[allow(clippy::too_many_arguments)]
pub(super) async fn maybe_trigger_hand_of_reckoning_damage_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
) {
    if super::should_trigger_hand_of_reckoning_damage_like_cpp(host, spell_id, target_guid) {
        let _ = apply_trigger_spell_effect_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            super::SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP,
            None,
            caster_guid,
            target_guid,
            cast_id,
            target_data,
            metadata,
        )
        .await;
    }
}

#[path = "class_effects_mobility.rs"]
mod mobility;
pub(super) use mobility::{
    apply_charge_effect_like_cpp, apply_knock_back_effect_like_cpp,
    apply_leap_or_jump_effect_like_cpp, read_unit_pos_and_radius, relocate_unit_on_current_map,
};
