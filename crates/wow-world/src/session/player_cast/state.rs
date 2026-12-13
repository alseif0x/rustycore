//! Canonical Player/Unit cast state adapters and existing driver entry points.

use super::*;

impl WorldSession {
    /// The driver's entry to the pending-request tick, moved to
    /// `wow_world_application` (#1363 slice 12b7).
    pub(crate) async fn tick_pending_spell_cast_request_with_generator_like_cpp(
        &mut self,
        item_guid_generator: &wow_core::ObjectGuidGenerator,
        creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    ) {
        wow_world_application::tick_pending_spell_cast_request_with_generator_like_cpp(
            self,
            item_guid_generator,
            creature_spawn_catalogs,
        )
        .await
    }

    #[cfg(test)]
    pub(crate) async fn tick_pending_spell_cast_request_like_cpp(&mut self) {
        let generators = crate::handlers::test_support::session_shim_helpers_12::id_gens(self);
        let creature_spawn_catalogs =
            crate::handlers::test_support::session_helpers::creature_spawn_catalogs(self);
        self.tick_pending_spell_cast_request_with_generator_like_cpp(
            generators.item.as_ref(),
            &creature_spawn_catalogs,
        )
        .await;
    }
}
