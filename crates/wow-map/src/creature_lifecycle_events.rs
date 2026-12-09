//! Map-owned `creature.added_to_world` and `creature.died` transition events (#1462).
//!
//! Collected directly where a creature enters a map (`add_map_object_record_to_map_like_cpp`
//! and canonical incarnation admission) and at the kill transition into `JUST_DIED`,
//! independent of any map update selection or player proximity. `wow-map` stays free of
//! any module-API dependency; the composition root drains these plain records after
//! releasing its map guard and dispatches them to linked modules.
//!
//! When recording is disabled (the zero-module path), every recorder returns before
//! allocating or pushing anything.

use wow_core::{ObjectGuid, Position};
use wow_entities::Creature;

use crate::map::{GridLifecycle, Map, TerrainGridLoader};

/// Which `creature.*` lifecycle transition a [`CreatureModuleEventLikeCpp`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureModuleEventKindLikeCpp {
    /// AzerothCore `AllCreatureScript::OnCreatureAddWorld` (`Creature::AddToWorld`).
    AddedToWorld,
    /// AzerothCore `UnitScript::OnUnitDeath`, raised only from `Unit::Kill`
    /// (`Unit.cpp:14307`), once per transition from alive into `JUST_DIED`.
    Died,
}

/// Plain-data summary of one creature transition observed on a canonical map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreatureModuleEventLikeCpp {
    pub kind: CreatureModuleEventKindLikeCpp,
    pub guid: ObjectGuid,
    pub entry: u32,
    pub map_id: u16,
    pub instance_id: u32,
    pub position: Position,
}

/// Per-map queue of unreported creature lifecycle transitions.
#[derive(Debug, Default)]
pub(crate) struct CreatureLifecycleEventBufferLikeCpp {
    record: bool,
    pending: Vec<CreatureModuleEventLikeCpp>,
}

impl CreatureLifecycleEventBufferLikeCpp {
    pub(crate) fn set_record(&mut self, enabled: bool) {
        self.record = enabled;
        if !enabled {
            self.pending.clear();
        }
    }

    pub(crate) fn is_recording(&self) -> bool {
        self.record
    }

    pub(crate) fn record_added_to_world(
        &mut self,
        map_id: u32,
        instance_id: u32,
        guid: ObjectGuid,
        entry: u32,
        position: Position,
    ) {
        if !self.record {
            return;
        }
        let Ok(map_id) = u16::try_from(map_id) else {
            return;
        };
        self.pending.push(CreatureModuleEventLikeCpp {
            kind: CreatureModuleEventKindLikeCpp::AddedToWorld,
            guid,
            entry,
            map_id,
            instance_id,
            position,
        });
    }

    pub(crate) fn record_died(
        &mut self,
        map_id: u32,
        instance_id: u32,
        guid: ObjectGuid,
        entry: u32,
        position: Position,
    ) {
        if !self.record {
            return;
        }
        let Ok(map_id) = u16::try_from(map_id) else {
            return;
        };
        self.pending.push(CreatureModuleEventLikeCpp {
            kind: CreatureModuleEventKindLikeCpp::Died,
            guid,
            entry,
            map_id,
            instance_id,
            position,
        });
    }

    pub(crate) fn record_pending_died_from_creature(
        &mut self,
        map_id: u32,
        instance_id: u32,
        creature: &mut Creature,
    ) {
        if !std::mem::take(
            &mut creature
                .runtime_state_mut()
                .module_died_event_pending_like_cpp,
        ) {
            return;
        }
        self.record_died(
            map_id,
            instance_id,
            creature.guid(),
            creature.entry(),
            creature.position(),
        );
    }

    pub(crate) fn drain(&mut self) -> Vec<CreatureModuleEventLikeCpp> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        std::mem::take(&mut self.pending)
    }

    pub(crate) fn drain_into(&mut self, out: &mut Vec<CreatureModuleEventLikeCpp>) {
        if !self.pending.is_empty() {
            out.append(&mut self.pending);
        }
    }
}

