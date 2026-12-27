// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `CMSG_BATTLEFIELD_PORT` enter/decline worldport and `CMSG_BATTLEFIELD_LEAVE`
//! return-to-entry-point execution (`BattleGroundHandler.cpp:283-450`,
//! `Battleground.cpp:860-1030`, `Player.cpp:1483-1492`, `L16` / `#48`).

use tracing::warn;
use wow_constants::{DeathState, UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    DELAYED_BG_MOUNT_RESTORE_LIKE_CPP, DELAYED_BG_TAXI_RESTORE_LIKE_CPP, Player,
    PlayerBattlegroundState, capture_battleground_entry_point_like_cpp,
    resolve_battleground_entry_point_for_return_like_cpp,
};
use wow_packet::packets::battleground_status::{
    BattlefieldStatusActive, BattlefieldStatusFailed, BattlefieldStatusNone,
    BattlegroundPlayerJoined, BattlegroundPlayerLeft, PvpMatchInitialize, PvpMatchState,
    bg_join_result,
};
use wow_packet::packets::misc::{BattlefieldLeave, BattlefieldPort};
use wow_packet::{ClientPacket, ServerPacket, WorldPacket};
use wow_world_core::session::connection_identity::{unix_now, unix_now_ms_like_cpp};
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};
use wow_world_entities::{
    PlayerTeleportHostLikeCpp, TELE_TO_NONE_LIKE_CPP, teleport_to_with_options_checked,
};

use crate::battleground_handlers::BattlegroundHandlerHostLikeCpp;
use crate::bg_match_tracker::{
    BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BgTeamLikeCpp, bg_match_register_player_like_cpp,
};
use crate::bg_queue_live::{
    GLOBAL_BG_MATCHMAKER, SPELL_BG_DESERTER_LIKE_CPP, SPELL_GM_FREEZE_LIKE_CPP,
    deliver_bg_realm_packets_like_cpp, make_status_header_like_cpp, make_ticket_like_cpp,
    player_has_bg_aura_like_cpp,
};

/// Canonical WotLK 3.4.3 team start locations (`battleground_template` / `WorldSafeLocs`).
#[must_use]
pub fn bg_team_start_position_like_cpp(map_id: u32, team: BgTeamLikeCpp) -> Position {
    match (map_id as u16, team) {
        (BG_MAP_WARSONG_GULCH_LIKE_CPP, BgTeamLikeCpp::Alliance) => {
            Position::new(1540.423, 1481.325, 351.828, 3.089)
        }
        (BG_MAP_WARSONG_GULCH_LIKE_CPP, BgTeamLikeCpp::Horde) => {
            Position::new(915.367, 1433.778, 345.413, 0.017)
        }
        (BG_MAP_ARATHI_BASIN_LIKE_CPP, BgTeamLikeCpp::Alliance) => {
            Position::new(1314.93, 1311.25, -9.01, 3.80)
        }
        (BG_MAP_ARATHI_BASIN_LIKE_CPP, BgTeamLikeCpp::Horde) => {
            Position::new(685.15, 682.13, -12.91, 0.88)
        }
        (BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BgTeamLikeCpp::Alliance) => {
            Position::new(883.187, -489.375, 96.761, 3.069)
        }
        (BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BgTeamLikeCpp::Horde) => {
            Position::new(-1441.07, -340.53, 101.08, 1.56)
        }
        (BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, BgTeamLikeCpp::Alliance) => {
            Position::new(2523.70, 1596.59, 1269.34, 3.07)
        }
        (BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, BgTeamLikeCpp::Horde) => {
            Position::new(1807.73, 1539.41, 1267.62, 0.03)
        }
        (BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, BgTeamLikeCpp::Alliance) => {
            Position::new(1601.00, -105.18, 8.87, 3.14)
        }
        (BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, BgTeamLikeCpp::Horde) => {
            Position::new(1209.70, -65.16, 70.10, 0.0)
        }
        (BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BgTeamLikeCpp::Alliance) => {
            Position::new(301.21, -833.48, 48.91, 1.57)
        }
        (BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BgTeamLikeCpp::Horde) => {
            Position::new(1263.48, -765.81, 48.91, 4.71)
        }
        // Arenas: Nagrand (559), Blade's Edge (562), Ruins of Lordaeron (572), Dalaran (617), RoV (618)
        (559, BgTeamLikeCpp::Alliance) => Position::new(4092.20, 2872.01, 12.16, 4.55),
        (559, BgTeamLikeCpp::Horde) => Position::new(4023.85, 2970.48, 12.16, 1.40),
        (562, BgTeamLikeCpp::Alliance) => Position::new(6187.01, 224.08, 5.04, 0.90),
        (562, BgTeamLikeCpp::Horde) => Position::new(6289.22, 300.01, 5.04, 4.04),
        (572, BgTeamLikeCpp::Alliance) => Position::new(1285.81, 1603.35, 34.49, 1.57),
        (572, BgTeamLikeCpp::Horde) => Position::new(1285.81, 1731.71, 34.49, 4.71),
        (617, BgTeamLikeCpp::Alliance) => Position::new(1252.08, 764.48, 14.37, 0.30),
        (617, BgTeamLikeCpp::Horde) => Position::new(1333.24, 817.46, 14.37, 3.44),
        (618, BgTeamLikeCpp::Alliance) => Position::new(763.93, -295.36, 28.28, 1.57),
        (618, BgTeamLikeCpp::Horde) => Position::new(763.93, -274.26, 28.28, 4.71),
        _ => Position::new(0.0, 0.0, 0.0, 0.0),
    }
}

