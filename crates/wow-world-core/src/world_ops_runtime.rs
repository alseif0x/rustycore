// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Process-wide world operations control (`World.cpp:3285-3374, 3454-3477`,
//! Wave P2.235 / `#48`): shutdown/restart countdown, MOTD, autobroadcasts,
//! peak online count, and optional [`WorldOpsPersistencePortLikeCpp`].

use std::sync::{Arc, Mutex, OnceLock};

use tokio::sync::Notify;
use wow_persistence::{AutobroadcastRowLikeCpp, WorldOpsPersistencePortLikeCpp};

pub const SHUTDOWN_MASK_RESTART_LIKE_CPP: u32 = 0x01;
pub const SHUTDOWN_MASK_IDLE_LIKE_CPP: u32 = 0x02;
pub const SHUTDOWN_MASK_FORCE_LIKE_CPP: u32 = 0x04;
pub const SHUTDOWN_EXIT_CODE_LIKE_CPP: u8 = 0;
pub const RESTART_EXIT_CODE_LIKE_CPP: u8 = 2;
pub const SERVER_MSG_SHUTDOWN_TIME_LIKE_CPP: i32 = 1;
pub const SERVER_MSG_RESTART_TIME_LIKE_CPP: i32 = 2;
pub const SERVER_MSG_STRING_LIKE_CPP: i32 = 3;
pub const SERVER_MSG_SHUTDOWN_CANCELLED_LIKE_CPP: i32 = 4;
pub const SERVER_MSG_RESTART_CANCELLED_LIKE_CPP: i32 = 5;

