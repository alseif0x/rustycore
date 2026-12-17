// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.47 periodic quest/LFG reset hook builder for the world-server
//! 60-second maintenance loop (`World::CheckScheduledResetTimes`).

use std::sync::{Arc, Mutex};

use wow_core::GameTime;
use wow_persistence::PeriodicQuestResetPersistencePortLikeCpp;
use wow_world_core::auction_expiry::PeriodicWorldTickHookLikeCpp;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_instances::{
    PeriodicQuestResetScheduleLikeCpp, run_periodic_quest_resets_across_maps_like_cpp,
};

/// Build the periodic daily/weekly/monthly quest & LFG reset hook plugged into
/// `wow_world_core::auction_expiry::spawn_mail_and_auction_expiry_loop_like_cpp`.
pub fn build_periodic_quest_reset_hook_like_cpp(
    map_manager: SharedCanonicalMapManager,
    quest_reset_port: Arc<dyn PeriodicQuestResetPersistencePortLikeCpp>,
    daily_reset_hour_utc: u8,
    weekly_reset_wday: u8,
    guild_registry: Option<Arc<wow_social::guild::GuildRegistry>>,
) -> PeriodicWorldTickHookLikeCpp {
    let schedule = Arc::new(Mutex::new(
        PeriodicQuestResetScheduleLikeCpp::init_for_now_like_cpp(
            GameTime::now().as_secs() as i64,
            daily_reset_hour_utc,
            weekly_reset_wday,
        ),
    ));
    Box::new(move |now_unix_secs, online_guids| {
        let map_manager = Arc::clone(&map_manager);
        let quest_reset_port = Arc::clone(&quest_reset_port);
        let guild_registry = guild_registry.clone();
        let schedule = Arc::clone(&schedule);
        Box::pin(async move {
            let mut local_schedule = match schedule.lock() {
                Ok(guard) => *guard,
                Err(_) => return Vec::new(),
            };
            let summary = run_periodic_quest_resets_across_maps_like_cpp(
                &map_manager,
                &online_guids,
                quest_reset_port.as_ref(),
                &mut local_schedule,
                now_unix_secs,
            )
            .await;
            if summary.daily_reset_triggered
                && let Some(reg) = guild_registry.as_ref()
            {
                reg.reset_all_daily_withdrawals_like_cpp();
            }
            if let Ok(mut guard) = schedule.lock() {
                *guard = local_schedule;
            }
            summary.packets_to_deliver
        })
    })
}