fn remove_player_bg_queue_slot_like_cpp(player: &mut Player, slot: u32) {
    let snap = player.battleground_state_like_cpp();
    let inst = snap.battleground_instance_id_like_cpp();
    let remaining: Vec<_> = snap
        .queue_slots_like_cpp()
        .iter()
        .copied()
        .filter(|q| q.slot != slot)
        .collect();
    let mut next = PlayerBattlegroundState::from_represented_parts_like_cpp(
        snap.battleground_type_id_like_cpp(),
        snap.battleground_map_id_like_cpp(),
        snap.battleground_status_like_cpp(),
        remaining,
        snap.arena_team_id_invited_like_cpp(),
    );
    if let Some(inst_id) = inst {
        next.set_battleground_instance_id_like_cpp(inst_id);
    }
    player.gameplay_state_mut().battleground = next;
}

fn broadcast_bg_roster_packet_like_cpp<P: ServerPacket>(
    core: &wow_world_core::session::SessionCore,
    sender_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    packet: &P,
) {
    let bytes = packet.to_bytes();
    for peer in online_who_players_from_core_like_cpp(core) {
        if peer.guid != sender_guid
            && peer.is_in_world
            && peer.map_id == map_id
            && peer.instance_id == instance_id
        {
            let _ = send_online_packet_from_core_like_cpp(core, peer.guid, bytes.clone());
        }
    }
}

fn bg_temp_pet_like_cpp(core: &wow_world_core::session::SessionCore, owner: ObjectGuid, u: bool) {
    let _ = wow_world_entities::pet_temporary_lifecycle::run_temporary_pet_transition_for_owner_from_core_like_cpp(
        core, owner, u,
    );
}

