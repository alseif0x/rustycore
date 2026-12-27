// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ SmartAI combat callback dispatchers:
//! - `SmartAI::SpellHit` (`SmartAI.cpp:594-597`) & `SmartGameObjectAI::SpellHit`
//!   (`SmartAI.cpp:1088-1091`, `SMART_EVENT_SPELLHIT = 8`),
//! - `SmartAI::SpellHitTarget` (`SmartAI.cpp:599-602`, `SMART_EVENT_SPELLHIT_TARGET = 31`),
//! - `SmartAI::HealReceived` (`SmartAI.cpp:630-633`, `Unit.cpp:6313`,
//!   `SMART_EVENT_RECEIVE_HEAL = 53`),
//! - `SmartAI::KilledUnit` (`SmartAI.cpp:556-559`, `Unit.cpp:10651-10652, 10683-10684`,
//!   `SMART_EVENT_KILL = 5`).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use wow_ai::{SmartEventContext, SmartEventType};
use wow_core::ObjectGuid;
use wow_entities::{Creature, PhaseShift};
use wow_map::MapManager;
use wow_world_core::session::directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistry};
use wow_world_core::session::{
    SessionCore, SharedCanonicalMapManager, SmartCombatHookEventLikeCpp,
};
use wow_world_entities::creature_aggro_contracts::{
    CreatureSmartCorpseRemovedEventLikeCpp, CreatureSmartDamagedTargetEventLikeCpp,
    CreatureSmartKillEventLikeCpp, CreatureSmartSpellHitTargetEventLikeCpp,
    CreatureSmartSpellLifecycleEventLikeCpp, CreatureSmartSpellLifecycleKindLikeCpp,
};

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_lifecycle::deliver_creature_text_packets_like_cpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_actions::execute_map_smart_actions_like_cpp;
use crate::smart_script_pending_casts::{
    SmartScriptExecutedCastLikeCpp, append_executed_smart_cast_deliveries_like_cpp,
    execute_smart_pending_casts_like_cpp,
};
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
    apply_smart_action_to_creature,
};

pub(crate) fn build_event_context(
    creature: &Creature,
    invoker: Option<ObjectGuid>,
    var0: u32,
    var1: u32,
    difficulty_id: u32,
) -> SmartEventContext {
    let max_hp = creature.max_health();
    let health_pct = if max_hp > 0 {
        Some(((creature.current_health().saturating_mul(100)) / max_hp) as u32)
    } else {
        Some(0)
    };
    let max_mana = u64::from(creature.unit().data().max_power[0].max(0) as u32);
    let mana_pct = if max_mana > 0 {
        let cur_mana = u64::from(creature.unit().data().power[0].max(0) as u32);
        Some(((cur_mana.saturating_mul(100)) / max_mana) as u32)
    } else {
        None
    };
    let (active_auras, active_aura_stacks) =
        crate::smart_script_polling::collect_unit_aura_stacks_like_cpp(creature.unit());
    SmartEventContext {
        invoker,
        var0,
        var1,
        string_param: None,
        health_pct,
        mana_pct,
        target_health_pct: None,
        distance: None,
        difficulty_id,
        is_player_invoker: invoker.is_some_and(|g| g.is_player()),
        is_charmed: creature.unit().subsystems().control.is_charmed(),
        active_auras,
        active_aura_stacks,
        ..SmartEventContext::default()
    }
}

/// C++ `MAX_NESTED_EVENTS` guard (`SmartScript.h`) preventing unbounded recursion
/// when a combat SmartAI callback casts a spell or kills a target that triggers
/// another combat SmartAI callback.
const MAX_NESTED_SMART_COMBAT_EVENTS_LIKE_CPP: u8 = 5;

thread_local! {
    static SMART_COMBAT_NESTING_DEPTH: Cell<u8> = const { Cell::new(0) };
}

struct NestingGuardLikeCpp;

