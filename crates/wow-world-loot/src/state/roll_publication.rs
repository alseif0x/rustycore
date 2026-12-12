use super::DISENCHANT_LOOT_ROLL_CRITERIA_SPELL_LIKE_CPP;
use super::LootState;
#[cfg(any(test, feature = "test-fixtures"))]
use crate::RepresentedLootRollCriteriaEvent;
use crate::{
    LOOT_SLOT_TYPE_ALLOW_LOOT_LIKE_CPP, LOOT_SLOT_TYPE_ROLL_ONGOING_LIKE_CPP,
    RepresentedGuildNewsItemLootedEvent, RepresentedLootRollState,
    RepresentedStoreLootItemCriteriaEvent, loot_roll_broadcast_item_like_cpp,
};
use wow_core::ObjectGuid;
use wow_loot::LootEntry;
use wow_loot::{
    ROLL_VOTE_DISENCHANT_LIKE_CPP, ROLL_VOTE_GREED_LIKE_CPP, ROLL_VOTE_NEED_LIKE_CPP,
    ROLL_VOTE_NOT_EMITTED_YET_LIKE_CPP, ROLL_VOTE_NOT_VALID_LIKE_CPP, ROLL_VOTE_PASS_LIKE_CPP,
    RepresentedLootRollVote,
};
use wow_packet::ServerPacket;
use wow_packet::packets::loot::LootRollBroadcast;
use wow_world_core::session::HubRef;

