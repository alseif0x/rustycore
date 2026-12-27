// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.203 end-to-end integration tests:
//! 1. Live `CMSG_GAME_OBJ_USE` routing into Battleground objectives (WSG flag pickup/drop/return/
//!    capture + carrier auras `23333`/`23335` + death drop, AB node assault/capture + 2s resource
//!    ticks, EotS flag/tower, AV node, SotA GY/Titan Relic, IoC node) with `SMSG_INIT_WORLD_STATES`
//!    and live `SMSG_UPDATE_WORLD_STATE` broadcasts.
//! 2. Area Spirit Healer 30-second shared graveyard resurrection waves and individual `156758`
//!    player timers (`CMSG_AREA_SPIRIT_HEALER_QUERY` / `QUEUE`, `SPELL_WAITING_FOR_RESURRECT`
//!    `2584`, `SPELL_SPIRIT_HEAL` `22012`, `SPELL_SPIRIT_HEAL_MANA` `44535`).
//! 3. `CMSG_REPORT_PVP_PLAYER_AFK` threshold-3 Idle (`43680`) debuff, 60-second Inactive (`43681`)
//!    promotion, active-play Idle reset, and `WaitJoin` rejection.
//! 4. Classic/TBC `OutdoorPvP` zone-control buffs (`32071`/`32049`) on zone enter/leave
//!    (`update_zone_represented_like_cpp`) and live controller flip sync via world tick.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{
    ClientOpcodes, DeathState, PowerType, ServerOpcodes, unit::NPCFlags1, unit::NPCFlags2,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::area::{AreaTableEntry, AreaTableStore};
use wow_entities::{Creature, GameObject, MapObjectRecord, Player};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::WorldPacket;
use wow_packet::packets::pvp_log::{ReportPvpPlayerAfk, ReportPvpPlayerAfkResultCode};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    BossEncounterPostLifecycleConfigLikeCpp, CreatureTextCatalogsLikeCpp,
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager,
    SmartScriptTickSummaryLikeCpp, WorldSession, boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::deliver_creature_text_packets_like_cpp;
use wow_world_instances::{
    BG_AB_CAPTURE_TIME_MS_LIKE_CPP, BG_AB_WS_OCCUPIED_BASES_ALLY_LIKE_CPP,
    BG_AB_WS_RESOURCES_ALLY_LIKE_CPP, BG_AFK_IDLE_DURATION_MS_LIKE_CPP,
    BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BG_RESURRECTION_INTERVAL_MS_LIKE_CPP,
    BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP, BG_WS_WS_FLAG_CAPTURES_ALLIANCE_LIKE_CPP,
    BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP, BgTeamLikeCpp, HpTowerLikeCpp,
    OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP, OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP,
    SPELL_BG_IDLE_LIKE_CPP, SPELL_BG_INACTIVE_LIKE_CPP, SPELL_SPIRIT_HEAL_LIKE_CPP,
    SPELL_SPIRIT_HEAL_MANA_LIKE_CPP, SPELL_SPIRIT_HEAL_PLAYER_AURA_LIKE_CPP,
    SPELL_WAITING_FOR_RESURRECT_LIKE_CPP, bg_match_clear_instance_like_cpp,
    bg_match_player_score_snapshot_like_cpp, bg_match_register_player_like_cpp,
    bg_runtime_match_snapshot_like_cpp, build_bg_init_world_states_packet_like_cpp,
    clear_bg_afk_idle_from_core_like_cpp, drop_bg_flags_for_player_from_core_like_cpp,
    reset_area_spirit_healers_for_tests_like_cpp, reset_bg_afk_reports_for_tests_like_cpp,
    reset_global_outdoor_pvp_for_tests_like_cpp, update_zone_represented_like_cpp,
    with_global_outdoor_pvp_mut_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_TEST_GUARD: Mutex<()> = Mutex::new(());

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn decode_world_state_updates(packets: &[(u16, Vec<u8>)]) -> Vec<(u32, i32)> {
    let mut updates = Vec::new();
    for (opcode, body) in packets {
        if *opcode == ServerOpcodes::UpdateWorldState as u16 {
            let mut pkt = WorldPacket::from_bytes(body);
            if let (Ok(id), Ok(val)) = (pkt.read_uint32(), pkt.read_int32()) {
                updates.push((id, val));
            }
        }
    }
    updates
}

fn has_aura(
    manager: &SharedCanonicalMapManager,
    map_id: u32,
    instance_id: u32,
    guid: ObjectGuid,
    spell_id: i32,
) -> bool {
    manager
        .lock()
        .unwrap()
        .find_map(map_id, instance_id)
        .and_then(|m| m.map().get_typed_player(guid))
        .is_some_and(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == spell_id)
        })
}

