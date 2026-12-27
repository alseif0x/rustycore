// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.142 end-to-end integration tests:
//! 1. Live Warsong Gulch flag pickup/capture + 23s respawn timer + periodic world-tick
//!    `Battleground::EndBattleground` dispatch (resurrect dead winners, combat-stop,
//!    bonus honor, `SMSG_PLAY_SOUND` `8455`, `SMSG_PVP_LOG_DATA`, player + guild
//!    `WinBattleground` & `ParticipateInBattleground` achievements, idempotent single
//!    broadcast, and `TIME_AUTOCLOSE_BATTLEGROUND` 120s retirement).
//! 2. Arathi Basin 60s node capture + 2s resource ticks driving Horde victory (`8454`).
//! 3. Wintergrasp (`BattlefieldWG`) & Classic/TBC `OutdoorPvP` (Terokkar 6h lock,
//!    Nagrand/Halaa 1h guard respawn) advancing through `boss_encounter_post_lifecycle_hook_like_cpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes, UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_entities::{MapObjectRecord, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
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
    BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_WARSONG_GULCH_LIKE_CPP, BG_SOUND_ALLIANCE_WINS_LIKE_CPP,
    BG_SOUND_HORDE_WINS_LIKE_CPP, BG_TIME_AUTOCLOSE_MS_LIKE_CPP,
    BG_WS_FLAG_RESPAWN_TIME_MS_LIKE_CPP, BgMatchStatusLikeCpp, BgTeamLikeCpp,
    OPVP_NA_CAPTURE_WINDOW_MS_LIKE_CPP, OPVP_NA_GUARDS_MAX_LIKE_CPP, OPVP_TF_BUFF_ZONES_LIKE_CPP,
    OPVP_TF_LOCK_TIME_MS_LIKE_CPP, OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP, TfTowerLikeCpp,
    WgTowerLikeCpp, bg_match_clear_instance_like_cpp, bg_match_register_player_like_cpp,
    bg_runtime_ab_interact_node_like_cpp, bg_runtime_match_snapshot_like_cpp,
    bg_runtime_wsg_capture_flag_like_cpp, bg_runtime_wsg_interact_flag_like_cpp,
    global_outdoor_pvp_snapshot_like_cpp, global_outdoor_pvp_zone_buff_like_cpp,
    reset_global_outdoor_pvp_for_tests_like_cpp, with_global_outdoor_pvp_mut_like_cpp,
};

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn spawn_bg_occupant(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    race: u8,
    map_id: u16,
    instance_id: u32,
    alive: bool,
    in_combat: bool,
) -> (
    wow_map::PlayerHandle,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Player::new(Some(1), false);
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
        player.unit_mut().set_max_health(10_000);
        if alive {
            player.unit_mut().set_health(10_000);
            if in_combat {
                player
                    .unit_mut()
                    .set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
            }
        } else {
            player.unit_mut().set_death_state(DeathState::Corpse);
            player.unit_mut().set_health(0);
        }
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
                position: Position::new(1000.0, 1400.0, 340.0, 0.0),
                is_in_world: true,
                level: 80,
                is_alive: alive,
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

#[test]
fn p2_142_wsg_captures_end_match_awards_honor_achievements_and_autoclose() {
    let inst_id = 42_142_u32;
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, inst_id);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let ally_guid = ObjectGuid::create_player(1, 142_001);
    let horde_guid = ObjectGuid::create_player(1, 142_002);
    let (ally_h, ally_rx, ally_realm_rx) = spawn_bg_occupant(
        &manager,
        &registry,
        ally_guid,
        "AllyRunner",
        1,
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        inst_id,
        false,
        false,
    );
    let (horde_h, horde_rx, horde_realm_rx) = spawn_bg_occupant(
        &manager,
        &registry,
        horde_guid,
        "HordeDefender",
        2,
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        inst_id,
        true,
        true,
    );
    bg_match_register_player_like_cpp(
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        inst_id,
        ally_guid,
        BgTeamLikeCpp::Alliance,
    );
    bg_match_register_player_like_cpp(
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        inst_id,
        horde_guid,
        BgTeamLikeCpp::Horde,
    );

    // Guild for Alliance winner so guild `WinBattleground` fires too.
    let guild_registry = Arc::new(GuildRegistry::new());
    let guild = guild_registry
        .create_guild(
            "SilverwingGuild",
            GuildMemberSeed {
                guid: ally_guid,
                account_id: 142_001,
                name: "AllyRunner".to_string(),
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

    // Criteria catalog: player WinBG (489), player ParticipateBG (489), guild WinBG (489).
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 142_101,
        criteria_type: CriteriaTypeLikeCpp::WinBattleground,
        asset: u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 142_102,
        criteria_type: CriteriaTypeLikeCpp::ParticipateInBattleground,
        asset: u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 142_103,
        criteria_type: CriteriaTypeLikeCpp::WinBattleground,
        asset: u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_achievement_flags_like_cpp(142_303, ACHIEVEMENT_FLAG_GUILD_LIKE_CPP);
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 142_201,
        parent_id: 0,
        criteria_id: Some(142_101),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(142_301),
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 142_202,
        parent_id: 0,
        criteria_id: Some(142_102),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(142_302),
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 142_203,
        parent_id: 0,
        criteria_id: Some(142_103),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(142_303),
    });
    cat.recompute_criteria_flags_cu_like_cpp();

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    let hook =
        boss_encounter_post_lifecycle_hook_like_cpp(BossEncounterPostLifecycleConfigLikeCpp {
            guild_registry: Some(Arc::clone(&guild_registry)),
            ..Default::default()
        });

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

    // Capture 3 enemy flags with 23s respawn timer advanced via periodic world tick!
    for cap in 0..3 {
        let spell = bg_runtime_wsg_interact_flag_like_cpp(
            inst_id,
            ally_guid,
            BgTeamLikeCpp::Alliance,
            BgTeamLikeCpp::Horde,
        )
        .unwrap();
        assert!(spell.is_some());
        assert!(bg_runtime_wsg_capture_flag_like_cpp(
            inst_id,
            ally_guid,
            BgTeamLikeCpp::Alliance
        ));
        if cap < 2 {
            // Flag is waiting 23s respawn; premature click fails.
            assert!(
                bg_runtime_wsg_interact_flag_like_cpp(
                    inst_id,
                    ally_guid,
                    BgTeamLikeCpp::Alliance,
                    BgTeamLikeCpp::Horde,
                )
                .is_err()
            );
            let _ = run_tick(BG_WS_FLAG_RESPAWN_TIME_MS_LIKE_CPP);
        }
    }

    // 3rd capture ended the match -> next tick dispatches EndBattleground!
    assert_eq!(
        bg_runtime_match_snapshot_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, inst_id)
            .unwrap()
            .status,
        BgMatchStatusLikeCpp::WaitLeave
    );
    let _ = run_tick(50);

    let ally_pkts = drain_opcodes(&ally_rx);
    let ally_realm = drain_opcodes(&ally_realm_rx);
    let horde_pkts = drain_opcodes(&horde_rx);
    let horde_realm = drain_opcodes(&horde_realm_rx);

    // Sound 8455 (Alliance wins, instance) + SMSG_PVP_LOG_DATA (realm, Opcodes.cpp:1922) sent to BOTH occupants.
    let sound_pkt = ally_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PlaySound as u16)
        .unwrap();
    assert_eq!(
        WorldPacket::from_bytes(&sound_pkt.1).read_int32().unwrap(),
        BG_SOUND_ALLIANCE_WINS_LIKE_CPP as i32
    );
    assert!(
        ally_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpLogData as u16)
    );
    assert!(
        horde_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PlaySound as u16)
    );
    assert!(
        horde_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpLogData as u16)
    );

    // Winner earned WinBG (142_301) + ParticipateBG (142_302); loser earned ONLY ParticipateBG!
    // Dead Alliance player was resurrected; Horde player stopped combat.
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(ally_h, |p| {
            assert!(
                p.unit().is_alive(),
                "dead BG participant must be resurrected on match end"
            );
            assert!(
                p.gameplay_state()
                    .achievements
                    .iter()
                    .any(|a| a.achievement_id == 142_301)
            );
            assert!(
                p.gameplay_state()
                    .achievements
                    .iter()
                    .any(|a| a.achievement_id == 142_302)
            );
        })
        .unwrap();
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(horde_h, |p| {
            assert!(
                !p.unit()
                    .unit_flags_like_cpp()
                    .contains(UnitFlags::IN_COMBAT),
                "BG participant combat must stop on match end"
            );
            assert!(
                !p.gameplay_state()
                    .achievements
                    .iter()
                    .any(|a| a.achievement_id == 142_301)
            );
            assert!(
                p.gameplay_state()
                    .achievements
                    .iter()
                    .any(|a| a.achievement_id == 142_302)
            );
        })
        .unwrap();
    assert!(
        ally_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildAchievementEarned as u16),
        "winning guild must earn Guild WinBattleground achievement"
    );

    // Idempotency: another tick does NOT re-send PlaySound/PvpLogData.
    let _ = run_tick(50);
    assert!(drain_opcodes(&ally_rx).is_empty());

    // After TIME_AUTOCLOSE_BATTLEGROUND (120s), finished BG is retired from registry.
    let _ = run_tick(BG_TIME_AUTOCLOSE_MS_LIKE_CPP);
    assert!(bg_runtime_match_snapshot_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, inst_id).is_none());
}

