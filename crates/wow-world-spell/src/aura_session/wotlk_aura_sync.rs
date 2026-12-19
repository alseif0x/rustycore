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
use wow_packet::packets::movement::MoveSetFlag;

use super::wotlk_aura_effects::{
    WotlkAuraEffectSummaryLikeCpp, resolve_spell_effects_for_wotlk_aura,
};
use crate::SpellExecutionHostLikeCpp;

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

const AURA_EXTENDED_UNIT_FLAGS3_MASK: UnitFlags3 = UnitFlags3::FAKE_DEAD
    .union(UnitFlags3::ALTERNATIVE_DEFAULT_LANGUAGE);


/// Synchronize extended WotLK 3.4.3 aura effects (`WaterWalk`, `FeatherFall`,
/// `Hover`, `Disarm*`, `FeignDeath`, `Unattackable`, `ArenaPreparation`,
/// `SetFFAPvP`, `CloneCaster`, `ModScale*`) on the canonical Player.
pub fn sync_player_wotlk_aura_effects_like_cpp<H: SpellExecutionHostLikeCpp>(host: &mut H) {
    let Some(summary) = WotlkAuraEffectSummaryLikeCpp::compute_for_player_host_like_cpp(host)
    else {
        return;
    };

    let Some((mover_guid, flag_packets)) = host.core().mutate_canonical_player_like_cpp(|player| {
        let mover_guid = player.guid();
        let unit = player.unit_mut();

        let f1 = unit.unit_flags_like_cpp();
        unit.set_unit_flags_like_cpp((f1 & !AURA_EXTENDED_UNIT_FLAGS_MASK) | summary.unit_flags);

        let f2 = unit.unit_flags2_like_cpp();
        // `SPELL_AURA_ALLOW_TALENT_SWAPPING` (`SpellAuraEffects.cpp:2567`) is player-only.
        let player_f2_mask = AURA_EXTENDED_UNIT_FLAGS2_MASK.union(UnitFlags2::ALLOW_CHANGING_TALENTS);
        let player_f2_bits = if summary.allow_talent_swapping {
            summary.unit_flags2.union(UnitFlags2::ALLOW_CHANGING_TALENTS)
        } else {
            summary.unit_flags2
        };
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
        (mover_guid, packets)
    }) else {
        return;
    };

    for (opcode, sequence_index) in flag_packets {
        let bytes = MoveSetFlag {
            opcode,
            mover_guid,
            sequence_index,
        }
        .to_bytes();
        host.core().send_raw_packet(&bytes);
    }
}

/// Synchronize extended WotLK 3.4.3 aura effects (`Disarm*`, `FeignDeath`,
/// `Unattackable`, `CloneCaster`, `WaterWalk`, `FeatherFall`, `Hover`,
/// `ModScale*`) on a canonical creature.
pub fn sync_creature_wotlk_aura_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_guid: ObjectGuid,
) {
    if !creature_guid.is_creature() {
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
                        summary.observe_effect_like_cpp(eff.effect_aura, eff.effect_base_points);
                    }
                }
            }
            let unit = creature.unit_mut();
            let f1 = unit.unit_flags_like_cpp();
            unit.set_unit_flags_like_cpp(
                (f1 & !AURA_EXTENDED_UNIT_FLAGS_MASK) | summary.unit_flags,
            );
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

