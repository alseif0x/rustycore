// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Map-owned area-spell `DynamicObject` lifecycle (`Spell::EffectPersistentAA`,
//! `DynamicObject::Delay`, removal, and radius unit collection for `#35`).

use super::*;

impl Map {
    /// Map-owned area-spell `DynamicObject` creation (`Spell::EffectPersistentAA`,
    /// `SpellEffects.cpp:1441-1486`, `DynamicObject::CreateDynamicObject` with
    /// `DYNAMIC_OBJECT_AREA_SPELL` and `isWorldObject = false`).
    #[allow(clippy::too_many_arguments)]
    pub fn create_area_spell_dynamic_object_like_cpp(
        &mut self,
        caster_guid: ObjectGuid,
        spell_id: u32,
        spell_x_spell_visual_id: i32,
        dest: Position,
        radius: f32,
        duration_ms: i32,
        cast_time_ms: u64,
        realm_id: u16,
        server_id: u32,
    ) -> Result<ObjectGuid, &'static str> {
        let caster_world = if caster_guid.is_player() {
            self.get_typed_player(caster_guid)
                .map(|player| player.unit().world())
        } else if caster_guid.is_creature() {
            self.get_typed_creature(caster_guid)
                .map(|creature| creature.unit().world())
        } else if caster_guid.is_pet() {
            self.get_typed_pet(caster_guid)
                .map(|pet| pet.creature().unit().world())
        } else {
            None
        }
        .ok_or("Area DynamicObject caster missing on map")?;
        if !caster_world.object().is_in_world() {
            return Err("Area DynamicObject caster not in world");
        }
        if !dest.is_valid_map_coord_like_cpp() {
            return Err("Area DynamicObject destination invalid");
        }
        if self.map_id > 0x1FFF {
            return Err("Area DynamicObject map id out of GUID range");
        }
        let spell_id_i32 =
            i32::try_from(spell_id).map_err(|_| "Area DynamicObject spell id overflow")?;
        let cast_time_ms_u32 = u32::try_from(cast_time_ms).unwrap_or(u32::MAX);
        let inherited_phase_shift = caster_world.phase_shift().clone();
        let inherited_suppressed_phase_shift = caster_world.suppressed_phase_shift().clone();

        let low_guid = self
            .generate_low_guid_like_cpp(HighGuid::DynamicObject)
            .map_err(|_| "Area DynamicObject low GUID sequence exhausted")?;
        let dynamic_object_guid = ObjectGuid::create_world_object(
            HighGuid::DynamicObject,
            0,
            realm_id,
            self.map_id as u16,
            server_id,
            spell_id,
            low_guid,
        );

        let mut dynamic_object = DynamicObject::new(false);
        dynamic_object
            .world_mut()
            .object_mut()
            .create(dynamic_object_guid);
        dynamic_object
            .world_mut()
            .set_map(self.map_id, self.instance_id)
            .map_err(|_| "Area DynamicObject failed to attach map")?;
        dynamic_object.world_mut().relocate(dest);
        *dynamic_object.world_mut().phase_shift_mut() = inherited_phase_shift;
        *dynamic_object.world_mut().suppressed_phase_shift_mut() = inherited_suppressed_phase_shift;
        dynamic_object.world_mut().object_mut().set_entry(spell_id);
        dynamic_object.world_mut().object_mut().set_scale(1.0);
        dynamic_object.set_caster_guid(caster_guid);
        dynamic_object.set_dynamic_object_type(DynamicObjectType::AreaSpell);
        dynamic_object.set_spell_visual_id(spell_x_spell_visual_id);
        dynamic_object.set_spell_id(spell_id_i32);
        dynamic_object.set_radius(radius);
        dynamic_object.set_cast_time_ms(cast_time_ms_u32);
        dynamic_object.bind_to_caster(caster_guid);
        dynamic_object.set_duration(duration_ms);