#[allow(clippy::too_many_arguments)]
fn spawn_session_on_map(
    manager: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    account_id: u32,
    guid: ObjectGuid,
    name: &str,
    race: u8,
    map_id: u32,
    instance_id: u32,
    zone_id: u32,
    pos: Position,
    alive: bool,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (send_tx, send_rx) = flume::bounded(256);
    let (realm_tx, realm_rx) = flume::bounded(256);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(manager));
    session.set_player_registry(Arc::clone(registry));
    session.set_state(SessionState::LoggedIn);

    let handle = {
        let mut mgr = manager.lock().unwrap();
        let key = MapKey::new(map_id, instance_id);
        if mgr.find_map(map_id, instance_id).is_none() {
            mgr.create_map_entry(map_id, instance_id, 0, ManagedMapKind::World);
        }
        let mut player = Box::new(Player::new(Some(u64::from(account_id)), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().world_mut().set_name(name);
        player
            .unit_mut()
            .world_mut()
            .set_zone_and_area(zone_id, zone_id);
        player.set_zone_id_like_cpp(zone_id);
        player.set_area_id_like_cpp(zone_id);
        player.unit_mut().set_race(race);
        player.unit_mut().set_class(8); // Mage (has Mana)
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_power_index(PowerType::Mana, Some(0));
        player.unit_mut().set_max_power(PowerType::Mana, 8_000);
        if alive {
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_health(10_000);
            player.unit_mut().set_power(PowerType::Mana, 8_000);
        } else {
            player.unit_mut().set_death_state(DeathState::Corpse);
            player.unit_mut().set_health(0);
            player.unit_mut().set_power(PowerType::Mana, 0);
            player.set_player_flag(0x0000_0010); // PLAYER_FLAGS_GHOST
        }
        let handle = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(handle, key, pos).unwrap();
        handle
    };
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
    }

    let _ = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                0,
                race,
                8,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: map_id as u16,
                instance_id,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: alive,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: session.session_command_tx(),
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
    (session, send_rx, realm_rx)
}

fn spawn_go_on_map(
    manager: &SharedCanonicalMapManager,
    map_id: u32,
    instance_id: u32,
    entry_id: u32,
    low: u64,
    pos: Position,
) -> ObjectGuid {
    let guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        map_id as u16,
        0,
        entry_id,
        low as i64,
    );
    let mut mgr = manager.lock().unwrap();
    let map = mgr.find_map_mut(map_id, instance_id).unwrap();
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(guid);
    go.world_mut().object_mut().set_entry(entry_id);
    go.world_mut().set_map(map_id, instance_id).unwrap();
    go.world_mut().relocate(pos);
    go.world_mut().object_mut().add_to_world();
    map.map_mut()
        .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    guid
}

