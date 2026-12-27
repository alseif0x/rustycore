// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI executors for `SMART_ACTION_CREATE_CONVERSATION` (`143`) and
//! `SMART_ACTION_BECOME_PERSONAL_CLONE_FOR_PLAYER` (`149`) (`L7` / `#48`).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `AI/SmartScripts/SmartScript.cpp:2389-2406, 2469-2495, 4180-4215`
//! - `Entities/Conversation/Conversation.cpp:109-265`
//! - `Entities/Object/Object.cpp:2050-2065` (`WorldObject::SummonPersonalClone`)
//! - `Entities/Creature/TemporarySummon.cpp:285-313` (`UpdateObjectVisibilityOnDestroy`)

use std::sync::atomic::{AtomicI64, Ordering};

use wow_ai::{SmartTargetSpec, SmartTargetType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP, ConversationActorDataLikeCpp,
};
use wow_entities::{
    Conversation, ConversationActorType, ConversationLine, MapObjectRecord,
    SmoothPhasingInfoLikeCpp,
};
use wow_map::MapManager;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::smart_script_follow_and_scenes::resolve_non_none_targets;
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
};

/// Non-colliding counter range for runtime SmartAI conversations.
static SMART_CONVERSATION_COUNTER: AtomicI64 = AtomicI64::new(0x5000_0000);

const TOTAL_LOCALES_LIKE_CPP: usize = 12;
const LOCALE_NONE_LIKE_CPP: usize = 9;