impl NestingGuardLikeCpp {
    fn try_enter() -> Option<Self> {
        SMART_COMBAT_NESTING_DEPTH.with(|depth| {
            let cur = depth.get();
            if cur >= MAX_NESTED_SMART_COMBAT_EVENTS_LIKE_CPP {
                None
            } else {
                depth.set(cur + 1);
                Some(Self)
            }
        })
    }
}

impl Drop for NestingGuardLikeCpp {
    fn drop(&mut self) {
        SMART_COMBAT_NESTING_DEPTH.with(|depth| {
            depth.set(depth.get().saturating_sub(1));
        });
    }
}

/// Result summary of one live SmartAI combat callback dispatch.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CombatSmartAiDispatchSummaryLikeCpp {
    pub events_processed: usize,
    pub actions_executed: usize,
    pub casts_executed: usize,
    pub packets_delivered: usize,
    pub state_mutations: usize,
}

fn event_subject_guid(event: SmartCombatHookEventLikeCpp) -> ObjectGuid {
    match event {
        SmartCombatHookEventLikeCpp::SpellHit { target_guid, .. } => target_guid,
        SmartCombatHookEventLikeCpp::SpellHitTarget { caster_guid, .. } => caster_guid,
        SmartCombatHookEventLikeCpp::ReceiveHeal { target_guid, .. } => target_guid,
        SmartCombatHookEventLikeCpp::Kill { killer_guid, .. } => killer_guid,
        SmartCombatHookEventLikeCpp::DamagedTarget { attacker_guid, .. } => attacker_guid,
        SmartCombatHookEventLikeCpp::SpellLifecycle { caster_guid, .. } => caster_guid,
        SmartCombatHookEventLikeCpp::AreaTrigger { player_guid, .. } => player_guid,
        SmartCombatHookEventLikeCpp::GoLootStateChanged { go_guid, .. }
        | SmartCombatHookEventLikeCpp::GoEventInform { go_guid, .. } => go_guid,
    }
}

fn event_allows_gameobject(event: SmartCombatHookEventLikeCpp) -> bool {
    matches!(
        event,
        SmartCombatHookEventLikeCpp::SpellHit { .. }
            | SmartCombatHookEventLikeCpp::GoLootStateChanged { .. }
            | SmartCombatHookEventLikeCpp::GoEventInform { .. }
    )
}

