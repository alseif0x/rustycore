// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Minimal per-domain test host for `#1441` T3a (`wow-world-lifecycle`).

use crate::{
    AccountDataHandlerCxLikeCpp, BattlenetHandlerCxLikeCpp, ClientStateHandlerCxLikeCpp,
    DataServiceHandlerCxLikeCpp, SessionLifecycleState, SupportHandlerCxLikeCpp,
};
use wow_core::ObjectGuid;
use wow_data::{HotfixBlobCache, TactKeyStore};
use wow_world_core::session::state::{SessionFixtures, SessionWorldConfig};
use wow_world_core::session::{
    HubMut, HubRef, SessionCatalogs, SessionCore, SupportFeaturePolicyLikeCpp,
};

pub(crate) struct LifecycleTestHost {
    pub core: SessionCore,
    pub catalogs: SessionCatalogs,
    pub config: SessionWorldConfig,
    pub fixtures: SessionFixtures,
    pub lifecycle: SessionLifecycleState,
    pub support_policy: SupportFeaturePolicyLikeCpp,
}

impl LifecycleTestHost {
    pub(crate) fn new() -> (Self, flume::Receiver<Vec<u8>>) {
        let (_pkt_tx, pkt_rx) = flume::bounded(8);
        let (send_tx, send_rx) = flume::unbounded();
        let (cmd_tx, cmd_rx) = flume::bounded(8);
        let conn = wow_session::SessionConnection::new(send_tx, pkt_rx);
        let core = SessionCore::new_for_world_session_like_cpp(
            1,
            "LifecycleTest".into(),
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
            lifecycle: SessionLifecycleState::new_like_cpp(),
            support_policy: SupportFeaturePolicyLikeCpp::default(),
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

    pub(crate) fn set_player_guid(&mut self, guid: Option<ObjectGuid>) {
        self.core.player_guid = guid;
        if let Some(g) = guid {
            self.core.account_state.recent_player_guid_low_like_cpp = g.counter() as u64;
        }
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

    pub(crate) fn account_data_cx(&mut self) -> AccountDataHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        AccountDataHandlerCxLikeCpp::new(&mut self.lifecycle, hub)
    }

    pub(crate) fn client_state_cx(&mut self) -> ClientStateHandlerCxLikeCpp<'_> {
        ClientStateHandlerCxLikeCpp::new(self.hub_mut())
    }

    pub(crate) fn support_cx(&mut self) -> SupportHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &mut self.catalogs,
            config: &mut self.config,
            fixtures: &mut self.fixtures,
        };
        SupportHandlerCxLikeCpp::new(&mut self.lifecycle, hub, &self.support_policy)
    }

    pub(crate) fn battlenet_cx(&mut self) -> BattlenetHandlerCxLikeCpp<'_> {
        BattlenetHandlerCxLikeCpp::new(self.hub_mut())
    }

    pub(crate) fn data_service_cx<'a>(
        &'a mut self,
        hotfixes: &'a HotfixBlobCache,
        tact_keys: &'a TactKeyStore,
    ) -> DataServiceHandlerCxLikeCpp<'a> {
        DataServiceHandlerCxLikeCpp::new(self.hub_mut(), hotfixes, tact_keys)
    }
}
