// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.57 guild achievement runtime state, evaluator, and persistence helpers
//! mirroring C++ `GuildAchievementMgr` (`AchievementMgr.cpp:676-1025`, L18 / L24 / L27 / #48).

use std::collections::{BTreeMap, BTreeSet};

use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, pack_session_wow_time};
use wow_packet::packets::misc::{
    AllGuildAchievements, EarnedAchievement, GuildAchievementDeleted, GuildAchievementEarned,
    GuildAchievementMembers, GuildCriteriaDeleted, GuildCriteriaProgress, GuildCriteriaUpdate,
};
use wow_persistence::{
    AchievementCriteriaPersistenceOutcomeLikeCpp, GuildAchievementPersistRowLikeCpp,
    GuildAchievementPersistencePortLikeCpp, GuildCriteriaProgressPersistRowLikeCpp,
};

use super::achievements_runtime::{
    CriteriaProgressModeLikeCpp, compute_next_criteria_counter_like_cpp,
};

/// C++ `ACHIEVEMENT_FLAG_COUNTER` (`DBCEnums.h:84`): statistic only, never completes.
pub const ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP: i32 = 0x0000_0001;
/// C++ `ACHIEVEMENT_FLAG_HIDDEN` (`DBCEnums.h:85`): internal only, not sent to client.
pub const ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP: i32 = 0x0000_0002;
/// C++ `ACHIEVEMENT_FLAG_REALM_FIRST_REACH` (`DBCEnums.h:92`).
pub const ACHIEVEMENT_FLAG_REALM_FIRST_REACH_LIKE_CPP: i32 = 0x0000_0100;
/// C++ `ACHIEVEMENT_FLAG_REALM_FIRST_KILL` (`DBCEnums.h:93`).
pub const ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP: i32 = 0x0000_0200;
/// C++ `ACHIEVEMENT_FLAG_GUILD` (`DBCEnums.h:98`).
pub const ACHIEVEMENT_FLAG_GUILD_LIKE_CPP: i32 = 0x0000_4000;
/// C++ `ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS` (`DBCEnums.h:99`).
pub const ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP: i32 = 0x0000_8000;
/// C++ `ACHIEVEMENT_FLAG_TRACKING_FLAG` (`DBCEnums.h:104`): excluded from achievement points.
pub const ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP: i32 = 0x0010_0000;

/// Completed guild achievement entry (`CompletedAchievementData`, `AchievementMgr.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuildCompletedAchievementLikeCpp {
    pub date: i64,
    pub completing_player_guids: BTreeSet<u64>,
    pub changed: bool,
}

/// Guild criteria progress entry (`CriteriaProgress`, `CriteriaHandler.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuildCriteriaProgressEntryLikeCpp {
    pub counter: u64,
    pub date: i64,
    pub completed_guid_low: u64,
    pub changed: bool,
}

/// Parse C++ `GuildAchievementMgr::LoadFromDB` comma-separated `guids` column
/// (`AchievementMgr.cpp:735-737`, ignoring empty segments such as the trailing comma).
#[must_use]
pub fn parse_guild_achievement_guids_csv_like_cpp(csv: &str) -> BTreeSet<u64> {
    csv.split(',')
        .filter_map(|part| {
            let trimmed = part.trim();
            (!trimmed.is_empty()).then(|| trimmed.parse::<u64>().ok())?
        })
        .collect()
}

/// Format completing player low GUIDs matching C++ `GuildAchievementMgr::SaveToDB`
/// (`AchievementMgr.cpp:798-801`: `guid1,guid2,`, or empty string when none).
#[must_use]
pub fn format_guild_achievement_guids_csv_like_cpp(guids: &BTreeSet<u64>) -> String {
    let mut out = String::new();
    for guid in guids {
        use std::fmt::Write as _;
        let _ = write!(out, "{guid},");
    }
    out
}

/// Canonical per-guild achievement and criteria progress state (`GuildAchievementMgr`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildAchievementStateLikeCpp {
    pub guild_id: u64,
    pub realm_id: u16,
    pub achievement_points: u32,
    pub completed: BTreeMap<u32, GuildCompletedAchievementLikeCpp>,
    pub progress: BTreeMap<u32, GuildCriteriaProgressEntryLikeCpp>,
}

