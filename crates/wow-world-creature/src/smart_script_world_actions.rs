// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.19 SmartAI world-level & player-facing action executors
//! (`SmartScript.cpp`, L7 / #48):
//! - `SummonCreature` (`SMART_ACTION_SUMMON_CREATURE = 12`): spawns temporary
//!   `Creature` on the canonical `Map`, configures faction/home/despawn timer,
//!   engages invoker when `attack_invoker` is set, and triggers `JustSummoned`.
//! - Non-self `KillUnit` (`SMART_ACTION_KILL_UNIT = 37`): kills targeted
//!   creature(s) on the canonical `Map`.
//! - `SetInCombatWithZone` (`SMART_ACTION_SET_IN_COMBAT_WITH_ZONE = 98`): adds
//!   all in-world players on the same `(map_id, instance_id)` to threat/combat.
//! - `CallAreaExploredOrEventHappens` (`15`/`26`), `FailQuest` (`6`), and
//!   `CallKilledMonster` (`33`): mutates canonical `Player` quest state on the
//!   map and queues `QuestUpdateComplete`, `QuestGiverQuestFailed`, or
//!   `QuestUpdateAddCreditSimple` deliveries.
//! - `execute_smart_pending_casts_like_cpp`: resolves and executes queued
//!   `SmartScriptPendingCastLikeCpp` spells against canonical map entities.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};

use wow_ai::{SmartActionOutput, SmartEventType, SmartTargetSpec};
use wow_core::{ObjectGuid, Position};
use wow_data::SpellStore;
use wow_data::spell::spell_effect_types;
use wow_entities::{Creature, MapObjectRecord};
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::quest::{
    QuestGiverQuestFailed, QuestUpdateAddCreditSimple, QuestUpdateComplete,
};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_runtime::{CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp};
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptPendingCastLikeCpp,
    SmartScriptTickSummaryLikeCpp, apply_smart_action_to_creature, build_event_context,
};

/// C++ `QUEST_STATUS_COMPLETE` (`QuestDef.h`).
const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
/// C++ `QUEST_STATUS_INCOMPLETE` (`QuestDef.h`).
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
/// C++ `QUEST_STATUS_FAILED` (`QuestDef.h`).
const QUEST_STATUS_FAILED_LIKE_CPP: u8 = 5;
/// C++ `QUEST_STATE_COMPLETE` (`QuestDef.h`).
const QUEST_STATE_COMPLETE_LIKE_CPP: u32 = 0x0001;
/// C++ `QUEST_STATE_FAIL` (`QuestDef.h`).
const QUEST_STATE_FAIL_LIKE_CPP: u32 = 0x0002;
/// C++ `QUEST_OBJECTIVE_MONSTER` (`QuestDef.h`).
const QUEST_OBJECTIVE_MONSTER_LIKE_CPP: u8 = 0;

/// Non-colliding counter range for runtime SmartAI temporary summons.
static SMART_SUMMON_COUNTER: AtomicI64 = AtomicI64::new(0x4000_0000);