        let record = MapObjectRecord::new_dynamic_object(dynamic_object)
            .map_err(|_| "Area DynamicObject record validation failed")?;
        self.add_map_object_record_to_map_like_cpp(record)
            .map_err(|_| "Area DynamicObject add-to-map failed")?;
        Ok(dynamic_object_guid)
    }

    /// C++ `DynamicObject::Delay(delaytime)` (`DynamicObject.cpp:189-192`):
    /// shortens the active area DynamicObject's remaining duration and removes
    /// it from the map if duration reaches `<= 0`.
    pub fn delay_area_dynamic_object_like_cpp(
        &mut self,
        dynamic_object_guid: ObjectGuid,
        delay_ms: i32,
    ) -> bool {
        let Some(dyn_obj) = self.get_typed_dynamic_object_mut(dynamic_object_guid) else {
            return false;
        };
        dyn_obj.delay(delay_ms);
        if dyn_obj.duration_ms() <= 0 {
            let _ = self.remove_from_map_like_cpp(dynamic_object_guid, true);
        }
        true
    }

    /// Remove a single area-spell `DynamicObject` through the canonical map
    /// remove path (used on channel cancel/finish or expiry).
    pub fn remove_area_dynamic_object_like_cpp(&mut self, dynamic_object_guid: ObjectGuid) -> bool {
        if self.get_typed_dynamic_object(dynamic_object_guid).is_none() {
            return false;
        }
        self.remove_from_map_like_cpp(dynamic_object_guid, true)
            .is_ok()
    }

    /// Collect GUIDs of alive units (creatures and players) currently inside an
    /// area spell's radius on this map (distance <= radius + bounding reach).
    pub fn collect_alive_units_in_radius_like_cpp(
        &self,
        center: Position,
        radius: f32,
    ) -> Vec<ObjectGuid> {
        let mut units = Vec::new();
        for (guid, record) in self.entity_world.iter() {
            let unit = match record.kind() {
                AccessorObjectKind::Creature => record.creature().map(wow_entities::Creature::unit),
                AccessorObjectKind::Player => record.player().map(wow_entities::Player::unit),
                _ => None,
            };
            let Some(unit) = unit else {
                continue;
            };
            if !unit.is_alive() || !unit.world().object().is_in_world() {
                continue;
            }
            let reach = unit.data().bounding_radius.max(0.0);
            if unit.world().position().distance(&center) <= radius + reach {
                units.push(*guid);
            }
        }
        units.sort_by_key(ObjectGuid::to_raw_bytes);
        units
    }
}

