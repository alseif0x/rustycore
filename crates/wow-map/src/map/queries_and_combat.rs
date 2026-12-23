use super::*;

impl<Terrain: TerrainGridLoader, Lifecycle: GridLifecycle> Map<Terrain, Lifecycle> {
    pub fn creature_group_holder_member_count_like_cpp(&self, leader_spawn_id: SpawnId) -> usize {
        self.creature_group_holder_like_cpp
            .get(&leader_spawn_id)
            .map_or(0, HashSet::len)
    }

    /// Bounded map-owned consumer for C++ `GameEventMgr::ChangeEquipOrModel` live creature loop.
    ///
    /// Mirrors the `GetCreatureBySpawnIdStore().equal_range(spawn_id)` direction over the
    /// map-owned creature by-spawn index. This only mutates canonical `MapObjectRecord::Creature`
    /// equipment/display fields; it does not implement full `Creature::LoadEquipment`, DB2
    /// `GetCreatureModelInfo`, values/session fanout, scripts, AI, or ObjectAccessor side effects.
    pub fn change_game_event_equip_or_model_by_spawn_id_like_cpp(
        &mut self,
        spawn_id: SpawnId,
        equipment_id: u8,
        model_id: u32,
        model_info_available: bool,
    ) -> GameEventChangeEquipOrModelLiveOutcomeLikeCpp {
        let guids = self.creature_spawn_id_store_guids_like_cpp(spawn_id);
        let mut outcome = GameEventChangeEquipOrModelLiveOutcomeLikeCpp {
            spawn_id,
            indexed_guids: guids.len(),
            ..GameEventChangeEquipOrModelLiveOutcomeLikeCpp::default()
        };
        for guid in guids {
            let Some(record) = self.entity_world.get_mut(&guid) else {
                outcome.stale_index_or_wrong_kind += 1;
                continue;
            };
            let Some(creature) = record.creature_mut() else {
                outcome.stale_index_or_wrong_kind += 1;
                continue;
            };
            if creature.spawn_id() != spawn_id {
                outcome.stale_index_or_wrong_kind += 1;
                continue;
            }
            outcome.live_creatures_mutated += 1;
            creature.set_equipment_id_like_cpp(equipment_id);
            outcome.equipment_changed += 1;
            if model_id > 0 && creature.unit().data().display_id as u32 != model_id {
                if model_info_available {
                    creature.set_display_id(model_id, true, None);
                    outcome.display_changed += 1;
                } else {
                    outcome.model_validation_unavailable += 1;
                }
            }
        }
        outcome
    }

    pub(super) fn index_map_object_record_by_spawn_id_like_cpp(
        &mut self,
        record: &MapObjectRecord,
    ) {
        if let Some(creature) = record.creature() {
            let spawn_id = creature.spawn_id();
            if spawn_id != 0 {
                self.creatures_by_spawn_id
                    .entry(spawn_id)
                    .or_default()
                    .insert(creature.guid());
            }
            return;
        }
        if let Some(gameobject) = record.game_object() {
            let spawn_id = gameobject.spawn_id();
            if spawn_id != 0 {
                self.gameobjects_by_spawn_id
                    .entry(spawn_id)
                    .or_default()
                    .insert(gameobject.world().guid());
            }
            return;
        }
        if let Some(area_trigger) = record.area_trigger() {
            let spawn_id = area_trigger.spawn_id();
            if spawn_id != 0 {
                self.area_triggers_by_spawn_id
                    .entry(spawn_id)
                    .or_default()
                    .insert(area_trigger.world().guid());
            }
        }
    }

    pub(super) fn unindex_map_object_record_by_spawn_id_like_cpp(
        &mut self,
        record: &MapObjectRecord,
    ) {
        if let Some(creature) = record.creature() {
            remove_spawn_id_index_entry_like_cpp(
                &mut self.creatures_by_spawn_id,
                creature.spawn_id(),
                creature.guid(),
            );
            return;
        }
        if let Some(gameobject) = record.game_object() {
            remove_spawn_id_index_entry_like_cpp(
                &mut self.gameobjects_by_spawn_id,
                gameobject.spawn_id(),
                gameobject.world().guid(),
            );
            return;
        }
        if let Some(area_trigger) = record.area_trigger() {
            remove_spawn_id_index_entry_like_cpp(
                &mut self.area_triggers_by_spawn_id,
                area_trigger.spawn_id(),
                area_trigger.world().guid(),
            );
        }
    }

