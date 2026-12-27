// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.119 `SceneScript` and `SmartScene` runtime dispatch
//! (`SceneMgr.cpp:42-161`, `ScriptMgr.cpp:2292-2326`, `SmartAI.cpp:1160-1192`, `L7` / `L20` / `#48`).
//!
//! Lock discipline: never holds `SceneScriptRegistryLikeCpp` and `MapManager` at the same time,
//! and emits all packets strictly after releasing every lock.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use wow_ai::{
    SmartActionOutput, SmartEventContext, SmartEventType, SmartScriptRuntime, SmartScriptStore,
    SmartScriptType,
};
use wow_core::ObjectGuid;
use wow_data::{
    Db2IdStore, PhaseGroupStore, PhaseStore, SceneTemplateStoreLikeCpp, ScriptIdLikeCpp,
    ScriptNameInternerLikeCpp,
};
use wow_entities::{DelayedPlaySceneLikeCpp, SCENE_FLAG_IGNORE_TRANSPORT_LIKE_CPP};
use wow_packet::packets::misc::{PlaySound, TriggerCinematic, TriggerMovie};
use wow_packet::packets::world_services::{CancelScene, PlayScene};

use crate::phasing::{
    add_object_phase_like_cpp, phase_shift_change_for_player_like_cpp, remove_phase_like_cpp,
};
use crate::session::mailbox::{RefreshVisibleWorldCreaturesLikeCppCommand, SessionCommand};
use crate::session::{SessionCatalogs, SessionCore};

/// Queue coalesced `RefreshVisibleWorldCreaturesLikeCpp` commands for every player on
/// `core`'s current `(map_id, instance_id)` strictly after releasing `MapManager`.
fn request_scene_phase_visibility_refresh_like_cpp(core: &SessionCore) {
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    let mut targets: Vec<ObjectGuid> = core
        .canonical_map_manager
        .as_ref()
        .and_then(|mgr| mgr.lock().ok())
        .and_then(|mgr| {
            mgr.find_map(u32::from(map_id), instance_id)
                .map(|m| m.map().map_reference_order_like_cpp().to_vec())
        })
        .unwrap_or_default();
    if let Some(self_guid) = core.player_guid()
        && !targets.contains(&self_guid)
    {
        targets.push(self_guid);
    }
    for target_guid in targets {
        core.try_send_connected_player_command_like_cpp(
            target_guid,
            SessionCommand::RefreshVisibleWorldCreaturesLikeCpp(
                RefreshVisibleWorldCreaturesLikeCppCommand {
                    map_id,
                    instance_id,
                },
            ),
        );
    }
}

/// C++ `SceneScript` lifecycle callback kinds (`ScriptMgr.h:938-958`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneScriptEventKindLikeCpp {
    Start,
    Trigger,
    Cancel,
    Complete,
}

impl SceneScriptEventKindLikeCpp {
    #[must_use]
    pub const fn smart_event_type_like_cpp(self) -> SmartEventType {
        match self {
            Self::Start => SmartEventType::SceneStart,
            Self::Trigger => SmartEventType::SceneTrigger,
            Self::Cancel => SmartEventType::SceneCancel,
            Self::Complete => SmartEventType::SceneComplete,
        }
    }
}

/// Immutable scene snapshot passed to `SceneScript` / `SmartScene` callbacks
/// (copied before `RemoveSceneInstanceId` on Cancel/Complete per `SceneMgr.cpp:121, 145`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneScriptEventLikeCpp {
    pub kind: SceneScriptEventKindLikeCpp,
    pub player_guid: ObjectGuid,
    pub scene_instance_id: u32,
    pub scene_id: u32,
    pub scene_package_id: u32,
    pub playback_flags: u32,
    pub encrypted: bool,
    pub script_id: u32,
    pub trigger_name: Option<String>,
}

/// Borrowed catalog references required by [`dispatch_scene_script_event_like_cpp`].
#[derive(Clone, Copy, Default)]
pub struct SceneScriptCatalogViewLikeCpp<'a> {
    pub script_name_interner: Option<&'a ScriptNameInternerLikeCpp>,
    pub scene_template_store: Option<&'a SceneTemplateStoreLikeCpp>,
    pub scene_script_package_store: Option<&'a Db2IdStore>,
    pub phase_store: Option<&'a PhaseStore>,
    pub phase_group_store: Option<&'a PhaseGroupStore>,
}