impl<Terrain: TerrainGridLoader, Lifecycle: GridLifecycle> Map<Terrain, Lifecycle> {
    /// Map-owned seam for C++ `AreaTrigger::Update` under `ObjectUpdater`.
    ///
    /// C++ anchors:
    /// - `AreaTrigger.cpp:297-364` runs `WorldObject::Update(diff)`, increments
    ///   `_timeSinceCreated`, runs the non-static movement/orbit/shape branch
    ///   before duration expiry, calls `Remove(); return;` on duration expiry,
    ///   and only then runs AI update plus target-list update.
    /// - `AreaTrigger.cpp:366-372` makes `Remove()` enqueue through
    ///   `AddObjectToRemoveList()` only when the object is in world.
    /// - `GridNotifiers.cpp:258-264,296-301` calls `Update(i_timeDiff)` only for
    ///   in-world objects and explicitly instantiates `AreaTrigger`.
    ///
    /// Ownership: source-of-truth is canonical `Map::entity_world`. This helper
    /// mutates only typed `MapObjectRecord::AreaTrigger` time/duration state and,
    /// after dropping that mutable borrow, enqueues the same GUID through the
    /// existing remove-list facade on expiry. It does not drain removal, run real
    /// movement/shape, AI, target-list runtime, ObjectAccessor/session mirrors,
    /// fanout, packets, dynamic tree, scripts, or create fallback records.
    pub fn update_area_trigger_like_cpp(
        &mut self,
        area_trigger_guid: ObjectGuid,
        elapsed_ms: u32,
    ) -> AreaTriggerUpdateOutcomeLikeCpp {
        let Some(record) = self.map_object_record(area_trigger_guid) else {
            return AreaTriggerUpdateOutcomeLikeCpp {
                area_trigger_guid,
                elapsed_ms,
                status: AreaTriggerUpdateStatusLikeCpp::MissingAreaTrigger,
                duration_before_ms: None,
                duration_after_ms: None,
                time_since_created_before_ms: None,
                time_since_created_after_ms: None,
                non_static_movement_would_run: false,
                ai_update_would_run: false,
                target_list_update_would_run: false,
                remove_list: None,
            };
        };

        if record.kind() != AccessorObjectKind::AreaTrigger {
            return AreaTriggerUpdateOutcomeLikeCpp {
                area_trigger_guid,
                elapsed_ms,
                status: AreaTriggerUpdateStatusLikeCpp::NotAreaTrigger,
                duration_before_ms: None,
                duration_after_ms: None,
                time_since_created_before_ms: None,
                time_since_created_after_ms: None,
                non_static_movement_would_run: false,
                ai_update_would_run: false,
                target_list_update_would_run: false,
                remove_list: None,
            };
        }

        let Some(area_trigger) = record.area_trigger() else {
            return AreaTriggerUpdateOutcomeLikeCpp {
                area_trigger_guid,
                elapsed_ms,
                status: AreaTriggerUpdateStatusLikeCpp::NotAreaTrigger,
                duration_before_ms: None,
                duration_after_ms: None,
                time_since_created_before_ms: None,
                time_since_created_after_ms: None,
                non_static_movement_would_run: false,
                ai_update_would_run: false,
                target_list_update_would_run: false,
                remove_list: None,
            };
        };

        let duration_before_ms = area_trigger.duration_ms();
        let time_since_created_before_ms = area_trigger.time_since_created_ms();
        let non_static_movement_would_run = !area_trigger.is_static_spawn();
        if !area_trigger.world().object().is_in_world() {
            return AreaTriggerUpdateOutcomeLikeCpp {
                area_trigger_guid,
                elapsed_ms,
                status: AreaTriggerUpdateStatusLikeCpp::NotInWorld,
                duration_before_ms: Some(duration_before_ms),
                duration_after_ms: Some(duration_before_ms),
                time_since_created_before_ms: Some(time_since_created_before_ms),
                time_since_created_after_ms: Some(time_since_created_before_ms),
                non_static_movement_would_run: false,
                ai_update_would_run: false,
                target_list_update_would_run: false,
                remove_list: None,
            };
        }

        let (expired, duration_after_ms, time_since_created_after_ms) = {
            let Some(record) = self.entity_world.get_mut(&area_trigger_guid) else {
                return AreaTriggerUpdateOutcomeLikeCpp {
                    area_trigger_guid,
                    elapsed_ms,
                    status: AreaTriggerUpdateStatusLikeCpp::MissingAreaTrigger,
                    duration_before_ms: Some(duration_before_ms),
                    duration_after_ms: Some(duration_before_ms),
                    time_since_created_before_ms: Some(time_since_created_before_ms),
                    time_since_created_after_ms: Some(time_since_created_before_ms),
                    non_static_movement_would_run: false,
                    ai_update_would_run: false,
                    target_list_update_would_run: false,
                    remove_list: None,
                };
            };
            let Some(area_trigger) = record.area_trigger_mut() else {
                return AreaTriggerUpdateOutcomeLikeCpp {
                    area_trigger_guid,
                    elapsed_ms,
                    status: AreaTriggerUpdateStatusLikeCpp::NotAreaTrigger,
                    duration_before_ms: Some(duration_before_ms),
                    duration_after_ms: Some(duration_before_ms),
                    time_since_created_before_ms: Some(time_since_created_before_ms),
                    time_since_created_after_ms: Some(time_since_created_before_ms),
                    non_static_movement_would_run: false,
                    ai_update_would_run: false,
                    target_list_update_would_run: false,
                    remove_list: None,
                };
            };
            let expired = area_trigger.update_time_and_duration(elapsed_ms);
            (
                expired,
                area_trigger.duration_ms(),
                area_trigger.time_since_created_ms(),
            )
        };

        if expired {
            let remove_list = self.add_object_to_remove_list_like_cpp(area_trigger_guid);
            AreaTriggerUpdateOutcomeLikeCpp {
                area_trigger_guid,
                elapsed_ms,
                status: AreaTriggerUpdateStatusLikeCpp::ExpiredRemoveQueued,
                duration_before_ms: Some(duration_before_ms),
                duration_after_ms: Some(duration_after_ms),
                time_since_created_before_ms: Some(time_since_created_before_ms),
                time_since_created_after_ms: Some(time_since_created_after_ms),
                non_static_movement_would_run,
                ai_update_would_run: false,
                target_list_update_would_run: false,
                remove_list: Some(remove_list),
            }
        } else {
            AreaTriggerUpdateOutcomeLikeCpp {
                area_trigger_guid,
                elapsed_ms,
                status: AreaTriggerUpdateStatusLikeCpp::Updated,
                duration_before_ms: Some(duration_before_ms),
                duration_after_ms: Some(duration_after_ms),
                time_since_created_before_ms: Some(time_since_created_before_ms),
                time_since_created_after_ms: Some(time_since_created_after_ms),
                non_static_movement_would_run,
                ai_update_would_run: true,
                target_list_update_would_run: true,
                remove_list: None,
            }
        }
    }

