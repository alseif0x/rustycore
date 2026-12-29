// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! LFG group conversion and proposal-acceptance creation/update
//! (`Group::ConvertToLFG`, `Group.cpp:263-279`; `LFGMgr::MakeNewGroup`,
//! `LFGMgr.cpp:945-1036`).
//!
//! Lives as a sibling of `group/` (`0/0/0` audited hotspot headroom) and adds
//! inherent operations on `crate::group::GroupRegistry` without introducing a
//! separate registry import.
//!
//! Recorded boundaries: full `TeleportTo` / `TeleportToBGEntryPoint` worldport
//! execution (requires `PlayerGameplayState` return-point storage and remote
//! `SessionCommand` teleport delivery) remains deferred; `handle_df_teleport`
//! enforces C++ `LFGMgr::TeleportPlayer` validation gates.

use std::collections::BTreeSet;

use wow_core::ObjectGuid;

use crate::group::{
    GROUP_CATEGORY_INSTANCE_LIKE_CPP, GROUP_FLAG_LFG_LIKE_CPP, GroupDifficultyKindLikeCpp,
    GroupInfo, GroupLfgDbStateLikeCpp, GroupMemberRemovalKindLikeCpp,
    GroupPersistenceIntentLikeCpp, LFG_GROUP_MAX_KICKS_LIKE_CPP, LFG_STATE_DUNGEON_LIKE_CPP,
    LFG_STATE_FINISHED_DUNGEON_LIKE_CPP,
};
use crate::group_loot::LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP;

/// Snapshot returned by [`crate::group::GroupRegistry::lfg_group_dungeon_entry_for_player_like_cpp`]
/// for `LFGMgr::TeleportPlayer` (`LFGMgr.cpp:1366-1370`) and `LFGMgr::JoinLfg` `isContinue`
/// backfill (`LFGMgr.cpp:416-423`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfgGroupDungeonSnapshotLikeCpp {
    pub group_guid: u64,
    pub dungeon_entry: u32,
    pub dungeon_finished: bool,
    pub members: Vec<ObjectGuid>,
}

/// Result of [`crate::group::GroupRegistry::remove_member_lfg_leave_like_cpp`]
/// (`GROUP_REMOVEMETHOD_LEAVE` on `GROUP_FLAG_LFG`, `Group.cpp:580-660`,
/// `LFGScripts.cpp:151-205`).
#[derive(Debug, Clone)]
pub struct LfgLeaveGroupOutcomeLikeCpp {
    pub group: GroupInfo,
    pub group_category: u8,
    pub dungeon_entry: u32,
    pub dungeon_finished: bool,
    pub remaining_count: usize,
    pub disbanded: bool,
    pub remaining_members: Vec<ObjectGuid>,
    pub new_leader_guid: Option<ObjectGuid>,
    pub persistence: Vec<GroupPersistenceIntentLikeCpp>,
}

/// Result of [`crate::group::GroupRegistry::remove_member_lfg_kick_like_cpp`]
/// (`GROUP_REMOVEMETHOD_KICK_LFG`, `LFGMgr.cpp:1344-1345`, `Group.cpp:580-665`).
#[derive(Debug, Clone)]
pub struct LfgKickGroupOutcomeLikeCpp {
    pub group: GroupInfo,
    pub group_category: u8,
    pub dungeon_entry: u32,
    pub dungeon_finished: bool,
    pub kicks_left: u8,
    pub new_leader_guid: Option<ObjectGuid>,
    pub persistence: Vec<GroupPersistenceIntentLikeCpp>,
}

/// Result of [`crate::group::GroupRegistry::make_or_update_lfg_group_like_cpp`],
/// carrying the updated LFG group snapshot, ordered group DB persistence intents,
/// atomic `lfg_data` save tuple (`_SaveToDB`), and prior-group membership
/// transitions that require session/client fanout outside `GroupRegistry` locks.
#[derive(Debug, Clone)]
pub struct LfgGroupMakeOutcomeLikeCpp {
    pub group: GroupInfo,
    /// Outsiders left behind when a member's departure disbanded their prior
    /// group: `(outsider_guid, previous_group_guid, previous_group_category)`.
    pub disbanded_previous_outsiders: Vec<(ObjectGuid, u64, u8)>,
    /// Prior groups that survived member departure and need a `PartyUpdate`.
    pub surviving_previous_groups: Vec<GroupInfo>,
    /// Ordered `groups`/`group_member`/`lfg_data` persistence intents emitted
    /// by prior-group departures plus LFG group creation/conversion/member adds.
    pub persistence: Vec<GroupPersistenceIntentLikeCpp>,
    /// C++ `LFGMgr::_SaveToDB` (`LFGMgr.cpp:98-116`) atomic transaction payload:
    /// `(db_store_id, dungeon_entry, lfg_state)` (`CHAR_DEL_LFG_DATA` + `CHAR_INS_LFG_DATA`).
    pub lfg_db_save: Option<(u32, u32, u8)>,
}

