use crate::InstanceState;
use wow_constants::object::TypeId;
use wow_data::{
    DISABLE_TYPE_MAP, DisableWorldObjectRefLikeCpp, MAP_ARENA_LIKE_CPP, MAP_BATTLEGROUND_LIKE_CPP,
};
use wow_world_core::session::HubRef;

/// Project exact `MapStore` + `MapDifficultyStore` rows into `wow_instances::MapDb2Entries`.
pub fn map_db2_entries_from_stores_like_cpp(
    map_store: &wow_data::MapStore,
    map_difficulty_store: &wow_data::MapDifficultyStore,
    map_id: u32,
    difficulty_id: u8,
) -> Option<wow_instances::MapDb2Entries> {
    let map = map_store.get(map_id)?;
    let map_difficulty = map_difficulty_store.get(map_id, difficulty_id)?;
    Some(wow_instances::MapDb2Entries::from_raw_fields_like_cpp(
        map_id,
        difficulty_id,
        u32::from(map_difficulty.lock_id),
        map_difficulty.reset_interval,
        map_difficulty.max_players,
        map.is_flex_locking(),
        map_difficulty.is_using_encounter_locks(),
    ))
}

/// Project exact downscaled `MapStore` + `MapDifficultyStore` rows into
/// `wow_instances::MapDb2Entries` (`InstanceState::create_map_db2_entries_from_stores_like_cpp`).
pub fn map_db2_entries_downscaled_from_stores_like_cpp(
    map_store: &wow_data::MapStore,
    map_difficulty_store: &wow_data::MapDifficultyStore,
    difficulty_store: &wow_data::DifficultyStore,
    map_id: u32,
    difficulty_id: wow_map::Difficulty,
) -> Option<wow_instances::MapDb2Entries> {
    let map = map_store.get(map_id)?;
    let (map_difficulty, effective_difficulty_id) = map_difficulty_store
        .downscaled_for_map_like_cpp(map_id, difficulty_id, difficulty_store)?;
    Some(wow_instances::MapDb2Entries::from_raw_fields_like_cpp(
        map_id,
        effective_difficulty_id,
        u32::from(map_difficulty.lock_id),
        map_difficulty.reset_interval,
        map_difficulty.max_players,
        map.is_flex_locking(),
        map_difficulty.is_using_encounter_locks(),
    ))
}

impl InstanceState {
    pub fn create_map_db2_entries_like_cpp(
        &self,
        hub: HubRef<'_>,
        map_id: u32,
        difficulty_id: wow_map::Difficulty,
    ) -> Option<wow_instances::MapDb2Entries> {
        map_db2_entries_downscaled_from_stores_like_cpp(
            hub.catalogs.map_store()?.as_ref(),
            hub.catalogs.map_difficulty_store()?.as_ref(),
            hub.catalogs.difficulty_store()?.as_ref(),
            map_id,
            difficulty_id,
        )
    }

    /// Resolve the existing downscaled map/difficulty row from the selected
    /// catalog references supplied by the application handler.
    pub fn create_map_db2_entries_from_stores_like_cpp(
        &self,
        map_store: &wow_data::MapStore,
        map_difficulty_store: &wow_data::MapDifficultyStore,
        difficulty_store: &wow_data::DifficultyStore,
        map_id: u32,
        difficulty_id: wow_map::Difficulty,
    ) -> Option<wow_instances::MapDb2Entries> {
        map_db2_entries_downscaled_from_stores_like_cpp(
            map_store,
            map_difficulty_store,
            difficulty_store,
            map_id,
            difficulty_id,
        )
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn represented_reveal_world_map_overlay_criteria_like_cpp(&self) -> &[u32] {
        &self.represented_reveal_world_map_overlay_criteria_like_cpp
    }

    pub fn is_disabled_map_type_for_player_like_cpp(
        &self,
        hub: HubRef<'_>,
        disable_type: u32,
        map_id: u32,
    ) -> bool {
        let Some(disable_mgr) = hub.catalogs.disable_mgr() else {
            return false;
        };
        let Some(map_store) = hub.catalogs.map_store() else {
            return false;
        };

        let current_map_id = u32::from(hub.core.player_map_id_like_cpp());
        let Some((_, area_id)) = hub.player_zone_area_like_cpp() else {
            return true;
        };
        let current_map_instance_type = map_store
            .get(current_map_id)
            .map(|entry| entry.instance_type);

        disable_mgr.is_disabled_for_like_cpp(
            disable_type,
            map_id,
            Some(DisableWorldObjectRefLikeCpp {
                type_id: TypeId::Player,
                map_id: current_map_id,
                area_id,
                is_pet: false,
                is_battle_arena: current_map_instance_type == Some(MAP_ARENA_LIKE_CPP),
                is_battleground: current_map_instance_type == Some(MAP_BATTLEGROUND_LIKE_CPP),
                player_map_difficulty: None,
            }),
            0,
            Some(map_store.as_ref()),
        )
    }

    pub fn is_map_disabled_for_player_like_cpp(&self, hub: HubRef<'_>, map_id: u32) -> bool {
        self.is_disabled_map_type_for_player_like_cpp(hub, DISABLE_TYPE_MAP, map_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_instances::{MapDb2Entries, MapDifficultyResetInterval};

    #[test]
    fn create_map_db2_entries_from_downscaled_stores_matches_cpp_fields() {
        let maps = wow_data::MapStore::from_entries([wow_data::MapEntry {
            id: 33,
            instance_type: wow_data::map::MAP_INSTANCE,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }]);
        let difficulties = wow_data::DifficultyStore::from_entries([
            wow_data::DifficultyEntry {
                id: 5,
                instance_type: 1,
                flags: 0,
                fallback_difficulty_id: 2,
                toggle_difficulty_id: 0,
            },
            wow_data::DifficultyEntry {
                id: 2,
                instance_type: 1,
                flags: 0,
                fallback_difficulty_id: 1,
                toggle_difficulty_id: 0,
            },
        ]);
        let map_difficulties =
            wow_data::MapDifficultyStore::from_entries([wow_data::MapDifficultyEntry {
                id: 900,
                message: String::new(),
                map_id: 33,
                difficulty_id: 2,
                lock_id: 9,
                reset_interval: 1,
                max_players: 5,
                flags: wow_data::map::MAP_DIFFICULTY_FLAG_USE_LOOT_BASED_LOCK,
            }]);

        let state = InstanceState::new_like_cpp();
        let entries = state
            .create_map_db2_entries_from_stores_like_cpp(
                &maps,
                &map_difficulties,
                &difficulties,
                33,
                5,
            )
            .unwrap();

        assert_eq!(
            entries,
            MapDb2Entries {
                map_id: 33,
                difficulty_id: 2,
                lock_id: 9,
                reset_interval: MapDifficultyResetInterval::Daily,
                max_players: 5,
                is_flex_locking: false,
                is_using_encounter_locks: true,
            }
        );
    }
}
