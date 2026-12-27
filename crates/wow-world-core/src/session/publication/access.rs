// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use std::time::Instant;

use crate::entity_update_bridge::player_values_update_to_update_object;
use crate::session::mailbox::{SendIfVisibleLikeCppCommand, SessionCommand};
use crate::session::{
    PreparedPlayerVisiblePacket, PreparedSelectedAuraUpdate, SessionCore,
    prepare_selected_aura_update,
};
use wow_core::{ObjectGuid, Position};
use wow_entities::PlayerValuesUpdate;
use wow_entities::VISIBILITY_RADIUS_LIKE_CPP as VISIBILITY_RADIUS;

/// Borrowed access to the session's established packet publication channel.
pub struct PacketPublicationAccessLikeCpp<'a> {
    core: &'a SessionCore,
}

impl SessionCore {
    /// Build a borrowed capability for this session's packet channel.
    pub fn packet_publication_access_like_cpp(&self) -> PacketPublicationAccessLikeCpp<'_> {
        PacketPublicationAccessLikeCpp { core: self }
    }
}

impl PacketPublicationAccessLikeCpp<'_> {
    pub fn reborrow_like_cpp(&self) -> PacketPublicationAccessLikeCpp<'_> {
        PacketPublicationAccessLikeCpp { core: self.core }
    }

    /// Project and send Item values using the current map at publication time.
    pub fn publish_item_values_update_like_cpp(
        &self,
        guid: ObjectGuid,
        update: &wow_entities::ItemValuesUpdate,
    ) -> bool {
        let Some(packet) = crate::entity_update_bridge::item_values_update_to_update_object(
            guid,
            self.core.player_map_id_like_cpp(),
            update,
        ) else {
            return false;
        };
        self.core.send_packet(&packet)
    }

    /// Project and send container values using the current map at publication time.
    pub fn publish_bag_values_update_like_cpp(
        &self,
        guid: ObjectGuid,
        update: &wow_entities::BagValuesUpdate,
    ) -> bool {
        let Some(packet) = crate::entity_update_bridge::bag_values_update_to_update_object(
            guid,
            self.core.player_map_id_like_cpp(),
            update,
        ) else {
            return false;
        };
        self.core.send_packet(&packet)
    }

    /// Publish one packet through the session's established send operation.
    pub fn send_packet<P: wow_packet::ServerPacket>(&self, packet: &P) -> bool {
        self.core.send_packet(packet)
    }

    /// Read one inspected player's guild summary `(guild_guid, member_count,
    /// guild_achievement_points)` for `SMSG_INSPECT_RESULT` (`InspectHandler.cpp:63-69`).
    #[must_use]
    pub fn inspect_guild_summary_like_cpp(
        &self,
        target_guid: ObjectGuid,
    ) -> Option<(ObjectGuid, i32, i32)> {
        let guild = self
            .core
            .directory
            .guild_registry
            .as_ref()?
            .get_by_player(&target_guid)?;
        let achievement_points = crate::session::global_guild_achievement_registry_like_cpp()
            .with_guild_state_like_cpp(guild.id, |state| state.achievement_points as i32)
            .unwrap_or(0);
        Some((
            guild.guid(self.core.realm_id),
            guild.members.len() as i32,
            achievement_points,
        ))
    }

    /// Read `(virtual_realm_address, timezone_offset_minutes)` for inspect
    /// achievement timestamp & realm serialization (`AchievementPackets.cpp:22-49`).
    #[must_use]
    pub fn inspect_realm_and_tz_like_cpp(&self) -> (u32, i32) {
        (
            self.core.virtual_realm_address(),
            self.core.account_state.timezone_offset_minutes,
        )
    }

    /// C++ `ChatHandler::SendSysMessage` to this session's own player, through
    /// the session's established send operation. The trusted-module adapter
    /// applies validated self-message effects through this capability (#1444).
    pub fn send_system_message_like_cpp(&self, text: &str) {
        self.core.send_system_message_like_cpp(text);
    }

    /// Build and publish player values through Core's map-addressed update path.
    pub fn publish_player_values_update_like_cpp(
        &self,
        guid: ObjectGuid,
        update: &PlayerValuesUpdate,
    ) -> bool {
        let Some(packet) =
            player_values_update_to_update_object(guid, self.core.player_map_id_like_cpp(), update)
        else {
            return false;
        };
        self.core.send_packet(&packet)
    }

    /// Build and publish a player VALUES update to self and all visible peers
    /// strictly outside any `MapManager` lock.
    pub fn publish_and_broadcast_player_values_update_like_cpp(
        &self,
        guid: ObjectGuid,
        source_position: Position,
        update: &PlayerValuesUpdate,
    ) -> bool {
        let Some(packet) =
            player_values_update_to_update_object(guid, self.core.player_map_id_like_cpp(), update)
        else {
            return false;
        };
        let bytes = wow_packet::ServerPacket::to_bytes(&packet);
        let sent = self.core.send_packet(&packet);
        self.broadcast_from_position_to_visible_set_and_connection_like_cpp(
            guid,
            source_position,
            bytes,
            false,
        );
        sent
    }

    /// Publish one selected Ghost/Wisp AuraUpdate to its Player first, then
    /// commit the map-selected observer packets to the existing durable rails.
    /// Source and recipient ownership are validated together under MapManager;
    /// directory access and packet enqueue happen only after that guard drops.
    pub fn publish_selected_aura_update(
        &self,
        source_guid: ObjectGuid,
        packet_bytes: &[u8],
    ) -> bool {
        let Some(handle) = self.core.player_handle_like_cpp else {
            #[cfg(any(test, feature = "test-fixtures"))]
            if self.core.player_guid() == Some(source_guid) {
                self.core.send_raw_packet(packet_bytes);
                return true;
            }
            return false;
        };
        if handle.guid() != source_guid || self.core.player_guid() != Some(source_guid) {
            return false;
        }
        let Some(manager) = self.core.canonical_map_manager.as_ref().cloned() else {
            return false;
        };

        let Some(plan) = manager.lock().ok().and_then(|manager| {
            prepare_selected_aura_update(&manager, handle, packet_bytes.to_vec())
        }) else {
            return false;
        };

        // Preserve the established Aura path: prepare under one map lock,
        // send self directly, and hand the frozen observers to the registry.
        self.core.send_raw_packet(plan.packet_bytes());
        if let Some(registry) = self.core.player_registry() {
            plan.deliver_observers_to_registry(registry);
        }
        true
    }

    /// Publish a prepared update directly to its current source Player before
    /// handing the frozen observer decision to the established durable rails.
    /// No directory lookup or delivery occurs while MapManager is borrowed.
    pub fn publish_prepared_selected_aura_update(
        &self,
        prepared: &PreparedSelectedAuraUpdate,
    ) -> bool {
        self.publish_prepared_player_visible_packet(prepared)
    }

    /// Publish a prepared packet on its selected connection after revalidating
    /// the source handle and residence receipt. Observer selection is not rerun.
    pub fn publish_prepared_player_visible_packet(
        &self,
        prepared: &PreparedPlayerVisiblePacket,
    ) -> bool {
        let (guid, handle, residence) = prepared.source_identity();
        if self.core.player_guid() != Some(guid) || self.core.player_handle_like_cpp != Some(handle)
        {
            return false;
        }
        let Some(manager) = self.core.canonical_map_manager.as_ref() else {
            return false;
        };
        let current = manager.lock().ok().is_some_and(|manager| {
            use wow_map::PlayerResidenceLikeCpp;
            let residence_matches = match manager.checked_player_residence_like_cpp(handle) {
                Ok(PlayerResidenceLikeCpp::Detached) => residence.is_none(),
                Ok(PlayerResidenceLikeCpp::Active(key)) => residence.is_some_and(|expected| {
                    expected.0 == key
                        && manager.player_active_residence_revision_like_cpp(handle)
                            == Some(expected)
                }),
                Err(_) => false,
            };
            residence_matches
                && manager.with_player_like_cpp(handle, |player| {
                    let world = player.unit().world();
                    player.guid() == guid
                        && residence.is_none_or(|(key, _)| {
                            world.object().is_in_world()
                                && world.has_current_map()
                                && wow_map::MapKey::new(world.map_id(), world.instance_id()) == key
                        })
                }) == Some(true)
        });
        if !current {
            return false;
        }
        if prepared.realm_connection {
            self.core.send_raw_packet_realm(prepared.packet_bytes());
        } else {
            self.core.send_raw_packet(prepared.packet_bytes());
        }
        if let Some(registry) = self.core.player_registry() {
            prepared.deliver_observers_to_registry(registry);
        }
        true
    }

    /// Publish one packet through the established realm connection.
    pub fn send_packet_realm(&self, packet: &impl wow_packet::ServerPacket) {
        self.core.send_packet_realm(packet);
    }

    /// Wait for instance packets to be written before emitting a realm packet.
    pub async fn wait_for_instance_send_before_realm_send_like_cpp(&self) -> bool {
        self.core
            .wait_for_instance_send_before_realm_send_like_cpp()
            .await
    }

    /// Wait for realm packets to be written before emitting an instance update.
    pub async fn wait_for_realm_send_before_instance_update_like_cpp(&self) -> bool {
        self.core
            .wait_for_realm_send_before_instance_update_like_cpp()
            .await
    }

    /// Queue a source packet for nearby runtime recipients using the session's
    /// established visibility and connection routing.
    pub fn broadcast_from_position_to_visible_set_and_connection_like_cpp(
        &self,
        source_guid: ObjectGuid,
        source_position: Position,
        bytes: Vec<u8>,
        realm_connection: bool,
    ) {
        let Some(registry) = self.core.player_registry() else {
            return;
        };
        let player_guid = self.core.player_guid().unwrap_or(ObjectGuid::EMPTY);
        let map_id = self.core.player_map_id_like_cpp();
        let instance_id = self
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
            .unwrap_or(0);
        let range_sq = VISIBILITY_RADIUS * VISIBILITY_RADIUS;

        let candidates: Vec<_> = registry
            .runtime_recipients()
            .into_iter()
            .filter_map(|recipient| {
                if recipient.guid == player_guid
                    || !recipient.is_in_world
                    || recipient.map_id != map_id
                    || recipient.instance_id != instance_id
                {
                    return None;
                }
                let dx = recipient.position.x - source_position.x;
                let dy = recipient.position.y - source_position.y;
                if dx * dx + dy * dy > range_sq {
                    return None;
                }
                Some(recipient.registration)
            })
            .collect();

        for registration in candidates {
            let command = SendIfVisibleLikeCppCommand {
                queued_at: Instant::now(),
                source_guid,
                map_id,
                instance_id,
                packet_bytes: bytes.clone(),
            };
            let command = if realm_connection {
                SessionCommand::SendRealmIfVisibleLikeCpp(command)
            } else {
                SessionCommand::SendIfVisibleLikeCpp(command)
            };
            let _ = registry.try_send_current_command(registration, command);
        }
    }

    /// Queue packets for the owner's current movement set over the selected
    /// connection, preserving the session's fixture-backed position view.
    pub fn broadcast_to_movement_set_in_range_and_connection_like_cpp(
        &self,
        bytes: Vec<u8>,
        range: f32,
        realm_connection: bool,
        #[cfg(any(test, feature = "test-fixtures"))] player_position_fixture: &Option<Position>,
    ) {
        let (Some(guid), Some(registry)) = (self.core.player_guid(), self.core.player_registry())
        else {
            return;
        };
        #[cfg(any(test, feature = "test-fixtures"))]
        let source_position = self
            .core
            .player_position_with_fixture_like_cpp(player_position_fixture);
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let source_position = self.core.player_position_with_fixture_like_cpp();
        let Some(source_position) = source_position else {
            return;
        };
        let map_id = self.core.player_map_id_like_cpp();
        let instance_id = self
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
            .unwrap_or(0);
        for registration in registry.movement_recipients_within_range(
            guid,
            map_id,
            instance_id,
            source_position,
            range,
        ) {
            let command = SendIfVisibleLikeCppCommand {
                queued_at: Instant::now(),
                source_guid: guid,
                map_id,
                instance_id,
                packet_bytes: bytes.clone(),
            };
            let command = if realm_connection {
                SessionCommand::SendRealmIfVisibleLikeCpp(command)
            } else {
                SessionCommand::SendIfVisibleLikeCpp(command)
            };
            let _ = registry.try_send_current_command(registration, command);
        }
    }

    /// Broadcast raw `CONNECTION_TYPE_INSTANCE` bytes to every in-world player on
    /// `(map_id, instance_id)` including self, matching `Map::SendToPlayers`
    /// (`InstanceScript.cpp:933`, no `VISIBILITY_RADIUS` cap).
    pub fn broadcast_packet_to_map_instance_like_cpp(
        &self,
        map_id: u16,
        instance_id: u32,
        bytes: &[u8],
    ) {
        if let Some(registry) = self.core.player_registry() {
            registry.send_packet_to_map_instance_like_cpp(map_id, instance_id, bytes);
        }
    }

    /// Deliver ordered `CONNECTION_TYPE_INSTANCE` packets to each target player in
    /// `target_players` that is in-world on `(map_id, instance_id)` and satisfies
    /// `HaveAtClient(visible_source)` (`SpellEffects.cpp:3737-3745`).
    pub fn send_instance_packets_if_visible_on_map_like_cpp(
        &self,
        target_players: &[ObjectGuid],
        map_id: u16,
        instance_id: u32,
        visible_source: ObjectGuid,
        packets: &[Vec<u8>],
    ) -> Option<usize> {
        let mut notified = None;
        if let Some(registry) = self.core.player_registry() {
            let mut count = 0usize;
            for &target_player in target_players {
                if registry.try_send_instance_packets_if_visible_on_map_like_cpp(
                    target_player,
                    map_id,
                    instance_id,
                    visible_source,
                    packets,
                ) {
                    count += 1;
                }
            }
            notified = Some(count);
        }
        notified
    }
}
