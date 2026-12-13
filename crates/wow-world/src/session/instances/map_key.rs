//! Map key resolution used by the represented Session.
//!
//! Moved out of the Session root under #613. Behaviour is preserved; the
//! canonical owner of this state is unchanged.

use super::*;

impl WorldSession {
    pub fn set_vmap_indoor_check_like_cpp(&mut self, enabled: bool) {
        self.config.vmap_indoor_check_like_cpp = enabled;
    }
    pub fn set_mmap_runtime_config_like_cpp(&mut self, config: MMapRuntimeConfigLikeCpp) {
        self.config.mmap_runtime_config_like_cpp = config;
    }
    pub fn set_map_store(&mut self, store: Arc<MapStore>) {
        self.core
            .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
        self.catalogs.maps.store = Some(store);
    }
    /// Set the immutable C++ `sDungeonEncounterStore` catalog used by
    /// `Player::IsLockedToDungeonEncounter`.
    pub fn set_dungeon_encounter_store(&mut self, store: Arc<DungeonEncounterStore>) {
        self.catalogs.dungeon_encounter_store = Some(store);
    }
}