/// C++ `GROUP_FLAG_LFG_RESTRICTED` (`Group.h:98`, `Script_HasLFGRestrictions()`).
pub const GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP: u16 = 0x004;

/// C++ `Group::ConvertToLFG` (`Group.cpp:263-279`, WotLK 3.4.3 RDF loot method).
///
/// Sets `GROUP_FLAG_LFG | GROUP_FLAG_LFG_RESTRICTED`, switches category to
/// `GROUP_CATEGORY_INSTANCE`, forces `NEED_BEFORE_GREED` (`4`; Retail `5`
/// yields `"ERROR!"` in `WowClassic.exe 3.4.3.54261`), and initializes
/// `lfg_kicks_left_like_cpp` to `LFG_GROUP_MAX_KICKS` (`3`) when transitioning
/// from a non-LFG group (preserving remaining kicks on backfill updates).
pub fn convert_to_lfg_like_cpp(group: &mut GroupInfo) {
    let was_lfg = group.is_lfg_group_like_cpp();
    group.group_flags |= GROUP_FLAG_LFG_LIKE_CPP | GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP;
    group.group_category = GROUP_CATEGORY_INSTANCE_LIKE_CPP;
    group.loot_method = LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP;
    if !was_lfg {
        group.lfg_kicks_left_like_cpp = LFG_GROUP_MAX_KICKS_LIKE_CPP;
    }
}

fn apply_lfg_members_and_settings_like_cpp(
    group: &mut GroupInfo,
    ordered_members: &[(ObjectGuid, u8)],
    dungeon_difficulty_id: u32,
    actual_dungeon_entry: u32,
    is_new_group: bool,
    persistence: &mut Vec<GroupPersistenceIntentLikeCpp>,
) {
    let was_lfg = group.is_lfg_group_like_cpp();
    let prev_difficulty = group.dungeon_difficulty_id;
    let prev_members: BTreeSet<ObjectGuid> = group.members.iter().copied().collect();

    convert_to_lfg_like_cpp(group);
    for &(member_guid, roles) in ordered_members {
        let _ = group.add_member(member_guid);
        let _ = group.set_lfg_roles_like_cpp(member_guid, roles);
    }
    if dungeon_difficulty_id != 0 {
        let _ = group.set_dungeon_difficulty_id_like_cpp(dungeon_difficulty_id);
    }
    if actual_dungeon_entry != 0 {
        group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
            dungeon_id: actual_dungeon_entry,
            state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
        });
    }

    if is_new_group {
        // C++ `Group::Create` (`Group.cpp:159-182`) + `Group::AddMember` (`Group.cpp:463-474`).
        persistence.push(GroupPersistenceIntentLikeCpp::InsertGroup {
            db_store_id: group.db_store_id,
            leader_guid: group.leader_guid,
            loot_method: group.loot_method,
            looter_guid: group.looter_guid,
            loot_threshold: group.loot_threshold,
            group_flags: group.group_flags,
            dungeon_difficulty_id: group.dungeon_difficulty_id,
            raid_difficulty_id: group.raid_difficulty_id,
            legacy_raid_difficulty_id: group.legacy_raid_difficulty_id,
            master_looter_guid: group.master_looter_guid,
        });
        for &(member_guid, _) in ordered_members {
            if let Some(slot) = group.member_slot_like_cpp(member_guid) {
                persistence.push(GroupPersistenceIntentLikeCpp::InsertMember {
                    db_store_id: group.db_store_id,
                    member_guid,
                    member_flags: slot.flags,
                    subgroup: slot.subgroup,
                    roles: slot.roles,
                });
            }
        }
    } else {
        // C++ `Group::ConvertToLFG` (`Group.cpp:277` `CHAR_UPD_GROUP_TYPE`).
        if !was_lfg {
            persistence.push(GroupPersistenceIntentLikeCpp::UpdateGroupType {
                db_store_id: group.db_store_id,
                group_flags: group.group_flags,
            });
        }
        for &(member_guid, _) in ordered_members {
            if !prev_members.contains(&member_guid)
                && let Some(slot) = group.member_slot_like_cpp(member_guid)
            {
                persistence.push(GroupPersistenceIntentLikeCpp::InsertMember {
                    db_store_id: group.db_store_id,
                    member_guid,
                    member_flags: slot.flags,
                    subgroup: slot.subgroup,
                    roles: slot.roles,
                });
            }
        }
        if dungeon_difficulty_id != 0 && group.dungeon_difficulty_id != prev_difficulty {
            persistence.push(GroupPersistenceIntentLikeCpp::UpdateDifficulty {
                db_store_id: group.db_store_id,
                kind: GroupDifficultyKindLikeCpp::Dungeon,
                difficulty_id: group.dungeon_difficulty_id,
            });
        }
    }
}

