// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.122 `sEventScripts`, `ScriptMgr::OnEventTrigger`, and
//! `CriteriaType::AnyoneTriggerGameEventScenario` (`92`) runtime execution
//! (`GameEventSender.cpp:28-72`, `MapScripts.cpp:34-98, 312-899`, `L15` / `#48`).
//!
//! **Lock discipline:** `EVENT_SCRIPT_SCHEDULE_LIKE_CPP` is NEVER held at the same time as
//! `MapManager`, `INSTANCE_SCRIPT_REGISTRY`, or `GLOBAL_ACTIVE_BOSS_ENCOUNTERS`, and all packets
//! are encoded and appended strictly outside every lock.

use std::sync::{LazyLock, Mutex};

use wow_core::{ObjectGuid, Position};
use wow_data::{EventScriptStepLikeCpp, ScriptCommandLikeCpp};
use wow_entities::GoState;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt, EmoteMessage};
use wow_packet::packets::misc::{
    AuraInfoLikeCpp, AuraUpdate, PlaySound, SetAiAnimKit, TriggerMovie,
};
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    SharedCanonicalMapManager, remove_canonical_creature_map_object_on_locked_map_like_cpp,
};
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp, SmartScriptExecutedCastLikeCpp,
    SmartScriptPendingCastLikeCpp, execute_smart_pending_casts_like_cpp,
    load_creature_waypoint_path_like_cpp, summon_temporary_creature_with_type_like_cpp,
};
use wow_world_instances::instance_script_award_criteria_on_map_like_cpp;

use super::event_script_commands::{
    execute_script_close_gossip_like_cpp, execute_script_create_item_like_cpp,
    execute_script_kill_credit_like_cpp, execute_script_movement_like_cpp,
    execute_script_quest_explored_like_cpp, execute_script_respawn_gameobject_like_cpp,
    execute_script_teleport_to_like_cpp,
};

pub(super) enum QueuedEventScriptPacketLikeCpp {
    MapBroadcast {
        map_id: u16,
        instance_id: u32,
        bytes: Vec<u8>,
    },
    SinglePlayer {
        player_guid: ObjectGuid,
        bytes: Vec<u8>,
        realm: bool,
    },
}

const MAX_SCHEDULED_EVENT_SCRIPT_STEPS_LIKE_CPP: usize = 4096;

/// One triggered game event queued for `ScriptMgr::OnEventTrigger`, `sEventScripts`, and
/// Scenario-map `CriteriaType::AnyoneTriggerGameEventScenario` (`92`).
#[derive(Debug, Clone)]
pub(super) struct TriggeredGameEventDispatchLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub event_id: u32,
    pub source_guid: Option<ObjectGuid>,
    pub target_guid: Option<ObjectGuid>,
    pub players: Vec<ObjectGuid>,
}

#[derive(Debug, Clone)]
struct ScheduledEventScriptStepLikeCpp {
    map_id: u16,
    instance_id: u32,
    source_guid: Option<ObjectGuid>,
    target_guid: Option<ObjectGuid>,
    remaining_ms: u32,
    step: EventScriptStepLikeCpp,
}

static EVENT_SCRIPT_SCHEDULE_LIKE_CPP: LazyLock<Mutex<Vec<ScheduledEventScriptStepLikeCpp>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Clear delayed `sEventScripts` queue (used by integration tests for deterministic isolation).
#[doc(hidden)]
pub fn clear_scheduled_event_scripts_for_tests_like_cpp() {
    if let Ok(mut guard) = EVENT_SCRIPT_SCHEDULE_LIKE_CPP.lock() {
        guard.clear();
    }
}