    /// Bounded map-owned live visitation seam for C++ `Map::Update` consuming
    /// `Trinity::ObjectUpdater` for `AreaTrigger` records only.
    ///
    /// This follows the same partial ObjectUpdater seam as DynamicObject: it
    /// snapshots canonical typed AreaTrigger GUIDs from `Map::entity_world`, then
    /// delegates every GUID to `update_area_trigger_like_cpp`. It does not visit
    /// nearby cells, players/sessions, other object families, SendObjectUpdates,
    /// scripts/AI real runtime, visibility, dynamic tree, packets, DB, or mirrors.
    pub fn update_area_triggers_like_cpp(
        &mut self,
        elapsed_ms: u32,
    ) -> AreaTriggersUpdateSummaryLikeCpp {
        let area_trigger_guids = self
            .entity_world
            .iter()
            .filter_map(|(guid, record)| {
                (record.kind() == AccessorObjectKind::AreaTrigger
                    && record.area_trigger().is_some())
                .then_some(*guid)
            })
            .collect::<Vec<_>>();

        let mut summary = AreaTriggersUpdateSummaryLikeCpp::default();
        for guid in area_trigger_guids {
            summary.visited += 1;
            let outcome = self.update_area_trigger_like_cpp(guid, elapsed_ms);
            match outcome.status {
                AreaTriggerUpdateStatusLikeCpp::Updated => summary.updated += 1,
                AreaTriggerUpdateStatusLikeCpp::ExpiredRemoveQueued => {
                    summary.expired_remove_queued += 1;
                }
                AreaTriggerUpdateStatusLikeCpp::MissingAreaTrigger => {
                    summary.missing_or_stale += 1;
                }
                AreaTriggerUpdateStatusLikeCpp::NotAreaTrigger => summary.not_area_trigger += 1,
                AreaTriggerUpdateStatusLikeCpp::NotInWorld => summary.not_in_world += 1,
            }
        }

        summary
    }