impl crate::group::GroupRegistry {
    /// Look up the player's current LFG group metadata (`group_guid`, `dungeon->Entry()`,
    /// `LFG_STATE_FINISHED_DUNGEON`, and member list) for C++ `LFGMgr::TeleportPlayer`
    /// (`LFGMgr.cpp:1366-1370, 1408-1420`) and `LFGMgr::JoinLfg` `isContinue` (`LFGMgr.cpp:416`).
    #[must_use]
    pub fn lfg_group_dungeon_entry_for_player_like_cpp(
        &self,
        player_guid: ObjectGuid,
    ) -> Option<LfgGroupDungeonSnapshotLikeCpp> {
        let membership = self.member_group_state_like_cpp(player_guid)?;
        let group = self.get(&membership.group_guid)?;
        if !group.is_lfg_group_like_cpp() {
            return None;
        }
        group
            .lfg_db_state
            .map(|state| LfgGroupDungeonSnapshotLikeCpp {
                group_guid: group.group_guid,
                dungeon_entry: state.dungeon_id,
                dungeon_finished: state.state == Some(LFG_STATE_FINISHED_DUNGEON_LIKE_CPP),
                members: group.members,
            })
    }

    /// C++ `LFGMgr::MakeNewGroup` (`LFGMgr.cpp:945-1036`, `GroupRegistry` slice).
    ///
    /// Expects `ordered_members` already sorted per C++ (`leader`, `tank`,
    /// `healer`, `damage`). Removes each member from any different group first
    /// (passing remaining members in join order so a 3+ member home group
    /// elects a successor if its leader departed), then creates or updates the
    /// `GroupInfo` keyed by `group_guid` (matching `ObjectGuid::create_group`
    /// counter), applying `convert_to_lfg_like_cpp`, roles, difficulty, and
    /// `LFG_STATE_DUNGEON`.
    ///
    /// Callers must drop `GLOBAL_LFG_MANAGER` before invoking this method.
    pub fn make_or_update_lfg_group_like_cpp(
        &self,
        group_guid: u64,
        ordered_members: &[(ObjectGuid, u8)],
        dungeon_difficulty_id: u32,
        actual_dungeon_entry: u32,
    ) -> Option<LfgGroupMakeOutcomeLikeCpp> {
        let &(first_member, _) = ordered_members.first()?;
        if group_guid == 0 {
            return None;
        }
        let mut disbanded_previous_outsiders: Vec<(ObjectGuid, u64, u8)> = Vec::new();
        let mut candidate_surviving_groups: BTreeSet<u64> = BTreeSet::new();
        let mut persistence: Vec<GroupPersistenceIntentLikeCpp> = Vec::new();
        for &(member_guid, _) in ordered_members {
            let Some(previous) = self.member_group_state_like_cpp(member_guid) else {
                continue;
            };
            if previous.group_guid == group_guid {
                continue;
            }
            let remaining: Vec<ObjectGuid> = self
                .get(&previous.group_guid)
                .map(|g| {
                    g.members
                        .into_iter()
                        .filter(|&guid| guid != member_guid)
                        .collect()
                })
                .unwrap_or_default();
            if let Ok(transition) = self.remove_member_like_cpp(
                previous.group_guid,
                member_guid,
                GroupMemberRemovalKindLikeCpp::Leave,
                &remaining,
            ) {
                persistence.extend(transition.persistence);
                if transition.facts.disbanded {
                    candidate_surviving_groups.remove(&previous.group_guid);
                    let category = transition.group.group_category_like_cpp();
                    for outsider in transition.facts.remaining_members {
                        if !ordered_members.iter().any(|&(g, _)| g == outsider)
                            && !disbanded_previous_outsiders
                                .iter()
                                .any(|&(g, prev, _)| g == outsider && prev == previous.group_guid)
                        {
                            disbanded_previous_outsiders.push((
                                outsider,
                                previous.group_guid,
                                category,
                            ));
                        }
                    }
                } else {
                    candidate_surviving_groups.insert(previous.group_guid);
                }
            }
        }
        let surviving_previous_groups: Vec<GroupInfo> = candidate_surviving_groups
            .into_iter()
            .filter_map(|id| self.get(&id))
            .collect();
        let group = if let Some(mut existing) = self.groups.get_mut(&group_guid) {
            apply_lfg_members_and_settings_like_cpp(
                existing.value_mut(),
                ordered_members,
                dungeon_difficulty_id,
                actual_dungeon_entry,
                false,
                &mut persistence,
            );
            existing.value().clone()
        } else {
            let mut group = GroupInfo::new(first_member);
            group.group_guid = group_guid;
            apply_lfg_members_and_settings_like_cpp(
                &mut group,
                ordered_members,
                dungeon_difficulty_id,
                actual_dungeon_entry,
                true,
                &mut persistence,
            );
            let snapshot = group.clone();
            let _ = self.register_group_like_cpp(group_guid, group);
            snapshot
        };
        let lfg_db_save = (actual_dungeon_entry != 0 && group.db_store_id != 0).then_some((
            group.db_store_id,
            actual_dungeon_entry,
            LFG_STATE_DUNGEON_LIKE_CPP,
        ));
        Some(LfgGroupMakeOutcomeLikeCpp {
            group,
            disbanded_previous_outsiders,
            surviving_previous_groups,
            persistence,
            lfg_db_save,
        })
    }