/// Live `CMSG_BATTLEFIELD_PORT` handler (`BattleGroundHandler.cpp:283-420`).
pub(crate) async fn handle_battlefield_port_on_host_like_cpp<S, C>(
    session: &mut S,
    catalogs: &C,
    mut pkt: WorldPacket,
) where
    S: BattlegroundHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    let port = match BattlefieldPort::read(&mut pkt) {
        Ok(port) => port,
        Err(error) => {
            warn!(
                account = session.core().account_id,
                "BattlefieldPort parse failed: {error}"
            );
            return;
        }
    };

    if session.core().player_handle_like_cpp.is_none() {
        let _ = session
            .battleground_handler_cx_like_cpp(catalogs)
            .hub
            .battlefield_port_like_cpp(port.ticket, port.accepted_invite);
        return;
    }

    let Some(player_guid) = session.player_guid() else {
        return;
    };
    let mut accepted_invite = port.accepted_invite;
    let slot_idx = port.ticket.id;

    // Inspect slot under brief lock (no mutation yet).
    let slot_snapshot = {
        let state = GLOBAL_BG_MATCHMAKER
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        state
            .player_slots
            .get(&player_guid)
            .and_then(|list| list.iter().find(|s| s.slot == slot_idx))
            .cloned()
    };
    let Some(slot_info) = slot_snapshot else {
        return;
    };
    if accepted_invite && slot_info.invited_instance_id.is_none() {
        return;
    }

    // C++ `BattleGroundHandler.cpp:349-360`: Deserter blocks BG entry (not arena)
    // and flips `AcceptedInvite = false` to drop the player from the queue.
    if accepted_invite
        && slot_info.queue_type_id.team_size == 0
        && player_has_bg_aura_like_cpp(session.core(), SPELL_BG_DESERTER_LIKE_CPP)
    {
        let failed = BattlefieldStatusFailed {
            ticket: make_ticket_like_cpp(player_guid, slot_idx, slot_info.join_time_secs),
            queue_id: slot_info.packed_queue_id,
            reason: bg_join_result::ERR_GROUP_JOIN_BATTLEGROUND_DESERTERS,
            client_id: player_guid,
        };
        session.core().send_packet_realm(&failed);
        accepted_invite = false;
    }

    if accepted_invite {
        // C++ `BattleGroundHandler.cpp:373`: GM Freeze debuff silently aborts port.
        if player_has_bg_aura_like_cpp(session.core(), SPELL_GM_FREEZE_LIKE_CPP) {
            return;
        }
        let Some(invited_instance_id) = slot_info.invited_instance_id else {
            return;
        };

        let accepted: Result<(BgTeamLikeCpp, BattlefieldStatusActive), &'static str> = {
            let mut state = GLOBAL_BG_MATCHMAKER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            match state
                .matchmaker
                .accept_invite_like_cpp(player_guid, invited_instance_id)
            {
                Ok(team) => {
                    if let Some(slots) = state.player_slots.get_mut(&player_guid)
                        && let Some(slot) = slots.iter_mut().find(|s| s.slot == slot_idx)
                    {
                        slot.active_instance_id = Some(invited_instance_id);
                        slot.assigned_team = Some(team);
                        let active_pkt = BattlefieldStatusActive {
                            hdr: make_status_header_like_cpp(
                                player_guid,
                                slot,
                                invited_instance_id,
                            ),
                            map_id: slot.map_id,
                            shutdown_timer: 0,
                            start_timer: 120_000,
                            arena_faction: u8::from(team == BgTeamLikeCpp::Alliance),
                            left_early: false,
                        };
                        Ok((team, active_pkt))
                    } else {
                        Err("queue slot vanished during accept")
                    }
                }
                Err(err) => Err(err),
            }
        };
        let Ok((assigned_team, active_pkt)) = accepted else {
            return;
        };

        let bg_map_id = slot_info.map_id;
        let bg_type_id = u32::from(slot_info.queue_type_id.battlemaster_list_id);

        // Under brief MapManager lock: capture entry point, resurrect if dead,
        // stop taxi flight, and install active BG state (keeping queue slot until Leave).
        let map_store = session.hub_ref().catalogs.maps.store.clone();
        let captured_entry_point = session
            .core()
            .with_owned_player_mut_like_cpp(|player| {
                let in_bg = player
                    .battleground_state_like_cpp()
                    .in_battleground_like_cpp();
                if !in_bg {
                    let current_map = player.unit().world().map_id();
                    let (is_dungeon, is_bg_or_arena) = map_store
                        .as_deref()
                        .and_then(|s| s.get(current_map).copied())
                        .map_or((false, false), |entry| {
                            (entry.is_dungeon(), entry.is_battleground_or_arena())
                        });
                    if let Some(entry_point) = capture_battleground_entry_point_like_cpp(
                        player,
                        is_dungeon,
                        is_bg_or_arena,
                    ) {
                        player.gameplay_state_mut().bg_entry_point = Some(entry_point);
                    }
                }
                if !player.unit().is_alive() {
                    let max_hp = player.unit().data().max_health.max(1);
                    player.unit_mut().set_death_state(DeathState::Alive);
                    player.unit_mut().set_health(max_hp);
                }
                if player.gameplay_state().taxi.is_in_flight_like_cpp()
                    || !player
                        .gameplay_state()
                        .taxi
                        .destinations_like_cpp()
                        .is_empty()
                {
                    let taxi_flags = (UnitFlags::REMOVE_CLIENT_CONTROL | UnitFlags::ON_TAXI).bits();
                    player.cleanup_after_taxi_flight_like_cpp(taxi_flags);
                }
                player.set_battleground_context_like_cpp(bg_type_id, bg_map_id);
                player.set_battleground_instance_id_like_cpp(invited_instance_id);
                player.set_battleground_status_like_cpp(Some(2));
                player.gameplay_state().bg_entry_point
            })
            .flatten();

        // Persist `character_battleground_data` strictly outside `MapManager` and
        // `GLOBAL_BG_MATCHMAKER` locks (`Player::SaveBattlegroundData`, `Player.cpp:16979-17000`).
        if let (Some(port), Some(ep)) = (
            session.core().directory.bg_data_persistence.clone(),
            captured_entry_point,
        ) {
            let team_id: u16 = if assigned_team == BgTeamLikeCpp::Alliance {
                469
            } else {
                67
            };
            let _ = port
                .save_player_bg_data_like_cpp(wow_persistence::CharacterBgDataPersistRowLikeCpp {
                    guid_low: player_guid.counter() as u64,
                    instance_id: invited_instance_id,
                    team: team_id,
                    join_x: ep.position.x,
                    join_y: ep.position.y,
                    join_z: ep.position.z,
                    join_o: ep.position.orientation,
                    join_map_id: ep.map_id.min(u32::from(u16::MAX)) as u16,
                    taxi_start: ep.taxi_path[0],
                    taxi_end: ep.taxi_path[1],
                    mount_spell: ep.mount_spell,
                    queue_id: slot_info.packed_queue_id,
                })
                .await;
        }

        if crate::is_arena_map_like_cpp(bg_map_id as u16) {
            let is_rated = slot_info.queue_type_id.team_size != 0 && slot_info.queue_type_id.rated;
            let arena_type = slot_info.queue_type_id.team_size;
            let arena_team_id = if is_rated {
                crate::global_arena_team_registry_like_cpp()
                    .lock()
                    .ok()
                    .and_then(|reg| {
                        reg.find_team_id_for_member_and_type_like_cpp(player_guid, arena_type)
                    })
                    .unwrap_or(0)
            } else {
                0
            };
            crate::bg_match_register_arena_player_like_cpp(
                bg_map_id as u16,
                invited_instance_id,
                player_guid,
                assigned_team,
                is_rated,
                arena_type,
                arena_team_id,
            );
        } else {
            bg_match_register_player_like_cpp(
                bg_map_id as u16,
                invited_instance_id,
                player_guid,
                assigned_team,
            );
        }
        session.core().send_packet_realm(&active_pkt);
        session.core().send_packet(&PvpMatchInitialize {
            map_id: bg_map_id,
            state: PvpMatchState::Engaged,
            start_time: unix_now() as i32,
            duration_secs: 0,
            arena_faction: u8::from(assigned_team == BgTeamLikeCpp::Alliance),
            battlemaster_list_id: bg_type_id,
            registered: false,
            affects_rating: slot_info.queue_type_id.team_size != 0 && slot_info.queue_type_id.rated,
            deserter_penalty: None,
        });
        broadcast_bg_roster_packet_like_cpp(
            session.core(),
            player_guid,
            bg_map_id as u16,
            invited_instance_id,
            &BattlegroundPlayerJoined { guid: player_guid },
        );

        let dest = bg_team_start_position_like_cpp(bg_map_id, assigned_team);
        bg_temp_pet_like_cpp(session.core(), player_guid, true);
        let _ =
            teleport_to_with_options_checked(session, bg_map_id, dest, TELE_TO_NONE_LIKE_CPP).await;
        if let Some(init_ws) = crate::bg_world_states::build_bg_init_world_states_packet_like_cpp(
            bg_map_id as u16,
            invited_instance_id,
            0,
            0,
        ) {
            session.core().send_packet(&init_ws);
        }
    } else {
        // Decline / leave queue (`BattleGroundHandler.cpp:414-428`).
        let (none_pkt, tick_deliveries) = {
            let mut state = GLOBAL_BG_MATCHMAKER
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let _ = state
                .matchmaker
                .remove_player_like_cpp(player_guid, slot_info.packed_queue_id);
            if let Some(slots) = state.player_slots.get_mut(&player_guid) {
                slots.retain(|s| s.slot != slot_idx);
            }
            let none = BattlefieldStatusNone {
                ticket: make_ticket_like_cpp(player_guid, slot_idx, slot_info.join_time_secs),
            };
            let deliveries = state.tick_all_queues_like_cpp(unix_now_ms_like_cpp());
            (none, deliveries)
        };
        let _ = session.core().with_owned_player_mut_like_cpp(|player| {
            remove_player_bg_queue_slot_like_cpp(player, slot_idx);
        });
        session.core().send_packet_realm(&none_pkt);
        deliver_bg_realm_packets_like_cpp(session.core(), player_guid, tick_deliveries);
    }
}

