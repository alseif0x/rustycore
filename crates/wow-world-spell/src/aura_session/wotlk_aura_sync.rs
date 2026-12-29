// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical player and creature synchronization for [`WotlkAuraEffectSummaryLikeCpp`],
//! split from `wotlk_aura_effects.rs` (`L4` / `#48`).

use wow_constants::{
    ServerOpcodes, UnitFlags, UnitFlags2, UnitFlags3, UnitPvpFlags, movement::MovementFlag,
};
use wow_core::ObjectGuid;
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_INVISIBILITY, SPELL_AURA_MOD_INVISIBILITY_DETECT, SPELL_AURA_MOD_STEALTH,
    SPELL_AURA_MOD_STEALTH_DETECT, SPELL_AURA_MOD_STEALTH_LEVEL,
};
use wow_entities::UnitVisibilityAuraSyncInputLikeCpp;
use wow_packet::packets::movement::MoveSetFlag;

/// C++ `AuraType::SPELL_AURA_DETECT_STEALTH` (`SpellAuraDefines.h:299`, `Object.cpp:1704`).
const SPELL_AURA_DETECT_STEALTH_LIKE_CPP: i32 = 228;

use super::wotlk_aura_effects::{
    WotlkAuraEffectSummaryLikeCpp, resolve_spell_effects_for_wotlk_aura,
};
use crate::SpellExecutionHostLikeCpp;

fn observe_visibility_aura_effect_like_cpp(
    vis: &mut UnitVisibilityAuraSyncInputLikeCpp,
    effect: &wow_data::SpellEffectInfo,
) {
    let Ok(aura_type) = usize::try_from(effect.effect_misc_value_1) else {
        return;
    };
    if aura_type >= vis.invisibility.len() {
        return;
    }
    let bit = 1_u64 << aura_type;
    let amount = effect.calc_value_no_caster_like_cpp();
    match effect.effect_aura {
        SPELL_AURA_MOD_STEALTH => {
            vis.stealth_flags |= bit;
            vis.stealth[aura_type] = vis.stealth[aura_type].saturating_add(amount);
        }
        SPELL_AURA_MOD_STEALTH_LEVEL => {
            // C++ `HandleModStealthLevel` (`SpellAuraEffects.cpp:1640-1656`): modifies stealth
            // strength without setting `stealth_flags`.
            vis.stealth[aura_type] = vis.stealth[aura_type].saturating_add(amount);
        }
        SPELL_AURA_MOD_STEALTH_DETECT => {
            vis.stealth_detect[aura_type] = vis.stealth_detect[aura_type].saturating_add(amount);
        }
        SPELL_AURA_DETECT_STEALTH_LIKE_CPP => {
            // C++ `Object.cpp:1704`: unconditional detection for matching stealth type.
            vis.stealth_detect_unconditional_flags |= bit;
        }
        SPELL_AURA_MOD_INVISIBILITY => {
            vis.invisibility_flags |= bit;
            vis.invisibility[aura_type] = vis.invisibility[aura_type].saturating_add(amount);
        }
        SPELL_AURA_MOD_INVISIBILITY_DETECT => {
            vis.invisibility_detect_flags |= bit;
            vis.invisibility_detect[aura_type] =
                vis.invisibility_detect[aura_type].saturating_add(amount);
        }
        _ => {}
    }
}

fn compute_player_visibility_aura_sync_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
) -> UnitVisibilityAuraSyncInputLikeCpp {
    let mut vis = UnitVisibilityAuraSyncInputLikeCpp::default();
    let hub = host.hub_ref();
    let Some(store) = hub.catalogs.spell_store() else {
        return vis;
    };
    let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
    let Some(auras) = hub.resolved_player_visible_auras_like_cpp() else {
        return vis;
    };
    for aura in auras.values() {
        if let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) {
            for eff in effects {
                if 1u32
                    .checked_shl(eff.effect_index)
                    .is_none_or(|bit| aura.effect_mask & bit == 0)
                {
                    continue;
                }
                observe_visibility_aura_effect_like_cpp(&mut vis, eff);
            }
        }
    }
    vis
}

const AURA_EXTENDED_UNIT_FLAGS_MASK: UnitFlags = UnitFlags::DISARMED
    .union(UnitFlags::NON_ATTACKABLE_2)
    .union(UnitFlags::PREPARATION)
    .union(UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT);