    /// C++ `Player::RemoveFromGroup(group, victim, GROUP_REMOVEMETHOD_KICK_LFG)` +
    /// `LFGMgr::DecreaseKicksLeft(gguid)` (`LFGMgr.cpp:1344-1345`, `Group.cpp:580-665`).
    ///
    /// Removes `victim_guid` from the LFG group, decrements `lfg_kicks_left_like_cpp`,
    /// elects an online remaining successor if `victim_guid` was the group leader, and
    /// returns the updated `GroupInfo` snapshot plus `DeleteMember`/`UpdateLeader`
    /// persistence intents. Callers must drop `GLOBAL_LFG_MANAGER` before invoking this.
    pub fn remove_member_lfg_kick_like_cpp(
        &self,
        group_guid: u64,
        victim_guid: ObjectGuid,
        connected_members_in_order: &[ObjectGuid],
    ) -> Option<LfgKickGroupOutcomeLikeCpp> {
        let mut entry = self.groups.get_mut(&group_guid)?;
        let group = entry.value_mut();
        if !group.is_lfg_group_like_cpp() || !group.members.contains(&victim_guid) {
            return None;
        }
        let previous_leader = group.leader_guid;
        let db_store_id = group.db_store_id;
        let group_category = group.group_category_like_cpp();
        let dungeon_entry = group.lfg_db_state.map_or(0, |s| s.dungeon_id);
        let dungeon_finished =
            group.lfg_db_state.and_then(|s| s.state) == Some(LFG_STATE_FINISHED_DUNGEON_LIKE_CPP);

        group.lfg_kicks_left_like_cpp = group.lfg_kicks_left_like_cpp.saturating_sub(1);
        group.remove_member(&victim_guid);

        let mut new_leader_guid = None;
        if !group.members.is_empty() && previous_leader == victim_guid {
            let successor = connected_members_in_order
                .iter()
                .copied()
                .find(|candidate| group.members.contains(candidate))
                .or_else(|| group.members.first().copied());
            if let Some(successor) = successor
                && group.change_leader_like_cpp(successor).is_some()
            {
                new_leader_guid = Some(successor);
            }
        }

        let mut persistence = vec![GroupPersistenceIntentLikeCpp::DeleteMember {
            member_guid: victim_guid,
        }];
        if let Some(leader_guid) = new_leader_guid {
            persistence.push(GroupPersistenceIntentLikeCpp::UpdateLeader {
                db_store_id,
                leader_guid,
            });
        }
        let kicks_left = group.lfg_kicks_left_like_cpp;
        let snapshot = group.clone();
        Some(LfgKickGroupOutcomeLikeCpp {
            group: snapshot,
            group_category,
            dungeon_entry,
            dungeon_finished,
            kicks_left,
            new_leader_guid,
            persistence,
        })
    }

