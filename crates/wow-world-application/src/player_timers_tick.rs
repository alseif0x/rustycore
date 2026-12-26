// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `Player::Update` gameplay timers (Waves P2.233 / P2.236 / `#48`):
//! delayed mail arrival (`Player.cpp:915-922, 2609-2633`), expired mute DB
//! cleanup (`Player.cpp:969-978`), `m_timedquests` (`:980-999`, `FailQuest`
//! `:14928-14974`), `HandleSobering` (`:854-861, 1080-1085`),
//! `UpdateHomebindTime` (`:1114, 22581-22611`), AFK non-GM battleground leave
//! (`:1209-1210`), and out-of-range group member updates (`:1128-1133,
//! 23663-23673`, `Group.cpp:929-945`). All `MapManager` locks are brief and
//! dropped before any async DB, quest callback, teleport, or packet send.

use wow_constants::ItemBondingType;
use wow_constants::quest::{
    QUEST_OBJECTIVE_ITEM_LIKE_CPP, QUEST_STATUS_COMPLETE_LIKE_CPP, QUEST_STATUS_INCOMPLETE_LIKE_CPP,
};
use wow_entities::{PlayerMailRecord, PlayerQuestGameplayState};
use wow_map::PlayerHandle;
use wow_packet::packets::mail::NotifyReceivedMail;
use wow_packet::packets::misc::{RAID_GROUP_ERR_REQUIREMENTS_UNMATCH_LIKE_CPP, RaidGroupOnly};
use wow_world_core::account_mute_registry::{
    clear_live_account_mute_entry_like_cpp, effective_mute_time_from_core_like_cpp,
    global_account_moderation_port_like_cpp,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_entities::{
    CorpseHostLikeCpp, CorpseLifecycleCatalogsLikeCpp, PlayerTeleportHostLikeCpp,
    repop_at_graveyard_like_cpp,
};
use wow_world_inventory::{ItemSessionHostLikeCpp, destroy_quest_item_count_like_cpp};
use wow_world_quest::{
    QuestSessionHostLikeCpp, begin_native_quest_failure_like_cpp,
    finish_native_quest_failure_like_cpp,
};
use wow_world_spell::PlayerCastHostLikeCpp;

use crate::{
    PlayerDrunkValueInput, send_quest_update_for_status_change_like_cpp,
    send_quest_update_like_cpp, set_player_drunk_value_like_cpp,
};

/// C++ `Player::UpdateHomebindTime` invalid-instance countdown (`Player.cpp:22605`).
pub const HOMEBIND_INVALID_INSTANCE_TIMER_MS_LIKE_CPP: u32 = 60_000;

/// C++ `RAID_GROUP_ERR_NONE` (`SharedDefines.h:6907`).
pub const RAID_GROUP_ERR_NONE_LIKE_CPP: u32 = 0;

/// Summary of actions executed during one `tick_player_gameplay_timers_like_cpp` pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerGameplayTimersTickOutcomeLikeCpp {
    pub failed_timed_quests: usize,
    pub sobering_steps: usize,
    pub homebind_warnings_sent: usize,
    pub homebind_cancellations_sent: usize,
    pub homebind_teleports: usize,
    pub expired_mutes_cleared: usize,
    pub delayed_mails_notified: usize,
    pub afk_bg_leaves: usize,
    pub group_oor_updates_sent: usize,
}

/// Pure transition produced by one `Player::UpdateHomebindTime` step (`Player.cpp:22581-22611`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomebindTimerActionLikeCpp {
    None,
    SendWarning { delay_ms: u32 },
    SendCancel,
    RepopAtGraveyard,
}

/// Return whether an active account mute (`> 0`) has expired by `now_secs`
/// (`Player.cpp:969-978`, aligned with `SessionCore::can_speak_like_cpp`).
pub fn is_account_mute_expired_like_cpp(effective_mute_time: i64, now_secs: u64) -> bool {
    let now_i64 = i64::try_from(now_secs).unwrap_or(i64::MAX);
    effective_mute_time > 0 && effective_mute_time <= now_i64
}