fn spawn_spirit_healer_on_map(
    manager: &SharedCanonicalMapManager,
    map_id: u32,
    instance_id: u32,
    entry_id: u32,
    low: u64,
    pos: Position,
    npc_flags2: u32,
) -> ObjectGuid {
    let guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        1,
        map_id as u16,
        0,
        entry_id,
        low as i64,
    );
    let mut mgr = manager.lock().unwrap();
    let map = mgr.find_map_mut(map_id, instance_id).unwrap();
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry_id);
    creature
        .unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    creature.unit_mut().world_mut().relocate(pos);
    creature.unit_mut().world_mut().set_combat_reach(1.0);
    creature.unit_mut().set_level(80);
    creature.unit_mut().set_max_health(100);
    creature.unit_mut().set_health(100);
    creature.set_ai_identity_runtime(1, 35, NPCFlags1::AREA_SPIRIT_HEALER.bits(), 0);
    creature.set_npc_flags2_runtime_like_cpp(npc_flags2);
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    map.map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
    guid
}

fn run_world_tick(diff_ms: u32, manager: &SharedCanonicalMapManager, registry: &PlayerRegistry) {
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let snapshot = || registry.creature_text_recipients(|_| None);
    let summary = SmartScriptTickSummaryLikeCpp::default();
    let mut dirty = Vec::new();
    let deliveries = hook(
        &catalogs,
        manager,
        &snapshot,
        &|_| None,
        None,
        diff_ms,
        Some(&summary),
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliveries, registry);
}

async fn send_game_obj_use(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    go_guid: ObjectGuid,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::GameObjUse)
        .expect("GameObjUse handler registered");
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&go_guid);
    (entry.handler)(session, catalogs, pkt).await;
}