    pub(super) fn apply_creature_search_formation_like_cpp(
        &mut self,
        current_guid: ObjectGuid,
        outcome: CreatureSearchFormationOutcomeLikeCpp,
    ) {
        if !outcome.add_to_group_requested {
            return;
        }
        let Some(leader_spawn_id) = outcome.leader_spawn_id else {
            return;
        };
        let stale_member_guids = self.creature_spawn_id_store_guids_like_cpp(outcome.spawn_id);
        let group = self
            .creature_group_holder_like_cpp
            .entry(leader_spawn_id)
            .or_default();
        for stale_guid in stale_member_guids {
            if stale_guid != current_guid {
                group.remove(&stale_guid);
            }
        }
        group.insert(current_guid);
    }

    pub fn active_non_players_count_like_cpp(&self) -> usize {
        self.active_non_players_like_cpp.len()
    }

    pub fn is_active_non_player_like_cpp(&self, guid: ObjectGuid) -> bool {
        self.active_non_players_like_cpp.contains(&guid)
    }

    pub(super) fn represented_active_non_player_sources_like_cpp(&self) -> Vec<ObjectGuid> {
        let mut guids: Vec<_> = self
            .active_non_players_like_cpp
            .iter()
            .copied()
            .filter(|guid| self.object_is_in_world(*guid))
            .collect();
        sort_dedup(&mut guids);
        guids
    }