fn next_smart_summon_low_guid() -> i64 {
    SMART_SUMMON_COUNTER.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn is_nonzero_position(pos: Position) -> bool {
    pos.x != 0.0 || pos.y != 0.0 || pos.z != 0.0
}

pub(crate) fn resolve_player_targets(
    target: &SmartTargetSpec,
    map_id: u16,
    instance_id: u32,
    include_all_on_map: bool,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> Vec<ObjectGuid> {
    let mut targets = Vec::new();
    if include_all_on_map {
        for r in recipients {
            if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                targets.push(r.guid);
            }
        }
    } else {
        if let Some(inv) = target.invoker
            && inv.is_player()
        {
            targets.push(inv);
        }
        for &g in &target.stored {
            if g.is_player() && !targets.contains(&g) {
                targets.push(g);
            }
        }
    }
    targets
}

pub(crate) fn push_packet_to_player(
    player_guid: ObjectGuid,
    packet_bytes: Vec<u8>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    if let Some(r) = recipients.iter().find(|r| r.guid == player_guid && r.is_in_world) {
        deliveries.push(CreatureTextDeliveryLikeCpp {
            registration: r.registration,
            recipient_guid: r.guid,
            packet_bytes,
        });
    }
}

/// Spawn a temporary creature on the canonical `Map` owned by `summoner_guid`.
/// Shared by `SMART_ACTION_SUMMON_CREATURE` (`SmartScript.cpp:12`) and boss encounter
/// `SummonCreature` dispatch (`L15`).
///
/// Uses the existing represented summon contract: inherits non-zero summoner faction,
/// initializes health to `1000` (no `CreatureTemplate` lookup), does not emit `UpdateObject`
/// create packets, and schedules optional `forced_despawn_runtime` when `duration_ms > 0`.
#[allow(clippy::too_many_arguments)]
pub fn summon_temporary_creature_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    summoner_guid: ObjectGuid,
    entry: u32,
    position: Option<Position>,
    duration_ms: u32,
    attack_invoker: bool,
    invoker: Option<ObjectGuid>,
) -> Option<ObjectGuid> {
    if entry == 0 {
        return None;
    }
    let map_entry = map_guard.find_map_mut(u32::from(map_id), instance_id)?;
    let (summoner_pos, summoner_faction, summoner_victim) = map_entry
        .map()
        .get_typed_creature(summoner_guid)
        .map(|c| (c.position(), c.faction(), c.unit().attacking()))?;
    let spawn_pos = position.unwrap_or(summoner_pos);
    let low_guid = next_smart_summon_low_guid();
    let summon_guid =
        ObjectGuid::create_creature_like_cpp(summoner_guid.realm_id(), map_id, entry, low_guid);

    let mut summon = Creature::new(false);
    summon.unit_mut().world_mut().object_mut().create(summon_guid);
    summon.unit_mut().world_mut().object_mut().set_entry(entry);
    summon
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .ok()?;
    summon.unit_mut().world_mut().relocate(spawn_pos);
    summon.set_ai_home_position(spawn_pos);
    if summoner_faction != 0 {
        summon.set_faction(summoner_faction);
    }
    summon.unit_mut().set_max_health(1000);
    summon.unit_mut().set_health(1000);
    if duration_ms > 0 {
        let _ = summon.forced_despawn_runtime(duration_ms, 0, unix_now());
    }
    if attack_invoker
        && let Some(victim) = invoker.or(summoner_victim)
    {
        let combat = &mut summon.unit_mut().subsystems_mut().combat;
        let _ = combat.set_in_combat_with(victim, false, false);
        combat.add_threat(victim, 1.0);
        summon.unit_mut().set_attacking(Some(victim));
    }
    let record = MapObjectRecord::new_creature(summon).ok()?;
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(record)
        .ok()?;
    Some(summon_guid)
}

