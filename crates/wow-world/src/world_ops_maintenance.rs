// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Periodic world-operations maintenance (`WUPDATE_UPTIME`, `WUPDATE_CLEANDB`,
//! `WUPDATE_AUTOBROADCAST`, `WUPDATE_DELETECHARS`, shutdown countdown).
//! C++ anchors: `World.cpp:2708-2787, 3307-3375, 3454-3477`.

use tracing::warn;
use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt, ChatServerMessage, PrintNotification};
use wow_persistence::WorldOpsPersistencePortLikeCpp;
use wow_world_core::world_ops_runtime::{
    WorldOperationsControlLikeCpp, WorldOpsScheduleConfigLikeCpp,
};

const SECONDS_PER_DAY_LIKE_CPP: u64 = 86_400;
const AUTOBROADCAST_ROLL_MIX_LIKE_CPP: u64 = 0x9E37_79B9_7F4A_7C15;

/// Cadence tracker for periodic world-operations maintenance timers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorldOpsMaintenanceScheduleLikeCpp {
    pub last_tick_unix_secs: Option<u64>,
    pub last_uptime_unix_secs: u64,
    pub last_autobroadcast_unix_secs: u64,
    pub last_clean_db_unix_secs: u64,
    pub last_delete_chars_unix_secs: u64,
    pub autobroadcasts_loaded: bool,
    pub autobroadcast_roll_seq: u64,
}

impl WorldOpsMaintenanceScheduleLikeCpp {
    #[must_use]
    pub const fn new_at_like_cpp(now_unix_secs: u64) -> Self {
        Self {
            last_tick_unix_secs: Some(now_unix_secs),
            last_uptime_unix_secs: now_unix_secs,
            last_autobroadcast_unix_secs: now_unix_secs,
            last_clean_db_unix_secs: now_unix_secs,
            last_delete_chars_unix_secs: now_unix_secs,
            autobroadcasts_loaded: false,
            autobroadcast_roll_seq: 0,
        }
    }
}

/// Summary and queued outbound packets produced by one periodic world-operations tick.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldOpsMaintenanceOutcomeLikeCpp {
    pub uptime_updated: bool,
    pub autobroadcast_sent: bool,
    pub autobroadcast_text: Option<String>,
    pub old_logs_deleted: Option<u64>,
    pub old_chars_deleted: Option<u64>,
    pub shutdown_announcement_sent: bool,
    pub shutdown_stop_triggered: bool,
    pub shutdown_exit_code: u8,
    pub packets_to_deliver: Vec<(ObjectGuid, Vec<u8>)>,
}

/// Reads TrinityCore `worldserver.conf` keys via `wow_config` (`RealmID`, `UpdateUptimeInterval`,
/// `AutoBroadcast.{On,Timer,Center}`, `LogDB.Opt.{ClearTime,ClearInterval}`, `CharDelete.KeepDays`).
#[must_use]
pub fn build_world_ops_schedule_config_from_env_like_cpp() -> WorldOpsScheduleConfigLikeCpp {
    WorldOpsScheduleConfigLikeCpp::from_config_like_cpp()
}

fn due(last: &mut u64, iv: u64, now: u64) -> bool {
    if iv > 0 && now.saturating_sub(*last) >= iv {
        *last = now;
        true
    } else {
        false
    }
}

fn autobroadcast_packets(center: u8, text: &str, virtual_realm: u32) -> Vec<Vec<u8>> {
    let mut pkts = Vec::new();
    if matches!(center, 0 | 2) {
        let pkt = ChatPkt {
            msg_type: ChatMsg::System,
            language: 0,
            sender_guid: ObjectGuid::EMPTY,
            sender_name: String::new(),
            target_guid: ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: String::new(),
            channel: String::new(),
            text: format!("[Autobroadcast]: {text}"),
            virtual_realm,
        };
        pkts.push(pkt.to_bytes());
    }
    if matches!(center, 1 | 2) {
        let notify_text = text.to_string();
        pkts.push(PrintNotification { notify_text }.to_bytes());
    }
    pkts
}