const DEFAULT_MOTD_LIKE_CPP: &str = "Welcome to a RustyCore server.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownAnnouncementLikeCpp {
    pub message_id: i32,
    pub string_param: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShutdownTickOutcomeLikeCpp {
    pub announcement: Option<ShutdownAnnouncementLikeCpp>,
    pub stop_triggered: bool,
    pub exit_code: u8,
    pub remaining_secs: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldOpsStatusSnapshotLikeCpp {
    pub start_time_unix_secs: u64,
    pub max_players: u32,
    pub shutdown_timer_secs: u32,
    pub shutdown_mask: u32,
    pub shutdown_exit_code: u8,
    pub shutdown_reason: String,
    pub stop_requested: bool,
    pub motd: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldOpsScheduleConfigLikeCpp {
    pub realm_id: u32,
    pub uptime_update_interval_secs: u64,
    pub autobroadcast_enabled: bool,
    pub autobroadcast_interval_secs: u64,
    pub autobroadcast_center: u8,
    pub log_db_clear_time_secs: u32,
    pub clean_db_interval_secs: u64,
    pub delete_chars_keep_days: u32,
    pub delete_chars_interval_secs: u64,
}

impl Default for WorldOpsScheduleConfigLikeCpp {
    fn default() -> Self {
        Self {
            realm_id: 1,
            uptime_update_interval_secs: 600,
            autobroadcast_enabled: false,
            autobroadcast_interval_secs: 1_800,
            autobroadcast_center: 0,
            log_db_clear_time_secs: 0,
            clean_db_interval_secs: 600,
            delete_chars_keep_days: 30,
            delete_chars_interval_secs: 86_400,
        }
    }
}

impl WorldOpsScheduleConfigLikeCpp {
    /// Load periodic world-ops settings from `wow_config` using TrinityCore keys.
    pub fn from_config_like_cpp() -> Self {
        let d = Self::default();
        let mins_to_secs = |key: &str| {
            let mins = wow_config::get_value_default(key, 10_i32);
            u64::try_from(if mins <= 0 { 10 } else { mins })
                .unwrap_or(10)
                .saturating_mul(60)
        };
        let ab_ms = wow_config::get_value_default(
            "AutoBroadcast.Timer",
            d.autobroadcast_interval_secs * 1_000,
        );
        let clear_time = wow_config::get_value_default(
            "LogDB.Opt.ClearTime",
            i64::from(d.log_db_clear_time_secs),
        );
        let keep_days = wow_config::get_value_default(
            "CharDelete.KeepDays",
            i64::from(d.delete_chars_keep_days),
        );
        Self {
            realm_id: wow_config::get_value_default("RealmID", d.realm_id),
            uptime_update_interval_secs: mins_to_secs("UpdateUptimeInterval"),
            autobroadcast_enabled: wow_config::get_value_default(
                "AutoBroadcast.On",
                d.autobroadcast_enabled,
            ),
            autobroadcast_interval_secs: if ab_ms == 0 {
                0
            } else {
                (ab_ms / 1_000).max(1)
            },
            autobroadcast_center: wow_config::get_value_default(
                "AutoBroadcast.Center",
                d.autobroadcast_center,
            ),
            log_db_clear_time_secs: u32::try_from(clear_time.clamp(0, i64::from(u32::MAX)))
                .unwrap_or(0),
            clean_db_interval_secs: mins_to_secs("LogDB.Opt.ClearInterval"),
            delete_chars_keep_days: u32::try_from(keep_days.clamp(0, i64::from(u32::MAX)))
                .unwrap_or(0),
            delete_chars_interval_secs: d.delete_chars_interval_secs,
        }
    }
}

/// Format countdown seconds like C++ `secsToTimeString(secs, TimeFormat::Numeric)`.
pub fn format_shutdown_time_like_cpp(secs: u32) -> String {
    let (days, hours, minutes, rem) = (
        secs / 86_400,
        (secs % 86_400) / 3_600,
        (secs % 3_600) / 60,
        secs % 60,
    );
    if days > 0 {
        format!("{days}:{hours:02}:{minutes:02}:{rem:02}")
    } else if hours > 0 {
        format!("{hours}:{minutes:02}:{rem:02}")
    } else if minutes > 0 {
        format!("{minutes}:{rem:02}")
    } else {
        format!("0:{rem:02}")
    }
}

/// Return whether a non-idle shutdown countdown emits a broadcast (`World.cpp:3338-3342`).
pub const fn should_announce_shutdown_timer_like_cpp(secs: u32) -> bool {
    secs > 0
        && ((secs < 300 && secs % 15 == 0)
            || (secs < 900 && secs % 60 == 0)
            || (secs < 1_800 && secs % 300 == 0)
            || (secs < 43_200 && secs % 3_600 == 0)
            || (secs > 43_200 && secs % 43_200 == 0))
}

struct WorldOpsState {
    persistence_port: Option<Arc<dyn WorldOpsPersistencePortLikeCpp>>,
    status: WorldOpsStatusSnapshotLikeCpp,
    autobroadcasts: Vec<AutobroadcastRowLikeCpp>,
}

impl Default for WorldOpsState {
    fn default() -> Self {
        let start_time_unix_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self {
            persistence_port: None,
            status: WorldOpsStatusSnapshotLikeCpp {
                start_time_unix_secs,
                shutdown_exit_code: SHUTDOWN_EXIT_CODE_LIKE_CPP,
                motd: DEFAULT_MOTD_LIKE_CPP.to_owned(),
                ..WorldOpsStatusSnapshotLikeCpp::default()
            },
            autobroadcasts: Vec::new(),
        }
    }
}

/// Process-wide authority for world shutdown, MOTD, autobroadcasts, and uptime stats.
pub struct WorldOperationsControlLikeCpp {
    state: Mutex<WorldOpsState>,
    shutdown_notify: Arc<Notify>,
}

impl Default for WorldOperationsControlLikeCpp {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldOperationsControlLikeCpp {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(WorldOpsState::default()),
            shutdown_notify: Arc::new(Notify::new()),
        }
    }

    pub fn shutdown_notify_like_cpp(&self) -> Arc<Notify> {
        Arc::clone(&self.shutdown_notify)
    }

    pub fn install_persistence_port_like_cpp(
        &self,
        port: Option<Arc<dyn WorldOpsPersistencePortLikeCpp>>,
    ) {
        if let Ok(mut g) = self.state.lock() {
            g.persistence_port = port;
        }
    }

    pub fn persistence_port_like_cpp(&self) -> Option<Arc<dyn WorldOpsPersistencePortLikeCpp>> {
        self.state
            .lock()
            .ok()
            .and_then(|g| g.persistence_port.clone())
    }

    pub fn set_start_time_unix_secs_like_cpp(&self, start_unix_secs: u64) {
        if let Ok(mut g) = self.state.lock() {
            g.status.start_time_unix_secs = start_unix_secs;
        }
    }

    pub fn record_online_player_count_like_cpp(&self, online_count: u32) -> u32 {
        self.state.lock().map_or(online_count, |mut g| {
            g.status.max_players = g.status.max_players.max(online_count);
            g.status.max_players
        })
    }

    pub fn motd_like_cpp(&self) -> String {
        self.state
            .lock()
            .map_or_else(|_| String::new(), |g| g.status.motd.clone())
    }

    pub fn set_motd_like_cpp(&self, motd: String) {
        if let Ok(mut g) = self.state.lock() {
            g.status.motd = motd;
        }
    }

    pub fn set_autobroadcasts_like_cpp(&self, rows: Vec<AutobroadcastRowLikeCpp>) {
        if let Ok(mut g) = self.state.lock() {
            g.autobroadcasts = rows;
        }
    }

    pub fn autobroadcasts_snapshot_like_cpp(&self) -> Vec<AutobroadcastRowLikeCpp> {
        self.state
            .lock()
            .map_or_else(|_| Vec::new(), |g| g.autobroadcasts.clone())
    }

    /// Deterministic weighted selection matching `World.cpp:3459-3462`.
    pub fn select_weighted_autobroadcast_like_cpp(
        &self,
        roll_u64: u64,
    ) -> Option<AutobroadcastRowLikeCpp> {
        let g = self.state.lock().ok()?;
        if g.autobroadcasts.is_empty() {
            return None;
        }
        let total: u64 = g.autobroadcasts.iter().map(|r| u64::from(r.weight)).sum();
        if total == 0 {
            let idx = usize::try_from(roll_u64 % (g.autobroadcasts.len() as u64)).unwrap_or(0);
            return g.autobroadcasts.get(idx).cloned();
        }
        let mut target = roll_u64 % total;
        for row in &g.autobroadcasts {
            let w = u64::from(row.weight);
            if w == 0 {
                continue;
            }
            if target < w {
                return Some(row.clone());
            }
            target -= w;
        }
        g.autobroadcasts.iter().find(|r| r.weight > 0).cloned()
    }

    /// Initiate or update a server shutdown/restart (`World.cpp:3307-3353`).
    pub fn shutdown_serv_like_cpp(
        &self,
        delay_secs: u32,
        mask: u32,
        exit_code: u8,
        reason: String,
    ) -> Option<ShutdownAnnouncementLikeCpp> {
        let mut g = self.state.lock().ok()?;
        if g.status.stop_requested {
            return None;
        }
        g.status.shutdown_mask = mask;
        g.status.shutdown_exit_code = exit_code;
        g.status.shutdown_reason = reason;
        if delay_secs == 0 {
            g.status.shutdown_timer_secs = 1;
            return None;
        }
        g.status.shutdown_timer_secs = delay_secs;
        if (mask & SHUTDOWN_MASK_IDLE_LIKE_CPP) != 0 {
            return None;
        }
        let mut string_param = format_shutdown_time_like_cpp(delay_secs);
        if !g.status.shutdown_reason.is_empty() {
            string_param.push_str(" - ");
            string_param.push_str(&g.status.shutdown_reason);
        }
        let message_id = if (mask & SHUTDOWN_MASK_RESTART_LIKE_CPP) != 0 {
            SERVER_MSG_RESTART_TIME_LIKE_CPP
        } else {
            SERVER_MSG_SHUTDOWN_TIME_LIKE_CPP
        };
        Some(ShutdownAnnouncementLikeCpp {
            message_id,
            string_param,
        })
    }

    /// Cancel an active shutdown/restart (`World.cpp:3356-3374`).
    pub fn shutdown_cancel_like_cpp(&self) -> (u32, Option<ShutdownAnnouncementLikeCpp>) {
        let Ok(mut g) = self.state.lock() else {
            return (0, None);
        };
        if g.status.shutdown_timer_secs == 0 || g.status.stop_requested {
            return (0, None);
        }
        let message_id = if (g.status.shutdown_mask & SHUTDOWN_MASK_RESTART_LIKE_CPP) != 0 {
            SERVER_MSG_RESTART_CANCELLED_LIKE_CPP
        } else {
            SERVER_MSG_SHUTDOWN_CANCELLED_LIKE_CPP
        };
        let old_timer = g.status.shutdown_timer_secs;
        g.status.shutdown_mask = 0;
        g.status.shutdown_timer_secs = 0;
        g.status.shutdown_reason.clear();
        g.status.shutdown_exit_code = SHUTDOWN_EXIT_CODE_LIKE_CPP;
        (
            old_timer,
            Some(ShutdownAnnouncementLikeCpp {
                message_id,
                string_param: String::new(),
            }),
        )
    }

    /// Advance shutdown countdown (`World.cpp:3285-3353`).
    pub fn tick_shutdown_seconds_like_cpp(
        &self,
        elapsed_secs: u32,
        online_players: usize,
    ) -> ShutdownTickOutcomeLikeCpp {
        let (outcome, notify) = {
            let Ok(mut g) = self.state.lock() else {
                return ShutdownTickOutcomeLikeCpp::default();
            };
            let mut out = ShutdownTickOutcomeLikeCpp {
                announcement: None,
                stop_triggered: false,
                exit_code: g.status.shutdown_exit_code,
                remaining_secs: g.status.shutdown_timer_secs,
            };
            if g.status.stop_requested || g.status.shutdown_timer_secs == 0 || elapsed_secs == 0 {
                return out;
            }
            let is_idle = (g.status.shutdown_mask & SHUTDOWN_MASK_IDLE_LIKE_CPP) != 0;
            if (is_idle && online_players == 0)
                || (!is_idle && g.status.shutdown_timer_secs <= elapsed_secs)
            {
                g.status.shutdown_timer_secs = 0;
                g.status.stop_requested = true;
                out.stop_triggered = true;
                out.remaining_secs = 0;
                (out, true)
            } else if is_idle && g.status.shutdown_timer_secs <= elapsed_secs {
                g.status.shutdown_timer_secs = 1;
                out.remaining_secs = 1;
                (out, false)
            } else {
                g.status.shutdown_timer_secs -= elapsed_secs;
                let rem = g.status.shutdown_timer_secs;
                out.remaining_secs = rem;
                if !is_idle && should_announce_shutdown_timer_like_cpp(rem) {
                    let message_id =
                        if (g.status.shutdown_mask & SHUTDOWN_MASK_RESTART_LIKE_CPP) != 0 {
                            SERVER_MSG_RESTART_TIME_LIKE_CPP
                        } else {
                            SERVER_MSG_SHUTDOWN_TIME_LIKE_CPP
                        };
                    out.announcement = Some(ShutdownAnnouncementLikeCpp {
                        message_id,
                        string_param: format_shutdown_time_like_cpp(rem),
                    });
                }
                (out, false)
            }
        };
        if notify {
            self.shutdown_notify.notify_waiters();
        }
        outcome
    }

    pub fn status_snapshot_like_cpp(&self) -> WorldOpsStatusSnapshotLikeCpp {
        self.state.lock().map_or_else(
            |_| WorldOpsStatusSnapshotLikeCpp::default(),
            |g| g.status.clone(),
        )
    }

    pub fn reset_for_tests_like_cpp(&self) {
        if let Ok(mut g) = self.state.lock() {
            *g = WorldOpsState::default();
        }
    }
}

/// Process-wide singleton [`WorldOperationsControlLikeCpp`].
pub fn global_world_ops_control_like_cpp() -> &'static WorldOperationsControlLikeCpp {
    static CONTROL: OnceLock<WorldOperationsControlLikeCpp> = OnceLock::new();
    CONTROL.get_or_init(WorldOperationsControlLikeCpp::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_cadence_cancel_idle_stop_autobroadcast_and_status() {
        assert_eq!(format_shutdown_time_like_cpp(5), "0:05");
        assert_eq!(format_shutdown_time_like_cpp(75), "1:15");
        assert_eq!(format_shutdown_time_like_cpp(3_661), "1:01:01");
        assert_eq!(format_shutdown_time_like_cpp(90_061), "1:01:01:01");
        assert!(!should_announce_shutdown_timer_like_cpp(0));
        assert!(
            should_announce_shutdown_timer_like_cpp(15)
                && !should_announce_shutdown_timer_like_cpp(16)
        );
        assert!(
            should_announce_shutdown_timer_like_cpp(300)
                && !should_announce_shutdown_timer_like_cpp(315)
        );
        assert!(
            should_announce_shutdown_timer_like_cpp(900)
                && !should_announce_shutdown_timer_like_cpp(960)
        );
        assert!(
            should_announce_shutdown_timer_like_cpp(3_600)
                && !should_announce_shutdown_timer_like_cpp(43_200)
        );
        assert!(should_announce_shutdown_timer_like_cpp(86_400));

        let ctrl = WorldOperationsControlLikeCpp::new();
        let ann = ctrl
            .shutdown_serv_like_cpp(
                61,
                SHUTDOWN_MASK_RESTART_LIKE_CPP,
                RESTART_EXIT_CODE_LIKE_CPP,
                "patch".into(),
            )
            .expect("shutdown announcement");
        assert_eq!(
            (ann.message_id, ann.string_param.as_str()),
            (SERVER_MSG_RESTART_TIME_LIKE_CPP, "1:01 - patch")
        );
        let tick = ctrl.tick_shutdown_seconds_like_cpp(1, 5);
        assert_eq!((tick.remaining_secs, tick.stop_triggered), (60, false));
        assert_eq!(
            tick.announcement,
            Some(ShutdownAnnouncementLikeCpp {
                message_id: SERVER_MSG_RESTART_TIME_LIKE_CPP,
                string_param: "1:00".into()
            })
        );
        let (old, cancel_ann) = ctrl.shutdown_cancel_like_cpp();
        assert_eq!(
            (old, cancel_ann.map(|a| a.message_id)),
            (60, Some(SERVER_MSG_RESTART_CANCELLED_LIKE_CPP))
        );
        assert_eq!(ctrl.shutdown_cancel_like_cpp(), (0, None));

        assert!(
            ctrl.shutdown_serv_like_cpp(
                10,
                SHUTDOWN_MASK_IDLE_LIKE_CPP,
                SHUTDOWN_EXIT_CODE_LIKE_CPP,
                String::new()
            )
            .is_none()
        );
        let held = ctrl.tick_shutdown_seconds_like_cpp(20, 2);
        assert_eq!((held.remaining_secs, held.stop_triggered), (1, false));
        let stopped = ctrl.tick_shutdown_seconds_like_cpp(1, 0);
        assert_eq!((stopped.remaining_secs, stopped.stop_triggered), (0, true));
        assert!(ctrl.status_snapshot_like_cpp().stop_requested);
        assert!(
            ctrl.shutdown_serv_like_cpp(30, 0, SHUTDOWN_EXIT_CODE_LIKE_CPP, String::new())
                .is_none()
        );

        ctrl.reset_for_tests_like_cpp();
        assert!(
            ctrl.shutdown_serv_like_cpp(0, 0, SHUTDOWN_EXIT_CODE_LIKE_CPP, String::new())
                .is_none()
        );
        assert!(ctrl.tick_shutdown_seconds_like_cpp(1, 3).stop_triggered);

        ctrl.reset_for_tests_like_cpp();
        assert_eq!(ctrl.select_weighted_autobroadcast_like_cpp(0), None);
        ctrl.set_autobroadcasts_like_cpp(vec![
            AutobroadcastRowLikeCpp {
                id: 1,
                weight: 0,
                text: "z".into(),
            },
            AutobroadcastRowLikeCpp {
                id: 2,
                weight: 1,
                text: "a".into(),
            },
            AutobroadcastRowLikeCpp {
                id: 3,
                weight: 3,
                text: "b".into(),
            },
        ]);
        assert_eq!(
            ctrl.select_weighted_autobroadcast_like_cpp(0).map(|r| r.id),
            Some(2)
        );
        assert_eq!(
            ctrl.select_weighted_autobroadcast_like_cpp(1).map(|r| r.id),
            Some(3)
        );
        ctrl.set_autobroadcasts_like_cpp(vec![
            AutobroadcastRowLikeCpp {
                id: 4,
                weight: 0,
                text: "x".into(),
            },
            AutobroadcastRowLikeCpp {
                id: 5,
                weight: 0,
                text: "y".into(),
            },
        ]);
        assert_eq!(
            ctrl.select_weighted_autobroadcast_like_cpp(1).map(|r| r.id),
            Some(5)
        );
        assert!(ctrl.status_snapshot_like_cpp().start_time_unix_secs >= 1_700_000_000);
        ctrl.set_start_time_unix_secs_like_cpp(1_750_000_000);
        assert_eq!(
            (
                ctrl.record_online_player_count_like_cpp(12),
                ctrl.record_online_player_count_like_cpp(7)
            ),
            (12, 12)
        );
        ctrl.set_motd_like_cpp("Line1@Line2".into());
        assert_eq!(ctrl.motd_like_cpp(), "Line1@Line2");
        let cfg = WorldOpsScheduleConfigLikeCpp::default();
        assert_eq!(
            (
                cfg.realm_id,
                cfg.uptime_update_interval_secs,
                cfg.delete_chars_keep_days
            ),
            (1, 600, 30)
        );
        let from_cfg = WorldOpsScheduleConfigLikeCpp::from_config_like_cpp();
        assert!(from_cfg.uptime_update_interval_secs >= 60);
    }
}
