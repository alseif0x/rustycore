// Copyright (c) 2026 alseif0x
//! Current-incarnation command, packet, and runtime publication delivery.

use super::*;
use crate::session::mailbox::SendPlayerAuraUpdateCommand;

#[derive(Default)]
pub(super) struct CommandQueueCounts {
    command_full: AtomicU64,
    command_disconnected: AtomicU64,
    command_stale: AtomicU64,
    retry_full: AtomicU64,
}

/// Cumulative ordinary command rejections and reliable retries in this registry.
pub struct CommandQueueTotals {
    pub command_full: u64,
    pub command_disconnected: u64,
    pub command_stale: u64,
    pub retry_full: u64,
}

impl PlayerRegistry {
    pub fn command_queue_totals(&self) -> CommandQueueTotals {
        let counts = &self.command_queue_counts;
        CommandQueueTotals {
            command_full: counts.command_full.load(Ordering::Relaxed),
            command_disconnected: counts.command_disconnected.load(Ordering::Relaxed),
            command_stale: counts.command_stale.load(Ordering::Relaxed),
            retry_full: counts.retry_full.load(Ordering::Relaxed),
        }
    }

    /// Resolve the current session incarnation for a map-owned occupant GUID.
    #[must_use]
    pub fn current_registration_like_cpp(&self, guid: ObjectGuid) -> Option<PlayerRegistration> {
        let entry = self.entries.get(&guid)?;
        Some(PlayerRegistration {
            guid,
            generation: entry.generation,
        })
    }

    /// Every current registration whose player is in the world: the session
    /// set C++ `World::SendWorldText` addresses (`World.cpp:2989-2994`, each
    /// session with `GetPlayer()->IsInWorld()`).
    pub fn in_world_registrations_like_cpp(&self) -> Vec<PlayerRegistration> {
        self.entries
            .iter()
            .filter(|entry| entry.placement.is_in_world)
            .map(|entry| PlayerRegistration {
                guid: *entry.key(),
                generation: entry.generation,
            })
            .collect()
    }

    /// Snapshot every in-world recipient's `(PlayerRegistration, locale)` plus the count of
    /// registered players skipped because `!is_in_world` (`World::SendWorldText`).
    #[must_use]
    pub fn in_world_localized_registrations_like_cpp(
        &self,
    ) -> (Vec<(PlayerRegistration, String)>, usize) {
        let mut in_world = Vec::new();
        let mut not_in_world_skipped = 0usize;
        for entry in self.entries.iter() {
            if !entry.placement.is_in_world {
                not_in_world_skipped += 1;
                continue;
            }
            in_world.push((
                PlayerRegistration {
                    guid: *entry.key(),
                    generation: entry.generation,
                },
                entry.identity.locale.clone(),
            ));
        }
        (in_world, not_in_world_skipped)
    }

