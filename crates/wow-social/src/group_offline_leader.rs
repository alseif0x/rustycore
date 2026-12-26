// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Offline group leader handover tracker (`Group::Update`,
//! `Group::SelectNewPartyOrRaidLeader`, `Group.cpp:70-119, 1837-1846`).

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;

use crate::group::{GroupInfo, MEMBER_FLAG_ASSISTANT_LIKE_CPP};

/// C++ `Group::StartLeaderOfflineTimer` (`Group.cpp:1840`: 2 minutes).
pub const GROUP_LEADER_OFFLINE_HANDOVER_MS_LIKE_CPP: u32 = 120_000;

/// Due offline-leader handover plan selected by `Group::SelectNewPartyOrRaidLeader`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfflineLeaderHandoverPlanLikeCpp {
    pub group_guid: u64,
    pub previous_leader: ObjectGuid,
    pub new_leader: ObjectGuid,
}

/// Leaf-locked tracker for per-group offline-leader timers (`Group.cpp:70-83`).
/// `timers_ms` is never held while reading group snapshots or calling `is_online`.
#[derive(Debug, Default)]
pub struct GroupLeaderOfflineTrackerLikeCpp {
    timers_ms: Mutex<HashMap<u64, u32>>,
}

impl GroupLeaderOfflineTrackerLikeCpp {
    pub fn mark_leader_offline_like_cpp(&self, group_guid: u64) {
        if let Ok(mut timers) = self.timers_ms.lock() {
            timers.insert(group_guid, GROUP_LEADER_OFFLINE_HANDOVER_MS_LIKE_CPP);
        }
    }

    pub fn clear_leader_offline_like_cpp(&self, group_guid: u64) {
        if let Ok(mut timers) = self.timers_ms.lock() {
            timers.remove(&group_guid);
        }
    }

    #[must_use]
    pub fn remaining_ms_like_cpp(&self, group_guid: u64) -> Option<u32> {
        self.timers_ms.lock().ok()?.get(&group_guid).copied()
    }

    pub fn reset_for_tests_like_cpp(&self) {
        if let Ok(mut timers) = self.timers_ms.lock() {
            timers.clear();
        }
    }

    /// C++ `Group::SelectNewPartyOrRaidLeader` (`Group.cpp:85-119`).
    pub fn select_new_party_or_raid_leader_like_cpp(
        group: &GroupInfo,
        mut is_online: impl FnMut(ObjectGuid) -> bool,
    ) -> Option<ObjectGuid> {
        if group.is_raid_group()
            && let Some(slot) = group.member_slots.iter().find(|slot| {
                slot.guid != group.leader_guid
                    && (slot.flags & MEMBER_FLAG_ASSISTANT_LIKE_CPP) != 0
                    && is_online(slot.guid)
            })
        {
            return Some(slot.guid);
        }
        group
            .member_slots
            .iter()
            .find(|slot| slot.guid != group.leader_guid && is_online(slot.guid))
            .map(|slot| slot.guid)
    }

    /// Advance every active group's offline-leader countdown by `diff_ms` and
    /// return due handover plans strictly outside `self.timers_ms`.
    pub fn tick_offline_group_leader_plans_like_cpp(
        &self,
        groups: &[GroupInfo],
        diff_ms: u32,
        mut is_online: impl FnMut(ObjectGuid) -> bool,
    ) -> Vec<OfflineLeaderHandoverPlanLikeCpp> {
        let leader_states: Vec<(u64, bool)> = groups
            .iter()
            .map(|group| (group.group_guid, is_online(group.leader_guid)))
            .collect();
        let active_guids: HashSet<u64> = leader_states.iter().map(|&(guid, _)| guid).collect();

        let mut due_groups = HashSet::new();
        if let Ok(mut timers) = self.timers_ms.lock() {
            timers.retain(|group_guid, _| active_guids.contains(group_guid));
            for &(group_guid, leader_online) in &leader_states {
                if leader_online {
                    timers.remove(&group_guid);
                    continue;
                }
                let remaining = timers
                    .entry(group_guid)
                    .or_insert(GROUP_LEADER_OFFLINE_HANDOVER_MS_LIKE_CPP);
                *remaining = remaining.saturating_sub(diff_ms);
                if *remaining == 0 {
                    timers.remove(&group_guid);
                    due_groups.insert(group_guid);
                }
            }
        }

        let mut plans = Vec::new();
        for group in groups {
            if !due_groups.contains(&group.group_guid) || is_online(group.leader_guid) {
                continue;
            }
            if let Some(new_leader) =
                Self::select_new_party_or_raid_leader_like_cpp(group, &mut is_online)
            {
                plans.push(OfflineLeaderHandoverPlanLikeCpp {
                    group_guid: group.group_guid,
                    previous_leader: group.leader_guid,
                    new_leader,
                });
            }
        }
        plans
    }
}

