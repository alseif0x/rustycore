// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ `GameEventMgr::SetHolidayEventTime` (`GameEventMgr.cpp:1657-1746`) and
//! process-wide spawn-time `GameEventMgr::GetNPCFlag` lookup hook.

use std::sync::{Arc, OnceLock, RwLock};

use crate::{GAME_EVENT_MINUTE_SECS_LIKE_CPP, GameEventDataLikeCpp};

/// C++ `HOUR / MINUTE` (`Common.h:29-30`).
pub const GAME_EVENT_HOUR_MINUTES_LIKE_CPP: u32 = 60;
/// C++ `HOUR` in seconds (`Common.h:30`).
pub const GAME_EVENT_HOUR_SECS_LIKE_CPP: u64 = 3_600;
/// C++ `WEEK / MINUTE` (`Common.h:32`, `7 * 24 * 60 = 10_080`).
pub const GAME_EVENT_WEEK_MINUTES_LIKE_CPP: u32 = 7 * 24 * 60;
/// C++ `YEAR / MINUTE` (`Common.h:33-34`, `12 * 30 * 24 * 60 = 518_400`).
pub const GAME_EVENT_YEAR_MINUTES_LIKE_CPP: u32 = 12 * 30 * 24 * 60;
/// Full 365-day year in minutes (`365 * 24 * 60 = 525_600`), used when a non-looping
/// yearly holiday exhausts all explicit `Holidays.db2` dates (e.g. post-2024 on static
/// 3.4.3.54261 DB2 data) so long-running servers do not drift backwards by 5 days/year.
pub const GAME_EVENT_GREGORIAN_YEAR_MINUTES: u32 = 365 * 24 * 60;
/// C++ `MAX_HOLIDAY_DURATIONS` (`DB2Structure.h`).
pub const MAX_HOLIDAY_DURATIONS_LIKE_CPP: usize = 10;
/// C++ `MAX_HOLIDAY_DATES` (`DB2Structure.h`).
pub const MAX_HOLIDAY_DATES_LIKE_CPP: usize = 16;

/// Scheduling fields extracted from `Holidays.db2` (`HolidaysEntry`) needed by
/// C++ `GameEventMgr::SetHolidayEventTime` (`GameEventMgr.cpp:1657-1746`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolidayScheduleSpecLikeCpp {
    pub looping: u8,
    pub calendar_filter_type: i8,
    pub duration: [u16; MAX_HOLIDAY_DURATIONS_LIKE_CPP],
    pub date: [u32; MAX_HOLIDAY_DATES_LIKE_CPP],
}