    /// Coalesce visibility refresh requests for every in-world player currently residing on any
    /// `(map_id, instance_id)` in `mutated_maps` (e.g. after game-event spawn/unspawn/model swaps).
    pub fn request_visibility_refresh_for_maps_like_cpp(
        &self,
        mutated_maps: &std::collections::HashSet<(u16, u32)>,
    ) -> usize {
        if mutated_maps.is_empty() {
            return 0;
        }
        let targets: Vec<(PlayerRegistration, u16, u32)> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.placement.is_in_world
                    && mutated_maps.contains(&(entry.placement.map_id, entry.placement.instance_id))
            })
            .map(|entry| {
                (
                    PlayerRegistration {
                        guid: *entry.key(),
                        generation: entry.generation,
                    },
                    entry.placement.map_id,
                    entry.placement.instance_id,
                )
            })
            .collect();
        let mut requested = 0usize;
        for (registration, map_id, instance_id) in targets {
            if self
                .request_current_visibility_refresh(registration, map_id, instance_id)
                .is_ok()
            {
                requested += 1;
            }
        }
        requested
    }

    fn global_live_game_event_cell_like_cpp()
    -> &'static OnceLock<std::sync::RwLock<Option<std::sync::Weak<Self>>>> {
        static CELL: OnceLock<std::sync::RwLock<Option<std::sync::Weak<PlayerRegistry>>>> =
            OnceLock::new();
        &CELL
    }

    /// Install a weak handle to this live `PlayerRegistry` as the process-wide game-event sink.
    pub fn install_as_global_live_game_event_registry_like_cpp(self: &Arc<Self>) {
        let sink: Arc<dyn crate::game_event_runtime_bridge::GameEventLiveDeliverySinkLikeCpp> =
            Arc::clone(self)
                as Arc<dyn crate::game_event_runtime_bridge::GameEventLiveDeliverySinkLikeCpp>;
        crate::game_event_runtime_bridge::install_global_game_event_delivery_sink_like_cpp(Some(
            &sink,
        ));
        let cell = Self::global_live_game_event_cell_like_cpp();
        let lock = cell.get_or_init(|| std::sync::RwLock::new(None));
        if let Ok(mut guard) = lock.write() {
            *guard = Some(Arc::downgrade(self));
        }
    }

    /// Clear the process-wide game-event registry sink (primarily for test cleanup).
    pub fn clear_global_live_game_event_registry_like_cpp() {
        crate::game_event_runtime_bridge::install_global_game_event_delivery_sink_like_cpp(None);
        if let Some(lock) = Self::global_live_game_event_cell_like_cpp().get()
            && let Ok(mut guard) = lock.write()
        {
            *guard = None;
        }
    }

    /// Upgrade the currently installed live `PlayerRegistry`, if any.
    #[must_use]
    pub fn global_live_game_event_registry_like_cpp() -> Option<Arc<Self>> {
        Self::global_live_game_event_cell_like_cpp()
            .get()
            .and_then(|lock| lock.read().ok())
            .and_then(|guard| guard.as_ref().and_then(std::sync::Weak::upgrade))
    }

    /// Deliver localized `GameEventMgr::AnnounceEvent` (`LANG_EVENTMESSAGE = 4`) lines over
    /// `CONNECTION_TYPE_REALM` with the configured `virtual_realm`.
    pub fn fanout_localized_game_event_announcement_like_cpp(
        &self,
        trinity_strings: Option<&wow_data::TrinityStringStoreLikeCpp>,
        virtual_realm: u32,
        description: &str,
    ) -> crate::game_event_runtime_bridge::GameEventAnnouncementDeliverySummaryLikeCpp {
        use wow_packet::ServerPacket;
        use wow_packet::packets::chat::{ChatMsg, ChatPkt};

        let mut summary =
            crate::game_event_runtime_bridge::GameEventAnnouncementDeliverySummaryLikeCpp::default(
            );
        let default_lines =
            crate::game_event_runtime_bridge::format_localized_event_message_lines_like_cpp(
                trinity_strings,
                "enUS",
                description,
            );
        summary.lines = default_lines.len();
        if default_lines.is_empty() {
            return summary;
        }

        let (recipients, not_in_world_skipped) = self.in_world_localized_registrations_like_cpp();
        summary.not_in_world_skipped = not_in_world_skipped;

        let mut encoded_by_locale: HashMap<String, Vec<Vec<u8>>> = HashMap::new();
        for (registration, locale) in recipients {
            let locale_key = if locale.is_empty() {
                "enUS".to_string()
            } else {
                locale
            };
            let packets = encoded_by_locale
                .entry(locale_key)
                .or_insert_with_key(|loc| {
                    crate::game_event_runtime_bridge::format_localized_event_message_lines_like_cpp(
                        trinity_strings,
                        loc,
                        description,
                    )
                    .into_iter()
                    .map(|text| {
                        ChatPkt {
                            msg_type: ChatMsg::System,
                            language: 0,
                            sender_guid: ObjectGuid::EMPTY,
                            sender_name: String::new(),
                            target_guid: ObjectGuid::EMPTY,
                            target_name: String::new(),
                            prefix: String::new(),
                            channel: String::new(),
                            text,
                            virtual_realm,
                        }
                        .to_bytes()
                    })
                    .collect()
                });
            for bytes in packets {
                summary.send_attempted += 1;
                match self.try_send_current_realm_packet(registration, bytes.clone()) {
                    Ok(()) => summary.send_queued += 1,
                    Err(_) => summary.send_failed += 1,
                }
            }
        }
        summary
    }

    /// Deliver C++ `GameEventMgr::SendWorldStateUpdate` (`SMSG_UPDATE_WORLD_STATE`,
    /// `CONNECTION_TYPE_INSTANCE`) to one target player or to all currently in-world players.
    pub fn fanout_game_event_world_state_updates_like_cpp(
        &self,
        updates: &[(i32, i32)],
        target_player: Option<ObjectGuid>,
    ) -> usize {
        use wow_packet::ServerPacket;
        use wow_packet::packets::misc::UpdateWorldState;

        if updates.is_empty() {
            return 0;
        }
        let encoded: Vec<Vec<u8>> = updates
            .iter()
            .map(|&(variable_id, value)| {
                UpdateWorldState {
                    variable_id: variable_id as u32,
                    value,
                    hidden: false,
                }
                .to_bytes()
            })
            .collect();
        let targets = match target_player {
            Some(guid) => self
                .current_registration_like_cpp(guid)
                .into_iter()
                .collect::<Vec<_>>(),
            None => self.in_world_registrations_like_cpp(),
        };
        let mut queued = 0usize;
        for registration in targets {
            for bytes in &encoded {
                if self
                    .try_send_current_packet(registration, bytes.clone())
                    .is_ok()
                {
                    queued += 1;
                }
            }
        }
        queued
    }
}

