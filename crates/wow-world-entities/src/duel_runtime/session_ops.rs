// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SessionCore duel completion, criteria delivery, and per-tick `UpdateDuelFlag` /
//! `CheckDuelDistance` operations (Wave P2.202 / `#48`).

use super::*;

/// Award `CriteriaType::WinDuel` (`76`) and `CriteriaType::LoseDuel` (`77`) (`Player.cpp:7589-7590`)
/// strictly outside `MapManager` locks.
pub fn award_duel_won_criteria_from_core_like_cpp(
    core: &SessionCore,
    winner_guid: ObjectGuid,
    loser_guid: ObjectGuid,
) {
    let Some(catalog) = core.directory.criteria_tree_catalog.as_ref() else {
        return;
    };
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let offset = core.account_state.timezone_offset_minutes;
    let packed_date = wow_core::pack_session_wow_time(now_secs as i64, offset);
    let realm = core.virtual_realm_address();
    let local_guid = core.player_guid();

    for (target_guid, ctype) in [
        (winner_guid, CriteriaTypeLikeCpp::WinDuel),
        (loser_guid, CriteriaTypeLikeCpp::LoseDuel),
    ] {
        if target_guid.is_empty() {
            continue;
        }
        let outcome = core
            .mutate_canonical_player_by_guid_like_cpp(target_guid, |player| {
                if player.is_game_master_like_cpp() {
                    return Default::default();
                }
                let is_alliance = matches!(
                    player.unit().data().race,
                    1 | 3 | 4 | 7 | 11 | 22 | 25 | 29 | 30 | 32 | 34 | 37 | 52
                );
                catalog.evaluate_event_on_player_like_cpp(
                    player,
                    ctype,
                    0,
                    1,
                    CriteriaProgressModeLikeCpp::Accumulate,
                    is_alliance,
                    now_secs,
                )
            })
            .unwrap_or_default();

        for &(criteria_id, quantity) in &outcome.criteria_updated {
            let pkt = CriteriaUpdate(AchievementProgress {
                id: criteria_id,
                player: target_guid,
                quantity,
                packed_date,
            });
            if local_guid == Some(target_guid) {
                core.send_packet(&pkt);
            } else {
                let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                    core,
                    target_guid,
                    pkt.to_bytes(),
                );
            }
        }
        for &achievement_id in &outcome.achievements_earned {
            let pkt = AchievementEarned(EarnedAchievement {
                id: achievement_id,
                packed_date,
                owner: target_guid,
                realm,
            });
            if local_guid == Some(target_guid) {
                core.send_packet(&pkt);
            } else {
                let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                    core,
                    target_guid,
                    pkt.to_bytes(),
                );
            }
        }
    }
}

/// Complete a player's active duel from `SessionCore` (`Player::DuelComplete`), delivering
/// all packets and `WinDuel`/`LoseDuel` criteria strictly outside `MapManager` locks.
pub fn complete_player_duel_from_core_like_cpp(
    core: &SessionCore,
    loser_guid: ObjectGuid,
    complete_type: PlayerDuelCompleteTypeLikeCpp,
    cast_beg_spell: bool,
) -> DuelCompleteOutcomeLikeCpp {
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return DuelCompleteOutcomeLikeCpp::default();
    };
    let realm = core.virtual_realm_address();
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return DuelCompleteOutcomeLikeCpp::default();
        };
        let mut out = DuelCompleteOutcomeLikeCpp::default();
        guard.do_for_all_maps_mut(|managed| {
            if out.completed {
                return;
            }
            if managed
                .map()
                .get_typed_player(loser_guid)
                .and_then(|p| p.duel_info_like_cpp())
                .is_some()
            {
                let map_id = managed.map_id() as u16;
                out = complete_player_duel_on_map_like_cpp(
                    managed.map_mut(),
                    map_id,
                    loser_guid,
                    complete_type,
                    realm,
                    cast_beg_spell,
                );
            }
        });
        out
    };

    if outcome.completed {
        if !outcome.packets.is_empty() {
            let wrapper = crate::charm_possess_runtime::CharmTransitionOutcomeLikeCpp {
                packets: outcome.packets.clone(),
                threat_clear_creatures: Vec::new(),
                ..Default::default()
            };
            deliver_charm_transition_packets_from_core_like_cpp(core, &wrapper);
        }
        if outcome.complete_type == Some(PlayerDuelCompleteTypeLikeCpp::Won) {
            award_duel_won_criteria_from_core_like_cpp(
                core,
                outcome.winner_guid,
                outcome.loser_guid,
            );
        }
    }
    outcome
}

