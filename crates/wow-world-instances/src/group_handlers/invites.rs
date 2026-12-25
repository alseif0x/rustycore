// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Group invite, invite-response, uninvite, random-roll, and loot-opt-out handler bodies.

use super::{
    GroupHandlerCxLikeCpp, GroupPublicationTailLikeCpp,
    current_player_party_invite_map_instance_like_cpp,
};
use rand::Rng;
use tracing::warn;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_packet::packets::misc::{RandomRoll, RandomRollClient};
use wow_packet::packets::party::{
    GroupDecline, OptOutOfLoot, PartyCommandResult, PartyInviteServer, PartyUninvite, party_result,
};
use wow_packet::{ClientPacket, ServerPacket, WorldPacket};
use wow_social::group::{
    AcceptGroupInviteResultLikeCpp, CreateGroupInviteResultLikeCpp, GROUP_CATEGORY_HOME_LIKE_CPP,
    GROUP_TYPE_NONE_LIKE_CPP, GROUP_TYPE_NORMAL_LIKE_CPP, GroupAuthorityErrorLikeCpp,
    GroupMemberRemovalKindLikeCpp,
};
use wow_world_core::session::mailbox::{
    ApplyGroupJoinLikeCppCommand, ApplyGroupRemovalLikeCppCommand, SessionCommand,
};
use wow_world_core::session::state::hub_support::player_team_for_race_cpp;
use wow_world_social::group_fanout::{
    current_group_guid_like_cpp, send_party_update, send_realm_packet_to_player_like_cpp,
    send_realm_party_invite_to_player_like_cpp, target_social_has_inviter_friend_like_cpp,
    target_social_ignores_inviter_like_cpp,
};