impl crate::game_event_runtime_bridge::GameEventLiveDeliverySinkLikeCpp for PlayerRegistry {
    fn fanout_world_state_updates_like_cpp(
        &self,
        updates: &[(i32, i32)],
        target_player: Option<ObjectGuid>,
    ) -> usize {
        self.fanout_game_event_world_state_updates_like_cpp(updates, target_player)
    }

    fn notify_mutated_maps_visibility_like_cpp(&self, mutated_maps: &HashSet<(u16, u32)>) -> usize {
        self.request_visibility_refresh_for_maps_like_cpp(mutated_maps)
    }
}

impl PlayerRegistry {
    /// Broadcast raw instance-connection packet bytes to every in-world player currently on
    /// `(map_id, instance_id)` including the caller, with no visibility-radius cap
    /// (`Map::SendToPlayers`, `InstanceScript.cpp:933`).
    pub fn send_packet_to_map_instance_like_cpp(
        &self,
        map_id: u16,
        instance_id: u32,
        bytes: &[u8],
    ) {
        let targets: Vec<PlayerRegistration> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.placement.is_in_world
                    && entry.placement.map_id == map_id
                    && entry.placement.instance_id == instance_id
            })
            .map(|entry| PlayerRegistration {
                guid: *entry.key(),
                generation: entry.generation,
            })
            .collect();
        for registration in targets {
            let _ = self.try_send_current_packet(registration, bytes.to_vec());
        }
    }

    /// Queue `packets` on `CONNECTION_TYPE_INSTANCE` for `target_guid` if and only if
    /// the player is in-world on `(map_id, instance_id)` and `HaveAtClient(visible_source)`
    /// (`WorldObject::SendMessageToSetInRange`, `SpellEffects.cpp:3737-3745`).
    pub fn try_send_instance_packets_if_visible_on_map_like_cpp(
        &self,
        target_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
        visible_source: ObjectGuid,
        packets: &[Vec<u8>],
    ) -> bool {
        let Some((send_tx, visible_guids)) = self.entries.get(&target_guid).and_then(|entry| {
            (entry.placement.is_in_world
                && entry.placement.map_id == map_id
                && entry.placement.instance_id == instance_id)
                .then(|| {
                    (
                        entry.send_tx.clone(),
                        entry.client_visible_guids_like_cpp.clone(),
                    )
                })
        }) else {
            return false;
        };
        if !visible_guids.contains(&visible_source) {
            return false;
        }
        let mut delivered = false;
        for packet in packets {
            if send_tx.try_send(packet.clone()).is_ok() {
                delivered = true;
            }
        }
        delivered
    }

    /// Queue a command only if the selected incarnation is still current.
    pub fn try_send_current_command(
        &self,
        registration: PlayerRegistration,
        command: SessionCommand,
    ) -> Result<(), PlayerDirectorySendError> {
        let entry = self
            .entries
            .get(&registration.guid)
            .filter(|entry| entry.generation == registration.generation)
            .ok_or_else(|| {
                self.command_queue_counts
                    .command_stale
                    .fetch_add(1, Ordering::Relaxed);
                PlayerDirectorySendError::StaleRegistration
            })?;
        let tx = entry.command_tx.clone();
        drop(entry);
        tx.try_send(command).map_err(|error| match error {
            flume::TrySendError::Full(_) => {
                self.command_queue_counts
                    .command_full
                    .fetch_add(1, Ordering::Relaxed);
                PlayerDirectorySendError::Full
            }
            flume::TrySendError::Disconnected(_) => {
                self.command_queue_counts
                    .command_disconnected
                    .fetch_add(1, Ordering::Relaxed);
                PlayerDirectorySendError::Disconnected
            }
        })
    }

    /// Queue packet bytes on the normal socket only for the current incarnation.
    pub fn try_send_current_packet(
        &self,
        registration: PlayerRegistration,
        packet: Vec<u8>,
    ) -> Result<(), PlayerDirectorySendError> {
        let entry = self
            .entries
            .get(&registration.guid)
            .filter(|entry| entry.generation == registration.generation)
            .ok_or(PlayerDirectorySendError::StaleRegistration)?;
        let tx = entry.send_tx.clone();
        drop(entry);
        tx.try_send(packet).map_err(|error| match error {
            flume::TrySendError::Full(_) => PlayerDirectorySendError::Full,
            flume::TrySendError::Disconnected(_) => PlayerDirectorySendError::Disconnected,
        })
    }

    /// Queue packet bytes on the normal socket for the selected incarnation without
    /// blocking Tokio worker threads when a client's outbound queue is full.
    pub fn send_current_packet(
        &self,
        registration: PlayerRegistration,
        packet: Vec<u8>,
    ) -> Result<(), PlayerDirectorySendError> {
        let result = self.try_send_current_packet(registration, packet);
        if result == Err(PlayerDirectorySendError::Full) {
            tracing::debug!(
                guid = %registration.guid,
                "Dropped outbound instance packet because recipient socket channel is full"
            );
        }
        result
    }

    /// Queue packet bytes on the realm socket only for the current incarnation (non-blocking).
    pub fn try_send_current_realm_packet(
        &self,
        registration: PlayerRegistration,
        packet: Vec<u8>,
    ) -> Result<(), PlayerDirectorySendError> {
        let entry = self
            .entries
            .get(&registration.guid)
            .filter(|entry| entry.generation == registration.generation)
            .ok_or(PlayerDirectorySendError::StaleRegistration)?;
        let tx = entry.realm_send_tx.clone();
        drop(entry);
        tx.try_send(packet).map_err(|error| match error {
            flume::TrySendError::Full(_) => PlayerDirectorySendError::Full,
            flume::TrySendError::Disconnected(_) => PlayerDirectorySendError::Disconnected,
        })
    }

    /// Queue packet bytes on the realm socket for the selected incarnation without
    /// blocking Tokio worker threads when a client's outbound queue is full.
    pub fn send_current_realm_packet(
        &self,
        registration: PlayerRegistration,
        packet: Vec<u8>,
    ) -> Result<(), PlayerDirectorySendError> {
        let result = self.try_send_current_realm_packet(registration, packet);
        if result == Err(PlayerDirectorySendError::Full) {
            tracing::debug!(
                guid = %registration.guid,
                "Dropped outbound realm packet because recipient socket channel is full"
            );
        }
        result
    }

    /// Wait for command-queue capacity for the selected incarnation.
    pub async fn send_current_command(
        &self,
        registration: PlayerRegistration,
        command: SessionCommand,
    ) -> Result<(), PlayerDirectorySendError> {
        let entry = self
            .entries
            .get(&registration.guid)
            .filter(|entry| entry.generation == registration.generation)
            .ok_or(PlayerDirectorySendError::StaleRegistration)?;
        let tx = entry.command_tx.clone();
        drop(entry);
        tx.send_async(command)
            .await
            .map_err(|_| PlayerDirectorySendError::Disconnected)
    }

    /// Wait for command-queue capacity up to the caller's delivery deadline.
    pub async fn send_current_command_timeout(
        &self,
        registration: PlayerRegistration,
        command: SessionCommand,
        timeout: std::time::Duration,
    ) -> Result<(), PlayerDirectorySendError> {
        tokio::time::timeout(timeout, self.send_current_command(registration, command))
            .await
            .map_err(|_| PlayerDirectorySendError::Full)?
    }

    /// Blocking timeout variant restricted to tests/fixtures so production async
    /// worker threads can never park on a bounded channel.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn send_current_command_blocking_timeout(
        &self,
        registration: PlayerRegistration,
        command: SessionCommand,
        timeout: std::time::Duration,
    ) -> Result<(), PlayerDirectorySendError> {
        let entry = self
            .entries
            .get(&registration.guid)
            .filter(|entry| entry.generation == registration.generation)
            .ok_or(PlayerDirectorySendError::StaleRegistration)?;
        let tx = entry.command_tx.clone();
        drop(entry);
        tx.send_timeout(command, timeout)
            .map_err(|error| match error {
                flume::SendTimeoutError::Timeout(_) => PlayerDirectorySendError::Full,
                flume::SendTimeoutError::Disconnected(_) => PlayerDirectorySendError::Disconnected,
            })
    }

    /// Retain an authoritative command across bounded queue backpressure.
    pub fn queue_current_command_reliably(
        &self,
        registration: PlayerRegistration,
        command: SessionCommand,
    ) -> PlayerDirectoryReliableSendOutcome {
        let Some(entry) = self
            .entries
            .get(&registration.guid)
            .filter(|entry| entry.generation == registration.generation)
        else {
            return PlayerDirectoryReliableSendOutcome::StaleOrDisconnected;
        };
        let tx = entry.command_tx.clone();
        drop(entry);
        match tx.try_send(command) {
            Ok(()) => PlayerDirectoryReliableSendOutcome::Queued,
            Err(flume::TrySendError::Disconnected(_)) => {
                PlayerDirectoryReliableSendOutcome::StaleOrDisconnected
            }
            Err(flume::TrySendError::Full(command)) => {
                self.command_queue_counts
                    .retry_full
                    .fetch_add(1, Ordering::Relaxed);
                tokio::spawn(async move {
                    let _ = tx.send_async(command).await;
                });
                PlayerDirectoryReliableSendOutcome::Retrying
            }
        }
    }

    fn with_current_durable_runtime(
        &self,
        registration: PlayerRegistration,
    ) -> Option<Arc<Mutex<DurableCreatureRuntimeCommandsLikeCpp>>> {
        let entry = self.entries.get(&registration.guid)?;
        (entry.generation == registration.generation)
            .then(|| Arc::clone(&entry.durable_creature_runtime_commands_like_cpp))
    }

    pub fn publish_current_attack_start(
        &self,
        registration: PlayerRegistration,
        command: CreatureAttackStartLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut durable| durable.publish_attack_start_like_cpp(command))
            })
            .unwrap_or(false)
    }

    pub fn publish_current_attack_stop(
        &self,
        registration: PlayerRegistration,
        command: CreatureAttackStopLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut durable| durable.publish_attack_stop_like_cpp(command))
            })
            .unwrap_or(false)
    }

    pub fn publish_current_melee_damage(
        &self,
        registration: PlayerRegistration,
        command: ApplyCreatureMeleeDamageLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut durable| durable.publish_melee_damage_like_cpp(command))
            })
            .unwrap_or(false)
    }

    /// Publish one map-owned player auto-attack resolution to its attacker.
    ///
    /// Generation-checked like every other current-incarnation publish: a
    /// result resolved for a session that has since reconnected is dropped
    /// here rather than delivered to the new one.
    pub fn publish_current_player_melee_result(
        &self,
        registration: PlayerRegistration,
        command: ApplyPlayerMeleeResultLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut durable| durable.publish_player_melee_result_like_cpp(command))
            })
            .unwrap_or(false)
    }

    pub fn publish_current_send_if_visible(
        &self,
        registration: PlayerRegistration,
        command: SendIfVisibleLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut durable| durable.publish_send_if_visible_like_cpp(command))
            })
            .unwrap_or(false)
    }

    pub fn publish_current_destroy_visible_object(
        &self,
        registration: PlayerRegistration,
        command: DestroyVisibleObjectLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut durable| durable.publish_destroy_visible_object_like_cpp(command))
            })
            .unwrap_or(false)
    }

    pub fn publish_current_player_spell_if_visible(
        &self,
        registration: PlayerRegistration,
        command: SendPlayerSpellIfVisibleLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut queue| queue.publish_player_spell_if_visible_like_cpp(command))
            })
            .unwrap_or(false)
    }

    pub fn publish_current_player_aura_update(
        &self,
        registration: PlayerRegistration,
        command: SendPlayerAuraUpdateCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable
                    .lock()
                    .ok()
                    .map(|mut queue| queue.publish_player_aura_update(command))
            })
            .unwrap_or(false)
    }

    pub fn publish_current_creature_spell_cast_if_visible(
        &self,
        registration: PlayerRegistration,
        command: SendCreatureSpellCastIfVisibleLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable.lock().ok().map(|mut durable| {
                    durable.publish_creature_spell_cast_if_visible_like_cpp(command)
                })
            })
            .unwrap_or(false)
    }

    pub fn publish_current_pvp_combat_expiry(
        &self,
        registration: PlayerRegistration,
        command: ReconcilePvpCombatExpiryLikeCppCommand,
    ) -> bool {
        self.with_current_durable_runtime(registration)
            .and_then(|durable| {
                durable.lock().ok().map(|mut durable| {
                    durable.publish_pvp_combat_expiry_like_cpp(command);
                    true
                })
            })
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounded_registration(
        send_tx: flume::Sender<Vec<u8>>,
        realm_send_tx: flume::Sender<Vec<u8>>,
    ) -> PlayerSessionRegistrationLikeCpp {
        let (command_tx, _command_rx) = flume::bounded(1);
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new(
                "StalledClient".to_string(),
                1,
                0,
                1,
                1,
                0,
                2,
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::ZERO,
                is_in_world: true,
                level: 1,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx,
            command_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Default::default(),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Default::default(),
            visibility_refresh_pending_like_cpp: Default::default(),
        }
    }

    #[tokio::test]
    async fn send_current_packet_and_realm_packet_never_block_when_bounded_channel_is_full() {
        let registry = PlayerRegistry::new();
        let guid = ObjectGuid::create_player(1, 90_001);
        let (instance_tx, instance_rx) = flume::bounded(1);
        let (realm_tx, realm_rx) = flume::bounded(1);
        let reg = registry.register_or_replace(
            guid,
            bounded_registration(instance_tx, realm_tx),
            Default::default(),
        );

        assert_eq!(registry.send_current_packet(reg, vec![1]), Ok(()));
        assert_eq!(
            registry.send_current_packet(reg, vec![2]),
            Err(PlayerDirectorySendError::Full)
        );
        assert_eq!(instance_rx.try_recv().unwrap(), vec![1]);

        assert_eq!(registry.send_current_realm_packet(reg, vec![3]), Ok(()));
        assert_eq!(
            registry.send_current_realm_packet(reg, vec![4]),
            Err(PlayerDirectorySendError::Full)
        );
        assert_eq!(realm_rx.try_recv().unwrap(), vec![3]);

        drop(instance_rx);
        drop(realm_rx);
        assert_eq!(
            registry.send_current_packet(reg, vec![5]),
            Err(PlayerDirectorySendError::Disconnected)
        );
        assert_eq!(
            registry.send_current_realm_packet(reg, vec![6]),
            Err(PlayerDirectorySendError::Disconnected)
        );
    }
}
