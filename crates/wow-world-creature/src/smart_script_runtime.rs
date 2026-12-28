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
    FlagMutationOp, SmartActionOutput, SmartEventType, SmartReactState, SmartScriptRuntime,
    SmartScriptStore,
};
use wow_core::ObjectGuid;
use wow_entities::{Creature, ReactState};
use wow_packet::ServerPacket;
use wow_packet::packets::chat::EmoteMessage;
use wow_packet::packets::misc::PlaySound;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistry};

use crate::AdmittedCreatureCombatPhasesOutcomeLikeCpp;
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_lifecycle::deliver_creature_text_packets_like_cpp;
use crate::creature_text_runtime::{
    CreatureTextDeliveryLikeCpp, CreatureTextSpeakerLikeCpp, creature_ai_talk_like_cpp,
};

/// Canonical per-creature `SmartScriptRuntime` instances keyed by `(map_id, instance_id, guid)`.
#[derive(Debug, Default)]
pub struct CreatureSmartScriptRuntimeStateLikeCpp {
    runtimes: HashMap<(u16, u32, ObjectGuid), SmartScriptRuntime>,
    follows: HashMap<
        (u16, u32, ObjectGuid),
        crate::smart_script_follow_and_scenes::SmartFollowStateLikeCpp,
    >,
    personal_clones: HashMap<(u16, u32, ObjectGuid), (ObjectGuid, ObjectGuid)>,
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
        self.follows.remove(&(map_id, instance_id, guid));
    }

    pub(crate) fn follow(
        &self,
        map_id: u16,
        instance_id: u32,
        guid: ObjectGuid,
    ) -> Option<&crate::smart_script_follow_and_scenes::SmartFollowStateLikeCpp> {
        self.follows.get(&(map_id, instance_id, guid))
    }

    pub(crate) fn follow_mut(
        &mut self,
        map_id: u16,
        instance_id: u32,
        guid: ObjectGuid,
    ) -> Option<&mut crate::smart_script_follow_and_scenes::SmartFollowStateLikeCpp> {
        self.follows.get_mut(&(map_id, instance_id, guid))
    }

    pub(crate) fn insert_follow(
        &mut self,
        map_id: u16,
        instance_id: u32,
        guid: ObjectGuid,
        follow: crate::smart_script_follow_and_scenes::SmartFollowStateLikeCpp,
    ) {
        self.follows.insert((map_id, instance_id, guid), follow);
    }

    pub(crate) fn remove_follow(
        &mut self,
        map_id: u16,
        instance_id: u32,
        guid: ObjectGuid,
    ) -> Option<crate::smart_script_follow_and_scenes::SmartFollowStateLikeCpp> {
        self.follows.remove(&(map_id, instance_id, guid))
    }

    pub(crate) fn follow_keys(&self) -> Vec<(u16, u32, ObjectGuid)> {
        self.follows.keys().copied().collect()
    }

    pub(crate) fn follows_is_empty(&self) -> bool {
        self.follows.is_empty()
    }

    pub(crate) fn insert_personal_clone(
        &mut self,
        map_id: u16,
        instance_id: u32,
        clone_guid: ObjectGuid,
        original_guid: ObjectGuid,
        owner_guid: ObjectGuid,
    ) {
        self.personal_clones.insert(
            (map_id, instance_id, clone_guid),
            (original_guid, owner_guid),
        );
    }

    pub(crate) fn remove_personal_clone(
        &mut self,
        map_id: u16,
        instance_id: u32,
        clone_guid: ObjectGuid,
    ) {
        self.personal_clones
            .remove(&(map_id, instance_id, clone_guid));
    }

    pub(crate) fn personal_clones_is_empty(&self) -> bool {
        self.personal_clones.is_empty()
    }

    pub(crate) fn personal_clone_entries(
        &self,
    ) -> Vec<((u16, u32, ObjectGuid), (ObjectGuid, ObjectGuid))> {
        self.personal_clones.iter().map(|(&k, &v)| (k, v)).collect()
    }

    pub(crate) fn start_clone_timed_action_list_like_cpp(
        &mut self,
        key: (u16, u32, ObjectGuid),
        entry: u32,
        list_id: i64,
        start_from_event_id: u32,
        timer_update_type: u32,
        invoker: Option<ObjectGuid>,
        store: &SmartScriptStore,
    ) {
        if let Some(rt) = self.runtimes.get_mut(&key) {
            rt.start_timed_action_list_from_like_cpp(
                list_id,
                start_from_event_id,
                timer_update_type,
                invoker,
                store,
            );
            return;
        }
        let rows = store.get_script_for_creature(entry, 0);
        let mut rt = SmartScriptRuntime::new(rows, Self::seed_for(key.2, entry, 0));
        rt.set_owner_entry_like_cpp(entry);
        let started = rt.start_timed_action_list_from_like_cpp(
            list_id,
            start_from_event_id,
            timer_update_type,
            invoker,
            store,
        );
        if started || !rows.is_empty() {
            self.runtimes.insert(key, rt);
        }
    }

    fn seed_for(guid: ObjectGuid, entry: u32, spawn_id: u64) -> u64 {
        (guid.counter() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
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
        let mut rt = SmartScriptRuntime::new(rows, seed);
        rt.set_owner_entry_like_cpp(entry);
        self.runtimes.insert(key, rt);
        self.runtimes.get_mut(&key).map(|rt| (rt, true))
    }

    /// Ensure a GameObject has an initialized `SmartScriptRuntime` if the store
    /// defines scripts for its `-spawn_id` or `entry`.
    pub(crate) fn ensure_gameobject_runtime(
        &mut self,
        key: (u16, u32, ObjectGuid),
        entry: u32,
        spawn_id: u64,
        store: &SmartScriptStore,
    ) -> Option<(&mut SmartScriptRuntime, bool)> {
        if self.runtimes.contains_key(&key) {
            return self.runtimes.get_mut(&key).map(|rt| (rt, false));
        }
        let rows = store.get_script_for_gameobject(entry, spawn_id);
        if rows.is_empty() {
            return None;
        }
        let seed = Self::seed_for(key.2, entry, spawn_id);
        let mut rt = SmartScriptRuntime::new(rows, seed);
        rt.set_owner_entry_like_cpp(entry);
        self.runtimes.insert(key, rt);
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

/// Deferred `SMART_ACTION_TRIGGER_GAME_EVENT` (`150`) emitted for instance dispatch outside `wow-world-creature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartScriptTriggeredGameEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub event_id: u32,
    pub source_guid: Option<ObjectGuid>,
    pub target_guid: Option<ObjectGuid>,
}

/// Deferred `SMART_ACTION_SPAWN_SPAWNGROUP` (`131`) / `DESPAWN_SPAWNGROUP` (`132`) request
/// drained after dropping `smart_runtime_state` (preserving `MapManager -> CanonicalSpawnMetadata` order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartScriptSpawnGroupActionLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub group_id: u32,
    pub spawn: bool,
    pub spawn_flags: u32,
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
    pub triggered_game_events: Vec<SmartScriptTriggeredGameEventLikeCpp>,
    pub pending_teleports:
        Vec<crate::smart_script_go_and_world_actions::SmartScriptPendingTeleportLikeCpp>,
    pub pending_player_actions:
        Vec<crate::smart_script_go_and_world_actions::SmartScriptPendingPlayerActionLikeCpp>,
    pub pending_spawn_group_actions: Vec<SmartScriptSpawnGroupActionLikeCpp>,
    /// Deferred `SMART_ACTION_GAME_EVENT_START` (`112`) / `STOP` (`111`) requests
    /// drained outside `MapManager` and `smart_runtime_state` locks (`SmartScript.cpp:2029-2050`).
    pub pending_game_event_controls: Vec<(bool, u16)>,
    /// Deduplicated `(map_id, instance_id)` maps needing coalesced visibility refresh outside locks.
    pub visibility_dirty_maps: Vec<(u16, u32)>,
    /// Deferred `ConversationScript` `OnConversationCreate`/`Start` events dispatched strictly
    /// after releasing `MapManager` (`Conversation.cpp:215, 243`).
    pub pending_conversation_script_events:
        Vec<wow_world_core::session::ConversationScriptEventLikeCpp>,
    /// Temporary summons despawned during this tick (timer or corpse decay):
    /// `(map_id, instance_id, summon_guid, summon_entry, summoner_guid)`.
    pub despawned_temp_summons: Vec<(u16, u32, ObjectGuid, u32, ObjectGuid)>,
    /// Deferred `SmartGameObjectAI::OnLootStateChanged` (`70`) transitions recorded
    /// during map-level SmartAI actions (`GoSetLootState` / `ActivateGObject`).
    pub pending_go_loot_state_events: Vec<(u16, u32, ObjectGuid, u32, Option<ObjectGuid>)>,
    pub deferred_actions: Vec<(u16, u32, ObjectGuid, SmartActionOutput)>,
}