#[allow(clippy::too_many_arguments)]
fn evaluate_combat_event_on_locked_map_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    event: SmartCombatHookEventLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> usize {
    let subject_guid = event_subject_guid(event);
    let valid_subject = subject_guid.is_any_type_creature()
        || (event_allows_gameobject(event) && subject_guid.is_game_object());
    if !valid_subject {
        return 0;
    }
    let Some(managed_map) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return 0;
    };
    let diff_id = managed_map.difficulty() as u32;
    let store = catalogs.smart_scripts.as_ref();
    let mut fired = 0usize;

    if subject_guid.is_any_type_creature() {
        let _ = managed_map
            .map_mut()
            .with_creature_mut_like_cpp(subject_guid, |creature| {
                let entry = creature.entry();
                let spawn_id = creature.spawn_id();
                if let Some((rt, newly_created)) = state.ensure_runtime(
                    (map_id, instance_id, subject_guid),
                    entry,
                    spawn_id,
                    store,
                ) {
                    let base_ctx = build_event_context(creature, None, 0, 0, diff_id);
                    let mut actions = if newly_created {
                        rt.on_initialize(Some(store), &base_ctx)
                    } else {
                        Vec::new()
                    };
                    let event_actions = match event {
                        SmartCombatHookEventLikeCpp::SpellHit {
                            caster_guid,
                            spell_id,
                            school_mask,
                            ..
                        } => rt.on_spell_hit_like_cpp(
                            caster_guid,
                            spell_id,
                            school_mask,
                            &base_ctx,
                            Some(store),
                        ),
                        SmartCombatHookEventLikeCpp::SpellHitTarget {
                            target_guid,
                            spell_id,
                            school_mask,
                            ..
                        } => rt.on_spell_hit_target_like_cpp(
                            target_guid,
                            spell_id,
                            school_mask,
                            &base_ctx,
                            Some(store),
                        ),
                        SmartCombatHookEventLikeCpp::ReceiveHeal {
                            healer_guid,
                            heal_amount,
                            ..
                        } => rt.on_receive_heal_like_cpp(
                            healer_guid,
                            heal_amount,
                            &base_ctx,
                            Some(store),
                        ),
                        SmartCombatHookEventLikeCpp::Kill {
                            victim_guid,
                            victim_is_player,
                            victim_entry,
                            ..
                        } => rt.on_kill_like_cpp(
                            victim_guid,
                            victim_is_player,
                            victim_entry,
                            &base_ctx,
                            Some(store),
                        ),
                        SmartCombatHookEventLikeCpp::DamagedTarget {
                            victim_guid,
                            damage,
                            ..
                        } => rt.on_damaged_target_like_cpp(
                            victim_guid,
                            damage,
                            &base_ctx,
                            Some(store),
                        ),
                        SmartCombatHookEventLikeCpp::SpellLifecycle { spell_id, kind, .. } => {
                            let ev_type = match kind {
                                0 => SmartEventType::OnSpellStart,
                                1 => SmartEventType::OnSpellCast,
                                _ => SmartEventType::OnSpellFailed,
                            };
                            rt.on_spell_lifecycle_like_cpp(
                                ev_type,
                                spell_id,
                                &base_ctx,
                                Some(store),
                            )
                        }
                        SmartCombatHookEventLikeCpp::AreaTrigger { .. }
                        | SmartCombatHookEventLikeCpp::GoLootStateChanged { .. }
                        | SmartCombatHookEventLikeCpp::GoEventInform { .. } => Vec::new(),
                    };
                    if !event_actions.is_empty() {
                        fired += 1;
                        summary.events_processed += 1;
                    }
                    actions.extend(event_actions);
                    for action in actions {
                        apply_smart_action_to_creature(
                            creature,
                            map_id,
                            instance_id,
                            subject_guid,
                            action,
                            catalogs,
                            recipients,
                            creature_names,
                            deliveries,
                            summary,
                        );
                    }
                }
            });
    } else if subject_guid.is_game_object() {
        match event {
            SmartCombatHookEventLikeCpp::SpellHit {
                caster_guid,
                spell_id,
                school_mask,
                ..
            } => {
                fired += crate::smart_script_triggers::dispatch_smart_go_spell_hit_on_locked_map_like_cpp(
                    map_guard,
                    state,
                    map_id,
                    instance_id,
                    subject_guid,
                    caster_guid,
                    spell_id,
                    school_mask,
                    catalogs,
                    summary,
                );
            }
            SmartCombatHookEventLikeCpp::GoLootStateChanged {
                go_guid,
                loot_state,
                unit_guid,
            } => {
                fired += crate::smart_script_triggers::dispatch_smart_go_loot_state_changed_on_locked_map_like_cpp(
                    map_guard,
                    state,
                    map_id,
                    instance_id,
                    go_guid,
                    loot_state,
                    unit_guid,
                    catalogs,
                    summary,
                );
            }
            SmartCombatHookEventLikeCpp::GoEventInform { go_guid, event_id } => {
                fired += crate::smart_script_triggers::dispatch_smart_go_event_inform_on_locked_map_like_cpp(
                    map_guard,
                    state,
                    map_id,
                    instance_id,
                    go_guid,
                    event_id,
                    catalogs,
                    summary,
                );
            }
            _ => {}
        }
    }

    fired
}