impl<'a> SceneScriptCatalogViewLikeCpp<'a> {
    #[must_use]
    pub fn from_session_catalogs_like_cpp(catalogs: &'a SessionCatalogs) -> Self {
        Self {
            script_name_interner: catalogs.script_name_interner.as_deref(),
            scene_template_store: catalogs.scene_template_store.as_deref(),
            scene_script_package_store: catalogs.scene_script_package_store.as_deref(),
            phase_store: catalogs.phase_store.as_deref(),
            phase_group_store: catalogs.phase_group_store.as_deref(),
        }
    }
}

/// Summary of work performed during one [`dispatch_scene_script_event_like_cpp`] call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SceneScriptDispatchOutcomeLikeCpp {
    pub named_callbacks_invoked: usize,
    pub smart_actions_executed: usize,
    pub packets_sent: usize,
}

/// Custom C++ `SceneScript` callback signature registered by script name.
pub type SceneScriptHandlerLikeCpp =
    Arc<dyn Fn(&SessionCore, &SceneScriptEventLikeCpp) + Send + Sync>;

/// Process-wide canonical registry of named `SceneScript` callbacks and the loaded
/// `SmartScriptStore` used by C++ `class SmartScene : public SceneScript("SmartScene")`
/// (`SmartAI.cpp:1160-1192`).
#[derive(Default)]
pub struct SceneScriptRegistryLikeCpp {
    smart_scripts: RwLock<Option<Arc<SmartScriptStore>>>,
    named_handlers: RwLock<HashMap<String, SceneScriptHandlerLikeCpp>>,
}

static GLOBAL_SCENE_SCRIPT_REGISTRY: LazyLock<SceneScriptRegistryLikeCpp> =
    LazyLock::new(SceneScriptRegistryLikeCpp::new);

/// Access the process-wide [`SceneScriptRegistryLikeCpp`].
#[must_use]
pub fn global_scene_script_registry_like_cpp() -> &'static SceneScriptRegistryLikeCpp {
    &GLOBAL_SCENE_SCRIPT_REGISTRY
}

impl SceneScriptRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_smart_scripts_like_cpp(&self, store: Option<Arc<SmartScriptStore>>) {
        if let Ok(mut guard) = self.smart_scripts.write() {
            *guard = store;
        }
    }

    #[must_use]
    pub fn smart_scripts_like_cpp(&self) -> Option<Arc<SmartScriptStore>> {
        self.smart_scripts.read().ok().and_then(|g| g.clone())
    }

    pub fn register_named_handler_like_cpp(
        &self,
        script_name: impl Into<String>,
        handler: SceneScriptHandlerLikeCpp,
    ) {
        if let Ok(mut guard) = self.named_handlers.write() {
            guard.insert(script_name.into(), handler);
        }
    }

    pub fn unregister_named_handler_like_cpp(&self, script_name: &str) {
        if let Ok(mut guard) = self.named_handlers.write() {
            guard.remove(script_name);
        }
    }

    #[must_use]
    pub fn handler_for_name_like_cpp(
        &self,
        script_name: &str,
    ) -> Option<SceneScriptHandlerLikeCpp> {
        self.named_handlers
            .read()
            .ok()
            .and_then(|g| g.get(script_name).cloned())
    }
}

