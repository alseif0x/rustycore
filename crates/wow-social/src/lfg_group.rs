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
//! Recorded boundaries: `CHAR_UPD_GROUP_TYPE` / `_SaveToDB`, dungeon teleport,
//! and client-visible `SMSG_AURA_UPDATE` for `LFG_SPELL_DUNGEON_COOLDOWN` remain
//! deferred.

use std::collections::BTreeSet;

use wow_core::ObjectGuid;

use crate::group::{
    GROUP_CATEGORY_INSTANCE_LIKE_CPP, GROUP_FLAG_LFG_LIKE_CPP, GroupInfo, GroupLfgDbStateLikeCpp,
    GroupMemberRemovalKindLikeCpp, LFG_GROUP_MAX_KICKS_LIKE_CPP, LFG_STATE_DUNGEON_LIKE_CPP,
    LOOT_METHOD_PERSONAL_LIKE_CPP,
};

/// Result of [`crate::group::GroupRegistry::make_or_update_lfg_group_like_cpp`],
/// carrying the updated LFG group snapshot plus any prior-group membership
/// transitions that require session/client fanout outside `GroupRegistry` locks.
#[derive(Debug, Clone)]
pub struct LfgGroupMakeOutcomeLikeCpp {
    pub group: GroupInfo,
    /// Outsiders left behind when a member's departure disbanded their prior
    /// group: `(outsider_guid, previous_group_guid, previous_group_category)`.
    pub disbanded_previous_outsiders: Vec<(ObjectGuid, u64, u8)>,
    /// Prior groups that survived member departure and need a `PartyUpdate`.
    pub surviving_previous_groups: Vec<GroupInfo>,
}

/// C++ `GROUP_FLAG_LFG_RESTRICTED` (`Group.h:98`, `Script_HasLFGRestrictions()`).
pub const GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP: u16 = 0x004;

/// C++ `Group::ConvertToLFG` (`Group.cpp:263-279`, state transition only).
///
/// Sets `GROUP_FLAG_LFG | GROUP_FLAG_LFG_RESTRICTED`, switches category to
/// `GROUP_CATEGORY_INSTANCE`, forces `PERSONAL_LOOT`, and initializes
/// `lfg_kicks_left_like_cpp` to `LFG_GROUP_MAX_KICKS` (`3`) when transitioning
/// from a non-LFG group (preserving remaining kicks on backfill updates).
pub fn convert_to_lfg_like_cpp(group: &mut GroupInfo) {
    let was_lfg = group.is_lfg_group_like_cpp();
    group.group_flags |= GROUP_FLAG_LFG_LIKE_CPP | GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP;
    group.group_category = GROUP_CATEGORY_INSTANCE_LIKE_CPP;
    group.loot_method = LOOT_METHOD_PERSONAL_LIKE_CPP;
    if !was_lfg {
        group.lfg_kicks_left_like_cpp = LFG_GROUP_MAX_KICKS_LIKE_CPP;
    }
}

fn apply_lfg_members_and_settings_like_cpp(
    group: &mut GroupInfo,
    ordered_members: &[(ObjectGuid, u8)],
    dungeon_difficulty_id: u32,
    actual_dungeon_id: u32,
) {
    convert_to_lfg_like_cpp(group);
    for &(member_guid, roles) in ordered_members {
        let _ = group.add_member(member_guid);
        let _ = group.set_lfg_roles_like_cpp(member_guid, roles);
    }
    if dungeon_difficulty_id != 0 {
        let _ = group.set_dungeon_difficulty_id_like_cpp(dungeon_difficulty_id);
    }
    if actual_dungeon_id != 0 {
        group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
            dungeon_id: actual_dungeon_id,
            state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
        });
    }
}

impl crate::group::GroupRegistry {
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
        actual_dungeon_id: u32,
    ) -> Option<LfgGroupMakeOutcomeLikeCpp> {
        let &(first_member, _) = ordered_members.first()?;
        if group_guid == 0 {
            return None;
        }
        let mut disbanded_previous_outsiders: Vec<(ObjectGuid, u64, u8)> = Vec::new();
        let mut candidate_surviving_groups: BTreeSet<u64> = BTreeSet::new();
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
                actual_dungeon_id,
            );
            existing.value().clone()
        } else {
            let mut group = GroupInfo::new(first_member);
            group.group_guid = group_guid;
            apply_lfg_members_and_settings_like_cpp(
                &mut group,
                ordered_members,
                dungeon_difficulty_id,
                actual_dungeon_id,
            );
            let snapshot = group.clone();
            let _ = self.register_group_like_cpp(group_guid, group);
            snapshot
        };
        Some(LfgGroupMakeOutcomeLikeCpp {
            group,
            disbanded_previous_outsiders,
            surviving_previous_groups,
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
        assert_eq!(grp.loot_method, LOOT_METHOD_PERSONAL_LIKE_CPP);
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
        assert!(registry.make_or_update_lfg_group_like_cpp(0, &[(p1, 0x02)], 1, 202).is_none());
        assert!(registry.make_or_update_lfg_group_like_cpp(id, &[], 1, 202).is_none());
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
            outcome.disbanded_previous_outsiders,
            vec![(outsider_a, old_duo_id, GROUP_CATEGORY_HOME_LIKE_CPP)]
        );
        assert_eq!(outcome.surviving_previous_groups.len(), 1);
        assert_eq!(outcome.surviving_previous_groups[0].group_guid, old_trio_id);
        assert_eq!(outcome.surviving_previous_groups[0].leader_guid, outsider_b);
        let grp = registry.get(&premade_id).unwrap();
        assert_eq!(grp.leader_guid, p1);
        assert_eq!(grp.members, vec![p1, p2, p3, p4]);
        assert_eq!(grp.loot_method, LOOT_METHOD_PERSONAL_LIKE_CPP);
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
}
