// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Narrow read-only / publication capability view over [`HubRef`] for
//! `wow-world-loot-ops` loot handlers (#1451).
//!
//! Keeps `HubRef` (and therefore `&SessionCore`) private to `wow-world-loot`
//! so loot handlers can only reach the specific session reads and packet
//! sinks required by the C++ `LootHandler.cpp` bodies.

use std::sync::Arc;

use wow_constants::InventoryResult;
use wow_core::{ObjectGuid, Position};
use wow_packet::ServerPacket;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::mailbox::SessionCommand;
use wow_world_core::session::{HubRef, SessionCatalogs};

mod sealed {
    use wow_world_core::session::HubRef;

    pub trait LootHubRefSealed<'a> {
        fn into_hub_ref(self) -> HubRef<'a>;
    }

    impl<'a> LootHubRefSealed<'a> for HubRef<'a> {
        fn into_hub_ref(self) -> HubRef<'a> {
            self
        }
    }

    impl<'a> LootHubRefSealed<'a> for super::LootHubAccessLikeCpp<'a> {
        fn into_hub_ref(self) -> HubRef<'a> {
            self.hub
        }
    }
}

pub(crate) fn into_hub_ref<'a>(arg: impl LootHubRefArgLikeCpp<'a>) -> HubRef<'a> {
    sealed::LootHubRefSealed::into_hub_ref(arg)
}

/// Sealed argument trait allowing `LootState` helpers to accept either a
/// full [`HubRef`] (from `wow-world` / tests) or a narrowed
/// [`LootHubAccessLikeCpp`] (from `wow-world-loot-ops`) without exposing
/// `&SessionCore` to `wow-world-loot-ops`.
pub trait LootHubRefArgLikeCpp<'a>: sealed::LootHubRefSealed<'a> {}

impl<'a> LootHubRefArgLikeCpp<'a> for HubRef<'a> {}
impl<'a> LootHubRefArgLikeCpp<'a> for LootHubAccessLikeCpp<'a> {}

/// Narrow read-only and packet-publication view over a session hub for loot
/// handlers (#1451). Holds `HubRef` privately so callers cannot reach `.core`.
#[derive(Clone, Copy)]
pub struct LootHubAccessLikeCpp<'a> {
    hub: HubRef<'a>,
}

impl<'a> LootHubAccessLikeCpp<'a> {
    #[must_use]
    pub const fn new(hub: HubRef<'a>) -> Self {
        Self { hub }
    }

    pub(crate) fn as_hub_ref(&self) -> HubRef<'a> {
        self.hub
    }

    #[must_use]
    pub fn player_guid(&self) -> Option<ObjectGuid> {
        self.hub.core.player_guid()
    }

    #[must_use]
    pub fn account_id(&self) -> u32 {
        self.hub.core.account_id
    }

    #[must_use]
    pub fn is_group_master_looter_like_cpp(
        &self,
        group_guid: u64,
        player_guid: ObjectGuid,
        master_loot_method: u8,
    ) -> bool {
        self.hub
            .core
            .group_registry()
            .and_then(|registry| registry.get(&group_guid))
            .is_some_and(|group| {
                group.loot_method == master_loot_method && group.master_looter_guid == player_guid
            })
    }

    #[must_use]
    pub fn is_group_member_like_cpp(&self, group_guid: u64, target: ObjectGuid) -> bool {
        self.hub
            .core
            .group_registry()
            .and_then(|registry| registry.get(&group_guid))
            .is_some_and(|group| group.members.contains(&target))
    }

    #[must_use]
    pub fn group_member_guids_like_cpp(&self, group_guid: u64) -> Option<Vec<ObjectGuid>> {
        self.hub
            .core
            .group_registry()?
            .get(&group_guid)
            .map(|group| group.members.clone())
    }

    #[must_use]
    pub fn player_registry(&self) -> Option<&'a Arc<PlayerRegistry>> {
        self.hub.core.player_registry()
    }

    #[must_use]
    pub fn player_map_id_like_cpp(&self) -> u16 {
        self.hub.core.player_map_id_like_cpp()
    }

    #[must_use]
    pub fn current_canonical_player_instance_id_like_cpp(&self) -> Option<u32> {
        self.hub
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
    }

    #[must_use]
    pub fn player_position_like_cpp(&self) -> Option<Position> {
        self.hub.player_position_like_cpp()
    }

    #[must_use]
    pub fn resolved_player_is_alive_like_cpp(&self) -> Option<bool> {
        self.hub.resolved_player_is_alive_like_cpp()
    }

    #[must_use]
    pub fn enable_ae_loot_like_cpp(&self) -> bool {
        self.hub.config.enable_ae_loot_like_cpp()
    }

    #[must_use]
    pub fn current_map_is_dungeon_like_cpp(&self) -> bool {
        self.hub
            .catalogs
            .maps
            .store
            .as_ref()
            .and_then(|store| store.get(u32::from(self.hub.core.player_map_id_like_cpp())))
            .map(|entry| entry.is_dungeon())
            .unwrap_or(false)
    }

    pub fn send_packet<P: ServerPacket>(&self, packet: &P) -> bool {
        self.hub.core.send_packet(packet)
    }

    pub fn send_equip_error(
        &self,
        result: InventoryResult,
        item1: Option<ObjectGuid>,
        item2: Option<ObjectGuid>,
        required_level: u32,
        limit_category: u32,
    ) {
        self.hub
            .core
            .send_equip_error(result, item1, item2, required_level, limit_category);
    }

    #[must_use]
    pub fn session_command_tx_clone(&self) -> flume::Sender<SessionCommand> {
        self.hub.core.session_command_tx.clone()
    }

    #[must_use]
    pub fn can_earn_loot_money_criteria(&self) -> bool {
        self.hub.can_earn_loot_money_criteria()
    }

    #[must_use]
    pub fn client_has_visible_guid_like_cpp(&self, guid: ObjectGuid) -> bool {
        self.hub.core.client_visible_guids_like_cpp.contains(&guid)
    }

    #[must_use]
    pub fn catalogs(&self) -> &'a SessionCatalogs {
        self.hub.catalogs
    }

    #[must_use]
    pub fn canonical_gameobject_loot_position_and_owner_like_cpp(
        &self,
        guid: ObjectGuid,
    ) -> (Option<Position>, Option<ObjectGuid>) {
        let Some(map_key) = self
            .hub
            .core
            .canonical_object_lookup_map_key_like_cpp(u32::from(
                self.hub.core.player_map_id_like_cpp(),
            ))
        else {
            return (None, None);
        };
        let Some(manager) = self.hub.core.canonical_map_manager.as_ref() else {
            return (None, None);
        };
        let Ok(manager) = manager.lock() else {
            return (None, None);
        };
        let Some(map) = manager.find_map(map_key.map_id, map_key.instance_id) else {
            return (None, None);
        };
        let map = map.map();
        let position = map
            .map_object_by_kind(
                guid,
                &[
                    wow_entities::AccessorObjectKind::GameObject,
                    wow_entities::AccessorObjectKind::Transport,
                ],
            )
            .map(|object| object.position());
        let owner = map
            .get_typed_game_object(guid)
            .map(|go| go.owner_guid())
            .filter(|owner| !owner.is_empty());
        (position, owner)
    }
}
