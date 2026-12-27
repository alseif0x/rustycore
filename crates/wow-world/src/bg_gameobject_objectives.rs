// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.203 live `CMSG_GAME_OBJ_USE` routing into Battleground
//! interactive objective engines (`Battleground{WS,AB,EY,AV,SA,IC}.cpp`, `L16` / `#48`).
//!
//! Preserves 100% of represented `wow-world-spell` / `wow-world-entities` GameObject
//! use behavior while additionally driving live `BG_MATCH_REGISTRY` state transitions,
//! carrier flag auras (`23333`, `23335`, `34976`), AFK Idle (`43680`) activity reset,
//! and `SMSG_UPDATE_WORLD_STATE` broadcasts to Battleground participants strictly
//! outside `MapManager` and `BG_MATCH_REGISTRY` locks.

use wow_constants::Team;
use wow_core::{ObjectGuid, Position};
use wow_packet::WorldPacket;
use wow_world_core::session::player_team_for_race_cpp;
use wow_world_instances::{
    AvNodeLikeCpp, BG_EY_SPELL_NETHERSTORM_FLAG_LIKE_CPP, BG_MAP_ALTERAC_VALLEY_LIKE_CPP,
    BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BG_WS_SPELL_SILVERWING_FLAG_LIKE_CPP,
    BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP, BgTeamLikeCpp, GO_SA_TITAN_RELIC_LIKE_CPP, IocNodeLikeCpp,
    SotaGraveyardLikeCpp, apply_simple_player_aura_like_cpp, bg_runtime_ab_interact_node_like_cpp,
    bg_runtime_av_interact_node_like_cpp, bg_runtime_ey_capture_flag_like_cpp,
    bg_runtime_ey_pickup_flag_like_cpp, bg_runtime_ey_set_tower_owner_like_cpp,
    bg_runtime_ioc_interact_node_like_cpp, bg_runtime_sota_activate_titan_relic_like_cpp,
    bg_runtime_sota_capture_graveyard_like_cpp, bg_runtime_wsg_capture_flag_like_cpp,
    bg_runtime_wsg_interact_flag_like_cpp, bg_world_states_snapshot_like_cpp,
    broadcast_bg_world_state_updates_from_core_like_cpp, clear_bg_afk_idle_from_core_like_cpp,
    diff_bg_world_states_like_cpp, is_non_arena_battleground_map_like_cpp,
    remove_simple_player_aura_like_cpp,
};

use crate::session::{SessionHandlerCatalogsLikeCpp, WorldSession};

/// Canonical Alterac Valley node coordinates (`BattlegroundAV.h::BG_AV_ObjectPos`) used to
/// resolve shared AV banner GameObject entries (`178925`, `178943`, etc.) to their exact node.
const AV_NODE_COORDS_LIKE_CPP: [(AvNodeLikeCpp, f32, f32); 15] = [
    (AvNodeLikeCpp::FirstAidStation, 667.8, -374.0),
    (AvNodeLikeCpp::StormpikeGrave, 669.0, -294.0),
    (AvNodeLikeCpp::StoneheartGrave, 73.0, -497.0),
    (AvNodeLikeCpp::SnowfallGrave, -206.0, -108.0),
    (AvNodeLikeCpp::IcebloodGrave, -531.0, -405.0),
    (AvNodeLikeCpp::FrostwolfGrave, -1088.0, -346.0),
    (AvNodeLikeCpp::FrostwolfHut, -1499.0, -333.0),
    (AvNodeLikeCpp::DunbaldarSouth, 562.0, -264.0),
    (AvNodeLikeCpp::DunbaldarNorth, 675.0, -143.0),
    (AvNodeLikeCpp::IcewingBunker, 200.0, -365.0),
    (AvNodeLikeCpp::StoneheartBunker, -148.0, -455.0),
    (AvNodeLikeCpp::IcebloodTower, -571.0, -265.0),
    (AvNodeLikeCpp::TowerPoint, -771.0, -372.0),
    (AvNodeLikeCpp::FrostwolfEastTower, -1356.0, -296.0),
    (AvNodeLikeCpp::FrostwolfWestTower, -1363.0, -327.0),
];