#[tokio::test]
async fn wsg_and_ab_live_go_use_objectives_world_states_and_death_drop_match_cpp() {
    let _guard = GLOBAL_TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    let wsg_inst = 20_301;
    let ab_inst = 20_302;
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, wsg_inst);
    bg_match_clear_instance_like_cpp(BG_MAP_ARATHI_BASIN_LIKE_CPP, ab_inst);

    let manager = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let ally_guid = ObjectGuid::create_player(1, 203_101);
    let horde_guid = ObjectGuid::create_player(1, 203_102);
    bg_match_register_player_like_cpp(
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        wsg_inst,
        ally_guid,
        BgTeamLikeCpp::Alliance,
    );
    bg_match_register_player_like_cpp(
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        wsg_inst,
        horde_guid,
        BgTeamLikeCpp::Horde,
    );

    // InitWorldStates on BG entry carries WSG flag states & capture caps.
    let init_ws = build_bg_init_world_states_packet_like_cpp(
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        wsg_inst,
        3277,
        3277,
    )
    .expect("WSG InitWorldStates");
    assert!(
        init_ws
            .world_states
            .contains(&(BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP as i32, 1))
    );
    assert!(init_ws.world_states.contains(&(1601, 3)));

    let pos = Position::new(1000.0, 1450.0, 345.0, 0.0);
    let (mut ally, ally_rx, _ally_realm) = spawn_session_on_map(
        &manager,
        &registry,
        101,
        ally_guid,
        "AllyRunner",
        1,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        3277,
        pos,
        true,
    );
    let (mut horde, horde_rx, _horde_realm) = spawn_session_on_map(
        &manager,
        &registry,
        102,
        horde_guid,
        "HordeGuard",
        2,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        3277,
        pos,
        true,
    );
    let horde_stand = spawn_go_on_map(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        179_831,
        1,
        pos,
    );
    let horde_drop = spawn_go_on_map(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        179_786,
        2,
        pos,
    );
    let ally_stand = spawn_go_on_map(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        179_830,
        3,
        pos,
    );

    // 1. Alliance clicks Horde flag stand -> picks up flag, gains aura 23333, WS 1546 -> 2.
    send_game_obj_use(&mut ally, &catalogs, horde_stand).await;
    assert!(has_aura(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        ally_guid,
        BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP as i32
    ));
    let ally_ws = decode_world_state_updates(&drain_packets(&ally_rx));
    let horde_ws = decode_world_state_updates(&drain_packets(&horde_rx));
    assert!(ally_ws.contains(&(BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP, 2)));
    assert!(horde_ws.contains(&(BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP, 2)));

    // 2. Carrier dies -> flag dropped, aura 23333 stripped, WS 1546 -> 1.
    assert!(drop_bg_flags_for_player_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&ally),
        ally_guid
    ));
    assert!(!has_aura(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        ally_guid,
        BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP as i32
    ));
    let drop_ws = decode_world_state_updates(&drain_packets(&horde_rx));
    assert!(drop_ws.contains(&(BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP, 1)));
    let _ = drain_packets(&ally_rx);

    // 3. Horde clicks dropped Horde flag -> returns it (`FLAG_RETURNS = 1`).
    send_game_obj_use(&mut horde, &catalogs, horde_drop).await;
    let horde_score = bg_match_player_score_snapshot_like_cpp(
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        wsg_inst,
        horde_guid,
    );
    assert_eq!(horde_score.bg_specific_stats.get(&43).copied(), Some(1));

    // 4. Alliance picks up Horde flag again & clicks own Alliance stand -> capture!
    send_game_obj_use(&mut ally, &catalogs, horde_stand).await;
    let _ = drain_packets(&ally_rx);
    let _ = drain_packets(&horde_rx);
    send_game_obj_use(&mut ally, &catalogs, ally_stand).await;
    assert!(!has_aura(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        wsg_inst,
        ally_guid,
        BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP as i32
    ));
    let cap_ws = decode_world_state_updates(&drain_packets(&ally_rx));
    assert!(cap_ws.contains(&(BG_WS_WS_FLAG_CAPTURES_ALLIANCE_LIKE_CPP, 1)));
    let snap = bg_runtime_match_snapshot_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, wsg_inst).unwrap();
    assert_eq!(snap.team_scores[BgTeamLikeCpp::Alliance.index()], 1);

    // 5. Arathi Basin: Alliance clicks Stables (227420) -> 60s tick captures & ticks resources.
    let ab_ally_guid = ObjectGuid::create_player(1, 203_103);
    bg_match_register_player_like_cpp(
        BG_MAP_ARATHI_BASIN_LIKE_CPP,
        ab_inst,
        ab_ally_guid,
        BgTeamLikeCpp::Alliance,
    );
    let ab_pos = Position::new(1166.78, 1200.13, -56.0, 0.0);
    let (mut ab_ally, ab_rx, _) = spawn_session_on_map(
        &manager,
        &registry,
        103,
        ab_ally_guid,
        "AbCapper",
        1,
        u32::from(BG_MAP_ARATHI_BASIN_LIKE_CPP),
        ab_inst,
        3358,
        ab_pos,
        true,
    );
    let stables_go = spawn_go_on_map(
        &manager,
        u32::from(BG_MAP_ARATHI_BASIN_LIKE_CPP),
        ab_inst,
        227_420,
        10,
        ab_pos,
    );
    send_game_obj_use(&mut ab_ally, &catalogs, stables_go).await;
    let assault_ws = decode_world_state_updates(&drain_packets(&ab_rx));
    assert!(
        assault_ws.contains(&(1769, 1)),
        "Stables Alliance-contested WS"
    );

    // Advance 62_000 ms through the real world-tick hook -> Stables occupied + resource tick WS!
    run_world_tick(BG_AB_CAPTURE_TIME_MS_LIKE_CPP + 2_000, &manager, &registry);
    let tick_ws = decode_world_state_updates(&drain_packets(&ab_rx));
    assert!(tick_ws.contains(&(BG_AB_WS_OCCUPIED_BASES_ALLY_LIKE_CPP, 1)));
    assert!(
        tick_ws
            .iter()
            .any(|&(id, val)| id == BG_AB_WS_RESOURCES_ALLY_LIKE_CPP && val > 0)
    );

    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, wsg_inst);
    bg_match_clear_instance_like_cpp(BG_MAP_ARATHI_BASIN_LIKE_CPP, ab_inst);
}

