// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure packet encoders for `Group::Update` (`Group.cpp:70-119`): ready-check
//! events and 2-minute offline-leader handover (`GroupNewLeader` + `PartyUpdate`).

use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::party::{
    GroupNewLeader, PartyDifficultySettings, PartyLootSettings, PartyPlayerInfo, PartyUpdate,
    ReadyCheckCompleted, ReadyCheckResponse, ReadyCheckStarted,
};
use wow_social::group::{GroupInfo, ReadyCheckEventLikeCpp};

/// Per-member snapshot supplied by the runtime owner when encoding an
/// offline-leader `PartyUpdate` fanout strictly outside registry locks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineLeaderMemberSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub name: String,
    pub class: u8,
    pub faction_group: u8,
    pub online: bool,
}

/// Encode one [`ReadyCheckEventLikeCpp`] into wire bytes (`INSTANCE`).
#[must_use]
pub fn encode_ready_check_event_bytes_like_cpp(event: &ReadyCheckEventLikeCpp) -> Vec<u8> {
    match *event {
        ReadyCheckEventLikeCpp::Started {
            party_index,
            party_guid,
            initiator_guid,
            duration_ms,
        } => ReadyCheckStarted {
            party_index,
            party_guid,
            initiator_guid,
            duration_ms,
        }
        .to_bytes(),
        ReadyCheckEventLikeCpp::Response {
            party_guid,
            player,
            is_ready,
        } => ReadyCheckResponse {
            party_guid,
            player,
            is_ready,
        }
        .to_bytes(),
        ReadyCheckEventLikeCpp::Completed {
            party_index,
            party_guid,
        } => ReadyCheckCompleted {
            party_index,
            party_guid,
        }
        .to_bytes(),
    }
}

/// Build `CONNECTION_TYPE_REALM` packets for an offline-leader handover:
/// `(group_new_leader_bytes, Vec<(recipient_guid, party_update_bytes)>)`.
#[must_use]
pub fn build_offline_leader_handover_realm_packets_like_cpp(
    group: &GroupInfo,
    new_leader_name: &str,
    members: &[OfflineLeaderMemberSnapshotLikeCpp],
) -> (Vec<u8>, Vec<(ObjectGuid, Vec<u8>)>) {
    let nl = GroupNewLeader {
        party_index: i8::try_from(group.group_category_like_cpp()).unwrap_or(0),
        name: new_leader_name.to_string(),
    }
    .to_bytes();

    let player_list: Vec<PartyPlayerInfo> = group
        .members
        .iter()
        .map(|&guid| {
            let slot = group.member_slot_like_cpp(guid);
            let snap = members.iter().find(|m| m.guid == guid);
            let name = snap
                .filter(|s| !s.name.is_empty())
                .map(|s| s.name.clone())
                .or_else(|| slot.map(|s| s.name.clone()))
                .unwrap_or_default();
            let class = snap
                .map(|s| s.class)
                .filter(|&c| c != 0)
                .or_else(|| slot.map(|s| s.class))
                .unwrap_or(0);
            let connected = snap.is_some_and(|s| s.online);
            PartyPlayerInfo {
                guid,
                name,
                class,
                faction_group: snap.map_or(1, |s| s.faction_group),
                connected,
                subgroup: slot.map_or(0, |s| s.subgroup),
                flags: slot.map_or(0, |s| s.flags),
                roles_assigned: slot.map_or(0, |s| s.roles),
            }
        })
        .collect();

    let leader_faction = player_list
        .iter()
        .find(|p| p.guid == group.leader_guid)
        .map_or(1, |p| p.faction_group);
    let loot_master = if group.loot_method == 2 {
        group.master_looter_guid
    } else {
        ObjectGuid::EMPTY
    };
    let loot = PartyLootSettings {
        method: group.loot_method,
        loot_master,
        threshold: group.loot_threshold,
    };
    let diff = PartyDifficultySettings {
        dungeon_difficulty_id: group.dungeon_difficulty_id,
        raid_difficulty_id: group.raid_difficulty_id,
        legacy_raid_difficulty_id: group.legacy_raid_difficulty_id,
    };
    let seq = i32::try_from(group.sequence_num).unwrap_or(i32::MAX);

    let mut party_updates = Vec::new();
    for (idx, info) in player_list.iter().enumerate() {
        if !info.connected {
            continue;
        }
        let my_index = i32::try_from(idx).unwrap_or(-1);
        let pkt = PartyUpdate {
            party_flags: group.group_flags,
            party_index: group.group_category_like_cpp(),
            party_type: 1,
            my_index,
            party_guid: group.group_guid,
            sequence_num: seq,
            leader_guid: group.leader_guid,
            leader_faction_group: leader_faction,
            player_list: player_list.clone(),
            loot_settings: Some(loot.clone()),
            difficulty_settings: Some(diff.clone()),
        };
        party_updates.push((info.guid, pkt.to_bytes()));
    }
    (nl, party_updates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_constants::ServerOpcodes;
    use wow_packet::WorldPacket;
    use wow_social::group::MEMBER_FLAG_ASSISTANT_LIKE_CPP;

    #[test]
    fn encodes_ready_check_and_offline_leader_realm_packets() {
        let op = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
        let (leader, member, assist) = (
            ObjectGuid::create_player(1, 301),
            ObjectGuid::create_player(1, 302),
            ObjectGuid::create_player(1, 303),
        );
        let rc = encode_ready_check_event_bytes_like_cpp(&ReadyCheckEventLikeCpp::Completed {
            party_index: 0,
            party_guid: 1,
        });
        assert_eq!(op(&rc), ServerOpcodes::ReadyCheckCompleted as u16);

        let mut group = GroupInfo::new(leader);
        group.add_member(member);
        group.add_member(assist);
        group.convert_to_raid_like_cpp();
        group.set_assistant_leader_flag_like_cpp(assist, true);
        let flags = group.change_leader_like_cpp(assist).unwrap();
        assert_eq!(flags & MEMBER_FLAG_ASSISTANT_LIKE_CPP, 0);

        let snaps = [
            OfflineLeaderMemberSnapshotLikeCpp {
                guid: leader,
                name: "OldLeader".into(),
                class: 1,
                faction_group: 1,
                online: false,
            },
            OfflineLeaderMemberSnapshotLikeCpp {
                guid: member,
                name: "Member".into(),
                class: 2,
                faction_group: 1,
                online: true,
            },
            OfflineLeaderMemberSnapshotLikeCpp {
                guid: assist,
                name: "Assistant".into(),
                class: 3,
                faction_group: 1,
                online: true,
            },
        ];
        let (nl, updates) =
            build_offline_leader_handover_realm_packets_like_cpp(&group, "Assistant", &snaps);
        assert_eq!(op(&nl), ServerOpcodes::GroupNewLeader as u16);
        let mut p = WorldPacket::from_bytes(&nl[2..]);
        assert_eq!(p.read_int8().unwrap(), 0);
        let len = p.read_bits(9).unwrap() as usize;
        assert_eq!(p.read_string(len).unwrap(), "Assistant");
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0].0, member);
        assert_eq!(updates[1].0, assist);
        assert_eq!(op(&updates[0].1), ServerOpcodes::PartyUpdate as u16);
        assert_eq!(op(&updates[1].1), ServerOpcodes::PartyUpdate as u16);
    }
}