/// Collect expired timed quest IDs (`end_time_secs > 0 && end_time_secs <= now_secs`)
/// in ascending quest ID order like C++ `Player::m_timedquests` (`Player.cpp:980-999`).
pub fn collect_expired_timed_quest_ids_like_cpp(
    quests: &PlayerQuestGameplayState,
    now_secs: u64,
) -> Vec<u32> {
    if !quests.status_authority_complete_like_cpp() {
        return Vec::new();
    }
    let now_i64 = i64::try_from(now_secs).unwrap_or(i64::MAX);
    quests
        .statuses_like_cpp()
        .iter()
        .filter(|(_, r)| {
            r.end_time_secs > 0
                && r.end_time_secs <= now_i64
                && matches!(
                    r.status,
                    QUEST_STATUS_INCOMPLETE_LIKE_CPP | QUEST_STATUS_COMPLETE_LIKE_CPP
                )
        })
        .map(|(&quest_id, _)| quest_id)
        .collect()
}

/// Evaluate one C++ `Player::UpdateHomebindTime(diff_ms)` transition in place
/// (`Player.cpp:22581-22611`). Rust stores `instance_invalid == !m_InstanceValid`.
pub fn advance_homebind_timer_like_cpp(
    instance_invalid: &mut bool,
    homebind_timer_ms: &mut u32,
    is_game_master: bool,
    diff_ms: u32,
) -> HomebindTimerActionLikeCpp {
    use HomebindTimerActionLikeCpp as Action;
    if !*instance_invalid || is_game_master {
        let was_armed = *homebind_timer_ms > 0;
        *homebind_timer_ms = 0;
        if was_armed {
            Action::SendCancel
        } else {
            Action::None
        }
    } else if *homebind_timer_ms > 0 {
        if diff_ms >= *homebind_timer_ms {
            *homebind_timer_ms = 0;
            *instance_invalid = false;
            Action::RepopAtGraveyard
        } else {
            *homebind_timer_ms -= diff_ms;
            Action::None
        }
    } else {
        *homebind_timer_ms = HOMEBIND_INVALID_INSTANCE_TIMER_MS_LIKE_CPP;
        Action::SendWarning {
            delay_ms: HOMEBIND_INVALID_INSTANCE_TIMER_MS_LIKE_CPP,
        }
    }
}

/// Recalculate C++ `Player::m_nextMailDelivereTime` and delivered unread count
/// (`Player.cpp:2604-2621`) from `mails` at `now_secs`.
///
/// Returns `(next_future_deliver_time_secs, delivered_unread_count)`:
/// - `next_future_deliver_time_secs`: earliest `deliver_time > now_secs` among
///   non-deleted mails, or `0` if no future mail remains.
/// - `delivered_unread_count`: count of non-deleted unread mails with
///   `deliver_time <= now_secs`.
pub fn recalculate_next_mail_deliver_time_like_cpp(
    mails: &[PlayerMailRecord],
    now_secs: u64,
) -> (i64, usize) {
    let now_i64 = i64::try_from(now_secs).unwrap_or(i64::MAX);
    let mut next_future = 0_i64;
    let mut delivered_unread = 0_usize;
    for mail in mails {
        if mail.is_deleted() {
            continue;
        }
        let deliver_time = i64::try_from(mail.deliver_time).unwrap_or(i64::MAX);
        if deliver_time > now_i64 {
            if next_future == 0 || deliver_time < next_future {
                next_future = deliver_time;
            }
        } else if !mail.is_read() {
            delivered_unread += 1;
        }
    }
    (next_future, delivered_unread)
}

