// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Post-session map update, delayed update, and unload methods for [`ManagedMap`].

use super::super::*;
use wow_entities::AccessorObjectKind;

impl ManagedMap {
    pub(in crate::manager) fn update_after_sessions_with_creature_owner_and_selection_like_cpp<L>(
        &mut self,
        diff_ms: u32,
        pool_update: Option<(&SpawnStore, &PoolMgrLikeCpp)>,
        load_record: Option<&mut L>,
        creature_update_owner: MapCreatureUpdateOwnerLikeCpp,
        object_update_selection: MapObjectUpdateSelectionLikeCpp,
    ) where
        L: FnMut(&mut Map, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        let nearby_object_plan = match object_update_selection {
            MapObjectUpdateSelectionLikeCpp::WholeTypedStores => None,
            MapObjectUpdateSelectionLikeCpp::NearbyCells => Some(
                self.runtime
                    .map
                    .object_update_plan_for_current_tick_like_cpp(diff_ms),
            ),
        };

        self.last_dynamic_objects_update_summary = if let Some(plan) = &nearby_object_plan {
            let guids = plan
                .update_guids
                .iter()
                .copied()
                .filter(|guid| {
                    self.runtime
                        .map
                        .map_object_record(*guid)
                        .is_some_and(|record| {
                            record.kind() == AccessorObjectKind::DynamicObject
                                && record.dynamic_object().is_some()
                        })
                })
                .collect::<Vec<_>>();
            self.runtime
                .map
                .update_dynamic_objects_for_guids_like_cpp(guids, diff_ms)
        } else {
            self.runtime.map.update_dynamic_objects_like_cpp(diff_ms)
        };
        let now_secs = game_time_now_secs_i64();
        self.last_creature_update_owner = creature_update_owner;
        // Partial C++ ObjectUpdater seam: after DynamicObject, visit only the
        // represented map-owned Creature family in this slice. Default context is
        // honest represented runtime only: no real AI/combat/threat/fanout.
        self.last_creatures_update_summary = match creature_update_owner {
            MapCreatureUpdateOwnerLikeCpp::CanonicalMap => {
                if let Some(plan) = &nearby_object_plan {
                    let guids = plan
                        .update_guids
                        .iter()
                        .copied()
                        .filter(|guid| {
                            self.runtime
                                .map
                                .map_object_record(*guid)
                                .is_some_and(|record| {
                                    matches!(
                                        record.kind(),
                                        AccessorObjectKind::Creature | AccessorObjectKind::Pet
                                    )
                                })
                        })
                        .collect::<Vec<_>>();
                    self.runtime.map.update_creatures_for_guids_like_cpp(
                        guids,
                        diff_ms,
                        now_secs,
                        |_guid, _creature| CreatureRuntimeUpdateContext::default(),
                    )
                } else {
                    self.runtime.map.update_creatures_like_cpp(
                        diff_ms,
                        now_secs,
                        |_guid, _creature| CreatureRuntimeUpdateContext::default(),
                    )
                }
            }
            MapCreatureUpdateOwnerLikeCpp::ExternalRuntime => {
                // The legacy/session owner already advances this transition.
                // Do not mutate a canonical shadow and discard its plan: that
                // would advance timers without applying the corresponding
                // C++ effects or fanout.
                CreatureUpdateSummaryLikeCpp::default()
            }
        };
        // C++ Unit::Update advances timed PvP combat references for both
        // players and creatures. The canonical map owns both sides here, so
        // expire them once per map tick and purge the reciprocal relation.
        self.last_expired_pvp_combat_refs_like_cpp = self
            .runtime
            .map
            .update_all_pvp_combat_refs_like_cpp(diff_ms);
        // Partial C++ ObjectUpdater seam: after Creature, visit represented
        // map-owned GameObject records. C++ real order is TypeContainerVisitor
        // nearby-cell/active-object traversal; this Rust insertion only adds the
        // missing family and leaves AI/go-type/per-player/packet/DB gaps open.
        self.last_game_objects_update_summary = {
            let selected_game_objects = nearby_object_plan.as_ref().map(|plan| {
                let mut selected = plan
                    .update_guids
                    .iter()
                    .copied()
                    .filter(|guid| {
                        self.runtime
                            .map
                            .map_object_record(*guid)
                            .is_some_and(|record| {
                                record.kind() == AccessorObjectKind::GameObject
                                    && record.game_object().is_some()
                            })
                    })
                    .collect::<Vec<_>>();
                for guid in self.runtime.map.acknowledged_chest_money_guids_like_cpp() {
                    if !selected.contains(&guid) {
                        selected.push(guid);
                    }
                }
                selected
            });
            match (selected_game_objects, pool_update, load_record) {
                (Some(guids), Some((spawn_store, pool_mgr)), Some(load_record)) => self
                    .runtime
                    .map
                    .update_game_objects_for_guids_with_optional_pool_update_like_cpp(
                        guids,
                        diff_ms,
                        now_secs,
                        Some((spawn_store, pool_mgr)),
                        Some(load_record),
                    ),
                (Some(guids), Some((spawn_store, pool_mgr)), None) => self
                    .runtime
                    .map
                    .update_game_objects_for_guids_with_optional_pool_update_like_cpp::<fn(
                        &mut Map,
                        SpawnObjectType,
                        SpawnId,
                    ) -> Option<LoadedGridRespawnRecordsLikeCpp>>(
                        guids,
                        diff_ms,
                        now_secs,
                        Some((spawn_store, pool_mgr)),
                        None,
                    ),
                (Some(guids), None, _) => self
                    .runtime
                    .map
                    .update_game_objects_for_guids_with_optional_pool_update_like_cpp::<fn(
                        &mut Map,
                        SpawnObjectType,
                        SpawnId,
                    ) -> Option<LoadedGridRespawnRecordsLikeCpp>>(
                        guids, diff_ms, now_secs, None, None,
                    ),
                (None, Some((spawn_store, pool_mgr)), Some(load_record)) => self
                    .runtime
                    .map
                    .update_game_objects_with_pool_update_loaded_grid_records_like_cpp(
                        diff_ms,
                        now_secs,
                        spawn_store,
                        pool_mgr,
                        load_record,
                    ),
                (None, Some((spawn_store, pool_mgr)), None) => self
                    .runtime
                    .map
                    .update_game_objects_with_pool_update_like_cpp(
                        diff_ms,
                        now_secs,
                        spawn_store,
                        pool_mgr,
                    ),
                (None, None, _) => self
                    .runtime
                    .map
                    .update_game_objects_like_cpp(diff_ms, now_secs),
            }
        };
        // Partial C++ transport seam: after the represented GameObject/ObjectUpdater
        // family and before later represented families, visit typed canonical
        // Transports. This does not reproduce exact C++ cell visitor ordering nor
        // full `_transports` runtime (AI/scripts/spline/teleport/fanout/passengers).
        let now_ms = game_time_now_ms_u64();
        self.last_transports_update_summary =
            self.runtime.map.update_transports_like_cpp(diff_ms, now_ms);
        // Partial C++ ObjectUpdater seam: after Transport, visit only the
        // represented map-owned AreaTrigger family in this slice. Other families,
        // nearby-cell traversal, player/session updates, fanout and scripts stay
        // explicit remaining gaps.
        self.last_area_triggers_update_summary = if let Some(plan) = &nearby_object_plan {
            let guids = plan
                .update_guids
                .iter()
                .copied()
                .filter(|guid| {
                    self.runtime
                        .map
                        .map_object_record(*guid)
                        .is_some_and(|record| {
                            record.kind() == AccessorObjectKind::AreaTrigger
                                && record.area_trigger().is_some()
                        })
                })
                .collect::<Vec<_>>();
            self.runtime
                .map
                .update_area_triggers_for_guids_like_cpp(guids, diff_ms)
        } else {
            self.runtime.map.update_area_triggers_like_cpp(diff_ms)
        };
        // Partial C++ ObjectUpdater seam: visit represented map-owned
        // Conversation records after AreaTrigger for this Rust slice. Exact
        // TypeContainerVisitor ordering/cell traversal, real scripts,
        // SendObjectUpdates and fanout remain explicit gaps.
        self.last_conversations_update_summary = if let Some(plan) = &nearby_object_plan {
            let guids = plan
                .update_guids
                .iter()
                .copied()
                .filter(|guid| {
                    self.runtime
                        .map
                        .map_object_record(*guid)
                        .is_some_and(|record| {
                            record.kind() == AccessorObjectKind::Conversation
                                && record.conversation().is_some()
                        })
                })
                .collect::<Vec<_>>();
            self.runtime
                .map
                .update_conversations_for_guids_like_cpp(guids, diff_ms)
        } else {
            self.runtime.map.update_conversations_like_cpp(diff_ms)
        };
        // C++ `SceneObject::Update` (`SceneObject.cpp:58-90`): live-created `SceneObject`s
        // (`196`/`197`) resolve real creator presence and linked spell-cast aura presence on
        // this map; legacy fixture-inserted `SceneObject`s keep the conservative default.
        let mut live_scene_contexts: HashMap<ObjectGuid, SceneObjectUpdateContextLikeCpp> =
            HashMap::new();
        {
            let map_ref = &self.runtime.map;
            let resolve_ctx = |scene: &wow_entities::SceneObject| {
                if !scene.enforce_live_lifecycle_like_cpp() {
                    return None;
                }
                let creator_guid = scene.owner_guid();
                let creator_unit = map_ref
                    .get_typed_player(creator_guid)
                    .map(wow_entities::Player::unit)
                    .or_else(|| {
                        map_ref
                            .get_typed_creature(creator_guid)
                            .map(wow_entities::Creature::unit)
                    })
                    .or_else(|| {
                        map_ref
                            .get_typed_pet(creator_guid)
                            .map(|pet| pet.creature().unit())
                    });
                let cast_id = scene.created_by_spell_cast();
                let linked_aura_exists = if cast_id.is_empty() {
                    true
                } else {
                    creator_unit.is_some_and(|u| {
                        let auras = &u.subsystems().auras;
                        auras.runtime_applications_like_cpp().keys().any(|&slot| {
                            auras.aura_cast_provenance_like_cpp(slot).cast_id == cast_id
                        })
                    })
                };
                Some(SceneObjectUpdateContextLikeCpp {
                    creator_exists: creator_unit.is_some(),
                    linked_aura_exists,
                })
            };
            if let Some(plan) = &nearby_object_plan {
                for &guid in &plan.update_guids {
                    if let Some(scene) = map_ref
                        .map_object_record(guid)
                        .and_then(|r| r.scene_object())
                        && let Some(ctx) = resolve_ctx(scene)
                    {
                        live_scene_contexts.insert(guid, ctx);
                    }
                }
            } else {
                for (&guid, record) in map_ref.entity_world.iter() {
                    if let Some(scene) = record.scene_object()
                        && let Some(ctx) = resolve_ctx(scene)
                    {
                        live_scene_contexts.insert(guid, ctx);
                    }
                }
            }
        }
        self.last_scene_objects_update_summary = if let Some(plan) = &nearby_object_plan {
            let guids = plan
                .update_guids
                .iter()
                .copied()
                .filter(|guid| {
                    self.runtime
                        .map
                        .map_object_record(*guid)
                        .is_some_and(|record| {
                            record.kind() == AccessorObjectKind::SceneObject
                                && record.scene_object().is_some()
                        })
                })
                .collect::<Vec<_>>();
            self.runtime.map.update_scene_objects_for_guids_like_cpp(
                guids,
                diff_ms,
                |guid, scene_object| {
                    live_scene_contexts.get(&guid).copied().unwrap_or_else(|| {
                        SceneObjectUpdateContextLikeCpp::represented_default_for(scene_object)
                    })
                },
            )
        } else {
            self.runtime
                .map
                .update_scene_objects_like_cpp(diff_ms, |guid, scene_object| {
                    live_scene_contexts.get(&guid).copied().unwrap_or_else(|| {
                        SceneObjectUpdateContextLikeCpp::represented_default_for(scene_object)
                    })
                })
        };
        // C++ calls `Map::SendObjectUpdates()` after ObjectUpdater/Transport/
        // SceneObject-style visitation and before scripts/weather/personal phase
        // (`Map.cpp:777-798`). Rust consumes only represented map-owned
        // `m_objectUpdated`/changed-mask state here; no `UpdateDataMapType`,
        // session packets, visible-player iteration, or direct fanout is built.
        self.last_send_object_updates_summary_like_cpp =
            self.runtime.map.send_object_updates_like_cpp();
        self.last_send_object_updates_generation_like_cpp = self
            .last_send_object_updates_generation_like_cpp
            .wrapping_add(1);
        // C++ then drains `m_scriptSchedule` under `i_scriptLock` before weather
        // and personal phase (`Map.cpp:777-798`, `MapScripts.cpp:311-321`).
        // Rust records due represented actions only; no script commands,
        // ObjectAccessor/session/fanout/DB/weather side effects are executed.
        self.last_script_schedule_process_summary_like_cpp = self
            .runtime
            .map
            .process_script_schedule_update_order_like_cpp(now_secs);
        // C++ updates `_weatherUpdateTimer` immediately after script schedule and
        // before `GetMultiPersonalPhaseTracker().Update(this, t_diff)`
        // (`Map.cpp:777-798`). Rust represents only the map-owned timer and
        // `_zoneDynamicInfo.DefaultWeather` update/reset seam; WeatherMgr, RNG,
        // script hooks, player fanout, packets, DB and zone messages remain gaps.
        self.last_weather_update_summary_like_cpp =
            self.runtime.map.update_weather_like_cpp(diff_ms);
        // C++ calls `GetMultiPersonalPhaseTracker().Update(this, t_diff)` after
        // SendObjectUpdates/scripts/weather and before later move/remove drains.
        // Rust consumes the existing map-owned tracker here as a represented seam
        // only: GUID expiry -> AddObjectToRemoveList, without claiming exact full
        // update ordering, visibility fanout, DB, scripts, or dynamic-tree parity.
        self.last_personal_phase_tracker_update_summary = self
            .runtime
            .map
            .update_personal_phase_tracker_like_cpp(diff_ms);
        // C++ `Map::Update` immediately drains Creature, GameObject, and
        // AreaTrigger move-lists after personal-phase tracker update and before
        // `ProcessRelocationNotifies(t_diff)` (`Map.cpp:797-805`). Rust keeps
        // `Map` as the sole owner of canonical object and queue state here; the
        // live manager only orchestrates order and stores summaries. DynamicObject
        // is intentionally not drained by this live path because C++ `Map::Update`
        // does not call a DynamicObject move-list drain.
        self.last_live_move_list_drain_summary = LiveMoveListDrainSummaryLikeCpp {
            creature: self.runtime.map.move_all_creatures_in_move_list_like_cpp(),
            game_object: self
                .runtime
                .map
                .move_all_game_objects_in_move_list_like_cpp(),
            area_trigger: self
                .runtime
                .map
                .move_all_area_triggers_in_move_list_like_cpp(),
        };
        // C++ `Map::Update` calls `ProcessRelocationNotifies(t_diff)`
        // immediately after the live Creature/GameObject/AreaTrigger move-list
        // drains and only when player/active-non-player sources exist
        // (`Map.cpp:797-805`). Rust consumes only the existing map-owned
        // represented helper here: marked-cell selection, relocation timer
        // selection/reset, delayed relocation plan selection, and notify flag
        // reset over canonical map state. It does not claim real notifier side
        // effects, packets, ObjectAccessor/session fanout, AI, dynamic tree, or
        // exact full visitor parity.
        self.last_process_relocation_notifies_outcome_like_cpp = self
            .runtime
            .map
            .process_live_relocation_notifies_like_cpp(diff_ms, DEFAULT_VISIBILITY_NOTIFY_PERIOD);
        // C++ `Map::Update` tail immediately follows ProcessRelocationNotifies:
        // `sScriptMgr->OnMapUpdate(this, t_diff)` then the `map_creatures` and
        // `map_gameobjects` metrics (`Map.cpp:804-815`). Rust records only the
        // boundary invocation and typed canonical counts from `Map::entity_world`;
        // no real ScriptMgr dispatch, script callbacks, Prometheus/telemetry,
        // ObjectAccessor, DB, or fanout side effects are claimed.
        self.last_map_update_tail_summary_like_cpp = MapUpdateTailSummaryLikeCpp {
            script_hook: MapUpdateScriptHookSummaryLikeCpp {
                invoked: true,
                diff_ms,
                map_id: self.runtime.map.map_id(),
                instance_id: self.runtime.map.instance_id(),
                kind: self.kind,
                script_dispatch_represented: false,
            },
            metrics: self.runtime.map.map_update_metrics_like_cpp(),
        };

        // C++ `InstanceMap::Update` runs after `Map::Update` returns
        // (`Map.cpp:2930-2934`). Keep the raw-expiry check in this same map
        // update owner; packet fanout is returned as owned work for delivery
        // after MapManager releases its guard.
        self.last_instance_expiry_update =
            self.expire_instance_after_map_update_at_like_cpp(GameTime::now().as_secs());
    }

    pub(in crate::manager) fn delayed_update(&mut self, diff_ms: u32) {
        self.delayed_update_calls.push(diff_ms);
        // C++ `Map::DelayedUpdate` drains `_farSpellCallbacks` before
        // `RemoveAllObjectsInRemoveList()`, then updates grid states unless BG/arena
        // (`Map.cpp:2519-2544`). Rust keeps callback ownership inside `Map`; the
        // manager only orchestrates the live order and records the drain summary.
        self.last_far_spell_callback_drain_summary_like_cpp =
            self.runtime.map.drain_far_spell_callbacks_like_cpp();
        self.runtime
            .map
            .remove_all_objects_in_remove_list_like_cpp();
        self.last_grid_states_update_summary_like_cpp = if self.kind.is_battleground_or_arena() {
            GridStatesUpdateSummaryLikeCpp {
                diff_ms,
                skipped_battleground_or_arena: true,
                ..GridStatesUpdateSummaryLikeCpp::default()
            }
        } else {
            self.runtime.map.update_loaded_grid_states_like_cpp(diff_ms)
        };
    }

    pub(in crate::manager) fn unload_all(&mut self) {
        self.unload_all_calls += 1;
    }
}
