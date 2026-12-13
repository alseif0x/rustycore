//! Load-authority sequencing: beginning a hydration, completing it and the
//! guard that proves the represented state is authoritative.
//!
//! Moved out of the Session root under #609. Behaviour is preserved; the
//! #585 identity-hydration ordering is unchanged.

use super::*;

impl WorldSession {
    #[cfg(test)]
    pub(in crate::session) fn fixture_begin_trait_config_authority_load_like_cpp(&mut self) {
        let _ = self.mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.begin_trait_authority_load_like_cpp();
        });
        self.core
            .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
    }
    #[cfg(test)]
    pub(in crate::session) fn fixture_complete_trait_config_authority_load_like_cpp(
        &mut self,
        configs: impl IntoIterator<Item = (i32, i32, i32, i32)>,
        entries_empty: bool,
    ) -> bool {
        self.core
            .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
        let mut exact_configs = BTreeMap::new();
        for (config_id, config_type, specialization_id, combat_flags) in configs {
            if config_id <= 0
                || exact_configs
                    .insert(
                        config_id,
                        (config_type, specialization_id, combat_flags).into(),
                    )
                    .is_some()
            {
                self.fixture_begin_trait_config_authority_load_like_cpp();
                return false;
            }
        }

        self.mutate_player_spell_runtime_like_cpp(|runtime| {
            runtime.complete_trait_authority_load_like_cpp(exact_configs, entries_empty);
        })
        .is_some()
    }
}