impl<'a> GroupHandlerCxLikeCpp<'a> {
    /// C++ `WorldSession::HandlePartyInviteOpcode`.
    pub async fn handle_party_invite(&mut self, mut pkt: WorldPacket) {
        tracing::info!(
            account = self.hub.shared().core.account_id,
            "handle_party_invite called"
        );
        // — parse —
        let has_party_index = pkt.read_bit().unwrap_or(false);
        let _ = pkt.reset_bits(); // ResetBitPos / flush partial byte

        let name_len = match pkt.read_bits(9) {
            Ok(n) => n as usize,
            Err(e) => {
                warn!("PartyInvite: name_len read error: {}", e);
                return;
            }
        };
        let realm_len = match pkt.read_bits(9) {
            Ok(n) => n as usize,
            Err(e) => {
                warn!("PartyInvite: realm_len read error: {}", e);
                return;
            }
        };

        let proposed_roles = pkt.read_uint32().unwrap_or(0);

        let _target_guid = match pkt.read_packed_guid() {
            Ok(g) => g,
            Err(e) => {
                warn!("PartyInvite: target_guid read error: {}", e);
                return;
            }
        };
        let target_name = match pkt.read_string(name_len) {
            Ok(s) => s,
            Err(e) => {
                warn!("PartyInvite: target_name read error: {}", e);
                return;
            }
        };
        let _realm_name = pkt.read_string(realm_len).unwrap_or_default();
        let party_index = if has_party_index {
            pkt.read_uint8().ok()
        } else {
            None
        };
        tracing::info!(account = self.hub.shared().core.account_id, target_name = %target_name, "PartyInvite parsed");

        // — setup —
        let my_guid = match self.hub.shared().core.player_guid() {
            Some(g) => g,
            None => return,
        };

        // 2. Target must exist in the player registry (lookup by name — robust against GUID mismatch).
        let registry = match self.hub.shared().core.player_registry() {
            Some(r) => r,
            None => return,
        };

        // Find target by name (case-insensitive), same pattern as whisper handler.
        let target_snapshot = match registry.social_recipient_by_name(&target_name) {
            Some(target) => target,
            None => {
                warn!(
                    "PartyInvite: target '{}' not found in registry",
                    target_name
                );
                self.send_party_result_like_cpp(target_name.clone(), party_result::BAD_PLAYER_NAME);
                return;
            }
        };
        let real_target_guid = target_snapshot.guid;
        let canonical_target_name = if target_snapshot.player_name.is_empty() {
            target_name
        } else {
            target_snapshot.player_name.clone()
        };

        // Don't invite yourself (compare by real GUID from registry).
        if real_target_guid == my_guid {
            self.send_party_result_like_cpp(canonical_target_name, party_result::BAD_PLAYER_NAME);
            return;
        }

        // C++ `HandlePartyInviteOpcode` rejects inviting GM targets unless
        // `GM.AllowInvite` / `CONFIG_ALLOW_GM_GROUP` is enabled.
        if !self.policy.allow_gm_group
            && self.hub.shared().player_is_game_master_like_cpp() != Some(true)
            && target_snapshot.is_game_master
        {
            self.send_party_result_like_cpp(canonical_target_name, party_result::BAD_PLAYER_NAME);
            return;
        }

        if !self.policy.allow_two_side_interaction
            && self.hub.shared().player_is_game_master_like_cpp() != Some(true)
            && player_team_for_race_cpp(self.hub.shared().player_race_like_cpp())
                != player_team_for_race_cpp(target_snapshot.race)
        {
            self.send_party_result_like_cpp(canonical_target_name, party_result::WRONG_FACTION);
            return;
        }

        let (inviter_map_id, inviter_instance_id) =
            current_player_party_invite_map_instance_like_cpp(self.hub.shared(), registry, my_guid);
        if inviter_instance_id != 0
            && target_snapshot.instance_id != 0
            && inviter_instance_id != target_snapshot.instance_id
            && inviter_map_id == target_snapshot.map_id
        {
            self.send_party_result_like_cpp(
                canonical_target_name,
                party_result::TARGET_NOT_IN_INSTANCE,
            );
            return;
        }

        if target_snapshot.instance_id != 0 {
            let Some(inviter_difficulty_id) = self
                .instances
                .resolved_dungeon_difficulty_id_like_cpp(self.hub.shared())
            else {
                self.send_party_result_like_cpp(canonical_target_name, party_result::IGNORING_YOU);
                return;
            };
            if target_snapshot.dungeon_difficulty_id != inviter_difficulty_id {
                self.send_party_result_like_cpp(canonical_target_name, party_result::IGNORING_YOU);
                return;
            }
        }

        // C++ `WorldSession::HandlePartyInviteOpcode` (`GroupHandler.cpp:102`):
        // fast-path check canonical in-memory `PlayerSocial::HasIgnore(guid, accountGuid)`
        // before falling back to DB persistence.
        let inviter_account_guid = wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(
            self.hub.shared().core,
        );
        let social_port = self.lifecycle.social_persistence_port_like_cpp();
        if wow_world_core::account_mute_registry::canonical_player_ignores_across_maps_like_cpp(
            self.hub.shared().core,
            real_target_guid,
            my_guid,
            inviter_account_guid,
        ) || target_social_ignores_inviter_like_cpp(
                social_port.clone(),
                real_target_guid,
                my_guid,
                self.hub.shared().core.account_id,
            )
            .await
        {
            self.send_party_result_like_cpp(canonical_target_name, party_result::IGNORING_YOU);
            return;
        }

        if u32::from(self.hub.shared().player_level_like_cpp()) < self.policy.minimum_level
            && !target_social_has_inviter_friend_like_cpp(social_port, real_target_guid, my_guid)
                .await
        {
            self.send_party_result_like_cpp(canonical_target_name, party_result::INVITE_RESTRICTED);
            return;
        }

        // 3. The owner revalidates pending/group/category/capacity state and
        // records the invite as one transition.
        let pending = match self.hub.shared().core.pending_invites() {
            Some(p) => p,
            None => return,
        };

        let inviter_name = self.hub.shared().player_name_like_cpp().unwrap_or_default();
        let vra = self.hub.shared().core.virtual_realm_address();
        let (realm_name, realm_name_normalized) = self
            .hub
            .shared()
            .core
            .realm_names_for_address_like_cpp(vra)
            .map(|(actual, normalized)| (actual.to_string(), normalized.to_string()))
            .unwrap_or_default();

        let group_reg = match self.hub.shared().core.group_registry() {
            Some(r) => r,
            None => return,
        };

        let inviter_group_guid = current_group_guid_like_cpp(
            group_reg,
            self.resolved_group_guid_like_cpp(),
            my_guid,
            party_index,
        );
        let lookup_category = party_index.unwrap_or(GROUP_CATEGORY_HOME_LIKE_CPP);
        let invite = match group_reg.create_invite_like_cpp(
            pending,
            my_guid,
            real_target_guid,
            inviter_group_guid,
            lookup_category,
            GROUP_CATEGORY_HOME_LIKE_CPP,
        ) {
            CreateGroupInviteResultLikeCpp::Created(invite) => invite,
            CreateGroupInviteResultLikeCpp::TargetAlreadyInvited => {
                self.send_party_result_like_cpp(
                    canonical_target_name,
                    party_result::ALREADY_IN_GROUP,
                );
                return;
            }
            CreateGroupInviteResultLikeCpp::TargetAlreadyGrouped => {
                self.send_party_result_like_cpp(
                    canonical_target_name,
                    party_result::ALREADY_IN_GROUP,
                );
                let invite = PartyInviteServer {
                    can_accept: false,
                    proposed_roles: proposed_roles as u8,
                    inviter_name: inviter_name.clone(),
                    inviter_guid: my_guid,
                    inviter_bnet_account_guid: ObjectGuid::create_global(
                        HighGuid::WowAccount,
                        0,
                        self.hub.shared().core.account_id as i64,
                    ),
                    virtual_realm_address: vra,
                    realm_name: realm_name.clone(),
                    realm_name_normalized: realm_name_normalized.clone(),
                };
                let _ = send_realm_packet_to_player_like_cpp(
                    registry,
                    target_snapshot.registration,
                    real_target_guid,
                    invite.to_bytes(),
                )
                .await;
                return;
            }
            CreateGroupInviteResultLikeCpp::InviterNotLeaderOrAssistant => {
                // C++ `GroupHandler.cpp:141`: `SendPartyResult(PARTY_OP_INVITE, "", ERR_NOT_LEADER)`.
                self.send_party_result_like_cpp(String::new(), party_result::NOT_LEADER);
                return;
            }
            CreateGroupInviteResultLikeCpp::GroupFull => {
                // C++ `GroupHandler.cpp:147`: `SendPartyResult(PARTY_OP_INVITE, "", ERR_GROUP_FULL)`.
                self.send_party_result_like_cpp(String::new(), party_result::GROUP_FULL);
                return;
            }
            CreateGroupInviteResultLikeCpp::InviterPendingInviteeNotCreated
            | CreateGroupInviteResultLikeCpp::MissingInviterGroup
            | CreateGroupInviteResultLikeCpp::WrongCategory => return,
        };

        // 7. Send invite dialog to the target.
        let invite_packet = PartyInviteServer {
            can_accept: true,
            proposed_roles: proposed_roles as u8,
            inviter_name: inviter_name.clone(),
            inviter_guid: my_guid,
            inviter_bnet_account_guid: ObjectGuid::create_global(
                HighGuid::WowAccount,
                0,
                self.hub.shared().core.account_id as i64,
            ),
            virtual_realm_address: vra,
            realm_name,
            realm_name_normalized,
        };
        if !send_realm_party_invite_to_player_like_cpp(
            registry,
            target_snapshot.registration,
            real_target_guid,
            invite_packet.to_bytes(),
        )
        .await
        {
            group_reg.cancel_invite_like_cpp(pending, real_target_guid, invite);
            self.send_party_result_like_cpp(canonical_target_name, party_result::BAD_PLAYER_NAME);
            return;
        }

        // 7. Confirm back to self.
        self.publication_like_cpp()
            .send_packet_realm(&PartyCommandResult {
                name: canonical_target_name,
                command: 0,
                result: party_result::OK,
                result_data: 0,
                result_guid: ObjectGuid::EMPTY,
            });
    }