/// Apply C++ `GameEventMgr::SetHolidayEventTime` (`GameEventMgr.cpp:1657-1746`)
/// against UTC civil calendar time.
///
/// Returns `true` when the holiday definition had a valid non-zero stage, date,
/// and duration and timing fields were rewritten; `false` when skipped (e.g.,
/// `holiday_stage == 0`, out-of-range stage, or missing `Date[0]` / `Duration[0]`).
pub fn set_holiday_event_time_like_cpp(
    event: &mut GameEventDataLikeCpp,
    holiday: &HolidayScheduleSpecLikeCpp,
    current_time_secs: u64,
) -> bool {
    if event.holiday_stage == 0 {
        return false;
    }
    if holiday.date[0] == 0 || holiday.duration[0] == 0 {
        return false;
    }
    let stage_index = usize::from(event.holiday_stage - 1);
    if stage_index >= holiday.duration.len() {
        return false;
    }

    event.length =
        u32::from(holiday.duration[stage_index]).saturating_mul(GAME_EVENT_HOUR_MINUTES_LIKE_CPP);

    let mut stage_offset_secs = 0_u64;
    for &dur in &holiday.duration[..stage_index] {
        stage_offset_secs = stage_offset_secs
            .saturating_add(u64::from(dur).saturating_mul(GAME_EVENT_HOUR_SECS_LIKE_CPP));
    }

    match holiday.calendar_filter_type {
        -1 => {
            // Yearly (`YEAR / MINUTE`).
            event.occurence = GAME_EVENT_YEAR_MINUTES_LIKE_CPP;
        }
        0 => {
            // Weekly (`WEEK / MINUTE`).
            event.occurence = GAME_EVENT_WEEK_MINUTES_LIKE_CPP;
        }
        1 | 2 => {
            // 1 = Defined dates only (Darkmoon Faire), 2 = Looping events (Call to Arms).
        }
        _ => {}
    }

    if holiday.looping != 0 {
        let mut total_occurence_minutes = 0_u32;
        for &dur in &holiday.duration {
            if dur == 0 {
                break;
            }
            total_occurence_minutes = total_occurence_minutes
                .saturating_add(u32::from(dur).saturating_mul(GAME_EVENT_HOUR_MINUTES_LIKE_CPP));
        }
        event.occurence = total_occurence_minutes;
    }

    // Events with a fixed calendar date every year encode year field = 31 (`-1`).
    let single_date = ((holiday.date[0] >> 24) & 0x1F) == 31;
    let (cur_year, _, _) = civil_from_unix_secs(current_time_secs);
    let length_secs = u64::from(event.length).saturating_mul(GAME_EVENT_MINUTE_SECS_LIKE_CPP);

    let mut matched_date = false;
    let mut latest_past: Option<(u64, u32, u32, u32, u32)> = None;

    for &date in &holiday.date {
        if date == 0 {
            break;
        }
        let year = if single_date {
            // First try last year (holiday active across New Year boundary).
            cur_year - 1
        } else {
            (((date >> 24) & 0x1F) as i32) + 2000
        };
        let month = ((date >> 20) & 0x0F) + 1;
        let day = ((date >> 14) & 0x3F) + 1;
        let hour = (date >> 6) & 0x1F;
        let minute = date & 0x3F;

        let Some(start_time) = unix_secs_from_civil(year, month, day, hour, minute) else {
            continue;
        };
        if current_time_secs < start_time.saturating_add(length_secs) {
            event.start = start_time.saturating_add(stage_offset_secs);
            matched_date = true;
            break;
        } else if single_date {
            if let Some(this_year_start) = unix_secs_from_civil(cur_year, month, day, hour, minute)
            {
                event.start = this_year_start.saturating_add(stage_offset_secs);
                matched_date = true;
            }
            break;
        } else if latest_past.is_none_or(|(prev_ts, ..)| start_time > prev_ts) {
            latest_past = Some((start_time, month, day, hour, minute));
        }
    }

    // Explicit behavior contract (post-2024 static Holidays.db2 exhaustion guard):
    // WotLK Classic 3.4.3.54261's `Holidays.db2` only encodes explicit variable-date
    // yearly entries (`CalendarFilterType == -1`, `Looping == 0`, `single_date == false`)
    // through 2024. Falling off the end of `Date[]` leaves `event.start` on an old SQL
    // `start_time` (e.g. 2020-01-24 for Lunar Festival) after overwriting `event.occurence`
    // to `YEAR / MINUTE` (360 days = 518_400 min), which drifts backwards 5.25 days/year
    // (making Lunar Festival fire in late December alongside Winter Veil by 2026).
    // When all explicit `Date[]` entries of a non-looping yearly holiday are in the past,
    // re-anchor the latest valid `(month, day, hour, minute)` from `Date[]` to the active
    // or next upcoming civil year (`cur_year - 1`, `cur_year`, or `cur_year + 1`) and use
    // a 365-day cadence (`GAME_EVENT_GREGORIAN_YEAR_MINUTES`).
    if !matched_date
        && holiday.calendar_filter_type == -1
        && holiday.looping == 0
        && let Some((_, month, day, hour, minute)) = latest_past
    {
        event.occurence = GAME_EVENT_GREGORIAN_YEAR_MINUTES;
        let window_end_offset = stage_offset_secs.saturating_add(length_secs);
        for candidate_year in [cur_year - 1, cur_year, cur_year + 1] {
            let clamped_day = if month == 2 && day == 29 && !is_leap_year(candidate_year) {
                28
            } else {
                day
            };
            if let Some(base_start) =
                unix_secs_from_civil(candidate_year, month, clamped_day, hour, minute)
                && current_time_secs < base_start.saturating_add(window_end_offset)
            {
                event.start = base_start.saturating_add(stage_offset_secs);
                break;
            }
        }
    }

    true
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Convert Unix seconds to `(year, month 1..=12, day 1..=31)` in proleptic Gregorian UTC
/// (Howard Hinnant's algorithm).
fn civil_from_unix_secs(unix_secs: u64) -> (i32, u32, u32) {
    let days = (unix_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, m as u32, d as u32)
}

/// Convert proleptic Gregorian UTC `(year, month 1..=12, day 1..=31, hour, minute)` to
/// Unix seconds. Matches `mktime` normalization for valid calendar timestamps.
fn unix_secs_from_civil(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<u64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    let secs = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600)?
        .checked_add(i64::from(minute) * 60)?;
    u64::try_from(secs).ok()
}

