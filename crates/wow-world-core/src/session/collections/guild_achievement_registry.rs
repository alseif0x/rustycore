// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.60 canonical guild achievement registry, `CriteriaTree` traversal,
//! member criteria tracking (`Guild::HandleSetAchievementTracking`, `Guild.cpp:1407-1437`),
//! and lock-free startup hydration (`L18` / `L27` / `#48`).

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, RwLock};

use wow_core::ObjectGuid;
use wow_packet::packets::misc::{AllGuildAchievements, GuildCriteriaUpdate};
use wow_persistence::{
    AchievementCriteriaPersistenceOutcomeLikeCpp, GuildAchievementPersistencePortLikeCpp,
};

use super::criteria_tree::CriteriaTreeCatalogLikeCpp;
use super::guild_achievements::{
    GuildAchievementStateLikeCpp, hydrate_guild_achievements_from_port_like_cpp,
    persist_guild_achievements_snapshot_like_cpp,
};

/// Result counts returned by [`GuildAchievementRegistryLikeCpp::flush_dirty_guilds_to_port_like_cpp`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GuildAchievementFlushSummaryLikeCpp {
    pub guilds_flushed: usize,
    pub guilds_failed: usize,
}

/// Walk the `CriteriaTree` subtree rooted at `achievement_id` matching
/// `CriteriaMgr::WalkCriteriaTree` (`Guild.cpp:1423-1430`) and collect every attached criteria ID.
#[must_use]
pub fn collect_criteria_ids_for_achievement_like_cpp(
    catalog: &CriteriaTreeCatalogLikeCpp,
    achievement_id: u32,
) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    let mut queue: VecDeque<u32> = catalog
        .iter_nodes()
        .filter(|node| node.achievement_id == Some(achievement_id))
        .map(|node| node.id)
        .collect();
    let mut visited = HashSet::new();
    while let Some(node_id) = queue.pop_front() {
        if !visited.insert(node_id) {
            continue;
        }
        if let Some(node) = catalog.node(node_id)
            && let Some(criteria_id) = node.criteria_id
        {
            out.insert(criteria_id);
        }
        for &child_id in catalog.children_of(node_id) {
            if !visited.contains(&child_id) {
                queue.push_back(child_id);
            }
        }
    }
    out
}

/// Process-wide canonical registry of per-guild achievement states and per-member tracked
/// criteria IDs (`Guild::m_achievementMgr` + `Guild::Member::m_trackedCriteriaIds`).
#[derive(Debug, Default)]
pub struct GuildAchievementRegistryLikeCpp {
    guilds: RwLock<HashMap<u64, GuildAchievementStateLikeCpp>>,
    tracked_by_member: RwLock<HashMap<ObjectGuid, BTreeSet<u32>>>,
}

static GLOBAL_GUILD_ACHIEVEMENT_REGISTRY: LazyLock<GuildAchievementRegistryLikeCpp> =
    LazyLock::new(GuildAchievementRegistryLikeCpp::new);

/// Access the shared canonical [`GuildAchievementRegistryLikeCpp`].
#[must_use]
pub fn global_guild_achievement_registry_like_cpp() -> &'static GuildAchievementRegistryLikeCpp {
    &GLOBAL_GUILD_ACHIEVEMENT_REGISTRY
}