/// Dispatch tick-recorded creature combat & spell-lifecycle SmartAI events
/// (`DAMAGED_TARGET = 33`, `KILL = 5`, `SPELLHIT = 8`, `SPELLHIT_TARGET = 31`,
/// `ON_SPELL_START = 85`, `ON_SPELL_CAST = 83`, `ON_SPELL_FAILED = 84`)
/// inside `run_admitted_creature_smart_scripts_like_cpp`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_tick_combat_smart_events_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    damaged_targets: &[CreatureSmartDamagedTargetEventLikeCpp],
    creature_kills: &[CreatureSmartKillEventLikeCpp],
    spell_hit_targets: &[CreatureSmartSpellHitTargetEventLikeCpp],
    spell_lifecycle_events: &[CreatureSmartSpellLifecycleEventLikeCpp],
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    for dmg in damaged_targets {
        let _ = evaluate_combat_event_on_locked_map_like_cpp(
            map_guard,
            state,
            dmg.map_id,
            dmg.instance_id,
            SmartCombatHookEventLikeCpp::DamagedTarget {
                attacker_guid: dmg.attacker_guid,
                victim_guid: dmg.victim_guid,
                damage: dmg.damage,
            },
            catalogs,
            recipients,
            creature_names,
            deliveries,
            summary,
        );
    }
    for kill in creature_kills {
        let _ = evaluate_combat_event_on_locked_map_like_cpp(
            map_guard,
            state,
            kill.map_id,
            kill.instance_id,
            SmartCombatHookEventLikeCpp::Kill {
                killer_guid: kill.killer_guid,
                victim_guid: kill.victim_guid,
                victim_is_player: false,
                victim_entry: kill.victim_entry,
            },
            catalogs,
            recipients,
            creature_names,
            deliveries,
            summary,
        );
    }
    for hit in spell_hit_targets {
        // C++ `Spell::TargetInfo::DoDamageAndTriggers` (`Spell.cpp:3003-3007`):
        // target `SpellHit` fires immediately before caster `SpellHitTarget`.
        if hit.target_guid.is_any_type_creature() || hit.target_guid.is_game_object() {
            let _ = evaluate_combat_event_on_locked_map_like_cpp(
                map_guard,
                state,
                hit.map_id,
                hit.instance_id,
                SmartCombatHookEventLikeCpp::SpellHit {
                    target_guid: hit.target_guid,
                    caster_guid: Some(hit.caster_guid),
                    spell_id: hit.spell_id,
                    school_mask: hit.school_mask,
                },
                catalogs,
                recipients,
                creature_names,
                deliveries,
                summary,
            );
        }
        if hit.caster_guid.is_any_type_creature() {
            let _ = evaluate_combat_event_on_locked_map_like_cpp(
                map_guard,
                state,
                hit.map_id,
                hit.instance_id,
                SmartCombatHookEventLikeCpp::SpellHitTarget {
                    caster_guid: hit.caster_guid,
                    target_guid: hit.target_guid,
                    spell_id: hit.spell_id,
                    school_mask: hit.school_mask,
                },
                catalogs,
                recipients,
                creature_names,
                deliveries,
                summary,
            );
        }
    }
    for ev in spell_lifecycle_events {
        let kind = match ev.kind {
            CreatureSmartSpellLifecycleKindLikeCpp::Start => 0,
            CreatureSmartSpellLifecycleKindLikeCpp::Cast => 1,
            CreatureSmartSpellLifecycleKindLikeCpp::Failed => 2,
        };
        let _ = evaluate_combat_event_on_locked_map_like_cpp(
            map_guard,
            state,
            ev.map_id,
            ev.instance_id,
            SmartCombatHookEventLikeCpp::SpellLifecycle {
                caster_guid: ev.caster_guid,
                spell_id: ev.spell_id,
                kind,
            },
            catalogs,
            recipients,
            creature_names,
            deliveries,
            summary,
        );
    }
}