async fn run_db_timers(
    ctrl: &WorldOperationsControlLikeCpp,
    s: &mut WorldOpsMaintenanceScheduleLikeCpp,
    c: WorldOpsScheduleConfigLikeCpp,
    port: Option<&dyn WorldOpsPersistencePortLikeCpp>,
    max_p: u32,
    now: u64,
    out: &mut WorldOpsMaintenanceOutcomeLikeCpp,
) {
    let (iu, ic) = (c.uptime_update_interval_secs, c.clean_db_interval_secs);
    let id = c.delete_chars_interval_secs;
    let up = due(&mut s.last_uptime_unix_secs, iu, now);
    let cl = c.log_db_clear_time_secs > 0 && due(&mut s.last_clean_db_unix_secs, ic, now);
    let dl = c.delete_chars_keep_days > 0 && due(&mut s.last_delete_chars_unix_secs, id, now);
    let Some(p) = port else { return };
    if up {
        let start = ctrl.status_snapshot_like_cpp().start_time_unix_secs;
        let up_s = u32::try_from(now.saturating_sub(start)).unwrap_or(u32::MAX);
        let st = u32::try_from(start).unwrap_or(u32::MAX);
        let mp = u16::try_from(max_p).unwrap_or(u16::MAX);
        let rid = c.realm_id;
        let res = p.update_uptime_players_like_cpp(rid, st, up_s, mp).await;
        out.uptime_updated = res.is_applied();
        if !out.uptime_updated {
            warn!(realm_id = rid, ?res, "WUPDATE_UPTIME did not apply");
        }
    }
    if cl {
        let now_u32 = u32::try_from(now).unwrap_or(u32::MAX);
        let ct = c.log_db_clear_time_secs;
        match p.delete_old_logs_like_cpp(ct, now_u32, c.realm_id).await {
            Ok(n) => out.old_logs_deleted = Some(n),
            Err(e) => warn!(realm_id = c.realm_id, error = %e, "WUPDATE_CLEANDB failed"),
        }
    }
    if dl {
        let keep = u64::from(c.delete_chars_keep_days).saturating_mul(SECONDS_PER_DAY_LIKE_CPP);
        let before = i64::try_from(now.saturating_sub(keep)).unwrap_or(i64::MAX);
        match p.delete_old_characters_like_cpp(before).await {
            Ok(n) => out.old_chars_deleted = Some(n),
            Err(e) => warn!(before, error = %e, "WUPDATE_DELETECHARS failed"),
        }
    }
}