    /// Bounded map-owned body for C++ `Spell::EffectSummonObjectWild`.
    ///
    /// C++ anchors:
    /// - `SpellEffects.cpp:2937-2971`: launch-only spell effect resolves the
    ///   destination before this seam, creates a ready GameObject from
    ///   `effectInfo->MiscValue`, inherits phase from `m_caster`, sets respawn
    ///   seconds from positive duration, sets `SpellId`, executes the summon log,
    ///   and calls `Map::AddToMap` without owner linkage.
    /// - `SpellEffects.cpp:2973-2986`: flag-drop battleground state and linked
    ///   trap phase/respawn/spell/log are runtime side effects after AddToMap.
    ///
    /// Scope: the caller supplies an already-resolved template, position,
    /// duration and spell id. This helper does not load DB/templates, resolve
    /// spell targets/GetClosePoint, inherit real phase masks, dispatch scripts,
    /// send packets, update battleground state, or create/resolve linked traps.
    pub fn spell_effect_summon_object_wild_like_cpp(
        &mut self,
        caster_guid: ObjectGuid,
        spell_id: u32,
        template: GameObjectTemplateLifecycleRecord,
        position: Position,
        duration_ms: i32,
    ) -> SpellEffectSummonObjectWildOutcomeLikeCpp {
        let template_entry = template.entry;
        let Some(caster_record) = self.map_object_record(caster_guid) else {
            return SpellEffectSummonObjectWildOutcomeLikeCpp {
                caster_guid,
                spell_id,
                template_entry,
                status: SpellEffectSummonObjectWildStatusLikeCpp::MissingCaster,
                guid: None,
                low_guid: None,
                create_error: None,
                add_to_map: None,
                respawn_time_secs: None,
                phase_inherit_represented: false,
                execute_log_represented: false,
                owner_linked: false,
                flagdrop_type: false,
                flagdrop_player_branch_reached: false,
                flagdrop_battleground_update_represented: false,
                linked_trap_guid: None,
                linked_trap_side_effect_represented: false,
            };
        };
        let caster_is_player = caster_record.kind() == AccessorObjectKind::Player;
        let respawn_time_secs = if duration_ms > 0 {
            duration_ms / 1_000
        } else {
            0
        };
        let flagdrop_type = template.go_type == GAMEOBJECT_TYPE_FLAGDROP;
        let low_guid = match self.generate_low_guid_like_cpp(HighGuid::GameObject) {
            Ok(low) => low,
            Err(_) => {
                return SpellEffectSummonObjectWildOutcomeLikeCpp {
                    caster_guid,
                    spell_id,
                    template_entry,
                    status: SpellEffectSummonObjectWildStatusLikeCpp::LowGuidUnavailable,
                    guid: None,
                    low_guid: None,
                    create_error: None,
                    add_to_map: None,
                    respawn_time_secs: Some(respawn_time_secs),
                    phase_inherit_represented: false,
                    execute_log_represented: false,
                    owner_linked: false,
                    flagdrop_type,
                    flagdrop_player_branch_reached: false,
                    flagdrop_battleground_update_represented: false,
                    linked_trap_guid: None,
                    linked_trap_side_effect_represented: false,
                };
            }
        };
        let guid = ObjectGuid::create_world_object(
            HighGuid::GameObject,
            0,
            1,
            self.map_id as u16,
            self.instance_id,
            template_entry,
            low_guid,
        );
        let record = GameObjectCreateLifecycleRecord {
            guid,
            map_id: self.map_id,
            instance_id: self.instance_id,
            position,
            rotation: gameobject_local_rotation_from_orientation_like_cpp(position.orientation),
            anim_progress: u8::MAX,
            go_state: GoState::Ready,
            art_kit: 0,
            dynamic: true,
            spawn_id: 0,
            template,
        };
        let mut game_object = match GameObject::try_create_from_lifecycle(record) {
            Ok(game_object) => game_object,
            Err(error) => {
                return SpellEffectSummonObjectWildOutcomeLikeCpp {
                    caster_guid,
                    spell_id,
                    template_entry,
                    status: SpellEffectSummonObjectWildStatusLikeCpp::CreateFailed,
                    guid: Some(guid),
                    low_guid: Some(low_guid),
                    create_error: Some(error),
                    add_to_map: None,
                    respawn_time_secs: Some(respawn_time_secs),
                    phase_inherit_represented: false,
                    execute_log_represented: false,
                    owner_linked: false,
                    flagdrop_type,
                    flagdrop_player_branch_reached: false,
                    flagdrop_battleground_update_represented: false,
                    linked_trap_guid: None,
                    linked_trap_side_effect_represented: false,
                };
            }
        };
        game_object.set_respawn_time(i64::from(respawn_time_secs));
        game_object.set_spell_id(spell_id);
        let linked_trap_guid = game_object.linked_trap_guid_like_cpp();

        let add_to_map = self
            .add_map_object_record_to_map_like_cpp(
                MapObjectRecord::new_game_object(game_object)
                    .expect("GameObject lifecycle create must produce a typed GameObject record"),
            )
            .ok();
        let execute_log_represented = add_to_map.is_some();

        SpellEffectSummonObjectWildOutcomeLikeCpp {
            caster_guid,
            spell_id,
            template_entry,
            status: if execute_log_represented {
                SpellEffectSummonObjectWildStatusLikeCpp::CreatedAddedToMap
            } else {
                SpellEffectSummonObjectWildStatusLikeCpp::AddToMapFailed
            },
            guid: Some(guid),
            low_guid: Some(low_guid),
            create_error: None,
            add_to_map,
            respawn_time_secs: Some(respawn_time_secs),
            phase_inherit_represented: false,
            execute_log_represented,
            owner_linked: false,
            flagdrop_type,
            flagdrop_player_branch_reached: flagdrop_type && caster_is_player,
            flagdrop_battleground_update_represented: false,
            linked_trap_guid: (!linked_trap_guid.is_empty()).then_some(linked_trap_guid),
            linked_trap_side_effect_represented: false,
        }
    }

    pub fn map_update_visit_plan_like_cpp(
        &self,
        sources: impl IntoIterator<Item = MapUpdatePlayerSources>,
        active_non_player_guids: impl IntoIterator<Item = ObjectGuid>,
        transport_guids: impl IntoIterator<Item = ObjectGuid>,
        diff_ms: u32,
    ) -> MapUpdateVisitPlan {
        let mut session_update_players = Vec::new();
        let mut player_update_guids = Vec::new();
        let mut nearby_visit_centers = Vec::new();
        let mut saw_player_source = false;

        for source in sources {
            saw_player_source = true;
            if !self.object_is_in_world(source.player_guid) {
                continue;
            }

            session_update_players.push(source.player_guid);
            player_update_guids.push(source.player_guid);
            nearby_visit_centers.push(source.player_guid);

            if let Some(viewpoint) = source.viewpoint_guid
                && self.object_is_in_world(viewpoint)
            {
                nearby_visit_centers.push(viewpoint);
            }

            push_in_world_guids(
                self,
                &mut nearby_visit_centers,
                source.far_combat_unit_guids,
            );
            push_in_world_guids(
                self,
                &mut nearby_visit_centers,
                source.far_aura_caster_guids,
            );
            push_in_world_guids(self, &mut nearby_visit_centers, source.far_summon_guids);
        }

        let mut saw_active_non_player_source = false;
        for guid in active_non_player_guids {
            saw_active_non_player_source = true;
            if self.object_is_in_world(guid) {
                nearby_visit_centers.push(guid);
            }
        }

        let mut transport_update_guids = Vec::new();
        for guid in transport_guids {
            if self.map_object(guid).is_some() {
                transport_update_guids.push(guid);
            }
        }

        sort_dedup(&mut session_update_players);
        sort_dedup(&mut player_update_guids);
        sort_dedup(&mut nearby_visit_centers);
        sort_dedup(&mut transport_update_guids);
        let process_relocation_notifies = saw_player_source || saw_active_non_player_source;

        MapUpdateVisitPlan {
            diff_ms,
            session_update_players,
            player_update_guids,
            nearby_visit_centers,
            transport_update_guids,
            process_relocation_notifies,
        }
    }