/// Dispatch C++ `SmartAI::IsSummonedBy` (`SMART_EVENT_JUST_SUMMONED = 54`)
/// on a newly spawned temporary summon (after `on_initialize`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_just_summoned_smart_ai_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    summon_guid: ObjectGuid,
    summoner_guid: Option<ObjectGuid>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let diff_id = map_entry.difficulty() as u32;
    let store = catalogs.smart_scripts.as_ref();
    let _ = map_entry
        .map_mut()
        .with_creature_mut_like_cpp(summon_guid, |summon| {
            let entry = summon.entry();
            let spawn_id = summon.spawn_id();
            if let Some((rt, newly_created)) =
                state.ensure_runtime((map_id, instance_id, summon_guid), entry, spawn_id, store)
            {
                let base_ctx = build_event_context(summon, summoner_guid, 0, 0, diff_id);
                let mut actions = if newly_created {
                    rt.on_initialize(Some(store), &base_ctx)
                } else {
                    Vec::new()
                };
                let summoned = rt.on_just_summoned_like_cpp(summoner_guid, &base_ctx, Some(store));
                if !summoned.is_empty() {
                    summary.events_processed += 1;
                }
                actions.extend(summoned);
                for action in actions {
                    apply_smart_action_to_creature(
                        summon,
                        map_id,
                        instance_id,
                        summon_guid,
                        action,
                        catalogs,
                        recipients,
                        creature_names,
                        deliveries,
                        summary,
                    );
                }
            }
        });
}

/// Dispatch C++ `SmartAI::JustReachedHome` (`SMART_EVENT_REACHED_HOME = 21`)
/// for admitted alive creatures whose home-movement spline just completed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_reached_home_smart_ai_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    admitted_creatures: &[(u16, u32, ObjectGuid)],
    dead_keys: &HashSet<(u16, u32, ObjectGuid)>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let store = catalogs.smart_scripts.as_ref();
    for &(map_id, instance_id, guid) in admitted_creatures {
        if dead_keys.contains(&(map_id, instance_id, guid)) {
            continue;
        }
        let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
            continue;
        };
        let diff_id = map_entry.difficulty() as u32;
        let _ = map_entry
            .map_mut()
            .with_creature_mut_like_cpp(guid, |creature| {
                if !creature.is_alive() || !creature.take_ai_just_reached_home() {
                    return;
                }
                let entry = creature.entry();
                let spawn_id = creature.spawn_id();
                if let Some((rt, newly_created)) =
                    state.ensure_runtime((map_id, instance_id, guid), entry, spawn_id, store)
                {
                    let ctx = build_event_context(creature, None, 0, 0, diff_id);
                    let mut actions = if newly_created {
                        rt.on_initialize(Some(store), &ctx)
                    } else {
                        Vec::new()
                    };
                    actions.extend(rt.on_reached_home_like_cpp(&ctx, Some(store)));
                    summary.events_processed += 1;
                    for action in actions {
                        apply_smart_action_to_creature(
                            creature,
                            map_id,
                            instance_id,
                            guid,
                            action,
                            catalogs,
                            recipients,
                            creature_names,
                            deliveries,
                            summary,
                        );
                    }
                }
            });
    }
}

/// Dispatch C++ `SmartAI::CorpseRemoved` (`36`) and `SmartAI::OnDespawn` (`86`)
/// for creatures whose corpses decayed during the lifecycle phase.
pub(crate) fn dispatch_corpses_removed_smart_ai_like_cpp(
    map_guard: &MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    corpses_removed: &[CreatureSmartCorpseRemovedEventLikeCpp],
    catalogs: &CreatureTextCatalogsLikeCpp,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let store = catalogs.smart_scripts.as_ref();
    for ev in corpses_removed {
        let diff_id = map_guard
            .find_map(u32::from(ev.map_id), ev.instance_id)
            .map_or(0, |m| m.difficulty() as u32);
        let key = (ev.map_id, ev.instance_id, ev.creature_guid);
        if let Some((rt, _)) = state.ensure_runtime(key, ev.entry, ev.spawn_id, store) {
            let ctx = SmartEventContext {
                difficulty_id: diff_id,
                ..SmartEventContext::default()
            };
            let mut actions =
                rt.on_corpse_removed_like_cpp(ev.respawn_delay_secs, &ctx, Some(store));
            actions.extend(rt.on_despawn_like_cpp(&ctx, Some(store)));
            if !actions.is_empty() {
                summary.events_processed += 1;
                for action in actions {
                    summary.actions_executed += 1;
                    summary.deferred_actions.push((
                        ev.map_id,
                        ev.instance_id,
                        ev.creature_guid,
                        action,
                    ));
                }
            }
        }
        state.remove(ev.map_id, ev.instance_id, ev.creature_guid);
    }
}