type GlobalNpcFlagHook = Arc<dyn Fn(u64) -> u64 + Send + Sync>;

static GLOBAL_GAME_EVENT_NPC_FLAG_HOOK_LIKE_CPP: OnceLock<RwLock<Option<GlobalNpcFlagHook>>> =
    OnceLock::new();

/// Install or clear the process-wide `GameEventMgr::GetNPCFlag` lookup hook used at
/// creature spawn time (`Creature::LoadFromDB` -> `UpdateEntry`).
pub fn install_global_game_event_npc_flag_hook_like_cpp(hook: Option<GlobalNpcFlagHook>) {
    let slot = GLOBAL_GAME_EVENT_NPC_FLAG_HOOK_LIKE_CPP.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = slot.write() {
        *guard = hook;
    }
}

/// Query active `game_event_npcflag` bits for `spawn_id` (C++ `GameEventMgr::GetNPCFlag`).
#[must_use]
pub fn global_game_event_active_npc_flags_like_cpp(spawn_id: u64) -> u64 {
    let hook = GLOBAL_GAME_EVENT_NPC_FLAG_HOOK_LIKE_CPP
        .get()
        .and_then(|slot| slot.read().ok())
        .and_then(|guard| guard.as_ref().map(Arc::clone));
    hook.map_or(0, |f| f(spawn_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack_wow_date(
        year_offset_or_31: u32,
        month_1_based: u32,
        day_1_based: u32,
        hour: u32,
        min: u32,
    ) -> u32 {
        ((year_offset_or_31 & 0x1F) << 24)
            | (((month_1_based - 1) & 0x0F) << 20)
            | (((day_1_based - 1) & 0x3F) << 14)
            | ((hour & 0x1F) << 6)
            | (min & 0x3F)
    }

    #[test]
    fn civil_unix_roundtrip_handles_leap_years_and_boundaries() {
        for &(y, m, d, h, min) in &[
            (2024, 2, 29, 12, 30),
            (2025, 1, 1, 0, 0),
            (2025, 12, 31, 23, 59),
            (2026, 6, 15, 8, 45),
        ] {
            let ts = unix_secs_from_civil(y, m, d, h, min).unwrap();
            let (ry, rm, rd) = civil_from_unix_secs(ts);
            assert_eq!((ry, rm, rd), (y, m, d));
        }
    }

    #[test]
    fn set_holiday_event_time_single_date_wraps_across_new_year() {
        let mut event = GameEventDataLikeCpp {
            event_id: 2,
            holiday_id: 141,
            holiday_stage: 1,
            ..Default::default()
        };
        let mut duration = [0_u16; MAX_HOLIDAY_DURATIONS_LIKE_CPP];
        duration[0] = 24 * 20; // 20 days (Dec 16 -> Jan 5)
        let mut date = [0_u32; MAX_HOLIDAY_DATES_LIKE_CPP];
        date[0] = pack_wow_date(31, 12, 16, 10, 0);
        let spec = HolidayScheduleSpecLikeCpp {
            looping: 0,
            calendar_filter_type: -1,
            duration,
            date,
        };

        // Jan 2, 2026 -> Dec 16, 2025 + 20 days is still active!
        let jan_2_2026 = unix_secs_from_civil(2026, 1, 2, 12, 0).unwrap();
        assert!(set_holiday_event_time_like_cpp(
            &mut event, &spec, jan_2_2026
        ));
        assert_eq!(event.occurence, GAME_EVENT_YEAR_MINUTES_LIKE_CPP);
        assert_eq!(event.length, 24 * 20 * 60);
        assert_eq!(
            event.start,
            unix_secs_from_civil(2025, 12, 16, 10, 0).unwrap()
        );

        // Feb 1, 2026 -> last year's holiday ended, so schedule for Dec 16, 2026.
        let feb_1_2026 = unix_secs_from_civil(2026, 2, 1, 12, 0).unwrap();
        assert!(set_holiday_event_time_like_cpp(
            &mut event, &spec, feb_1_2026
        ));
        assert_eq!(
            event.start,
            unix_secs_from_civil(2026, 12, 16, 10, 0).unwrap()
        );
    }

    #[test]
    fn set_holiday_event_time_looping_and_multistage_offset() {
        let mut event = GameEventDataLikeCpp {
            event_id: 18,
            holiday_id: 283,
            holiday_stage: 2,
            ..Default::default()
        };
        let mut duration = [0_u16; MAX_HOLIDAY_DURATIONS_LIKE_CPP];
        duration[0] = 72; // 3 days
        duration[1] = 24; // 1 day (stage 2)
        duration[2] = 600; // cooldown
        let mut date = [0_u32; MAX_HOLIDAY_DATES_LIKE_CPP];
        date[0] = pack_wow_date(26, 3, 1, 0, 0); // 2026-03-01 00:00
        let spec = HolidayScheduleSpecLikeCpp {
            looping: 1,
            calendar_filter_type: 2,
            duration,
            date,
        };
        let now = unix_secs_from_civil(2026, 2, 15, 0, 0).unwrap();
        assert!(set_holiday_event_time_like_cpp(&mut event, &spec, now));
        assert_eq!(event.length, 24 * 60);
        assert_eq!(event.occurence, (72 + 24 + 600) * 60);
        assert_eq!(
            event.start,
            unix_secs_from_civil(2026, 3, 1, 0, 0).unwrap() + 72 * 3_600
        );
    }

    #[test]
    fn set_holiday_event_time_skips_past_defined_dates_to_next_upcoming() {
        let mut event = GameEventDataLikeCpp {
            event_id: 5,
            holiday_id: 374,
            holiday_stage: 1,
            occurence: 999,
            ..Default::default()
        };
        let mut duration = [0_u16; MAX_HOLIDAY_DURATIONS_LIKE_CPP];
        duration[0] = 168; // 7 days
        let mut date = [0_u32; MAX_HOLIDAY_DATES_LIKE_CPP];
        date[0] = pack_wow_date(25, 1, 5, 0, 0);
        date[1] = pack_wow_date(26, 5, 3, 0, 0);
        let spec = HolidayScheduleSpecLikeCpp {
            looping: 0,
            calendar_filter_type: 1,
            duration,
            date,
        };
        let now = unix_secs_from_civil(2026, 4, 1, 0, 0).unwrap();
        assert!(set_holiday_event_time_like_cpp(&mut event, &spec, now));
        assert_eq!(event.occurence, 999);
        assert_eq!(event.length, 168 * 60);
        assert_eq!(event.start, unix_secs_from_civil(2026, 5, 3, 0, 0).unwrap());
    }

    #[test]
    fn set_holiday_event_time_exhausted_yearly_dates_do_not_drift_into_winter_veil() {
        // Reproduces live Dec 29, 2026 Lunar Festival (holiday 327) drift:
        // static 3.4.3.54261 Holidays.db2 explicit dates end in 2024 while SQL start_time is 2020-01-24.
        let mut event = GameEventDataLikeCpp {
            event_id: 7,
            start: unix_secs_from_civil(2020, 1, 24, 0, 1).unwrap(),
            end: unix_secs_from_civil(2030, 12, 31, 6, 0).unwrap(),
            occurence: GAME_EVENT_GREGORIAN_YEAR_MINUTES,
            length: 20_160,
            holiday_id: 327,
            holiday_stage: 1,
            ..Default::default()
        };
        let mut duration = [0_u16; MAX_HOLIDAY_DURATIONS_LIKE_CPP];
        duration[0] = 24 * 14; // 14 days
        let mut date = [0_u32; MAX_HOLIDAY_DATES_LIKE_CPP];
        date[0] = pack_wow_date(23, 1, 20, 10, 0); // 2023-01-20 10:00
        date[1] = pack_wow_date(24, 2, 3, 10, 0); // 2024-02-03 10:00 (latest in DB2)
        let spec = HolidayScheduleSpecLikeCpp {
            looping: 0,
            calendar_filter_type: -1,
            duration,
            date,
        };

        // Dec 29, 2026: must schedule next upcoming Feb 3, 2027 (inactive on Dec 29!).
        let dec_29_2026 = unix_secs_from_civil(2026, 12, 29, 19, 30).unwrap();
        assert!(set_holiday_event_time_like_cpp(
            &mut event,
            &spec,
            dec_29_2026
        ));
        assert_eq!(event.occurence, GAME_EVENT_GREGORIAN_YEAR_MINUTES);
        assert_eq!(
            event.start,
            unix_secs_from_civil(2027, 2, 3, 10, 0).unwrap()
        );
        assert!(
            dec_29_2026 < event.start,
            "Lunar Festival must not be active on Dec 29, 2026"
        );

        // Feb 10, 2026: must be active for the 2026-02-03..2026-02-17 window.
        let feb_10_2026 = unix_secs_from_civil(2026, 2, 10, 12, 0).unwrap();
        assert!(set_holiday_event_time_like_cpp(
            &mut event,
            &spec,
            feb_10_2026
        ));
        let expected_2026 = unix_secs_from_civil(2026, 2, 3, 10, 0).unwrap();
        assert_eq!(event.start, expected_2026);
        assert!(feb_10_2026 >= event.start && feb_10_2026 < event.start + 14 * 86_400);
    }

    #[test]
    fn set_holiday_event_time_exhausted_yearly_handles_leap_day_and_new_year_multistage() {
        // 1. Leap day 2024-02-29 anchored into non-leap year 2026 clamps to 2026-02-28.
        let mut leap_ev = GameEventDataLikeCpp {
            event_id: 9,
            holiday_id: 181,
            holiday_stage: 1,
            ..Default::default()
        };
        let mut dur = [0_u16; MAX_HOLIDAY_DURATIONS_LIKE_CPP];
        dur[0] = 24 * 7;
        let mut date = [0_u32; MAX_HOLIDAY_DATES_LIKE_CPP];
        date[0] = pack_wow_date(24, 2, 29, 8, 0);
        let spec = HolidayScheduleSpecLikeCpp {
            looping: 0,
            calendar_filter_type: -1,
            duration: dur,
            date,
        };
        let mar_1_2026 = unix_secs_from_civil(2026, 3, 1, 12, 0).unwrap();
        assert!(set_holiday_event_time_like_cpp(
            &mut leap_ev,
            &spec,
            mar_1_2026
        ));
        assert_eq!(
            leap_ev.start,
            unix_secs_from_civil(2026, 2, 28, 8, 0).unwrap()
        );

        // 2. Multi-stage yearly holiday crossing New Year stays active on Jan 2, 2026.
        let mut ny_ev = GameEventDataLikeCpp {
            event_id: 24,
            holiday_id: 372,
            holiday_stage: 2,
            ..Default::default()
        };
        let mut ny_dur = [0_u16; MAX_HOLIDAY_DURATIONS_LIKE_CPP];
        ny_dur[0] = 48; // 2d stage 1
        ny_dur[1] = 24 * 14; // 14d stage 2
        let mut ny_date = [0_u32; MAX_HOLIDAY_DATES_LIKE_CPP];
        ny_date[0] = pack_wow_date(24, 12, 20, 6, 0);
        let ny_spec = HolidayScheduleSpecLikeCpp {
            looping: 0,
            calendar_filter_type: -1,
            duration: ny_dur,
            date: ny_date,
        };
        let jan_2_2026 = unix_secs_from_civil(2026, 1, 2, 12, 0).unwrap();
        assert!(set_holiday_event_time_like_cpp(
            &mut ny_ev, &ny_spec, jan_2_2026
        ));
        assert_eq!(
            ny_ev.start,
            unix_secs_from_civil(2025, 12, 20, 6, 0).unwrap() + 48 * 3_600
        );
    }
}
