// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.146 end-to-end integration tests (`L16` / `L18` / `#48`):
//! 1. Live rated 2v2 Arena death-elimination completion:
//!    - `bg_match_register_arena_player_like_cpp` + `bg_match_record_kill_like_cpp` triggers
//!      `Arena::CheckWinConditions` -> `WaitLeave`.
//!    - `Arena::EndBattleground` updates Elo/MMR on both teams, asynchronously persists both
//!      teams through `ArenaTeamPersistencePortLikeCpp::save_arena_match_stats_like_cpp`,
//!      broadcasts `SMSG_ARENA_TEAM_STATS` (`0x2764`, `CONNECTION_TYPE_REALM`) to ALL online
//!      team members (including bench teammate outside the Arena), sends `SMSG_PVP_LOG_DATA`
//!      (`0x2934`, `CONNECTION_TYPE_REALM`) with `Ratings` and per-player rating/MMR deltas,
//!      sends `SMSG_PLAY_SOUND` (`8455`), and awards player `WinAnyRankedArena (37)` +
//!      `WinArena (32)` + `EarnTeamArenaRating (38)` + guild `WinAnyRankedArena (37)`.
//! 2. Rated Arena 47-minute timeout draw (`-16` rating penalty on both teams, `SMSG_PVP_LOG_DATA`
//!    with `Ratings`, `SMSG_ARENA_TEAM_STATS`, NO victory `SMSG_PLAY_SOUND`) + early-leave
//!    `Arena::RemovePlayerAtLeave` penalty.
//! 3. Live Wintergrasp, SotA, and IoC siege vehicle & objective GameObject map-tick wiring
//!    (`bg_wg_spawns.rs` + `pvp_spawn_runtime.rs` -> `MapManager` + `dirty_maps`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

static ARENA_PVP_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