/// C++ `BattlegroundTypeId` arena types (`SharedDefines.h:6301-6320`):
/// Nagrand (`4`), Blade's Edge (`5`), All Arenas (`6`), Ruins of Lordaeron (`8`),
/// Dalaran Sewers (`10`), Ring of Valor (`11`), Tol'Viron (`719`).
#[inline]
const fn is_arena_bg_type_id_like_cpp(bg_type_id: u32) -> bool {
    matches!(bg_type_id, 4 | 5 | 6 | 8 | 10 | 11 | 719)
}

async fn execute_battleground_leave_on_host_like_cpp<H>(
    host: &mut H,
    fallback_bg_map_id: u16,
    fallback_bg_instance_id: u32,
) where
    H: PlayerTeleportHostLikeCpp + Send,
{
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    let _ = crate::bg_match_runtime::drop_bg_flags_for_player_from_core_like_cpp(
        host.core(),
        player_guid,
    );
    let (cur_map, cur_inst) = host.core().current_runtime_map_key_like_cpp();
    crate::area_spirit_healer::unqueue_player_from_area_spirit_healer_like_cpp(
        cur_map,
        cur_inst,
        player_guid,
    );
    crate::pvp_handlers::clear_bg_afk_debuffs_on_leave_from_core_like_cpp(
        host.core(),
        cur_map,
        cur_inst,
        player_guid,
    );
    wow_world_core::session::apply_battleground_leave_encounter_cleanup_like_cpp(host.hub_ref());

    let (removed_slot, tick_deliveries) = {
        let mut state = GLOBAL_BG_MATCHMAKER
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let removed = state.player_slots.get_mut(&player_guid).and_then(|slots| {
            let pos = slots.iter().position(|s| s.active_instance_id.is_some())?;
            Some(slots.remove(pos))
        });
        if let Some(ref slot) = removed
            && let Some(inst_id) = slot.active_instance_id
        {
            let _ = state
                .matchmaker
                .mark_player_left_instance_like_cpp(player_guid, inst_id);
        }
        let deliveries = state.tick_all_queues_like_cpp(unix_now_ms_like_cpp());
        (removed, deliveries)
    };

    if let Some(ref slot) = removed_slot {
        if let Some(inst_id) = slot.active_instance_id {
            if let Some(early_leave) =
                crate::bg_match_mark_player_left_like_cpp(slot.map_id as u16, inst_id, player_guid)
            {
                let persist_rows = crate::global_arena_team_registry_like_cpp()
                    .lock()
                    .ok()
                    .and_then(|mut reg| {
                        reg.apply_early_leave_loss_like_cpp(
                            early_leave.loser_team_id,
                            early_leave.opponent_team_id,
                            early_leave.leaver_guid,
                            &early_leave.opponent_participants,
                        )
                    });
                let arena_port = host.core().directory.arena_persistence.clone();
                if let (Some((team_row, member_rows)), Some(port)) = (persist_rows, arena_port) {
                    let _ = port
                        .save_arena_match_stats_like_cpp(team_row, member_rows)
                        .await;
                }
            }
            broadcast_bg_roster_packet_like_cpp(
                host.core(),
                player_guid,
                slot.map_id as u16,
                inst_id,
                &BattlegroundPlayerLeft { guid: player_guid },
            );
        }
        host.core().send_packet_realm(&BattlefieldStatusNone {
            ticket: make_ticket_like_cpp(player_guid, slot.slot, slot.join_time_secs),
        });
    } else if fallback_bg_instance_id != 0 || cur_inst != 0 {
        let eff_map = if fallback_bg_map_id == 0 {
            cur_map
        } else {
            fallback_bg_map_id
        };
        let eff_inst = if fallback_bg_instance_id == 0 {
            cur_inst
        } else {
            fallback_bg_instance_id
        };
        let _ = crate::bg_match_mark_player_left_like_cpp(eff_map, eff_inst, player_guid);
        broadcast_bg_roster_packet_like_cpp(
            host.core(),
            player_guid,
            eff_map,
            eff_inst,
            &BattlegroundPlayerLeft { guid: player_guid },
        );
    }
    deliver_bg_realm_packets_like_cpp(host.core(), player_guid, tick_deliveries);

    // Clear canonical BG state, schedule delayed mount/taxi restore, and capture return point.
    let return_loc = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            if let Some(ref slot) = removed_slot {
                remove_player_bg_queue_slot_like_cpp(player, slot.slot);
            }
            player.set_battleground_context_like_cpp(0, 0);
            player.set_battleground_instance_id_like_cpp(0);
            player.set_battleground_status_like_cpp(None);
            let ret = resolve_battleground_entry_point_for_return_like_cpp(player);
            if ret.is_some() {
                player.gameplay_state_mut().delayed_operations |=
                    DELAYED_BG_MOUNT_RESTORE_LIKE_CPP | DELAYED_BG_TAXI_RESTORE_LIKE_CPP;
            }
            ret
        })
        .flatten();

    if let Some(ret) = return_loc {
        let ok =
            teleport_to_with_options_checked(host, ret.map_id, ret.position, TELE_TO_NONE_LIKE_CPP)
                .await;
        if ok {
            bg_temp_pet_like_cpp(host.core(), player_guid, false);
        } else {
            host.core()
                .player_group_owner_access_like_cpp()
                .clear_delayed_bg_restore_operations_like_cpp();
        }
    }

    // Clear durable `character_battleground_data` row strictly outside locks
    // (`Battleground::RemovePlayerAtLeave`, `Battleground.cpp:932-934`).
    if let Some(port) = host.core().directory.bg_data_persistence.clone() {
        let _ = port
            .delete_player_bg_data_like_cpp(player_guid.counter() as u64)
            .await;
    }
}