impl<Terrain: TerrainGridLoader, Lifecycle: GridLifecycle> Map<Terrain, Lifecycle> {
    pub fn set_record_creature_lifecycle_events_like_cpp(&mut self, enabled: bool) {
        self.creature_lifecycle_events_like_cpp.set_record(enabled);
    }

    pub fn record_creature_lifecycle_events_enabled_like_cpp(&self) -> bool {
        self.creature_lifecycle_events_like_cpp.is_recording()
    }

    pub fn record_creature_added_to_world_event_like_cpp(
        &mut self,
        guid: ObjectGuid,
        entry: u32,
        position: Position,
    ) {
        let map_id = self.map_id();
        let instance_id = self.instance_id();
        self.creature_lifecycle_events_like_cpp
            .record_added_to_world(map_id, instance_id, guid, entry, position);
    }

    pub fn record_pending_creature_died_event_like_cpp(&mut self, guid: ObjectGuid) {
        let map_id = self.map_id();
        let instance_id = self.instance_id();
        let Some(creature) = self.get_typed_creature_mut(guid) else {
            return;
        };
        if !std::mem::take(
            &mut creature
                .runtime_state_mut()
                .module_died_event_pending_like_cpp,
        ) {
            return;
        }
        let entry = creature.entry();
        let position = creature.position();
        self.creature_lifecycle_events_like_cpp.record_died(
            map_id,
            instance_id,
            guid,
            entry,
            position,
        );
    }

    pub fn drain_creature_lifecycle_events_like_cpp(&mut self) -> Vec<CreatureModuleEventLikeCpp> {
        self.creature_lifecycle_events_like_cpp.drain()
    }

    pub(crate) fn drain_creature_lifecycle_events_into_like_cpp(
        &mut self,
        out: &mut Vec<CreatureModuleEventLikeCpp>,
    ) {
        self.creature_lifecycle_events_like_cpp.drain_into(out);
    }

    pub(crate) fn record_storage_creature_add_to_world_like_cpp(
        &mut self,
        guid: ObjectGuid,
    ) -> Option<wow_entities::UnitAddToWorldOutcomeLikeCpp> {
        let (outcome, entry, position) = {
            let creature = self.get_typed_creature_mut(guid)?;
            creature
                .runtime_state_mut()
                .module_added_to_world_pending_like_cpp = true;
            (
                creature.unit_mut().add_to_world_like_cpp(),
                creature.entry(),
                creature.position(),
            )
        };
        let map_id = self.map_id();
        let instance_id = self.instance_id();
        self.creature_lifecycle_events_like_cpp
            .record_added_to_world(map_id, instance_id, guid, entry, position);
        Some(outcome)
    }

    pub(crate) fn record_lent_creature_died_like_cpp(&mut self, creature: &mut Creature) {
        let map_id = self.map_id();
        let instance_id = self.instance_id();
        self.creature_lifecycle_events_like_cpp
            .record_pending_died_from_creature(map_id, instance_id, creature);
    }