    /// Map-owned seam for C++ `Conversation::Update` under `ObjectUpdater`.
    ///
    /// C++ anchors:
    /// - `Conversation.cpp:67-80` runs `sScriptMgr->OnConversationUpdate` before
    ///   duration handling; on expiry it calls `Remove(); return;`, otherwise it
    ///   runs `WorldObject::Update(diff)`.
    /// - `Conversation.cpp:82-87` makes `Remove()` enqueue through
    ///   `AddObjectToRemoveList()` only when the object is in world.
    /// - `GridNotifiers.cpp:258-264,296-301` calls `Update(i_timeDiff)` only for
    ///   in-world objects and explicitly instantiates `Conversation`.
    ///
    /// Ownership: source-of-truth is canonical `Map::entity_world`. Missing,
    /// non-Conversation, and not-in-world outcomes do not mutate, enqueue, or
    /// create fallback records. This helper represents script and WorldObject
    /// update callsites as booleans only; it does not execute scripts, fanout,
    /// visibility, ObjectAccessor/session mirrors, DB writes, or remove-list drain.
    pub fn update_conversation_like_cpp(
        &mut self,
        conversation_guid: ObjectGuid,
        elapsed_ms: u32,
    ) -> ConversationUpdateOutcomeLikeCpp {
        let Some(record) = self.map_object_record(conversation_guid) else {
            return ConversationUpdateOutcomeLikeCpp {
                conversation_guid,
                elapsed_ms,
                status: ConversationUpdateStatusLikeCpp::MissingConversation,
                duration_before_ms: None,
                duration_after_ms: None,
                script_update_would_run: false,
                world_update_would_run: false,
                remove_list: None,
            };
        };

        if record.kind() != AccessorObjectKind::Conversation {
            return ConversationUpdateOutcomeLikeCpp {
                conversation_guid,
                elapsed_ms,
                status: ConversationUpdateStatusLikeCpp::NotConversation,
                duration_before_ms: None,
                duration_after_ms: None,
                script_update_would_run: false,
                world_update_would_run: false,
                remove_list: None,
            };
        }

        let Some(conversation) = record.conversation() else {
            return ConversationUpdateOutcomeLikeCpp {
                conversation_guid,
                elapsed_ms,
                status: ConversationUpdateStatusLikeCpp::NotConversation,
                duration_before_ms: None,
                duration_after_ms: None,
                script_update_would_run: false,
                world_update_would_run: false,
                remove_list: None,
            };
        };

        let duration_before_ms = conversation.duration_ms();
        if !conversation.world().object().is_in_world() {
            return ConversationUpdateOutcomeLikeCpp {
                conversation_guid,
                elapsed_ms,
                status: ConversationUpdateStatusLikeCpp::NotInWorld,
                duration_before_ms: Some(duration_before_ms),
                duration_after_ms: Some(duration_before_ms),
                script_update_would_run: false,
                world_update_would_run: false,
                remove_list: None,
            };
        }

        let (expired, duration_after_ms) = {
            let Some(record) = self.entity_world.get_mut(&conversation_guid) else {
                return ConversationUpdateOutcomeLikeCpp {
                    conversation_guid,
                    elapsed_ms,
                    status: ConversationUpdateStatusLikeCpp::MissingConversation,
                    duration_before_ms: Some(duration_before_ms),
                    duration_after_ms: Some(duration_before_ms),
                    script_update_would_run: false,
                    world_update_would_run: false,
                    remove_list: None,
                };
            };
            let Some(conversation) = record.conversation_mut() else {
                return ConversationUpdateOutcomeLikeCpp {
                    conversation_guid,
                    elapsed_ms,
                    status: ConversationUpdateStatusLikeCpp::NotConversation,
                    duration_before_ms: Some(duration_before_ms),
                    duration_after_ms: Some(duration_before_ms),
                    script_update_would_run: false,
                    world_update_would_run: false,
                    remove_list: None,
                };
            };
            let expired = conversation.update_duration(elapsed_ms);
            (expired, conversation.duration_ms())
        };

        if expired {
            let remove_list = self.add_object_to_remove_list_like_cpp(conversation_guid);
            ConversationUpdateOutcomeLikeCpp {
                conversation_guid,
                elapsed_ms,
                status: ConversationUpdateStatusLikeCpp::ExpiredRemoveQueued,
                duration_before_ms: Some(duration_before_ms),
                duration_after_ms: Some(duration_after_ms),
                script_update_would_run: true,
                world_update_would_run: false,
                remove_list: Some(remove_list),
            }
        } else {
            ConversationUpdateOutcomeLikeCpp {
                conversation_guid,
                elapsed_ms,
                status: ConversationUpdateStatusLikeCpp::Updated,
                duration_before_ms: Some(duration_before_ms),
                duration_after_ms: Some(duration_after_ms),
                script_update_would_run: true,
                world_update_would_run: true,
                remove_list: None,
            }
        }
    }