/// Canonical Arathi Basin node coordinates used as fallback for classic banner entries.
const AB_NODE_COORDS_LIKE_CPP: [(usize, f32, f32); 5] = [
    (0, 1166.78, 1200.13), // Stables
    (1, 977.01, 1046.61),  // Blacksmith
    (2, 806.18, 874.27),   // Farm
    (3, 856.14, 1148.90),  // Lumber Mill
    (4, 1146.92, 848.18),  // Gold Mine
];

fn nearest_av_node_like_cpp(pos: Position) -> AvNodeLikeCpp {
    let mut best = AvNodeLikeCpp::SnowfallGrave;
    let mut best_dist_sq = f32::MAX;
    for &(node, x, y) in &AV_NODE_COORDS_LIKE_CPP {
        let dx = pos.x - x;
        let dy = pos.y - y;
        let d2 = dx * dx + dy * dy;
        if d2 < best_dist_sq {
            best_dist_sq = d2;
            best = node;
        }
    }
    best
}

fn resolve_ab_node_index_like_cpp(entry: u32, pos: Position) -> Option<usize> {
    match entry {
        // 3.4.3 & classic Stables/Blacksmith/Farm/LumberMill/GoldMine banner/capture-point entries
        227_420 | 180_087 => Some(0),
        227_522 | 180_088 => Some(1),
        227_536 | 180_089 => Some(2),
        227_544 | 180_090 => Some(3),
        227_538 | 180_091 => Some(4),
        // Classic AB dynamic banners (neutral/ally/horde/contested) resolved by nearest node
        180_058..=180_061 | 180_076..=180_086 => {
            let mut best = 0usize;
            let mut best_d2 = f32::MAX;
            for &(idx, x, y) in &AB_NODE_COORDS_LIKE_CPP {
                let d2 = (pos.x - x) * (pos.x - x) + (pos.y - y) * (pos.y - y);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = idx;
                }
            }
            Some(best)
        }
        _ => None,
    }
}

fn resolve_ioc_node_like_cpp(entry: u32) -> Option<IocNodeLikeCpp> {
    match entry {
        195_343 | 195_339 | 195_340 | 195_341 | 195_342 => Some(IocNodeLikeCpp::Refinery),
        195_338 | 195_334 | 195_335 | 195_336 | 195_337 => Some(IocNodeLikeCpp::Quarry),
        195_157 | 195_153 | 195_154 | 195_155 | 195_156 => Some(IocNodeLikeCpp::Docks),
        195_158 | 195_130 | 195_145 | 195_132 | 195_144 => Some(IocNodeLikeCpp::Hangar),
        195_133 | 195_149 | 195_150 | 195_151 | 195_152 => Some(IocNodeLikeCpp::Workshop),
        195_396 | 195_397 | 195_398 | 195_399 => Some(IocNodeLikeCpp::GraveyardAlliance),
        195_391 | 195_392 | 195_393 | 195_394 => Some(IocNodeLikeCpp::GraveyardHorde),
        _ => None,
    }
}

fn resolve_player_bg_team_like_cpp(
    session: &WorldSession,
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
) -> Option<BgTeamLikeCpp> {
    let score = wow_world_instances::bg_match_player_score_snapshot_like_cpp(
        map_id,
        instance_id,
        player_guid,
    );
    if let Some(team) = score.team {
        return Some(team);
    }
    let race = session
        .core
        .with_owned_player_like_cpp(|p| p.unit().data().race)?;
    match player_team_for_race_cpp(race) {
        Team::Alliance => Some(BgTeamLikeCpp::Alliance),
        Team::Horde => Some(BgTeamLikeCpp::Horde),
        Team::Other => None,
    }
}