/// Dispatch C++ `SmartAI::OnDespawn` (`86`) for a timer-expired temporary summon
/// immediately before removing its runtime state.
pub(crate) fn dispatch_temp_summon_on_despawn_like_cpp(
    map_guard: &MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    summon_guid: ObjectGuid,
    summon_entry: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let store = catalogs.smart_scripts.as_ref();
    let diff_id = map_guard
        .find_map(u32::from(map_id), instance_id)
        .map_or(0, |m| m.difficulty() as u32);
    let key = (map_id, instance_id, summon_guid);
    if let Some((rt, _)) = state.ensure_runtime(key, summon_entry, 0, store) {
        let ctx = SmartEventContext {
            difficulty_id: diff_id,
            ..SmartEventContext::default()
        };
        let actions = rt.on_despawn_like_cpp(&ctx, Some(store));
        if !actions.is_empty() {
            summary.events_processed += 1;
            for action in actions {
                summary.actions_executed += 1;
                summary
                    .deferred_actions
                    .push((map_id, instance_id, summon_guid, action));
            }
        }
    }
}

/// Derive chained combat SmartAI callbacks from executed `SmartScriptPendingCastLikeCpp`
/// outcomes (matching C++ `Unit::DealHeal` -> `HealReceived`, `Spell::DoDamageAndTriggers`
/// -> `SpellHit` / `SpellHitTarget`, and `Unit::Kill` -> `KilledUnit`).
pub fn executed_smart_cast_combat_events_like_cpp(
    executed: &[SmartScriptExecutedCastLikeCpp],
) -> Vec<(u16, u32, SmartCombatHookEventLikeCpp)> {
    let mut events = Vec::new();
    for cast in executed {
        if cast.target_log_data.is_none() || cast.spell_id == 0 {
            continue;
        }
        if cast.heal_raw > 0 && cast.target_guid.is_any_type_creature() {
            events.push((
                cast.map_id,
                cast.instance_id,
                SmartCombatHookEventLikeCpp::ReceiveHeal {
                    target_guid: cast.target_guid,
                    healer_guid: Some(cast.caster_guid),
                    heal_amount: cast.heal_raw,
                },
            ));
        }
        if cast.target_guid.is_any_type_creature() || cast.target_guid.is_game_object() {
            events.push((
                cast.map_id,
                cast.instance_id,
                SmartCombatHookEventLikeCpp::SpellHit {
                    target_guid: cast.target_guid,
                    caster_guid: Some(cast.caster_guid),
                    spell_id: cast.spell_id,
                    school_mask: u32::from(cast.school_mask.max(1)),
                },
            ));
        }
        if cast.caster_guid.is_any_type_creature() {
            events.push((
                cast.map_id,
                cast.instance_id,
                SmartCombatHookEventLikeCpp::SpellHitTarget {
                    caster_guid: cast.caster_guid,
                    target_guid: cast.target_guid,
                    spell_id: cast.spell_id,
                    school_mask: u32::from(cast.school_mask.max(1)),
                },
            ));
            events.push((
                cast.map_id,
                cast.instance_id,
                SmartCombatHookEventLikeCpp::SpellLifecycle {
                    caster_guid: cast.caster_guid,
                    spell_id: cast.spell_id,
                    kind: 1,
                },
            ));
        }
        if cast.damage_applied > 0 && cast.caster_guid.is_any_type_creature() {
            events.push((
                cast.map_id,
                cast.instance_id,
                SmartCombatHookEventLikeCpp::DamagedTarget {
                    attacker_guid: cast.caster_guid,
                    victim_guid: cast.target_guid,
                    damage: cast.damage_applied,
                },
            ));
        }
        let target_killed = cast.damage_applied > 0
            && cast
                .target_log_data
                .as_ref()
                .is_some_and(|log| log.health == 0);
        if target_killed && cast.caster_guid.is_any_type_creature() {
            let victim_is_player = cast.target_guid.is_player();
            events.push((
                cast.map_id,
                cast.instance_id,
                SmartCombatHookEventLikeCpp::Kill {
                    killer_guid: cast.caster_guid,
                    victim_guid: cast.target_guid,
                    victim_is_player,
                    victim_entry: if victim_is_player {
                        0
                    } else {
                        cast.target_guid.entry()
                    },
                },
            ));
        }
    }
    events
}