/// Execute the C++ `Player::Update` gameplay timers for an in-world session:
/// delayed mail arrival, expired mute cleanup, `m_timedquests`, `HandleSobering`,
/// `UpdateHomebindTime`, AFK non-GM battleground leave, and out-of-range group
/// member updates (`Player.cpp:854-861, 915-922, 969-999, 1080-1085, 1114,
/// 1128-1133, 1209-1210, 2609-2633, 14928-14975, 22581-22611, 23663-23673`).
pub async fn tick_player_gameplay_timers_like_cpp<H>(
    host: &mut H,
    diff_ms: u32,
    now_secs: u64,
    catalogs: CorpseLifecycleCatalogsLikeCpp<'_>,
) -> PlayerGameplayTimersTickOutcomeLikeCpp
where
    H: QuestSessionHostLikeCpp
        + CorpseHostLikeCpp
        + PlayerTeleportHostLikeCpp
        + ItemSessionHostLikeCpp
        + PlayerCastHostLikeCpp
        + Send,
{
    let mut outcome = PlayerGameplayTimersTickOutcomeLikeCpp::default();
    if !host.core().player_is_strictly_in_world_like_cpp() {
        return outcome;
    }

    outcome.delayed_mails_notified = tick_delayed_mail_arrival_like_cpp(host, now_secs);
    outcome.expired_mutes_cleared = clear_expired_account_mute_like_cpp(host, now_secs).await;
    outcome.failed_timed_quests =
        fail_expired_timed_quests_like_cpp(host, now_secs, catalogs).await;
    if !host.core().player_is_strictly_in_world_like_cpp() {
        return outcome;
    }

    outcome.sobering_steps = tick_player_sobering_like_cpp(host, diff_ms);
    tick_player_homebind_timer_like_cpp(host, diff_ms, catalogs, &mut outcome).await;
    if !host.core().player_is_strictly_in_world_like_cpp() {
        return outcome;
    }

    outcome.afk_bg_leaves = tick_afk_battleground_leave_like_cpp(host).await;
    if !host.core().player_is_strictly_in_world_like_cpp() {
        return outcome;
    }

    outcome.group_oor_updates_sent =
        wow_world_social::tick_out_of_range_group_member_updates_from_core_like_cpp(
            host.core(),
            diff_ms,
        );
    outcome
}

fn tick_delayed_mail_arrival_like_cpp<H: SessionHubHostLikeCpp>(host: &H, now_secs: u64) -> usize {
    let now_i64 = i64::try_from(now_secs).unwrap_or(i64::MAX);
    let should_notify = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let next_due = player.gameplay_state().next_mail_deliver_time_secs_like_cpp;
            if next_due <= 0 || next_due > now_i64 {
                return false;
            }
            let (next_future, delivered_unread) =
                recalculate_next_mail_deliver_time_like_cpp(player.mails_like_cpp(), now_secs);
            player
                .gameplay_state_mut()
                .next_mail_deliver_time_secs_like_cpp = next_future;
            delivered_unread > 0
        })
        .unwrap_or(false);
    if !should_notify {
        return 0;
    }
    host.core()
        .send_packet_realm(&NotifyReceivedMail { delay: 0.0 });
    1
}

async fn tick_afk_battleground_leave_like_cpp<H: PlayerTeleportHostLikeCpp + Send>(
    host: &mut H,
) -> usize {
    let should_leave = host
        .core()
        .with_owned_player_like_cpp(|p| !p.is_game_master_like_cpp() && p.is_afk_like_cpp())
        .unwrap_or(false);
    if !should_leave {
        return 0;
    }
    usize::from(wow_world_instances::leave_battleground_for_afk_like_cpp(host).await)
}

fn player_incarnation_matches_like_cpp<H: SessionHubHostLikeCpp>(
    host: &H,
    handle: PlayerHandle,
) -> bool {
    host.core().player_handle_like_cpp == Some(handle)
        && host.core().with_owned_player_like_cpp(|p| p.guid()) == Some(handle.guid())
}