/// Live `CMSG_GAME_OBJ_USE` entrypoint for `WorldSession` combining spell execution with
/// live Battleground objective routing (`Battleground{WS,AB,EY,AV,SA,IC}.cpp`).
pub(crate) async fn handle_game_obj_use_with_bg_objectives_like_cpp(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    pkt: WorldPacket,
) {
    // Peek GameObject GUID and capture its entry/position BEFORE `handle_game_obj_use`
    // runs (FlagDrop objects may be deleted during interaction).
    let pre_go_info: Option<(u16, u32, ObjectGuid, u32, Position)> = {
        let mut peek = pkt.clone();
        peek.read_packed_guid()
            .ok()
            .filter(ObjectGuid::is_game_object)
            .and_then(|go_guid| {
                let (map_id, instance_id) = session.core.current_runtime_map_key_like_cpp();
                if !is_non_arena_battleground_map_like_cpp(map_id) {
                    return None;
                }
                let manager = session.core.canonical_map_manager.as_ref()?;
                let guard = manager.lock().ok()?;
                let entry = guard.find_map(u32::from(map_id), instance_id)?;
                let go = entry.map().get_typed_game_object(go_guid)?;
                Some((
                    map_id,
                    instance_id,
                    go_guid,
                    go.world().object().entry(),
                    go.world().position(),
                ))
            })
    };

    wow_world_spell::handle_game_obj_use_with_spell_execution_like_cpp(
        session,
        catalogs.object_mgr.as_ref(),
        catalogs.creature_spawns.as_ref(),
        catalogs.id_generators.item.as_ref(),
        catalogs.item_valuation.as_ref(),
        pkt,
    )
    .await;

    let Some((map_id, instance_id, _go_guid, go_entry, go_pos)) = pre_go_info else {
        return;
    };
    let Some(player_guid) = session.core.player_guid() else {
        return;
    };
    let player_alive = session
        .core
        .with_owned_player_like_cpp(|p| p.unit().is_alive())
        .unwrap_or(false);
    if !player_alive {
        return;
    }
    let Some(player_team) =
        resolve_player_bg_team_like_cpp(session, map_id, instance_id, player_guid)
    else {
        return;
    };

    let prev_ws = bg_world_states_snapshot_like_cpp(map_id, instance_id);
    let mut add_aura: Option<i32> = None;
    let mut remove_aura: Option<i32> = None;
    let mut interacted = false;

    match map_id {
        BG_MAP_WARSONG_GULCH_LIKE_CPP => match go_entry {
            // Alliance flag stand (`179830` classic / `227741` 3.4.3): Alliance captures carried Horde flag;
            // Horde picks up Alliance flag.
            179_830 | 227_741 => {
                if player_team == BgTeamLikeCpp::Alliance
                    && bg_runtime_wsg_capture_flag_like_cpp(instance_id, player_guid, player_team)
                {
                    remove_aura = Some(BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP as i32);
                    interacted = true;
                } else if let Ok(spell_opt) = bg_runtime_wsg_interact_flag_like_cpp(
                    instance_id,
                    player_guid,
                    player_team,
                    BgTeamLikeCpp::Alliance,
                ) {
                    add_aura = spell_opt.map(|s| s as i32);
                    interacted = true;
                }
            }
            // Horde flag stand (`179831` classic / `227740` 3.4.3): Horde captures carried Alliance flag;
            // Alliance picks up Horde flag.
            179_831 | 227_740 => {
                if player_team == BgTeamLikeCpp::Horde
                    && bg_runtime_wsg_capture_flag_like_cpp(instance_id, player_guid, player_team)
                {
                    remove_aura = Some(BG_WS_SPELL_SILVERWING_FLAG_LIKE_CPP as i32);
                    interacted = true;
                } else if let Ok(spell_opt) = bg_runtime_wsg_interact_flag_like_cpp(
                    instance_id,
                    player_guid,
                    player_team,
                    BgTeamLikeCpp::Horde,
                ) {
                    add_aura = spell_opt.map(|s| s as i32);
                    interacted = true;
                }
            }
            // Dropped Alliance flag (`179785`): Alliance returns to base; Horde picks up.
            179_785 => {
                if let Ok(spell_opt) = bg_runtime_wsg_interact_flag_like_cpp(
                    instance_id,
                    player_guid,
                    player_team,
                    BgTeamLikeCpp::Alliance,
                ) {
                    add_aura = spell_opt.map(|s| s as i32);
                    interacted = true;
                }
            }
            // Dropped Horde flag (`179786`): Horde returns to base; Alliance picks up.
            179_786 => {
                if let Ok(spell_opt) = bg_runtime_wsg_interact_flag_like_cpp(
                    instance_id,
                    player_guid,
                    player_team,
                    BgTeamLikeCpp::Horde,
                ) {
                    add_aura = spell_opt.map(|s| s as i32);
                    interacted = true;
                }
            }
            _ => {}
        },
        BG_MAP_ARATHI_BASIN_LIKE_CPP => {
            if let Some(node_idx) = resolve_ab_node_index_like_cpp(go_entry, go_pos) {
                interacted = bg_runtime_ab_interact_node_like_cpp(
                    instance_id,
                    node_idx,
                    player_guid,
                    player_team,
                );
            }
        }
        BG_MAP_EYE_OF_THE_STORM_LIKE_CPP => match go_entry {
            // Neutral Netherstorm Flag (`184141`, `184142`, `208977`)
            184_141 | 184_142 | 208_977 => {
                if bg_runtime_ey_pickup_flag_like_cpp(instance_id, player_guid, player_team) {
                    add_aura = Some(BG_EY_SPELL_NETHERSTORM_FLAG_LIKE_CPP as i32);
                    interacted = true;
                }
            }
            // Tower capture points (`184081=FelReaver(0)`, `184080=BloodElf(1)`,
            // `184083=DraeneiRuins(2)`, `184082=MageTower(3)`)
            184_080..=184_083 => {
                let tower_idx = match go_entry {
                    184_081 => 0,
                    184_080 => 1,
                    184_083 => 2,
                    _ => 3,
                };
                if bg_runtime_ey_capture_flag_like_cpp(instance_id, tower_idx, player_guid)
                    .is_some()
                {
                    remove_aura = Some(BG_EY_SPELL_NETHERSTORM_FLAG_LIKE_CPP as i32);
                    interacted = true;
                } else {
                    interacted = bg_runtime_ey_set_tower_owner_like_cpp(
                        instance_id,
                        tower_idx,
                        Some(player_team),
                    );
                }
            }
            _ => {}
        },
        BG_MAP_ALTERAC_VALLEY_LIKE_CPP => {
            if matches!(
                go_entry,
                178_925
                    | 178_943
                    | 178_940
                    | 179_435
                    | 178_365
                    | 178_364
                    | 179_286
                    | 179_287
                    | 180_418
            ) {
                let node = nearest_av_node_like_cpp(go_pos);
                interacted = bg_runtime_av_interact_node_like_cpp(
                    instance_id,
                    node,
                    player_guid,
                    player_team,
                );
            }
        }
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP => match go_entry {
            191_305 | 191_306 => {
                interacted = bg_runtime_sota_capture_graveyard_like_cpp(
                    instance_id,
                    SotaGraveyardLikeCpp::RightEast,
                    player_team,
                );
            }
            191_307 | 191_308 => {
                interacted = bg_runtime_sota_capture_graveyard_like_cpp(
                    instance_id,
                    SotaGraveyardLikeCpp::LeftWest,
                    player_team,
                );
            }
            191_309 | 191_310 => {
                interacted = bg_runtime_sota_capture_graveyard_like_cpp(
                    instance_id,
                    SotaGraveyardLikeCpp::Central,
                    player_team,
                );
            }
            entry if entry == GO_SA_TITAN_RELIC_LIKE_CPP => {
                interacted =
                    bg_runtime_sota_activate_titan_relic_like_cpp(instance_id, player_team).is_ok();
            }
            _ => {}
        },
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP => {
            if let Some(node) = resolve_ioc_node_like_cpp(go_entry) {
                interacted = bg_runtime_ioc_interact_node_like_cpp(
                    instance_id,
                    node,
                    player_guid,
                    player_team,
                );
            }
        }
        _ => {}
    }

    if !interacted {
        return;
    }

    // Apply/remove carrier flag aura strictly outside `BG_MATCH_REGISTRY`.
    let aura_packets: Vec<Vec<u8>> = session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            let mut pkts = Vec::new();
            if let Some(rem) = remove_aura
                && let Some(bytes) = remove_simple_player_aura_like_cpp(player, rem)
            {
                pkts.push(bytes);
            }
            if let Some(add) = add_aura {
                pkts.push(apply_simple_player_aura_like_cpp(
                    player,
                    add,
                    player_guid,
                    -1,
                    true,
                ));
            }
            pkts
        })
        .unwrap_or_default();
    for bytes in aura_packets {
        session.core.send_raw_packet(&bytes);
    }

    // Active objective participation clears BG Idle (`43680`) warning debuff.
    let _ = clear_bg_afk_idle_from_core_like_cpp(&session.core, player_guid);

    // Broadcast WorldState deltas to all participants on this Battleground map.
    let next_ws = bg_world_states_snapshot_like_cpp(map_id, instance_id);
    let deltas = diff_bg_world_states_like_cpp(&prev_ws, &next_ws);
    broadcast_bg_world_state_updates_from_core_like_cpp(
        &session.core,
        map_id,
        instance_id,
        &deltas,
    );
}