/// Dispatch one live SmartAI combat callback (`OnSpellHit`, `OnSpellHitTarget`,
/// `OnReceiveHeal`, or `OnKill`) for a canonical in-world `Creature` (or
/// `GameObject` for `OnSpellHit`).
///
/// Lock contract: snapshots `PlayerRegistry` recipients outside `MapManager`,
/// acquires `MapManager` -> `catalogs.smart_runtime_state`, drops
/// `smart_runtime_state` before any `spawn_group_hook`, executes pending casts
/// under `MapManager`, drops `MapManager`, delivers packets/hooks strictly
/// outside all locks, and dispatches any chained pending-cast combat events
/// under the `MAX_NESTED_SMART_COMBAT_EVENTS_LIKE_CPP` guard.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_combat_smart_ai_like_cpp(
    map_id: u16,
    instance_id: u32,
    event: SmartCombatHookEventLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> CombatSmartAiDispatchSummaryLikeCpp {
    dispatch_combat_smart_ai_inner_like_cpp(
        map_id,
        instance_id,
        event,
        catalogs,
        manager,
        registry,
        &group_for_player,
    )
}

#[allow(clippy::too_many_arguments)]
fn dispatch_combat_smart_ai_inner_like_cpp(
    map_id: u16,
    instance_id: u32,
    event: SmartCombatHookEventLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> CombatSmartAiDispatchSummaryLikeCpp {
    let mut out = CombatSmartAiDispatchSummaryLikeCpp::default();
    if catalogs.smart_scripts.is_empty() {
        return out;
    }
    let Some(_guard) = NestingGuardLikeCpp::try_enter() else {
        return out;
    };

    let recipients = registry.creature_text_recipients(&group_for_player);
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let mut executed_casts = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
    let subject_guid = event_subject_guid(event);

    {
        let Ok(mut map_guard) = manager.lock() else {
            return out;
        };
        if let Ok(mut state) = catalogs.smart_runtime_state.lock() {
            out.events_processed += evaluate_combat_event_on_locked_map_like_cpp(
                &mut map_guard,
                &mut state,
                map_id,
                instance_id,
                event,
                catalogs,
                &recipients,
                None,
                &mut deliveries,
                &mut summary,
            );
            if !summary.deferred_actions.is_empty() {
                let admitted: Vec<(u16, u32, ObjectGuid)> = if subject_guid.is_any_type_creature() {
                    vec![(map_id, instance_id, subject_guid)]
                } else {
                    Vec::new()
                };
                execute_map_smart_actions_like_cpp(
                    &mut map_guard,
                    &mut state,
                    &admitted,
                    catalogs,
                    &recipients,
                    None,
                    &mut deliveries,
                    &mut summary,
                );
            }
            drop(state);
        }

        if !summary.pending_spawn_group_actions.is_empty()
            && let Some(hook) = catalogs.spawn_group_hook.as_deref()
        {
            for req in &summary.pending_spawn_group_actions.clone() {
                if let Some(map_entry) =
                    map_guard.find_map_mut(u32::from(req.map_id), req.instance_id)
                    && hook(
                        map_entry.map_mut(),
                        req.group_id,
                        req.spawn,
                        req.spawn_flags,
                    )
                {
                    summary.state_mutations += 1;
                    summary.mark_visibility_dirty_like_cpp(req.map_id, req.instance_id);
                }
            }
        }

        if !summary.pending_casts.is_empty() {
            executed_casts = execute_smart_pending_casts_like_cpp(
                &mut map_guard,
                &summary.pending_casts,
                catalogs.spell_store.as_deref(),
                catalogs.spell_duration_store.as_deref(),
                catalogs.difficulty_store.as_deref(),
            );
            for r in &recipients {
                if !r.is_in_world {
                    continue;
                }
                if let Some(map_entry) = map_guard.find_map(u32::from(r.map_id), r.instance_id)
                    && let Some(player) = map_entry.map().get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, player.unit().world().phase_shift().clone());
                }
            }
        }
    }

    if !executed_casts.is_empty() {
        append_executed_smart_cast_deliveries_like_cpp(
            &executed_casts,
            &recipients,
            &recipient_phases,
            catalogs.spell_x_spell_visual_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
            &mut deliveries,
        );
    }

    out.casts_executed = executed_casts.len();
    out.actions_executed = summary.actions_executed;
    out.state_mutations = summary.state_mutations;
    out.packets_delivered = deliver_creature_text_packets_like_cpp(&deliveries, registry);

    if !summary.pending_game_event_controls.is_empty()
        && let Some(hook) = catalogs.game_event_control_hook.as_deref()
    {
        for &(start, event_id) in &summary.pending_game_event_controls {
            if hook(start, event_id) {
                out.state_mutations += 1;
            }
        }
    }
    if !summary.pending_conversation_script_events.is_empty() {
        let conv_registry = wow_world_core::session::global_conversation_script_registry_like_cpp();
        for ev in &summary.pending_conversation_script_events {
            conv_registry.dispatch_like_cpp(ev);
        }
    }
    for &(dirty_map_id, dirty_instance_id) in &summary.visibility_dirty_maps {
        for r in &recipients {
            if r.is_in_world && r.map_id == dirty_map_id && r.instance_id == dirty_instance_id {
                let _ = registry.request_current_visibility_refresh(
                    r.registration,
                    dirty_map_id,
                    dirty_instance_id,
                );
            }
        }
    }

    for (c_map, c_inst, chained) in executed_smart_cast_combat_events_like_cpp(&executed_casts) {
        let sub = dispatch_combat_smart_ai_inner_like_cpp(
            c_map,
            c_inst,
            chained,
            catalogs,
            manager,
            registry,
            group_for_player,
        );
        out.events_processed += sub.events_processed;
        out.actions_executed += sub.actions_executed;
        out.casts_executed += sub.casts_executed;
        out.packets_delivered += sub.packets_delivered;
        out.state_mutations += sub.state_mutations;
    }

    out
}