/// Runs one periodic world-ops maintenance step without holding locks across `.await`.
pub async fn run_world_ops_maintenance_step_like_cpp(
    control: &WorldOperationsControlLikeCpp,
    schedule: &mut WorldOpsMaintenanceScheduleLikeCpp,
    config: WorldOpsScheduleConfigLikeCpp,
    online_guids: &[ObjectGuid],
    virtual_realm_address: u32,
    now_unix_secs: u64,
) -> WorldOpsMaintenanceOutcomeLikeCpp {
    let (s, c, now, vr) = (schedule, config, now_unix_secs, virtual_realm_address);
    let mut out = WorldOpsMaintenanceOutcomeLikeCpp::default();
    let cnt = u32::try_from(online_guids.len()).unwrap_or(u32::MAX);
    let max_p = control.record_online_player_count_like_cpp(cnt);
    let elapsed = s.last_tick_unix_secs.map_or(0, |t| now.saturating_sub(t));
    let elapsed = u32::try_from(elapsed).unwrap_or(u32::MAX);
    s.last_tick_unix_secs = Some(now);
    if elapsed > 0 {
        let sd = control.tick_shutdown_seconds_like_cpp(elapsed, online_guids.len());
        out.shutdown_stop_triggered = sd.stop_triggered;
        out.shutdown_exit_code = sd.exit_code;
        if let Some(ann) = sd.announcement {
            let bytes = ChatServerMessage {
                message_id: ann.message_id,
                string_param: ann.string_param,
            }
            .to_bytes();
            out.packets_to_deliver
                .extend(online_guids.iter().map(|&g| (g, bytes.clone())));
            out.shutdown_announcement_sent = true;
        }
    }
    let port = control.persistence_port_like_cpp();
    run_db_timers(control, s, c, port.as_deref(), max_p, now, &mut out).await;
    let iv = c.autobroadcast_interval_secs;
    if c.autobroadcast_enabled && due(&mut s.last_autobroadcast_unix_secs, iv, now) {
        if !s.autobroadcasts_loaded && control.autobroadcasts_snapshot_like_cpp().is_empty() {
            if let Some(p) = port.as_deref() {
                let realm = i32::try_from(c.realm_id).unwrap_or(i32::MAX);
                match p.load_autobroadcasts_like_cpp(realm).await {
                    Ok(rows) => control.set_autobroadcasts_like_cpp(rows),
                    Err(e) => warn!(realm_id = c.realm_id, error = %e, "Autobroadcast load failed"),
                }
            }
            s.autobroadcasts_loaded = true;
        }
        let seq = s.autobroadcast_roll_seq;
        s.autobroadcast_roll_seq = seq.wrapping_add(1);
        let roll = now ^ seq.wrapping_mul(AUTOBROADCAST_ROLL_MIX_LIKE_CPP);
        if let Some(row) = control.select_weighted_autobroadcast_like_cpp(roll) {
            let pkts = autobroadcast_packets(c.autobroadcast_center, &row.text, vr);
            if !pkts.is_empty() {
                for &guid in online_guids {
                    out.packets_to_deliver
                        .extend(pkts.iter().cloned().map(|b| (guid, b)));
                }
                out.autobroadcast_sent = true;
                out.autobroadcast_text = Some(row.text);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use wow_constants::ServerOpcodes as Op;
    use wow_persistence::{
        AutobroadcastRowLikeCpp as Ab, PersistenceFutureLikeCpp as PF,
        PersistenceOutcomeLikeCpp as PO,
    };
    use wow_world_core::{RESTART_EXIT_CODE_LIKE_CPP as RC, SHUTDOWN_MASK_RESTART_LIKE_CPP as RM};

    type Res<'a, T> = PF<'a, Result<T, String>>;
    type MuteRes<'a> = Res<'a, Vec<wow_persistence::AccountMuteHistoryRowLikeCpp>>;
    type PinfoRes<'a> = Res<'a, Option<wow_persistence::AccountPinfoRowLikeCpp>>;

    #[derive(Default)]
    struct MockPort {
        uptime: Mutex<Vec<(u32, u32, u32, u16)>>,
        logs: Mutex<Vec<(u32, u32, u32)>>,
        chars: Mutex<Vec<i64>>,
        loads: Mutex<Vec<i32>>,
    }

    impl WorldOpsPersistencePortLikeCpp for MockPort {
        fn update_uptime_players_like_cpp(&self, r: u32, s: u32, u: u32, m: u16) -> PF<'_, PO> {
            self.uptime.lock().unwrap().push((r, s, u, m));
            Box::pin(async { PO::Applied { rows: 1 } })
        }
        fn load_autobroadcasts_like_cpp(&self, r: i32) -> Res<'_, Vec<Ab>> {
            self.loads.lock().unwrap().push(r);
            let row = Ab {
                id: 1,
                weight: 5,
                text: "Event".into(),
            };
            Box::pin(async move { Ok(vec![row]) })
        }
        fn delete_old_logs_like_cpp(&self, c: u32, n: u32, r: u32) -> Res<'_, u64> {
            self.logs.lock().unwrap().push((c, n, r));
            Box::pin(async { Ok(7) })
        }
        fn delete_old_characters_like_cpp(&self, b: i64) -> Res<'_, u64> {
            self.chars.lock().unwrap().push(b);
            Box::pin(async { Ok(3) })
        }
        fn query_account_mute_history_like_cpp(&self, _: u32) -> MuteRes<'_> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn query_account_pinfo_like_cpp(&self, _: u32, _: i32) -> PinfoRes<'_> {
            Box::pin(async { Ok(None) })
        }
    }

    fn ops(o: &WorldOpsMaintenanceOutcomeLikeCpp) -> Vec<u16> {
        o.packets_to_deliver
            .iter()
            .map(|(_, b)| u16::from_le_bytes([b[0], b[1]]))
            .collect()
    }

    #[tokio::test]
    async fn timers_autobroadcast_centers_and_shutdown_countdown_like_cpp() {
        let port = Arc::new(MockPort::default());
        let ctrl = WorldOperationsControlLikeCpp::new();
        ctrl.set_start_time_unix_secs_like_cpp(10_000_000);
        ctrl.install_persistence_port_like_cpp(Some(Arc::clone(&port) as _));
        let mut s = WorldOpsMaintenanceScheduleLikeCpp::new_at_like_cpp(10_000_000);
        let g = [1, 2].map(|id| ObjectGuid::create_player(2, id));
        let mut cfg = WorldOpsScheduleConfigLikeCpp {
            realm_id: 2,
            log_db_clear_time_secs: 3_600,
            autobroadcast_enabled: true,
            autobroadcast_interval_secs: 600,
            ..Default::default()
        };
        let run = run_world_ops_maintenance_step_like_cpp;
        let ch = Op::Chat as u16;
        let nt = Op::PrintNotification as u16;
        let sv = Op::ChatServerMessage as u16;
        let e = run(&ctrl, &mut s, cfg, &g, 7, 10_000_500).await;
        assert!(!e.uptime_updated && !e.autobroadcast_sent && e.old_logs_deleted.is_none());
        let o0 = run(&ctrl, &mut s, cfg, &g, 7, 10_086_400).await;
        assert!(o0.uptime_updated && o0.old_logs_deleted == Some(7));
        assert!(o0.old_chars_deleted == Some(3) && o0.autobroadcast_sent);
        assert_eq!(o0.autobroadcast_text.as_deref(), Some("Event"));
        let b0 = &o0.packets_to_deliver[0].1;
        assert!(b0.ends_with(b"[Autobroadcast]: Event") && ops(&o0) == [ch, ch]);
        assert_eq!(*port.uptime.lock().unwrap(), [(2, 10_000_000, 86_400, 2)]);
        assert_eq!(*port.logs.lock().unwrap(), [(3_600, 10_086_400, 2)]);
        assert_eq!(*port.chars.lock().unwrap(), [10_086_400 - 30 * 86_400]);
        cfg.autobroadcast_center = 1;
        let o1 = run(&ctrl, &mut s, cfg, &g, 7, 10_087_000).await;
        assert!(o1.packets_to_deliver[0].1.ends_with(b"Event") && ops(&o1) == [nt, nt]);
        cfg.autobroadcast_center = 2;
        let o2 = run(&ctrl, &mut s, cfg, &g, 7, 10_087_600).await;
        assert_eq!(ops(&o2), [ch, nt, ch, nt]);
        assert_eq!(port.loads.lock().unwrap().len(), 1);
        let _ = ctrl.shutdown_serv_like_cpp(30, RM, RC, "patch".into());
        cfg.autobroadcast_enabled = false;
        let sd1 = run(&ctrl, &mut s, cfg, &g, 0, 10_087_615).await;
        assert!(sd1.shutdown_announcement_sent && !sd1.shutdown_stop_triggered);
        assert_eq!(ops(&sd1), [sv, sv]);
        let sd2 = run(&ctrl, &mut s, cfg, &g, 0, 10_087_630).await;
        assert!(sd2.shutdown_stop_triggered && sd2.shutdown_exit_code == RC);
    }
}