use wow_constants::ServerOpcodes;
use wow_core::{ObjectGuid, Position};
use wow_entities::{GameObject, GoState, MapObjectRecord, Player};
use wow_map::{MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_persistence::{
    ArenaPetPersistenceOutcomeLikeCpp, ArenaTeamMemberPersistRowLikeCpp,
    ArenaTeamPersistRowLikeCpp, ArenaTeamPersistencePortLikeCpp, LoadedArenaSnapshotLikeCpp,
    PersistenceFutureLikeCpp,
};
use wow_social::guild::{GuildMemberSeed, GuildRegistry};
use wow_world::session::{
    BossEncounterPostLifecycleConfigLikeCpp, CreatureTextCatalogsLikeCpp,
    SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    ACHIEVEMENT_FLAG_GUILD_LIKE_CPP, CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp,
    CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    global_guild_achievement_registry_like_cpp,
};
use wow_world_creature::deliver_creature_text_packets_like_cpp;
use wow_world_instances::{
    ArenaTeamBracketLikeCpp, ArenaTeamEntryLikeCpp, ArenaTeamMemberLikeCpp, ArenaTeamRecordLikeCpp,
    BG_ARENA_MAX_DURATION_MS_LIKE_CPP, BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    BG_SA_ROUND_LENGTH_MS_LIKE_CPP, BG_SA_WARMUP_LENGTH_MS_LIKE_CPP,
    BG_SOUND_ALLIANCE_WINS_LIKE_CPP, BgMatchStatusLikeCpp, BgTeamLikeCpp,
    GO_WG_TITANS_RELIC_LIKE_CPP, IocNodeLikeCpp, SotaGateLikeCpp, SotaGraveyardLikeCpp,
    WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP, WG_MAP_ID_LIKE_CPP, WgVehicleKindLikeCpp,
    active_pvp_vehicle_count_like_cpp, bg_match_clear_instance_like_cpp,
    bg_match_mark_player_left_like_cpp, bg_match_record_kill_like_cpp,
    bg_match_register_arena_player_like_cpp, bg_match_register_player_like_cpp,
    bg_runtime_ioc_interact_node_like_cpp, bg_runtime_match_snapshot_like_cpp,
    bg_runtime_sota_capture_graveyard_like_cpp, bg_runtime_sota_destroy_gate_like_cpp,
    global_arena_team_registry_like_cpp, register_sota_objective_gos_like_cpp,
    register_wg_titan_relic_go_like_cpp, reset_global_outdoor_pvp_for_tests_like_cpp,
    reset_global_pvp_spawn_runtime_for_tests_like_cpp,
    spawn_wg_workshop_vehicle_on_manager_like_cpp, wg_runtime_breach_vault_like_cpp,
    with_global_outdoor_pvp_mut_like_cpp,
};

const ARENA_MAP_NAGRAND: u16 = 559;

struct RecordingArenaPort {
    saved: Arc<
        Mutex<
            Vec<(
                ArenaTeamPersistRowLikeCpp,
                Vec<ArenaTeamMemberPersistRowLikeCpp>,
            )>,
        >,
    >,
}

impl ArenaTeamPersistencePortLikeCpp for RecordingArenaPort {
    fn load_all_arena_teams_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedArenaSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedArenaSnapshotLikeCpp::default()) })
    }
    fn create_arena_team_like_cpp(
        &self,
        _: ArenaTeamPersistRowLikeCpp,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_arena_team_like_cpp(
        &self,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_arena_member_like_cpp(
        &self,
        _: u32,
        _: u64,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn remove_arena_member_like_cpp(
        &self,
        _: u32,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_arena_captain_like_cpp(
        &self,
        _: u32,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_arena_team_name_like_cpp(
        &self,
        _: u32,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn save_arena_match_stats_like_cpp(
        &self,
        team: ArenaTeamPersistRowLikeCpp,
        members: Vec<ArenaTeamMemberPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        let saved = Arc::clone(&self.saved);
        Box::pin(async move {
            saved.lock().unwrap().push((team, members));
            ArenaPetPersistenceOutcomeLikeCpp::Committed
        })
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn spawn_occupant(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    name: &str,
    race: u8,
) -> (
    PlayerHandle,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Player::new(Some(guid.counter() as u64), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_race(race);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(20_000);
        player.unit_mut().set_health(20_000);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };

    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                race,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
                position: Position::new(4055.0, 2920.0, 13.0, 0.0),
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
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
    (handle, send_rx, realm_rx)
}

fn make_team(team_id: u32, rating: u16, mmr: u16, members: &[ObjectGuid]) -> ArenaTeamEntryLikeCpp {
    let rec = ArenaTeamRecordLikeCpp {
        team_id,
        bracket: ArenaTeamBracketLikeCpp::TwoVsTwo,
        rating,
        season_games: 0,
        season_wins: 0,
        week_games: 0,
        week_wins: 0,
        rank: 0,
        members: members
            .iter()
            .map(|&g| ArenaTeamMemberLikeCpp {
                guid: g,
                personal_rating: rating,
                matchmaker_rating: mmr,
                week_games: 0,
                week_wins: 0,
                season_games: 0,
                season_wins: 0,
            })
            .collect(),
    };
    ArenaTeamEntryLikeCpp {
        record: rec,
        name: format!("Team{team_id}"),
        captain_guid: members[0],
        background_color: 0,
        emblem_style: 0,
        emblem_color: 0,
        border_style: 0,
        border_color: 0,
    }
}

fn build_arena_criteria_catalog() -> Arc<CriteriaTreeCatalogLikeCpp> {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 146_201,
        criteria_type: CriteriaTypeLikeCpp::WinArena,
        asset: u32::from(ARENA_MAP_NAGRAND),
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 146_202,
        criteria_type: CriteriaTypeLikeCpp::WinAnyRankedArena,
        asset: 0,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 146_203,
        criteria_type: CriteriaTypeLikeCpp::EarnTeamArenaRating,
        asset: 2,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 146_204,
        criteria_type: CriteriaTypeLikeCpp::WinAnyRankedArena,
        asset: 0,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_achievement_flags_like_cpp(146_004, ACHIEVEMENT_FLAG_GUILD_LIKE_CPP);
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 146_101,
        parent_id: 0,
        criteria_id: Some(146_201),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(146_001),
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 146_102,
        parent_id: 0,
        criteria_id: Some(146_202),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1500,
        flags: 0,
        achievement_id: Some(146_002),
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 146_103,
        parent_id: 0,
        criteria_id: Some(146_203),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1510,
        flags: 0,
        achievement_id: Some(146_003),
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 146_104,
        parent_id: 0,
        criteria_id: Some(146_204),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(146_004),
    });
    cat.recompute_criteria_flags_cu_like_cpp();
    Arc::new(cat)
}

#[tokio::test]
async fn p2_146_live_rated_arena_win_draw_and_early_leave_lifecycle() {
    let _guard = ARENA_PVP_TEST_LOCK.lock().await;
    let inst_win = 146_100;
    let inst_draw = 146_200;
    let ally_p = ObjectGuid::create_player(1, 146_01);
    let ally_bench = ObjectGuid::create_player(1, 146_02);
    let horde_p = ObjectGuid::create_player(1, 146_03);

    let team_ally_id = 146_10;
    let team_horde_id = 146_20;
    {
        let mut reg = global_arena_team_registry_like_cpp().lock().unwrap();
        reg.insert(make_team(team_ally_id, 1500, 1500, &[ally_p, ally_bench]));
        reg.insert(make_team(team_horde_id, 1500, 1500, &[horde_p]));
    }

    let guild_registry = Arc::new(GuildRegistry::new());
    let guild = guild_registry
        .create_guild(
            "ArenaChamps",
            GuildMemberSeed {
                guid: ally_p,
                account_id: 146_01,
                name: "ArenaP14601".into(),
                level: 80,
                class_id: 1,
                race_id: 1,
                gender: 0,
                area_id: 0,
                online: true,
                now_unix: 1_700_000_000,
            },
            1_700_000_000,
        )
        .unwrap();
    global_guild_achievement_registry_like_cpp().remove_guild_like_cpp(guild.id);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let (ally_h, ally_inst_rx, ally_realm_rx) = spawn_occupant(
        &manager,
        &registry,
        ARENA_MAP_NAGRAND,
        inst_win,
        ally_p,
        "ArenaAlly",
        1,
    );
    let (_bench_h, _bench_inst_rx, bench_realm_rx) =
        spawn_occupant(&manager, &registry, 0, 0, ally_bench, "ArenaBench", 1);
    let (_horde_h, horde_inst_rx, horde_realm_rx) = spawn_occupant(
        &manager,
        &registry,
        ARENA_MAP_NAGRAND,
        inst_win,
        horde_p,
        "ArenaHorde",
        2,
    );

    let saved_rows = Arc::new(Mutex::new(Vec::new()));
    let arena_port: Arc<dyn ArenaTeamPersistencePortLikeCpp> = Arc::new(RecordingArenaPort {
        saved: Arc::clone(&saved_rows),
    });

    let hook =
        boss_encounter_post_lifecycle_hook_like_cpp(BossEncounterPostLifecycleConfigLikeCpp {
            encounter_lock: None,
            lfg: None,
            guild_registry: Some(Arc::clone(&guild_registry)),
            arena_persistence: Some(arena_port),
        });
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(build_arena_criteria_catalog()));
    let snapshot = || registry.creature_text_recipients(|_| None);

    let run_tick = |diff_ms: u32| {
        let mut dirty = Vec::new();
        let summary = SmartScriptTickSummaryLikeCpp::default();
        let deliveries = hook(
            &catalogs,
            &manager,
            &snapshot,
            &|_| None,
            None,
            diff_ms,
            Some(&summary),
            &mut dirty,
        );
        deliver_creature_text_packets_like_cpp(&deliveries, &registry)
    };

    // 1. Register rated 2v2 Nagrand Arena participants and eliminate Horde -> Alliance wins!
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_win,
        ally_p,
        BgTeamLikeCpp::Alliance,
        true,
        2,
        team_ally_id,
    );
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_win,
        horde_p,
        BgTeamLikeCpp::Horde,
        true,
        2,
        team_horde_id,
    );
    bg_match_record_kill_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_win,
        ally_p,
        Some(BgTeamLikeCpp::Alliance),
        horde_p,
        Some(BgTeamLikeCpp::Horde),
        0,
    );
    assert_eq!(
        bg_runtime_match_snapshot_like_cpp(ARENA_MAP_NAGRAND, inst_win)
            .unwrap()
            .status,
        BgMatchStatusLikeCpp::WaitLeave
    );

    let _ = run_tick(50);
    tokio::time::sleep(Duration::from_millis(30)).await;

    // Both rated teams persisted asynchronously via ArenaTeamPersistencePortLikeCpp!
    assert_eq!(saved_rows.lock().unwrap().len(), 2);
    {
        let reg = global_arena_team_registry_like_cpp().lock().unwrap();
        assert_eq!(reg.get(team_ally_id).unwrap().record.rating, 1512);
        assert_eq!(reg.get(team_horde_id).unwrap().record.rating, 1488);
    }

    let ally_inst = drain_opcodes(&ally_inst_rx);
    let ally_realm = drain_opcodes(&ally_realm_rx);
    let bench_realm = drain_opcodes(&bench_realm_rx);
    let _horde_inst = drain_opcodes(&horde_inst_rx);
    let horde_realm = drain_opcodes(&horde_realm_rx);

    // Sound 8455 on instance + SMSG_PVP_LOG_DATA (with Ratings bit = 1) + SMSG_ARENA_TEAM_STATS on realm.
    let sound = ally_inst
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PlaySound as u16)
        .unwrap();
    assert_eq!(
        WorldPacket::from_bytes(&sound.1).read_int32().unwrap(),
        BG_SOUND_ALLIANCE_WINS_LIKE_CPP as i32
    );
    let pvp_log = ally_realm
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PvpLogData as u16)
        .unwrap();
    let mut lr = WorldPacket::from_bytes(&pvp_log.1);
    assert!(
        lr.read_bit().unwrap(),
        "rated Arena SMSG_PVP_LOG_DATA must include Ratings block"
    );
    assert!(
        ally_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ArenaTeamStats as u16)
    );
    assert!(
        horde_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ArenaTeamStats as u16)
    );
    assert!(
        bench_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ArenaTeamStats as u16),
        "bench teammate outside the Arena must receive SMSG_ARENA_TEAM_STATS"
    );
    assert!(
        ally_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildAchievementEarned as u16),
        "winning guild must earn WinAnyRankedArena (37)"
    );

    // Winner earned WinArena (146_001), WinAnyRankedArena (146_002), and EarnTeamArenaRating (146_003)!
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(ally_h, |p| {
            let ids: Vec<u32> = p
                .gameplay_state()
                .achievements
                .iter()
                .map(|a| a.achievement_id)
                .collect();
            assert!(ids.contains(&146_001), "missing WinArena");
            assert!(ids.contains(&146_002), "missing WinAnyRankedArena");
            assert!(ids.contains(&146_003), "missing EarnTeamArenaRating");
        })
        .unwrap();

    // 2. Rated Arena 47-minute timeout draw -> -16 rating penalty on both teams & NO victory sound!
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_draw,
        ally_p,
        BgTeamLikeCpp::Alliance,
        true,
        2,
        team_ally_id,
    );
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_draw,
        horde_p,
        BgTeamLikeCpp::Horde,
        true,
        2,
        team_horde_id,
    );
    let _ = run_tick(BG_ARENA_MAX_DURATION_MS_LIKE_CPP);
    {
        let reg = global_arena_team_registry_like_cpp().lock().unwrap();
        assert_eq!(reg.get(team_ally_id).unwrap().record.rating, 1496); // 1512 - 16
        assert_eq!(reg.get(team_horde_id).unwrap().record.rating, 1472); // 1488 - 16
    }
    assert!(
        drain_opcodes(&ally_inst_rx)
            .iter()
            .all(|(op, _)| *op != ServerOpcodes::PlaySound as u16),
        "Arena draw must not emit victory PlaySound"
    );

    // 3. Rated early leave (`Arena::RemovePlayerAtLeave`) triggers immediate win check + early-leave info.
    let inst_leave = 146_300;
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_leave,
        ally_p,
        BgTeamLikeCpp::Alliance,
        true,
        2,
        team_ally_id,
    );
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_leave,
        horde_p,
        BgTeamLikeCpp::Horde,
        true,
        2,
        team_horde_id,
    );
    let early = bg_match_mark_player_left_like_cpp(ARENA_MAP_NAGRAND, inst_leave, horde_p)
        .expect("rated leaver must produce early-leave info");
    assert_eq!(early.loser_team_id, team_horde_id);
    assert_eq!(early.opponent_team_id, team_ally_id);
    assert_eq!(
        bg_runtime_match_snapshot_like_cpp(ARENA_MAP_NAGRAND, inst_leave)
            .unwrap()
            .winner,
        Some(BgTeamLikeCpp::Alliance)
    );

    bg_match_clear_instance_like_cpp(ARENA_MAP_NAGRAND, inst_win);
    bg_match_clear_instance_like_cpp(ARENA_MAP_NAGRAND, inst_draw);
    bg_match_clear_instance_like_cpp(ARENA_MAP_NAGRAND, inst_leave);
}