const AURA_EXTENDED_UNIT_FLAGS2_MASK: UnitFlags2 = UnitFlags2::FEIGN_DEATH
    .union(UnitFlags2::MIRROR_IMAGE)
    .union(UnitFlags2::DISARM_OFFHAND)
    .union(UnitFlags2::DISARM_RANGED)
    .union(UnitFlags2::NO_ACTIONS)
    .union(UnitFlags2::FORCE_MOVEMENT)
    .union(UnitFlags2::COMPREHEND_LANG);

const AURA_EXTENDED_UNIT_FLAGS3_MASK: UnitFlags3 =
    UnitFlags3::FAKE_DEAD.union(UnitFlags3::ALTERNATIVE_DEFAULT_LANGUAGE);

/// Synchronize extended WotLK 3.4.3 aura effects (`WaterWalk`, `FeatherFall`,
/// `Hover`, `Disarm*`, `FeignDeath`, `Unattackable`, `ArenaPreparation`,
/// `SetFFAPvP`, `CloneCaster`, `ModScale*`) on the canonical Player.
pub fn sync_player_wotlk_aura_effects_like_cpp<H: SpellExecutionHostLikeCpp>(host: &mut H) {
    let Some(summary) = WotlkAuraEffectSummaryLikeCpp::compute_for_player_host_like_cpp(host)
    else {
        return;
    };
    let vis_input = compute_player_visibility_aura_sync_like_cpp(host);

    let Some((mover_guid, flag_packets, vis_changed, entered_feign_death)) =
        host.core().mutate_canonical_player_like_cpp(|player| {
            let mover_guid = player.guid();
            let unit = player.unit_mut();

            let f1 = unit.unit_flags_like_cpp();
            unit.set_unit_flags_like_cpp(
                (f1 & !AURA_EXTENDED_UNIT_FLAGS_MASK) | summary.unit_flags,
            );

            let f2 = unit.unit_flags2_like_cpp();
            let had_feign_death = f2.contains(UnitFlags2::FEIGN_DEATH);
            // `SPELL_AURA_ALLOW_TALENT_SWAPPING` (`SpellAuraEffects.cpp:2567`) is player-only.
            let player_f2_mask =
                AURA_EXTENDED_UNIT_FLAGS2_MASK.union(UnitFlags2::ALLOW_CHANGING_TALENTS);
            let player_f2_bits = if summary.allow_talent_swapping {
                summary
                    .unit_flags2
                    .union(UnitFlags2::ALLOW_CHANGING_TALENTS)
            } else {
                summary.unit_flags2
            };
            let entered_feign_death =
                !had_feign_death && player_f2_bits.contains(UnitFlags2::FEIGN_DEATH);
            unit.set_unit_flags2_like_cpp((f2 & !player_f2_mask) | player_f2_bits);

            let f3 = unit.unit_flags3_like_cpp();
            unit.set_unit_flags3_like_cpp(
                (f3 & !AURA_EXTENDED_UNIT_FLAGS3_MASK) | summary.unit_flags3,
            );

            if summary.ffa_pvp {
                unit.set_pvp_flag_like_cpp(UnitPvpFlags::FFA_PVP);
            }

            if summary.has_scale_aura {
                unit.world_mut()
                    .object_mut()
                    .set_scale(summary.scale_multiplier);
            }

            let prev_mov = unit.movement_flags_like_cpp();
            let mut next_mov = prev_mov;
            let mut packets: Vec<(ServerOpcodes, u32)> = Vec::new();

            let transitions = [
                (
                    MovementFlag::WATER_WALK,
                    summary.water_walk,
                    ServerOpcodes::MoveSetWaterWalk,
                    ServerOpcodes::MoveSetLandWalk,
                ),
                (
                    MovementFlag::FALLING_SLOW,
                    summary.feather_fall,
                    ServerOpcodes::MoveSetFeatherFall,
                    ServerOpcodes::MoveSetNormalFall,
                ),
                (
                    MovementFlag::HOVER,
                    summary.hover,
                    ServerOpcodes::MoveSetHovering,
                    ServerOpcodes::MoveUnsetHovering,
                ),
            ];

            for (flag, desired, enable_op, disable_op) in transitions {
                let had = prev_mov.contains(flag);
                if had != desired {
                    if desired {
                        next_mov.insert(flag);
                    } else {
                        next_mov.remove(flag);
                    }
                    let seq = unit.next_movement_counter_like_cpp();
                    packets.push((if desired { enable_op } else { disable_op }, seq));
                }
            }
            if next_mov != prev_mov {
                unit.set_movement_flags_like_cpp(next_mov);
            }
            let vis_changed = unit.sync_visibility_detection_auras_like_cpp(&vis_input);
            unit.subsystems_mut()
                .auras
                .set_prevents_fleeing_like_cpp(summary.prevents_fleeing);
            (mover_guid, packets, vis_changed, entered_feign_death)
        })
    else {
        return;
    };

    if entered_feign_death {
        // C++ `AuraEffect::HandleFeignDeath` (`SpellAuraEffects.cpp:2217-2228`):
        // scale threat to 0 on all threatened enemies and stop PvE combat outside dungeons
        // (emitting `SMSG_THREAT_REMOVE`).
        let _ = crate::effect_session::apply_sanctuary_effect_like_cpp(host, mover_guid);
    }

    for (opcode, sequence_index) in flag_packets {
        let bytes = MoveSetFlag {
            opcode,
            mover_guid,
            sequence_index,
        }
        .to_bytes();
        host.core().send_raw_packet(&bytes);
    }
    if vis_changed {
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
    }
}

