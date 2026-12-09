use super::{LootState, REMOTE_MASTER_LOOT_COMMAND_TIMEOUT};
use tokio::time::timeout;
use wow_core::ObjectGuid;
use wow_loot::{
    CreatureLoot, LootClaimLease, creature_loot_is_allowed_to_player_like_cpp,
    loot_can_be_opened_by_player_like_cpp,
};
use wow_packet::packets::loot::LootEntry;
use wow_world_core::session::HubRef;
use wow_world_core::session::mailbox::{
    MasterLootGiveCommand, MasterLootGiveResult, SessionCommand,
};

impl LootState {
    pub fn represented_loot_can_be_opened_by_player_like_cpp(
        &self,
        loot_guid: ObjectGuid,
        loot: &CreatureLoot,
        player_guid: ObjectGuid,
    ) -> bool {
        if !loot.allowed_looters.contains(&player_guid) {
            return false;
        }

        if self.represented_loot_money_for_player_like_cpp(loot_guid, loot, player_guid) > 0 {
            return true;
        }

        loot_can_be_opened_by_player_like_cpp(loot, player_guid)
    }

    /// C++ `Player::isAllowedToLoot` (`Player.cpp:17963-18005`) against the
    /// creature loot pool, respecting per-player personal-loot money overlays.
    pub fn represented_creature_loot_is_allowed_to_player_like_cpp(
        &self,
        loot_guid: ObjectGuid,
        creature_is_dead: bool,
        player_has_pending_bind: bool,
        loot: &CreatureLoot,
        player_guid: ObjectGuid,
    ) -> bool {
        let effective_coins =
            self.represented_loot_money_for_player_like_cpp(loot_guid, loot, player_guid);
        if effective_coins == loot.coins {
            return creature_loot_is_allowed_to_player_like_cpp(
                creature_is_dead,
                player_has_pending_bind,
                loot,
                player_guid,
            );
        }
        let mut personal_view = loot.clone();
        personal_view.coins = effective_coins;
        creature_loot_is_allowed_to_player_like_cpp(
            creature_is_dead,
            player_has_pending_bind,
            &personal_view,
            player_guid,
        )
    }

    pub async fn request_represented_remote_master_loot_give_like_cpp(
        &self,
        hub: HubRef<'_>,
        target: ObjectGuid,
        owner_guid: ObjectGuid,
        loot_obj: ObjectGuid,
        loot_list_id: u8,
        dungeon_encounter_id: u32,
        entry: LootEntry,
        claim: Option<LootClaimLease>,
    ) -> MasterLootGiveResult {
        let Some(player_guid) = hub.core.player_guid() else {
            return MasterLootGiveResult::TargetMismatch;
        };
        let Some(registry) = hub.core.player_registry() else {
            return MasterLootGiveResult::TargetMismatch;
        };
        let Some(command_address) = registry.control_address(target) else {
            return MasterLootGiveResult::TargetMismatch;
        };

        let (result_tx, result_rx) = flume::bounded(1);
        let command = SessionCommand::MasterLootGive(MasterLootGiveCommand {
            master_guid: player_guid,
            loot_owner: owner_guid,
            loot_obj,
            loot_list_id,
            dungeon_encounter_id,
            entry,
            claim,
            result_tx,
        });

        if command_address.try_send(command).is_err() {
            return MasterLootGiveResult::TargetMismatch;
        }

        timeout(REMOTE_MASTER_LOOT_COMMAND_TIMEOUT, result_rx.recv_async())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(MasterLootGiveResult::TargetMismatch)
    }

    pub async fn request_represented_remote_master_loot_give_with_access_like_cpp(
        &self,
        access: crate::LootHubAccessLikeCpp<'_>,
        target: ObjectGuid,
        owner_guid: ObjectGuid,
        loot_obj: ObjectGuid,
        loot_list_id: u8,
        dungeon_encounter_id: u32,
        entry: LootEntry,
        claim: Option<LootClaimLease>,
    ) -> MasterLootGiveResult {
        self.request_represented_remote_master_loot_give_like_cpp(
            access.as_hub_ref(),
            target,
            owner_guid,
            loot_obj,
            loot_list_id,
            dungeon_encounter_id,
            entry,
            claim,
        )
        .await
    }

    pub fn represented_master_loot_target_exists_like_cpp<'a>(
        &self,
        hub: impl crate::LootHubRefArgLikeCpp<'a>,
        target: ObjectGuid,
    ) -> bool {
        let hub = crate::hub_access::into_hub_ref(hub);
        if hub.core.player_guid() == Some(target) {
            return true;
        }

        let instance_id = hub
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
            .unwrap_or(0);
        hub.core
            .player_registry()
            .and_then(|registry| {
                registry.loot_delivery_recipient(
                    target,
                    hub.core.player_map_id_like_cpp(),
                    instance_id,
                )
            })
            .is_some()
    }
}
