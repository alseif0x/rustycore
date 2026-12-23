// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Caster resolution, cooldown recording, and deferred non-creature cast
//! enqueueing (`SMART_ACTION_INVOKER_CAST` `134`, `SMART_ACTION_SELF_CAST` `85`,
//! and GameObject-origin `SMART_ACTION_CAST` `11`) for SmartAI pending casts.

use wow_core::{ObjectGuid, Position};
use wow_entities::PhaseShift;
use wow_map::MapManager;
use wow_packet::packets::spell::SpellCastLogData;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_entities::creature_spell_publication::{
    creature_spell_cast_log_data_unrestricted_like_cpp, unit_combat_log_data_for_player_like_cpp,
};

use crate::smart_script_runtime::{SmartScriptPendingCastLikeCpp, SmartScriptTickSummaryLikeCpp};

pub(crate) fn should_defer_creature_smart_cast_like_cpp(
    action: &wow_ai::SmartActionOutput,
) -> bool {
    match action {
        wow_ai::SmartActionOutput::Cast {
            self_cast,
            invoker_cast,
            target,
            ..
        } => {
            *invoker_cast
                || (*self_cast
                    && !matches!(
                        target.target_type,
                        wow_ai::SmartTargetType::Self_ | wow_ai::SmartTargetType::None
                    ))
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn resolve_smart_cast_caster_like_cpp(
    map: &wow_map::Map,
    caster_guid: ObjectGuid,
    spell_id: u32,
    is_triggered: bool,
    category_id: u32,
    start_recovery_category: u32,
    now_ms: u64,
    spell_info: Option<&wow_data::SpellInfo>,
) -> Option<(
    bool,
    bool,
    bool,
    u16,
    Option<ObjectGuid>,
    Position,
    PhaseShift,
    f32,
    SpellCastLogData,
)> {
    if caster_guid.is_creature() {
        return map.get_typed_creature(caster_guid).map(|c| {
            let ctrl = &c.unit().subsystems().control;
            let can_have_gcd = ctrl.controlled_by_player
                || ctrl.is_charmed()
                || c.is_charmed_owned_by_player_or_player_like_cpp();
            let history = &c.unit().subsystems().spells.history;
            let cd_blocked = !is_triggered && history.has_cooldown(spell_id, category_id, now_ms);
            let gcd_blocked = !is_triggered
                && can_have_gcd
                && start_recovery_category != 0
                && history.has_global_cooldown(start_recovery_category, now_ms);
            (
                c.is_alive(),
                !cd_blocked && !gcd_blocked,
                can_have_gcd,
                u16::from(c.unit().data().level.max(1) as u8),
                c.unit().attacking(),
                c.unit().world().position(),
                c.unit().world().phase_shift().clone(),
                c.visibility_range_like_cpp(),
                creature_spell_cast_log_data_unrestricted_like_cpp(c, spell_info),
            )
        });
    }
    if caster_guid.is_player() {
        return map.get_typed_player(caster_guid).map(|p| {
            let history = &p.unit().subsystems().spells.history;
            let cd_blocked = !is_triggered && history.has_cooldown(spell_id, category_id, now_ms);
            let gcd_blocked = !is_triggered
                && start_recovery_category != 0
                && history.has_global_cooldown(start_recovery_category, now_ms);
            (
                p.unit().is_alive(),
                !cd_blocked && !gcd_blocked,
                true,
                u16::from(p.level_like_cpp().max(1)),
                p.unit().attacking(),
                p.unit().world().position(),
                p.unit().world().phase_shift().clone(),
                p.unit()
                    .world()
                    .visibility_distance_override_like_cpp()
                    .unwrap_or(wow_entities::VISIBILITY_RADIUS_LIKE_CPP),
                unit_combat_log_data_for_player_like_cpp(p),
            )
        });
    }
    if caster_guid.is_game_object() {
        return map.get_typed_game_object(caster_guid).map(|go| {
            (
                true,
                true,
                false,
                1,
                None,
                go.world().position(),
                go.world().phase_shift().clone(),
                go.world()
                    .visibility_distance_override_like_cpp()
                    .unwrap_or(wow_entities::VISIBILITY_RADIUS_LIKE_CPP),
                SpellCastLogData::default(),
            )
        });
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn record_smart_cast_cooldowns_like_cpp(
    map: &mut wow_map::Map,
    caster_guid: ObjectGuid,
    spell_id: u32,
    now_ms: u64,
    recovery_ms: u32,
    category_id: u32,
    category_recovery_ms: u32,
    can_have_gcd: bool,
    gcd_ms: u32,
    start_recovery_category: u32,
) {
    let apply = |unit: &mut wow_entities::Unit| {
        let history = &mut unit.subsystems_mut().spells.history;
        if recovery_ms > 0 || category_recovery_ms > 0 {
            let _ = history.start_cooldown(
                now_ms,
                spell_id,
                0,
                u64::from(recovery_ms),
                category_id,
                u64::from(category_recovery_ms),
                false,
            );
        }
        if can_have_gcd && gcd_ms > 0 && start_recovery_category != 0 {
            history.add_global_cooldown(start_recovery_category, now_ms, u64::from(gcd_ms));
        }
    };
    if caster_guid.is_creature() {
        let _ = map.with_creature_mut_like_cpp(caster_guid, |c| {
            apply(c.unit_mut());
        });
    } else if caster_guid.is_player()
        && let Some(p) = map.get_typed_player_mut(caster_guid)
    {
        apply(p.unit_mut());
    }
}

/// Resolve and enqueue deferred non-creature SmartAI casts:
/// - `SMART_ACTION_INVOKER_CAST` (`134`, `SmartScript.cpp:667-706`): `invoker` (`Unit`) casts on `target` (`Unit`).
/// - `SMART_ACTION_SELF_CAST` (`85`, `SmartScript.cpp:634-666`): each `Unit` target casts on itself.
/// - `SMART_ACTION_CAST` (`11`, `SmartScript.cpp:566-633`) from a `GameObject` script origin: `go` casts on `Unit` targets.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_deferred_smart_cast_action_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    source_guid: ObjectGuid,
    spell_id: u32,
    cast_flags: u32,
    self_cast: bool,
    invoker_cast: bool,
    target: &wow_ai::SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    const SMARTCAST_INTERRUPT_PREVIOUS: u32 = 0x01;
    const SMARTCAST_AURA_NOT_PRESENT: u32 = 0x20;
    if spell_id == 0 {
        return;
    }
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let source_pos = if source_guid.is_creature() {
        map_entry
            .map()
            .get_typed_creature(source_guid)
            .map(|c| c.unit().world().position())
    } else if source_guid.is_game_object() {
        map_entry
            .map()
            .get_typed_game_object(source_guid)
            .map(|go| go.world().position())
    } else if source_guid.is_player() {
        map_entry
            .map()
            .get_typed_player(source_guid)
            .map(|p| p.unit().world().position())
    } else {
        None
    };
    let targets = match target.target_type {
        wow_ai::SmartTargetType::ClosestPlayer => {
            let max_dist = if target.params[0] == 0 {
                50.0_f32
            } else {
                target.params[0] as f32
            };
            source_pos
                .and_then(|src| {
                    recipients
                        .iter()
                        .filter(|r| {
                            r.is_in_world && r.map_id == map_id && r.instance_id == instance_id
                        })
                        .filter_map(|r| {
                            let d = src.distance(&r.position);
                            (d <= max_dist).then_some((d, r.guid))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, g)| vec![g])
                })
                .unwrap_or_default()
        }
        wow_ai::SmartTargetType::PlayerDistance => {
            let max_dist = target.params[0] as f32;
            source_pos
                .map(|src| {
                    recipients
                        .iter()
                        .filter(|r| {
                            r.is_in_world
                                && r.map_id == map_id
                                && r.instance_id == instance_id
                                && src.distance(&r.position) <= max_dist
                        })
                        .map(|r| r.guid)
                        .collect()
                })
                .unwrap_or_default()
        }
        wow_ai::SmartTargetType::PlayerRange => {
            let min_dist = target.params[0] as f32;
            let max_dist = target.params[1] as f32;
            source_pos
                .map(|src| {
                    recipients
                        .iter()
                        .filter(|r| {
                            if !(r.is_in_world
                                && r.map_id == map_id
                                && r.instance_id == instance_id)
                            {
                                return false;
                            }
                            let d = src.distance(&r.position);
                            d >= min_dist && d <= max_dist
                        })
                        .map(|r| r.guid)
                        .collect()
                })
                .unwrap_or_default()
        }
        _ => crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
            source_guid,
            map_id,
            instance_id,
            target,
            recipients,
        ),
    };
    let require_absent = (cast_flags & SMARTCAST_AURA_NOT_PRESENT) != 0;
    let interrupt_prev = (cast_flags & SMARTCAST_INTERRUPT_PREVIOUS) != 0;
    let target_has_aura = |map: &wow_map::Map, g: ObjectGuid| -> bool {
        let check = |unit: &wow_entities::Unit| {
            let auras = &unit.subsystems().auras;
            auras.has_aura_spell_like_cpp(spell_id)
                || auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == spell_id as i32)
        };
        if g.is_creature() {
            map.get_typed_creature(g).is_some_and(|c| check(c.unit()))
        } else if g.is_player() {
            map.get_typed_player(g).is_some_and(|p| check(p.unit()))
        } else {
            false
        }
    };
    let interrupt_unit = |map: &mut wow_map::Map, g: ObjectGuid| {
        if g.is_creature() {
            let _ = map.with_creature_mut_like_cpp(g, |c| {
                c.unit_mut().interrupt_non_melee_spells(None, false, false);
            });
        } else if g.is_player()
            && let Some(p) = map.get_typed_player_mut(g)
        {
            p.unit_mut().interrupt_non_melee_spells(None, false, false);
        }
    };
    let unit_exists = |map: &wow_map::Map, g: ObjectGuid| -> bool {
        (g.is_creature() && map.get_typed_creature(g).is_some())
            || (g.is_player() && map.get_typed_player(g).is_some())
    };

    if invoker_cast {
        let Some(caster_guid) = target.invoker else {
            return;
        };
        if !unit_exists(map_entry.map(), caster_guid) {
            return;
        }
        let mut interrupted = false;
        for target_guid in targets {
            if !unit_exists(map_entry.map(), target_guid)
                || (require_absent && target_has_aura(map_entry.map(), target_guid))
            {
                continue;
            }
            if interrupt_prev && !interrupted {
                interrupt_unit(map_entry.map_mut(), caster_guid);
                interrupted = true;
            }
            summary.pending_casts.push(SmartScriptPendingCastLikeCpp {
                map_id,
                instance_id,
                caster_guid,
                spell_id,
                cast_flags,
                self_cast: caster_guid == target_guid,
                invoker_cast: caster_guid != target_guid,
                invoker_guid: Some(target_guid),
            });
            summary.state_mutations += 1;
        }
    } else if self_cast {
        for target_guid in targets {
            if !unit_exists(map_entry.map(), target_guid)
                || (require_absent && target_has_aura(map_entry.map(), target_guid))
            {
                continue;
            }
            if interrupt_prev {
                interrupt_unit(map_entry.map_mut(), target_guid);
            }
            summary.pending_casts.push(SmartScriptPendingCastLikeCpp {
                map_id,
                instance_id,
                caster_guid: target_guid,
                spell_id,
                cast_flags,
                self_cast: true,
                invoker_cast: false,
                invoker_guid: Some(target_guid),
            });
            summary.state_mutations += 1;
        }
    } else if source_guid.is_game_object()
        && map_entry.map().get_typed_game_object(source_guid).is_some()
    {
        for target_guid in targets {
            if !unit_exists(map_entry.map(), target_guid)
                || (require_absent && target_has_aura(map_entry.map(), target_guid))
            {
                continue;
            }
            summary.pending_casts.push(SmartScriptPendingCastLikeCpp {
                map_id,
                instance_id,
                caster_guid: source_guid,
                spell_id,
                cast_flags,
                self_cast: false,
                invoker_cast: true,
                invoker_guid: Some(target_guid),
            });
            summary.state_mutations += 1;
        }
    }
}