impl SmartScriptTickSummaryLikeCpp {
    pub(crate) fn mark_visibility_dirty_like_cpp(&mut self, map_id: u16, instance_id: u32) {
        let key = (map_id, instance_id);
        if !self.visibility_dirty_maps.contains(&key) {
            self.visibility_dirty_maps.push(key);
        }
    }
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

pub(crate) use crate::smart_script_combat::build_event_context;

fn build_speaker(
    creature: &Creature,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    catalogs: &CreatureTextCatalogsLikeCpp,
    creature_names: Option<&HashMap<u32, String>>,
) -> CreatureTextSpeakerLikeCpp {
    let entry = creature.entry();
    let name = catalogs.resolve_creature_name_like_cpp(entry, creature_names);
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
                let speaker = build_speaker(
                    creature,
                    map_id,
                    instance_id,
                    guid,
                    catalogs,
                    creature_names,
                );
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
                            realm: false,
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
                            realm: false,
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
        action @ SmartActionOutput::Cast { .. }
            if crate::smart_script_cast_dispatch::should_defer_creature_smart_cast_like_cpp(
                &action,
            ) =>
        {
            summary
                .deferred_actions
                .push((map_id, instance_id, guid, action));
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
                    creature,
                    map_id,
                    instance_id,
                    guid,
                    other,
                    catalogs,
                    recipients,
                    deliveries,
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
                if let Some((rt, _)) =
                    state.ensure_runtime((map_id, instance_id, guid), entry, spawn_id, store)
                {
                    let ctx = build_event_context(creature, None, 0, 0, diff_id);
                    let mut actions = rt.on_initialize(Some(store), &ctx);
                    actions.extend(rt.process_events_for(
                        SmartEventType::Respawn,
                        &ctx,
                        Some(store),
                    ));
                    summary.events_processed += 1;
                    for action in actions {
                        apply_smart_action_to_creature(
                            creature,
                            map_id,
                            instance_id,
                            guid,
                            action,
                            catalogs,
                            &recipients,
                            creature_names,
                            &mut deliveries,
                            &mut summary,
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
                        let ctx =
                            build_event_context(creature, Some(cmd.victim_guid), 0, 0, diff_id);
                        let mut actions = if newly_created {
                            rt.on_initialize(Some(store), &ctx)
                        } else {
                            Vec::new()
                        };
                        rt.set_in_combat(true);
                        actions.extend(rt.process_events_for(
                            SmartEventType::Aggro,
                            &ctx,
                            Some(store),
                        ));
                        summary.events_processed += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                creature,
                                cmd.map_id,
                                cmd.instance_id,
                                cmd.attacker_guid,
                                action,
                                catalogs,
                                &recipients,
                                creature_names,
                                &mut deliveries,
                                &mut summary,
                            );
                        }
                    }
                    if let Some(follow) =
                        state.follow_mut(cmd.map_id, cmd.instance_id, cmd.attacker_guid)
                    {
                        follow.reset_for_evade_like_cpp();
                        creature
                            .unit_mut()
                            .subsystems_mut()
                            .motion
                            .move_follow(follow.target_guid, None);
                    }
                });
        }

        // 3. Player melee hits (`SMART_EVENT_DAMAGED`) and kills (`SMART_EVENT_DEATH`).
        let mut dead_keys: HashSet<(u16, u32, ObjectGuid)> = HashSet::new();
        let mut dead_temp_summons: Vec<(u16, u32, ObjectGuid, u32, ObjectGuid)> = Vec::new();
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
                    if let Some(ts) = creature.temp_summon_state_like_cpp()
                        && ts.summoner_guid.is_creature()
                    {
                        dead_temp_summons.push((
                            cmd.map_id,
                            cmd.instance_id,
                            guid,
                            entry,
                            ts.summoner_guid,
                        ));
                    }
                    if let Some((rt, _)) = state.ensure_runtime(
                        (cmd.map_id, cmd.instance_id, guid),
                        entry,
                        spawn_id,
                        store,
                    ) {
                        let ctx =
                            build_event_context(creature, Some(cmd.attacker_guid), 0, 0, diff_id);
                        let actions =
                            rt.process_events_for(SmartEventType::Death, &ctx, Some(store));
                        summary.events_processed += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                creature,
                                cmd.map_id,
                                cmd.instance_id,
                                guid,
                                action,
                                catalogs,
                                &recipients,
                                creature_names,
                                &mut deliveries,
                                &mut summary,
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
                    let _ = map
                        .map_mut()
                        .with_creature_mut_like_cpp(victim_guid, |creature| {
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
                                        creature,
                                        cmd.map_id,
                                        cmd.instance_id,
                                        victim_guid,
                                        action,
                                        catalogs,
                                        &recipients,
                                        creature_names,
                                        &mut deliveries,
                                        &mut summary,
                                    );
                                }
                            }
                        });
                }
            }
        }

        // 3b. Creature melee damage/kills and spell hits/lifecycle callbacks.
        if !phases.melee.damaged_targets.is_empty()
            || !phases.melee.creature_kills.is_empty()
            || !phases.spell.spell_hit_targets.is_empty()
            || !phases.spell.spell_lifecycle_events.is_empty()
        {
            crate::smart_script_combat::dispatch_tick_combat_smart_events_like_cpp(
                &mut map_guard,
                &mut state,
                &phases.melee.damaged_targets,
                &phases.melee.creature_kills,
                &phases.spell.spell_hit_targets,
                &phases.spell.spell_lifecycle_events,
                catalogs,
                &recipients,
                creature_names,
                &mut deliveries,
                &mut summary,
            );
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
                if let Some(ts) = creature.temp_summon_state_like_cpp()
                    && ts.summoner_guid.is_creature()
                {
                    dead_temp_summons.push((map_id, instance_id, guid, entry, ts.summoner_guid));
                }
                if let Some((rt, _)) =
                    state.ensure_runtime((map_id, instance_id, guid), entry, spawn_id, store)
                {
                    let ctx = build_event_context(creature, None, 0, 0, diff_id);
                    let actions = rt.process_events_for(SmartEventType::Death, &ctx, Some(store));
                    summary.events_processed += 1;
                    for action in actions {
                        apply_smart_action_to_creature(
                            creature,
                            map_id,
                            instance_id,
                            guid,
                            action,
                            catalogs,
                            &recipients,
                            creature_names,
                            &mut deliveries,
                            &mut summary,
                        );
                    }
                }
            });
            state.remove(map_id, instance_id, guid);
        }

        // 4b. Notify summoners of dead temporary summons (`Unit::Kill` ->
        // `SmartAI::SummonedCreatureDies`, `Unit.cpp:10687-10703`, `SmartAI.cpp:566-569`).
        for (map_id, instance_id, summon_guid, summon_entry, summoner_guid) in dead_temp_summons {
            if dead_keys.contains(&(map_id, instance_id, summoner_guid)) {
                continue;
            }
            let Some(map) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };
            let diff_id = map.difficulty() as u32;
            let _ = map
                .map_mut()
                .with_creature_mut_like_cpp(summoner_guid, |summoner| {
                    if !summoner.is_alive() {
                        return;
                    }
                    let entry = summoner.entry();
                    let spawn_id = summoner.spawn_id();
                    if let Some((rt, newly_created)) = state.ensure_runtime(
                        (map_id, instance_id, summoner_guid),
                        entry,
                        spawn_id,
                        store,
                    ) {
                        let ctx = build_event_context(
                            summoner,
                            Some(summon_guid),
                            summon_entry,
                            0,
                            diff_id,
                        );
                        let mut actions = if newly_created {
                            rt.on_initialize(Some(store), &ctx)
                        } else {
                            Vec::new()
                        };
                        actions.extend(rt.process_events_for(
                            SmartEventType::SummonedUnitDies,
                            &ctx,
                            Some(store),
                        ));
                        summary.events_processed += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                summoner,
                                map_id,
                                instance_id,
                                summoner_guid,
                                action,
                                catalogs,
                                &recipients,
                                creature_names,
                                &mut deliveries,
                                &mut summary,
                            );
                        }
                    }
                });
        }

        // 4c. Decayed corpses (`SMART_EVENT_CORPSE_REMOVED = 36`, `SMART_EVENT_ON_DESPAWN = 86`).
        if !phases.lifecycle.corpses_removed_like_cpp.is_empty() {
            crate::smart_script_combat::dispatch_corpses_removed_smart_ai_like_cpp(
                &map_guard,
                &mut state,
                &phases.lifecycle.corpses_removed_like_cpp,
                catalogs,
                &mut summary,
            );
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
                        let ctx =
                            build_event_context(creature, Some(cmd.victim_guid), 0, 0, diff_id);
                        let mut actions =
                            rt.process_events_for(SmartEventType::Evade, &ctx, Some(store));
                        rt.set_in_combat(false);
                        actions.extend(rt.on_reset(Some(store), &ctx));
                        summary.events_processed += 1;
                        for action in actions {
                            apply_smart_action_to_creature(
                                creature,
                                cmd.map_id,
                                cmd.instance_id,
                                cmd.attacker_guid,
                                action,
                                catalogs,
                                &recipients,
                                creature_names,
                                &mut deliveries,
                                &mut summary,
                            );
                        }
                    }
                    if let Some(follow) =
                        state.follow_mut(cmd.map_id, cmd.instance_id, cmd.attacker_guid)
                    {
                        follow.reset_for_evade_like_cpp();
                        creature
                            .unit_mut()
                            .subsystems_mut()
                            .motion
                            .move_follow(follow.target_guid, None);
                    }
                });
        }

        // 5b. Home arrivals (`SMART_EVENT_REACHED_HOME = 21`).
        crate::smart_script_combat::dispatch_reached_home_smart_ai_like_cpp(
            &mut map_guard,
            &mut state,
            &phases.admitted_creatures,
            &dead_keys,
            catalogs,
            &recipients,
            creature_names,
            &mut deliveries,
            &mut summary,
        );

        // 6. Per-tick `OnUpdate(diff_ms)` for every admitted alive creature with scripts.
        let diff_ms = phases.admitted_diff_ms;
        if diff_ms > 0 {
            crate::smart_script_polling::tick_admitted_creatures_on_update_like_cpp(
                &mut map_guard,
                &mut state,
                &phases.admitted_creatures,
                &dead_keys,
                diff_ms,
                catalogs,
                &recipients,
                creature_names,
                &mut deliveries,
                &mut summary,
            );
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
        // 7b. Per-tick `SmartAI::UpdateFollow` (`SmartAI.cpp:290-291, 958-974`).
        if diff_ms > 0 && !state.follows_is_empty() {
            crate::smart_script_follow_and_scenes::update_smart_follows_like_cpp(
                &mut map_guard,
                &mut state,
                &dead_keys,
                diff_ms,
                catalogs,
                &recipients,
                creature_names,
                &mut deliveries,
                &mut summary,
            );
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
        // 7c. Clear smooth-phasing replacement when a personal clone is removed from its map.
        if !state.personal_clones_is_empty() {
            crate::smart_script_conversations_and_clones::reconcile_removed_personal_clones_like_cpp(
                &mut map_guard,
                &mut state,
                &mut summary,
            );
        }
        // 8. Drain spawn-group actions strictly after dropping `smart_runtime_state` lock.
        drop(state);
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
    }

    summary.packets_delivered = deliver_creature_text_packets_like_cpp(&deliveries, registry);
    if !summary.pending_game_event_controls.is_empty()
        && let Some(hook) = catalogs.game_event_control_hook.as_deref()
    {
        for &(start, event_id) in &summary.pending_game_event_controls {
            if hook(start, event_id) {
                summary.state_mutations += 1;
            }
        }
    }
    if !summary.pending_conversation_script_events.is_empty() {
        let conv_registry = wow_world_core::session::global_conversation_script_registry_like_cpp();
        for ev in &summary.pending_conversation_script_events {
            conv_registry.dispatch_like_cpp(ev);
        }
    }
    for &(map_id, instance_id) in &summary.visibility_dirty_maps {
        for r in &recipients {
            if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                let _ = registry.request_current_visibility_refresh(
                    r.registration,
                    map_id,
                    instance_id,
                );
            }
        }
    }
    summary
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_runtime.rs"]
mod tests;