static GLOBAL_GROUP_LEADER_OFFLINE_TRACKER_LIKE_CPP: LazyLock<GroupLeaderOfflineTrackerLikeCpp> =
    LazyLock::new(GroupLeaderOfflineTrackerLikeCpp::default);

pub fn global_group_leader_offline_tracker_like_cpp() -> &'static GroupLeaderOfflineTrackerLikeCpp {
    &GLOBAL_GROUP_LEADER_OFFLINE_TRACKER_LIKE_CPP
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(low: i64) -> ObjectGuid {
        ObjectGuid::create_player(1, low)
    }

    #[test]
    fn countdown_handover_reconnect_and_all_offline_behavior() {
        let tracker = GroupLeaderOfflineTrackerLikeCpp::default();
        let (leader, offline_m, first_on, second_on) = (player(1), player(2), player(3), player(4));
        let mut group = GroupInfo::new(leader);
        for m in [offline_m, first_on, second_on] {
            group.add_member(m);
        }
        let gid = group.group_guid;
        let groups = [group];

        let online = HashSet::from([first_on, second_on]);
        tracker.mark_leader_offline_like_cpp(gid);
        let t1 = tracker
            .tick_offline_group_leader_plans_like_cpp(&groups, 60_000, |g| online.contains(&g));
        assert!(t1.is_empty());
        assert_eq!(tracker.remaining_ms_like_cpp(gid), Some(60_000));

        // Leader reconnect clears timer; all-offline 2-minute tick is a no-op.
        let t2 = tracker.tick_offline_group_leader_plans_like_cpp(&groups, 1_000, |g| {
            g == leader || online.contains(&g)
        });
        assert!(t2.is_empty());
        assert_eq!(tracker.remaining_ms_like_cpp(gid), None);
        assert!(
            tracker
                .tick_offline_group_leader_plans_like_cpp(&groups, 120_000, |_| false)
                .is_empty()
        );

        // Party handover selects first online member in member_slots order.
        let out = tracker
            .tick_offline_group_leader_plans_like_cpp(&groups, 120_000, |g| online.contains(&g));
        assert_eq!(
            out,
            vec![OfflineLeaderHandoverPlanLikeCpp {
                group_guid: gid,
                previous_leader: leader,
                new_leader: first_on,
            }]
        );
    }

    #[test]
    fn raid_prefers_online_assistant_then_falls_back_to_first_online() {
        let (leader, regular, offline_a, online_a) =
            (player(20), player(21), player(22), player(23));
        let mut raid = GroupInfo::new(leader);
        for m in [regular, offline_a, online_a] {
            raid.add_member(m);
        }
        raid.convert_to_raid_like_cpp();
        raid.set_assistant_leader_flag_like_cpp(offline_a, true);
        raid.set_assistant_leader_flag_like_cpp(online_a, true);

        assert_eq!(
            GroupLeaderOfflineTrackerLikeCpp::select_new_party_or_raid_leader_like_cpp(
                &raid,
                |g| g == regular || g == online_a
            ),
            Some(online_a)
        );
        assert_eq!(
            GroupLeaderOfflineTrackerLikeCpp::select_new_party_or_raid_leader_like_cpp(
                &raid,
                |g| g == regular
            ),
            Some(regular)
        );
    }
}