    pub(super) fn viewpoint_has_invalid_position_like_cpp(
        &self,
        viewpoint_guid: ObjectGuid,
    ) -> bool {
        self.map_object(viewpoint_guid).is_none_or(|viewpoint| {
            let position = viewpoint.position();
            !is_valid_map_coord_2d(position.x, position.y)
        })
    }

    pub(crate) fn map_object_record(&self, guid: ObjectGuid) -> Option<&MapObjectRecord> {
        self.entity_world.get(&guid)
    }

    /// Represented tail metrics from C++ `Map::Update` after
    /// `sScriptMgr->OnMapUpdate(this, t_diff)` (`Map.cpp:804-815`).
    ///
    /// C++ emits `TC_METRIC_VALUE("map_creatures", GetObjectsStore().Size<Creature>())`
    /// and `TC_METRIC_VALUE("map_gameobjects", GetObjectsStore().Size<GameObject>())`.
    /// Rust reads only canonical typed `MapObjectRecord`s from `entity_world`: a
    /// record must have both the exact canonical kind and the corresponding typed
    /// body. Generic `WorldObject` records, Pet, Transport, DynamicObject,
    /// AreaTrigger, Player, etc. are intentionally excluded; no telemetry backend
    /// is invoked here.
    pub fn map_update_metrics_like_cpp(&self) -> MapUpdateMetricsSummaryLikeCpp {
        let mut summary = MapUpdateMetricsSummaryLikeCpp {
            map_id: self.map_id,
            instance_id: self.instance_id,
            ..MapUpdateMetricsSummaryLikeCpp::default()
        };

        for record in self.entity_world.values() {
            match record.kind() {
                AccessorObjectKind::Creature if record.creature().is_some() => {
                    summary.creature_count += 1;
                }
                AccessorObjectKind::GameObject if record.game_object().is_some() => {
                    summary.gameobject_count += 1;
                }
                _ => {}
            }
        }

        summary
    }

    pub fn map_object(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_record(guid).map(MapObjectRecord::object)
    }

    pub(super) fn object_is_in_world(&self, guid: ObjectGuid) -> bool {
        self.map_object(guid)
            .is_some_and(|object| object.object().is_in_world())
    }

    pub fn map_object_by_kind(
        &self,
        guid: ObjectGuid,
        allowed: &[AccessorObjectKind],
    ) -> Option<&WorldObject> {
        let record = self.map_object_record(guid)?;
        allowed.contains(&record.kind()).then_some(record.object())
    }

    pub fn typed_player_counts_like_cpp(&self) -> (u32, u32) {
        let mut total = 0u32;
        let mut non_game_masters = 0u32;
        for record in self.entity_world.values() {
            if record.kind() != AccessorObjectKind::Player {
                continue;
            }
            let Some(player) = record.player() else {
                continue;
            };
            total = total.saturating_add(1);
            if !player.is_game_master_like_cpp() {
                non_game_masters = non_game_masters.saturating_add(1);
            }
        }
        (total, non_game_masters)
    }