/// C++ `Player::ToggleAFK` (`Player.cpp:1209-1210`): remove a non-GM AFK player from
/// a non-arena battleground (`!IsGameMaster() && isAFK() && InBattleground() && !InArena()`).
pub async fn leave_battleground_for_afk_like_cpp<H>(host: &mut H) -> bool
where
    H: PlayerTeleportHostLikeCpp + Send,
{
    let Some((bg_map_id, bg_inst_id)) = host
        .core()
        .with_owned_player_like_cpp(|player| {
            if player.is_game_master_like_cpp() || !player.is_afk_like_cpp() {
                return None;
            }
            let bg = player.battleground_state_like_cpp();
            let inst_id = bg.battleground_instance_id_like_cpp().unwrap_or(0);
            let type_id = bg.battleground_type_id_like_cpp().unwrap_or(0);
            let bg_map_id = bg.battleground_map_id_like_cpp().unwrap_or(0) as u16;
            let cur_map_id = player.unit().world().map_id() as u16;
            let in_bg = inst_id != 0 || type_id != 0;
            let in_arena = is_arena_bg_type_id_like_cpp(type_id)
                || crate::is_arena_map_like_cpp(cur_map_id)
                || crate::is_arena_map_like_cpp(bg_map_id);
            if !in_bg || in_arena {
                return None;
            }
            let effective_map = if bg_map_id == 0 {
                cur_map_id
            } else {
                bg_map_id
            };
            Some((effective_map, inst_id))
        })
        .flatten()
    else {
        return false;
    };

    execute_battleground_leave_on_host_like_cpp(host, bg_map_id, bg_inst_id).await;
    true
}