    /// Bounded map-owned live visitation seam for C++ `Map::Update` consuming
    /// `Trinity::ObjectUpdater` for `Conversation` records only.
    ///
    /// This snapshots canonical typed Conversation GUIDs from `Map::entity_world`,
    /// then delegates every GUID to `update_conversation_like_cpp`. It does not
    /// model exact `TypeContainerVisitor` order/cell traversal, players/sessions,
    /// other object families, `SendObjectUpdates`, real scripts, visibility,
    /// packets, DB, ObjectAccessor/session mirrors, or remove-list drain.
    pub fn update_conversations_like_cpp(
        &mut self,
        elapsed_ms: u32,
    ) -> ConversationsUpdateSummaryLikeCpp {
        let conversation_guids = self
            .entity_world
            .iter()
            .filter_map(|(guid, record)| {
                (record.kind() == AccessorObjectKind::Conversation
                    && record.conversation().is_some())
                .then_some(*guid)
            })
            .collect::<Vec<_>>();

        let mut summary = ConversationsUpdateSummaryLikeCpp::default();
        for guid in conversation_guids {
            summary.visited += 1;
            let outcome = self.update_conversation_like_cpp(guid, elapsed_ms);
            match outcome.status {
                ConversationUpdateStatusLikeCpp::Updated => summary.updated += 1,
                ConversationUpdateStatusLikeCpp::ExpiredRemoveQueued => {
                    summary.expired_remove_queued += 1;
                }
                ConversationUpdateStatusLikeCpp::MissingConversation => {
                    summary.missing_or_stale += 1;
                }
                ConversationUpdateStatusLikeCpp::NotConversation => summary.not_conversation += 1,
                ConversationUpdateStatusLikeCpp::NotInWorld => summary.not_in_world += 1,
            }
        }

        summary
    }

    /// Map-owned seam for C++ `SceneObject::Update` under `ObjectUpdater`.
    ///
    /// C++ anchors:
    /// - `SceneObject.cpp:58-71` runs `WorldObject::Update(diff)` and removes the
    ///   SceneObject when `ShouldBeRemoved()` is true.
    /// - `SceneObject.cpp:73-90` makes `Remove()` enqueue through
    ///   `AddObjectToRemoveList()` only when in world, and `ShouldBeRemoved()`
    ///   depends on `ObjectAccessor::GetUnit(owner)` plus optional Aura lookup by
    ///   spell/cast id.
    /// - `GridNotifiers.cpp:258-264,296-301` calls `Update(i_timeDiff)` only for
    ///   in-world objects and explicitly instantiates `SceneObjectMapType`.
    ///
    /// Ownership: source-of-truth is canonical `Map::entity_world`. ObjectAccessor
    /// Unit resolution and Aura lookup are represented by explicit caller-supplied
    /// booleans; this helper does not scan maps, create fallback records, fan out,
    /// send packets, write session/ObjectAccessor mirrors, or drain remove-list.
    pub fn update_scene_object_like_cpp(
        &mut self,
        scene_object_guid: ObjectGuid,
        elapsed_ms: u32,
        context: SceneObjectUpdateContextLikeCpp,
    ) -> SceneObjectUpdateOutcomeLikeCpp {
        let Some(record) = self.map_object_record(scene_object_guid) else {
            return SceneObjectUpdateOutcomeLikeCpp {
                scene_object_guid,
                elapsed_ms,
                status: SceneObjectUpdateStatusLikeCpp::MissingSceneObject,
                owner_guid: None,
                created_by_spell_cast: None,
                creator_exists: context.creator_exists,
                linked_aura_exists: context.linked_aura_exists,
                world_update_would_run: false,
                should_be_removed: false,
                remove_list: None,
            };
        };

        if record.kind() != AccessorObjectKind::SceneObject {
            return SceneObjectUpdateOutcomeLikeCpp {
                scene_object_guid,
                elapsed_ms,
                status: SceneObjectUpdateStatusLikeCpp::NotSceneObject,
                owner_guid: None,
                created_by_spell_cast: None,
                creator_exists: context.creator_exists,
                linked_aura_exists: context.linked_aura_exists,
                world_update_would_run: false,
                should_be_removed: false,
                remove_list: None,
            };
        }

        let Some(scene_object) = record.scene_object() else {
            return SceneObjectUpdateOutcomeLikeCpp {
                scene_object_guid,
                elapsed_ms,
                status: SceneObjectUpdateStatusLikeCpp::NotSceneObject,
                owner_guid: None,
                created_by_spell_cast: None,
                creator_exists: context.creator_exists,
                linked_aura_exists: context.linked_aura_exists,
                world_update_would_run: false,
                should_be_removed: false,
                remove_list: None,
            };
        };

        let owner_guid = scene_object.owner_guid();
        let created_by_spell_cast = scene_object.created_by_spell_cast();
        if !scene_object.world().object().is_in_world() {
            return SceneObjectUpdateOutcomeLikeCpp {
                scene_object_guid,
                elapsed_ms,
                status: SceneObjectUpdateStatusLikeCpp::NotInWorld,
                owner_guid: Some(owner_guid),
                created_by_spell_cast: Some(created_by_spell_cast),
                creator_exists: context.creator_exists,
                linked_aura_exists: context.linked_aura_exists,
                world_update_would_run: false,
                should_be_removed: false,
                remove_list: None,
            };
        }

        let should_be_removed =
            scene_object.should_be_removed(context.creator_exists, context.linked_aura_exists);

        if should_be_removed {
            let remove_list = self.add_object_to_remove_list_like_cpp(scene_object_guid);
            SceneObjectUpdateOutcomeLikeCpp {
                scene_object_guid,
                elapsed_ms,
                status: SceneObjectUpdateStatusLikeCpp::RemoveQueued,
                owner_guid: Some(owner_guid),
                created_by_spell_cast: Some(created_by_spell_cast),
                creator_exists: context.creator_exists,
                linked_aura_exists: context.linked_aura_exists,
                world_update_would_run: true,
                should_be_removed,
                remove_list: Some(remove_list),
            }
        } else {
            SceneObjectUpdateOutcomeLikeCpp {
                scene_object_guid,
                elapsed_ms,
                status: SceneObjectUpdateStatusLikeCpp::Updated,
                owner_guid: Some(owner_guid),
                created_by_spell_cast: Some(created_by_spell_cast),
                creator_exists: context.creator_exists,
                linked_aura_exists: context.linked_aura_exists,
                world_update_would_run: true,
                should_be_removed,
                remove_list: None,
            }
        }
    }