#[tokio::test]
async fn p2_146_wintergrasp_sota_and_ioc_siege_vehicle_and_go_spawns_on_map_tick() {
    let _guard = ARENA_PVP_TEST_LOCK.lock().await;
    reset_global_outdoor_pvp_for_tests_like_cpp();
    reset_global_pvp_spawn_runtime_for_tests_like_cpp();

    let sota_inst = 146_500;
    let ioc_inst = 146_600;
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));

    let wg_relic_guid = ObjectGuid::create_world_object(
        wow_core::guid::HighGuid::GameObject,
        0,
        1,
        WG_MAP_ID_LIKE_CPP,
        0,
        GO_WG_TITANS_RELIC_LIKE_CPP,
        1,
    );
    let sota_green_gate = ObjectGuid::create_world_object(
        wow_core::guid::HighGuid::GameObject,
        0,
        1,
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
        0,
        190_722,
        2,
    );
    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(u32::from(WG_MAP_ID_LIKE_CPP), 0);
        mgr.create_world_map(u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP), sota_inst);
        mgr.create_world_map(u32::from(BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP), ioc_inst);

        let mut wg_go = GameObject::new();
        wg_go.world_mut().object_mut().create(wg_relic_guid);
        wg_go
            .world_mut()
            .object_mut()
            .set_entry(GO_WG_TITANS_RELIC_LIKE_CPP);
        wg_go
            .world_mut()
            .set_map(u32::from(WG_MAP_ID_LIKE_CPP), 0)
            .unwrap();
        wg_go.set_go_state(GoState::Ready);
        mgr.find_map_mut(u32::from(WG_MAP_ID_LIKE_CPP), 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(wg_go).unwrap())
            .unwrap();

        let mut sa_go = GameObject::new();
        sa_go.world_mut().object_mut().create(sota_green_gate);
        sa_go.world_mut().object_mut().set_entry(190_722);
        sa_go
            .world_mut()
            .set_map(u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP), sota_inst)
            .unwrap();
        sa_go.set_go_state(GoState::Ready);
        mgr.find_map_mut(u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP), sota_inst)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(sa_go).unwrap())
            .unwrap();
    }
    register_wg_titan_relic_go_like_cpp(wg_relic_guid);
    register_sota_objective_gos_like_cpp(
        sota_inst,
        [Some(sota_green_gate), None, None, None, None, None],
        None,
    );

    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let run_tick = |diff_ms: u32| -> Vec<(u16, u32)> {
        let mut dirty = Vec::new();
        let summary = SmartScriptTickSummaryLikeCpp::default();
        let _ = hook(
            &catalogs,
            &manager,
            &Vec::new,
            &|_| None,
            None,
            diff_ms,
            Some(&summary),
            &mut dirty,
        );
        dirty
    };

    // 1. Wintergrasp: start war -> spawn Catapult -> breach vault opens Titan Relic -> war end despawns vehicle & resets relic.
    with_global_outdoor_pvp_mut_like_cpp(|opvp| opvp.wintergrasp.start_battle_like_cpp());
    let wg_veh = spawn_wg_workshop_vehicle_on_manager_like_cpp(
        &manager,
        BgTeamLikeCpp::Alliance,
        0,
        WgVehicleKindLikeCpp::Catapult,
        Position::new(5100.0, 2840.0, 410.0, 0.0),
    )
    .expect("WG workshop vehicle should spawn during active battle");
    assert_eq!(active_pvp_vehicle_count_like_cpp(WG_MAP_ID_LIKE_CPP, 0), 1);
    assert!(wg_runtime_breach_vault_like_cpp());
    let dirty = run_tick(100);
    assert!(dirty.contains(&(WG_MAP_ID_LIKE_CPP, 0)));
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(u32::from(WG_MAP_ID_LIKE_CPP), 0)
            .unwrap()
            .map()
            .get_typed_game_object(wg_relic_guid)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );
    // Advance full WG battle timer -> battle ends, vehicle despawned, relic closed.
    let _ = run_tick(WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP);
    assert_eq!(active_pvp_vehicle_count_like_cpp(WG_MAP_ID_LIKE_CPP, 0), 0);
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(u32::from(WG_MAP_ID_LIKE_CPP), 0)
            .unwrap()
            .map()
            .get_typed_creature(wg_veh)
            .is_none()
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(u32::from(WG_MAP_ID_LIKE_CPP), 0)
            .unwrap()
            .map()
            .get_typed_game_object(wg_relic_guid)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );

    // 2. SotA: Warmup -> Round1 spawns 4 beach Demolishers, gate breach opens GO, workshop cap adds +2, Round1 end despawns all & resets GO!
    let p_ally = ObjectGuid::create_player(1, 146_91);
    bg_match_register_player_like_cpp(
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
        sota_inst,
        p_ally,
        BgTeamLikeCpp::Alliance,
    );
    let dirty = run_tick(BG_SA_WARMUP_LENGTH_MS_LIKE_CPP);
    assert!(dirty.contains(&(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, sota_inst)));
    assert_eq!(
        active_pvp_vehicle_count_like_cpp(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, sota_inst),
        4
    );
    assert!(bg_runtime_sota_destroy_gate_like_cpp(
        sota_inst,
        SotaGateLikeCpp::Green,
        p_ally
    ));
    assert!(bg_runtime_sota_capture_graveyard_like_cpp(
        sota_inst,
        SotaGraveyardLikeCpp::RightEast,
        BgTeamLikeCpp::Alliance
    ));
    let _ = run_tick(100);
    assert_eq!(
        active_pvp_vehicle_count_like_cpp(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, sota_inst),
        6
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP), sota_inst)
            .unwrap()
            .map()
            .get_typed_game_object(sota_green_gate)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );
    // Finish Round 1 -> transitions to SecondWarmup, despawning all 6 demolishers and resetting gate GO to Ready.
    let _ = run_tick(BG_SA_ROUND_LENGTH_MS_LIKE_CPP);
    assert_eq!(
        active_pvp_vehicle_count_like_cpp(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, sota_inst),
        0
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP), sota_inst)
            .unwrap()
            .map()
            .get_typed_game_object(sota_green_gate)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );

    // 3. IoC: Assault Docks -> 60s capture spawns 2 Glaive Throwers + 4 Catapults = 6 vehicles!
    assert!(bg_runtime_ioc_interact_node_like_cpp(
        ioc_inst,
        IocNodeLikeCpp::Docks,
        p_ally,
        BgTeamLikeCpp::Alliance
    ));
    let dirty = run_tick(BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP);
    assert!(dirty.contains(&(BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, ioc_inst)));
    assert_eq!(
        active_pvp_vehicle_count_like_cpp(BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, ioc_inst),
        6
    );

    bg_match_clear_instance_like_cpp(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, sota_inst);
    bg_match_clear_instance_like_cpp(BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, ioc_inst);
    reset_global_outdoor_pvp_for_tests_like_cpp();
    reset_global_pvp_spawn_runtime_for_tests_like_cpp();
}