    /// C++ `Group::RemoveMember(guid, GROUP_REMOVEMETHOD_LEAVE)` on an LFG group
    /// (`Group.cpp:580-660`, `LFGScripts.cpp:151-205`).
    ///
    /// Unlike non-LFG groups (which disband below 2 members), an LFG group survives
    /// down to 1 member when `sole_survivor_stays_in_lfg_group(sole_member)` holds
    /// (i.e. the sole remaining player is connected and either dead or still inside
    /// `dungeon_map_id`, `Group.cpp:639-648`). Otherwise, or when 0 members remain,
    /// the LFG group disbands and emits `DeleteGroup` + `DeleteAllMembers` + `DeleteLfgData`.
    pub fn remove_member_lfg_leave_like_cpp(
        &self,
        group_guid: u64,
        member_guid: ObjectGuid,
        connected_members_in_order: &[ObjectGuid],
        sole_survivor_stays_in_lfg_group: impl FnOnce(ObjectGuid) -> bool,
    ) -> Option<LfgLeaveGroupOutcomeLikeCpp> {
        let (
            snapshot,
            group_category,
            dungeon_entry,
            dungeon_finished,
            remaining_count,
            disbanded,
            remaining_members,
            new_leader_guid,
            persistence,
        ) = {
            let mut entry = self.groups.get_mut(&group_guid)?;
            let group = entry.value_mut();
            if !group.is_lfg_group_like_cpp() || !group.members.contains(&member_guid) {
                return None;
            }
            let previous_leader = group.leader_guid;
            let db_store_id = group.db_store_id;
            let group_category = group.group_category_like_cpp();
            let dungeon_entry = group.lfg_db_state.map_or(0, |s| s.dungeon_id);
            let dungeon_finished = group.lfg_db_state.and_then(|s| s.state)
                == Some(LFG_STATE_FINISHED_DUNGEON_LIKE_CPP);

            group.remove_member(&member_guid);
            let remaining_count = group.members.len();
            let remaining_members = group.members.clone();

            let disbanded = match remaining_count {
                0 => true,
                1 => !sole_survivor_stays_in_lfg_group(remaining_members[0]),
                _ => false,
            };

            let mut new_leader_guid = None;
            if !disbanded && previous_leader == member_guid {
                let successor = connected_members_in_order
                    .iter()
                    .copied()
                    .find(|candidate| group.members.contains(candidate))
                    .or_else(|| group.members.first().copied());
                if let Some(successor) = successor
                    && group.change_leader_like_cpp(successor).is_some()
                {
                    new_leader_guid = Some(successor);
                }
            }

            let persistence = if disbanded {
                vec![
                    GroupPersistenceIntentLikeCpp::DeleteGroup { db_store_id },
                    GroupPersistenceIntentLikeCpp::DeleteAllMembers { db_store_id },
                    GroupPersistenceIntentLikeCpp::DeleteLfgData { db_store_id },
                ]
            } else {
                let mut intents = vec![GroupPersistenceIntentLikeCpp::DeleteMember { member_guid }];
                if let Some(leader_guid) = new_leader_guid {
                    intents.push(GroupPersistenceIntentLikeCpp::UpdateLeader {
                        db_store_id,
                        leader_guid,
                    });
                }
                intents
            };
            (
                group.clone(),
                group_category,
                dungeon_entry,
                dungeon_finished,
                remaining_count,
                disbanded,
                remaining_members,
                new_leader_guid,
                persistence,
            )
        };

        if disbanded {
            let _ = self.unregister_group_like_cpp(&group_guid);
        }

        Some(LfgLeaveGroupOutcomeLikeCpp {
            group: snapshot,
            group_category,
            dungeon_entry,
            dungeon_finished,
            remaining_count,
            disbanded,
            remaining_members,
            new_leader_guid,
            persistence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::{GROUP_CATEGORY_HOME_LIKE_CPP, GroupRegistry};

    #[test]
    fn creates_new_lfg_group_with_flags_roles_difficulty_and_kicks() {
        let registry = GroupRegistry::new();
        let (p1, p2, p3) = (
            ObjectGuid::create_player(1, 9001),
            ObjectGuid::create_player(1, 9002),
            ObjectGuid::create_player(1, 9003),
        );
        let run_guid = ObjectGuid::create_group(0x4000_0005);
        let id = run_guid.counter() as u64;
        let outcome = registry
            .make_or_update_lfg_group_like_cpp(id, &[(p1, 0x03), (p2, 0x04), (p3, 0x08)], 2, 205)
            .unwrap();
        assert_eq!(outcome.group.group_guid, id);
        assert!(outcome.disbanded_previous_outsiders.is_empty());
        assert!(outcome.surviving_previous_groups.is_empty());
        assert_eq!(
            outcome.lfg_db_save,
            Some((outcome.group.db_store_id, 205, LFG_STATE_DUNGEON_LIKE_CPP))
        );
        assert_eq!(outcome.persistence.len(), 4);
        assert!(matches!(
            outcome.persistence[0],
            GroupPersistenceIntentLikeCpp::InsertGroup { db_store_id, dungeon_difficulty_id: 2, .. }
                if db_store_id == outcome.group.db_store_id
        ));
        assert!(matches!(
            outcome.persistence[1],
            GroupPersistenceIntentLikeCpp::InsertMember { member_guid, roles: 0x03, .. }
                if member_guid == p1
        ));
        assert!(matches!(
            outcome.persistence[3],
            GroupPersistenceIntentLikeCpp::InsertMember { member_guid, roles: 0x08, .. }
                if member_guid == p3
        ));
        let grp = registry.get(&id).unwrap();
        assert_eq!(grp.group_guid, id);
        assert_eq!(grp.leader_guid, p1);
        assert_eq!(grp.members, vec![p1, p2, p3]);
        assert!(grp.is_lfg_group_like_cpp());
        assert_eq!(
            grp.group_flags & (GROUP_FLAG_LFG_LIKE_CPP | GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP),
            GROUP_FLAG_LFG_LIKE_CPP | GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP
        );
        assert_eq!(grp.group_category, GROUP_CATEGORY_INSTANCE_LIKE_CPP);
        assert_eq!(grp.loot_method, LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP);
        assert_eq!(grp.lfg_kicks_left_like_cpp, LFG_GROUP_MAX_KICKS_LIKE_CPP);
        assert_eq!(grp.dungeon_difficulty_id, 2);
        assert_eq!(grp.get_lfg_roles_like_cpp(p1), 0x03);
        assert_eq!(grp.get_lfg_roles_like_cpp(p2), 0x04);
        assert_eq!(grp.get_lfg_roles_like_cpp(p3), 0x08);
        assert_eq!(
            grp.lfg_db_state,
            Some(GroupLfgDbStateLikeCpp {
                dungeon_id: 205,
                state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
            })
        );
        assert!(
            registry
                .make_or_update_lfg_group_like_cpp(0, &[(p1, 0x02)], 1, 202)
                .is_none()
        );
        assert!(
            registry
                .make_or_update_lfg_group_like_cpp(id, &[], 1, 202)
                .is_none()
        );
    }

    #[test]
    fn converts_existing_group_preserves_backfill_kicks_and_moves_members_out_of_old_groups() {
        let registry = GroupRegistry::new();
        let (p1, p2, p3, p4, outsider_a, outsider_b) = (
            ObjectGuid::create_player(1, 9101),
            ObjectGuid::create_player(1, 9102),
            ObjectGuid::create_player(1, 9103),
            ObjectGuid::create_player(1, 9104),
            ObjectGuid::create_player(1, 9105),
            ObjectGuid::create_player(1, 9106),
        );
        // Existing 2-person home group (will be converted in place).
        let mut premade = GroupInfo::new(p1);
        premade.add_member(p2);
        premade.loot_method = 3;
        premade.group_category = GROUP_CATEGORY_HOME_LIKE_CPP;
        let premade_id = premade.group_guid;
        registry.register_group_like_cpp(premade_id, premade);

        // Old 2-person group holding p3 -> disbands when p3 leaves.
        let mut old_duo = GroupInfo::new(p3);
        old_duo.add_member(outsider_a);
        let old_duo_id = old_duo.group_guid;
        registry.register_group_like_cpp(old_duo_id, old_duo);

        // Old 3-person group led by p4 -> survives with outsider_a/b succession.
        let mut old_trio = GroupInfo::new(p4);
        let outsider_c = ObjectGuid::create_player(1, 9107);
        old_trio.add_member(outsider_b);
        old_trio.add_member(outsider_c);
        let old_trio_id = old_trio.group_guid;
        registry.register_group_like_cpp(old_trio_id, old_trio);

        let outcome = registry
            .make_or_update_lfg_group_like_cpp(
                premade_id,
                &[(p2, 0x02), (p1, 0x04), (p3, 0x08), (p4, 0x08)],
                1,
                202,
            )
            .unwrap();
        assert_eq!(outcome.group.group_guid, premade_id);
        assert_eq!(
            outcome.lfg_db_save,
            Some((outcome.group.db_store_id, 202, LFG_STATE_DUNGEON_LIKE_CPP))
        );
        assert!(
            outcome
                .persistence
                .iter()
                .any(|p| matches!(p, GroupPersistenceIntentLikeCpp::DeleteGroup { .. }))
        );
        assert!(outcome.persistence.iter().any(|p| matches!(
            p,
            GroupPersistenceIntentLikeCpp::UpdateLeader { leader_guid, .. } if *leader_guid == outsider_b
        )));
        assert!(outcome.persistence.iter().any(|p| matches!(
            p,
            GroupPersistenceIntentLikeCpp::UpdateGroupType { db_store_id, .. }
                if *db_store_id == outcome.group.db_store_id
        )));
        let inserted_for_premade: Vec<ObjectGuid> = outcome
            .persistence
            .iter()
            .filter_map(|p| match *p {
                GroupPersistenceIntentLikeCpp::InsertMember {
                    db_store_id,
                    member_guid,
                    ..
                } if db_store_id == outcome.group.db_store_id => Some(member_guid),
                _ => None,
            })
            .collect();
        assert_eq!(inserted_for_premade, vec![p3, p4]);
        assert_eq!(
            outcome.disbanded_previous_outsiders,
            vec![(outsider_a, old_duo_id, GROUP_CATEGORY_HOME_LIKE_CPP)]
        );
        assert_eq!(outcome.surviving_previous_groups.len(), 1);
        assert_eq!(outcome.surviving_previous_groups[0].group_guid, old_trio_id);
        assert_eq!(outcome.surviving_previous_groups[0].leader_guid, outsider_b);
        let grp = registry.get(&premade_id).unwrap();
        assert_eq!(grp.leader_guid, p1);
        assert_eq!(grp.members, vec![p1, p2, p3, p4]);
        assert_eq!(grp.loot_method, LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP);
        assert_eq!(grp.group_category, GROUP_CATEGORY_INSTANCE_LIKE_CPP);
        assert_eq!(grp.lfg_kicks_left_like_cpp, 3);
        assert!(registry.get(&old_duo_id).is_none());
        let trio = registry.get(&old_trio_id).unwrap();
        assert_eq!(trio.leader_guid, outsider_b);
        assert_eq!(trio.members, vec![outsider_b, outsider_c]);

        // Exhaust kicks and verify a backfill call does not reset them to 3.
        let mut exhausted = grp;
        exhausted.lfg_kicks_left_like_cpp = 0;
        registry.register_group_like_cpp(premade_id, exhausted);
        let p5 = ObjectGuid::create_player(1, 9108);
        assert_eq!(
            registry
                .make_or_update_lfg_group_like_cpp(premade_id, &[(p5, 0x08)], 1, 202)
                .map(|o| o.group.group_guid),
            Some(premade_id)
        );
        let updated = registry.get(&premade_id).unwrap();
        assert_eq!(updated.lfg_kicks_left_like_cpp, 0);
        assert_eq!(updated.get_lfg_roles_like_cpp(p5), 0x08);
    }

    #[test]
    fn lfg_kick_decrements_kicks_rotates_leader_and_emits_persistence_intents() {
        let registry = GroupRegistry::new();
        let (p1, p2, p3, p4, p5) = (
            ObjectGuid::create_player(1, 9201),
            ObjectGuid::create_player(1, 9202),
            ObjectGuid::create_player(1, 9203),
            ObjectGuid::create_player(1, 9204),
            ObjectGuid::create_player(1, 9205),
        );
        let run_guid = ObjectGuid::create_group(0x4000_0009);
        let id = run_guid.counter() as u64;
        let made = registry
            .make_or_update_lfg_group_like_cpp(
                id,
                &[(p1, 0x03), (p2, 0x04), (p3, 0x08), (p4, 0x08), (p5, 0x08)],
                1,
                202,
            )
            .unwrap();
        assert_eq!(made.group.lfg_kicks_left_like_cpp, 3);
        let kicked = registry
            .remove_member_lfg_kick_like_cpp(id, p1, &[p3, p4])
            .expect("LFG kick succeeds");
        assert_eq!(kicked.kicks_left, 2);
        assert_eq!(kicked.group.members.len(), 4);
        assert!(!kicked.group.members.contains(&p1));
        assert_eq!(kicked.new_leader_guid, Some(p3));
        assert_eq!(kicked.group.leader_guid, p3);
        assert_eq!(kicked.dungeon_entry, 202);
        assert!(!kicked.dungeon_finished);
        assert_eq!(kicked.persistence.len(), 2);
        assert!(matches!(
            kicked.persistence[0],
            GroupPersistenceIntentLikeCpp::DeleteMember { member_guid } if member_guid == p1
        ));
        assert!(matches!(
            kicked.persistence[1],
            GroupPersistenceIntentLikeCpp::UpdateLeader { leader_guid, .. } if leader_guid == p3
        ));
    }

    #[test]
    fn lfg_leave_keeps_sole_survivor_in_dungeon_and_disbands_outside() {
        let registry = GroupRegistry::new();
        let (p1, p2) = (
            ObjectGuid::create_player(1, 9301),
            ObjectGuid::create_player(1, 9302),
        );
        let id = ObjectGuid::create_group(0x4000_0009).counter() as u64;
        let made = registry
            .make_or_update_lfg_group_like_cpp(id, &[(p1, 0x03), (p2, 0x04)], 1, 202)
            .unwrap();
        let kept = registry
            .remove_member_lfg_leave_like_cpp(id, p1, &[p2], |sole| {
                assert_eq!(sole, p2);
                true
            })
            .unwrap();
        assert!(!kept.disbanded);
        assert_eq!(kept.remaining_count, 1);
        assert_eq!(kept.group.leader_guid, p2);
        assert_eq!(kept.new_leader_guid, Some(p2));
        assert!(registry.get(&id).is_some());

        let gone = registry
            .remove_member_lfg_leave_like_cpp(id, p2, &[], |_| false)
            .unwrap();
        assert!(gone.disbanded);
        assert_eq!(gone.remaining_count, 0);
        assert!(registry.get(&id).is_none());
        assert_eq!(
            gone.persistence,
            vec![
                GroupPersistenceIntentLikeCpp::DeleteGroup {
                    db_store_id: made.group.db_store_id,
                },
                GroupPersistenceIntentLikeCpp::DeleteAllMembers {
                    db_store_id: made.group.db_store_id,
                },
                GroupPersistenceIntentLikeCpp::DeleteLfgData {
                    db_store_id: made.group.db_store_id,
                },
            ]
        );

        let id2 = ObjectGuid::create_group(0x4000_000A).counter() as u64;
        let _ = registry
            .make_or_update_lfg_group_like_cpp(id2, &[(p1, 0x03), (p2, 0x04)], 1, 202)
            .unwrap();
        let disband_outside = registry
            .remove_member_lfg_leave_like_cpp(id2, p1, &[p2], |_| false)
            .unwrap();
        assert!(disband_outside.disbanded);
        assert_eq!(disband_outside.remaining_count, 1);
        assert_eq!(disband_outside.remaining_members, vec![p2]);
        assert!(registry.get(&id2).is_none());
    }
}
