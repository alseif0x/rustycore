// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Periodic Mail (`ObjectMgr::ReturnOrDeleteOldMails`) and Auction House
//! (`AuctionHouseMgr::Update`) expiry scheduler (#37, #39).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `World/World.cpp:2343, 2396, 2430-2432, 2637-2652`
//! - `Globals/ObjectMgr.cpp:6347-6468`
//! - `AuctionHouse/AuctionHouseMgr.cpp:176-184`

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinHandle;
use tracing::{info, warn};
use wow_core::{GameTime, ObjectGuid};
use wow_persistence::{MailExpirySweepSummaryLikeCpp, PlayerMailPersistencePortLikeCpp};

use crate::auction::AuctionHouseMgrLikeCpp;
use crate::session::directory::PlayerRegistry;

/// C++ `WUPDATE_AUCTIONS` interval (`World.cpp:2396`: `MINUTE * IN_MILLISECONDS`).
pub const AUCTION_UPDATE_INTERVAL_SECS_LIKE_CPP: u64 = 60;

/// C++ `mail_timer_expires = (DAY * IN_MILLISECONDS) / WUPDATE_AUCTIONS` (`World.cpp:2432`).
pub const MAIL_TIMER_EXPIRES_TICKS_LIKE_CPP: u32 = 1440;

/// C++ `World::mail_timer` / `mail_timer_expires` cadence state (`World.cpp:2430-2432, 2644-2648`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailExpiryTimerStateLikeCpp {
    pub mail_timer: u32,
    pub mail_timer_expires: u32,
}

impl MailExpiryTimerStateLikeCpp {
    /// Mirrors `World.cpp:2430-2432` using the current UTC hour and `CleanOldMailsTime` (0..23, default 4).
    #[must_use]
    pub fn new_like_cpp(current_hour_utc: u32, clean_old_mails_time_hour: u32) -> Self {
        let clean_hour = clean_old_mails_time_hour % 24;
        let hours_offset = (current_hour_utc % 24 + (24 - clean_hour)) % 24;
        Self {
            mail_timer: hours_offset * 60,
            mail_timer_expires: MAIL_TIMER_EXPIRES_TICKS_LIKE_CPP,
        }
    }

    /// Advances by one `WUPDATE_AUCTIONS` minute tick; returns `true` when
    /// `++mail_timer > mail_timer_expires` (`World.cpp:2644-2648`).
    pub fn tick_due_like_cpp(&mut self) -> bool {
        self.mail_timer = self.mail_timer.saturating_add(1);
        if self.mail_timer > self.mail_timer_expires {
            self.mail_timer = 0;
            true
        } else {
            false
        }
    }
}

/// Summary of one `WUPDATE_AUCTIONS` mail + auction expiry pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailAndAuctionExpiryTickSummaryLikeCpp {
    pub mail_sweep_ran: bool,
    pub mail_summary: MailExpirySweepSummaryLikeCpp,
    pub expired_auctions: usize,
    pub online_mails_delivered: usize,
    pub online_packets_delivered: usize,
}

/// Executes one C++ `WUPDATE_AUCTIONS` expiry tick:
/// 1. If `mail_timer` passed, runs `ObjectMgr::ReturnOrDeleteOldMails(true)` skipping connected players.
/// 2. Runs `AuctionHouseMgr::Update()` (`expire_due_auctions_like_cpp`) and delivers online mails/packets.
pub async fn run_mail_and_auction_expiry_tick_like_cpp(
    now_unix_secs: i64,
    timers: &mut MailExpiryTimerStateLikeCpp,
    mail_port: &Arc<dyn PlayerMailPersistencePortLikeCpp>,
    auction_house: &Arc<AuctionHouseMgrLikeCpp>,
    player_registry: &Arc<PlayerRegistry>,
) -> MailAndAuctionExpiryTickSummaryLikeCpp {
    let mut summary = MailAndAuctionExpiryTickSummaryLikeCpp::default();

    if timers.tick_due_like_cpp() {
        summary.mail_sweep_ran = true;
        let online_guids = player_registry.connected_player_guid_lows_like_cpp();
        match mail_port
            .return_or_delete_old_mails_like_cpp(now_unix_secs, online_guids, true)
            .await
        {
            Ok(mail_summary) => {
                if mail_summary.returned_count > 0 || mail_summary.deleted_count > 0 {
                    info!(
                        returned = mail_summary.returned_count,
                        deleted = mail_summary.deleted_count,
                        skipped_online = mail_summary.skipped_online_count,
                        "Periodic ReturnOrDeleteOldMails sweep completed"
                    );
                }
                summary.mail_summary = mail_summary;
            }
            Err(error) => {
                warn!(%error, "Periodic ReturnOrDeleteOldMails sweep failed");
            }
        }
    }

    let expired_outcomes = auction_house
        .expire_due_auctions_like_cpp(now_unix_secs)
        .await;
    summary.expired_auctions = expired_outcomes.len();
    for outcome in expired_outcomes {
        if !outcome.mails.is_empty() || !outcome.notifications.is_empty() {
            let (delivered_mails, delivered_packets) = player_registry
                .deliver_auction_settlement_like_cpp(outcome.mails, outcome.notifications);
            summary.online_mails_delivered = summary
                .online_mails_delivered
                .saturating_add(delivered_mails);
            summary.online_packets_delivered = summary
                .online_packets_delivered
                .saturating_add(delivered_packets);
        }
    }
    if summary.expired_auctions > 0 {
        info!(
            expired = summary.expired_auctions,
            online_mails = summary.online_mails_delivered,
            online_packets = summary.online_packets_delivered,
            "Periodic AuctionHouseMgr expiry sweep completed"
        );
    }

    summary
}