/// Synchronize extended WotLK 3.4.3 aura effects (`Disarm*`, `FeignDeath`,
/// `Unattackable`, `CloneCaster`, `WaterWalk`, `FeatherFall`, `Hover`,
/// `ModScale*`) on a canonical creature.
pub fn sync_creature_wotlk_aura_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_guid: ObjectGuid,
) {
    if !creature_guid.is_creature_or_vehicle() {
        return;
    }
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let _ = host
        .core_mut()
        .mutate_canonical_creature_by_guid_like_cpp(creature_guid, |creature| {
            let mut summary = WotlkAuraEffectSummaryLikeCpp::default();
            let mut vis_input = UnitVisibilityAuraSyncInputLikeCpp::default();
            let mut has_mod_fear = false;
            for applied in &creature.unit().subsystems().auras.applied_auras {
                let spell_id = applied.spell_id as i32;
                if let Some(effects) = resolve_spell_effects_for_wotlk_aura(
                    &spell_store,
                    spell_id,
                    difficulty_id,
                    difficulty_store.as_deref(),
                ) {
                    for eff in effects {
                        if applied.effect_mask & (1u32 << eff.effect_index) == 0 {
                            continue;
                        }
                        if eff.effect_aura == wow_data::spell::aura_types::SPELL_AURA_MOD_FEAR {
                            has_mod_fear = true;
                        }
                        summary.observe_effect_like_cpp(eff.effect_aura, eff.effect_base_points);
                        observe_visibility_aura_effect_like_cpp(&mut vis_input, eff);
                    }
                }
            }
            let unit = creature.unit_mut();
            unit.subsystems_mut()
                .auras
                .set_prevents_fleeing_like_cpp(summary.prevents_fleeing);
            let _ = unit.sync_visibility_detection_auras_like_cpp(&vis_input);
            let f1 = unit.unit_flags_like_cpp();
            let mut next_f1 = (f1 & !AURA_EXTENDED_UNIT_FLAGS_MASK) | summary.unit_flags;
            // C++ `AuraEffect::HandlePreventFleeing` (`SpellAuraEffects.cpp:2946-2959`):
            // since 3.0.2, `SPELL_AURA_PREVENTS_FLEEING (92)` cancels low-health fleeing
            // without affecting `SPELL_AURA_MOD_FEAR (7)`.
            if summary.prevents_fleeing && !has_mod_fear {
                next_f1.remove(wow_constants::UnitFlags::FLEEING);
            }
            unit.set_unit_flags_like_cpp(next_f1);
            let f2 = unit.unit_flags2_like_cpp();
            unit.set_unit_flags2_like_cpp(
                (f2 & !AURA_EXTENDED_UNIT_FLAGS2_MASK) | summary.unit_flags2,
            );
            let f3 = unit.unit_flags3_like_cpp();
            unit.set_unit_flags3_like_cpp(
                (f3 & !AURA_EXTENDED_UNIT_FLAGS3_MASK) | summary.unit_flags3,
            );
            let mut mov = unit.movement_flags_like_cpp();
            mov.set(MovementFlag::WATER_WALK, summary.water_walk);
            mov.set(MovementFlag::FALLING_SLOW, summary.feather_fall);
            mov.set(MovementFlag::HOVER, summary.hover);
            unit.set_movement_flags_like_cpp(mov);
            if summary.has_scale_aura {
                unit.world_mut()
                    .object_mut()
                    .set_scale(summary.scale_multiplier);
            }
        });
}