/// Execute world/map-level SmartAI actions that span multiple creatures or
/// canonical `Player` quest state. Unhandled actions are returned as `Some(action)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_world_smart_action_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    action: SmartActionOutput,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> Option<SmartActionOutput> {
    let store = catalogs.smart_scripts.as_ref();
    match action {
        SmartActionOutput::SummonCreature {
            entry,
            duration_ms,
            attack_invoker,
            target,
            ..
        } => {
            let Some(summon_guid) = summon_temporary_creature_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                entry,
                is_nonzero_position(target.position).then_some(target.position),
                duration_ms,
                attack_invoker,
                target.invoker,
            ) else {
                return None;
            };
            summary.state_mutations += 1;

            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let diff_id = map_entry.difficulty() as u32;
            let Some((summoner_entry, summoner_spawn)) = map_entry
                .map()
                .get_typed_creature(guid)
                .map(|c| (c.entry(), c.spawn_id()))
            else {
                return None;
            };

            // Fire SMART_EVENT_SUMMONED_UNIT on the summoner.
            let _ = map_entry.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                if let Some((rt, _)) = state.ensure_runtime(
                    (map_id, instance_id, guid),
                    summoner_entry,
                    summoner_spawn,
                    store,
                ) {
                    let ctx = build_event_context(creature, Some(summon_guid), entry, 0, diff_id);
                    let chained =
                        rt.process_events_for(SmartEventType::SummonedUnit, &ctx, Some(store));
                    summary.events_processed += 1;
                    for next in chained {
                        apply_smart_action_to_creature(
                            creature,
                            map_id,
                            instance_id,
                            guid,
                            next,
                            catalogs,
                            recipients,
                            creature_names,
                            deliveries,
                            summary,
                        );
                    }
                }
            });
            None
        }
        SmartActionOutput::KillUnit { target } => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let mut targets = target.stored;
            if targets.is_empty()
                && let Some(inv) = target.invoker
            {
                targets.push(inv);
            }
            for target_guid in targets {
                if !target_guid.is_creature() {
                    continue;
                }
                let _ = map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(target_guid, |victim| {
                        if victim.is_alive() {
                            victim.unit_mut().set_health(0);
                            victim.combat_stop();
                            summary.state_mutations += 1;
                        }
                    });
            }
            None
        }
        SmartActionOutput::SetInCombatWithZone => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let _ = map_entry.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                if !creature.is_alive() {
                    return;
                }
                let mut added = false;
                for r in recipients {
                    if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                        let combat = &mut creature.unit_mut().subsystems_mut().combat;
                        let _ = combat.set_in_combat_with(r.guid, false, false);
                        combat.add_threat(r.guid, 1.0);
                        added = true;
                    }
                }
                if added {
                    summary.state_mutations += 1;
                }
            });
            None
        }
        SmartActionOutput::CallAreaExploredOrEventHappens {
            quest_id,
            group,
            target,
        } => {
            if quest_id == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, group, recipients);
            for player_guid in players {
                let completed = map_entry
                    .map_mut()
                    .get_typed_player_mut(player_guid)
                    .is_some_and(|player| {
                        let Some(record) = player
                            .gameplay_state_mut()
                            .quests
                            .status_mut_like_cpp(quest_id)
                        else {
                            return false;
                        };
                        if record.status != QUEST_STATUS_INCOMPLETE_LIKE_CPP {
                            return false;
                        }
                        record.explored = true;
                        let should_complete = record.objective_counts.is_empty();
                        if should_complete {
                            record.status = QUEST_STATUS_COMPLETE_LIKE_CPP;
                            if let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
                                let _ = player
                                    .set_quest_slot_state_like_cpp(slot, QUEST_STATE_COMPLETE_LIKE_CPP);
                            }
                        }
                        true
                    });
                if completed {
                    summary.state_mutations += 1;
                    push_packet_to_player(
                        player_guid,
                        QuestUpdateComplete { quest_id }.to_bytes(),
                        recipients,
                        deliveries,
                    );
                }
            }
            None
        }
        SmartActionOutput::FailQuest { quest_id, target } => {
            if quest_id == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            for player_guid in players {
                let failed = map_entry
                    .map_mut()
                    .get_typed_player_mut(player_guid)
                    .is_some_and(|player| {
                        let Some(record) = player
                            .gameplay_state_mut()
                            .quests
                            .status_mut_like_cpp(quest_id)
                        else {
                            return false;
                        };
                        if record.status != QUEST_STATUS_INCOMPLETE_LIKE_CPP {
                            return false;
                        }
                        record.status = QUEST_STATUS_FAILED_LIKE_CPP;
                        if let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
                            let _ =
                                player.set_quest_slot_state_like_cpp(slot, QUEST_STATE_FAIL_LIKE_CPP);
                        }
                        true
                    });
                if failed {
                    summary.state_mutations += 1;
                    push_packet_to_player(
                        player_guid,
                        QuestGiverQuestFailed {
                            quest_id,
                            reason: 0,
                        }
                        .to_bytes(),
                        recipients,
                        deliveries,
                    );
                }
            }
            None
        }
        SmartActionOutput::CallKilledMonster {
            creature_entry,
            target,
        } => {
            if creature_entry == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            for player_guid in players {
                let active_quests: Vec<u32> = map_entry
                    .map()
                    .get_typed_player(player_guid)
                    .map(|player| {
                        player
                            .gameplay_state()
                            .quests
                            .objective_counts_by_quest_like_cpp()
                            .iter()
                            .filter_map(|(qid, _)| {
                                player
                                    .gameplay_state()
                                    .quests
                                    .status_like_cpp(*qid)
                                    .filter(|s| s.status == QUEST_STATUS_INCOMPLETE_LIKE_CPP)
                                    .map(|_| *qid)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for quest_id in active_quests {
                    summary.state_mutations += 1;
                    push_packet_to_player(
                        player_guid,
                        QuestUpdateAddCreditSimple {
                            quest_id,
                            object_id: creature_entry as i32,
                            objective_type: QUEST_OBJECTIVE_MONSTER_LIKE_CPP,
                        }
                        .to_bytes(),
                        recipients,
                        deliveries,
                    );
                }
            }
            None
        }
        SmartActionOutput::SendTargetToTarget { id, target } => {
            let Some(cloned) = state
                .get(map_id, instance_id, guid)
                .and_then(|rt| rt.stored_targets_opt(id))
                .map(ToOwned::to_owned)
            else {
                return None;
            };
            let targets =
                crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
                    guid, map_id, instance_id, &target, recipients,
                );
            for target_guid in targets {
                if !target_guid.is_creature() {
                    continue;
                }
                if let Some(rt) = state.get_mut(map_id, instance_id, target_guid) {
                    rt.set_stored_targets(id, cloned.clone());
                    summary.state_mutations += 1;
                } else if let Some((entry, spawn_id)) = map_guard
                    .find_map(u32::from(map_id), instance_id)
                    .and_then(|m| m.map().get_typed_creature(target_guid))
                    .map(|c| (c.entry(), c.spawn_id()))
                    && let Some((rt, _)) = state.ensure_runtime(
                        (map_id, instance_id, target_guid),
                        entry,
                        spawn_id,
                        store,
                    )
                {
                    rt.set_stored_targets(id, cloned.clone());
                    summary.state_mutations += 1;
                }
            }
            None
        }
        other => crate::smart_script_go_and_world_actions::execute_go_and_player_smart_action_like_cpp(
            map_guard,
            map_id,
            instance_id,
            guid,
            other,
            recipients,
            catalogs.listen_range_yell,
            deliveries,
            summary,
        ),
    }
}

/// Outcome of executing one `SmartScriptPendingCastLikeCpp` entry on the canonical map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartScriptExecutedCastLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub spell_id: u32,
    pub damage_applied: u32,
    pub heal_applied: u32,
}