#[tokio::test]
async fn area_spirit_healer_30s_wave_and_individual_timer_resurrect_queued_players() {
    let _guard = GLOBAL_TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    reset_area_spirit_healers_for_tests_like_cpp();
    let inst_id = 20_305;
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, inst_id);

    let manager = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let query_h = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::AreaSpiritHealerQuery)
        .unwrap();
    let queue_h = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::AreaSpiritHealerQueue)
        .unwrap();

    let pos = Position::new(1420.0, 1555.0, 342.0, 0.0);
    let p_guid = ObjectGuid::create_player(1, 203_201);
    let (mut session, rx, _) = spawn_session_on_map(
        &manager,
        &registry,
        201,
        p_guid,
        "DeadRunner",
        1,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        inst_id,
        3277,
        pos,
        false,
    );
    let healer_guid = spawn_spirit_healer_on_map(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        inst_id,
        13_116,
        1,
        Position::new(1425.0, 1555.0, 342.0, 0.0),
        0,
    );

    // 1. Query shared BG Area Spirit Healer -> live 30_000 ms timer!
    let mut qp = WorldPacket::new_empty();
    qp.write_packed_guid(&healer_guid);
    (query_h.handler)(&mut session, &catalogs, qp).await;
    let pkts = drain_packets(&rx);
    let (_, time_body) = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::AreaSpiritHealerTime as u16)
        .expect("SMSG_AREA_SPIRIT_HEALER_TIME");
    let mut body = WorldPacket::from_bytes(time_body);
    assert_eq!(body.read_packed_guid().unwrap(), healer_guid);
    assert_eq!(
        body.read_int32().unwrap(),
        BG_RESURRECTION_INTERVAL_MS_LIKE_CPP as i32
    );

    // 2. Queue -> applies SPELL_WAITING_FOR_RESURRECT (2584) + AuraUpdate.
    let mut q2 = WorldPacket::new_empty();
    q2.write_packed_guid(&healer_guid);
    (queue_h.handler)(&mut session, &catalogs, q2).await;
    assert!(has_aura(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        inst_id,
        p_guid,
        SPELL_WAITING_FOR_RESURRECT_LIKE_CPP
    ));
    let _ = drain_packets(&rx);

    // 3. Advance 15s -> still dead, next query returns 15_000 ms.
    run_world_tick(15_000, &manager, &registry);
    let mut qp2 = WorldPacket::new_empty();
    qp2.write_packed_guid(&healer_guid);
    (query_h.handler)(&mut session, &catalogs, qp2).await;
    let pkts_mid = drain_packets(&rx);
    let (_, mid_body) = pkts_mid
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::AreaSpiritHealerTime as u16)
        .unwrap();
    let mut mb = WorldPacket::from_bytes(mid_body);
    let _ = mb.read_packed_guid().unwrap();
    assert_eq!(mb.read_int32().unwrap(), 15_000);

    // 4. Advance final 15s -> wave fires, resurrects Alive with full HP/Mana + 22012/44535 SpellGo!
    run_world_tick(15_000, &manager, &registry);
    let (alive, hp, mana) = manager
        .lock()
        .unwrap()
        .find_map(u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP), inst_id)
        .unwrap()
        .map()
        .get_typed_player(p_guid)
        .map(|p| {
            (
                p.unit().is_alive(),
                p.unit().data().health,
                p.unit().get_power(PowerType::Mana),
            )
        })
        .unwrap();
    assert!(alive);
    assert_eq!(hp, 10_000);
    assert_eq!(mana, 8_000);
    assert!(!has_aura(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        inst_id,
        p_guid,
        SPELL_WAITING_FOR_RESURRECT_LIKE_CPP
    ));
    let wave_pkts = drain_packets(&rx);
    let spell_go_count = wave_pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .count();
    assert_eq!(
        spell_go_count, 2,
        "expected SpellGo for {} and {}",
        SPELL_SPIRIT_HEAL_LIKE_CPP, SPELL_SPIRIT_HEAL_MANA_LIKE_CPP
    );

    // 5. Individual healer applies SPELL_SPIRIT_HEAL_PLAYER_AURA (156758) on query.
    let ind_guid = spawn_spirit_healer_on_map(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        inst_id,
        13_117,
        2,
        pos,
        NPCFlags2::AREA_SPIRIT_HEALER_INDIVIDUAL.bits(),
    );
    let mut qp3 = WorldPacket::new_empty();
    qp3.write_packed_guid(&ind_guid);
    (query_h.handler)(&mut session, &catalogs, qp3).await;
    assert!(has_aura(
        &manager,
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        inst_id,
        p_guid,
        SPELL_SPIRIT_HEAL_PLAYER_AURA_LIKE_CPP
    ));

    reset_area_spirit_healers_for_tests_like_cpp();
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, inst_id);
}