    /// Bounded map-owned live visitation seam for C++ `Map::Update` consuming
    /// `Trinity::ObjectUpdater` for `SceneObject` records only.
    ///
    /// This snapshots canonical typed SceneObject GUIDs from `Map::entity_world`,
    /// resolves the explicit represented ObjectAccessor/Aura context before the
    /// per-object helper, and never visits generic/untyped SceneObject records.
    pub fn update_scene_objects_like_cpp<F>(
        &mut self,
        elapsed_ms: u32,
        mut context_resolver: F,
    ) -> SceneObjectsUpdateSummaryLikeCpp
    where
        F: FnMut(ObjectGuid, &SceneObject) -> SceneObjectUpdateContextLikeCpp,
    {
        let scene_object_guids = self
            .entity_world
            .iter()
            .filter_map(|(guid, record)| {
                (record.kind() == AccessorObjectKind::SceneObject
                    && record.scene_object().is_some())
                .then_some(*guid)
            })
            .collect::<Vec<_>>();

        let mut summary = SceneObjectsUpdateSummaryLikeCpp::default();
        for guid in scene_object_guids {
            summary.visited += 1;
            let Some(context) = self
                .map_object_record(guid)
                .and_then(MapObjectRecord::scene_object)
                .map(|scene_object| context_resolver(guid, scene_object))
            else {
                let outcome = self.update_scene_object_like_cpp(
                    guid,
                    elapsed_ms,
                    SceneObjectUpdateContextLikeCpp::default(),
                );
                match outcome.status {
                    SceneObjectUpdateStatusLikeCpp::MissingSceneObject => {
                        summary.missing_or_stale += 1;
                    }
                    SceneObjectUpdateStatusLikeCpp::NotSceneObject => summary.not_scene_object += 1,
                    SceneObjectUpdateStatusLikeCpp::NotInWorld => summary.not_in_world += 1,
                    SceneObjectUpdateStatusLikeCpp::Updated => summary.updated += 1,
                    SceneObjectUpdateStatusLikeCpp::RemoveQueued => summary.remove_queued += 1,
                }
                continue;
            };

            let outcome = self.update_scene_object_like_cpp(guid, elapsed_ms, context);
            match outcome.status {
                SceneObjectUpdateStatusLikeCpp::Updated => summary.updated += 1,
                SceneObjectUpdateStatusLikeCpp::RemoveQueued => summary.remove_queued += 1,
                SceneObjectUpdateStatusLikeCpp::MissingSceneObject => {
                    summary.missing_or_stale += 1;
                }
                SceneObjectUpdateStatusLikeCpp::NotSceneObject => summary.not_scene_object += 1,
                SceneObjectUpdateStatusLikeCpp::NotInWorld => summary.not_in_world += 1,
            }
        }

        summary
    }