/// Dispatch C++ `ScriptMgr::OnScene{Start,Trigger,Cancel,Complete}` (`ScriptMgr.cpp:2292-2326`)
/// and `SmartScene` (`SmartAI.cpp:1160-1192`) for `event` strictly outside `MapManager` locks.
///
/// Strict C++ `script_id` gating: returns immediately if `event.script_id == 0` or no
/// `ScriptNameInternerLikeCpp` resolves a non-empty script name.
pub fn dispatch_scene_script_event_like_cpp(
    core: &SessionCore,
    catalogs: SceneScriptCatalogViewLikeCpp<'_>,
    registry: &SceneScriptRegistryLikeCpp,
    event: &SceneScriptEventLikeCpp,
) -> SceneScriptDispatchOutcomeLikeCpp {
    let mut outcome = SceneScriptDispatchOutcomeLikeCpp::default();
    if event.script_id == 0 {
        return outcome;
    }
    let Some(script_name) = catalogs
        .script_name_interner
        .map(|interner| interner.get_script_name_like_cpp(ScriptIdLikeCpp(event.script_id)))
        .filter(|name| !name.is_empty())
    else {
        return outcome;
    };

    // 1. Named `SceneScript` callback (lock released before invocation).
    if let Some(handler) = registry.handler_for_name_like_cpp(script_name) {
        handler(core, event);
        outcome.named_callbacks_invoked += 1;
    }

    // 2. Built-in `SmartScene` (`SmartAI.cpp:1160-1192`): fresh `SmartScript` over
    //    `SMART_SCRIPT_TYPE_SCENE = 10` rows for `entryOrGuid == scene_id`.
    if script_name == "SmartScene"
        && event.scene_id != 0
        && let Some(smart_store) = registry.smart_scripts_like_cpp()
    {
        let rows = smart_store.get_script(i64::from(event.scene_id), SmartScriptType::Scene);
        if !rows.is_empty() {
            let seed = u64::from(event.scene_id).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ u64::from(event.scene_instance_id);
            let mut runtime = SmartScriptRuntime::new(rows, seed);
            let ctx = SmartEventContext {
                invoker: Some(event.player_guid),
                string_param: event.trigger_name.clone(),
                is_player_invoker: true,
                ..Default::default()
            };
            let actions = runtime.process_events_for(
                event.kind.smart_event_type_like_cpp(),
                &ctx,
                Some(smart_store.as_ref()),
            );
            execute_smart_scene_player_actions_like_cpp(
                core,
                catalogs,
                event,
                &actions,
                &mut outcome,
            );
        }
    }

    outcome
}

