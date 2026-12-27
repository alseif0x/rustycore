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

use wow_ai::{SmartActionOutput, SmartEventType, SmartTargetSpec};
use wow_core::{ObjectGuid, Position};
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::quest::{
    QuestGiverQuestFailed, QuestUpdateAddCreditSimple, QuestUpdateComplete,
};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptSpawnGroupActionLikeCpp,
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
    if let Some(r) = recipients
        .iter()
        .find(|r| r.guid == player_guid && r.is_in_world)
    {
        deliveries.push(CreatureTextDeliveryLikeCpp {
            registration: r.registration,
            recipient_guid: r.guid,
            packet_bytes,
            realm: false,
        });
    }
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
            summon_type,
            duration_ms,
            attack_invoker,
            target,
            ..
        } => {
            let resolved_type = wow_entities::temp_summon_type_from_u32_like_cpp(summon_type)
                .unwrap_or(wow_constants::object::TempSummonType::ManualDespawn);
            let Some(summon_guid) =
                crate::smart_script_summon::summon_temporary_creature_with_type_like_cpp(
                    map_guard,
                    map_id,
                    instance_id,
                    guid,
                    entry,
                    is_nonzero_position(target.position).then_some(target.position),
                    resolved_type,
                    duration_ms,
                    attack_invoker,
                    target.invoker,
                    catalogs.summon_templates.as_ref(),
                )
            else {
                return None;
            };
            summary.state_mutations += 1;
            summary.mark_visibility_dirty_like_cpp(map_id, instance_id);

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
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(guid, |creature| {
                    if let Some((rt, _)) = state.ensure_runtime(
                        (map_id, instance_id, guid),
                        summoner_entry,
                        summoner_spawn,
                        store,
                    ) {
                        let ctx =
                            build_event_context(creature, Some(summon_guid), entry, 0, diff_id);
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
            // C++ `TempSummon::InitSummon` (`TemporarySummon.cpp:251-265`):
            // fire `JustSummoned` (`54`) on the newly summoned creature after summoner `SummonedUnit`.
            crate::smart_script_combat::dispatch_just_summoned_smart_ai_like_cpp(
                map_guard,
                state,
                map_id,
                instance_id,
                summon_guid,
                Some(guid),
                catalogs,
                recipients,
                creature_names,
                deliveries,
                summary,
            );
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
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(guid, |creature| {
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
                                let _ = player.set_quest_slot_state_like_cpp(
                                    slot,
                                    QUEST_STATE_COMPLETE_LIKE_CPP,
                                );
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
                            let _ = player
                                .set_quest_slot_state_like_cpp(slot, QUEST_STATE_FAIL_LIKE_CPP);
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
            let targets = crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
                guid,
                map_id,
                instance_id,
                &target,
                recipients,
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
        SmartActionOutput::MoveOffset {
            point_id,
            offset,
            while_charmed,
            target,
        } => {
            let targets = crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
                guid,
                map_id,
                instance_id,
                &target,
                recipients,
            );
            let moves: Vec<(ObjectGuid, Position)> = map_guard
                .find_map(u32::from(map_id), instance_id)
                .map(|map_entry| {
                    targets
                        .into_iter()
                        .filter(|g| g.is_creature())
                        .filter_map(|target_guid| {
                            let c = map_entry.map().get_typed_creature(target_guid)?;
                            if !while_charmed && c.unit().subsystems().control.is_charmed() {
                                return None;
                            }
                            let pos = c.position();
                            let o = f64::from(pos.orientation);
                            let tx = f64::from(offset[0]);
                            let ty = f64::from(offset[1]);
                            // C++ SmartScript.cpp:1199-1201: target_x is lateral, target_y is forward.
                            let x = (f64::from(pos.x)
                                + (o - std::f64::consts::FRAC_PI_2).cos() * tx
                                + o.cos() * ty) as f32;
                            let y = (f64::from(pos.y)
                                + (o - std::f64::consts::FRAC_PI_2).sin() * tx
                                + o.sin() * ty) as f32;
                            Some((
                                target_guid,
                                Position::new(x, y, pos.z + offset[2], pos.orientation),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
            for (target_guid, dest) in moves {
                let _ = crate::smart_script_actions::relocate_creature_and_fire_movement_inform_like_cpp(
                    map_guard,
                    state,
                    map_id,
                    instance_id,
                    target_guid,
                    dest,
                    point_id,
                    catalogs,
                    recipients,
                    creature_names,
                    deliveries,
                    summary,
                );
            }
            None
        }
        SmartActionOutput::SetRangedMovement {
            distance,
            angle_deg,
            target,
        } => {
            if state.get(map_id, instance_id, guid).is_none() {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let range = wow_movement::ChaseRange::new(distance as f32);
            let angle =
                wow_movement::ChaseAngle::new((angle_deg as f32) / 180.0 * std::f32::consts::PI);
            for target_guid in
                crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
                    guid,
                    map_id,
                    instance_id,
                    &target,
                    recipients,
                )
            {
                if !target_guid.is_creature()
                    || !state
                        .get(map_id, instance_id, target_guid)
                        .is_some_and(|rt| rt.allow_combat_movement())
                {
                    continue;
                }
                if map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(target_guid, |creature| {
                        let Some(victim) = creature.unit().attacking() else {
                            return false;
                        };
                        let mut chase = wow_movement::ChaseMovementGenerator::new(
                            victim,
                            Some(range),
                            Some(angle),
                        );
                        chase.initialize_like_cpp();
                        let rt = creature.runtime_like_cpp_mut();
                        rt.active_chase_generator = Some(chase);
                        rt.active_chase_path_poly_refs.clear();
                        rt.runtime_motion_master.remove_kind(
                            wow_movement::MovementGeneratorType::Chase,
                            wow_movement::MovementSlot::Active,
                        );
                        rt.runtime_motion_master.add(
                            Box::new(wow_movement::ChaseMovementGenerator::new(
                                victim,
                                Some(range),
                                Some(angle),
                            )),
                            wow_movement::MovementSlot::Active,
                        );
                        rt.runtime_chase_target = Some(victim);
                        creature
                            .unit_mut()
                            .subsystems_mut()
                            .motion
                            .move_chase_like_cpp(victim);
                        true
                    })
                    .unwrap_or(false)
                {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::Equip {
            entry,
            mask,
            slots,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_equip_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                entry,
                mask,
                slots,
                &target,
                catalogs.equipment_store.as_deref(),
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::LoadEquipment { id, force, target } => {
            crate::smart_script_world_effects::apply_smart_load_equipment_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                id,
                force,
                &target,
                catalogs.equipment_store.as_deref(),
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::SetIngamePhaseId {
            phase_id,
            apply,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_phase_id_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                phase_id,
                apply,
                &target,
                catalogs.phase_store.as_deref(),
                recipients,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::SetIngamePhaseGroup {
            phase_group_id,
            apply,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_phase_group_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                phase_group_id,
                apply,
                &target,
                catalogs.phase_store.as_deref(),
                catalogs.phase_group_store.as_deref(),
                recipients,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::StartClosestWaypoint { path_ids, target } => {
            crate::smart_script_world_effects::apply_smart_start_closest_waypoint_like_cpp(
                map_guard,
                state,
                map_id,
                instance_id,
                guid,
                path_ids,
                &target,
                catalogs.waypoint_paths.as_deref(),
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::UpdateTemplate {
            entry,
            update_level,
            target,
        } => {
            crate::smart_script_summon::apply_smart_update_template_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                entry,
                update_level,
                &target,
                catalogs.summon_templates.as_ref(),
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::SpawnSpawnGroup {
            group_id,
            spawn_flags,
        } => {
            if group_id != 0 {
                summary
                    .pending_spawn_group_actions
                    .push(SmartScriptSpawnGroupActionLikeCpp {
                        map_id,
                        instance_id,
                        group_id,
                        spawn: true,
                        spawn_flags,
                    });
            }
            None
        }
        SmartActionOutput::DespawnSpawnGroup {
            group_id,
            spawn_flags,
        } => {
            if group_id != 0 {
                summary
                    .pending_spawn_group_actions
                    .push(SmartScriptSpawnGroupActionLikeCpp {
                        map_id,
                        instance_id,
                        group_id,
                        spawn: false,
                        spawn_flags,
                    });
            }
            None
        }
        SmartActionOutput::Follow {
            dist,
            angle,
            entry,
            credit,
            credit_type,
            target,
        } => {
            crate::smart_script_follow_and_scenes::apply_smart_follow_like_cpp(
                map_guard,
                state,
                map_id,
                instance_id,
                guid,
                dist,
                angle,
                entry,
                credit,
                credit_type,
                &target,
                recipients,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::SummonCreatureGroup {
            group,
            attack_invoker,
            invoker,
        } => {
            crate::smart_script_follow_and_scenes::apply_smart_summon_creature_group_like_cpp(
                map_guard,
                state,
                map_id,
                instance_id,
                guid,
                group,
                attack_invoker,
                invoker,
                catalogs,
                recipients,
                creature_names,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::ScenePlay { scene_id, target } => {
            crate::smart_script_follow_and_scenes::apply_smart_scene_play_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                scene_id,
                &target,
                catalogs,
                recipients,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::SceneCancel { scene_id, target } => {
            crate::smart_script_follow_and_scenes::apply_smart_scene_cancel_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                scene_id,
                &target,
                recipients,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::CreateConversation {
            conversation_id,
            target,
        } => {
            crate::smart_script_conversations_and_clones::apply_smart_create_conversation_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                conversation_id,
                &target,
                catalogs,
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::BecomePersonalCloneForPlayer {
            summon_type,
            duration_ms,
            entry_or_guid,
            event_id,
            target,
            position,
            invoker,
        } => {
            crate::smart_script_conversations_and_clones::apply_smart_become_personal_clone_for_player_like_cpp(
                map_guard,
                state,
                map_id,
                instance_id,
                guid,
                summon_type,
                duration_ms,
                entry_or_guid,
                event_id,
                &target,
                position,
                invoker,
                catalogs,
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::Cast {
            spell_id,
            cast_flags,
            self_cast,
            invoker_cast,
            target,
            ..
        } => {
            crate::smart_script_cast_dispatch::apply_deferred_smart_cast_action_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                spell_id,
                cast_flags,
                self_cast,
                invoker_cast,
                &target,
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::CrossCast {
            spell_id,
            cast_flags,
            caster_target,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_cross_cast_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                spell_id,
                cast_flags,
                &caster_target,
                &target,
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::TriggerGameEvent {
            event_id,
            use_sai_target_as_source,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_trigger_game_event_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                event_id,
                use_sai_target_as_source,
                &target,
                recipients,
                summary,
            );
            None
        }
        other => {
            crate::smart_script_go_and_world_actions::execute_go_and_player_smart_action_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                other,
                recipients,
                catalogs.listen_range_yell,
                deliveries,
                summary,
            )
        }
    }
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_world_actions.rs"]
mod tests;