pub(crate) fn dispatch_combat_smart_ai_from_session_core_hook_like_cpp(
    core: &SessionCore,
    event: SmartCombatHookEventLikeCpp,
) {
    let is_area_trigger = matches!(event, SmartCombatHookEventLikeCpp::AreaTrigger { .. });
    let subject_guid = event_subject_guid(event);
    let valid_subject = is_area_trigger
        || subject_guid.is_any_type_creature()
        || (event_allows_gameobject(event) && subject_guid.is_game_object());
    if !valid_subject {
        return;
    }
    let (Some(manager), Some(registry), Some(catalogs)) = (
        core.canonical_map_manager.as_ref(),
        core.player_registry.as_deref(),
        crate::live_creature_text_catalogs_like_cpp(),
    ) else {
        return;
    };
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    let group_snapshots = core
        .group_registry()
        .map(|reg| reg.snapshots())
        .unwrap_or_default();
    let group_for_player = |p_guid: ObjectGuid| {
        group_snapshots
            .iter()
            .find(|group| group.members.contains(&p_guid))
            .map(|group| ObjectGuid::create_group(group.group_guid))
    };
    if let SmartCombatHookEventLikeCpp::AreaTrigger {
        trigger_id,
        player_guid,
    } = event
    {
        let _ = crate::smart_script_triggers::dispatch_smart_area_trigger_like_cpp(
            map_id,
            instance_id,
            trigger_id,
            player_guid,
            catalogs,
            manager,
            registry,
            group_for_player,
        );
        return;
    }
    let _ = dispatch_combat_smart_ai_like_cpp(
        map_id,
        instance_id,
        event,
        catalogs,
        manager,
        registry,
        group_for_player,
    );
}