/// If a melee swing flagged `victim_guid` with `pending_melee_knockout`, finalize the duel
/// immediately (`DUEL_WON` with beg `7267` + victory `52852` + criteria + arbiter cleanup).
pub fn complete_pending_melee_duel_knockout_from_core_like_cpp(
    core: &SessionCore,
    victim_guid: ObjectGuid,
) -> DuelCompleteOutcomeLikeCpp {
    let pending = core
        .mutate_canonical_player_by_guid_like_cpp(victim_guid, |player| {
            player
                .duel_runtime_like_cpp()
                .is_some_and(|rt| rt.pending_melee_knockout)
        })
        .unwrap_or(false);
    if !pending {
        return DuelCompleteOutcomeLikeCpp::default();
    }
    complete_player_duel_from_core_like_cpp(
        core,
        victim_guid,
        PlayerDuelCompleteTypeLikeCpp::Won,
        true,
    )
}

/// Per-tick C++ `Player::UpdateDuelFlag` (`Player.cpp:20825-20837`) +
/// `Player::CheckDuelDistance` (`Player.cpp:7493-7523`) + deferred melee knockout pickup.
pub fn tick_player_duel_from_core_like_cpp(
    core: &SessionCore,
    now_secs: u64,
) -> DuelTickOutcomeLikeCpp {
    let Some(player_guid) = core.player_guid() else {
        return DuelTickOutcomeLikeCpp::default();
    };
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return DuelTickOutcomeLikeCpp::default();
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return DuelTickOutcomeLikeCpp::default();
    };
    let realm = core.virtual_realm_address();

    let mut tick_outcome = DuelTickOutcomeLikeCpp::default();
    let mut packets: Vec<PendingControlPacketLikeCpp> = Vec::new();

    {
        let Ok(mut guard) = manager.lock() else {
            return tick_outcome;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return tick_outcome;
        };
        let map_id = managed.map_id() as u16;
        let map = managed.map_mut();

        let Some((duel, runtime, arbiter_guid, player_pos)) = map
            .get_typed_player(player_guid)
            .and_then(|p| {
                let duel = p.duel_info_like_cpp()?;
                Some((
                    duel,
                    p.duel_runtime_like_cpp(),
                    p.duel_arbiter_like_cpp(),
                    p.unit().world().position(),
                ))
            })
        else {
            return tick_outcome;
        };

        if runtime.is_some_and(|rt| rt.pending_melee_knockout) {
            let completed = complete_player_duel_on_map_like_cpp(
                map,
                map_id,
                player_guid,
                PlayerDuelCompleteTypeLikeCpp::Won,
                realm,
                true,
            );
            packets.extend(completed.packets.clone());
            tick_outcome.completed = Some(completed);
        } else {
            match duel.state {
                PlayerDuelStateLikeCpp::Countdown => {
                    let start_time = runtime.map_or(0, |rt| rt.start_time_secs);
                    if start_time > 0 && now_secs >= start_time {
                        let opponent_guid = duel.opponent;
                        let initiator = runtime
                            .map(|rt| rt.initiator)
                            .filter(|g| !g.is_empty())
                            .unwrap_or(player_guid);
                        let (team1_guid, team2_guid) = if initiator == opponent_guid {
                            (opponent_guid, player_guid)
                        } else {
                            (player_guid, opponent_guid)
                        };
                        let started_at = Instant::now();
                        for (guid, opp, team) in [
                            (team1_guid, team2_guid, 1_u32),
                            (team2_guid, team1_guid, 2_u32),
                        ] {
                            if let Some(p) = map.get_typed_player_mut(guid) {
                                p.set_duel_team_like_cpp(team);
                                p.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
                                    opponent: opp,
                                    state: PlayerDuelStateLikeCpp::InProgress,
                                }));
                                if let Some(mut rt) = p.duel_runtime_like_cpp() {
                                    rt.start_instant = Some(started_at);
                                    p.set_duel_runtime_like_cpp(Some(rt));
                                }
                            }
                        }
                        let observers = collect_duel_recipients_on_map_like_cpp(
                            map,
                            team1_guid,
                            team2_guid,
                        );
                        for (guid, team) in [(team1_guid, 1_u32), (team2_guid, 2_u32)] {
                            let bytes = build_duel_fields_values_update_bytes_like_cpp(
                                guid,
                                map_id,
                                None,
                                Some(team),
                            );
                            enqueue_instance_packet_to_recipients(&mut packets, &observers, bytes);
                        }
                        tick_outcome.started_in_progress = true;
                    }
                }
                PlayerDuelStateLikeCpp::InProgress => {
                    if let Some(flag_guid) = arbiter_guid
                        && let Some(go_pos) = map
                            .get_typed_game_object(flag_guid)
                            .map(|go| go.world().position())
                    {
                        let dist = player_pos.distance(&go_pos);
                        let oob_deadline = runtime.and_then(|rt| rt.out_of_bounds_time_secs);
                        match oob_deadline {
                            None => {
                                if dist > DUEL_OUT_OF_BOUNDS_DISTANCE_LIKE_CPP {
                                    let deadline = now_secs
                                        .saturating_add(DUEL_OUT_OF_BOUNDS_TIMEOUT_SECS_LIKE_CPP);
                                    if let Some(p) = map.get_typed_player_mut(player_guid) {
                                        let mut rt = p.duel_runtime_like_cpp().unwrap_or(
                                            PlayerDuelRuntimeLikeCpp {
                                                initiator: player_guid,
                                                start_time_secs: now_secs,
                                                start_instant: None,
                                                out_of_bounds_time_secs: None,
                                                is_mounted: false,
                                                to_the_death: false,
                                                pending_melee_knockout: false,
                                            },
                                        );
                                        rt.out_of_bounds_time_secs = Some(deadline);
                                        p.set_duel_runtime_like_cpp(Some(rt));
                                    }
                                    packets.push(PendingControlPacketLikeCpp {
                                        recipient_guid: player_guid,
                                        realm_connection: false,
                                        bytes: DuelOutOfBounds.to_bytes(),
                                    });
                                    tick_outcome.went_out_of_bounds = true;
                                }
                            }
                            Some(deadline) => {
                                if dist <= DUEL_IN_BOUNDS_DISTANCE_LIKE_CPP {
                                    if let Some(p) = map.get_typed_player_mut(player_guid)
                                        && let Some(mut rt) = p.duel_runtime_like_cpp()
                                    {
                                        rt.out_of_bounds_time_secs = None;
                                        p.set_duel_runtime_like_cpp(Some(rt));
                                    }
                                    packets.push(PendingControlPacketLikeCpp {
                                        recipient_guid: player_guid,
                                        realm_connection: false,
                                        bytes: DuelInBounds.to_bytes(),
                                    });
                                    tick_outcome.returned_in_bounds = true;
                                } else if now_secs >= deadline {
                                    let completed = complete_player_duel_on_map_like_cpp(
                                        map,
                                        map_id,
                                        player_guid,
                                        PlayerDuelCompleteTypeLikeCpp::Fled,
                                        realm,
                                        false,
                                    );
                                    packets.extend(completed.packets.clone());
                                    tick_outcome.completed = Some(completed);
                                }
                            }
                        }
                    }
                }
                PlayerDuelStateLikeCpp::Challenged | PlayerDuelStateLikeCpp::Completed => {}
            }
        }
    }

    if !packets.is_empty() {
        let wrapper = crate::charm_possess_runtime::CharmTransitionOutcomeLikeCpp {
            packets,
            threat_clear_creatures: Vec::new(),
            ..Default::default()
        };
        deliver_charm_transition_packets_from_core_like_cpp(core, &wrapper);
    }
    if let Some(completed) = tick_outcome.completed.as_ref()
        && completed.complete_type == Some(PlayerDuelCompleteTypeLikeCpp::Won)
    {
        award_duel_won_criteria_from_core_like_cpp(
            core,
            completed.winner_guid,
            completed.loser_guid,
        );
    }
    tick_outcome
}