impl GuildAchievementRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_or_replace_state_like_cpp(&self, state: GuildAchievementStateLikeCpp) {
        if let Ok(mut guard) = self.guilds.write() {
            guard.insert(state.guild_id, state);
        }
    }

    pub fn remove_guild_like_cpp(&self, guild_id: u64) {
        if let Ok(mut guard) = self.guilds.write() {
            guard.remove(&guild_id);
        }
    }

    pub fn with_guild_state_like_cpp<R>(
        &self,
        guild_id: u64,
        f: impl FnOnce(&GuildAchievementStateLikeCpp) -> R,
    ) -> Option<R> {
        let guard = self.guilds.read().ok()?;
        guard.get(&guild_id).map(f)
    }

    pub fn with_guild_state_mut_like_cpp<R>(
        &self,
        guild_id: u64,
        realm_id: u16,
        f: impl FnOnce(&mut GuildAchievementStateLikeCpp) -> R,
    ) -> Option<R> {
        let mut guard = self.guilds.write().ok()?;
        let state = guard
            .entry(guild_id)
            .or_insert_with(|| GuildAchievementStateLikeCpp::new(guild_id, realm_id));
        Some(f(state))
    }

    /// Mirror `Guild::HandleSetAchievementTracking` (`Guild.cpp:1407-1437`):
    /// skips already-completed achievements, walks each achievement's `CriteriaTree` (when the
    /// catalog is loaded), replaces the member's tracked criteria set, and builds the
    /// `SMSG_GUILD_CRITERIA_UPDATE` snapshot (`GuildAchievementMgr::SendAllTrackedCriterias`).
    #[must_use]
    pub fn set_member_tracked_achievements_like_cpp(
        &self,
        guild_id: u64,
        member_guid: ObjectGuid,
        achievement_ids: &[u32],
        catalog: Option<&CriteriaTreeCatalogLikeCpp>,
        tz_offset_minutes: i32,
    ) -> GuildCriteriaUpdate {
        let mut criteria_ids = BTreeSet::new();
        let update = if let Ok(guard) = self.guilds.read() {
            let state = guard.get(&guild_id);
            if let Some(catalog) = catalog {
                for &achievement_id in achievement_ids {
                    if state.is_some_and(|s| s.has_achieved(achievement_id)) {
                        continue;
                    }
                    criteria_ids.extend(collect_criteria_ids_for_achievement_like_cpp(
                        catalog,
                        achievement_id,
                    ));
                }
            }
            let ordered: Vec<u32> = criteria_ids.iter().copied().collect();
            state.map_or_else(GuildCriteriaUpdate::default, |s| {
                s.build_guild_criteria_update_packet_like_cpp(&ordered, tz_offset_minutes)
            })
        } else {
            GuildCriteriaUpdate::default()
        };

        if let Ok(mut tracked) = self.tracked_by_member.write() {
            if criteria_ids.is_empty() {
                tracked.remove(&member_guid);
            } else {
                tracked.insert(member_guid, criteria_ids);
            }
        }
        update
    }

    /// Mirror `Guild::GetMembersTrackingCriteria` (`Guild.cpp`), sorted deterministically.
    #[must_use]
    pub fn members_tracking_criteria_like_cpp(&self, criteria_id: u32) -> Vec<ObjectGuid> {
        let mut members: Vec<ObjectGuid> = self
            .tracked_by_member
            .read()
            .ok()
            .map(|guard| {
                guard
                    .iter()
                    .filter_map(|(&guid, set)| set.contains(&criteria_id).then_some(guid))
                    .collect()
            })
            .unwrap_or_default();
        members.sort_unstable();
        members
    }

    /// Guild-scoped `Guild::GetMembersTrackingCriteria` (`Guild.cpp`, `AchievementMgr.cpp:967`):
    /// intersects tracked members with `guild_members` so updates never leak across guilds.
    #[must_use]
    pub fn guild_members_tracking_criteria_like_cpp(
        &self,
        criteria_id: u32,
        guild_members: &[ObjectGuid],
    ) -> Vec<ObjectGuid> {
        if guild_members.is_empty() {
            return Vec::new();
        }
        let Ok(guard) = self.tracked_by_member.read() else {
            return Vec::new();
        };
        let mut tracking: Vec<ObjectGuid> = guild_members
            .iter()
            .copied()
            .filter(|guid| {
                guard
                    .get(guid)
                    .is_some_and(|set| set.contains(&criteria_id))
            })
            .collect();
        tracking.sort_unstable();
        tracking.dedup();
        tracking
    }

    /// Drop a member's tracked criteria set (on guild leave / kick / logout).
    pub fn clear_member_tracking_like_cpp(&self, member_guid: ObjectGuid) {
        if let Ok(mut tracked) = self.tracked_by_member.write() {
            tracked.remove(&member_guid);
        }
    }

    /// Build `SMSG_ALL_GUILD_ACHIEVEMENTS` (`Guild::SendLoginInfo` -> `SendAllData`, `Guild.cpp:2302`).
    #[must_use]
    pub fn build_all_guild_achievements_packet_like_cpp(
        &self,
        guild_id: u64,
        tz_offset_minutes: i32,
    ) -> AllGuildAchievements {
        self.with_guild_state_like_cpp(guild_id, |state| {
            state.build_all_guild_achievements_packet_like_cpp(tz_offset_minutes)
        })
        .unwrap_or_default()
    }

    /// Hydrate guild achievement states from `port` without holding any registry lock across `.await`.
    /// Returns the number of guilds loaded successfully.
    pub async fn hydrate_guilds_from_port_like_cpp(
        &self,
        guild_ids: &[u64],
        realm_id: u16,
        port: &dyn GuildAchievementPersistencePortLikeCpp,
    ) -> usize {
        let mut loaded = Vec::with_capacity(guild_ids.len());
        for &guild_id in guild_ids {
            if let Ok(state) =
                hydrate_guild_achievements_from_port_like_cpp(guild_id, realm_id, port).await
            {
                loaded.push(state);
            }
        }
        let count = loaded.len();
        if let Ok(mut guard) = self.guilds.write() {
            for state in loaded {
                guard.insert(state.guild_id, state);
            }
        }
        count
    }

    /// Persist dirty guild achievement and criteria-progress rows to `port` without holding any
    /// registry lock across `.await`. Clears `changed` flags strictly on rows whose exact saved
    /// incarnation matches after `Committed`, leaving failed or concurrently updated rows dirty.
    pub async fn flush_dirty_guilds_to_port_like_cpp(
        &self,
        port: &dyn GuildAchievementPersistencePortLikeCpp,
    ) -> GuildAchievementFlushSummaryLikeCpp {
        let dirty_snapshots = {
            let Ok(guard) = self.guilds.read() else {
                return GuildAchievementFlushSummaryLikeCpp::default();
            };
            guard
                .iter()
                .filter_map(|(&guild_id, state)| {
                    let (earned, progress) = state.to_dirty_persist_rows_like_cpp();
                    (!earned.is_empty() || !progress.is_empty())
                        .then_some((guild_id, earned, progress))
                })
                .collect::<Vec<_>>()
        };

        let mut summary = GuildAchievementFlushSummaryLikeCpp::default();
        for (guild_id, earned, progress) in dirty_snapshots {
            let outcome =
                persist_guild_achievements_snapshot_like_cpp(guild_id, &earned, &progress, port)
                    .await;
            if matches!(
                outcome,
                AchievementCriteriaPersistenceOutcomeLikeCpp::Committed
            ) {
                if let Ok(mut guard) = self.guilds.write()
                    && let Some(state) = guard.get_mut(&guild_id)
                {
                    state.mark_saved_snapshot_like_cpp(&earned, &progress);
                }
                summary.guilds_flushed += 1;
            } else {
                summary.guilds_failed += 1;
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::collections::{
        ACHIEVEMENT_FLAG_GUILD_LIKE_CPP, CriteriaEntryLikeCpp, CriteriaProgressModeLikeCpp,
        CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_persistence::{
        GuildAchievementPersistRowLikeCpp, GuildCriteriaProgressPersistRowLikeCpp,
        PersistenceFutureLikeCpp,
    };

    struct StaticPort;
    impl GuildAchievementPersistencePortLikeCpp for StaticPort {
        fn load_guild_achievements_like_cpp(
            &self,
            guild_id: u64,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildAchievementPersistRowLikeCpp>, String>>
        {
            Box::pin(async move {
                Ok(if guild_id == 900 {
                    vec![GuildAchievementPersistRowLikeCpp {
                        achievement_id: 5000,
                        date: 1_700_000_000,
                        guids_csv: "10,".to_string(),
                    }]
                } else {
                    Vec::new()
                })
            })
        }

        fn load_guild_criteria_progress_like_cpp(
            &self,
            _guild_id: u64,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildCriteriaProgressPersistRowLikeCpp>, String>>
        {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn save_guild_achievements_and_criteria_like_cpp<'a>(
            &'a self,
            _guild_id: u64,
            _earned: &'a [GuildAchievementPersistRowLikeCpp],
            _progress: &'a [GuildCriteriaProgressPersistRowLikeCpp],
        ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp> {
            Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
        }

        fn delete_all_guild_achievements_like_cpp(
            &self,
            _guild_id: u64,
        ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp> {
            Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
        }
    }

    #[tokio::test]
    async fn guild_achievement_registry_tracks_criteria_skips_completed_and_hydrates() {
        let mut catalog = CriteriaTreeCatalogLikeCpp::new();
        for cid in [14_001, 14_002, 14_003] {
            catalog.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
                id: cid,
                criteria_type: CriteriaTypeLikeCpp::ReachLevel,
                asset: 0,
                start_event: 0,
                start_asset: 0,
                start_timer_secs: 0,
                fail_event: 0,
                fail_asset: 0,
                reset_on_start: false,
            });
        }
        // Root 100 -> achievement 5000 (completed), child leaf 101 -> criteria 14_001.
        // Root 200 -> achievement 5001 (in progress), child leaves 201 -> 14_002, 202 -> 14_003.
        catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 100,
            parent_id: 0,
            criteria_id: None,
            operator: CriteriaTreeOperatorLikeCpp::CompleteAll,
            amount: 0,
            flags: 0,
            achievement_id: Some(5000),
        });
        catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 101,
            parent_id: 100,
            criteria_id: Some(14_001),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: None,
        });
        catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 200,
            parent_id: 0,
            criteria_id: None,
            operator: CriteriaTreeOperatorLikeCpp::CompleteAll,
            amount: 0,
            flags: 0,
            achievement_id: Some(5001),
        });
        catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 201,
            parent_id: 200,
            criteria_id: Some(14_002),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 10,
            flags: 0,
            achievement_id: None,
        });
        catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 202,
            parent_id: 200,
            criteria_id: Some(14_003),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 5,
            flags: 0,
            achievement_id: None,
        });

        let reg = GuildAchievementRegistryLikeCpp::new();
        assert_eq!(
            reg.hydrate_guilds_from_port_like_cpp(&[900], 1, &StaticPort)
                .await,
            1
        );
        reg.with_guild_state_mut_like_cpp(900, 1, |state| {
            let _ = state.update_guild_criteria_like_cpp(
                14_002,
                CriteriaProgressModeLikeCpp::Set,
                7,
                1_700_000_050,
                10,
            );
            // Already hydrated 5000, so duplicate completion returns None.
            assert!(
                state
                    .complete_guild_achievement_like_cpp(
                        5000,
                        ACHIEVEMENT_FLAG_GUILD_LIKE_CPP,
                        10,
                        1_700_000_060,
                        0,
                        &[],
                    )
                    .is_none()
            );
        });

        let member = ObjectGuid::create_player(1, 10);
        let pkt = reg.set_member_tracked_achievements_like_cpp(
            900,
            member,
            &[5000, 5001],
            Some(&catalog),
            0,
        );
        // 5000 is already achieved -> skipped; 14_002 has progress 7; 14_003 has no progress yet.
        assert_eq!(pkt.progress.len(), 1);
        assert_eq!(pkt.progress[0].criteria_id, 14_002);
        assert_eq!(pkt.progress[0].quantity, 7);
        assert!(reg.members_tracking_criteria_like_cpp(14_001).is_empty());
        assert_eq!(reg.members_tracking_criteria_like_cpp(14_002), vec![member]);
        assert_eq!(reg.members_tracking_criteria_like_cpp(14_003), vec![member]);

        let all = reg.build_all_guild_achievements_packet_like_cpp(900, 0);
        assert_eq!(all.earned.len(), 1);
        assert_eq!(all.earned[0].id, 5000);

        reg.clear_member_tracking_like_cpp(member);
        assert!(reg.members_tracking_criteria_like_cpp(14_002).is_empty());
        reg.remove_guild_like_cpp(900);
        assert!(
            reg.build_all_guild_achievements_packet_like_cpp(900, 0)
                .earned
                .is_empty()
        );
    }

    #[tokio::test]
    async fn flush_dirty_guilds_preserves_post_commit_fence_and_concurrent_updates() {
        use std::sync::{Arc, Mutex};
        struct RecordingPort {
            fail_guild: u64,
            saved: Arc<Mutex<Vec<(u64, usize, usize)>>>,
        }
        impl GuildAchievementPersistencePortLikeCpp for RecordingPort {
            fn load_guild_achievements_like_cpp(
                &self,
                _guild_id: u64,
            ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildAchievementPersistRowLikeCpp>, String>>
            {
                Box::pin(async { Ok(Vec::new()) })
            }
            fn load_guild_criteria_progress_like_cpp(
                &self,
                _guild_id: u64,
            ) -> PersistenceFutureLikeCpp<
                '_,
                Result<Vec<GuildCriteriaProgressPersistRowLikeCpp>, String>,
            > {
                Box::pin(async { Ok(Vec::new()) })
            }
            fn save_guild_achievements_and_criteria_like_cpp<'a>(
                &'a self,
                guild_id: u64,
                earned: &'a [GuildAchievementPersistRowLikeCpp],
                progress: &'a [GuildCriteriaProgressPersistRowLikeCpp],
            ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp>
            {
                self.saved
                    .lock()
                    .unwrap()
                    .push((guild_id, earned.len(), progress.len()));
                let outcome = if guild_id == self.fail_guild {
                    AchievementCriteriaPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: "injected".to_string(),
                    }
                } else {
                    AchievementCriteriaPersistenceOutcomeLikeCpp::Committed
                };
                Box::pin(async move { outcome })
            }
            fn delete_all_guild_achievements_like_cpp(
                &self,
                _guild_id: u64,
            ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp>
            {
                Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
            }
        }

        let reg = GuildAchievementRegistryLikeCpp::new();
        reg.insert_or_replace_state_like_cpp(GuildAchievementStateLikeCpp::new(1, 1)); // clean
        reg.with_guild_state_mut_like_cpp(2, 1, |s| {
            let _ = s.update_guild_criteria_like_cpp(
                100,
                CriteriaProgressModeLikeCpp::Set,
                5,
                10,
                1000,
            );
        });
        reg.with_guild_state_mut_like_cpp(3, 1, |s| {
            let _ = s.update_guild_criteria_like_cpp(
                200,
                CriteriaProgressModeLikeCpp::Set,
                9,
                11,
                1000,
            );
        });

        let saved = Arc::new(Mutex::new(Vec::new()));
        let port = RecordingPort {
            fail_guild: 3,
            saved: Arc::clone(&saved),
        };
        let res = reg.flush_dirty_guilds_to_port_like_cpp(&port).await;
        assert_eq!(
            res,
            GuildAchievementFlushSummaryLikeCpp {
                guilds_flushed: 1,
                guilds_failed: 1
            }
        );
        assert_eq!(saved.lock().unwrap().len(), 2);

        // Guild 2 is now clean; guild 3 remains dirty for retry.
        assert_eq!(
            reg.with_guild_state_like_cpp(2, |s| s.to_dirty_persist_rows_like_cpp().1.len()),
            Some(0)
        );
        assert_eq!(
            reg.with_guild_state_like_cpp(3, |s| s.to_dirty_persist_rows_like_cpp().1.len()),
            Some(1)
        );

        // Exact-incarnation ack keeps a concurrently modified row dirty while clearing an unchanged one.
        reg.with_guild_state_mut_like_cpp(2, 1, |s| {
            let _ = s.update_guild_criteria_like_cpp(
                101,
                CriteriaProgressModeLikeCpp::Set,
                1,
                10,
                1000,
            );
            let _ = s.update_guild_criteria_like_cpp(
                102,
                CriteriaProgressModeLikeCpp::Set,
                1,
                10,
                1000,
            );
            let (e_snap, p_snap) = s.to_dirty_persist_rows_like_cpp();
            let _ = s.update_guild_criteria_like_cpp(
                102,
                CriteriaProgressModeLikeCpp::Set,
                2,
                10,
                1001,
            );
            s.mark_saved_snapshot_like_cpp(&e_snap, &p_snap);
            let (_, still_dirty) = s.to_dirty_persist_rows_like_cpp();
            assert_eq!(still_dirty.len(), 1);
            assert_eq!(still_dirty[0].criteria_id, 102);
            assert_eq!(still_dirty[0].counter, 2);
        });
    }
}