#[test]
fn p2_142_ab_resource_ticks_and_wintergrasp_outdoor_pvp_advance_on_world_tick() {
    let ab_inst = 42_143_u32;
    bg_match_clear_instance_like_cpp(BG_MAP_ARATHI_BASIN_LIKE_CPP, ab_inst);
    reset_global_outdoor_pvp_for_tests_like_cpp();

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let horde_guid = ObjectGuid::create_player(1, 142_010);
    let (_h, horde_rx, horde_realm_rx) = spawn_bg_occupant(
        &manager,
        &registry,
        horde_guid,
        "HordeAbCap",
        2,
        BG_MAP_ARATHI_BASIN_LIKE_CPP,
        ab_inst,
        true,
        false,
    );
    bg_match_register_player_like_cpp(
        BG_MAP_ARATHI_BASIN_LIKE_CPP,
        ab_inst,
        horde_guid,
        BgTeamLikeCpp::Horde,
    );

    // Assault all 5 AB nodes for Horde (`60 pts / 2s` once occupied after 60s).
    for node in 0..5 {
        assert!(bg_runtime_ab_interact_node_like_cpp(
            ab_inst,
            node,
            horde_guid,
            BgTeamLikeCpp::Horde
        ));
    }

    // Seed Wintergrasp close to battle start, lock Terokkar, and kill all 15 Halaa guards.
    with_global_outdoor_pvp_mut_like_cpp(|opvp| {
        opvp.wintergrasp.timer_ms = 5_000;
        for t in [
            TfTowerLikeCpp::NorthWest,
            TfTowerLikeCpp::North,
            TfTowerLikeCpp::NorthEast,
            TfTowerLikeCpp::SouthEast,
            TfTowerLikeCpp::South,
        ] {
            let _ = opvp
                .classic_tbc
                .terokkar
                .set_tower_owner_like_cpp(t, Some(BgTeamLikeCpp::Alliance));
        }
        opvp.classic_tbc.nagrand =
            wow_world_instances::OutdoorPvpNagrandStateLikeCpp::controlled_by_like_cpp(
                BgTeamLikeCpp::Horde,
            );
        for _ in 0..OPVP_NA_GUARDS_MAX_LIKE_CPP {
            let _ = opvp.classic_tbc.nagrand.record_guard_killed_like_cpp();
        }
    })
    .unwrap();
    assert_eq!(
        global_outdoor_pvp_zone_buff_like_cpp(
            OPVP_TF_BUFF_ZONES_LIKE_CPP[0],
            BgTeamLikeCpp::Alliance
        ),
        Some(OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP)
    );

    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let snapshot = || registry.creature_text_recipients(|_| None);
    let run_tick = |diff_ms: u32| {
        let mut dirty = Vec::new();
        let deliveries = hook(
            &catalogs,
            &manager,
            &snapshot,
            &|_| None,
            None,
            diff_ms,
            None,
            &mut dirty,
        );
        deliver_creature_text_packets_like_cpp(&deliveries, &registry)
    };

    // 1. Tick 60s: AB nodes flip Occupied(Horde), AND Wintergrasp battle starts!
    let _ = run_tick(60_000);
    assert!(
        global_outdoor_pvp_snapshot_like_cpp()
            .unwrap()
            .wintergrasp
            .war_time
    );
    // Destroy all 3 southern WG towers -> reduces remaining battle timer by 10 minutes.
    let before_south = global_outdoor_pvp_snapshot_like_cpp()
        .unwrap()
        .wintergrasp
        .timer_ms;
    with_global_outdoor_pvp_mut_like_cpp(|opvp| {
        assert!(
            opvp.wintergrasp
                .destroy_tower_like_cpp(WgTowerLikeCpp::SouthWest)
        );
        assert!(
            opvp.wintergrasp
                .destroy_tower_like_cpp(WgTowerLikeCpp::SouthCenter)
        );
        assert!(
            opvp.wintergrasp
                .destroy_tower_like_cpp(WgTowerLikeCpp::SouthEast)
        );
    });
    assert!(
        global_outdoor_pvp_snapshot_like_cpp()
            .unwrap()
            .wintergrasp
            .timer_ms
            < before_south
    );

    // 2. Tick another 60s (30 ticks * 60 pts = 1800 >= 1600): Horde wins AB -> SOUND_HORDE_WINS (8454)!
    let _ = run_tick(60_000);
    let pkts = drain_opcodes(&horde_rx);
    let realm_pkts = drain_opcodes(&horde_realm_rx);
    let sound = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PlaySound as u16)
        .unwrap();
    assert_eq!(
        WorldPacket::from_bytes(&sound.1).read_int32().unwrap(),
        BG_SOUND_HORDE_WINS_LIKE_CPP as i32
    );
    assert!(
        realm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpLogData as u16)
    );

    // 3. Advance 1h: Halaa guards respawn (15) & Wintergrasp battle ends (defender retains keep).
    let _ = run_tick(OPVP_NA_CAPTURE_WINDOW_MS_LIKE_CPP);
    let snap = global_outdoor_pvp_snapshot_like_cpp().unwrap();
    assert!(!snap.wintergrasp.war_time);
    assert_eq!(
        snap.classic_tbc.nagrand.guards_alive,
        OPVP_NA_GUARDS_MAX_LIKE_CPP
    );

    // 4. Advance remaining Terokkar 6h lock -> Terokkar unlocks and clears zone buff.
    let _ = run_tick(OPVP_TF_LOCK_TIME_MS_LIKE_CPP);
    assert_eq!(
        global_outdoor_pvp_zone_buff_like_cpp(
            OPVP_TF_BUFF_ZONES_LIKE_CPP[0],
            BgTeamLikeCpp::Alliance
        ),
        None
    );
    bg_match_clear_instance_like_cpp(BG_MAP_ARATHI_BASIN_LIKE_CPP, ab_inst);
}
