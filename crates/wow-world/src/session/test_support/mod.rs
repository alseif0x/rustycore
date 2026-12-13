//! Test-only Session fixtures and accessors.
//!
//! Separated from the Session root under #632.

use super::*;

impl WorldSession {
    pub(in crate::session) fn player_bootstrap_attached_for_test_like_cpp(&self) -> bool {
        #[cfg(test)]
        {
            return self.core.player_bootstrap_attached_like_cpp;
        }
        #[cfg(not(test))]
        {
            false
        }
    }
}

#[cfg(test)]
pub(crate) fn area_trigger_script_dispatcher_for_test(
    s: &WorldSession,
) -> Option<AreaTriggerScriptDispatcherLikeCpp> {
    s.view.area_trigger_script_dispatcher_like_cpp.clone()
}

#[cfg(test)]
pub(crate) fn build_initial_player_for_owner_for_test(
    s: &WorldSession,
    k: wow_map::MapKey,
    p: Option<Position>,
) -> Option<Player> {
    s.build_initial_player_for_owner_like_cpp(k, p)
}

#[cfg(test)]
pub(crate) fn install_detached_canonical_player_from_session_for_test(
    s: &mut WorldSession,
    p: Position,
) -> bool {
    s.install_detached_canonical_player_from_session_like_cpp(p)
}

#[cfg(test)]
pub(crate) fn insert_taxi_node_map_id_for_test(s: &mut WorldSession, n: u32, m: u16) {
    s.view.taxi_node_map_ids_like_cpp.insert(n, m);
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn poll_instance_link_for_test(
    s: &mut WorldSession,
    item_gen: &wow_core::ObjectGuidGenerator,
    spawns: &CreatureSpawnCatalogsLikeCpp,
    bootstrap: &PlayerBootstrapCatalogsLikeCpp,
    rest_rates: &PlayerRestRatePolicyLikeCpp,
    progression: &ProgressionCatalogsLikeCpp,
    feature_policy: &SupportFeaturePolicyLikeCpp,
    grid_loader: &wow_world_core::session::map_admission::PlayerGridLoadResolverLikeCpp,
) {
    s.poll_instance_link_with_catalogs_like_cpp(
        item_gen,
        spawns,
        bootstrap,
        rest_rates,
        progression,
        feature_policy,
        grid_loader,
    )
    .await;
}