/// Dispatch `ScriptMgr::OnEventTrigger`, `sEventScripts` (immediate `delay == 0` + delayed
/// `delay > 0` scheduling), and Scenario-map `CriteriaType::AnyoneTriggerGameEventScenario` (`92`)
/// for all triggered game events in C++ `GameEvents::Trigger` order (`GameEventSender.cpp:41-72`).
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_triggered_game_events_extras_like_cpp<'a>(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    events: &[TriggeredGameEventDispatchLikeCpp],
    get_recipients: &dyn Fn() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    executed_casts: &mut Vec<SmartScriptExecutedCastLikeCpp>,
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    now_secs: u64,
) -> Vec<(ObjectGuid, AchievementCriteriaUpdateOutcomeLikeCpp)> {
    let mut scenario_awarded = Vec::new();
    let mut immediate_steps: Vec<(
        u16,
        u32,
        Option<ObjectGuid>,
        Option<ObjectGuid>,
        EventScriptStepLikeCpp,
    )> = Vec::new();
    let mut delayed_steps: Vec<ScheduledEventScriptStepLikeCpp> = Vec::new();

    for ev in events {
        if ev.event_id == 0 {
            continue;
        }
        // 1. C++ `sScriptMgr->OnEventTrigger(target, source, gameEventId)` +
        //    `SmartEventTrigger` (`87`) + `goTarget->AI()->EventInform` (`71`) strictly outside locks.
        let script_name = catalogs
            .event_scripts
            .as_deref()
            .and_then(|store| store.script_name(ev.event_id))
            .unwrap_or("");
        if let Some(hook) = catalogs.event_trigger_hook.as_ref() {
            let _ = hook(
                script_name,
                ev.event_id,
                ev.target_guid,
                ev.source_guid,
                ev.map_id,
                ev.instance_id,
            );
        }
        if !catalogs.smart_scripts.is_empty() {
            let _ = wow_world_creature::dispatch_smart_game_event_trigger_and_go_inform_like_cpp(
                catalogs,
                manager,
                ev.map_id,
                ev.instance_id,
                ev.event_id,
                script_name,
                ev.source_guid,
                ev.target_guid,
                get_recipients(),
                executed_casts,
                dirty_maps,
                deliveries,
            );
        }

        // 2. C++ `GameEvents::TriggerForPlayer` (`GameEventSender.cpp:65-66`):
        // `if (map->IsScenario()) source->UpdateCriteria(AnyoneTriggerGameEventScenario, eventId)`.
        let is_scenario = catalogs
            .map_store
            .as_deref()
            .and_then(|store| store.get(u32::from(ev.map_id)))
            .is_some_and(|entry| entry.is_scenario_like_cpp());
        if is_scenario
            && !ev.players.is_empty()
            && let Some(catalog) = catalogs.criteria_tree_catalog.as_deref()
        {
            scenario_awarded.extend(award_scenario_game_event_criteria_like_cpp(
                manager,
                ev.map_id,
                ev.instance_id,
                ev.event_id,
                &ev.players,
                catalog,
                now_secs,
            ));
        }

        // 3. C++ `map->ScriptsStart(sEventScripts, gameEventId, source, target)`.
        if let Some(store) = catalogs.event_scripts.as_deref() {
            for step in store.steps(ev.event_id) {
                if step.delay_secs == 0 {
                    immediate_steps.push((
                        ev.map_id,
                        ev.instance_id,
                        ev.source_guid,
                        ev.target_guid,
                        step.clone(),
                    ));
                } else {
                    delayed_steps.push(ScheduledEventScriptStepLikeCpp {
                        map_id: ev.map_id,
                        instance_id: ev.instance_id,
                        source_guid: ev.source_guid,
                        target_guid: ev.target_guid,
                        remaining_ms: step.delay_secs.saturating_mul(1_000),
                        step: step.clone(),
                    });
                }
            }
        }
    }

    if !delayed_steps.is_empty()
        && let Ok(mut guard) = EVENT_SCRIPT_SCHEDULE_LIKE_CPP.lock()
    {
        for item in delayed_steps {
            if guard.len() >= MAX_SCHEDULED_EVENT_SCRIPT_STEPS_LIKE_CPP {
                break;
            }
            guard.push(item);
        }
    }

    if !immediate_steps.is_empty() {
        execute_event_script_steps_like_cpp(
            catalogs,
            manager,
            &immediate_steps,
            get_recipients(),
            executed_casts,
            dirty_maps,
            deliveries,
        );
    }

    scenario_awarded
}

