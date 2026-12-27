// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.206 integration tests: Live Dynamic `WeatherMgr`, Zone Broadcasts,
//! Empty-Zone Cleanup, Aura-331 Restore, and GM `.wchange` (`WeatherMgr.cpp:30-104`,
//! `Weather.cpp:32-321`, `Map.cpp:3851-3945`, `cs_misc.cpp:1535-1559`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInfo,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{AppliedAuraRef, AuraApplicationLikeCpp, Player};
use wow_map::{
    MapKey, WEATHER_STATE_HEAVY_RAIN_LIKE_CPP, WEATHER_STATE_HEAVY_SNOW_LIKE_CPP,
    WeatherRuntimeConfigLikeCpp, WeatherSeasonChancesLikeCpp, WeatherTypeLikeCpp,
    WeatherZoneDataLikeCpp, remove_global_weather_zone_like_cpp,
    set_global_weather_config_like_cpp, upsert_global_weather_zone_like_cpp,
};
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::drain_and_broadcast_zone_weather_updates_like_cpp;
use wow_world_spell::AuraHostLikeCpp;
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_WEATHER_TEST_LOCK: Mutex<()> = Mutex::new(());

const ZONE_WEATHER_RAIN: u32 = 92_061;
const ZONE_WEATHER_OTHER: u32 = 92_062;
const ZONE_WEATHER_NONE: u32 = 92_063;
const SPELL_FORCE_WEATHER_AURA: i32 = 98_260;

fn build_force_weather_spell_store() -> Arc<SpellStore> {
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([(
        SPELL_FORCE_WEATHER_AURA as u32,
        0u8,
    )]);
    base.insert(
        SPELL_FORCE_WEATHER_AURA,
        SpellInfo {
            spell_id: SPELL_FORCE_WEATHER_AURA,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_base_points: 1,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(aura_types::SPELL_AURA_FORCE_WEATHER as i32),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        },
    );
    let eff = SpellEffectDb2Entry {
        id: 1,
        difficulty_id: 0,
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: aura_types::SPELL_AURA_FORCE_WEATHER as i16,
        effect_aura_period: 0,
        effect_base_points: 1,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_die_sides: 0,
        effect_item_type: 0,
        effect_mechanic: 0,
        effect_points_per_resource: 0.0,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: 0,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_misc_value: [8, 0],
        effect_radius_index: [0, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
        spell_id: SPELL_FORCE_WEATHER_AURA as u32,
    };
    let misc = SpellMiscEntry {
        id: 1,
        attributes: [0; 15],
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: 0,
        range_index: 0,
        school_mask: 1,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: SPELL_FORCE_WEATHER_AURA as u32,
    };
    Arc::new(
        base.hydrate_effective_core_db2_like_cpp(EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries([misc]),
            SpellEffectDb2Store::from_entries([eff]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        )),
    )
}

fn spawn_session_in_zone(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    spell_store: &Arc<SpellStore>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    security: u8,
    zone_id: u32,
) -> (WorldSession, flume::Receiver<Vec<u8>>, ObjectGuid) {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    player.set_zone_id_like_cpp(zone_id);
    player
        .gameplay_state_mut()
        .world_local
        .set_zone_area_like_cpp(zone_id, zone_id);

    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };

    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, _rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.to_string(),
        security,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);
    session.set_spell_store(Arc::clone(spell_store));

    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                u32::from(security),
                1,
                1,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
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

    (session, rx_inst, guid)
}

fn drain_weather_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u32, f32, bool)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        let mut pkt = WorldPacket::from_bytes(&bytes);
        if pkt.server_opcode() == Some(ServerOpcodes::Weather) {
            pkt.skip_opcode();
            let weather_id = pkt.read_uint32().unwrap();
            let intensity = pkt.read_float().unwrap();
            let abrupt = pkt.read_bit().unwrap();
            out.push((weather_id, intensity, abrupt));
        }
    }
    out
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<ServerOpcodes> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if let Some(op) = WorldPacket::from_bytes(&bytes).server_opcode() {
            out.push(op);
        }
    }
    out
}

fn build_chat_say_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_uint16(ClientOpcodes::ChatMessageSay as u16);
    w.write_int32(7); // LANG_COMMON
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false); // is_secure
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut pkt = WorldPacket::from_bytes(w.data());
    pkt.skip_opcode();
    pkt
}

