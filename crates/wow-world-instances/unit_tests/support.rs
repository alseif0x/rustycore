// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Minimal per-domain test host for `#1441` T3b (`wow-world-instances`).
//!
//! `battleground_cx()`, `instance_lock_ops_cx()`, and `instance_difficulty_cx()`
//! explicitly pass `world_test_consumer = true` / `consumer_test = true`,
//! accounting for the `world_test_consumer_like_cpp` test-evidence branches in
//! `battleground_handlers.rs` and `handlers/context.rs`.

use crate::{
    BattlegroundHandlerCxLikeCpp, DungeonFindingHandlerCxLikeCpp,
    InstanceDifficultyHandlerCxLikeCpp, InstanceLockOperationsHandlerCxLikeCpp, InstanceState,
};
use wow_world_core::session::state::{SessionFixtures, SessionWorldConfig};
use wow_world_core::session::{HubMut, HubRef, SessionCatalogs, SessionCore};
use wow_world_entities::WorldEntitiesState;
use wow_world_lifecycle::SessionLifecycleState;
use wow_world_social::SessionSocialLimits;

pub(crate) struct InstancesTestHost {
    pub core: SessionCore,
    pub catalogs: SessionCatalogs,
    pub config: SessionWorldConfig,
    pub fixtures: SessionFixtures,
    pub instances: InstanceState,
    pub social: SessionSocialLimits,
    pub lifecycle: SessionLifecycleState,
    pub world_entities: WorldEntitiesState,
}

impl InstancesTestHost {
    pub(crate) fn new() -> (Self, flume::Receiver<Vec<u8>>) {
        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let (send_tx, send_rx) = flume::unbounded();
        let (cmd_tx, cmd_rx) = flume::bounded(8);
        let conn = wow_session::SessionConnection::new(send_tx, pkt_rx);
        let core = SessionCore::new_for_world_session_like_cpp(
            1,
            "InstancesTest".into(),
            0,
            2,
            2,
            54_261,
            "enUS".into(),
            cmd_tx,
            cmd_rx,
            conn,
            vec![0; 40],
        );
        let host = Self {
            core,
            catalogs: SessionCatalogs::default(),
            config: SessionWorldConfig::default(),
            fixtures: SessionFixtures::default(),
            instances: InstanceState::new_like_cpp(),
            social: SessionSocialLimits::default(),
            lifecycle: SessionLifecycleState::new_like_cpp(),
            world_entities: WorldEntitiesState::new_like_cpp(),
        };
        (host, send_rx)
    }

    pub(crate) fn new_with_realm_send() -> (Self, flume::Receiver<Vec<u8>>, flume::Receiver<Vec<u8>>)
    {
        let (mut host, instance_rx) = Self::new();
        let (realm_tx, realm_rx) = flume::unbounded();
        host.core.install_realm_send_channel_for_test(realm_tx);
        (host, instance_rx, realm_rx)
    }

    pub(crate) fn hub_ref(&self) -> HubRef<'_> {
        HubRef {
            core: &self.core,
            catalogs: &self.catalogs,
            config: &self.config,
            fixtures: &self.fixtures,
        }
    }

    pub(crate) fn hub_mut(&mut self) -> HubMut<'_> {
        HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        }
    }

    pub(crate) fn dungeon_finding_cx(&mut self) -> DungeonFindingHandlerCxLikeCpp<'_> {
        let persistence = self.lifecycle.represented_group_persistence_port_like_cpp();
        DungeonFindingHandlerCxLikeCpp::new(self.hub_mut()).with_group_persistence(persistence)
    }

    pub(crate) fn battleground_cx(&mut self) -> BattlegroundHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        BattlegroundHandlerCxLikeCpp::new(
            hub,
            &self.world_entities,
            &mut self.instances,
            &self.social,
            true,
        )
    }

    pub(crate) fn instance_lock_ops_cx(&mut self) -> InstanceLockOperationsHandlerCxLikeCpp<'_> {
        let player = self.core.instance_player_access_like_cpp();
        let locks = self
            .core
            .instance_lock_manager_access_like_cpp(&self.config);
        let group_owner = self.core.player_group_owner_access_like_cpp();
        let groups = self.core.group_difficulty_access_like_cpp();
        let packets = self.core.packet_publication_access_like_cpp();
        let map_store = self.catalogs.map_store().map(AsRef::as_ref);
        let map_difficulty_store = self.catalogs.map_difficulty_store().map(AsRef::as_ref);
        let difficulty_store = self.catalogs.difficulty_store().map(AsRef::as_ref);
        let game_master_fixture = &self.fixtures.combat.player_game_master_like_cpp;
        InstanceLockOperationsHandlerCxLikeCpp::new(
            &mut self.instances,
            player,
            locks,
            group_owner,
            groups,
            &self.social,
            &self.lifecycle,
            packets,
            map_store,
            map_difficulty_store,
            difficulty_store,
            self.core.canonical_map_manager.as_ref(),
            self.core.player_registry.as_ref(),
            true,
            game_master_fixture,
        )
    }

    pub(crate) fn instance_difficulty_cx(&mut self) -> InstanceDifficultyHandlerCxLikeCpp<'_> {
        let player = self.core.instance_player_access_like_cpp();
        let locks = self
            .core
            .instance_lock_manager_access_like_cpp(&self.config);
        let group_owner = self.core.player_group_owner_access_like_cpp();
        let groups = self.core.group_difficulty_access_like_cpp();
        let packets = self.core.packet_publication_access_like_cpp();
        let map_store = self.catalogs.map_store().map(AsRef::as_ref);
        let map_difficulty_store = self.catalogs.map_difficulty_store().map(AsRef::as_ref);
        let difficulty_store = self.catalogs.difficulty_store().map(AsRef::as_ref);
        InstanceDifficultyHandlerCxLikeCpp::new(
            &mut self.instances,
            player,
            locks,
            group_owner,
            groups,
            &self.social,
            &self.lifecycle,
            packets,
            map_store,
            map_difficulty_store,
            difficulty_store,
            self.core.canonical_map_manager.as_ref(),
            self.core.player_registry.as_ref(),
            true,
        )
    }
}