/// Advance delayed `sEventScripts` entries by `diff_ms` and execute due steps strictly outside
/// `EVENT_SCRIPT_SCHEDULE_LIKE_CPP` lock (`Map::ScriptsProcess`, `MapScripts.cpp:54-98`).
pub(super) fn tick_scheduled_event_scripts_like_cpp<'a>(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    diff_ms: u32,
    get_recipients: &dyn Fn() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    executed_casts: &mut Vec<SmartScriptExecutedCastLikeCpp>,
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    if diff_ms == 0 {
        return;
    }
    let due: Vec<(
        u16,
        u32,
        Option<ObjectGuid>,
        Option<ObjectGuid>,
        EventScriptStepLikeCpp,
    )> = {
        let Ok(mut guard) = EVENT_SCRIPT_SCHEDULE_LIKE_CPP.lock() else {
            return;
        };
        if guard.is_empty() {
            return;
        }
        let mut ready = Vec::new();
        let mut remaining = Vec::with_capacity(guard.len());
        for mut item in guard.drain(..) {
            item.remaining_ms = item.remaining_ms.saturating_sub(diff_ms);
            if item.remaining_ms == 0 {
                ready.push((
                    item.map_id,
                    item.instance_id,
                    item.source_guid,
                    item.target_guid,
                    item.step,
                ));
            } else {
                remaining.push(item);
            }
        }
        *guard = remaining;
        ready
    };
    if !due.is_empty() {
        execute_event_script_steps_like_cpp(
            catalogs,
            manager,
            &due,
            get_recipients(),
            executed_casts,
            dirty_maps,
            deliveries,
        );
    }
}

/// C++ `Spell::EffectDummy` (`SpellEffects.cpp:573`) & `Spell::EffectScriptEffect`
/// (`SpellEffects.cpp:3137`): invoke `Map::ScriptsStart(sSpellScripts, spellId | (effIndex << 24),
/// caster, target)` for every dummy/script effect on executed boss & SmartAI casts.
pub(super) fn dispatch_executed_spell_scripts_like_cpp<'a>(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    executed_casts: &mut Vec<SmartScriptExecutedCastLikeCpp>,
    get_recipients: &dyn Fn() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let Some(store) = catalogs.spell_scripts.as_deref() else {
        return;
    };
    if store.is_empty() || executed_casts.is_empty() {
        return;
    }
    let mut immediate_steps: Vec<(
        u16,
        u32,
        Option<ObjectGuid>,
        Option<ObjectGuid>,
        EventScriptStepLikeCpp,
    )> = Vec::new();
    let mut delayed_steps: Vec<ScheduledEventScriptStepLikeCpp> = Vec::new();

    for cast in executed_casts.iter() {
        for &eff_idx in &cast.triggered_spell_script_effects {
            for step in store.steps(cast.spell_id, eff_idx) {
                if step.delay_secs == 0 {
                    immediate_steps.push((
                        cast.map_id,
                        cast.instance_id,
                        Some(cast.caster_guid),
                        Some(cast.target_guid),
                        step.clone(),
                    ));
                } else {
                    delayed_steps.push(ScheduledEventScriptStepLikeCpp {
                        map_id: cast.map_id,
                        instance_id: cast.instance_id,
                        source_guid: Some(cast.caster_guid),
                        target_guid: Some(cast.target_guid),
                        remaining_ms: step.delay_secs.saturating_mul(1_000),
                        step: step.clone(),
                    });
                }
            }
        }
    }

    if !delayed_steps.is_empty()
        && let Ok(mut guard) = EVENT_SCRIPT_SCHEDULE_LIKE_CPP.lock()
    {
        for step in delayed_steps {
            if guard.len() < MAX_SCHEDULED_EVENT_SCRIPT_STEPS_LIKE_CPP {
                guard.push(step);
            }
        }
    }

    if !immediate_steps.is_empty() {
        execute_event_script_steps_like_cpp(
            catalogs,
            manager,
            &immediate_steps,
            get_recipients(),
            executed_casts,
            dirty_maps,
            deliveries,
        );
    }
}