    pub(crate) fn record_removed_record_creature_died_like_cpp(
        &mut self,
        record: &mut wow_entities::MapObjectRecord,
    ) {
        if let Some(creature) = record.creature_mut() {
            let map_id = self.map_id();
            let instance_id = self.instance_id();
            self.creature_lifecycle_events_like_cpp
                .record_pending_died_from_creature(map_id, instance_id, creature);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::MapManager;
    use crate::map::LoadedGridRespawnRecordsLikeCpp;
    use crate::spawn::{
        SpawnData, SpawnGroupFlags, SpawnGroupMemberRow, SpawnGroupTemplateData, SpawnObjectType,
        SpawnPosition, SpawnStore,
    };
    use std::collections::BTreeMap;
    use wow_constants::DeathState;
    use wow_entities::{Creature, MapObjectRecord};

    fn make_creature(
        map_id: u16,
        instance_id: u32,
        counter: i64,
        entry: u32,
        pos: Position,
    ) -> Creature {
        let guid = ObjectGuid::create_creature_like_cpp(0, map_id, entry, counter);
        let mut creature = Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(entry);
        creature
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        creature.unit_mut().world_mut().relocate(pos);
        creature.unit_mut().set_death_state(DeathState::Alive);
        creature.unit_mut().set_max_health(100);
        creature.unit_mut().set_health(100);
        creature
    }

    #[test]
    fn zero_module_mode_records_nothing_across_adds_and_kills() {
        let mut manager = MapManager::new(300_000, 100);
        let map = manager.create_world_map(0, 0);
        let creature = make_creature(0, 0, 101, 299, Position::new(-8900.0, -130.0, 82.0, 0.0));
        let guid = creature.guid();
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
        let (mut lent, origin) = map.map_mut().lend_creature_like_cpp(guid).unwrap();
        lent.set_kill_death_state_runtime_like_cpp(1_000);
        let _ = map.map_mut().return_lent_creature_like_cpp(lent, origin);

        assert!(
            manager
                .drain_creature_lifecycle_events_like_cpp()
                .is_empty()
        );
    }

    #[test]
    fn added_and_removed_between_ticks_outside_any_selection_reports_once() {
        let mut manager =
            MapManager::new(300_000, 100).with_record_creature_lifecycle_events_like_cpp(true);
        let map = manager.create_world_map(0, 0);
        let pos = Position::new(-8900.0, -130.0, 82.0, 1.5);
        let creature = make_creature(0, 0, 102, 299, pos);
        let guid = creature.guid();

        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
        // Remove the creature before any tick or update selection ever visits it.
        let removed = map.map_mut().remove_map_object(guid);
        assert!(removed.is_some());

        let first = manager.drain_creature_lifecycle_events_like_cpp();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].kind, CreatureModuleEventKindLikeCpp::AddedToWorld);
        assert_eq!(first[0].guid, guid);
        assert_eq!(first[0].entry, 299);
        assert_eq!(first[0].map_id, 0);
        assert_eq!(first[0].instance_id, 0);
        assert_eq!(first[0].position, pos);
        assert!(
            manager
                .drain_creature_lifecycle_events_like_cpp()
                .is_empty()
        );
    }

    #[test]
    fn kill_then_remove_reports_added_and_died_in_order_exactly_once() {
        let mut manager =
            MapManager::new(300_000, 100).with_record_creature_lifecycle_events_like_cpp(true);
        let map = manager.create_world_map(1, 7);
        let pos = Position::new(10.0, 20.0, 30.0, 0.5);
        let creature = make_creature(1, 7, 103, 500, pos);
        let guid = creature.guid();

        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
        let (mut lent, origin) = map.map_mut().lend_creature_like_cpp(guid).unwrap();
        lent.set_kill_death_state_runtime_like_cpp(2_000);
        // Second call while already JustDied must not duplicate the event.
        lent.set_kill_death_state_runtime_like_cpp(2_001);
        let _ = map.map_mut().return_lent_creature_like_cpp(lent, origin);
        let _ = map.map_mut().remove_map_object(guid);

        let events = manager.drain_creature_lifecycle_events_like_cpp();
        let kinds: Vec<_> = events.iter().map(|e| (e.kind, e.guid, e.entry)).collect();
        assert_eq!(
            kinds,
            vec![
                (CreatureModuleEventKindLikeCpp::AddedToWorld, guid, 500),
                (CreatureModuleEventKindLikeCpp::Died, guid, 500),
            ]
        );
        assert!(
            manager
                .drain_creature_lifecycle_events_like_cpp()
                .is_empty()
        );
    }

    #[test]
    fn forced_despawn_and_direct_kill_before_remove_preserve_exact_semantics() {
        let mut manager =
            MapManager::new(300_000, 100).with_record_creature_lifecycle_events_like_cpp(true);
        let map = manager.create_world_map(0, 0);
        let pos = Position::new(1.0, 2.0, 3.0, 0.0);

        let forced = make_creature(0, 0, 104, 601, pos);
        let forced_guid = forced.guid();
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(forced).unwrap())
            .unwrap();
        map.map_mut()
            .get_typed_creature_mut(forced_guid)
            .unwrap()
            .forced_despawn_runtime(0, 0, 100);
        let _ = map.map_mut().remove_map_object(forced_guid);

