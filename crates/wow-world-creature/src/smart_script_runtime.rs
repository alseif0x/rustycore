// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical per-creature SmartAI runtime driver (Part-2 Wave P2.2b / #48).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `AI/SmartScripts/SmartAI.cpp` (`SmartAI::InitializeAI`, `SmartAI::Reset`,
//!   `SmartAI::JustEngagedWith`, `SmartAI::EnterEvadeMode`, `SmartAI::JustDied`,
//!   `SmartAI::DamageTaken`, `SmartAI::KilledUnit`, `SmartAI::UpdateAI`)
//! - `AI/SmartScripts/SmartScript.cpp` (`SmartScript::OnInitialize`,
//!   `SmartScript::OnReset`, `SmartScript::OnUpdate`, `SmartScript::ProcessAction`)

use std::collections::{HashMap, HashSet};

use wow_ai::{
    FlagMutationOp, SmartActionOutput, SmartEventContext, SmartEventType, SmartReactState,
    SmartScriptRuntime, SmartScriptStore,
};
use wow_core::ObjectGuid;
use wow_entities::{Creature, ReactState};
use wow_packet::ServerPacket;
use wow_packet::packets::chat::EmoteMessage;
use wow_packet::packets::misc::PlaySound;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistry};

use crate::AdmittedCreatureCombatPhasesOutcomeLikeCpp;
use crate::creature_text_runtime::{
    CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp, CreatureTextSpeakerLikeCpp,
    creature_ai_talk_like_cpp, deliver_creature_text_packets_like_cpp,
};

/// Canonical per-creature `SmartScriptRuntime` instances keyed by `(map_id, instance_id, guid)`.
#[derive(Debug, Default)]
pub struct CreatureSmartScriptRuntimeStateLikeCpp {
    runtimes: HashMap<(u16, u32, ObjectGuid), SmartScriptRuntime>,
}

impl CreatureSmartScriptRuntimeStateLikeCpp {
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.runtimes.len()
    }

    #[must_use]
    pub fn get(
        &self,
        map_id: u16,
        instance_id: u32,
        guid: ObjectGuid,
    ) -> Option<&SmartScriptRuntime> {
        self.runtimes.get(&(map_id, instance_id, guid))
    }

    pub fn get_mut(
        &mut self,
        map_id: u16,
        instance_id: u32,
        guid: ObjectGuid,
    ) -> Option<&mut SmartScriptRuntime> {
        self.runtimes.get_mut(&(map_id, instance_id, guid))
    }

    pub fn remove(&mut self, map_id: u16, instance_id: u32, guid: ObjectGuid) {
        self.runtimes.remove(&(map_id, instance_id, guid));
    }

    fn seed_for(guid: ObjectGuid, entry: u32, spawn_id: u64) -> u64 {
        (guid.counter() as u64)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (u64::from(entry) << 17)
            ^ spawn_id
    }

    /// Ensure a creature has an initialized `SmartScriptRuntime` if the store
    /// defines scripts for its `-spawn_id` or `entry`. Returns `(runtime, newly_created)`.
    pub(crate) fn ensure_runtime(
        &mut self,
        key: (u16, u32, ObjectGuid),
        entry: u32,
        spawn_id: u64,
        store: &SmartScriptStore,
    ) -> Option<(&mut SmartScriptRuntime, bool)> {
        if self.runtimes.contains_key(&key) {
            return self.runtimes.get_mut(&key).map(|rt| (rt, false));
        }
        let rows = store.get_script_for_creature(entry, spawn_id);
        if rows.is_empty() {
            return None;
        }
        let seed = Self::seed_for(key.2, entry, spawn_id);
        self.runtimes
            .insert(key, SmartScriptRuntime::new(rows, seed));
        self.runtimes.get_mut(&key).map(|rt| (rt, true))
    }
}

/// Deferred spell cast emitted by a creature's SmartAI script during a tick.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartScriptPendingCastLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub caster_guid: ObjectGuid,
    pub spell_id: u32,
    pub cast_flags: u32,
    pub self_cast: bool,
    pub invoker_cast: bool,
    pub invoker_guid: Option<ObjectGuid>,
}