fn execute_smart_scene_player_actions_like_cpp(
    core: &SessionCore,
    catalogs: SceneScriptCatalogViewLikeCpp<'_>,
    event: &SceneScriptEventLikeCpp,
    actions: &[SmartActionOutput],
    outcome: &mut SceneScriptDispatchOutcomeLikeCpp,
) {
    let publication = core.packet_publication_access_like_cpp();
    let is_in_world = core.state == crate::session::SessionState::LoggedIn;
    for action in actions {
        match action {
            SmartActionOutput::PlaySound { sound_id, .. } if *sound_id > 0 => {
                publication.send_packet(&PlaySound {
                    sound_kit_id: *sound_id as i32,
                    source_object_guid: event.player_guid,
                    broadcast_text_id: 0,
                });
                outcome.smart_actions_executed += 1;
                outcome.packets_sent += 1;
            }
            SmartActionOutput::PlayCinematic { cinematic_id, .. } if *cinematic_id > 0 => {
                publication.send_packet(&TriggerCinematic {
                    cinematic_id: *cinematic_id,
                    conversation_guid: ObjectGuid::EMPTY,
                });
                outcome.smart_actions_executed += 1;
                outcome.packets_sent += 1;
            }
            SmartActionOutput::PlayMovie { movie_id, .. } if *movie_id > 0 => {
                publication.send_packet(&TriggerMovie {
                    movie_id: *movie_id,
                });
                outcome.smart_actions_executed += 1;
                outcome.packets_sent += 1;
            }
            SmartActionOutput::ScenePlay { scene_id, .. } if *scene_id > 0 => {
                let (Some(templates), Some(packages)) = (
                    catalogs.scene_template_store,
                    catalogs.scene_script_package_store,
                ) else {
                    continue;
                };
                let Some(tpl) = templates.get_scene_template_like_cpp(*scene_id) else {
                    continue;
                };
                if !packages.contains(tpl.scene_package_id) {
                    continue;
                }
                let allocated = core.with_owned_player_mut_like_cpp(|player| {
                    let pos = player.unit().world().position();
                    let on_vehicle_unit = player.unit().subsystems().vehicle.vehicle_guid.is_some();
                    let gs = player.gameplay_state_mut();
                    let on_vehicle = on_vehicle_unit
                        || gs.vehicle_seat_flags.is_some()
                        || gs.vehicle_seat_id.is_some()
                        || gs
                            .transport
                            .as_ref()
                            .is_some_and(|t| t.vehicle_id.is_some());
                    let ignore_transport =
                        (tpl.playback_flags & SCENE_FLAG_IGNORE_TRANSPORT_LIKE_CPP) != 0;
                    let transport_guid = if on_vehicle || ignore_transport {
                        ObjectGuid::EMPTY
                    } else {
                        gs.transport.as_ref().map_or(ObjectGuid::EMPTY, |t| t.guid)
                    };
                    let location = [pos.x, pos.y, pos.z, pos.orientation];
                    let inst_id = gs.scenes.allocate_template_like_cpp(
                        tpl.scene_id,
                        tpl.playback_flags,
                        tpl.scene_package_id,
                        tpl.encrypted,
                        tpl.script_id.0,
                    );
                    if !is_in_world {
                        gs.scenes.push_delayed_like_cpp(DelayedPlaySceneLikeCpp {
                            scene_id: tpl.scene_id,
                            playback_flags: tpl.playback_flags,
                            scene_instance_id: inst_id,
                            scene_script_package_id: tpl.scene_package_id,
                            transport_guid,
                            location,
                            encrypted: tpl.encrypted,
                        });
                    }
                    (inst_id, location, transport_guid)
                });
                if let Some((scene_instance_id, location, transport_guid)) = allocated {
                    outcome.smart_actions_executed += 1;
                    if is_in_world {
                        publication.send_packet(&PlayScene {
                            scene_id: tpl.scene_id as i32,
                            playback_flags: tpl.playback_flags,
                            scene_instance_id,
                            scene_script_package_id: tpl.scene_package_id as i32,
                            transport_guid,
                            location,
                            encrypted: tpl.encrypted,
                        });
                        outcome.packets_sent += 1;
                    }
                }
            }
            SmartActionOutput::SceneCancel { scene_id, .. } if *scene_id > 0 => {
                let removed = core
                    .with_owned_player_mut_like_cpp(|player| {
                        player
                            .gameplay_state_mut()
                            .scenes
                            .cancel_by_scene_id_like_cpp(*scene_id)
                    })
                    .unwrap_or_default();
                if !removed.is_empty() {
                    outcome.smart_actions_executed += 1;
                    if is_in_world {
                        for inst_id in removed {
                            publication.send_packet(&CancelScene {
                                scene_instance_id: inst_id as i32,
                            });
                            outcome.packets_sent += 1;
                        }
                    }
                }
            }
            SmartActionOutput::SetIngamePhaseId {
                phase_id, apply, ..
            } if *phase_id > 0 => {
                let Some(phase_store) = catalogs.phase_store else {
                    continue;
                };
                let phase_pkt = core
                    .with_owned_player_mut_like_cpp(|player| {
                        let changed = if *apply {
                            add_object_phase_like_cpp(
                                player.unit_mut().world_mut(),
                                phase_store,
                                *phase_id,
                                true,
                            )
                            .changed
                        } else {
                            remove_phase_like_cpp(player.unit_mut().world_mut(), *phase_id, true)
                                .changed
                        };
                        changed.then(|| {
                            phase_shift_change_for_player_like_cpp(
                                player.guid(),
                                player.unit().world().phase_shift(),
                            )
                            .ok()
                        })
                    })
                    .flatten()
                    .flatten();
                if let Some(pkt) = phase_pkt {
                    publication.send_packet(&pkt);
                    request_scene_phase_visibility_refresh_like_cpp(core);
                    outcome.smart_actions_executed += 1;
                    outcome.packets_sent += 1;
                }
            }
            SmartActionOutput::SetIngamePhaseGroup {
                phase_group_id,
                apply,
                ..
            } if *phase_group_id > 0 => {
                let (Some(phase_store), Some(phase_group_store)) =
                    (catalogs.phase_store, catalogs.phase_group_store)
                else {
                    continue;
                };
                let Some(phase_ids) = phase_group_store.phases_for_group(*phase_group_id) else {
                    continue;
                };
                if phase_ids.is_empty() {
                    continue;
                }
                let phase_pkt = core
                    .with_owned_player_mut_like_cpp(|player| {
                        let mut changed = false;
                        for &pid in phase_ids {
                            if *apply {
                                changed |= add_object_phase_like_cpp(
                                    player.unit_mut().world_mut(),
                                    phase_store,
                                    pid,
                                    true,
                                )
                                .changed;
                            } else {
                                changed |=
                                    remove_phase_like_cpp(player.unit_mut().world_mut(), pid, true)
                                        .changed;
                            }
                        }
                        changed.then(|| {
                            phase_shift_change_for_player_like_cpp(
                                player.guid(),
                                player.unit().world().phase_shift(),
                            )
                            .ok()
                        })
                    })
                    .flatten()
                    .flatten();
                if let Some(pkt) = phase_pkt {
                    publication.send_packet(&pkt);
                    request_scene_phase_visibility_refresh_like_cpp(core);
                    outcome.smart_actions_executed += 1;
                    outcome.packets_sent += 1;
                }
            }
            SmartActionOutput::CallAreaExploredOrEventHappens { quest_id, .. } if *quest_id > 0 => {
                let updated = core
                    .with_owned_player_mut_like_cpp(|player| {
                        if let Some(slot) = player
                            .gameplay_state_mut()
                            .quests
                            .status_mut_like_cpp(*quest_id)
                        {
                            slot.status = 1; // QUEST_STATUS_COMPLETE
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if updated {
                    outcome.smart_actions_executed += 1;
                }
            }
            SmartActionOutput::FailQuest { quest_id, .. } if *quest_id > 0 => {
                let updated = core
                    .with_owned_player_mut_like_cpp(|player| {
                        if let Some(slot) = player
                            .gameplay_state_mut()
                            .quests
                            .status_mut_like_cpp(*quest_id)
                        {
                            slot.status = 5; // QUEST_STATUS_FAILED
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if updated {
                    outcome.smart_actions_executed += 1;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use wow_ai::SmartScriptHolder;

    #[test]
    fn scene_script_registry_dispatches_smart_scene_and_named_handlers_with_strict_script_id_gate()
    {
        let mut interner = ScriptNameInternerLikeCpp::new();
        let smart_sid = interner.get_script_id_like_cpp("SmartScene".to_string(), true);
        let custom_sid =
            interner.get_script_id_like_cpp("scene_deathwing_simulator".to_string(), true);

        // Build SmartScene rows for scene_id 555:
        // - SceneStart (78) -> PlaySound (4, param1 = 12_345)
        // - SceneTrigger (79, param_string = "BURN") -> PlayMovie (112, param1 = 99)
        // - SceneComplete (81) -> PlayCinematic (111? No, 108=PlayCinematic? use raw SmartActionType values)
        let mk_row = |id: u32, ev: u8, ev_str: &str, act: u8, p1: u32| {
            SmartScriptHolder::from_raw_columns(
                555,
                SmartScriptType::Scene as u8,
                id,
                0,
                Vec::new(),
                ev,
                0,
                100,
                0,
                [0; 5],
                ev_str.to_string(),
                act,
                [p1, 0, 0, 0, 0, 0, 0],
                7, // SMART_TARGET_ACTION_INVOKER
                [0; 4],
                0.0,
                0.0,
                0.0,
                0.0,
            )
            .expect("valid SmartScene row")
        };
        let store = Arc::new(SmartScriptStore::from_rows(vec![
            mk_row(
                0,
                SmartEventType::SceneStart as u8,
                "",
                wow_ai::SmartActionType::Sound as u8,
                12_345,
            ),
            mk_row(
                1,
                SmartEventType::SceneTrigger as u8,
                "BURN",
                wow_ai::SmartActionType::PlayMovie as u8,
                99,
            ),
        ]));

        let reg = SceneScriptRegistryLikeCpp::new();
        reg.set_smart_scripts_like_cpp(Some(store));
        let custom_hits = Arc::new(AtomicUsize::new(0));
        let custom_hits_cb = Arc::clone(&custom_hits);
        reg.register_named_handler_like_cpp(
            "scene_deathwing_simulator",
            Arc::new(move |_, ev| {
                if ev.trigger_name.as_deref() == Some("BURN PLAYER") {
                    custom_hits_cb.fetch_add(1, Ordering::SeqCst);
                }
            }),
        );

        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let (send_tx, send_rx) = flume::unbounded();
        let (cmd_tx, cmd_rx) = flume::bounded(8);
        let core = SessionCore::new_for_world_session_like_cpp(
            1,
            "SceneScriptTest".into(),
            0,
            2,
            2,
            54261,
            "enUS".into(),
            cmd_tx,
            cmd_rx,
            wow_session::SessionConnection::new(send_tx, pkt_rx),
            Vec::new(),
        );
        let p_guid = ObjectGuid::create_player(1, 555);
        let catalogs = SceneScriptCatalogViewLikeCpp {
            script_name_interner: Some(&interner),
            ..Default::default()
        };

        // script_id == 0 is strictly gated out (zero packets, zero callbacks).
        let zero_out = dispatch_scene_script_event_like_cpp(
            &core,
            catalogs,
            &reg,
            &SceneScriptEventLikeCpp {
                kind: SceneScriptEventKindLikeCpp::Start,
                player_guid: p_guid,
                scene_instance_id: 1,
                scene_id: 555,
                scene_package_id: 901,
                playback_flags: 0,
                encrypted: false,
                script_id: 0,
                trigger_name: None,
            },
        );
        assert_eq!(zero_out, SceneScriptDispatchOutcomeLikeCpp::default());
        assert!(send_rx.try_recv().is_err());

        // SmartScene Start -> PlaySound(12_345).
        let start_out = dispatch_scene_script_event_like_cpp(
            &core,
            catalogs,
            &reg,
            &SceneScriptEventLikeCpp {
                kind: SceneScriptEventKindLikeCpp::Start,
                player_guid: p_guid,
                scene_instance_id: 1,
                scene_id: 555,
                scene_package_id: 901,
                playback_flags: 0,
                encrypted: false,
                script_id: smart_sid.0,
                trigger_name: None,
            },
        );
        assert_eq!(start_out.smart_actions_executed, 1);
        assert_eq!(start_out.packets_sent, 1);
        let raw_sound = send_rx.try_recv().expect("PlaySound packet");
        assert_eq!(
            u16::from_le_bytes([raw_sound[0], raw_sound[1]]),
            wow_constants::ServerOpcodes::PlaySound as u16
        );

        // SmartScene Trigger with non-matching string does nothing; matching "BURN" emits TriggerMovie.
        let miss_out = dispatch_scene_script_event_like_cpp(
            &core,
            catalogs,
            &reg,
            &SceneScriptEventLikeCpp {
                kind: SceneScriptEventKindLikeCpp::Trigger,
                player_guid: p_guid,
                scene_instance_id: 1,
                scene_id: 555,
                scene_package_id: 901,
                playback_flags: 0,
                encrypted: false,
                script_id: smart_sid.0,
                trigger_name: Some("OTHER".to_string()),
            },
        );
        assert_eq!(miss_out.smart_actions_executed, 0);
        assert!(send_rx.try_recv().is_err());

        let hit_out = dispatch_scene_script_event_like_cpp(
            &core,
            catalogs,
            &reg,
            &SceneScriptEventLikeCpp {
                kind: SceneScriptEventKindLikeCpp::Trigger,
                player_guid: p_guid,
                scene_instance_id: 1,
                scene_id: 555,
                scene_package_id: 901,
                playback_flags: 0,
                encrypted: false,
                script_id: smart_sid.0,
                trigger_name: Some("BURN".to_string()),
            },
        );
        assert_eq!(hit_out.smart_actions_executed, 1);
        let raw_movie = send_rx.try_recv().expect("TriggerMovie packet");
        assert_eq!(
            u16::from_le_bytes([raw_movie[0], raw_movie[1]]),
            wow_constants::ServerOpcodes::TriggerMovie as u16
        );

        // Custom named SceneScript handler runs for matching script_id.
        let custom_out = dispatch_scene_script_event_like_cpp(
            &core,
            catalogs,
            &reg,
            &SceneScriptEventLikeCpp {
                kind: SceneScriptEventKindLikeCpp::Trigger,
                player_guid: p_guid,
                scene_instance_id: 2,
                scene_id: 777,
                scene_package_id: 902,
                playback_flags: 0,
                encrypted: false,
                script_id: custom_sid.0,
                trigger_name: Some("BURN PLAYER".to_string()),
            },
        );
        assert_eq!(custom_out.named_callbacks_invoked, 1);
        assert_eq!(custom_hits.load(Ordering::SeqCst), 1);
    }
}