fn next_smart_conversation_low_guid() -> i64 {
    SMART_CONVERSATION_COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// C++ `SMART_ACTION_CREATE_CONVERSATION` (`143`, `SmartScript.cpp:2389-2406`,
/// `Conversation.cpp:154-245`). Evaluates `CONDITION_SOURCE_TYPE_CONVERSATION_LINE` (`29`) via
/// `is_conversation_line_condition_met_for_player_with_extras_like_cpp` and queues
/// `ScriptMgr::OnConversationCreate`/`OnConversationStart` events for lock-free dispatch after
/// dropping `MapManager`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_create_conversation_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    conversation_id: u32,
    target: &SmartTargetSpec,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(store) = catalogs.conversations.as_deref() else {
        return;
    };
    let Some(tpl) = store.get_template(conversation_id) else {
        return;
    };
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let targets = resolve_non_none_targets(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    let mut created_any = false;
    for target_guid in targets {
        if !target_guid.is_player() {
            continue;
        }
        let Some((player_pos, player_phase)) =
            map_entry.map().get_typed_player(target_guid).map(|p| {
                (
                    p.unit().world().position(),
                    p.unit().world().phase_shift().clone(),
                )
            })
        else {
            continue;
        };
        let low_guid = next_smart_conversation_low_guid();
        let conv_guid = ObjectGuid::create_world_object(
            HighGuid::Conversation,
            0,
            target_guid.realm_id(),
            map_id,
            0,
            conversation_id,
            low_guid,
        );
        let mut conv = Conversation::new();
        conv.set_creator_guid(target_guid);
        conv.set_private_object_owner(target_guid);
        if conv
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .is_err()
        {
            continue;
        }
        conv.world_mut().relocate(player_pos);
        conv.relocate_stationary_position(player_pos);
        conv.world_mut().object_mut().create(conv_guid);
        *conv.world_mut().phase_shift_mut() = player_phase;
        conv.world_mut().object_mut().set_entry(conversation_id);
        conv.world_mut().object_mut().set_scale(1.0);
        conv.set_texture_kit_id(tpl.texture_kit_id);

        for actor in &tpl.actors {
            let idx = actor.index as usize;
            match actor.data {
                ConversationActorDataLikeCpp::WorldObject { spawn_id } => {
                    let mut best_fit = None;
                    for c_guid in map_entry
                        .map()
                        .creature_spawn_id_store_guids_like_cpp(spawn_id)
                    {
                        if let Some(creature) = map_entry.map().get_typed_creature(c_guid) {
                            best_fit = Some(c_guid);
                            if creature
                                .unit()
                                .world()
                                .phase_shift()
                                .personal_guid_like_cpp()
                                == target_guid
                            {
                                break;
                            }
                        }
                    }
                    if let Some(actor_guid) = best_fit {
                        conv.add_actor_world_object(actor.id, idx, actor_guid);
                    }
                }
                ConversationActorDataLikeCpp::NoObject {
                    creature_id,
                    creature_display_info_id,
                } => {
                    conv.add_actor_creature(
                        actor.id,
                        idx,
                        ConversationActorType::WorldObject,
                        creature_id,
                        creature_display_info_id,
                    );
                }
                ConversationActorDataLikeCpp::ActivePlayer => {
                    conv.add_actor_world_object(
                        actor.id,
                        idx,
                        ObjectGuid::create_player(target_guid.realm_id(), -1),
                    );
                }
                ConversationActorDataLikeCpp::TalkingHead {
                    creature_id,
                    creature_display_info_id,
                } => {
                    conv.add_actor_creature(
                        actor.id,
                        idx,
                        ConversationActorType::TalkingHead,
                        creature_id,
                        creature_display_info_id,
                    );
                }
            }
        }

        let creator_player = map_entry.map().get_typed_player(target_guid);
        let creator_pet_type = creator_player
            .and_then(|p| p.gameplay_state().pet_guid)
            .and_then(|pet_guid| map_entry.map().get_typed_pet(pet_guid))
            .map(|pet| pet.pet_type() as u32);
        let creator_recipient = recipients.iter().find(|r| r.guid == target_guid);
        let battle_pet_counts: Vec<(u32, u32)> = creator_recipient
            .filter(|r| r.battlenet_account_id != 0)
            .and_then(|r| {
                catalogs.battle_pet_account_registry.as_deref().map(|reg| {
                    reg.battle_pet_counts_snapshot_like_cpp(
                        r.battlenet_account_id,
                        Some(target_guid),
                    )
                })
            })
            .unwrap_or_default();
        let line_extras = wow_world_core::session::ConversationLineConditionExtrasLikeCpp {
            can_be_game_master: creator_recipient.is_some_and(|r| r.can_be_game_master),
            active_expansion: creator_recipient
                .map_or(catalogs.server_expansion, |r| r.active_expansion),
            server_expansion: catalogs.server_expansion,
            battle_pet_counts: &battle_pet_counts,
            faction_store: catalogs.faction_store.as_deref(),
            player_condition_store: catalogs.player_condition_store.as_deref(),
        };
        let mut last_end = [0i32; TOTAL_LOCALES_LIKE_CPP];
        let mut lines = Vec::with_capacity(tpl.lines.len());
        for line in &tpl.lines {
            let Some(db2) = store.get_db2_line(line.id) else {
                continue;
            };
            // C++ `Conversation::Create` (`Conversation.cpp:182-185`).
            if !creator_player.is_some_and(|p| {
                wow_world_core::session::is_conversation_line_condition_met_for_player_with_extras_like_cpp(
                    catalogs.condition_store.as_deref(),
                    catalogs.area_table_store.as_deref(),
                    catalogs.quest_store.as_deref(),
                    line.id,
                    p,
                    creator_pet_type,
                    line_extras,
                )
            }) {
                continue;
            }
            let mut start_default = 0u32;
            for (locale, slot_end) in last_end.iter_mut().enumerate() {
                if locale == LOCALE_NONE_LIKE_CPP {
                    continue;
                }
                conv.set_line_start_time(locale as u8, line.id as i32, *slot_end);
                if locale == 0 {
                    start_default = (*slot_end).max(0) as u32;
                }
                *slot_end = slot_end.saturating_add(db2.additional_duration_ms);
            }
            lines.push(ConversationLine {
                conversation_line_id: line.id as i32,
                start_time: start_default,
                ui_camera_id: line.ui_camera_id as i32,
                actor_index: line.actor_idx,
                flags: line.flags,
            });
        }
        for (locale, &end_ms) in last_end.iter().enumerate() {
            conv.set_last_line_end_time_for_locale(locale, end_ms);
        }
        conv.set_lines(lines);
        conv.finalize_duration_from_last_line_end_times();
        conv.set_script_name(tpl.script_name.clone());

        let conv_guid = conv.world().object().guid();
        if !tpl.script_name.is_empty() {
            // C++ `ScriptMgr::OnConversationCreate` (`Conversation.cpp:215`): queued for
            // lock-free dispatch strictly after dropping `MapManager`.
            summary.pending_conversation_script_events.push(
                wow_world_core::session::ConversationScriptEventLikeCpp {
                    kind: wow_world_core::session::ConversationScriptEventKindLikeCpp::Create,
                    script_name: tpl.script_name.clone(),
                    conversation_guid: conv_guid,
                    conversation_id,
                    map_id,
                    instance_id,
                    actor_guid: Some(target_guid),
                    line_id: None,
                },
            );
        }

        if tpl.flags & CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP == 0 {
            let missing = conv.data().lines.iter().any(|line| {
                conv.data()
                    .actors
                    .get(usize::from(line.actor_index))
                    .is_none_or(|a| a.creature_id == 0 && a.actor_guid.is_empty())
            });
            if missing {
                continue;
            }
        }

        let Ok(record) = MapObjectRecord::new_conversation(conv) else {
            continue;
        };
        if map_entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(record)
            .is_ok()
        {
            created_any = true;
            summary.state_mutations += 1;
            if !tpl.script_name.is_empty() {
                // C++ `ScriptMgr::OnConversationStart` (`Conversation.cpp:243`): fired after
                // `AddToMap` succeeds, strictly outside `MapManager`.
                summary.pending_conversation_script_events.push(
                    wow_world_core::session::ConversationScriptEventLikeCpp {
                        kind: wow_world_core::session::ConversationScriptEventKindLikeCpp::Start,
                        script_name: tpl.script_name.clone(),
                        conversation_guid: conv_guid,
                        conversation_id,
                        map_id,
                        instance_id,
                        actor_guid: Some(target_guid),
                        line_id: None,
                    },
                );
            }
        }
    }
    if created_any {
        summary.mark_visibility_dirty_like_cpp(map_id, instance_id);
    }
}

/// C++ `SMART_ACTION_BECOME_PERSONAL_CLONE_FOR_PLAYER` (`149`, `SmartScript.cpp:2469-2495`,
/// `Object.cpp:2050-2065`): forwards explicit `TempSummonType` (`1..=8`) and raw `duration_ms`
/// into `summon_temporary_creature_with_type_like_cpp`; per-viewer `SmoothPhasing` wire payload
/// (bit 13 + 3 bits + optional `PackedGuid`) is emitted in `write_creature_create_block`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_become_personal_clone_for_player_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    summon_type: u32,
    duration_ms: u32,
    entry_or_guid: i64,
    event_id: u32,
    target: &SmartTargetSpec,
    position: Position,
    invoker: Option<ObjectGuid>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(resolved_type) = wow_entities::temp_summon_type_from_u32_like_cpp(summon_type) else {
        return;
    };
    let (original_entry, original_spawn_id, player_targets, spawn_pos) = {
        let Some(map_entry) = map_guard.find_map(u32::from(map_id), instance_id) else {
            return;
        };
        let Some(orig) = map_entry.map().get_typed_creature(guid) else {
            return;
        };
        let entry = orig.entry();
        let spawn_id = orig.spawn_id();
        if target.target_type == SmartTargetType::Position {
            let players: Vec<ObjectGuid> = invoker.filter(|g| g.is_player()).into_iter().collect();
            (entry, spawn_id, players, Some(position))
        } else {
            let players: Vec<ObjectGuid> = resolve_non_none_targets(
                map_entry.map(),
                guid,
                map_id,
                instance_id,
                target,
                recipients,
            )
            .into_iter()
            .filter(|g| g.is_player())
            .collect();
            (entry, spawn_id, players, None)
        }
    };
    if player_targets.is_empty() {
        return;
    }
    let has_smart_ai = state.get(map_id, instance_id, guid).is_some()
        || !catalogs
            .smart_scripts
            .get_script_for_creature(original_entry, original_spawn_id)
            .is_empty();
    let mut spawned_any = false;
    for player_guid in player_targets {
        let Some(clone_guid) =
            crate::smart_script_summon::summon_temporary_creature_with_type_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                original_entry,
                spawn_pos,
                resolved_type,
                duration_ms,
                false,
                None,
                catalogs.summon_templates.as_ref(),
            )
        else {
            continue;
        };
        if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(clone_guid, |clone| {
                    clone
                        .unit_mut()
                        .set_private_object_owner_like_cpp(player_guid);
                    clone
                        .unit_mut()
                        .world_mut()
                        .get_or_create_smooth_phasing_like_cpp()
                        .set_single_info_like_cpp(SmoothPhasingInfoLikeCpp {
                            replace_object: Some(guid),
                            replace_active: true,
                            stop_anim_kits: true,
                            disabled: false,
                        });
                });
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(guid, |orig| {
                    orig.unit_mut()
                        .world_mut()
                        .get_or_create_smooth_phasing_like_cpp()
                        .set_viewer_dependent_info_like_cpp(
                            player_guid,
                            SmoothPhasingInfoLikeCpp {
                                replace_object: Some(clone_guid),
                                replace_active: true,
                                stop_anim_kits: true,
                                disabled: false,
                            },
                        );
                });
        }
        state.insert_personal_clone(map_id, instance_id, clone_guid, guid, player_guid);
        if has_smart_ai {
            // Preserve C++ union alias (`SmartScript.cpp:4206-4211`): `SetTimedActionList`
            // reads `timedActionList.timerType`, aliasing `becomePersonalClone.duration`.
            state.start_clone_timed_action_list_like_cpp(
                (map_id, instance_id, clone_guid),
                original_entry,
                entry_or_guid,
                event_id.saturating_add(1),
                duration_ms,
                Some(player_guid),
                &catalogs.smart_scripts,
            );
        }
        spawned_any = true;
        summary.state_mutations += 1;
    }
    if spawned_any {
        summary.mark_visibility_dirty_like_cpp(map_id, instance_id);
    }
}

/// Clear `SmoothPhasing` viewer-dependent replacement on original creatures whose personal clone
/// has been removed from its map (`TemporarySummon.cpp:285-313`), and mark visibility dirty.
pub(crate) fn reconcile_removed_personal_clones_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let tracked = state.personal_clone_entries();
    for ((map_id, instance_id, clone_guid), (original_guid, owner_guid)) in tracked {
        let still_in_world = map_guard
            .find_map(u32::from(map_id), instance_id)
            .and_then(|m| m.map().get_typed_creature(clone_guid))
            .is_some_and(|c| c.unit().world().object().is_in_world());
        if still_in_world {
            continue;
        }
        state.remove_personal_clone(map_id, instance_id, clone_guid);
        state.remove(map_id, instance_id, clone_guid);
        if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(original_guid, |orig| {
                    if let Some(sp) = orig.unit_mut().world_mut().smooth_phasing_mut_like_cpp() {
                        sp.clear_viewer_dependent_info_like_cpp(owner_guid);
                    }
                });
        }
        summary.mark_visibility_dirty_like_cpp(map_id, instance_id);
    }
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_conversations_and_clones.rs"]
mod tests;