    /// C++ `WorldSession::HandleRandomRollOpcode`.
    pub async fn handle_random_roll(&mut self, mut pkt: WorldPacket) {
        let roll = match RandomRollClient::read(&mut pkt) {
            Ok(roll) => roll,
            Err(e) => {
                warn!("Bad RandomRoll: {e}");
                return;
            }
        };

        if roll.min > roll.max || roll.max > 1_000_000 {
            return;
        }

        let Some(sender_guid) = self.hub.shared().core.player_guid() else {
            return;
        };

        let result = rand::thread_rng().gen_range(roll.min..=roll.max);
        let response = RandomRoll {
            roller: sender_guid,
            roller_wow_account: ObjectGuid::new(
                (HighGuid::WowAccount as i64) << 58,
                i64::from(self.hub.shared().core.account_id),
            ),
            min: roll.min,
            max: roll.max,
            result,
        };
        let bytes = response.to_bytes();

        let Some(group_reg) = self.hub.shared().core.group_registry().cloned() else {
            self.publication_like_cpp().send_packet(&response);
            return;
        };

        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            None,
        ) else {
            self.publication_like_cpp().send_packet(&response);
            return;
        };

        let Some(group) = group_reg.get(&group_guid) else {
            self.publication_like_cpp().send_packet(&response);
            return;
        };