fn award_scenario_game_event_criteria_like_cpp(
    manager: &SharedCanonicalMapManager,
    map_id: u16,
    instance_id: u32,
    event_id: u32,
    players: &[ObjectGuid],
    catalog: &CriteriaTreeCatalogLikeCpp,
    now_secs: u64,
) -> Vec<(ObjectGuid, AchievementCriteriaUpdateOutcomeLikeCpp)> {
    let Ok(mut map_guard) = manager.lock() else {
        return Vec::new();
    };
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return Vec::new();
    };
    instance_script_award_criteria_on_map_like_cpp(
        map_entry.map_mut(),
        players,
        catalog,
        CriteriaTypeLikeCpp::AnyoneTriggerGameEventScenario,
        event_id,
        now_secs,
    )
}

fn script_chat_type_to_chat_msg_like_cpp(chat_type: u32) -> ChatMsg {
    match chat_type {
        0 => ChatMsg::MonsterSay,
        1 => ChatMsg::MonsterYell,
        2 => ChatMsg::MonsterEmote,
        3 => ChatMsg::RaidBossEmote,
        4 => ChatMsg::MonsterWhisper,
        5 | 42 => ChatMsg::RaidBossWhisper,
        _ => ChatMsg::MonsterSay,
    }
}

fn remove_aura_by_spell_from_unit_like_cpp(
    auras: &mut wow_entities::AuraSubsystem,
    spell_id: i32,
) -> Vec<u8> {
    let slots: Vec<u8> = auras
        .runtime_applications_like_cpp()
        .iter()
        .filter(|(_, app)| app.spell_id == spell_id)
        .map(|(&slot, _)| slot)
        .collect();
    for &slot in &slots {
        let _ = auras.remove_runtime_application_like_cpp(slot);
    }
    slots
}