/// Live `CMSG_BATTLEFIELD_LEAVE` handler (`BattleGroundHandler.cpp:430-450`,
/// `Battleground.cpp:864-935`, `Player::TeleportToBGEntryPoint`).
pub(crate) async fn handle_battlefield_leave_on_host_like_cpp<S, C>(
    session: &mut S,
    catalogs: &C,
    mut pkt: WorldPacket,
) where
    S: BattlegroundHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    if session.core().player_handle_like_cpp.is_none() {
        session
            .battleground_handler_cx_like_cpp(catalogs)
            .handle_battlefield_leave(pkt)
            .await;
        return;
    }

    if let Err(error) = BattlefieldLeave::read(&mut pkt) {
        warn!(
            account = session.core().account_id,
            "BattlefieldLeave parse failed: {error}"
        );
        return;
    }

    let in_bg = session
        .hub_ref()
        .player_in_represented_battleground_like_cpp();
    if session.hub_ref().resolved_in_combat_like_cpp() != Some(false)
        && in_bg
        && !session
            .hub_ref()
            .represented_battleground_status_is_wait_leave_like_cpp()
    {
        return;
    }
    if !in_bg {
        return;
    }

    execute_battleground_leave_on_host_like_cpp(session, 0, 0).await;
}

#[cfg(test)]
mod tests {
    use super::is_arena_bg_type_id_like_cpp;

    #[test]
    fn arena_bg_type_id_classification_matches_cpp_shared_defines() {
        for arena_id in [4, 5, 6, 8, 10, 11, 719] {
            assert!(is_arena_bg_type_id_like_cpp(arena_id));
        }
        for bg_id in [0, 1, 2, 3, 7, 9, 30, 32] {
            assert!(!is_arena_bg_type_id_like_cpp(bg_id));
        }
    }
}