/// Execute queued `SmartScriptPendingCastLikeCpp` spells against canonical map
/// creatures/players using `SpellStore` base effects (`SPELL_EFFECT_SCHOOL_DAMAGE`
/// / `SPELL_EFFECT_HEAL`).
pub fn execute_smart_pending_casts_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
) -> Vec<SmartScriptExecutedCastLikeCpp> {
    let mut executed = Vec::new();
    for cast in pending_casts {
        if cast.spell_id == 0 {
            continue;
        }
        let Some(map_entry) = map_guard.find_map_mut(u32::from(cast.map_id), cast.instance_id)
        else {
            continue;
        };
        let Some((caster_alive, current_victim)) = map_entry
            .map()
            .get_typed_creature(cast.caster_guid)
            .map(|c| (c.is_alive(), c.unit().attacking()))
        else {
            continue;
        };
        if !caster_alive {
            continue;
        }
        let target_guid = if cast.self_cast {
            cast.caster_guid
        } else if cast.invoker_cast {
            cast.invoker_guid.or(current_victim).unwrap_or(cast.caster_guid)
        } else {
            current_victim.or(cast.invoker_guid).unwrap_or(cast.caster_guid)
        };

        let (mut damage_amt, mut heal_amt) = (0u32, 0u32);
        if let Some(info) = spell_store.and_then(|s| s.get(cast.spell_id as i32)) {
            for eff in info.effects() {
                match eff.effect {
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                        if let Ok(dmg) = u32::try_from(eff.effect_base_points) {
                            damage_amt = damage_amt.saturating_add(dmg);
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_HEAL
                    | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                        if let Ok(heal) = u32::try_from(eff.effect_base_points) {
                            heal_amt = heal_amt.saturating_add(heal);
                        }
                    }
                    _ => {}
                }
            }
        }

        let mut damage_applied = 0u32;
        let mut heal_applied = 0u32;
        if target_guid.is_creature() {
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(target_guid, |target| {
                    if !target.is_alive() {
                        return;
                    }
                    if damage_amt > 0 {
                        let cur = target.current_health();
                        let next = cur.saturating_sub(u64::from(damage_amt));
                        damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                        target.unit_mut().set_health(next);
                        if next == 0 {
                            target.combat_stop();
                        }
                    }
                    if heal_amt > 0 && target.is_alive() {
                        let cur = target.current_health();
                        let max_hp = target.max_health();
                        let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                        heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                        target.unit_mut().set_health(next);
                    }
                });
        } else if target_guid.is_player()
            && let Some(player) = map_entry.map_mut().get_typed_player_mut(target_guid)
            && player.unit().is_alive()
        {
            if damage_amt > 0 {
                let cur = player.unit().data().health;
                let next = cur.saturating_sub(u64::from(damage_amt));
                damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
            }
            if heal_amt > 0 && player.unit().is_alive() {
                let cur = player.unit().data().health;
                let max_hp = player.unit().data().max_health;
                let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
            }
        }

        executed.push(SmartScriptExecutedCastLikeCpp {
            map_id: cast.map_id,
            instance_id: cast.instance_id,
            caster_guid: cast.caster_guid,
            target_guid,
            spell_id: cast.spell_id,
            damage_applied,
            heal_applied,
        });
    }
    executed
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_ai::SmartTargetType;
    use wow_data::{SpellEffectInfo, SpellInfo};
    use wow_entities::{Player, PlayerQuestStatusRecord};

    fn make_creature(guid: ObjectGuid, entry: u32, pos: Position) -> Creature {
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(guid);
        c.unit_mut().world_mut().object_mut().set_entry(entry);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().relocate(pos);
        c.unit_mut().set_max_health(1000);
        c.unit_mut().set_health(1000);
        c.set_faction(14);
        c
    }

    #[test]
    fn summon_creature_kill_unit_and_pending_cast_execute_on_canonical_map() {
        let mut mgr = MapManager::new(300_000, 10);
        let map = mgr.create_world_map(0, 0);
        let summoner_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1001, 1);
        let victim_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1002, 2);
        let player_guid = ObjectGuid::create_player(0, 77);

        let summoner = make_creature(summoner_guid, 1001, Position::new(10.0, 20.0, 0.0, 0.0));
        let victim = make_creature(victim_guid, 1002, Position::new(15.0, 20.0, 0.0, 0.0));
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(summoner).unwrap())
            .unwrap();
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(victim).unwrap())
            .unwrap();

        let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
        let catalogs = CreatureTextCatalogsLikeCpp::default();
        let mut deliveries = Vec::new();
        let mut summary = SmartScriptTickSummaryLikeCpp::default();

        // 1. SummonCreature spawns a new creature at target position and attacks invoker.
        let summon_action = SmartActionOutput::SummonCreature {
            entry: 2005,
            summon_type: 1,
            duration_ms: 15_000,
            attack_invoker: true,
            flags: 0,
            target: SmartTargetSpec {
                target_type: SmartTargetType::Position,
                params: [0; 4],
                position: Position::new(12.0, 22.0, 0.0, 1.0),
                invoker: Some(player_guid),
                stored: Vec::new(),
            },
        };
        assert!(
            execute_world_smart_action_like_cpp(
                &mut mgr,
                &mut state,
                0,
                0,
                summoner_guid,
                summon_action,
                &catalogs,
                &[],
                None,
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert_eq!(summary.state_mutations, 1);

        // 2. Non-self KillUnit kills the targeted creature on the map.
        let kill_action = SmartActionOutput::KillUnit {
            target: SmartTargetSpec {
                target_type: SmartTargetType::Stored,
                params: [0; 4],
                position: Position::default(),
                invoker: None,
                stored: vec![victim_guid],
            },
        };
        assert!(
            execute_world_smart_action_like_cpp(
                &mut mgr,
                &mut state,
                0,
                0,
                summoner_guid,
                kill_action,
                &catalogs,
                &[],
                None,
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        assert!(!mgr.find_map(0, 0).unwrap().map().get_typed_creature(victim_guid).unwrap().is_alive());

        // 3. Pending cast applies direct heal onto self when injured.
        let _ = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(summoner_guid, |c| {
                c.unit_mut().set_health(400);
            });
        let mut spell_store = SpellStore::new();
        let heal_spell = SpellInfo {
            spell_id: 2061,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: spell_effect_types::SPELL_EFFECT_HEAL,
            effect_base_points: 250,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_HEAL,
                effect_base_points: 250,
                ..Default::default()
            }],
        };
        spell_store.insert(2061, heal_spell);
        let casts = execute_smart_pending_casts_like_cpp(
            &mut mgr,
            &[SmartScriptPendingCastLikeCpp {
                map_id: 0,
                instance_id: 0,
                caster_guid: summoner_guid,
                spell_id: 2061,
                cast_flags: 0,
                self_cast: true,
                invoker_cast: false,
                invoker_guid: None,
            }],
            Some(&spell_store),
        );
        assert_eq!(casts.len(), 1);
        assert_eq!(casts[0].heal_applied, 250);
        assert_eq!(
            mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(summoner_guid)
                .unwrap()
                .current_health(),
            650
        );
    }

    #[test]
    fn quest_event_happens_and_fail_quest_mutate_canonical_player() {
        let mut mgr = MapManager::new(300_000, 10);
        let _ = mgr.create_world_map(0, 0);
        let player_guid = ObjectGuid::create_player(0, 88);
        let npc_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1001, 5);

        let mut player = Player::new(None, false);
        player.unit_mut().world_mut().object_mut().create(player_guid);
        player.gameplay_state_mut().quests.insert_status_like_cpp(
            501,
            PlayerQuestStatusRecord {
                quest_id: 501,
                status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: Vec::new(),
                slot: 0,
            },
        );
        player.gameplay_state_mut().quests.insert_status_like_cpp(
            502,
            PlayerQuestStatusRecord {
                quest_id: 502,
                status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: vec![0],
                slot: 1,
            },
        );
        let handle = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(
            handle,
            wow_map::MapKey {
                map_id: 0,
                instance_id: 0,
            },
            Position::new(10.0, 20.0, 0.0, 0.0),
        )
        .unwrap();

        let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
        let catalogs = CreatureTextCatalogsLikeCpp::default();
        let mut deliveries = Vec::new();
        let mut summary = SmartScriptTickSummaryLikeCpp::default();
        let target = SmartTargetSpec {
            target_type: SmartTargetType::ActionInvoker,
            params: [0; 4],
            position: Position::default(),
            invoker: Some(player_guid),
            stored: Vec::new(),
        };

        // Complete quest 501 via CallAreaExploredOrEventHappens.
        assert!(
            execute_world_smart_action_like_cpp(
                &mut mgr,
                &mut state,
                0,
                0,
                npc_guid,
                SmartActionOutput::CallAreaExploredOrEventHappens {
                    quest_id: 501,
                    group: false,
                    target: target.clone(),
                },
                &catalogs,
                &[],
                None,
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );
        // Fail quest 502 via FailQuest.
        assert!(
            execute_world_smart_action_like_cpp(
                &mut mgr,
                &mut state,
                0,
                0,
                npc_guid,
                SmartActionOutput::FailQuest {
                    quest_id: 502,
                    target,
                },
                &catalogs,
                &[],
                None,
                &mut deliveries,
                &mut summary,
            )
            .is_none()
        );

        let p = mgr.find_map(0, 0).unwrap().map().get_typed_player(player_guid).unwrap();
        let q501 = p.gameplay_state().quests.status_like_cpp(501).unwrap();
        assert_eq!(q501.status, QUEST_STATUS_COMPLETE_LIKE_CPP);
        assert!(q501.explored);
        let q502 = p.gameplay_state().quests.status_like_cpp(502).unwrap();
        assert_eq!(q502.status, QUEST_STATUS_FAILED_LIKE_CPP);
    }
}