#[allow(clippy::too_many_arguments)]
fn execute_event_script_steps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    steps: &[(
        u16,
        u32,
        Option<ObjectGuid>,
        Option<ObjectGuid>,
        EventScriptStepLikeCpp,
    )],
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    executed_casts: &mut Vec<SmartScriptExecutedCastLikeCpp>,
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let mut queued_packets: Vec<QueuedEventScriptPacketLikeCpp> = Vec::new();
    let mut pending_casts: Vec<SmartScriptPendingCastLikeCpp> = Vec::new();
    let mut chained_scheduled: Vec<ScheduledEventScriptStepLikeCpp> = Vec::new();

    if let Ok(mut map_guard) = manager.lock() {
        for (map_id, instance_id, source_guid, target_guid, step) in steps {
            let map_id = *map_id;
            let instance_id = *instance_id;
            let source_guid = *source_guid;
            let target_guid = *target_guid;
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };
            match step.command {
                ScriptCommandLikeCpp::Talk => {
                    let bct_id = u32::try_from(step.dataint).unwrap_or(0);
                    let text = catalogs
                        .broadcast_texts
                        .as_deref()
                        .and_then(|store| store.get(bct_id))
                        .map(|entry| {
                            if !entry.text.is_empty() {
                                entry.text.clone()
                            } else {
                                entry.text1.clone()
                            }
                        })
                        .unwrap_or_default();
                    if !text.is_empty() {
                        let sender_guid = source_guid.or(target_guid).unwrap_or(ObjectGuid::EMPTY);
                        let bytes = ChatPkt {
                            msg_type: script_chat_type_to_chat_msg_like_cpp(step.datalong),
                            language: 0,
                            sender_guid,
                            sender_name: String::new(),
                            target_guid: target_guid.unwrap_or(ObjectGuid::EMPTY),
                            target_name: String::new(),
                            prefix: String::new(),
                            channel: String::new(),
                            text,
                            virtual_realm: catalogs.virtual_realm,
                        }
                        .to_bytes();
                        queued_packets.push(QueuedEventScriptPacketLikeCpp::MapBroadcast {
                            map_id,
                            instance_id,
                            bytes,
                        });
                    }
                }
                ScriptCommandLikeCpp::Emote => {
                    let creature_guid = source_guid
                        .filter(ObjectGuid::is_creature)
                        .or_else(|| target_guid.filter(ObjectGuid::is_creature));
                    if let Some(cg) = creature_guid {
                        if step.datalong2 == 0 {
                            let _ = map_entry.map_mut().with_creature_mut_like_cpp(cg, |c| {
                                c.unit_mut().set_emote_state_like_cpp(step.datalong);
                            });
                        } else if step.datalong != 0 {
                            let bytes = EmoteMessage {
                                guid: cg,
                                emote_id: step.datalong as i32,
                                spell_visual_kit_ids: Vec::new(),
                                sequence_variation: 0,
                            }
                            .to_bytes();
                            queued_packets.push(QueuedEventScriptPacketLikeCpp::MapBroadcast {
                                map_id,
                                instance_id,
                                bytes,
                            });
                        }
                    }
                }
                ScriptCommandLikeCpp::MoveTo => {
                    // C++ `Map::ScriptsProcess` (`MapScripts.cpp:450-463`): relocate source or
                    // target creature to `(DestX, DestY, DestZ)` preserving orientation.
                    if let Some(cg) = source_guid
                        .filter(ObjectGuid::is_creature)
                        .or_else(|| target_guid.filter(ObjectGuid::is_creature))
                    {
                        let orient = map_entry
                            .map()
                            .get_typed_creature(cg)
                            .map_or(step.o, |c| c.position().orientation);
                        let dest = Position::new(step.x, step.y, step.z, orient);
                        let _ = map_entry.map_mut().relocate_map_object_like_cpp(cg, dest);
                    }
                }
                ScriptCommandLikeCpp::TeleportTo => {
                    execute_script_teleport_to_like_cpp(
                        map_entry,
                        map_id,
                        instance_id,
                        source_guid,
                        target_guid,
                        step,
                        dirty_maps,
                    );
                }
                ScriptCommandLikeCpp::KillCredit => {
                    execute_script_kill_credit_like_cpp(
                        catalogs,
                        map_entry,
                        map_id,
                        instance_id,
                        source_guid,
                        target_guid,
                        step,
                        recipients,
                        &mut queued_packets,
                    );
                }
                ScriptCommandLikeCpp::RespawnGameObject => {
                    execute_script_respawn_gameobject_like_cpp(
                        map_entry,
                        map_id,
                        instance_id,
                        source_guid,
                        step,
                        dirty_maps,
                    );
                }
                ScriptCommandLikeCpp::TempSummonCreature => {
                    if step.datalong != 0 {
                        let summoner = source_guid.or(target_guid).unwrap_or(ObjectGuid::EMPTY);
                        let pos = (step.x != 0.0 || step.y != 0.0 || step.z != 0.0)
                            .then_some(Position::new(step.x, step.y, step.z, step.o));
                        if summon_temporary_creature_with_type_like_cpp(
                            &mut map_guard,
                            map_id,
                            instance_id,
                            summoner,
                            step.datalong,
                            pos,
                            wow_constants::object::TempSummonType::TimedOrDeadDespawn,
                            step.datalong2,
                            false,
                            None,
                            catalogs.summon_templates.as_ref(),
                        )
                        .is_some()
                            && !dirty_maps.contains(&(map_id, instance_id))
                        {
                            dirty_maps.push((map_id, instance_id));
                        }
                    }
                }
                ScriptCommandLikeCpp::OpenDoor
                | ScriptCommandLikeCpp::CloseDoor
                | ScriptCommandLikeCpp::ActivateObject => {
                    let desired_state = if matches!(step.command, ScriptCommandLikeCpp::CloseDoor) {
                        GoState::Ready
                    } else {
                        GoState::Active
                    };
                    let mut go_guids = Vec::new();
                    if step.datalong != 0 {
                        go_guids.extend(
                            map_entry
                                .map()
                                .gameobject_spawn_id_store_guids_like_cpp(u64::from(step.datalong)),
                        );
                    }
                    if go_guids.is_empty()
                        && let Some(tg) = target_guid.filter(ObjectGuid::is_game_object)
                    {
                        go_guids.push(tg);
                    }
                    for go_guid in go_guids {
                        let _ = map_entry
                            .map_mut()
                            .set_gameobject_go_state_like_cpp(go_guid, desired_state);
                    }
                }
                ScriptCommandLikeCpp::RemoveAura => {
                    let spell_id = step.datalong as i32;
                    let unit_guid = if step.datalong2 != 0 {
                        source_guid.or(target_guid)
                    } else {
                        target_guid.or(source_guid)
                    };
                    if spell_id != 0
                        && let Some(ug) = unit_guid
                    {
                        let removed_slots = if ug.is_player() {
                            map_entry
                                .map_mut()
                                .get_typed_player_mut(ug)
                                .map(|p| {
                                    remove_aura_by_spell_from_unit_like_cpp(
                                        &mut p.unit_mut().subsystems_mut().auras,
                                        spell_id,
                                    )
                                })
                                .unwrap_or_default()
                        } else if ug.is_creature() {
                            let mut slots = Vec::new();
                            let _ = map_entry.map_mut().with_creature_mut_like_cpp(ug, |c| {
                                slots = remove_aura_by_spell_from_unit_like_cpp(
                                    &mut c.unit_mut().subsystems_mut().auras,
                                    spell_id,
                                );
                            });
                            slots
                        } else {
                            Vec::new()
                        };
                        if !removed_slots.is_empty() {
                            let bytes = AuraUpdate {
                                unit_guid: ug,
                                update_all: false,
                                auras: removed_slots
                                    .into_iter()
                                    .map(|slot| AuraInfoLikeCpp {
                                        slot,
                                        aura_data: None,
                                    })
                                    .collect(),
                            }
                            .to_bytes();
                            queued_packets.push(QueuedEventScriptPacketLikeCpp::MapBroadcast {
                                map_id,
                                instance_id,
                                bytes,
                            });
                        }
                    }
                }
                ScriptCommandLikeCpp::CastSpell => {
                    if step.datalong != 0 {
                        let (caster, self_cast, invoker_cast, invoker_guid) = match step.datalong2 {
                            1 => (source_guid, true, false, None),
                            2 => (target_guid, true, false, None),
                            3 => (target_guid, false, true, source_guid),
                            _ => (source_guid, false, true, target_guid),
                        };
                        if let Some(caster_guid) = caster
                            .filter(|g| g.is_creature() || g.is_player() || g.is_game_object())
                        {
                            // C++ `MapScripts.cpp:695-698`: `SF_CASTSPELL_TRIGGERED = 0x1` maps
                            // to `SMARTCAST_TRIGGERED = 0x02` (`SmartScriptMgr.h:1613`).
                            let is_triggered = if step.datalong2 != 4 {
                                (step.dataint & 1) != 0
                            } else {
                                step.dataint < 0
                            };
                            pending_casts.push(SmartScriptPendingCastLikeCpp {
                                map_id,
                                instance_id,
                                caster_guid,
                                spell_id: step.datalong,
                                cast_flags: if is_triggered { 0x02 } else { 0 },
                                self_cast,
                                invoker_cast,
                                invoker_guid,
                            });
                        }
                    }
                }
                ScriptCommandLikeCpp::PlaySound => {
                    if step.datalong != 0 {
                        let bytes = PlaySound {
                            sound_kit_id: step.datalong as i32,
                            source_object_guid: source_guid.unwrap_or(ObjectGuid::EMPTY),
                            broadcast_text_id: 0,
                        }
                        .to_bytes();
                        if (step.datalong2 & 1) != 0
                            && let Some(pg) = target_guid
                                .filter(ObjectGuid::is_player)
                                .or_else(|| source_guid.filter(ObjectGuid::is_player))
                        {
                            queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
                                player_guid: pg,
                                bytes,
                                realm: false,
                            });
                        } else {
                            queued_packets.push(QueuedEventScriptPacketLikeCpp::MapBroadcast {
                                map_id,
                                instance_id,
                                bytes,
                            });
                        }
                    }
                }
                ScriptCommandLikeCpp::DespawnSelf => {
                    if let Some(cg) = target_guid
                        .filter(ObjectGuid::is_creature)
                        .or_else(|| source_guid.filter(ObjectGuid::is_creature))
                    {
                        let _ = remove_canonical_creature_map_object_on_locked_map_like_cpp(
                            &mut map_guard,
                            u32::from(map_id),
                            instance_id,
                            cg,
                        );
                        if !dirty_maps.contains(&(map_id, instance_id)) {
                            dirty_maps.push((map_id, instance_id));
                        }
                    }
                }
                ScriptCommandLikeCpp::LoadPath => {
                    // C++ `Map::ScriptsProcess` (`MapScripts.cpp:748-757`): source must be a
                    // creature and `LoadPath.PathID` must exist in `sWaypointMgr`.
                    if step.datalong != 0
                        && let Some(cg) = source_guid.filter(ObjectGuid::is_creature)
                    {
                        let _ = map_entry.map_mut().with_creature_mut_like_cpp(cg, |c| {
                            let _ = load_creature_waypoint_path_like_cpp(
                                catalogs,
                                c,
                                step.datalong,
                                step.datalong2 != 0,
                            );
                        });
                    }
                }
                ScriptCommandLikeCpp::CallScriptToUnit => {
                    // C++ `Map::ScriptsProcess` (`MapScripts.cpp:759-803`): look up creature by
                    // spawn ID (`CallScript.CreatureEntry`), prefer alive, and schedule target
                    // `sSpellScripts` (`1`) or `sEventScripts` (`2`) outside `MapManager` lock.
                    if step.datalong != 0 && step.datalong2 != 0 {
                        let guids = map_entry
                            .map()
                            .creature_spawn_id_store_guids_like_cpp(u64::from(step.datalong));
                        let target_creature = guids
                            .iter()
                            .copied()
                            .find(|&g| {
                                map_entry
                                    .map()
                                    .get_typed_creature(g)
                                    .is_some_and(|c| c.is_alive())
                            })
                            .or_else(|| guids.first().copied());
                        if let Some(c_target) = target_creature {
                            let chained_steps: &[EventScriptStepLikeCpp] = match step.dataint {
                                1 => catalogs
                                    .spell_scripts
                                    .as_deref()
                                    .map(|store| {
                                        store.steps(
                                            step.datalong2 & 0x00FF_FFFF,
                                            (step.datalong2 >> 24) as u8,
                                        )
                                    })
                                    .unwrap_or(&[]),
                                2 => catalogs
                                    .event_scripts
                                    .as_deref()
                                    .map(|store| store.steps(step.datalong2))
                                    .unwrap_or(&[]),
                                _ => &[],
                            };
                            for chained in chained_steps {
                                chained_scheduled.push(ScheduledEventScriptStepLikeCpp {
                                    map_id,
                                    instance_id,
                                    source_guid: Some(c_target),
                                    target_guid: None,
                                    remaining_ms: chained.delay_secs.saturating_mul(1_000),
                                    step: chained.clone(),
                                });
                            }
                        }
                    }
                }
                ScriptCommandLikeCpp::Kill => {
                    if let Some(cg) = target_guid
                        .filter(ObjectGuid::is_creature)
                        .or_else(|| source_guid.filter(ObjectGuid::is_creature))
                    {
                        let _ = map_entry.map_mut().with_creature_mut_like_cpp(cg, |c| {
                            c.unit_mut().set_health(0);
                            c.combat_stop();
                        });
                    }
                }
                ScriptCommandLikeCpp::Orientation => {
                    if let Some(cg) = source_guid.filter(ObjectGuid::is_creature) {
                        let _ = map_entry.map_mut().with_creature_mut_like_cpp(cg, |c| {
                            let p = c.position();
                            c.unit_mut()
                                .world_mut()
                                .relocate(Position::new(p.x, p.y, p.z, step.o));
                        });
                    }
                }
                ScriptCommandLikeCpp::Equip => {
                    if let Some(cg) = source_guid.filter(ObjectGuid::is_creature) {
                        let _ = map_entry.map_mut().with_creature_mut_like_cpp(cg, |c| {
                            c.set_equipment_id_like_cpp(
                                    step.datalong.min(u32::from(u8::MAX)) as u8
                                );
                        });
                    }
                }
                ScriptCommandLikeCpp::Model => {
                    if let Some(cg) = source_guid.filter(ObjectGuid::is_creature)
                        && step.datalong != 0
                    {
                        let _ = map_entry.map_mut().with_creature_mut_like_cpp(cg, |c| {
                            c.unit_mut().set_display_id(step.datalong, false);
                        });
                    }
                }
                ScriptCommandLikeCpp::PlayMovie => {
                    if step.datalong != 0
                        && let Some(pg) = source_guid
                            .filter(ObjectGuid::is_player)
                            .or_else(|| target_guid.filter(ObjectGuid::is_player))
                    {
                        queued_packets.push(QueuedEventScriptPacketLikeCpp::SinglePlayer {
                            player_guid: pg,
                            bytes: TriggerMovie {
                                movie_id: step.datalong,
                            }
                            .to_bytes(),
                            realm: false,
                        });
                    }
                }
                ScriptCommandLikeCpp::PlayAnimKit => {
                    if step.datalong != 0
                        && let Some(cg) = source_guid.filter(ObjectGuid::is_creature)
                    {
                        let bytes = SetAiAnimKit {
                            unit: cg,
                            anim_kit_id: step.datalong.min(u32::from(u16::MAX)) as u16,
                        }
                        .to_bytes();
                        queued_packets.push(QueuedEventScriptPacketLikeCpp::MapBroadcast {
                            map_id,
                            instance_id,
                            bytes,
                        });
                    }
                }
                ScriptCommandLikeCpp::CloseGossip => {
                    execute_script_close_gossip_like_cpp(source_guid, &mut queued_packets);
                }
                ScriptCommandLikeCpp::Movement => {
                    execute_script_movement_like_cpp(catalogs, map_entry, source_guid, step);
                }
                ScriptCommandLikeCpp::QuestExplored => {
                    execute_script_quest_explored_like_cpp(
                        catalogs,
                        map_entry,
                        source_guid,
                        target_guid,
                        step,
                        &mut queued_packets,
                    );
                }
                ScriptCommandLikeCpp::CreateItem => {
                    execute_script_create_item_like_cpp(
                        catalogs,
                        map_entry,
                        source_guid,
                        target_guid,
                        step,
                        &mut queued_packets,
                    );
                }
                ScriptCommandLikeCpp::FieldSetDeprecated
                | ScriptCommandLikeCpp::FlagSetDeprecated
                | ScriptCommandLikeCpp::FlagRemoveDeprecated => {}
            }
        }
        if !pending_casts.is_empty() {
            executed_casts.extend(execute_smart_pending_casts_like_cpp(
                &mut map_guard,
                &pending_casts,
                catalogs.spell_store.as_deref(),
                catalogs.spell_duration_store.as_deref(),
                catalogs.difficulty_store.as_deref(),
            ));
        }
    }

    // Enqueue `SCRIPT_COMMAND_CALLSCRIPT_TO_UNIT` steps strictly after dropping `MapManager`.
    if !chained_scheduled.is_empty()
        && let Ok(mut guard) = EVENT_SCRIPT_SCHEDULE_LIKE_CPP.lock()
    {
        for item in chained_scheduled {
            if guard.len() >= MAX_SCHEDULED_EVENT_SCRIPT_STEPS_LIKE_CPP {
                break;
            }
            guard.push(item);
        }
    }

    for pkt in queued_packets {
        match pkt {
            QueuedEventScriptPacketLikeCpp::MapBroadcast {
                map_id,
                instance_id,
                bytes,
            } => {
                for r in recipients {
                    if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            recipient_guid: r.guid,
                            registration: r.registration,
                            packet_bytes: bytes.clone(),
                            realm: false,
                        });
                    }
                }
            }
            QueuedEventScriptPacketLikeCpp::SinglePlayer {
                player_guid,
                bytes,
                realm,
            } => {
                if let Some(r) = recipients
                    .iter()
                    .find(|r| r.is_in_world && r.guid == player_guid)
                {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: r.guid,
                        registration: r.registration,
                        packet_bytes: bytes,
                        realm,
                    });
                }
            }
        }
    }
}