async fn clear_expired_account_mute_like_cpp<H: SessionHubHostLikeCpp>(
    host: &mut H,
    now_secs: u64,
) -> usize {
    let account_id = host.core().account_id;
    let mute = effective_mute_time_from_core_like_cpp(host.core());
    if !is_account_mute_expired_like_cpp(mute, now_secs) {
        return 0;
    }
    host.core_mut().account_state.mute_time_like_cpp = 0;
    clear_live_account_mute_entry_like_cpp(account_id);

    if account_id != 0
        && let Some(port) = global_account_moderation_port_like_cpp()
        && let Err(err) = port.clear_expired_mute_time_like_cpp(account_id).await
    {
        tracing::warn!(account_id, error = %err, "Player::Update expired mute DB cleanup failed");
    }
    1
}

async fn fail_expired_timed_quests_like_cpp<H>(
    host: &mut H,
    now_secs: u64,
    catalogs: CorpseLifecycleCatalogsLikeCpp<'_>,
) -> usize
where
    H: QuestSessionHostLikeCpp + CorpseHostLikeCpp + ItemSessionHostLikeCpp + PlayerCastHostLikeCpp,
{
    let Some(handle) = host.core().player_handle_like_cpp else {
        return 0;
    };
    let Some(expired_ids) = host
        .core()
        .with_owned_player_like_cpp(|p| {
            collect_expired_timed_quest_ids_like_cpp(&p.gameplay_state().quests, now_secs)
        })
        .filter(|ids| !ids.is_empty())
    else {
        return 0;
    };
    let Some(store) = host.hub_ref().catalogs.quests.store.clone() else {
        return 0;
    };

    let mut failed = 0usize;
    for quest_id in expired_ids {
        if !player_incarnation_matches_like_cpp(host, handle) {
            break;
        }
        let Some(quest) = store.get(quest_id) else {
            continue;
        };
        if !matches!(begin_native_quest_failure_like_cpp(host, quest), Ok(true)) {
            continue;
        }
        let has_spell_area = {
            let hub = host.hub_ref();
            hub.catalogs.spell_catalogs.spell_area_store.is_some()
                && hub
                    .player_world_local_state_like_cpp()
                    .is_some_and(|l| l.has_zone_area_authority_like_cpp())
        };
        if has_spell_area {
            let _ = send_quest_update_like_cpp(host, catalogs.resurrection(), quest_id).await;
        } else {
            let guid_gen = catalogs.item_guid_generator;
            send_quest_update_for_status_change_like_cpp(host, guid_gen, quest_id, true).await;
        }
        if !player_incarnation_matches_like_cpp(host, handle) {
            break;
        }
        if finish_native_quest_failure_like_cpp(host, quest).is_err() {
            continue;
        }
        failed += 1;

        let obj_items = quest
            .objectives
            .iter()
            .filter(|o| {
                o.obj_type == QUEST_OBJECTIVE_ITEM_LIKE_CPP && o.object_id > 0 && o.amount > 0
            })
            .map(|o| (o.object_id as u32, o.amount as u32));
        let drop_items = quest
            .item_drop
            .into_iter()
            .zip(quest.item_drop_quantity)
            .filter(|(entry, count)| *entry != 0 && *count != 0);
        for (entry, count) in obj_items.chain(drop_items) {
            let bound = host
                .hub_ref()
                .catalogs
                .item_storage_template(entry)
                .is_some_and(|item| item.bonding == ItemBondingType::Quest);
            if bound {
                let _ = destroy_quest_item_count_like_cpp(host, entry, count).await;
                if !player_incarnation_matches_like_cpp(host, handle) {
                    return failed;
                }
            }
        }
    }
    failed
}

