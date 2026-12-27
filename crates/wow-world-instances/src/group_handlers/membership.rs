// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Group leadership, subgroup, leave, and raid-conversion handler bodies.

use super::{GroupHandlerCxLikeCpp, GroupPublicationTailLikeCpp};
use tracing::warn;
use wow_core::ObjectGuid;
use wow_packet::packets::party::{
    ChangeSubGroup, ConvertRaid, PartyCommandResult, SetAssistantLeader, SetEveryoneIsAssistant,
    SetPartyAssignment, SetPartyLeader, SwapSubGroups, party_result,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_social::group::{
    GROUP_TYPE_NONE_LIKE_CPP, GroupAuthorityErrorLikeCpp, GroupMemberRemovalKindLikeCpp,
    MAX_RAID_SUBGROUPS_LIKE_CPP, MEMBER_FLAG_ASSISTANT_LIKE_CPP,
};
use wow_world_core::session::mailbox::{
    ApplyGroupRemovalLikeCppCommand, ApplyGroupSubgroupLikeCppCommand, SessionCommand,
};
use wow_world_social::group_fanout::{
    connected_group_members_like_cpp, current_group_guid_like_cpp,
    queue_visible_gameobjects_or_spellclicks_refresh_like_cpp, send_group_new_leader_like_cpp,
    send_party_update,
};

impl<'a> GroupHandlerCxLikeCpp<'a> {
    pub async fn handle_set_party_leader(&mut self, mut pkt: wow_packet::WorldPacket) {
        let set_leader = match SetPartyLeader::read(&mut pkt) {
            Ok(set_leader) => set_leader,
            Err(e) => {
                warn!("Bad SetPartyLeader: {e}");
                return;
            }
        };
        let sender_guid = match self.hub.shared().core.player_guid() {
            Some(guid) => guid,
            None => return,
        };
        let group_reg = match self.hub.shared().core.group_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let registry = match self.hub.shared().core.player_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let Some(target) = registry.social_recipient(set_leader.target_guid) else {
            return;
        };
        let target_name = target.player_name;
        let vra = self.hub.shared().core.virtual_realm_address();

        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            set_leader.party_index,
        ) else {
            return;
        };

        let outcome = match group_reg.change_leader_transition_like_cpp(
            group_guid,
            sender_guid,
            set_leader.target_guid,
        ) {
            Ok(outcome) => outcome,
            Err(_) => return,
        };
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        send_group_new_leader_like_cpp(&outcome.group, &registry, &target_name).await;
        send_party_update(&outcome.group, &registry, vra);
    }

    pub async fn handle_set_assistant_leader(&mut self, mut pkt: wow_packet::WorldPacket) {
        let set_assistant = match SetAssistantLeader::read(&mut pkt) {
            Ok(set_assistant) => set_assistant,
            Err(e) => {
                warn!("Bad SetAssistantLeader: {e}");
                return;
            }
        };
        let sender_guid = match self.hub.shared().core.player_guid() {
            Some(guid) => guid,
            None => return,
        };
        let group_reg = match self.hub.shared().core.group_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let registry = match self.hub.shared().core.player_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let vra = self.hub.shared().core.virtual_realm_address();

        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            set_assistant.party_index,
        ) else {
            return;
        };

        let outcome = match group_reg.set_member_flag_transition_like_cpp(
            group_guid,
            sender_guid,
            set_assistant.target,
            set_assistant.apply,
            MEMBER_FLAG_ASSISTANT_LIKE_CPP,
        ) {
            Ok(outcome) => outcome,
            Err(_) => return,
        };
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        send_party_update(&outcome.group, &registry, vra);
    }

    pub async fn handle_set_everyone_is_assistant(&mut self, mut pkt: wow_packet::WorldPacket) {
        let set_everyone = match SetEveryoneIsAssistant::read(&mut pkt) {
            Ok(set_everyone) => set_everyone,
            Err(e) => {
                warn!("Bad SetEveryoneIsAssistant: {e}");
                return;
            }
        };
        let sender_guid = match self.hub.shared().core.player_guid() {
            Some(guid) => guid,
            None => return,
        };
        let group_reg = match self.hub.shared().core.group_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let registry = match self.hub.shared().core.player_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let vra = self.hub.shared().core.virtual_realm_address();

        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            set_everyone.party_index,
        ) else {
            return;
        };

        let outcome = match group_reg.set_everyone_assistant_transition_like_cpp(
            group_guid,
            sender_guid,
            set_everyone.everyone_is_assistant,
        ) {
            Ok(outcome) => outcome,
            Err(_) => return,
        };
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        send_party_update(&outcome.group, &registry, vra);
    }

    pub async fn handle_set_party_assignment(&mut self, mut pkt: wow_packet::WorldPacket) {
        let assignment = match SetPartyAssignment::read(&mut pkt) {
            Ok(assignment) => assignment,
            Err(e) => {
                warn!("Bad SetPartyAssignment: {e}");
                return;
            }
        };
        let sender_guid = match self.hub.shared().core.player_guid() {
            Some(guid) => guid,
            None => return,
        };
        let group_reg = match self.hub.shared().core.group_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let registry = match self.hub.shared().core.player_registry() {
            Some(registry) => std::sync::Arc::clone(registry),
            None => return,
        };
        let vra = self.hub.shared().core.virtual_realm_address();

        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            assignment.party_index,
        ) else {
            return;
        };

        let outcome = match group_reg.set_party_assignment_transition_like_cpp(
            group_guid,
            sender_guid,
            assignment.target,
            assignment.assignment,
            assignment.apply,
        ) {
            Ok(outcome) => outcome,
            Err(_) => return,
        };
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        send_party_update(&outcome.group, &registry, vra);
    }

    /// C++ `WorldSession::HandleChangeSubGroupOpcode`.
    ///
    /// Returns whether the sender's own subgroup changed, so the host can run
    /// the registry-state publication that still belongs to the World session.
    pub async fn handle_change_sub_group(
        &mut self,
        mut pkt: WorldPacket,
    ) -> GroupPublicationTailLikeCpp {
        let change = match ChangeSubGroup::read(&mut pkt) {
            Ok(change) => change,
            Err(e) => {
                warn!("Bad ChangeSubGroup: {e}");
                return GroupPublicationTailLikeCpp::None;
            }
        };

        let Some(sender_guid) = self.hub.shared().core.player_guid() else {
            return GroupPublicationTailLikeCpp::None;
        };
        if usize::from(change.new_subgroup) >= MAX_RAID_SUBGROUPS_LIKE_CPP {
            return GroupPublicationTailLikeCpp::None;
        }

        let Some(group_reg) = self.hub.shared().core.group_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(registry) = self.hub.shared().core.player_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let _vra = self.hub.shared().core.virtual_realm_address();

        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            change.party_index,
        ) else {
            return GroupPublicationTailLikeCpp::None;
        };

        let outcome = match group_reg.change_member_subgroup_like_cpp(
            group_guid,
            sender_guid,
            change.target_guid,
            change.new_subgroup,
        ) {
            Ok(outcome) => outcome,
            Err(_) => return GroupPublicationTailLikeCpp::None,
        };
        let (target_guid, new_subgroup) = outcome.facts;
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        if target_guid == sender_guid {
            return if self.apply_group_subgroup_like_cpp(group_guid, new_subgroup) {
                GroupPublicationTailLikeCpp::SyncThenPartyUpdate {
                    group: outcome.group,
                }
            } else {
                GroupPublicationTailLikeCpp::PartyUpdateOnly {
                    group: outcome.group,
                }
            };
        }
        if let Some(target) = registry.group_presence(target_guid) {
            let _ = registry.deliver_group_state_command_like_cpp(
                target.registration,
                SessionCommand::ApplyGroupSubgroupLikeCpp(ApplyGroupSubgroupLikeCppCommand {
                    group_guid,
                    subgroup: new_subgroup,
                }),
            );
        } else {
            // C++ `Group::ChangeMembersGroup` sets the member's subgroup on the
            // member itself; an unresolvable member reconciles later (#743).
            registry.mark_group_state_reconciliation_like_cpp(target_guid);
        }

        GroupPublicationTailLikeCpp::PartyUpdateOnly {
            group: outcome.group,
        }
    }

    /// C++ `WorldSession::HandleSwapSubGroupsOpcode`.
    ///
    /// Returns whether the sender's own subgroup changed, so the host can run
    /// the registry-state publication that still belongs to the World session.
    pub async fn handle_swap_sub_groups(
        &mut self,
        mut pkt: WorldPacket,
    ) -> GroupPublicationTailLikeCpp {
        let swap = match SwapSubGroups::read(&mut pkt) {
            Ok(swap) => swap,
            Err(e) => {
                warn!("Bad SwapSubGroups: {e}");
                return GroupPublicationTailLikeCpp::None;
            }
        };

        let Some(sender_guid) = self.hub.shared().core.player_guid() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(group_reg) = self.hub.shared().core.group_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(registry) = self.hub.shared().core.player_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let _vra = self.hub.shared().core.virtual_realm_address();

        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            sender_guid,
            swap.party_index,
        ) else {
            return GroupPublicationTailLikeCpp::None;
        };

        let outcome = match group_reg.swap_member_subgroups_like_cpp(
            group_guid,
            sender_guid,
            swap.first_target,
            swap.second_target,
        ) {
            Ok(outcome) => outcome,
            Err(_) => return GroupPublicationTailLikeCpp::None,
        };
        let subgroup_updates = outcome.facts;
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        let mut own_subgroup_changed = false;
        for (member_guid, subgroup) in subgroup_updates {
            if member_guid == sender_guid {
                own_subgroup_changed |= self.apply_group_subgroup_like_cpp(group_guid, subgroup);
            } else if let Some(member) = registry.group_presence(member_guid) {
                let _ = registry.deliver_group_state_command_like_cpp(
                    member.registration,
                    SessionCommand::ApplyGroupSubgroupLikeCpp(ApplyGroupSubgroupLikeCppCommand {
                        group_guid,
                        subgroup,
                    }),
                );
            } else {
                registry.mark_group_state_reconciliation_like_cpp(member_guid);
            }
        }

        if own_subgroup_changed {
            GroupPublicationTailLikeCpp::SyncThenPartyUpdate {
                group: outcome.group,
            }
        } else {
            GroupPublicationTailLikeCpp::PartyUpdateOnly {
                group: outcome.group,
            }
        }
    }

    /// C++ `Player::SetGroup` + `Player::SetSubGroup` for the sender itself.
    ///
    /// The registry-state publication that follows the canonical update stays a
    /// bounded host seam until it moves with its own owners.

    pub async fn handle_leave_group(
        &mut self,
        mut pkt: WorldPacket,
    ) -> GroupPublicationTailLikeCpp {
        let Ok(has_party_index) = pkt.read_bit() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let party_index = if has_party_index {
            let Ok(party_index) = pkt.read_uint8() else {
                return GroupPublicationTailLikeCpp::None;
            };
            Some(party_index)
        } else {
            None
        };

        let Some(my_guid) = self.hub.shared().core.player_guid() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(group_reg) = self.hub.shared().core.group_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(registry) = self.hub.shared().core.player_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let pending_invites = self.hub.shared().core.pending_invites().cloned();
        let vra = self.hub.shared().core.virtual_realm_address();

        // 1. Find the real group or the C++ `GroupInvite` we're currently in.
        let real_group_guid = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            my_guid,
            party_index,
        );
        let pending_invite = pending_invites
            .as_ref()
            .and_then(|pending| pending.get(&my_guid));

        if real_group_guid.is_none() && pending_invite.is_none() {
            return GroupPublicationTailLikeCpp::None;
        };

        if self
            .hub
            .shared()
            .player_in_represented_battleground_like_cpp()
        {
            self.publication_like_cpp()
                .send_packet_realm(&PartyCommandResult {
                    name: String::new(),
                    command: 0,
                    result: party_result::INVITE_RESTRICTED,
                    result_data: 0,
                    result_guid: ObjectGuid::EMPTY,
                });
            return GroupPublicationTailLikeCpp::None;
        }

        let player_name = self.hub.shared().player_name_like_cpp().unwrap_or_default();

        if real_group_guid.is_none() {
            if let (Some(pending_invites), Some(invite)) =
                (pending_invites.as_ref(), pending_invite)
            {
                if invite.leader_guid == my_guid {
                    self.publication_like_cpp()
                        .send_packet_realm(&PartyCommandResult {
                            name: player_name,
                            command: 2,
                            result: party_result::OK,
                            result_data: 0,
                            result_guid: ObjectGuid::EMPTY,
                        });
                    group_reg.cancel_pending_group_like_cpp(pending_invites, invite);
                }
            }
            return GroupPublicationTailLikeCpp::None;
        }
        let gid = real_group_guid.expect("checked above");

        self.publication_like_cpp()
            .send_packet_realm(&PartyCommandResult {
                name: player_name,
                command: 2,
                result: party_result::OK,
                result_data: 0,
                result_guid: ObjectGuid::EMPTY,
            });

        // 2. Remove self from the group through the canonical owner. Connected
        // successor candidates are facts; membership and leader choice are
        // revalidated under the group shard.
        let pre_group_snapshot = group_reg.get(&gid);
        let connected_members = pre_group_snapshot
            .as_ref()
            .map(|group| connected_group_members_like_cpp(group, &registry))
            .unwrap_or_default();

        // C++ `Group::RemoveMember(guid, GROUP_REMOVEMETHOD_LEAVE)` +
        // `LFGGroupScript::OnRemoveMember` (`Group.cpp:580-660`, `LFGScripts.cpp:151-205`):
        // LFG voluntary leave applies Deserter (`71041`) when `!FinishedDungeon` and
        // `remaining >= LFG_GROUP_KICK_VOTES_NEEDED (3)`, sends `LEADER_UNK1 (1)`,
        // keeps a 1-member group alive inside the dungeon, offers backfill continue
        // (`SMSG_LFG_OFFER_CONTINUE`) to the surviving leader, and teleports out.
        let (
            final_group,
            group_category,
            dissolve_remaining,
            disband_lfg_notify,
            offer_continue,
            tail,
        ) = if let Some(pre_group) = pre_group_snapshot.filter(|g| g.is_lfg_group_like_cpp()) {
            const LFG_DUNGEON_DESERTER_DURATION_MS_LIKE_CPP: i32 = 1_800_000;
            let gguid = ObjectGuid::create_group(gid);
            let pre_dungeon_entry = pre_group.lfg_db_state.map_or(0, |s| s.dungeon_id);
            let pre_in_dungeon_db = pre_group.lfg_db_state.and_then(|s| s.state)
                == Some(wow_social::group::LFG_STATE_DUNGEON_LIKE_CPP);
            let (prior_lfg_state, run_dungeon_id, run_finished) = {
                let mut mgr = crate::lfg_manager::GLOBAL_LFG_MANAGER
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                mgr.leave_lfg_member_from_group_like_cpp(gguid, my_guid)
            };
            let raw_dungeon_id = if pre_dungeon_entry != 0 {
                pre_dungeon_entry & 0x00FF_FFFF
            } else {
                run_dungeon_id.unwrap_or(0) & 0x00FF_FFFF
            };
            let dungeon_map_id = (raw_dungeon_id != 0)
                .then(|| {
                    self.lfg_dungeons
                        .and_then(|s| s.get(raw_dungeon_id))
                        .map(|d| d.map)
                })
                .flatten();
            let sole_stays = if pre_group.members.len() == 2
                && let Some(map_id) = dungeon_map_id
                && let Some(sole_guid) = pre_group.members.iter().copied().find(|&g| g != my_guid)
                && let Some(presence) = registry.group_presence(sole_guid)
            {
                if u32::from(presence.map_id) == map_id {
                    true
                } else {
                    self.hub
                        .shared()
                        .core
                        .canonical_map_manager
                        .as_ref()
                        .and_then(|m| m.lock().ok())
                        .and_then(|mgr| {
                            mgr.find_map(u32::from(presence.map_id), presence.instance_id)
                                .and_then(|e| e.map().get_typed_player(sole_guid))
                                .map(|p| !p.unit().is_alive())
                        })
                        .unwrap_or(false)
                }
            } else {
                false
            };

            let Some(outcome) = group_reg.remove_member_lfg_leave_like_cpp(
                gid,
                my_guid,
                &connected_members,
                |_| sole_stays,
            ) else {
                return GroupPublicationTailLikeCpp::None;
            };
            let disband_lfg_notify = if outcome.disbanded {
                let mut mgr = crate::lfg_manager::GLOBAL_LFG_MANAGER
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                mgr.disband_lfg_group_like_cpp(gguid)
            } else {
                Vec::new()
            };
            let group_category = outcome.group_category;
            self.lifecycle
                .persist_group_intents_like_cpp(gid, outcome.persistence)
                .await;

            let dungeon_finished = outcome.dungeon_finished
                || run_finished
                || prior_lfg_state == crate::lfg_manager::LfgStateLikeCpp::FinishedDungeon;
            let in_active_dungeon = !dungeon_finished
                && (prior_lfg_state == crate::lfg_manager::LfgStateLikeCpp::Dungeon
                    || (prior_lfg_state == crate::lfg_manager::LfgStateLikeCpp::None
                        && pre_in_dungeon_db));
            if in_active_dungeon
                && outcome.remaining_count
                    >= crate::lfg_manager::LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP as usize
            {
                let _ = self
                    .hub
                    .shared()
                    .core
                    .player_group_owner_access_like_cpp()
                    .apply_lfg_aura_on_owned_player_like_cpp(
                        crate::lfg_rewards::LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP,
                        LFG_DUNGEON_DESERTER_DURATION_MS_LIKE_CPP,
                    );
            }

            let left_status = crate::lfg_fanout::build_lfg_update_status_like_cpp(
                self.lfg_dungeons,
                wow_packet::packets::misc::LfgRideTicket {
                    requester_guid: my_guid,
                    id: 0,
                    ride_type: 6,
                    time: wow_world_core::session::connection_identity::unix_now(),
                    unknown925: false,
                },
                crate::lfg_manager::LFG_UPDATETYPE_LEADER_UNK1_LIKE_CPP,
                &[],
                0,
                crate::lfg_manager::LfgStateLikeCpp::None,
                true,
            );
            self.publication_like_cpp().send_packet_realm(&left_status);

            let offer_slot = if outcome.dungeon_entry != 0 {
                crate::lfg_fanout::wire_slot_for_dungeon_like_cpp(
                    self.lfg_dungeons,
                    outcome.dungeon_entry,
                )
            } else if raw_dungeon_id != 0 {
                crate::lfg_fanout::wire_slot_for_dungeon_like_cpp(self.lfg_dungeons, raw_dungeon_id)
            } else {
                0
            };
            let offer_continue = (!outcome.disbanded
                && !dungeon_finished
                && offer_slot != 0
                && !outcome.group.leader_guid.is_empty())
            .then_some((outcome.group.leader_guid, offer_slot));
            let tail = match dungeon_map_id {
                Some(map_id) => {
                    GroupPublicationTailLikeCpp::SyncThenVisibilityThenGroupUninviteWithLfgTeleportOut {
                        dungeon_map_id: map_id,
                    }
                }
                None => GroupPublicationTailLikeCpp::SyncThenVisibilityThenGroupUninvite,
            };
            (
                outcome.group,
                group_category,
                outcome.disbanded.then_some(outcome.remaining_members),
                disband_lfg_notify,
                offer_continue,
                tail,
            )
        } else {
            let outcome = match group_reg.remove_member_like_cpp(
                gid,
                my_guid,
                GroupMemberRemovalKindLikeCpp::Leave,
                &connected_members,
            ) {
                Ok(outcome) => outcome,
                Err(_) => return GroupPublicationTailLikeCpp::None,
            };
            let dissolve_remaining = outcome
                .facts
                .disbanded
                .then(|| outcome.facts.remaining_members.clone());
            let group_category = outcome.group.group_category_like_cpp();
            self.lifecycle
                .persist_group_intents_like_cpp(gid, outcome.persistence)
                .await;
            (
                outcome.group,
                group_category,
                dissolve_remaining,
                Vec::new(),
                None,
                GroupPublicationTailLikeCpp::SyncThenVisibilityThenGroupUninvite,
            )
        };

        if let Some(remaining) = dissolve_remaining {
            // Group dissolved — notify every remaining member (`Group::Disband`).
            for &remaining_guid in &remaining {
                if let Some(last) = registry.group_presence(remaining_guid) {
                    let command = ApplyGroupRemovalLikeCppCommand {
                        group_guid: gid,
                        category: group_category,
                        party_type: GROUP_TYPE_NONE_LIKE_CPP,
                        send_group_destroyed: true,
                        send_group_uninvite: false,
                        refresh_visible_gameobjects_or_spellclicks: true,
                        lfg_teleport_out_dungeon_map_id: None,
                    };
                    let _ = registry.deliver_group_state_command_like_cpp(
                        last.registration,
                        SessionCommand::ApplyGroupRemovalLikeCpp(command),
                    );
                } else {
                    // C++ `Group::Disband` clears every connected member's
                    // group in the same operation (#743).
                    registry.mark_group_state_reconciliation_like_cpp(remaining_guid);
                }
            }
            for (rem_guid, ticket, roles) in disband_lfg_notify {
                let status = crate::lfg_fanout::build_lfg_update_status_like_cpp(
                    self.lfg_dungeons,
                    ticket,
                    crate::lfg_manager::LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
                    &[],
                    roles,
                    crate::lfg_manager::LfgStateLikeCpp::None,
                    true,
                );
                crate::lfg_fanout::send_lfg_realm_packet_from_core_like_cpp(
                    self.hub.shared().core,
                    my_guid,
                    rem_guid,
                    &status,
                );
            }
        } else {
            // 3. Send updated PartyUpdate to remaining members.
            send_party_update(&final_group, &registry, vra);
            if let Some((leader_guid, offer_slot)) = offer_continue {
                let offer = wow_packet::packets::lfg::LfgOfferContinue { slot: offer_slot };
                crate::lfg_fanout::send_lfg_realm_packet_from_core_like_cpp(
                    self.hub.shared().core,
                    my_guid,
                    leader_guid,
                    &offer,
                );
            }
        }

        // 4. Uninvite self.
        self.detach_self_from_group_like_cpp(group_category);
        tail
    }

    /// C++ `WorldSession::HandleConvertRaidOpcode`.
    ///
    /// Returns `(registry_sync, visibility_refresh)`.
    pub async fn handle_convert_raid(
        &mut self,
        mut pkt: WorldPacket,
    ) -> GroupPublicationTailLikeCpp {
        let convert = match ConvertRaid::read(&mut pkt) {
            Ok(convert) => convert,
            Err(e) => {
                warn!("Bad ConvertRaid: {e}");
                return GroupPublicationTailLikeCpp::None;
            }
        };

        let Some(my_guid) = self.hub.shared().core.player_guid() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(group_reg) = self.hub.shared().core.group_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(group_guid) = current_group_guid_like_cpp(
            &group_reg,
            self.resolved_group_guid_like_cpp(),
            my_guid,
            None,
        ) else {
            return GroupPublicationTailLikeCpp::None;
        };
        let Some(registry) = self.hub.shared().core.player_registry().cloned() else {
            return GroupPublicationTailLikeCpp::None;
        };
        let vra = self.hub.shared().core.virtual_realm_address();

        let outcome = match group_reg.convert_group_like_cpp(group_guid, my_guid, convert.raid) {
            Ok(outcome) => outcome,
            Err(GroupAuthorityErrorLikeCpp::GroupTooLarge) => {
                self.publication_like_cpp()
                    .send_packet_realm(&PartyCommandResult {
                        name: String::new(),
                        command: 0,
                        result: party_result::OK,
                        result_data: 0,
                        result_guid: ObjectGuid::EMPTY,
                    });
                return GroupPublicationTailLikeCpp::None;
            }
            Err(_) => return GroupPublicationTailLikeCpp::None,
        };
        self.publication_like_cpp()
            .send_packet_realm(&PartyCommandResult {
                name: String::new(),
                command: 0,
                result: party_result::OK,
                result_data: 0,
                result_guid: ObjectGuid::EMPTY,
            });
        self.lifecycle
            .persist_group_intents_like_cpp(group_guid, outcome.persistence)
            .await;

        // `queue_visible...` may wait on a full member command channel. Clone
        // the value and release DashMap's read guard before the first await so
        // unrelated group mutations are never stalled behind that backpressure.
        send_party_update(&outcome.group, &registry, vra);
        queue_visible_gameobjects_or_spellclicks_refresh_like_cpp(
            &outcome.group,
            &registry,
            my_guid,
        )
        .await;
        GroupPublicationTailLikeCpp::VisibilityOnly
    }
}