impl GuildAchievementStateLikeCpp {
    #[must_use]
    pub fn new(guild_id: u64, realm_id: u16) -> Self {
        Self {
            guild_id,
            realm_id,
            achievement_points: 0,
            completed: BTreeMap::new(),
            progress: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn guild_guid(&self) -> ObjectGuid {
        ObjectGuid::create_guild(HighGuid::Guild, self.realm_id, self.guild_id as i64)
    }

    #[must_use]
    pub fn has_achieved(&self, achievement_id: u32) -> bool {
        self.completed.contains_key(&achievement_id)
    }

    fn player_guid_from_low(&self, low: u64) -> ObjectGuid {
        if low == 0 {
            ObjectGuid::EMPTY
        } else {
            ObjectGuid::create_player(self.realm_id, low as i64)
        }
    }

    /// Hydrate state from MariaDB rows (`GuildAchievementMgr::LoadFromDB`, `AchievementMgr.cpp:719-778`).
    /// Loaded rows start with `changed = false`.
    pub fn hydrate_from_rows_like_cpp(
        &mut self,
        earned: &[GuildAchievementPersistRowLikeCpp],
        progress: &[GuildCriteriaProgressPersistRowLikeCpp],
    ) {
        self.completed.clear();
        for row in earned {
            self.completed.insert(
                row.achievement_id,
                GuildCompletedAchievementLikeCpp {
                    date: row.date,
                    completing_player_guids: parse_guild_achievement_guids_csv_like_cpp(
                        &row.guids_csv,
                    ),
                    changed: false,
                },
            );
        }
        self.progress.clear();
        for row in progress {
            self.progress.insert(
                row.criteria_id,
                GuildCriteriaProgressEntryLikeCpp {
                    counter: row.counter,
                    date: row.date,
                    completed_guid_low: row.completed_guid_low,
                    changed: false,
                },
            );
        }
    }

    /// Update guild criteria counter under C++ `SetCriteriaProgress` semantics.
    /// Returns `Some(new_counter)` when the counter changed and marks the row dirty.
    pub fn update_guild_criteria_like_cpp(
        &mut self,
        criteria_id: u32,
        mode: CriteriaProgressModeLikeCpp,
        change_value: u64,
        now_unix: i64,
        player_guid_low: u64,
    ) -> Option<u64> {
        let current = self
            .progress
            .get(&criteria_id)
            .map_or(0, |entry| entry.counter);
        let next = compute_next_criteria_counter_like_cpp(current, change_value, mode)?;
        self.progress.insert(
            criteria_id,
            GuildCriteriaProgressEntryLikeCpp {
                counter: next,
                date: now_unix,
                completed_guid_low: player_guid_low,
                changed: true,
            },
        );
        Some(next)
    }

    /// Mirror `CriteriaHandler::RemoveCriteriaProgress` + `GuildAchievementMgr::SendCriteriaProgressRemoved`
    /// (`CriteriaHandler.cpp:1035-1048`, `AchievementMgr.cpp:984-990`): zeroes the counter,
    /// marks the row dirty, and emits `SMSG_GUILD_CRITERIA_DELETED`.
    pub fn remove_guild_criteria_progress_like_cpp(
        &mut self,
        criteria_id: u32,
    ) -> Option<GuildCriteriaDeleted> {
        let entry = self.progress.get_mut(&criteria_id)?;
        entry.counter = 0;
        entry.changed = true;
        Some(GuildCriteriaDeleted {
            guild_guid: self.guild_guid(),
            criteria_id: criteria_id as i32,
        })
    }

    /// Mirror `GuildAchievementMgr::CompletedAchievement` (`AchievementMgr.cpp:925-963`).
    /// Rejects `ACHIEVEMENT_FLAG_COUNTER` and duplicate completions; captures `eligible_member_guids_low`
    /// only when `ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS` is set; skips points when
    /// `ACHIEVEMENT_FLAG_TRACKING_FLAG` is set.
    #[allow(clippy::too_many_arguments)]
    pub fn complete_guild_achievement_like_cpp(
        &mut self,
        achievement_id: u32,
        flags: i32,
        points: u32,
        now_unix: i64,
        tz_offset_minutes: i32,
        eligible_member_guids_low: &[u64],
    ) -> Option<GuildAchievementEarned> {
        if (flags & ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP) != 0 || self.has_achieved(achievement_id) {
            return None;
        }
        let mut completing_player_guids = BTreeSet::new();
        if (flags & ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP) != 0 {
            completing_player_guids.extend(
                eligible_member_guids_low
                    .iter()
                    .copied()
                    .filter(|&guid| guid != 0),
            );
        }
        self.completed.insert(
            achievement_id,
            GuildCompletedAchievementLikeCpp {
                date: now_unix,
                completing_player_guids,
                changed: true,
            },
        );
        if (flags & ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP) == 0 {
            self.achievement_points = self.achievement_points.saturating_add(points);
        }
        Some(GuildAchievementEarned {
            guild_guid: self.guild_guid(),
            achievement_id,
            packed_time_earned: pack_session_wow_time(now_unix, tz_offset_minutes),
        })
    }

    /// Mirror `GuildAchievementMgr::Reset` (`AchievementMgr.cpp:680-702`), returning the
    /// `SMSG_GUILD_ACHIEVEMENT_DELETED` packets to broadcast before calling `DeleteFromDB`.
    pub fn reset_guild_achievements_like_cpp(
        &mut self,
        now_unix: i64,
        tz_offset_minutes: i32,
    ) -> Vec<GuildAchievementDeleted> {
        let guild_guid = self.guild_guid();
        let packed_time_deleted = pack_session_wow_time(now_unix, tz_offset_minutes);
        let packets = self
            .completed
            .keys()
            .map(|&achievement_id| GuildAchievementDeleted {
                guild_guid,
                achievement_id,
                packed_time_deleted,
            })
            .collect();
        self.completed.clear();
        self.progress.clear();
        self.achievement_points = 0;
        packets
    }

    /// Mirror `GuildAchievementMgr::SendAllData` (`AchievementMgr.cpp:831-850`).
    #[must_use]
    pub fn build_all_guild_achievements_packet_like_cpp(
        &self,
        tz_offset_minutes: i32,
    ) -> AllGuildAchievements {
        let earned = self
            .completed
            .iter()
            .map(|(&id, data)| EarnedAchievement {
                id,
                packed_date: pack_session_wow_time(data.date, tz_offset_minutes),
                owner: ObjectGuid::EMPTY,
                realm: 0,
            })
            .collect();
        AllGuildAchievements { earned }
    }

    /// Mirror `GuildAchievementMgr::SendAllTrackedCriterias` / `SendCriteriaUpdate`
    /// (`AchievementMgr.cpp:884-907`, `965-982`).
    #[must_use]
    pub fn build_guild_criteria_update_packet_like_cpp(
        &self,
        criteria_ids: &[u32],
        tz_offset_minutes: i32,
    ) -> GuildCriteriaUpdate {
        let mut progress = Vec::with_capacity(criteria_ids.len());
        for &criteria_id in criteria_ids {
            if let Some(entry) = self.progress.get(&criteria_id) {
                progress.push(GuildCriteriaProgress {
                    criteria_id: criteria_id as i32,
                    date_created: 0,
                    date_started: 0,
                    packed_date_updated: pack_session_wow_time(entry.date, tz_offset_minutes),
                    quantity: entry.counter,
                    player_guid: self.player_guid_from_low(entry.completed_guid_low),
                    unused_10_1_5: 0,
                    flags: 0,
                });
            }
        }
        GuildCriteriaUpdate { progress }
    }

    /// Mirror `GuildAchievementMgr::SendAchievementMembers` (`AchievementMgr.cpp:909-923`).
    #[must_use]
    pub fn build_guild_achievement_members_packet_like_cpp(
        &self,
        achievement_id: u32,
    ) -> Option<GuildAchievementMembers> {
        let data = self.completed.get(&achievement_id)?;
        let members = data
            .completing_player_guids
            .iter()
            .map(|&low| self.player_guid_from_low(low))
            .collect();
        Some(GuildAchievementMembers {
            guild_guid: self.guild_guid(),
            achievement_id: achievement_id as i32,
            members,
        })
    }

    /// Snapshot only dirty (`changed == true`) rows for atomic persistence.
    #[must_use]
    pub fn to_dirty_persist_rows_like_cpp(
        &self,
    ) -> (
        Vec<GuildAchievementPersistRowLikeCpp>,
        Vec<GuildCriteriaProgressPersistRowLikeCpp>,
    ) {
        self.collect_persist_rows(true)
    }

    /// Snapshot all rows (dirty and clean) for persistence/inspection.
    #[must_use]
    pub fn to_persist_rows_like_cpp(
        &self,
    ) -> (
        Vec<GuildAchievementPersistRowLikeCpp>,
        Vec<GuildCriteriaProgressPersistRowLikeCpp>,
    ) {
        self.collect_persist_rows(false)
    }

    fn collect_persist_rows(
        &self,
        dirty_only: bool,
    ) -> (
        Vec<GuildAchievementPersistRowLikeCpp>,
        Vec<GuildCriteriaProgressPersistRowLikeCpp>,
    ) {
        let earned = self
            .completed
            .iter()
            .filter(|(_, data)| !dirty_only || data.changed)
            .map(
                |(&achievement_id, data)| GuildAchievementPersistRowLikeCpp {
                    achievement_id,
                    date: data.date,
                    guids_csv: format_guild_achievement_guids_csv_like_cpp(
                        &data.completing_player_guids,
                    ),
                },
            )
            .collect();
        let progress = self
            .progress
            .iter()
            .filter(|(_, entry)| !dirty_only || entry.changed)
            .map(
                |(&criteria_id, entry)| GuildCriteriaProgressPersistRowLikeCpp {
                    criteria_id,
                    counter: entry.counter,
                    date: entry.date,
                    completed_guid_low: entry.completed_guid_low,
                },
            )
            .collect();
        (earned, progress)
    }

    /// Clear `changed` flags strictly after the persistence port reports `Committed`.
    pub fn mark_all_saved_like_cpp(&mut self) {
        for data in self.completed.values_mut() {
            data.changed = false;
        }
        for entry in self.progress.values_mut() {
            entry.changed = false;
        }
    }

    /// Clear `changed` flags only on rows whose current values still match the exact snapshot
    /// confirmed `Committed`, preserving any concurrent mutation that occurred during `.await`.
    pub fn mark_saved_snapshot_like_cpp(
        &mut self,
        earned: &[GuildAchievementPersistRowLikeCpp],
        progress: &[GuildCriteriaProgressPersistRowLikeCpp],
    ) {
        for row in earned {
            if let Some(data) = self.completed.get_mut(&row.achievement_id)
                && data.date == row.date
                && format_guild_achievement_guids_csv_like_cpp(&data.completing_player_guids)
                    == row.guids_csv
            {
                data.changed = false;
            }
        }
        for row in progress {
            if let Some(entry) = self.progress.get_mut(&row.criteria_id)
                && entry.counter == row.counter
                && entry.date == row.date
                && entry.completed_guid_low == row.completed_guid_low
            {
                entry.changed = false;
            }
        }
    }
}

/// Persist a pre-snapshotted guild achievement delta via `GuildAchievementPersistencePortLikeCpp`
/// (callers drop any registry/guild lock before `.await` and clear dirty flags only on `Committed`).
pub async fn persist_guild_achievements_snapshot_like_cpp(
    guild_id: u64,
    earned: &[GuildAchievementPersistRowLikeCpp],
    progress: &[GuildCriteriaProgressPersistRowLikeCpp],
    port: &dyn GuildAchievementPersistencePortLikeCpp,
) -> AchievementCriteriaPersistenceOutcomeLikeCpp {
    if earned.is_empty() && progress.is_empty() {
        return AchievementCriteriaPersistenceOutcomeLikeCpp::Committed;
    }
    port.save_guild_achievements_and_criteria_like_cpp(guild_id, earned, progress)
        .await
}

/// Load and hydrate `GuildAchievementStateLikeCpp` from `GuildAchievementPersistencePortLikeCpp`.
pub async fn hydrate_guild_achievements_from_port_like_cpp(
    guild_id: u64,
    realm_id: u16,
    port: &dyn GuildAchievementPersistencePortLikeCpp,
) -> Result<GuildAchievementStateLikeCpp, String> {
    let earned = port.load_guild_achievements_like_cpp(guild_id).await?;
    let progress = port.load_guild_criteria_progress_like_cpp(guild_id).await?;
    let mut state = GuildAchievementStateLikeCpp::new(guild_id, realm_id);
    state.hydrate_from_rows_like_cpp(&earned, &progress);
    Ok(state)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use wow_persistence::PersistenceFutureLikeCpp;

    use super::*;

    struct FakeGuildAchievementPort {
        earned: Mutex<Vec<GuildAchievementPersistRowLikeCpp>>,
        progress: Mutex<Vec<GuildCriteriaProgressPersistRowLikeCpp>>,
        fail_save: bool,
    }

    impl GuildAchievementPersistencePortLikeCpp for FakeGuildAchievementPort {
        fn load_guild_achievements_like_cpp(
            &self,
            _guild_id: u64,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildAchievementPersistRowLikeCpp>, String>>
        {
            let rows = self.earned.lock().unwrap().clone();
            Box::pin(async move { Ok(rows) })
        }

        fn load_guild_criteria_progress_like_cpp(
            &self,
            _guild_id: u64,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildCriteriaProgressPersistRowLikeCpp>, String>>
        {
            let rows = self.progress.lock().unwrap().clone();
            Box::pin(async move { Ok(rows) })
        }

        fn save_guild_achievements_and_criteria_like_cpp<'a>(
            &'a self,
            _guild_id: u64,
            earned: &'a [GuildAchievementPersistRowLikeCpp],
            progress: &'a [GuildCriteriaProgressPersistRowLikeCpp],
        ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp> {
            if self.fail_save {
                return Box::pin(async {
                    AchievementCriteriaPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: "injected rollback".to_string(),
                    }
                });
            }
            *self.earned.lock().unwrap() = earned.to_vec();
            *self.progress.lock().unwrap() = progress.to_vec();
            Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
        }

        fn delete_all_guild_achievements_like_cpp(
            &self,
            _guild_id: u64,
        ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp> {
            self.earned.lock().unwrap().clear();
            self.progress.lock().unwrap().clear();
            Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
        }
    }

    #[tokio::test]
    async fn guild_achievement_lifecycle_packets_and_commit_fenced_persistence() {
        assert_eq!(
            parse_guild_achievement_guids_csv_like_cpp(" 30, 10, 20, ,bad,"),
            BTreeSet::from([10, 20, 30])
        );
        assert_eq!(
            format_guild_achievement_guids_csv_like_cpp(&BTreeSet::from([10, 20])),
            "10,20,"
        );

        let mut state = GuildAchievementStateLikeCpp::new(77, 1);

        // Criteria updates (Accumulate, no-op Highest, Set).
        assert_eq!(
            state.update_guild_criteria_like_cpp(
                14_001,
                CriteriaProgressModeLikeCpp::Accumulate,
                5,
                1_700_000_000,
                10,
            ),
            Some(5)
        );
        assert_eq!(
            state.update_guild_criteria_like_cpp(
                14_001,
                CriteriaProgressModeLikeCpp::Highest,
                3,
                1_700_000_010,
                10,
            ),
            None
        );
        assert_eq!(
            state.update_guild_criteria_like_cpp(
                14_001,
                CriteriaProgressModeLikeCpp::Set,
                12,
                1_700_000_020,
                20,
            ),
            Some(12)
        );

        // Counter flag rejected.
        assert!(
            state
                .complete_guild_achievement_like_cpp(
                    4999,
                    ACHIEVEMENT_FLAG_GUILD_LIKE_CPP | ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP,
                    10,
                    1_700_000_030,
                    0,
                    &[10, 20],
                )
                .is_none()
        );

        // Valid completion with SHOW_GUILD_MEMBERS.
        let earned_pkt = state
            .complete_guild_achievement_like_cpp(
                5000,
                ACHIEVEMENT_FLAG_GUILD_LIKE_CPP | ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP,
                25,
                1_700_000_030,
                0,
                &[20, 0, 10],
            )
            .expect("guild achievement should complete");
        assert_eq!(earned_pkt.achievement_id, 5000);
        assert_eq!(earned_pkt.guild_guid, state.guild_guid());
        assert_eq!(state.achievement_points, 25);
        // Duplicate completion rejected.
        assert!(
            state
                .complete_guild_achievement_like_cpp(5000, 0, 25, 1_700_000_040, 0, &[])
                .is_none()
        );

        // Tracking flag does not add points and omits members without SHOW_GUILD_MEMBERS.
        assert!(
            state
                .complete_guild_achievement_like_cpp(
                    5001,
                    ACHIEVEMENT_FLAG_GUILD_LIKE_CPP | ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP,
                    15,
                    1_700_000_050,
                    0,
                    &[10],
                )
                .is_some()
        );
        assert_eq!(state.achievement_points, 25);
        assert_eq!(
            state
                .build_guild_achievement_members_packet_like_cpp(5000)
                .unwrap()
                .members,
            vec![
                ObjectGuid::create_player(1, 10),
                ObjectGuid::create_player(1, 20),
            ]
        );
        assert!(
            state
                .build_guild_achievement_members_packet_like_cpp(5001)
                .unwrap()
                .members
                .is_empty()
        );
        assert!(
            state
                .build_guild_achievement_members_packet_like_cpp(9999)
                .is_none()
        );

        let all_pkt = state.build_all_guild_achievements_packet_like_cpp(0);
        assert_eq!(all_pkt.earned.len(), 2);
        assert_eq!(all_pkt.earned[0].id, 5000);

        let upd_pkt = state.build_guild_criteria_update_packet_like_cpp(&[14_001, 99_999], 0);
        assert_eq!(upd_pkt.progress.len(), 1);
        assert_eq!(upd_pkt.progress[0].quantity, 12);
        assert_eq!(
            upd_pkt.progress[0].player_guid,
            ObjectGuid::create_player(1, 20)
        );

        // Rollback preserves dirty rows.
        let (dirty_e, dirty_p) = state.to_dirty_persist_rows_like_cpp();
        assert_eq!(dirty_e.len(), 2);
        assert_eq!(dirty_e[0].guids_csv, "10,20,");
        assert_eq!(dirty_p.len(), 1);
        let failing_port = FakeGuildAchievementPort {
            earned: Mutex::new(Vec::new()),
            progress: Mutex::new(Vec::new()),
            fail_save: true,
        };
        assert!(matches!(
            persist_guild_achievements_snapshot_like_cpp(77, &dirty_e, &dirty_p, &failing_port)
                .await,
            AchievementCriteriaPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. }
        ));
        assert_eq!(state.to_dirty_persist_rows_like_cpp().0.len(), 2);

        // Commit clears dirty flags and round-trips through hydrate.
        let ok_port = FakeGuildAchievementPort {
            earned: Mutex::new(Vec::new()),
            progress: Mutex::new(Vec::new()),
            fail_save: false,
        };
        assert_eq!(
            persist_guild_achievements_snapshot_like_cpp(77, &dirty_e, &dirty_p, &ok_port).await,
            AchievementCriteriaPersistenceOutcomeLikeCpp::Committed
        );
        state.mark_all_saved_like_cpp();
        assert!(state.to_dirty_persist_rows_like_cpp().0.is_empty());
        assert!(state.to_dirty_persist_rows_like_cpp().1.is_empty());

        let mut hydrated = hydrate_guild_achievements_from_port_like_cpp(77, 1, &ok_port)
            .await
            .expect("hydrate should succeed");
        assert!(hydrated.has_achieved(5000));
        assert_eq!(hydrated.progress[&14_001].counter, 12);
        assert!(hydrated.to_dirty_persist_rows_like_cpp().0.is_empty());

        // Remove criteria zeroes counter and emits deletion packet.
        let del_crit = hydrated
            .remove_guild_criteria_progress_like_cpp(14_001)
            .expect("existing criteria should delete");
        assert_eq!(del_crit.criteria_id, 14_001);
        assert_eq!(hydrated.progress[&14_001].counter, 0);
        assert_eq!(hydrated.to_dirty_persist_rows_like_cpp().1.len(), 1);

        // Reset emits delete packets for every completed achievement and clears state.
        let deleted_pkts = hydrated.reset_guild_achievements_like_cpp(1_700_000_100, 0);
        assert_eq!(deleted_pkts.len(), 2);
        assert!(hydrated.completed.is_empty());
        assert!(hydrated.progress.is_empty());
        assert_eq!(hydrated.achievement_points, 0);
    }
}