/// Summary of SmartAI events and actions executed for one admitted creature tick.
#[derive(Debug, Clone, Default)]
pub struct SmartScriptTickSummaryLikeCpp {
    pub creatures_ticked: usize,
    pub events_processed: usize,
    pub actions_executed: usize,
    pub packets_delivered: usize,
    pub state_mutations: usize,
    pub pending_casts: Vec<SmartScriptPendingCastLikeCpp>,
    pub instance_data_events:
        Vec<crate::smart_script_go_and_world_actions::SmartScriptInstanceDataEventLikeCpp>,
    pub pending_teleports:
        Vec<crate::smart_script_go_and_world_actions::SmartScriptPendingTeleportLikeCpp>,
    pub pending_player_actions:
        Vec<crate::smart_script_go_and_world_actions::SmartScriptPendingPlayerActionLikeCpp>,
    pub deferred_actions: Vec<(u16, u32, ObjectGuid, SmartActionOutput)>,
}

fn to_entity_react_state(state: SmartReactState) -> ReactState {
    match state {
        SmartReactState::Passive => ReactState::Passive,
        SmartReactState::Defensive => ReactState::Defensive,
        SmartReactState::Aggressive => ReactState::Aggressive,
        SmartReactState::Assist => ReactState::Defensive,
    }
}

fn apply_flag_mutation(current: u32, op: FlagMutationOp, mask: u32) -> u32 {
    match op {
        FlagMutationOp::Set => mask,
        FlagMutationOp::Add => current | mask,
        FlagMutationOp::Remove => current & !mask,
    }
}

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
        active_auras: Vec::new(),
    }
}