    pub fn get_area_trigger(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_by_kind(guid, &[AccessorObjectKind::AreaTrigger])
    }

    pub fn get_scene_object(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_by_kind(guid, &[AccessorObjectKind::SceneObject])
    }

    pub fn get_conversation(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_by_kind(guid, &[AccessorObjectKind::Conversation])
    }

    pub fn load_loaded_grid_area_trigger_records_like_cpp<L>(
        &mut self,
        coord: GridCoord,
        spawn_store: &SpawnStore,
        mut load_record: L,
    ) -> LoadedGridAreaTriggerRecordsSummaryLikeCpp
    where
        L: FnMut(&mut Self, SpawnObjectType, SpawnId) -> Option<LoadedGridRespawnRecordsLikeCpp>,
    {
        let Some(grid) = self.get_ngrid(coord) else {
            return LoadedGridAreaTriggerRecordsSummaryLikeCpp {
                grid_not_loaded: true,
                ..Default::default()
            };
        };
        if !grid.grid_object_data_loaded() {
            return LoadedGridAreaTriggerRecordsSummaryLikeCpp {
                grid_not_loaded: true,
                ..Default::default()
            };
        }

        let mut spawn_ids = Vec::new();
        for x in 0..MAX_NUMBER_OF_CELLS {
            for y in 0..MAX_NUMBER_OF_CELLS {
                let Some(cell) = grid.get_grid_type(x, y) else {
                    continue;
                };
                if let Some(cell_guids) = spawn_store.cell_object_guids(
                    self.map_id,
                    self.spawn_mode,
                    cell.cell_coord().get_id(),
                ) {
                    spawn_ids.extend(cell_guids.area_triggers.iter().copied());
                }
            }
        }

        let spawn_filter = self.spawn_grid_load_state_like_cpp(spawn_store);
        let mut plans = Vec::new();
        let mut summary = LoadedGridAreaTriggerRecordsSummaryLikeCpp::default();
        for spawn_id in spawn_ids {
            if self
                .get_area_trigger_by_spawn_id_like_cpp(spawn_id)
                .is_some()
            {
                summary.skipped_already_loaded += 1;
                continue;
            }
            if !spawn_filter.should_be_spawned_on_grid_load(SpawnObjectType::AreaTrigger, spawn_id)
            {
                summary.skipped_should_not_spawn += 1;
                continue;
            }
            let Some(spawn_data) = spawn_store.spawn_data(SpawnObjectType::AreaTrigger, spawn_id)
            else {
                summary.stale_index_entries += 1;
                continue;
            };
            if spawn_data.map_id != self.map_id {
                summary.stale_index_entries += 1;
                continue;
            }
            if !spawn_data.spawn_difficulties.contains(&self.spawn_mode) {
                summary.skipped_difficulty_mismatch += 1;
                continue;
            }
            summary.metadata_entries += 1;
            plans.push(spawn_id);
        }
        drop(spawn_filter);

        for spawn_id in plans {
            let Some(records) = load_record(self, SpawnObjectType::AreaTrigger, spawn_id) else {
                summary.load_record_missing += 1;
                continue;
            };
            for pre_add_record in records.pre_add_records {
                if self
                    .add_map_object_record_to_map_like_cpp(pre_add_record)
                    .is_ok()
                {
                    summary.pre_add_records_added += 1;
                } else {
                    summary.add_to_map_errors += 1;
                }
            }
            let primary_record = records.primary_record;
            let loaded_grid_primary_record = primary_record.clone();
            match self.add_map_object_record_to_map_like_cpp(primary_record) {
                Ok(_outcome) => summary
                    .loaded_grid_primary_records
                    .push(loaded_grid_primary_record),
                Err(_error) => summary.add_to_map_errors += 1,
            }
        }

        summary
    }
}