        let Some(registry) = self.hub.shared().core.player_registry().cloned() else {
            self.publication_like_cpp().send_packet(&response);
            return;
        };

        let mut sent_to_sender = false;
        // C++ `group->BroadcastPacket(randomRoll.Write(), false)` includes the roller.
        for member_guid in &group.members {
            if let Some(member) = registry.group_presence(*member_guid) {
                let _ = registry.send_current_packet(member.registration, bytes.clone());
                if *member_guid == sender_guid {
                    sent_to_sender = true;
                }
            }
        }

        if !sent_to_sender {
            self.publication_like_cpp().send_packet(&response);
        }
    }

    /// C++ `WorldSession::HandleOptOutOfLootOpcode`.
    pub async fn handle_opt_out_of_loot(&mut self, mut pkt: WorldPacket) {
        let opt_out = match OptOutOfLoot::read(&mut pkt) {
            Ok(opt_out) => opt_out,
            Err(e) => {
                warn!("Bad OptOutOfLoot: {e}");
                return;
            }
        };

        if self.hub.shared().core.player_guid().is_none() {
            if opt_out.pass_on_loot {
                warn!("CMSG_OPT_OUT_OF_LOOT value<>0 for not-loaded character");
            }
            return;
        }

        let _ = self
            .loot
            .set_pass_on_group_loot_like_cpp(&mut self.hub, opt_out.pass_on_loot);
    }

    /// C++ `WorldSession::HandlePartyInviteResponseOpcode`.
    pub async fn handle_party_invite_response(
        &mut self,
        mut pkt: WorldPacket,
    ) -> GroupPublicationTailLikeCpp {
        let has_party_index = pkt.read_bit().unwrap_or(false);
        let accept = pkt.read_bit().unwrap_or(false);
        let has_roles = pkt.read_bit().unwrap_or(false);

        let party_index = if has_party_index {
            pkt.read_uint8().ok()
        } else {
            None
        };
        if has_roles {
            let _ = pkt.read_uint8();
        }

        let Some(my_guid) = self.hub.shared().core.player_guid() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let my_name = self.hub.shared().player_name_like_cpp().unwrap_or_default();

        // Clone Arcs immediately so we hold no borrow on `self` later.
        let Some(pending) = self.hub.shared().core.pending_invites().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };

        // 1. Must have a pending C++ `GroupInvite`.
        let Some(invite) = pending.get(&my_guid) else {
            return GroupPublicationTailLikeCpp::None;
        };

        let Some(registry) = self.hub.shared().core.player_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(group_reg) = self.hub.shared().core.group_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        // 2. Declined?
        if !accept {
            let Some(invite) = group_reg.decline_invite_like_cpp(&pending, my_guid, party_index)
            else {
                return GroupPublicationTailLikeCpp::None;
            };
            if let Some(leader) = registry.group_presence(invite.leader_guid) {
                let decline = GroupDecline { name: my_name };
                let _ = send_realm_packet_to_player_like_cpp(
                    &registry,
                    leader.registration,
                    invite.leader_guid,
                    decline.to_bytes(),
                )
                .await;
            }
            return GroupPublicationTailLikeCpp::None;
        }

        let leader = registry.group_presence(invite.leader_guid);
        let (group, persistence, refresh_visible_gameobjects_or_spellclicks) = match group_reg
            .accept_invite_like_cpp(
                &pending,
                my_guid,
                party_index,
                leader.as_ref().map(|_| invite.leader_guid),
            ) {
            AcceptGroupInviteResultLikeCpp::NoInvite
            | AcceptGroupInviteResultLikeCpp::WrongCategory
            | AcceptGroupInviteResultLikeCpp::AddFailed
            | AcceptGroupInviteResultLikeCpp::AlreadyMember
            | AcceptGroupInviteResultLikeCpp::MissingGroup
            | AcceptGroupInviteResultLikeCpp::MissingLeader => {
                return GroupPublicationTailLikeCpp::None;
            }
            AcceptGroupInviteResultLikeCpp::SelfInvite => {
                warn!(
                    player = %my_guid,
                    "HandlePartyInviteResponse: player tried to accept an invite to his own group"
                );
                return GroupPublicationTailLikeCpp::None;
            }
            AcceptGroupInviteResultLikeCpp::GroupFull => {
                self.publication_like_cpp()
                    .send_packet_realm(&PartyCommandResult {
                        name: String::new(),
                        command: 0,
                        result: party_result::GROUP_FULL,
                        result_data: 0,
                        result_guid: ObjectGuid::EMPTY,
                    });
                return GroupPublicationTailLikeCpp::None;
            }
            AcceptGroupInviteResultLikeCpp::JoinedExisting {
                group,
                subgroup: _,
                persistence,
            } => {
                let is_raid_group = group.is_raid_group();
                (group, persistence, is_raid_group)
            }
            AcceptGroupInviteResultLikeCpp::Created {
                group,
                subgroup: _,
                persistence,
            } => {
                if let Some(leader) = leader.as_ref() {
                    let _ = registry.deliver_group_state_command_like_cpp(
                        leader.registration,
                        SessionCommand::ApplyGroupJoinLikeCpp(ApplyGroupJoinLikeCppCommand {
                            group_guid: group.group_guid,
                            category: group.group_category_like_cpp(),
                            party_type: GROUP_TYPE_NORMAL_LIKE_CPP,
                            subgroup: 0,
                            refresh_visible_gameobjects_or_spellclicks: false,
                            lfg_teleport_on_join: false,
                        }),
                    );
                } else {
                    // The leader is connected but not resolvable this instant
                    // (transfer, detached residence). C++ installs the group on
                    // the leader inside the same operation, so the obligation is
                    // recorded rather than dropped (#743).
                    registry.mark_group_state_reconciliation_like_cpp(invite.leader_guid);
                }
                (group, persistence, false)
            }
        };
        let group_guid = group.group_guid;

        // Attach C++ `Player::m_group` after the Group owner accepted us.
        if let Some(subgroup) = group_reg.get(&group_guid).and_then(|group| {
            group
                .member_slot_like_cpp(my_guid)
                .map(|slot| slot.subgroup)
        }) {
            self.social
                .apply_group_join_like_cpp(&mut self.hub, group_guid, subgroup);
        }
        if let Some(group) = group_reg.get(&group_guid) {
            self.social.send_player_party_type_update_like_cpp(
                self.hub.shared(),
                group.group_category_like_cpp(),
                GROUP_TYPE_NORMAL_LIKE_CPP,
            );
        }
        self.social
            .sync_player_registry_party_member_party_type_like_cpp(self.hub.shared());

        GroupPublicationTailLikeCpp::VisibilityThenPersistThenPartyUpdate {
            group,
            group_guid,
            persistence,
            refresh_visible_gameobjects_or_spellclicks,
        }
    }

    /// C++ `WorldSession::HandlePartyUninviteOpcode`.
    pub async fn handle_party_uninvite(
        &mut self,
        mut pkt: WorldPacket,
    ) -> GroupPublicationTailLikeCpp {
        let uninvite = match PartyUninvite::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!("Bad PartyUninvite: {error}");
                return GroupPublicationTailLikeCpp::None;
            }
        };

        let Some(sender_guid) = self.hub.shared().core.player_guid() else {
            return GroupPublicationTailLikeCpp::None;
        };
        if uninvite.target_guid == sender_guid {
            return GroupPublicationTailLikeCpp::None;
        }

        let Some(group_reg) = self.hub.shared().core.group_registry().cloned() else {
            self.send_party_uninvite_result_like_cpp(party_result::NOT_IN_GROUP);
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(registry) = self.hub.shared().core.player_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let pending_invites = self.hub.shared().core.pending_invites().cloned();
        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            uninvite.party_index,
        ) else {
            self.send_party_uninvite_result_like_cpp(party_result::NOT_IN_GROUP);
            return GroupPublicationTailLikeCpp::None;
        };

        let Some(group_snapshot) = group_reg.get(&group_guid) else {
            return GroupPublicationTailLikeCpp::None;
        };
        // C++ `Player::CanUninviteFromGroup` (`Player.cpp:25122-25130`): on LFG groups,
        // `GetKicksLeft == 0` is checked first (`PARTY_LFG_BOOT_LIMIT`), followed immediately
        // by `sLFGMgr->IsVoteKickActive(gguid)` (`PARTY_LFG_BOOT_IN_PROGRESS = 22`).
        let lfg_group_object_guid = ObjectGuid::create_group(group_guid);
        if group_snapshot.is_lfg_group_like_cpp()
            && group_snapshot.lfg_kicks_left_like_cpp > 0
            && crate::lfg_boot_and_roles::is_global_lfg_vote_kick_active_like_cpp(
                lfg_group_object_guid,
            )
        {
            self.send_party_uninvite_result_like_cpp(party_result::PARTY_LFG_BOOT_IN_PROGRESS);
            return GroupPublicationTailLikeCpp::None;
        }
        let target_has_loot_rolls = registry
            .group_presence(uninvite.target_guid)
            .is_some_and(|target| target.has_active_loot_rolls);
        let sender_map_id = self.hub.shared().core.player_map_id_like_cpp();
        let sender_instance_id = self
            .hub
            .shared()
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.instance_id)
            .unwrap_or(0);
        let any_member_in_combat = group_snapshot.members.iter().any(|member_guid| {
            if *member_guid == sender_guid {
                self.hub.shared().resolved_in_combat_like_cpp() != Some(false)
            } else {
                registry.group_presence(*member_guid).is_some_and(|member| {
                    member.in_combat
                        && member.map_id == sender_map_id
                        && member.instance_id == sender_instance_id
                })
            }
        });
        let outcome = match group_reg.remove_member_like_cpp(
            group_guid,
            uninvite.target_guid,
            GroupMemberRemovalKindLikeCpp::Kick {
                actor_guid: sender_guid,
                actor_in_battleground: self
                    .hub
                    .shared()
                    .player_in_represented_battleground_like_cpp(),
                target_has_loot_rolls,
                any_member_in_actor_map_combat: any_member_in_combat,
            },
            &[],
        ) {
            Ok(outcome) => outcome,
            Err(GroupAuthorityErrorLikeCpp::LfgBootLimit) => {
                self.send_party_uninvite_result_like_cpp(party_result::PARTY_LFG_BOOT_LIMIT);
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::LfgBootTooFewPlayers) => {
                self.send_party_uninvite_result_like_cpp(
                    party_result::PARTY_LFG_BOOT_TOO_FEW_PLAYERS,
                );
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::LfgBootDungeonComplete) => {
                self.send_party_uninvite_result_like_cpp(
                    party_result::PARTY_LFG_BOOT_DUNGEON_COMPLETE,
                );
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::LfgBootLootRolls) => {
                self.send_party_uninvite_result_like_cpp(party_result::PARTY_LFG_BOOT_LOOT_ROLLS);
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::LfgBootInCombat) => {
                self.send_party_uninvite_result_like_cpp(party_result::PARTY_LFG_BOOT_IN_COMBAT);
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::NotLeaderOrAssistant)
            | Err(GroupAuthorityErrorLikeCpp::TargetIsLeader) => {
                self.send_party_uninvite_result_like_cpp(party_result::NOT_LEADER);
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::InviteRestricted) => {
                self.send_party_uninvite_result_like_cpp(party_result::INVITE_RESTRICTED);
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::MissingMember) => {
                if let Some(pending_invites) = pending_invites.as_ref() {
                    if let Some(invite) = pending_invites
                        .get(&uninvite.target_guid)
                        .filter(|invite| invite.group_guid == Some(group_guid))
                    {
                        group_reg.cancel_invite_like_cpp(
                            pending_invites,
                            uninvite.target_guid,
                            invite,
                        );
                        return GroupPublicationTailLikeCpp::None;
                    }
                }
                self.send_party_uninvite_result_like_cpp(party_result::TARGET_NOT_IN_GROUP);
                return GroupPublicationTailLikeCpp::None;
            }
            Err(GroupAuthorityErrorLikeCpp::LfgKickOwnedByVote) => {
                // C++ `LFGGroupScript::OnRemoveMember` (`LFGScripts.cpp:162-170`) ->
                // `LFGMgr::InitBoot` (`LFGMgr.cpp:1260-1285`): start vote-kick and fan out
                // `SMSG_LFG_BOOT_PLAYER` to every member including the victim on realm.
                let now_secs = wow_world_core::session::connection_identity::unix_now();
                let snapshot = crate::lfg_boot_and_roles::init_global_lfg_boot_at_like_cpp(
                    lfg_group_object_guid,
                    sender_guid,
                    uninvite.target_guid,
                    group_snapshot.members.clone(),
                    uninvite.reason.clone(),
                    now_secs,
                );
                crate::lfg_fanout::fanout_boot_player_update_from_core_like_cpp(
                    self.hub.shared().core,
                    sender_guid,
                    &snapshot,
                    now_secs,
                    true,
                );
                return GroupPublicationTailLikeCpp::None;
            }
            Err(_) => return GroupPublicationTailLikeCpp::None,
        };
        let should_disband = outcome.facts.disbanded;
        let group_category = outcome.group.group_category_like_cpp();
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        let cleanup_command = ApplyGroupRemovalLikeCppCommand {
            group_guid,
            category: group_category,
            party_type: GROUP_TYPE_NONE_LIKE_CPP,
            send_group_destroyed: should_disband,
            send_group_uninvite: !should_disband,
            refresh_visible_gameobjects_or_spellclicks: true,
            lfg_teleport_out_dungeon_map_id: None,
        };
        if let Some(target) = registry.group_presence(uninvite.target_guid) {
            let _ = registry.deliver_group_state_command_like_cpp(
                target.registration,
                SessionCommand::ApplyGroupRemovalLikeCpp(cleanup_command),
            );
        } else {
            // C++ `Group::RemoveMember` clears `Player::m_group` on the target
            // itself; an unresolvable target keeps the obligation (#743).
            registry.mark_group_state_reconciliation_like_cpp(uninvite.target_guid);
        }

        if should_disband {
            for &remaining_guid in &outcome.facts.remaining_members {
                if remaining_guid == sender_guid {
                    continue;
                }
                if let Some(member) = registry.group_presence(remaining_guid) {
                    let _ = registry.deliver_group_state_command_like_cpp(
                        member.registration,
                        SessionCommand::ApplyGroupRemovalLikeCpp(ApplyGroupRemovalLikeCppCommand {
                            group_guid,
                            category: group_category,
                            party_type: GROUP_TYPE_NONE_LIKE_CPP,
                            send_group_destroyed: true,
                            send_group_uninvite: false,
                            refresh_visible_gameobjects_or_spellclicks: true,
                            lfg_teleport_out_dungeon_map_id: None,
                        }),
                    );
                } else {
                    registry.mark_group_state_reconciliation_like_cpp(remaining_guid);
                }
            }
            self.detach_self_from_group_like_cpp(group_category);
            return GroupPublicationTailLikeCpp::SyncThenVisibilityThenGroupDestroyed {
                group_guid,
            };
        }

        send_party_update(
            &outcome.group,
            &registry,
            self.hub.shared().core.virtual_realm_address(),
        );
        GroupPublicationTailLikeCpp::None
    }
}