fn build_speaker(
    creature: &Creature,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    creature_names: Option<&HashMap<u32, String>>,
) -> CreatureTextSpeakerLikeCpp {
    let entry = creature.entry();
    let name = creature_names
        .and_then(|names| names.get(&entry))
        .cloned()
        .unwrap_or_else(|| format!("Creature {entry}"));
    CreatureTextSpeakerLikeCpp {
        guid,
        entry,
        name,
        gender: creature.unit().data().sex,
        map_id,
        instance_id,
        zone_id: 0,
        area_id: 0,
        position: creature.position(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_action_to_creature(
    creature: &mut Creature,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    action: SmartActionOutput,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    summary.actions_executed += 1;
    match action {
        SmartActionOutput::Talk {
            group_id,
            use_talk_target,
            target,
            ..
        } => {
            if !catalogs.texts.is_empty() && !recipients.is_empty() {
                let speaker = build_speaker(creature, map_id, instance_id, guid, creature_names);
                let whisper_target = if use_talk_target {
                    target.invoker.or_else(|| target.stored.first().copied())
                } else {
                    target.invoker
                };
                let outcome = creature_ai_talk_like_cpp(
                    creature,
                    &speaker,
                    group_id.min(u32::from(u8::MAX)) as u8,
                    whisper_target,
                    catalogs,
                    recipients,
                );
                deliveries.extend(outcome.deliveries);
            }
        }
        SmartActionOutput::SetFaction { faction_id, .. } => {
            if faction_id != 0 {
                creature.set_faction(faction_id);
                summary.state_mutations += 1;
            }
        }
        SmartActionOutput::SetReactState { state } => {
            creature.set_react_state(to_entity_react_state(state));
            summary.state_mutations += 1;
        }
        SmartActionOutput::SetEmoteState { emote_id, .. } => {
            creature.unit_mut().set_emote_state_like_cpp(emote_id);
            summary.state_mutations += 1;
        }
        SmartActionOutput::PlayEmote { emote_id, .. } => {
            if emote_id != 0 && !recipients.is_empty() {
                let bytes = EmoteMessage {
                    guid,
                    emote_id: emote_id as i32,
                    spell_visual_kit_ids: Vec::new(),
                    sequence_variation: 0,
                }
                .to_bytes();
                let pos = creature.position();
                let dist_sq = catalogs.listen_range_yell.max(60.0).powi(2);
                for recipient in recipients {
                    if recipient.is_in_world
                        && recipient.map_id == map_id
                        && recipient.instance_id == instance_id
                        && recipient.position.distance_sq(&pos) <= dist_sq
                    {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            registration: recipient.registration,
                            recipient_guid: recipient.guid,
                            packet_bytes: bytes.clone(),
                        });
                    }
                }
            }
        }
        SmartActionOutput::PlaySound {
            sound_id,
            only_self,
            target,
        } => {
            if sound_id != 0 && !recipients.is_empty() {
                let bytes = PlaySound {
                    sound_kit_id: sound_id as i32,
                    source_object_guid: guid,
                    broadcast_text_id: 0,
                }
                .to_bytes();
                let pos = creature.position();
                let dist_sq = catalogs.listen_range_yell.max(60.0).powi(2);
                for recipient in recipients {
                    let targeted = if only_self {
                        target.invoker == Some(recipient.guid)
                    } else {
                        recipient.map_id == map_id
                            && recipient.instance_id == instance_id
                            && recipient.position.distance_sq(&pos) <= dist_sq
                    };
                    if recipient.is_in_world && targeted {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            registration: recipient.registration,
                            recipient_guid: recipient.guid,
                            packet_bytes: bytes.clone(),
                        });
                    }
                }
            }
        }
        SmartActionOutput::SetNpcFlags { op, flags, .. } => {
            let updated = apply_flag_mutation(creature.npc_flags(), op, flags);
            creature.set_npc_flags_runtime_like_cpp(updated);
            summary.state_mutations += 1;
        }
        SmartActionOutput::SetHealthPct { percent, .. } => {
            let max_hp = creature.max_health();
            let clamped = u64::from(percent.min(100));
            let new_hp = (max_hp.saturating_mul(clamped) / 100).max(u64::from(percent > 0));
            creature.unit_mut().set_health(new_hp);
            summary.state_mutations += 1;
        }
        SmartActionOutput::Die { .. } => {
            creature.unit_mut().set_health(0);
            creature.combat_stop();
            summary.state_mutations += 1;
        }
        SmartActionOutput::Evade { .. }
        | SmartActionOutput::CombatStop
        | SmartActionOutput::AttackStop => {
            creature.combat_stop();
            summary.state_mutations += 1;
        }
        SmartActionOutput::Cast {
            spell_id,
            cast_flags,
            self_cast,
            invoker_cast,
            target,
            ..
        } => {
            summary.pending_casts.push(SmartScriptPendingCastLikeCpp {
                map_id,
                instance_id,
                caster_guid: guid,
                spell_id,
                cast_flags,
                self_cast,
                invoker_cast,
                invoker_guid: target.invoker,
            });
        }
        other => {
            if let Some(remaining) =
                crate::smart_script_actions::apply_extended_creature_smart_action_like_cpp(
                    creature, map_id, instance_id, guid, other, catalogs, recipients, deliveries,
                    summary,
                )
            {
                summary
                    .deferred_actions
                    .push((map_id, instance_id, guid, remaining));
            }
        }
    }
}