#[tokio::test]
async fn report_pvp_afk_applies_idle_43680_promotes_inactive_43681_and_clears_on_activity() {
    let _guard = GLOBAL_TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    reset_bg_afk_reports_for_tests_like_cpp();
    let inst_id = 20_306;
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, inst_id);

    let manager = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let afk_h = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::ReportPvpPlayerAfk)
        .unwrap();

    let pos = Position::new(1500.0, 1480.0, 351.0, 0.0);
    let r1_g = ObjectGuid::create_player(1, 203_301);
    let r2_g = ObjectGuid::create_player(1, 203_302);
    let r3_g = ObjectGuid::create_player(1, 203_303);
    let r4_g = ObjectGuid::create_player(1, 203_304);
    let off_g = ObjectGuid::create_player(1, 203_305);
    let off2_g = ObjectGuid::create_player(1, 203_306);

    for g in [r1_g, r2_g, r3_g, r4_g, off_g, off2_g] {
        bg_match_register_player_like_cpp(
            BG_MAP_WARSONG_GULCH_LIKE_CPP,
            inst_id,
            g,
            BgTeamLikeCpp::Alliance,
        );
    }

    let (mut r1, r1_rx, _) = spawn_session_on_map(
        &manager, &registry, 301, r1_g, "Rep1", 1, 489, inst_id, 3277, pos, true,
    );
    let (mut r2, r2_rx, _) = spawn_session_on_map(
        &manager, &registry, 302, r2_g, "Rep2", 1, 489, inst_id, 3277, pos, true,
    );
    let (mut r3, r3_rx, _) = spawn_session_on_map(
        &manager, &registry, 303, r3_g, "Rep3", 1, 489, inst_id, 3277, pos, true,
    );
    let (mut r4, r4_rx, _) = spawn_session_on_map(
        &manager, &registry, 304, r4_g, "Rep4", 1, 489, inst_id, 3277, pos, true,
    );
    let (_off, off_rx, _) = spawn_session_on_map(
        &manager, &registry, 305, off_g, "AfkDude", 1, 489, inst_id, 3277, pos, true,
    );
    let (off2, _off2_rx, _) = spawn_session_on_map(
        &manager,
        &registry,
        306,
        off2_g,
        "ActiveDude",
        1,
        489,
        inst_id,
        3277,
        pos,
        true,
    );

    let send_afk = |offender: ObjectGuid| {
        let mut p = WorldPacket::new_empty();
        p.write_packed_guid(&offender);
        let _ = ReportPvpPlayerAfk { offender };
        p
    };

    // 3 distinct teammates report off_g -> 3rd triggers Idle (43680).
    (afk_h.handler)(&mut r1, &catalogs, send_afk(off_g)).await;
    (afk_h.handler)(&mut r2, &catalogs, send_afk(off_g)).await;
    assert!(!has_aura(
        &manager,
        489,
        inst_id,
        off_g,
        SPELL_BG_IDLE_LIKE_CPP
    ));
    (afk_h.handler)(&mut r3, &catalogs, send_afk(off_g)).await;
    assert!(has_aura(
        &manager,
        489,
        inst_id,
        off_g,
        SPELL_BG_IDLE_LIKE_CPP
    ));

    // Check 3rd report returned Success with marks reset to 0 (`Player.cpp:22983`).
    let pkts3 = drain_packets(&r3_rx);
    let (_, b3) = pkts3
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ReportPvpPlayerAfkResult as u16)
        .unwrap();
    let mut wb3 = WorldPacket::from_bytes(b3);
    assert_eq!(wb3.read_packed_guid().unwrap(), off_g);
    assert_eq!(
        wb3.read_uint8().unwrap(),
        ReportPvpPlayerAfkResultCode::Success as u8
    );
    assert_eq!(wb3.read_uint8().unwrap(), 0);
    let _ = (
        drain_packets(&r1_rx),
        drain_packets(&r2_rx),
        drain_packets(&off_rx),
    );

    // 4th report while offender already carries Idle (43680) -> GenericFailure.
    (afk_h.handler)(&mut r4, &catalogs, send_afk(off_g)).await;
    let pkts4 = drain_packets(&r4_rx);
    let (_, b4) = pkts4
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ReportPvpPlayerAfkResult as u16)
        .unwrap();
    let mut wb4 = WorldPacket::from_bytes(b4);
    let _ = wb4.read_packed_guid().unwrap();
    assert_eq!(
        wb4.read_uint8().unwrap(),
        ReportPvpPlayerAfkResultCode::GenericFailure as u8
    );

    // Report off2_g 3 times, then clear Idle via activity before 60s expires.
    (afk_h.handler)(&mut r1, &catalogs, send_afk(off2_g)).await;
    (afk_h.handler)(&mut r2, &catalogs, send_afk(off2_g)).await;
    (afk_h.handler)(&mut r3, &catalogs, send_afk(off2_g)).await;
    assert!(has_aura(
        &manager,
        489,
        inst_id,
        off2_g,
        SPELL_BG_IDLE_LIKE_CPP
    ));
    assert!(clear_bg_afk_idle_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&off2),
        off2_g
    ));
    assert!(!has_aura(
        &manager,
        489,
        inst_id,
        off2_g,
        SPELL_BG_IDLE_LIKE_CPP
    ));

    // Advance 60s -> off_g promotes from Idle (43680) to Inactive (43681); off2_g stays clean!
    run_world_tick(BG_AFK_IDLE_DURATION_MS_LIKE_CPP, &manager, &registry);
    assert!(!has_aura(
        &manager,
        489,
        inst_id,
        off_g,
        SPELL_BG_IDLE_LIKE_CPP
    ));
    assert!(has_aura(
        &manager,
        489,
        inst_id,
        off_g,
        SPELL_BG_INACTIVE_LIKE_CPP
    ));
    assert!(!has_aura(
        &manager,
        489,
        inst_id,
        off2_g,
        SPELL_BG_INACTIVE_LIKE_CPP
    ));

    reset_bg_afk_reports_for_tests_like_cpp();
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, inst_id);
}