impl LootState {
    pub fn update_represented_loot_roll_vote_criteria_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        roll_type: u8,
    ) {
        match roll_type {
            ROLL_VOTE_NEED_LIKE_CPP => {
                self.record_represented_roll_any_need_criteria_like_cpp(player_guid, 1)
            }
            ROLL_VOTE_GREED_LIKE_CPP | ROLL_VOTE_DISENCHANT_LIKE_CPP => {
                self.record_represented_roll_any_greed_criteria_like_cpp(player_guid, 1)
            }
            _ => {}
        }
    }

    pub fn update_represented_loot_roll_winner_criteria_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        item_id: u32,
        winner_vote: RepresentedLootRollVote,
    ) {
        match winner_vote.vote {
            ROLL_VOTE_NEED_LIKE_CPP => self.record_represented_roll_need_criteria_like_cpp(
                player_guid,
                item_id,
                winner_vote.roll_number,
            ),
            ROLL_VOTE_DISENCHANT_LIKE_CPP => self.record_represented_disenchant_criteria_like_cpp(
                player_guid,
                DISENCHANT_LOOT_ROLL_CRITERIA_SPELL_LIKE_CPP,
            ),
            ROLL_VOTE_GREED_LIKE_CPP => self.record_represented_roll_greed_criteria_like_cpp(
                player_guid,
                item_id,
                winner_vote.roll_number,
            ),
            _ => {}
        }
    }

    pub(crate) fn record_represented_roll_any_need_criteria_like_cpp(
        &mut self,
        _player_guid: ObjectGuid,
        _quantity: u32,
    ) {
        #[cfg(any(test, feature = "test-fixtures"))]
        self.represented_loot_roll_criteria_events.push(
            RepresentedLootRollCriteriaEvent::RollAnyNeed {
                player_guid: _player_guid,
                quantity: _quantity,
            },
        );
    }

    pub(crate) fn record_represented_roll_any_greed_criteria_like_cpp(
        &mut self,
        _player_guid: ObjectGuid,
        _quantity: u32,
    ) {
        #[cfg(any(test, feature = "test-fixtures"))]
        self.represented_loot_roll_criteria_events.push(
            RepresentedLootRollCriteriaEvent::RollAnyGreed {
                player_guid: _player_guid,
                quantity: _quantity,
            },
        );
    }

    pub(crate) fn record_represented_roll_need_criteria_like_cpp(
        &mut self,
        _player_guid: ObjectGuid,
        _item_id: u32,
        _roll_number: u8,
    ) {
        #[cfg(any(test, feature = "test-fixtures"))]
        self.represented_loot_roll_criteria_events.push(
            RepresentedLootRollCriteriaEvent::RollNeed {
                player_guid: _player_guid,
                item_id: _item_id,
                roll_number: _roll_number,
            },
        );
    }

    pub(crate) fn record_represented_roll_greed_criteria_like_cpp(
        &mut self,
        _player_guid: ObjectGuid,
        _item_id: u32,
        _roll_number: u8,
    ) {
        #[cfg(any(test, feature = "test-fixtures"))]
        self.represented_loot_roll_criteria_events.push(
            RepresentedLootRollCriteriaEvent::RollGreed {
                player_guid: _player_guid,
                item_id: _item_id,
                roll_number: _roll_number,
            },
        );
    }

    pub fn send_represented_loot_roll_final_values_like_cpp(
        &self,
        hub: HubRef<'_>,
        loot_obj: ObjectGuid,
        entry: &LootEntry,
        winner_guid: ObjectGuid,
        state: &RepresentedLootRollState,
        dungeon_encounter_id: i32,
    ) {
        for (player_guid, vote) in &state.voters {
            let (roll, roll_type) = match vote.vote {
                ROLL_VOTE_PASS_LIKE_CPP => continue,
                ROLL_VOTE_NOT_EMITTED_YET_LIKE_CPP | ROLL_VOTE_NOT_VALID_LIKE_CPP => {
                    (0, ROLL_VOTE_PASS_LIKE_CPP)
                }
                ROLL_VOTE_NEED_LIKE_CPP
                | ROLL_VOTE_GREED_LIKE_CPP
                | ROLL_VOTE_DISENCHANT_LIKE_CPP => (i32::from(vote.roll_number), vote.vote),
                _ => continue,
            };

            let ongoing = LootRollBroadcast {
                loot_obj,
                player: *player_guid,
                roll,
                roll_type,
                item: loot_roll_broadcast_item_like_cpp(
                    entry,
                    LOOT_SLOT_TYPE_ROLL_ONGOING_LIKE_CPP,
                ),
                autopassed: false,
                off_spec: false,
                dungeon_encounter_id,
            };

            self.broadcast_represented_loot_roll_packet_to_voters_like_cpp(
                hub,
                &ongoing,
                state,
                Some(winner_guid),
            );

            let allow = LootRollBroadcast {
                item: loot_roll_broadcast_item_like_cpp(entry, LOOT_SLOT_TYPE_ALLOW_LOOT_LIKE_CPP),
                ..ongoing
            };
            self.send_represented_loot_roll_packet_to_player_like_cpp(hub, &allow, winner_guid);
        }
    }

    pub fn send_represented_loot_roll_packet_to_player_like_cpp<P: ServerPacket>(
        &self,
        hub: HubRef<'_>,
        packet: &P,
        target: ObjectGuid,
    ) {
        if hub.core.player_guid() == Some(target) {
            hub.core.send_packet(packet);
            return;
        }

        let Some(registry) = hub.core.player_registry() else {
            return;
        };
        let instance_id = hub
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
            .unwrap_or(0);
        let Some(registration) = registry.loot_delivery_recipient(
            target,
            hub.core.player_map_id_like_cpp(),
            instance_id,
        ) else {
            return;
        };

        let _ = registry.send_current_packet(registration, packet.to_bytes());
    }

    pub fn broadcast_represented_loot_roll_packet_like_cpp<P: ServerPacket>(
        &self,
        hub: HubRef<'_>,
        packet: &P,
        entry: &LootEntry,
        except: Option<ObjectGuid>,
    ) {
        let Some(player_guid) = hub.core.player_guid() else {
            return;
        };

        let bytes = packet.to_bytes();
        let instance_id = hub
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
            .unwrap_or(0);
        for looter in &entry.allowed_looters {
            if Some(*looter) == except {
                continue;
            }

            if *looter == player_guid {
                hub.core.send_packet(packet);
                continue;
            }

            let Some(registry) = hub.core.player_registry() else {
                continue;
            };
            let Some(registration) = registry.loot_delivery_recipient(
                *looter,
                hub.core.player_map_id_like_cpp(),
                instance_id,
            ) else {
                continue;
            };

            let _ = registry.send_current_packet(registration, bytes.clone());
        }
    }

    pub fn broadcast_represented_loot_roll_packet_to_voters_like_cpp<P: ServerPacket>(
        &self,
        hub: HubRef<'_>,
        packet: &P,
        state: &RepresentedLootRollState,
        except: Option<ObjectGuid>,
    ) {
        let bytes = packet.to_bytes();
        let instance_id = hub
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
            .unwrap_or(0);
        for (player_guid, vote) in &state.voters {
            if vote.vote == ROLL_VOTE_NOT_VALID_LIKE_CPP {
                continue;
            }
            if Some(*player_guid) == except {
                continue;
            }

            if hub.core.player_guid() == Some(*player_guid) {
                hub.core.send_packet(packet);
                continue;
            }

            let Some(registry) = hub.core.player_registry() else {
                continue;
            };
            let Some(registration) = registry.loot_delivery_recipient(
                *player_guid,
                hub.core.player_map_id_like_cpp(),
                instance_id,
            ) else {
                continue;
            };

            let _ = registry.send_current_packet(registration, bytes.clone());
        }
    }

    /// C++ `Player::StoreLootItem` (`Player.cpp:25703-25705`) /
    /// `HandleAutostoreLootItemOpcode` (`LootHandler.cpp:133-135`):
    /// emits `LootItem`, `GetLootByType`, and `LootAnyItem` in exact C++ order.
    pub fn record_represented_store_loot_item_criteria_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        item_id: u32,
        count: u32,
        client_loot_type: u8,
    ) {
        const MAX_LOG: usize = 250;
        let events = &mut self.represented_store_loot_item_criteria_events;
        if events.len() + 3 > MAX_LOG {
            let drain_count = (events.len() + 3).saturating_sub(MAX_LOG);
            events.drain(..drain_count);
        }
        events.push(RepresentedStoreLootItemCriteriaEvent::LootItem {
            player_guid,
            item_id,
            count,
        });
        events.push(RepresentedStoreLootItemCriteriaEvent::GetLootByType {
            player_guid,
            item_id,
            count,
            loot_type: client_loot_type,
        });
        events.push(RepresentedStoreLootItemCriteriaEvent::LootAnyItem {
            player_guid,
            item_id,
            count,
        });
    }

    /// Observe recorded `StoreLootItem` criteria events (ordered as emitted).
    #[must_use]
    pub fn represented_store_loot_item_criteria_events_like_cpp(
        &self,
    ) -> &[RepresentedStoreLootItemCriteriaEvent] {
        &self.represented_store_loot_item_criteria_events
    }

    /// C++ `Guild::AddGuildNews(GUILD_NEWS_ITEM_LOOTED, ...)` (`Player.cpp:25695-25697`).
    pub fn record_represented_guild_news_item_looted_like_cpp(
        &mut self,
        event: RepresentedGuildNewsItemLootedEvent,
    ) {
        const MAX_LOG: usize = 250;
        let events = &mut self.represented_guild_news_item_looted_events;
        if events.len() >= MAX_LOG {
            events.remove(0);
        }
        events.push(event);
    }

    /// Observe recorded `GUILD_NEWS_ITEM_LOOTED` events.
    #[must_use]
    pub fn represented_guild_news_item_looted_events_like_cpp(
        &self,
    ) -> &[RepresentedGuildNewsItemLootedEvent] {
        &self.represented_guild_news_item_looted_events
    }
}