/// Drive SmartAI lifecycle events (`Respawn`/`AiInit`, `Aggro`, `Damaged`, `Evade`,
/// `Kill`, `Death`) and per-tick `OnUpdate` timers for all admitted creatures with
/// entries in `catalogs.smart_scripts`, then deliver serialized packets outside
/// every map lock.
pub fn run_admitted_creature_smart_scripts_like_cpp(
    phases: &AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    creature_names: Option<&HashMap<u32, String>>,
) -> SmartScriptTickSummaryLikeCpp {
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    if catalogs.smart_scripts.is_empty() {
        return summary;
    }

    let recipients = registry.creature_text_recipients(group_for_player);
    let mut deliveries = Vec::new();

    {
        let Ok(mut map_guard) = manager.lock() else {
            return summary;
        };
        let Ok(mut state) = catalogs.smart_runtime_state.lock() else {
            return summary;
        };

        let store = catalogs.smart_scripts.as_ref();

        // 1. Spawns / Respawns (`SMART_EVENT_AI_INIT` + `SMART_EVENT_JUST_CREATED` + `SMART_EVENT_RESPAWN`).
        for &(map_id, instance_id, guid) in &phases.lifecycle.spawned_guids_like_cpp {
            state.remove(map_id, instance_id, guid);
            let Some(map) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };
            let diff_id = map.difficulty() as u32;
            let _ = map.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                let entry = creature.entry();
                let spawn_id = creature.spawn_id();
                if let Some((rt, _)) = state.ensure_runtime((map_id, instance_id, guid), entry, spawn_id, store) {
                    let ctx = build_event_context(creature, None, 0, 0, diff_id);
                    let mut actions = rt.on_initialize(Some(store), &ctx);
                    actions.extend(rt.process_events_for(SmartEventType::Respawn, &ctx, Some(store)));
                    summary.events_processed += 1;
                    for action in actions {
                        apply_smart_action_to_creature(
                            creature, map_id, instance_id, guid, action, catalogs, &recipients,
                            creature_names, &mut deliveries, &mut summary,
                        );
                    }
                }
            });
        }

        // 2. Aggro starts (`SMART_EVENT_AGGRO`).
        for cmd in &phases.aggro_committed_starts {
            let Some(map) = map_guard.find_map_mut(u32::from(cmd.map_id), cmd.instance_id) else {
                continue;
            };
            let diff_id = map.difficulty() as u32;
            let _ = map
                .map_mut()
                .with_creature_mut_like_cpp(cmd.attacker_guid, |creature| {
                    let entry = creature.entry();
                    let spawn_id = creature.spawn_id();
                    if let Some((rt, newly_created)) = state.ensure_runtime(
                        (cmd.map_id, cmd.instance_id, cmd.attacker_guid),
                        entry,
                        spawn_id,
                        store,
                    ) {
                        let ctx = build_event_context(creature, Some(cmd.victim_guid), 0, 0, diff_id);
                        let mut actions = if newly_created {
                            rt.on_initialize(Some(store), &ctx)
                        } else {
                            Vec::new()
                        };
                        rt.set_in_combat(true);
                        actions.extend(rt.process_events_for(SmartEventType::Aggro, &ctx, Some(store)));
                        summary.events_processed += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                creature, cmd.map_id, cmd.instance_id, cmd.attacker_guid, action,
                                catalogs, &recipients, creature_names, &mut deliveries, &mut summary,
                            );
                        }
                    }
                });
        }

        // 3. Player melee hits (`SMART_EVENT_DAMAGED`) and kills (`SMART_EVENT_DEATH`).
        let mut dead_keys: HashSet<(u16, u32, ObjectGuid)> = HashSet::new();
        for cmd in &phases.player_melee.commands {
            let Some(map) = map_guard.find_map_mut(u32::from(cmd.map_id), cmd.instance_id) else {
                continue;
            };
            let diff_id = map.difficulty() as u32;
            if let Some(kill) = &cmd.killed_creature {
                let guid = kill.creature_guid;
                dead_keys.insert((cmd.map_id, cmd.instance_id, guid));
                let _ = map.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                    let entry = creature.entry();
                    let spawn_id = creature.spawn_id();
                    if let Some((rt, _)) = state.ensure_runtime((cmd.map_id, cmd.instance_id, guid), entry, spawn_id, store) {
                        let ctx = build_event_context(creature, Some(cmd.attacker_guid), 0, 0, diff_id);
                        let actions = rt.process_events_for(SmartEventType::Death, &ctx, Some(store));
                        summary.events_processed += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                creature, cmd.map_id, cmd.instance_id, guid, action, catalogs,
                                &recipients, creature_names, &mut deliveries, &mut summary,
                            );
                        }
                    }
                });
                state.remove(cmd.map_id, cmd.instance_id, guid);
            } else if let Some(victim_guid) = cmd.victim_guid
                && !cmd.swings.is_empty()
            {
                let total_damage: u32 = cmd
                    .swings
                    .iter()
                    .map(|s| s.damage)
                    .fold(0u32, u32::saturating_add);
                if total_damage > 0 {
                    let _ = map.map_mut().with_creature_mut_like_cpp(victim_guid, |creature| {
                        let entry = creature.entry();
                        let spawn_id = creature.spawn_id();
                        if let Some((rt, newly_created)) = state.ensure_runtime(
                            (cmd.map_id, cmd.instance_id, victim_guid),
                            entry,
                            spawn_id,
                            store,
                        ) {
                            let ctx = build_event_context(
                                creature,
                                Some(cmd.attacker_guid),
                                total_damage,
                                0,
                                diff_id,
                            );
                            let mut actions = if newly_created {
                                rt.on_initialize(Some(store), &ctx)
                            } else {
                                Vec::new()
                            };
                            actions.extend(rt.process_events_for(
                                SmartEventType::Damaged,
                                &ctx,
                                Some(store),
                            ));
                            summary.events_processed += 1;
                            for action in actions {
                                apply_smart_action_to_creature(
                                    creature, cmd.map_id, cmd.instance_id, victim_guid, action,
                                    catalogs, &recipients, creature_names, &mut deliveries, &mut summary,
                                );
                            }
                        }
                    });
                }
            }
        }

        // 4. Non-melee lifecycle deaths (`SMART_EVENT_DEATH`).
        for &(map_id, instance_id, guid) in &phases.lifecycle.died_guids_like_cpp {
            if !dead_keys.insert((map_id, instance_id, guid)) {
                continue;
            }
            let Some(map) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                state.remove(map_id, instance_id, guid);
                continue;
            };
            let diff_id = map.difficulty() as u32;
            let _ = map.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                let entry = creature.entry();
                let spawn_id = creature.spawn_id();
                if let Some((rt, _)) = state.ensure_runtime((map_id, instance_id, guid), entry, spawn_id, store) {
                    let ctx = build_event_context(creature, None, 0, 0, diff_id);
                    let actions = rt.process_events_for(SmartEventType::Death, &ctx, Some(store));
                    summary.events_processed += 1;
                    for action in actions {
                        apply_smart_action_to_creature(
                            creature, map_id, instance_id, guid, action, catalogs, &recipients,
                            creature_names, &mut deliveries, &mut summary,
                        );
                    }
                }
            });
            state.remove(map_id, instance_id, guid);
        }

        // 5. Evade / combat stops (`SMART_EVENT_EVADE` + `OnReset`).
        for cmd in &phases.aggro_committed_stops {
            let key = (cmd.map_id, cmd.instance_id, cmd.attacker_guid);
            if dead_keys.contains(&key) {
                continue;
            }
            let Some(map) = map_guard.find_map_mut(u32::from(cmd.map_id), cmd.instance_id) else {
                continue;
            };
            let diff_id = map.difficulty() as u32;
            let _ = map
                .map_mut()
                .with_creature_mut_like_cpp(cmd.attacker_guid, |creature| {
                    let entry = creature.entry();
                    let spawn_id = creature.spawn_id();
                    if let Some((rt, _)) = state.ensure_runtime(key, entry, spawn_id, store) {
                        let ctx = build_event_context(creature, Some(cmd.victim_guid), 0, 0, diff_id);
                        let mut actions = rt.process_events_for(SmartEventType::Evade, &ctx, Some(store));
                        rt.set_in_combat(false);
                        actions.extend(rt.on_reset(Some(store), &ctx));
                        summary.events_processed += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                creature, cmd.map_id, cmd.instance_id, cmd.attacker_guid, action,
                                catalogs, &recipients, creature_names, &mut deliveries, &mut summary,
                            );
                        }
                    }
                });
        }

        // 6. Per-tick `OnUpdate(diff_ms)` for every admitted alive creature with scripts.
        let diff_ms = phases.admitted_diff_ms;
        if diff_ms > 0 {
            for &(map_id, instance_id, guid) in &phases.admitted_creatures {
                if dead_keys.contains(&(map_id, instance_id, guid)) {
                    continue;
                }
                let Some(map) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                    continue;
                };
                let diff_id = map.difficulty() as u32;
                let _ = map.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                    if !creature.is_alive() {
                        return;
                    }
                    let entry = creature.entry();
                    let spawn_id = creature.spawn_id();
                    if let Some((rt, newly_created)) =
                        state.ensure_runtime((map_id, instance_id, guid), entry, spawn_id, store)
                    {
                        let in_combat = creature.is_in_combat();
                        let invoker = creature.unit().attacking();
                        rt.set_in_combat(in_combat);
                        let ctx = build_event_context(creature, invoker, 0, 0, diff_id);
                        let mut actions = if newly_created {
                            rt.on_initialize(Some(store), &ctx)
                        } else {
                            Vec::new()
                        };
                        actions.extend(rt.on_update(diff_ms, &ctx, Some(store)));
                        summary.creatures_ticked += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                creature, map_id, instance_id, guid, action, catalogs, &recipients,
                                creature_names, &mut deliveries, &mut summary,
                            );
                        }
                    }
                });
            }
        }

        // 7. Map-level deferred SmartAI actions (`MoveToPos`, `CallForHelp`, `DoAction`, `SetData`).
        if !summary.deferred_actions.is_empty() {
            crate::smart_script_actions::execute_map_smart_actions_like_cpp(
                &mut map_guard,
                &mut state,
                &phases.admitted_creatures,
                catalogs,
                &recipients,
                creature_names,
                &mut deliveries,
                &mut summary,
            );
        }
    }

    summary.packets_delivered = deliver_creature_text_packets_like_cpp(&deliveries, registry);
    summary
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use wow_ai::{SmartActionType, SmartScriptHolder, SmartScriptType, SmartTargetType, smart_event_flags};
    use wow_constants::ChatMsg;
    use wow_core::{ObjectGuid, Position};
    use wow_data::{
        CreatureTextEntryLikeCpp, CreatureTextRangeLikeCpp, CreatureTextStoreLikeCpp,
        SoundKitPlayTypeLikeCpp,
    };
    use wow_entities::{Creature, MapObjectRecord, ReactState};
    use wow_map::MapManager;
    use wow_world_core::session::mailbox::{
        CreatureAttackStartLikeCppCommand, CreatureAttackStopLikeCppCommand,
    };

    use super::*;
    use crate::admitted_creature_execution::{
        CreatureExecutionAdmissionLikeCpp, CreatureExecutionOwnerLikeCpp,
    };

    fn make_holder(
        entry_or_guid: i64,
        source_type: SmartScriptType,
        event_id: u32,
        event_type: SmartEventType,
        event_params: [u32; 5],
        action_type: SmartActionType,
        action_params: [u32; 7],
    ) -> SmartScriptHolder {
        SmartScriptHolder {
            entry_or_guid,
            source_type,
            event_id,
            link: 0,
            difficulties: Vec::new(),
            event_type: event_type as u8,
            event_phase_mask: 0,
            event_chance: 100,
            event_flags: 0,
            event_params,
            event_param_string: String::new(),
            action_type: action_type as u8,
            action_params,
            target_type: SmartTargetType::Self_ as u8,
            target_params: [0; 4],
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            target_o: 0.0,
        }
    }

    fn setup_map_and_creature(entry: u32, spawn_id: u64) -> (SharedCanonicalMapManager, ObjectGuid) {
        let mut mgr = MapManager::new(300_000, 10);
        let map = mgr.create_world_map(0, 0);
        let guid = ObjectGuid::create_creature_like_cpp(0, 0, entry, spawn_id as i64);
        let mut creature = Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(guid);
        creature.unit_mut().world_mut().object_mut().set_entry(entry);
        creature.unit_mut().world_mut().set_map(0, 0).unwrap();
        creature
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 20.0, 0.0, 0.0));
        creature.set_spawn_id(spawn_id);
        creature.unit_mut().set_max_health(1000);
        creature.unit_mut().set_health(1000);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
        (Arc::new(Mutex::new(mgr)), guid)
    }

    fn empty_admitted_outcome(diff_ms: u32, creature_guid: ObjectGuid) -> AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        let mut out = AdmittedCreatureCombatPhasesOutcomeLikeCpp::refused_like_cpp(
            CreatureExecutionAdmissionLikeCpp::Admitted,
            CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        );
        out.admitted_diff_ms = diff_ms;
        out.admitted_creatures = vec![(0, 0, creature_guid)];
        out
    }

    #[test]
    fn smart_script_runtime_executes_spawn_aggro_update_evade_and_death_on_canonical_creature() {
        let entry = 9101;
        let spawn_id = 55001;
        let (manager, guid) = setup_map_and_creature(entry, spawn_id);
        let player_guid = ObjectGuid::create_player(0, 77);

        let texts = Arc::new(CreatureTextStoreLikeCpp::from_rows_like_cpp(
            [CreatureTextEntryLikeCpp {
                creature_id: entry,
                group_id: 0,
                id: 0,
                text: "For the Horde!".into(),
                chat_type: ChatMsg::MonsterYell,
                language: 0,
                probability: 100.0,
                emote: 0,
                duration: 0,
                sound: 0,
                sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
                broadcast_text_id: 0,
                text_range: CreatureTextRangeLikeCpp::Normal,
            }],
            std::iter::empty(),
            None,
            None,
        ));

        let mut aggro_phase = make_holder(
            i64::from(entry),
            SmartScriptType::Creature,
            1,
            SmartEventType::Aggro,
            [0; 5],
            SmartActionType::SetEventPhase,
            [1, 0, 0, 0, 0, 0, 0],
        );
        aggro_phase.link = 2;
        let mut aggro_faction = make_holder(
            i64::from(entry),
            SmartScriptType::Creature,
            2,
            SmartEventType::Link,
            [0; 5],
            SmartActionType::SetFaction,
            [14, 0, 0, 0, 0, 0, 0],
        );
        aggro_faction.event_flags = smart_event_flags::DONT_RESET;

        let mut ic_cast = make_holder(
            i64::from(entry),
            SmartScriptType::Creature,
            3,
            SmartEventType::UpdateIc,
            [500, 500, 1000, 1000, 0],
            SmartActionType::Cast,
            [133, 0, 0, 0, 0, 0, 0],
        );
        ic_cast.event_phase_mask = 1; // phase 1 only!

        let spawn_react = make_holder(
            i64::from(entry),
            SmartScriptType::Creature,
            0,
            SmartEventType::AiInit,
            [0; 5],
            SmartActionType::SetReactState,
            [SmartReactState::Defensive as u32, 0, 0, 0, 0, 0, 0],
        );

        let evade_npc_flag = make_holder(
            i64::from(entry),
            SmartScriptType::Creature,
            4,
            SmartEventType::Evade,
            [0; 5],
            SmartActionType::SetNpcFlag,
            [0x1, 0, 0, 0, 0, 0, 0],
        );

        let store = Arc::new(SmartScriptStore::from_rows(vec![
            spawn_react,
            aggro_phase,
            aggro_faction,
            ic_cast,
            evade_npc_flag,
        ]));

        let catalogs = CreatureTextCatalogsLikeCpp::default()
            .with_smart_scripts_like_cpp(store)
            .with_texts_like_cpp(texts);
        let registry = PlayerRegistry::new();

        // 1. Spawn triggers AiInit -> SetReactState(Defensive).
        let mut spawn_outcome = empty_admitted_outcome(0, guid);
        spawn_outcome.lifecycle.spawned_guids_like_cpp.push((0, 0, guid));
        let s1 = run_admitted_creature_smart_scripts_like_cpp(
            &spawn_outcome,
            &catalogs,
            &manager,
            &registry,
            |_| None,
            None,
        );
        assert_eq!(s1.state_mutations, 1);
        {
            let guard = manager.lock().unwrap();
            let c = guard.find_map(0, 0).unwrap().map().get_typed_creature(guid).unwrap();
            assert_eq!(c.react_state(), ReactState::Defensive);
        }

        // 2. Aggro triggers SetEventPhase(1) + linked SetFaction(14), then UpdateIc(500ms) emits Cast(133).
        {
            let mut guard = manager.lock().unwrap();
            let _ = guard.find_map_mut(0, 0).unwrap().map_mut().with_creature_mut_like_cpp(guid, |c| {
                c.unit_mut().set_attacking(Some(player_guid));
            });
        }
        let mut aggro_outcome = empty_admitted_outcome(500, guid);
        aggro_outcome.aggro_committed_starts.push(CreatureAttackStartLikeCppCommand {
            attacker_guid: guid,
            victim_guid: player_guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        });
        let s2 = run_admitted_creature_smart_scripts_like_cpp(
            &aggro_outcome,
            &catalogs,
            &manager,
            &registry,
            |_| None,
            None,
        );
        assert_eq!(s2.pending_casts.len(), 1);
        assert_eq!(s2.pending_casts[0].spell_id, 133);
        assert_eq!(s2.creatures_ticked, 1);
        {
            let guard = manager.lock().unwrap();
            let c = guard.find_map(0, 0).unwrap().map().get_typed_creature(guid).unwrap();
            assert_eq!(c.faction(), 14);
        }

        // 3. Evade sets NPC flag 0x1 and resets phase back to 0.
        {
            let mut guard = manager.lock().unwrap();
            let _ = guard.find_map_mut(0, 0).unwrap().map_mut().with_creature_mut_like_cpp(guid, |c| {
                c.combat_stop();
            });
        }
        let mut evade_outcome = empty_admitted_outcome(100, guid);
        evade_outcome.aggro_committed_stops.push(CreatureAttackStopLikeCppCommand {
            attacker_guid: guid,
            victim_guid: player_guid,
            map_id: 0,
            instance_id: 0,
        });
        let _ = run_admitted_creature_smart_scripts_like_cpp(
            &evade_outcome,
            &catalogs,
            &manager,
            &registry,
            |_| None,
            None,
        );
        {
            let guard = manager.lock().unwrap();
            let c = guard.find_map(0, 0).unwrap().map().get_typed_creature(guid).unwrap();
            assert_eq!(c.npc_flags(), 0x1);
        }
        assert_eq!(
            catalogs.smart_runtime_state.lock().unwrap().get(0, 0, guid).unwrap().phase(),
            0
        );

        // 4. Death cleans up active runtime instance.
        let mut death_outcome = empty_admitted_outcome(0, guid);
        death_outcome.lifecycle.died_guids_like_cpp.push((0, 0, guid));
        let _ = run_admitted_creature_smart_scripts_like_cpp(
            &death_outcome,
            &catalogs,
            &manager,
            &registry,
            |_| None,
            None,
        );
        assert_eq!(catalogs.smart_runtime_state.lock().unwrap().active_count(), 0);
    }

    #[test]
    fn negative_guid_script_overrides_template_entry_in_live_runtime() {
        let entry = 9102;
        let spawn_id = 88002;
        let (manager, guid) = setup_map_and_creature(entry, spawn_id);
        let template_row = make_holder(
            i64::from(entry),
            SmartScriptType::Creature,
            0,
            SmartEventType::AiInit,
            [0; 5],
            SmartActionType::SetFaction,
            [35, 0, 0, 0, 0, 0, 0],
        );
        let per_guid_row = make_holder(
            -(spawn_id as i64),
            SmartScriptType::Creature,
            0,
            SmartEventType::AiInit,
            [0; 5],
            SmartActionType::SetFaction,
            [16, 0, 0, 0, 0, 0, 0],
        );
        let store = Arc::new(SmartScriptStore::from_rows(vec![template_row, per_guid_row]));
        let catalogs = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store);
        let registry = PlayerRegistry::new();

        let mut outcome = empty_admitted_outcome(0, guid);
        outcome.lifecycle.spawned_guids_like_cpp.push((0, 0, guid));
        let _ = run_admitted_creature_smart_scripts_like_cpp(
            &outcome,
            &catalogs,
            &manager,
            &registry,
            |_| None,
            None,
        );
        let guard = manager.lock().unwrap();
        let c = guard.find_map(0, 0).unwrap().map().get_typed_creature(guid).unwrap();
        assert_eq!(c.faction(), 16);
    }
}
