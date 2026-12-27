// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ SmartAI polling-context population (`Range`, `HasAura`, `VictimCasting`,
//! `TargetBuffed`, `FriendlyHealthPct`, `FriendlyIsCc`, `FriendlyMissingBuff`,
//! `DistanceCreature`, `DistanceGameObject`) with lazy world queries.

use std::collections::{HashMap, HashSet};

use wow_ai::{SmartEventContext, SmartNearbyFriendlyUnitSnapshot, SmartNearbyObjectSnapshot};
use wow_constants::UnitState;
use wow_core::{ObjectGuid, Position};
use wow_entities::{CurrentSpellSlot, Unit};
use wow_map::{Map, MapManager};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_combat::build_event_context;
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
    apply_smart_action_to_creature,
};

const FRIENDLY_CC_UNIT_STATES_LIKE_CPP: u32 = UnitState::CHARMED.bits()
    | UnitState::STUNNED.bits()
    | UnitState::FLEEING.bits()
    | UnitState::ROOT.bits()
    | UnitState::CONFUSED.bits();

/// Collect active aura spell IDs and `(spell_id, stack_count)` pairs across both
/// `applied_auras` and `runtime_applications_like_cpp()` without duplicating shared slots.
pub(crate) fn collect_unit_aura_stacks_like_cpp(unit: &Unit) -> (Vec<u32>, Vec<(u32, u32)>) {
    let auras = &unit.subsystems().auras;
    let mut stacks_by_spell: HashMap<u32, u32> = HashMap::new();
    let mut seen_runtime_spells: HashSet<u32> = HashSet::new();
    for app in auras.runtime_applications_like_cpp().values() {
        if let Ok(spell_id) = u32::try_from(app.spell_id)
            && spell_id != 0
        {
            let count = u32::from(app.stack_count.max(1));
            *stacks_by_spell.entry(spell_id).or_insert(0) += count;
            seen_runtime_spells.insert(spell_id);
        }
    }
    for applied in &auras.applied_auras {
        if applied.spell_id != 0 && !seen_runtime_spells.contains(&applied.spell_id) {
            *stacks_by_spell.entry(applied.spell_id).or_insert(0) += 1;
        }
    }
    let ids: Vec<u32> = stacks_by_spell.keys().copied().collect();
    let stacks: Vec<(u32, u32)> = stacks_by_spell.into_iter().collect();
    (ids, stacks)
}

fn unit_non_melee_casting_spell_id_like_cpp(unit: &Unit) -> Option<u32> {
    if let Some(generic) = unit.current_spell(CurrentSpellSlot::Generic) {
        return Some(generic.spell_id);
    }
    if let Some(channeled) = unit.current_spell(CurrentSpellSlot::Channeled) {
        return Some(channeled.spell_id);
    }
    None
}

fn unit_is_cc_like_cpp(unit: &Unit) -> bool {
    unit.has_unit_state(FRIENDLY_CC_UNIT_STATES_LIKE_CPP)
        || unit.subsystems().control.is_charmed()
        || unit
            .movement_flags_like_cpp()
            .contains(wow_constants::movement::MovementFlag::ROOT)
}

fn populate_polling_context_from_map_like_cpp(
    map: &Map,
    creature_guid: ObjectGuid,
    creature_pos: Position,
    creature_faction: u32,
    needs: (bool, bool, bool),
    ctx: &mut SmartEventContext,
) {
    // 1. Victim snapshot (distance, target_health_pct, target_casting_spell_id, target_aura_stacks).
    if let Some(victim_guid) = ctx.invoker {
        if victim_guid.is_player() {
            if let Some(player) = map.get_typed_player(victim_guid) {
                let unit = player.unit();
                ctx.distance = Some(creature_pos.distance(&unit.world().position()));
                let max_hp = unit.data().max_health;
                if max_hp > 0 {
                    ctx.target_health_pct =
                        Some(((unit.data().health.saturating_mul(100)) / max_hp) as u32);
                }
                ctx.target_casting_spell_id = unit_non_melee_casting_spell_id_like_cpp(unit);
                ctx.target_aura_stacks = collect_unit_aura_stacks_like_cpp(unit).1;
            }
        } else if let Some(target_c) = map.get_typed_creature(victim_guid) {
            let unit = target_c.unit();
            ctx.distance = Some(creature_pos.distance(&target_c.position()));
            let max_hp = target_c.max_health();
            if max_hp > 0 {
                ctx.target_health_pct =
                    Some(((target_c.current_health().saturating_mul(100)) / max_hp) as u32);
            }
            ctx.target_casting_spell_id = unit_non_melee_casting_spell_id_like_cpp(unit);
            ctx.target_aura_stacks = collect_unit_aura_stacks_like_cpp(unit).1;
        }
    }

    let (need_friendly, need_dist_creature, need_dist_go) = needs;
    if need_friendly || need_dist_creature {
        let all_units = map.typed_combat_unit_guids_like_cpp();
        for other_guid in all_units {
            if other_guid == creature_guid || !other_guid.is_any_type_creature() {
                continue;
            }
            let Some(other) = map.get_typed_creature(other_guid) else {
                continue;
            };
            if !other.is_alive() {
                continue;
            }
            let dist = creature_pos.distance(&other.position());
            if need_dist_creature {
                ctx.nearby_creatures.push(SmartNearbyObjectSnapshot {
                    guid: other_guid,
                    entry: other.entry(),
                    spawn_id: other.spawn_id(),
                    distance: dist,
                });
            }
            if need_friendly && creature_faction != 0 && other.faction() == creature_faction {
                let max_hp = other.max_health();
                let health_pct = if max_hp > 0 {
                    ((other.current_health().saturating_mul(100)) / max_hp) as u32
                } else {
                    0
                };
                let (aura_ids, _) = collect_unit_aura_stacks_like_cpp(other.unit());
                ctx.nearby_friendly_units
                    .push(SmartNearbyFriendlyUnitSnapshot {
                        guid: other_guid,
                        distance: dist,
                        health_pct,
                        in_combat: other.is_in_combat()
                            || other.unit().subsystems().combat.has_combat()
                            || other
                                .unit()
                                .unit_flags_like_cpp()
                                .contains(wow_constants::unit::UnitFlags::IN_COMBAT),
                        is_cc: unit_is_cc_like_cpp(other.unit()),
                        active_auras: aura_ids,
                    });
            }
        }
    }

    if need_dist_go {
        let (_, go_guids) = map.game_event_smart_ai_target_guids_like_cpp();
        for go_guid in go_guids {
            if let Some(go) = map.get_typed_game_object(go_guid) {
                ctx.nearby_gameobjects.push(SmartNearbyObjectSnapshot {
                    guid: go_guid,
                    entry: go.world().object().entry(),
                    spawn_id: go.spawn_id(),
                    distance: creature_pos.distance(&go.world().position()),
                });
            }
        }
    }
}