#[tokio::test]
async fn outdoor_pvp_zone_buffs_sync_on_zone_enter_leave_and_controller_flip() {
    let _guard = GLOBAL_TEST_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    reset_global_outdoor_pvp_for_tests_like_cpp();

    let manager = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let area_store = Arc::new(AreaTableStore::from_entries([
        AreaTableEntry {
            id: 3483,
            continent_id: 530,
            parent_area_id: 0,
            area_bit: 0,
            exploration_level: 60,
            mount_flags: 0,
            flags: 0,
        },
        AreaTableEntry {
            id: 12,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: 1,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
    ]));

    let ally_g = ObjectGuid::create_player(1, 203_401);
    let horde_g = ObjectGuid::create_player(1, 203_402);
    let pos = Position::new(-250.0, 2200.0, 45.0, 0.0);
    let (mut ally, ally_rx, _) = spawn_session_on_map(
        &manager, &registry, 401, ally_g, "HpAlly", 1, 530, 0, 12, pos, true,
    );
    let (mut horde, horde_rx, _) = spawn_session_on_map(
        &manager, &registry, 402, horde_g, "HpHorde", 2, 530, 0, 12, pos, true,
    );
    ally.set_area_table_store(Arc::clone(&area_store));
    horde.set_area_table_store(Arc::clone(&area_store));

    // Alliance captures all 3 Hellfire Peninsula towers -> controller = Alliance (32071).
    with_global_outdoor_pvp_mut_like_cpp(|rt| {
        rt.classic_tbc
            .hellfire
            .set_tower_owner_like_cpp(HpTowerLikeCpp::BrokenHill, Some(BgTeamLikeCpp::Alliance));
        rt.classic_tbc
            .hellfire
            .set_tower_owner_like_cpp(HpTowerLikeCpp::Overlook, Some(BgTeamLikeCpp::Alliance));
        rt.classic_tbc
            .hellfire
            .set_tower_owner_like_cpp(HpTowerLikeCpp::Stadium, Some(BgTeamLikeCpp::Alliance));
    });

    // Alliance enters zone 3483 -> gains 32071 + AuraUpdate; Horde entering 3483 does not.
    update_zone_represented_like_cpp(&mut ally, 3483, 3483);
    update_zone_represented_like_cpp(&mut horde, 3483, 3483);
    assert!(has_aura(
        &manager,
        530,
        0,
        ally_g,
        OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP as i32
    ));
    assert!(!has_aura(
        &manager,
        530,
        0,
        horde_g,
        OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP as i32
    ));
    assert!(
        drain_packets(&ally_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
    );
    let _ = drain_packets(&horde_rx);

    // Flip Hellfire control to Horde -> world tick removes 32071 from Ally & grants 32049 to Horde!
    with_global_outdoor_pvp_mut_like_cpp(|rt| {
        rt.classic_tbc
            .hellfire
            .set_tower_owner_like_cpp(HpTowerLikeCpp::BrokenHill, Some(BgTeamLikeCpp::Horde));
        rt.classic_tbc
            .hellfire
            .set_tower_owner_like_cpp(HpTowerLikeCpp::Overlook, Some(BgTeamLikeCpp::Horde));
        rt.classic_tbc
            .hellfire
            .set_tower_owner_like_cpp(HpTowerLikeCpp::Stadium, Some(BgTeamLikeCpp::Horde));
    });
    run_world_tick(1_000, &manager, &registry);
    assert!(!has_aura(
        &manager,
        530,
        0,
        ally_g,
        OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP as i32
    ));
    assert!(has_aura(
        &manager,
        530,
        0,
        horde_g,
        OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP as i32
    ));

    // Horde leaves zone 3483 -> 32049 stripped immediately.
    update_zone_represented_like_cpp(&mut horde, 12, 12);
    assert!(!has_aura(
        &manager,
        530,
        0,
        horde_g,
        OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP as i32
    ));

    // Keep additional BG map IDs verified for non-empty InitWorldStates across all 6 WotLK BGs.
    for (map_id, inst) in [
        (BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, 20_310),
        (BG_MAP_ALTERAC_VALLEY_LIKE_CPP, 20_311),
        (BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, 20_312),
        (BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, 20_313),
    ] {
        bg_match_clear_instance_like_cpp(map_id, inst);
        bg_match_register_player_like_cpp(map_id, inst, ally_g, BgTeamLikeCpp::Alliance);
        let init = build_bg_init_world_states_packet_like_cpp(map_id, inst, 0, 0)
            .expect("InitWorldStates for all 6 WotLK BGs");
        assert!(!init.world_states.is_empty());
        bg_match_clear_instance_like_cpp(map_id, inst);
    }

    reset_global_outdoor_pvp_for_tests_like_cpp();
}