/// Optional periodic world-maintenance hook invoked on the 60-second tick
/// (e.g., `World::CheckScheduledResetTimes` daily/weekly/monthly quest resets).
/// Receives `(now_unix_secs, online_player_guids)` and returns `(player_guid, packet_bytes)`
/// pairs to deliver to connected sessions.
pub type PeriodicWorldTickHookLikeCpp = Box<
    dyn FnMut(
            i64,
            Vec<ObjectGuid>,
        ) -> Pin<Box<dyn Future<Output = Vec<(ObjectGuid, Vec<u8>)>> + Send>>
        + Send,
>;

/// Spawns the C++ `WUPDATE_AUCTIONS` periodic mail + auction expiry background loop
/// (and optional periodic world-reset hook).
pub fn spawn_mail_and_auction_expiry_loop_like_cpp(
    mail_port: Arc<dyn PlayerMailPersistencePortLikeCpp>,
    auction_house: Arc<AuctionHouseMgrLikeCpp>,
    player_registry: Arc<PlayerRegistry>,
    clean_old_mails_time_hour: u32,
    mut periodic_world_hook: Option<PeriodicWorldTickHookLikeCpp>,
) -> JoinHandle<()> {
    let now_secs = GameTime::now().as_secs();
    player_registry.install_as_global_live_game_event_registry_like_cpp();
    let current_hour_utc = ((now_secs / 3600) % 24) as u32;
    let mut timers =
        MailExpiryTimerStateLikeCpp::new_like_cpp(current_hour_utc, clean_old_mails_time_hour);
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval(Duration::from_secs(AUCTION_UPDATE_INTERVAL_SECS_LIKE_CPP));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // Skip immediate 0th tick; startup already ran ReturnOrDeleteOldMails(false)
        // and loaded auctions from persistence.
        interval.tick().await;
        loop {
            interval.tick().await;
            let now = GameTime::now().as_secs() as i64;
            let _ = run_mail_and_auction_expiry_tick_like_cpp(
                now,
                &mut timers,
                &mail_port,
                &auction_house,
                &player_registry,
            )
            .await;
            if let Some(hook) = periodic_world_hook.as_mut() {
                let online_guids = player_registry.connected_player_guids_like_cpp();
                for (guid, bytes) in hook(now, online_guids).await {
                    let _ = player_registry.send_packet_to_online_player_like_cpp(guid, bytes);
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;
    use wow_constants::ItemContext;
    use wow_constants::auction::AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP;
    use wow_core::{ObjectGuid, Position};
    use wow_entities::{Item, ItemCreateInfo, MapObjectRecord, Player};
    use wow_map::MapManager;
    use wow_persistence::{
        MailPersistenceOutcomeLikeCpp, MailRecipientLookupLikeCpp,
        MailReturnPersistenceRequestLikeCpp, MailSendPersistenceRequestLikeCpp,
        MailStateUpdatePersistenceRequestLikeCpp, MailTakeItemPersistenceRequestLikeCpp,
        MailTakeMoneyPersistenceRequestLikeCpp, PersistenceFutureLikeCpp,
    };

    use crate::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
    use crate::session::directory::{
        PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp,
        PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
    };
    use crate::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;

    struct RecordingMailPort {
        sweeps: Mutex<Vec<(i64, Vec<u64>, bool)>>,
    }

    impl RecordingMailPort {
        fn new() -> Self {
            Self {
                sweeps: Mutex::new(Vec::new()),
            }
        }
    }

    impl PlayerMailPersistencePortLikeCpp for RecordingMailPort {
        fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
            Box::pin(async { Ok(1) })
        }
        fn lookup_recipient_by_name_like_cpp(
            &self,
            _normalized_name: String,
        ) -> PersistenceFutureLikeCpp<'_, Result<Option<MailRecipientLookupLikeCpp>, String>>
        {
            Box::pin(async { Ok(None) })
        }
        fn persist_send_mail_like_cpp(
            &self,
            _request: MailSendPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
            Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
        }
        fn persist_take_money_like_cpp(
            &self,
            _request: MailTakeMoneyPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
            Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
        }
        fn persist_take_item_like_cpp(
            &self,
            _request: MailTakeItemPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
            Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
        }
        fn persist_return_mail_like_cpp(
            &self,
            _request: MailReturnPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
            Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
        }
        fn persist_update_mail_state_like_cpp(
            &self,
            _request: MailStateUpdatePersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
            Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
        }
        fn return_or_delete_old_mails_like_cpp(
            &self,
            now_unix_secs: i64,
            online_receiver_guids: Vec<u64>,
            server_up: bool,
        ) -> PersistenceFutureLikeCpp<'_, Result<MailExpirySweepSummaryLikeCpp, String>> {
            self.sweeps
                .lock()
                .unwrap()
                .push((now_unix_secs, online_receiver_guids, server_up));
            Box::pin(async {
                Ok(MailExpirySweepSummaryLikeCpp {
                    returned_count: 1,
                    deleted_count: 2,
                    skipped_online_count: 1,
                })
            })
        }
    }

    #[test]
    fn mail_expiry_timer_matches_cpp_daily_cadence() {
        let mut timers = MailExpiryTimerStateLikeCpp {
            mail_timer: MAIL_TIMER_EXPIRES_TICKS_LIKE_CPP - 1,
            mail_timer_expires: MAIL_TIMER_EXPIRES_TICKS_LIKE_CPP,
        };
        assert!(!timers.tick_due_like_cpp());
        assert_eq!(timers.mail_timer, MAIL_TIMER_EXPIRES_TICKS_LIKE_CPP);
        assert!(timers.tick_due_like_cpp());
        assert_eq!(timers.mail_timer, 0);
    }

    #[tokio::test]
    async fn periodic_tick_runs_mail_sweep_and_delivers_expired_auction_mail_online() {
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let seller_guid = ObjectGuid::create_player(1, 701);
        {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(seller_guid);
            player.unit_mut().world_mut().set_map(0, 0).unwrap();
            player.unit_mut().world_mut().object_mut().add_to_world();
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
        }
        let registry = Arc::new(PlayerRegistry::new());
        registry.bind_canonical_map_manager(Arc::clone(&manager));
        let (send_tx, send_rx) = flume::bounded(16);
        let (cmd_tx, _cmd_rx) = flume::bounded(16);
        registry.register_or_replace(
            seller_guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new("Seller", 70, 0, 1, 1, 0, 2),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: 0,
                    instance_id: 0,
                    position: Position::new(0.0, 0.0, 0.0, 0.0),
                    is_in_world: true,
                    level: 80,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx: send_tx.clone(),
                realm_send_tx: send_tx,
                command_tx: cmd_tx,
                session_phase_tx: detached_session_phase_rail_like_cpp(),
                durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                    DurableCreatureRuntimeCommandsLikeCpp::default(),
                )),
                client_visible_guids_like_cpp: Default::default(),
                client_visible_transports_like_cpp: Default::default(),
                advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
                visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
            },
            Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
        );

        let auction_house = Arc::new(AuctionHouseMgrLikeCpp::new(None));
        let item_guid = ObjectGuid::create_item(1, 9701);
        let mut item = Item::new(GameTime::now().as_secs() as i64);
        item.initialize_created_state(ItemCreateInfo {
            guid: item_guid,
            item_id: 2589,
            context: ItemContext::None,
            owner: Some(seller_guid),
            max_durability: 0,
            expiration: 0,
            spell_charges: [0; 5],
        });
        item.set_count(2);
        let (auction_id, _) = auction_house
            .sell_item_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                seller_guid,
                70,
                10_000,
                item,
                1_000,
                0,
                100,
                1,
            )
            .await
            .expect("sell auction");
        assert!(auction_id > 0);

        let mail_port = Arc::new(RecordingMailPort::new());
        let mail_dyn: Arc<dyn PlayerMailPersistencePortLikeCpp> = mail_port.clone();
        let mut timers = MailExpiryTimerStateLikeCpp {
            mail_timer: MAIL_TIMER_EXPIRES_TICKS_LIKE_CPP,
            mail_timer_expires: MAIL_TIMER_EXPIRES_TICKS_LIKE_CPP,
        };

        let tick_now = GameTime::now().as_secs() as i64 + 120;
        let summary = run_mail_and_auction_expiry_tick_like_cpp(
            tick_now,
            &mut timers,
            &mail_dyn,
            &auction_house,
            &registry,
        )
        .await;

        assert!(summary.mail_sweep_ran);
        assert_eq!(summary.mail_summary.returned_count, 1);
        assert_eq!(summary.expired_auctions, 1);
        assert_eq!(summary.online_mails_delivered, 1);
        assert_eq!(summary.online_packets_delivered, 1);
        assert_eq!(
            auction_house.house_auction_count_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP),
            0
        );

        let sweeps = mail_port.sweeps.lock().unwrap();
        assert_eq!(sweeps.len(), 1);
        assert_eq!(sweeps[0].0, tick_now);
        assert_eq!(sweeps[0].1, vec![701]);
        assert!(sweeps[0].2);
        drop(sweeps);

        let delivered_packets: Vec<_> = std::iter::from_fn(|| send_rx.try_recv().ok()).collect();
        assert!(delivered_packets.len() >= 2);
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap();
        let seller = map.map().get_typed_player(seller_guid).unwrap();
        assert_eq!(seller.mails_like_cpp().len(), 1);
        assert_eq!(seller.mails_like_cpp()[0].items[0].item_guid, 9701);
    }
}