fn install_force_weather_aura(canonical: &SharedCanonicalMapManager, player_guid: ObjectGuid) {
    let mut g = canonical.lock().unwrap();
    let p = g
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(player_guid)
        .unwrap();
    let auras = &mut p.unit_mut().subsystems_mut().auras;
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id: SPELL_FORCE_WEATHER_AURA,
        difficulty_id: 0,
        caster_guid: player_guid,
        slot: 12,
        duration_total: -1,
        duration_remaining: -1,
        stack_count: 1,
        aura_flags: 0x0100,
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 1,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: Some(8),
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });
    auras.applied_auras.push(AppliedAuraRef {
        spell_id: SPELL_FORCE_WEATHER_AURA as u32,
        caster_guid: player_guid,
        slot: 12,
        effect_mask: 1,
    });
}

#[tokio::test]
async fn dynamic_weather_mgr_zone_broadcast_empty_cleanup_aura_restore_and_wchange() {
    let _guard = GLOBAL_WEATHER_TEST_LOCK.lock().unwrap();
    set_global_weather_config_like_cpp(WeatherRuntimeConfigLikeCpp {
        enabled: true,
        change_interval_ms: 2_000,
    });
    upsert_global_weather_zone_like_cpp(WeatherZoneDataLikeCpp {
        zone_id: ZONE_WEATHER_RAIN,
        seasons: [WeatherSeasonChancesLikeCpp::sanitized_like_cpp(100, 0, 0); 4],
        script_name: String::new(),
    });
    remove_global_weather_zone_like_cpp(ZONE_WEATHER_NONE);

    let spell_store = build_force_weather_spell_store();
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let (mut gm_session, gm_rx, _gm_guid) = spawn_session_in_zone(
        &canonical,
        &registry,
        &spell_store,
        2061,
        20_601,
        "WeatherGM",
        3,
        ZONE_WEATHER_RAIN,
    );
    let (mut normal_session, normal_rx, _normal_guid) = spawn_session_in_zone(
        &canonical,
        &registry,
        &spell_store,
        2062,
        20_602,
        "WeatherPlayer",
        0,
        ZONE_WEATHER_RAIN,
    );
    let (mut forced_session, forced_rx, forced_guid) = spawn_session_in_zone(
        &canonical,
        &registry,
        &spell_store,
        2063,
        20_603,
        "ForcedPlayer",
        0,
        ZONE_WEATHER_RAIN,
    );
    let (_other_session, other_rx, _other_guid) = spawn_session_in_zone(
        &canonical,
        &registry,
        &spell_store,
        2064,
        20_604,
        "OtherZonePlayer",
        0,
        ZONE_WEATHER_OTHER,
    );
    install_force_weather_aura(&canonical, forced_guid);

    // 1. Zone without game_weather row sends nothing; configured zone lazily creates DefaultWeather.
    assert!(
        !SessionHubHostLikeCpp::hub_ref(&normal_session)
            .send_zone_weather_for_current_map_like_cpp(ZONE_WEATHER_NONE)
    );
    assert!(
        SessionHubHostLikeCpp::hub_ref(&normal_session)
            .send_zone_weather_for_current_map_like_cpp(ZONE_WEATHER_RAIN)
    );
    assert_eq!(drain_weather_packets(&normal_rx).len(), 1);
    drain_opcodes(&gm_rx);
    drain_opcodes(&forced_rx);
    drain_opcodes(&other_rx);

    // 2. Non-GM typing `.wchange 2 0.85` is NOT treated as a GM command -> weather untouched!
    let say_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageSay)
        .expect("ChatMessageSay registered");
    (say_entry.handler)(
        &mut normal_session,
        &catalogs,
        build_chat_say_packet(".wchange 2 0.85"),
    )
    .await;
    assert!(drain_weather_packets(&gm_rx).is_empty());
    assert!(drain_weather_packets(&normal_rx).is_empty());

    // 3. GM typing `.wchange 2 0.85` switches zone to Heavy Snow (8), broadcasts SMSG_WEATHER
    //    to GM + normal_player in ZONE_WEATHER_RAIN, skips forced_player (aura 331) and other_zone!
    (say_entry.handler)(
        &mut gm_session,
        &catalogs,
        build_chat_say_packet(".wchange 2 0.85"),
    )
    .await;
    let gm_weather = drain_weather_packets(&gm_rx);
    let normal_weather = drain_weather_packets(&normal_rx);
    let forced_weather = drain_weather_packets(&forced_rx);
    let other_weather = drain_weather_packets(&other_rx);
    assert_eq!(gm_weather.len(), 1);
    assert_eq!(gm_weather[0].0, WEATHER_STATE_HEAVY_SNOW_LIKE_CPP);
    assert!((gm_weather[0].1 - 0.85).abs() < 1e-4);
    assert_eq!(normal_weather.len(), 1);
    assert_eq!(normal_weather[0].0, WEATHER_STATE_HEAVY_SNOW_LIKE_CPP);
    assert!(
        forced_weather.is_empty(),
        "player carrying SPELL_AURA_FORCE_WEATHER (331) must be skipped on dynamic weather updates"
    );
    assert!(
        other_weather.is_empty(),
        "players in other zones must not receive ZONE_WEATHER_RAIN broadcasts"
    );

    // 4. Removing aura 331 restores active dynamic DefaultWeather (Heavy Snow 8), NOT Fine (0)!
    assert!(forced_session.remove_aura(12).is_ok());
    let restored_weather = drain_weather_packets(&forced_rx);
    assert_eq!(
        restored_weather.len(),
        1,
        "removing aura 331 must restore active zone weather via SMSG_WEATHER"
    );
    assert_eq!(restored_weather[0].0, WEATHER_STATE_HEAVY_SNOW_LIKE_CPP);
    assert!((restored_weather[0].1 - 0.85).abs() < 1e-4);

    // 5. Scripted `Map::set_zone_weather_like_cpp` takes precedence over DefaultWeather
    //    and broadcasts live via `drain_and_broadcast_zone_weather_updates_like_cpp`.
    install_force_weather_aura(&canonical, forced_guid);
    {
        let mut g = canonical.lock().unwrap();
        g.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .set_zone_weather_like_cpp(ZONE_WEATHER_RAIN, WEATHER_STATE_HEAVY_RAIN_LIKE_CPP, 0.90);
    }
    let delivered = drain_and_broadcast_zone_weather_updates_like_cpp(
        &canonical,
        &registry,
        Some(&spell_store),
    );
    assert!(delivered >= 2);
    assert_eq!(
        drain_weather_packets(&normal_rx)[0].0,
        WEATHER_STATE_HEAVY_RAIN_LIKE_CPP
    );
    let _ = drain_weather_packets(&forced_rx);
    assert!(forced_session.remove_aura(12).is_ok());
    let restored_override = drain_weather_packets(&forced_rx);
    assert_eq!(restored_override.len(), 1);
    assert_eq!(restored_override[0].0, WEATHER_STATE_HEAVY_RAIN_LIKE_CPP);

    // 6. Empty-zone destruction (`Weather.cpp:58-60, 219-220`): a dynamic weather transition
    //    in an empty zone with 0 players destroys its `DefaultWeather` cleanly!
    const ZONE_EMPTY: u32 = 92_065;
    upsert_global_weather_zone_like_cpp(WeatherZoneDataLikeCpp {
        zone_id: ZONE_EMPTY,
        seasons: [WeatherSeasonChancesLikeCpp::sanitized_like_cpp(100, 0, 0); 4],
        script_name: String::new(),
    });
    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        assert!(
            map.set_zone_default_weather_like_cpp(ZONE_EMPTY, WeatherTypeLikeCpp::Rain, 0.75, 0)
                .is_some()
        );
        assert!(
            map.represented_zone_dynamic_info_like_cpp(ZONE_EMPTY)
                .and_then(|z| z.default_weather.as_ref())
                .is_some()
        );
    }
    let empty_delivered = drain_and_broadcast_zone_weather_updates_like_cpp(
        &canonical,
        &registry,
        Some(&spell_store),
    );
    assert_eq!(empty_delivered, 0);
    {
        let g = canonical.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        assert!(
            map.represented_zone_dynamic_info_like_cpp(ZONE_EMPTY)
                .and_then(|z| z.default_weather.as_ref())
                .is_none(),
            "dynamic DefaultWeather must destroy itself when 0 players occupy the zone"
        );
    }

    // 7. ActivateWeather=false rejects GM `.wchange` with system message and no weather packet.
    set_global_weather_config_like_cpp(WeatherRuntimeConfigLikeCpp {
        enabled: false,
        change_interval_ms: 600_000,
    });
    drain_opcodes(&gm_rx);
    (say_entry.handler)(
        &mut gm_session,
        &catalogs,
        build_chat_say_packet(".wchange 1 0.5"),
    )
    .await;
    assert!(drain_weather_packets(&gm_rx).is_empty());

    // Cleanup global test state.
    set_global_weather_config_like_cpp(WeatherRuntimeConfigLikeCpp::default());
    remove_global_weather_zone_like_cpp(ZONE_WEATHER_RAIN);
    remove_global_weather_zone_like_cpp(ZONE_EMPTY);
}