        let killed = make_creature(0, 0, 105, 602, pos);
        let killed_guid = killed.guid();
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(killed).unwrap())
            .unwrap();
        map.map_mut()
            .get_typed_creature_mut(killed_guid)
            .unwrap()
            .set_kill_death_state_runtime_like_cpp(100);
        let _ = map.map_mut().remove_map_object(killed_guid);

        let events = manager.drain_creature_lifecycle_events_like_cpp();
        let kinds: Vec<_> = events.iter().map(|e| (e.kind, e.guid)).collect();
        assert_eq!(
            kinds,
            vec![
                (CreatureModuleEventKindLikeCpp::AddedToWorld, forced_guid),
                (CreatureModuleEventKindLikeCpp::AddedToWorld, killed_guid),
                (CreatureModuleEventKindLikeCpp::Died, killed_guid),
            ]
        );
    }

    #[test]
    fn spawn_group_and_destroyed_map_events_are_preserved_without_players() {
        let mut manager =
            MapManager::new(300_000, 100).with_record_creature_lifecycle_events_like_cpp(true);
        let map = manager.create_world_map(530, 42);
        let pos = Position::new(100.0, 200.0, 50.0, 0.0);
        let group = SpawnGroupTemplateData {
            group_id: 77,
            name: "test_group".to_owned(),
            map_id: 530,
            flags: SpawnGroupFlags::NONE,
        };
        let spawn_id = 9001;
        let expected_guid = ObjectGuid::create_creature_like_cpp(0, 530, 707, 106);

        let mut store = SpawnStore::new();
        let mut templates = BTreeMap::from([(group.group_id, group.clone())]);
        let data = SpawnData {
            object_type: SpawnObjectType::Creature,
            spawn_id,
            map_id: 530,
            db_data: true,
            spawn_group: SpawnGroupTemplateData::default_group(),
            id: 707,
            spawn_point: SpawnPosition::new(pos.x, pos.y, pos.z, pos.orientation),
            phase_use_flags: 0,
            phase_id: 0,
            phase_group: 0,
            terrain_swap_map: 0,
            pool_id: 0,
            spawn_time_secs: 60,
            spawn_difficulties: vec![0, 1],
            script_id: 0,
            string_id: String::new(),
        };
        store.add_object_spawn(&data, |_| false);
        store.apply_spawn_groups_like_cpp(
            &mut templates,
            vec![SpawnGroupMemberRow {
                group_id: group.group_id,
                spawn_type: SpawnObjectType::Creature as u8,
                spawn_id,
            }],
        );
        let resolved_group = templates.get(&group.group_id).cloned();

        map.map_mut().load_grid(pos.x, pos.y);
        let outcome = map
            .map_mut()
            .spawn_group_spawn_loaded_grid_records_like_cpp(
                resolved_group.as_ref(),
                false,
                false,
                &store,
                |_map, _object_type, _spawn_id, _force| {
                    Some(LoadedGridRespawnRecordsLikeCpp::primary_only(
                        MapObjectRecord::new_creature(make_creature(530, 42, 106, 707, pos))
                            .unwrap(),
                    ))
                },
            );
        assert_eq!(outcome.executed_loaded_grid_spawns, 1);

        // Destroy the empty map before draining; events must still survive.
        assert!(manager.destroy_map(530, 42));

        let events = manager.drain_creature_lifecycle_events_like_cpp();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, CreatureModuleEventKindLikeCpp::AddedToWorld);
        assert_eq!(events[0].guid, expected_guid);
        assert_eq!(events[0].entry, 707);
        assert_eq!(events[0].map_id, 530);
        assert_eq!(events[0].instance_id, 42);
    }
}