fn tick_player_sobering_like_cpp<H: SessionHubHostLikeCpp>(host: &H, diff_ms: u32) -> usize {
    let Some((guid, next)) = host
        .core()
        .with_owned_player_mut_like_cpp(|p| {
            p.advance_drunk_timer_like_cpp(diff_ms)
                .map(|val| (p.guid(), val))
        })
        .flatten()
    else {
        return 0;
    };
    let input = PlayerDrunkValueInput::Set(next);
    match set_player_drunk_value_like_cpp(host, guid, input, None, None) {
        Ok(_) => 1,
        Err(reason) => {
            tracing::debug!(
                account = host.core().account_id,
                ?guid,
                next,
                reason,
                "HandleSobering skipped"
            );
            0
        }
    }
}

async fn tick_player_homebind_timer_like_cpp<H: CorpseHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    catalogs: CorpseLifecycleCatalogsLikeCpp<'_>,
    outcome: &mut PlayerGameplayTimersTickOutcomeLikeCpp,
) {
    use HomebindTimerActionLikeCpp as Action;
    let Some(action) = host.core().with_owned_player_mut_like_cpp(|p| {
        let is_gm = p.is_game_master_like_cpp();
        let gs = p.gameplay_state_mut();
        advance_homebind_timer_like_cpp(
            &mut gs.instance_invalid_like_cpp,
            &mut gs.homebind_timer_ms_like_cpp,
            is_gm,
            diff_ms,
        )
    }) else {
        return;
    };

    match action {
        Action::None => {}
        Action::SendWarning { delay_ms } => {
            host.core().send_packet_realm(&RaidGroupOnly {
                delay: i32::try_from(delay_ms).unwrap_or(i32::MAX),
                reason: RAID_GROUP_ERR_REQUIREMENTS_UNMATCH_LIKE_CPP,
            });
            outcome.homebind_warnings_sent += 1;
        }
        Action::SendCancel => {
            host.core().send_packet_realm(&RaidGroupOnly {
                delay: 0,
                reason: RAID_GROUP_ERR_NONE_LIKE_CPP,
            });
            outcome.homebind_cancellations_sent += 1;
        }
        Action::RepopAtGraveyard => {
            repop_at_graveyard_like_cpp(host, catalogs).await;
            outcome.homebind_teleports += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use HomebindTimerActionLikeCpp as Action;
    use wow_constants::quest::QUEST_STATUS_FAILED_LIKE_CPP;
    use wow_entities::{Player, PlayerQuestStatusRecord};

    use super::*;

    fn add_quest(q: &mut PlayerQuestGameplayState, id: u32, status: u8, end_time_secs: i64) {
        q.insert_status_like_cpp(
            id,
            PlayerQuestStatusRecord {
                quest_id: id,
                status,
                explored: false,
                accept_time_secs: 1_000,
                end_time_secs,
                objective_counts: Vec::new(),
                slot: 0,
            },
        );
    }

    fn step(inv: &mut bool, t: &mut u32, gm: bool, dt: u32) -> Action {
        advance_homebind_timer_like_cpp(inv, t, gm, dt)
    }

    #[test]
    fn homebind_timer_arms_counts_down_and_triggers_repop_on_expiry() {
        let (mut inv, mut t) = (true, 0);
        let warn = Action::SendWarning { delay_ms: 60_000 };
        assert_eq!(step(&mut inv, &mut t, false, 500), warn);
        assert_eq!((inv, t), (true, 60_000));
        assert_eq!(step(&mut inv, &mut t, false, 25_000), Action::None);
        assert_eq!(t, 35_000);
        assert_eq!(
            step(&mut inv, &mut t, false, 35_000),
            Action::RepopAtGraveyard
        );
        assert_eq!((inv, t), (false, 0));
        assert_eq!(step(&mut inv, &mut t, false, 1_000), Action::None);
    }

    #[test]
    fn homebind_timer_cancels_when_valid_or_gm_and_never_arms_for_gm() {
        let (mut inv, mut t) = (false, 42_000);
        assert_eq!(step(&mut inv, &mut t, false, 100), Action::SendCancel);
        assert_eq!(t, 0);
        assert_eq!(step(&mut inv, &mut t, false, 100), Action::None);

        let (mut inv, mut t) = (true, 30_000);
        assert_eq!(step(&mut inv, &mut t, true, 100), Action::SendCancel);
        assert_eq!((inv, t), (true, 0));
        assert_eq!(step(&mut inv, &mut t, true, 5_000), Action::None);
        assert_eq!(t, 0);
    }

    #[test]
    fn collect_expired_timed_quests_filters_by_authority_status_and_deadline() {
        let mut q = PlayerQuestGameplayState::default();
        add_quest(&mut q, 10, QUEST_STATUS_INCOMPLETE_LIKE_CPP, 1_500);
        assert!(collect_expired_timed_quest_ids_like_cpp(&q, 2_000).is_empty());

        q.set_status_authority_complete_like_cpp(true);
        add_quest(&mut q, 5, QUEST_STATUS_COMPLETE_LIKE_CPP, 2_000);
        add_quest(&mut q, 12, QUEST_STATUS_INCOMPLETE_LIKE_CPP, 2_001);
        add_quest(&mut q, 14, QUEST_STATUS_INCOMPLETE_LIKE_CPP, 0);
        add_quest(&mut q, 16, QUEST_STATUS_FAILED_LIKE_CPP, 1_000);
        assert_eq!(collect_expired_timed_quest_ids_like_cpp(&q, 2_000), [5, 10]);
    }

    #[test]
    fn sobering_timer_steps_only_strictly_past_nine_seconds() {
        let mut player = Player::new(None, false);
        assert_eq!(player.advance_drunk_timer_like_cpp(15_000), None);
        player.set_inebriation_like_cpp(50);
        assert_eq!(player.advance_drunk_timer_like_cpp(9_000), None);
        assert_eq!(player.drunk_timer_ms_like_cpp(), 9_000);
        assert_eq!(player.advance_drunk_timer_like_cpp(1), Some(49));
        assert_eq!(player.drunk_timer_ms_like_cpp(), 0);
    }

    #[test]
    fn expired_mute_check_requires_positive_timestamp_at_or_before_now() {
        const NOW_U64: u64 = 1_700_000_000;
        const NOW_I64: i64 = 1_700_000_000;
        assert!(!is_account_mute_expired_like_cpp(0, NOW_U64));
        assert!(!is_account_mute_expired_like_cpp(-300, NOW_U64));
        assert!(!is_account_mute_expired_like_cpp(NOW_I64 + 1, NOW_U64));
        assert!(is_account_mute_expired_like_cpp(NOW_I64, NOW_U64));
        assert!(is_account_mute_expired_like_cpp(NOW_I64 - 1, NOW_U64));
    }

    #[test]
    fn recalculate_next_mail_deliver_time_tracks_future_and_delivered_unreads() {
        use wow_constants::mail::{mail_check_mask, mail_state};

        let mails = vec![
            PlayerMailRecord {
                mail_id: 1,
                deliver_time: 900,
                checked_flags: mail_check_mask::MAIL_CHECK_MASK_READ,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 2,
                deliver_time: 1_000,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 3,
                deliver_time: 950,
                state: mail_state::MAIL_STATE_DELETED,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 4,
                deliver_time: 1_050,
                state: mail_state::MAIL_STATE_DELETED,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 5,
                deliver_time: 4_600,
                ..Default::default()
            },
            PlayerMailRecord {
                mail_id: 6,
                deliver_time: 1_600,
                ..Default::default()
            },
        ];

        assert_eq!(
            recalculate_next_mail_deliver_time_like_cpp(&[], 1_000),
            (0, 0)
        );
        assert_eq!(
            recalculate_next_mail_deliver_time_like_cpp(&mails, 1_000),
            (1_600, 1)
        );
        assert_eq!(
            recalculate_next_mail_deliver_time_like_cpp(&mails, 1_600),
            (4_600, 2)
        );
        assert_eq!(
            recalculate_next_mail_deliver_time_like_cpp(&mails, 4_600),
            (0, 3)
        );
    }
}