    pub(super) fn combat_unit_snapshot_like_cpp(
        &self,
        guid: ObjectGuid,
    ) -> Option<CombatUnitSnapshotLikeCpp<'_>> {
        if let Some(player) = self.get_typed_player(guid) {
            return Some(CombatUnitSnapshotLikeCpp {
                guid,
                unit: player.unit(),
                game_master_player: player.is_game_master_like_cpp(),
            });
        }
        self.get_typed_creature(guid)
            .map(|creature| CombatUnitSnapshotLikeCpp {
                guid,
                unit: creature.unit(),
                game_master_player: false,
            })
    }

    pub(super) fn combat_begin_context_like_cpp(
        &self,
        owner: CombatUnitSnapshotLikeCpp<'_>,
        target: CombatUnitSnapshotLikeCpp<'_>,
    ) -> CombatBeginContextLikeCpp {
        let owner_world = owner.unit.world();
        let target_world = target.unit.world();
        CombatBeginContextLikeCpp {
            same_unit: owner.guid == target.guid,
            attacker_in_world: owner_world.object().is_in_world(),
            victim_in_world: target_world.object().is_in_world(),
            attacker_alive: owner.unit.is_alive(),
            victim_alive: target.unit.is_alive(),
            same_map: owner_world.is_in_map(target_world),
            same_phase: owner_world.in_same_phase(target_world),
            attacker_unit_state: owner.unit.unit_state(),
            victim_unit_state: target.unit.unit_state(),
            attacker_combat_disallowed: owner.unit.subsystems().combat.combat_disallowed,
            victim_combat_disallowed: target.unit.subsystems().combat.combat_disallowed,
            relation_represented: false,
            attacker_is_friendly_to_victim: false,
            victim_is_friendly_to_attacker: false,
            attacker_or_owner_player_is_game_master: owner.game_master_player,
            victim_or_owner_player_is_game_master: target.game_master_player,
        }
    }

    pub fn revalidate_all_combat_refs_like_cpp(&mut self) -> Vec<(ObjectGuid, ObjectGuid)> {
        let owner_guids = self.typed_combat_unit_guids_like_cpp();
        let mut invalid = Vec::new();

        for owner_guid in owner_guids {
            let Some(owner) = self.combat_unit_snapshot_like_cpp(owner_guid) else {
                continue;
            };
            let refs: Vec<_> = owner
                .unit
                .subsystems()
                .combat
                .pve_refs
                .keys()
                .chain(owner.unit.subsystems().combat.pvp_refs.keys())
                .copied()
                .collect();

            for target_guid in refs {
                let Some(target) = self.combat_unit_snapshot_like_cpp(target_guid) else {
                    invalid.push((owner_guid, target_guid));
                    continue;
                };
                if !CombatSubsystem::can_begin_combat_like_cpp(
                    self.combat_begin_context_like_cpp(owner, target),
                ) {
                    invalid.push((owner_guid, target_guid));
                }
            }
        }

        for (owner_guid, target_guid) in &invalid {
            if let Some(owner) = self.get_typed_player_mut(*owner_guid) {
                owner
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .purge_combat_ref_like_cpp(*target_guid);
            } else if let Some(owner) = self.get_typed_creature_mut(*owner_guid) {
                owner
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .purge_combat_ref_like_cpp(*target_guid);
            }

            if let Some(target) = self.get_typed_player_mut(*target_guid) {
                target
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .purge_combat_ref_like_cpp(*owner_guid);
            } else if let Some(target) = self.get_typed_creature_mut(*target_guid) {
                target
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .purge_combat_ref_like_cpp(*owner_guid);
            }
        }

        invalid
    }

    pub(super) fn validate_map_object(
        &self,
        object: &WorldObject,
    ) -> Result<(), MapObjectStoreError> {
        if object.map_id() == self.map_id && object.instance_id() == self.instance_id {
            return Ok(());
        }

        Err(MapObjectStoreError::WrongMap {
            guid: object.guid(),
            expected_map_id: self.map_id,
            expected_instance_id: self.instance_id,
            actual_map_id: object.map_id(),
            actual_instance_id: object.instance_id(),
        })
    }

    pub fn get_creature(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_by_kind(guid, &[AccessorObjectKind::Creature])
    }

    pub fn get_typed_creature(&self, guid: ObjectGuid) -> Option<&Creature> {
        let record = self.map_object_record(guid)?;
        if record.kind() != AccessorObjectKind::Creature {
            return None;
        }
        record.creature()
    }

    /// Return an owned transform/vitals view of an exact canonical Creature.
    /// This is the preferred external read seam for systems that do not need the
    /// complete entity and remains compatible with the selected private ECS
    /// backend.
    pub fn creature_transform_vitals_snapshot_like_cpp(
        &self,
        guid: ObjectGuid,
    ) -> Option<CreatureTransformVitalsSnapshotLikeCpp> {
        self.entity_world.creature_transform_vitals_snapshot(guid)
    }

    /// Run a synchronous read against one exact canonical Creature without
    /// exposing the storage representation. `R` is owned independently of the
    /// callback borrow, so a future ECS guard cannot escape this method.
    pub fn with_creature_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        read: impl FnOnce(&Creature) -> R,
    ) -> Option<R> {
        self.entity_world.with_creature(guid, read)
    }

    /// Run one synchronous mutation inside the canonical entity owner and
    /// return only an owned result.
    pub fn with_creature_mut_like_cpp<R>(
        &mut self,
        guid: ObjectGuid,
        write: impl FnOnce(&mut Creature) -> R,
    ) -> Option<R> {
        self.entity_world.with_creature_mut(guid, write)
    }

    pub fn get_typed_creature_mut(&mut self, guid: ObjectGuid) -> Option<&mut Creature> {
        let record = self.entity_world.get_mut(&guid)?;
        if record.kind() != AccessorObjectKind::Creature {
            return None;
        }
        record.creature_mut()
    }

    pub fn get_pet(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_by_kind(guid, &[AccessorObjectKind::Pet])
    }

    pub fn get_typed_pet(&self, guid: ObjectGuid) -> Option<&Pet> {
        let record = self.map_object_record(guid)?;
        if record.kind() != AccessorObjectKind::Pet {
            return None;
        }
        record.pet()
    }

    pub fn get_typed_pet_mut(&mut self, guid: ObjectGuid) -> Option<&mut Pet> {
        let record = self.entity_world.get_mut(&guid)?;
        if record.kind() != AccessorObjectKind::Pet {
            return None;
        }
        record.pet_mut()
    }

    /// Run one synchronous read against an exact canonical Pet without exposing
    /// the map's storage representation or allowing the borrowed entity to
    /// escape. This is the migration-safe equivalent of C++'s typed object-store
    /// lookup for adapter code that returns an owned snapshot.
    pub fn with_pet_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        read: impl FnOnce(&Pet) -> R,
    ) -> Option<R> {
        let record = self.entity_world.get(&guid)?;
        if record.kind() != AccessorObjectKind::Pet {
            return None;
        }
        record.pet().map(read)
    }

    pub fn with_game_object_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        read: impl FnOnce(&GameObject) -> R,
    ) -> Option<R> {
        let record = self.entity_world.get(&guid)?;
        if record.kind() != AccessorObjectKind::GameObject {
            return None;
        }
        record.game_object().map(read)
    }

    /// Read either the exact Creature or Pet body addressed by `guid` while the
    /// callback is in scope. The optional owner is populated only for Pets.
    pub fn with_creature_or_pet_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        read: impl FnOnce(&Creature, Option<ObjectGuid>) -> R,
    ) -> Option<R> {
        let record = self.entity_world.get(&guid)?;
        match record.kind() {
            AccessorObjectKind::Creature => record.creature().map(|creature| read(creature, None)),
            AccessorObjectKind::Pet => record
                .pet()
                .map(|pet| read(pet.creature(), Some(pet.owner_guid()))),
            _ => None,
        }
    }

    /// Read the common WorldObject projection for one of the explicitly
    /// accepted canonical kinds. The callback result must be owned, so this
    /// remains compatible with a guard-based entity backend.
    pub fn with_world_object_by_kinds_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        allowed: &[AccessorObjectKind],
        read: impl FnOnce(&WorldObject) -> R,
    ) -> Option<R> {
        let record = self.entity_world.get(&guid)?;
        allowed
            .contains(&record.kind())
            .then(|| read(record.object()))
    }

    pub fn contains_map_object_like_cpp(&self, guid: ObjectGuid) -> bool {
        self.entity_world.get(&guid).is_some()
    }

    pub fn with_area_trigger_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        read: impl FnOnce(&AreaTrigger) -> R,
    ) -> Option<R> {
        let record = self.entity_world.get(&guid)?;
        if record.kind() != AccessorObjectKind::AreaTrigger {
            return None;
        }
        record.area_trigger().map(read)
    }

    pub fn with_scene_object_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        read: impl FnOnce(&SceneObject) -> R,
    ) -> Option<R> {
        let record = self.entity_world.get(&guid)?;
        if record.kind() != AccessorObjectKind::SceneObject {
            return None;
        }
        record.scene_object().map(read)
    }

    pub fn with_conversation_like_cpp<R>(
        &self,
        guid: ObjectGuid,
        read: impl FnOnce(&Conversation) -> R,
    ) -> Option<R> {
        let record = self.entity_world.get(&guid)?;
        if record.kind() != AccessorObjectKind::Conversation {
            return None;
        }
        record.conversation().map(read)
    }

    /// C++ `MapReference::targetObjectBuildLink` (`Maps/MapReference.cpp:22-28`)
    /// links a Player into `Map::m_mapRefManager` with `insertFirst`, so the
    /// most recently linked Player is visited first by `Map::Update`
    /// (`Maps/Map.cpp:669-680`). Re-linking the same Player moves it to the
    /// front, as unlink-then-link does in C++.
    pub(super) fn link_map_reference_like_cpp(&mut self, guid: ObjectGuid) {
        self.map_reference_order_like_cpp
            .retain(|linked| *linked != guid);
        self.map_reference_order_like_cpp.insert(0, guid);
    }

    /// C++ `MapReference::targetObjectDestroyLink` removing the Player from
    /// `Map::m_mapRefManager`.
    pub(super) fn unlink_map_reference_like_cpp(&mut self, guid: ObjectGuid) {
        self.map_reference_order_like_cpp
            .retain(|linked| *linked != guid);
    }

    /// This map's players in C++ `m_mapRefManager` order: most recently linked
    /// first. This is the order `Map::Update` walks for the session pass; it is
    /// deliberately not a sorted GUID list.
    #[must_use]
    pub fn map_reference_order_like_cpp(&self) -> &[ObjectGuid] {
        &self.map_reference_order_like_cpp
    }

    pub fn get_typed_player(&self, guid: ObjectGuid) -> Option<&Player> {
        let record = self.map_object_record(guid)?;
        if record.kind() != AccessorObjectKind::Player {
            return None;
        }
        record.player()
    }

    pub fn get_typed_player_mut(&mut self, guid: ObjectGuid) -> Option<&mut Player> {
        let record = self.entity_world.get_mut(&guid)?;
        if record.kind() != AccessorObjectKind::Player {
            return None;
        }
        record.player_mut()
    }

    pub fn get_typed_corpse(&self, guid: ObjectGuid) -> Option<&Corpse> {
        let record = self.map_object_record(guid)?;
        if record.kind() != AccessorObjectKind::Corpse {
            return None;
        }
        record.corpse()
    }

    pub fn get_typed_corpse_mut(&mut self, guid: ObjectGuid) -> Option<&mut Corpse> {
        let record = self.entity_world.get_mut(&guid)?;
        if record.kind() != AccessorObjectKind::Corpse {
            return None;
        }
        record.corpse_mut()
    }

    pub fn get_typed_dynamic_object(&self, guid: ObjectGuid) -> Option<&DynamicObject> {
        let record = self.map_object_record(guid)?;
        if record.kind() != AccessorObjectKind::DynamicObject {
            return None;
        }
        record.dynamic_object()
    }

    pub fn get_typed_dynamic_object_mut(&mut self, guid: ObjectGuid) -> Option<&mut DynamicObject> {
        let record = self.entity_world.get_mut(&guid)?;
        if record.kind() != AccessorObjectKind::DynamicObject {
            return None;
        }
        record.dynamic_object_mut()
    }

    pub fn typed_combat_unit_guids_like_cpp(&self) -> Vec<ObjectGuid> {
        self.entity_world
            .iter()
            .filter_map(|(guid, record)| {
                matches!(
                    record.kind(),
                    AccessorObjectKind::Player | AccessorObjectKind::Creature
                )
                .then_some(*guid)
            })
            .collect()
    }

    pub fn typed_pet_guids_like_cpp(&self) -> Vec<ObjectGuid> {
        self.entity_world
            .iter()
            .filter_map(|(guid, record)| {
                (record.kind() == AccessorObjectKind::Pet).then_some(*guid)
            })
            .collect()
    }

    pub fn get_dynamic_object(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_by_kind(guid, &[AccessorObjectKind::DynamicObject])
    }

    pub fn get_corpse(&self, guid: ObjectGuid) -> Option<&WorldObject> {
        self.map_object_by_kind(guid, &[AccessorObjectKind::Corpse])
    }
}