/// Step 6 of `run_admitted_creature_smart_scripts_like_cpp`: per-tick `OnUpdate(diff_ms)`
/// for every admitted alive creature with scripts, populating victim/aura/polling context
/// before evaluating `SmartScriptRuntime::on_update`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tick_admitted_creatures_on_update_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    admitted_creatures: &[(u16, u32, ObjectGuid)],
    dead_keys: &HashSet<(u16, u32, ObjectGuid)>,
    diff_ms: u32,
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
        // Phase A (immutable map borrow): read creature metadata, ensure runtime, and
        // populate victim + lazy friendly/distance snapshots cleanly without aliasing.
        let prepared = {
            let map = map_entry.map();
            map.get_typed_creature(guid)
                .filter(|c| c.is_alive())
                .and_then(|creature| {
                    let entry = creature.entry();
                    let spawn_id = creature.spawn_id();
                    let (rt, newly_created) = state.ensure_runtime(
                        (map_id, instance_id, guid),
                        entry,
                        spawn_id,
                        store,
                    )?;
                    let in_combat = creature.is_in_combat();
                    let invoker = creature.unit().attacking();
                    rt.set_in_combat(in_combat);
                    let mut ctx = build_event_context(creature, invoker, 0, 0, diff_id);
                    let needs = rt.needs_polling_world_queries_like_cpp();
                    populate_polling_context_from_map_like_cpp(
                        map,
                        guid,
                        creature.position(),
                        creature.faction(),
                        needs,
                        &mut ctx,
                    );
                    let script_holders = store.get_script_for_creature(entry, spawn_id);
                    let mut cand_invokers = vec![ctx.invoker];
                    if ctx.invoker.is_some() {
                        cand_invokers.push(None);
                    }
                    for f in &ctx.nearby_friendly_units {
                        if !cand_invokers.contains(&Some(f.guid)) {
                            cand_invokers.push(Some(f.guid));
                        }
                    }
                    let cond_ctx = wow_world_core::session::FullPlayerConditionContextLikeCpp {
                        area_table_store: catalogs.area_table_store.as_deref(),
                        quest_store: catalogs.quest_store.as_deref(),
                        faction_store: catalogs.faction_store.as_deref(),
                        player_condition_store: catalogs.player_condition_store.as_deref(),
                        active_expansion: catalogs.server_expansion,
                        server_expansion: catalogs.server_expansion,
                        ..Default::default()
                    };
                    ctx.condition_filter =
                        wow_world_core::session::build_smart_event_condition_filter_on_map_like_cpp(
                            catalogs.condition_store.as_deref(),
                            map,
                            script_holders,
                            guid,
                            &cand_invokers,
                            &cond_ctx,
                        );
                    let mut actions = if newly_created {
                        rt.on_initialize(Some(store), &ctx)
                    } else {
                        Vec::new()
                    };
                    actions.extend(rt.on_update(diff_ms, &ctx, Some(store)));
                    Some(actions)
                })
        };
        let Some(actions) = prepared else {
            continue;
        };
        summary.creatures_ticked += 1;
        if actions.is_empty() {
            continue;
        }
        let _ = map_entry
            .map_mut()
            .with_creature_mut_like_cpp(guid, |creature| {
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
            });
    }
}
