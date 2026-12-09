// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#63` (`HandleMoveInitActiveMoverComplete`,
//! vehicle passenger early-return & transport preservation, `CMSG_MOVE_FALL_LAND`
//! taxi flight guard, and `CMSG_MOVE_JUMP` -> `PROC_FLAG_JUMP` proc dispatch)
//! compiled WITHOUT `cfg(test)` or `test-fixtures`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell::{
    PROC_FLAG_JUMP_LIKE_CPP, PROC_SPELL_TYPE_MASK_ALL_LIKE_CPP, SpellEffectInfo, SpellInfo,
    SpellProcEntryLikeCpp, SpellProcKeyLikeCpp, SpellProcStoreLikeCpp,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    CurrencyTypesStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore,
    SpellCastCostStoreLikeCpp, SpellCategoryStore, SpellChainStoreLikeCpp, SpellClassOptionsStore,
    SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp, SpellXSpellVisualStore,
    VEHICLE_SEAT_FLAG_ALLOW_TURNING,
};
use wow_entities::{AuraApplicationLikeCpp, MapObjectRecord, ObjectNotifyFlags, Player, Unit};
use wow_map::{MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::movement::{MovementInfo, TransportInfo};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::entity_update_bridge::player_values_update_to_packet;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME_LIKE_CPP, SessionHubHostLikeCpp, SessionState,
    game_time_ms_like_cpp,
};

const MAP_ID: u32 = 0;
const JUMP_PROC_AURA_SPELL_ID: i32 = 91_001;
const JUMP_PROC_BUFF_SPELL_ID: i32 = 91_002;
const TURNING_INTERRUPT_AURA_SPELL_ID: i32 = 91_003;

fn move_init_packet(ticks: u32) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(ClientOpcodes::MoveInitActiveMoverComplete as u16);
    pkt.write_uint32(ticks);
    pkt.reset_read();
    let _ = pkt.read_uint16();
    pkt
}

fn movement_packet(opcode: ClientOpcodes, info: &MovementInfo) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(opcode as u16);
    info.write(&mut pkt);
    pkt.reset_read();
    let _ = pkt.read_uint16();
    pkt
}

fn aura_spell_info(spell_id: i32, aura_type: i32, trigger_spell: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_APPLY_AURA,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: aura_type,
            effect_trigger_spell: trigger_spell,
            ..Default::default()
        }],
    }
}

fn test_vehicle_guid(entry: u32, counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Vehicle, 0, 1, MAP_ID as u16, 0, entry, counter)
}

struct MovementFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    player_handle: PlayerHandle,
    observer_cmd_rx: flume::Receiver<wow_world_core::session::mailbox::SessionCommand>,
}

impl MovementFixture {
    fn new(start_pos: Position) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            77,
            "MovementTester".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            packet_rx,
            send_tx.clone(),
            build_dispatch_table(),
        );

        let player_guid = ObjectGuid::create_player(1, 8801);
        let observer_guid = ObjectGuid::create_player(1, 8802);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(MAP_ID, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
            player.unit_mut().world_mut().relocate(start_pos);
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_max_health(100);
            player.unit_mut().set_health(100);
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player.clear_data_changes();
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        let registry = Arc::new(PlayerRegistry::new());
        let (observer_send_tx, _observer_send_rx) = flume::unbounded();
        let (observer_cmd_tx, observer_cmd_rx) = flume::unbounded();
        registry.register_or_replace(
            observer_guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new("Observer", 78, 0, 1, 1, 0, 2),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: MAP_ID as u16,
                    instance_id: 0,
                    position: start_pos,
                    is_in_world: true,
                    level: 80,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx: observer_send_tx.clone(),
                realm_send_tx: observer_send_tx,
                command_tx: observer_cmd_tx,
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

        let (self_cmd_tx, _self_cmd_rx) = flume::unbounded();
        registry.register_or_replace(
            player_guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new("MovementTester", 77, 0, 1, 1, 0, 2),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: MAP_ID as u16,
                    instance_id: 0,
                    position: start_pos,
                    is_in_world: true,
                    level: 80,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx: send_tx.clone(),
                realm_send_tx: send_tx,
                command_tx: self_cmd_tx,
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

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
            core.player_registry = Some(registry);
        }
        session.set_state(SessionState::LoggedIn);

        session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
            id: MAP_ID,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
        session.set_currency_types_store(Arc::new(CurrencyTypesStore::from_entries([])));
        session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
        session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
        wow_world::session::install_serverside_spell_catalog(
            &mut session,
            Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
        );
        session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
            spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
            ..Default::default()
        });

        let specs = [
            (
                1u32,
                JUMP_PROC_AURA_SPELL_ID,
                42i32, // SPELL_AURA_PROC_TRIGGER_SPELL
                JUMP_PROC_BUFF_SPELL_ID,
            ),
            (2, JUMP_PROC_BUFF_SPELL_ID, 4, 0),
            (3, TURNING_INTERRUPT_AURA_SPELL_ID, 4, 0),
        ];
        let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
            specs.iter().map(|(_, sid, ..)| (*sid as u32, 0)),
        );
        let mut categories = Vec::new();
        let mut miscs = Vec::new();
        let mut effects = Vec::new();
        for (idx, sid, aura_type, trigger_spell) in specs {
            spell_store.insert(sid, aura_spell_info(sid, aura_type, trigger_spell));
            categories.push(SpellCategoriesEntry {
                id: idx,
                difficulty_id: 0,
                category: 0,
                defense_type: 0,
                dispel_type: 0,
                mechanic: 0,
                prevention_type: 0,
                start_recovery_category: 0,
                charge_category: 0,
                spell_id: sid as u32,
            });
            miscs.push(SpellMiscEntry {
                id: idx,
                attributes: [0; 15],
                difficulty_id: 0,
                casting_time_index: 0,
                spell_id: sid as u32,
                ..Default::default()
            });
            effects.push(SpellEffectDb2Entry {
                id: idx,
                difficulty_id: 0,
                effect_index: 0,
                effect: SPELL_EFFECT_APPLY_AURA,
                effect_amplitude: 0.0,
                effect_attributes: 0,
                effect_aura: aura_type as i16,
                effect_aura_period: 0,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                effect_chain_amplitude: 0.0,
                effect_chain_targets: 0,
                effect_die_sides: 0,
                effect_item_type: 0,
                effect_mechanic: 0,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: trigger_spell,
                bonus_coefficient_from_ap: 0.0,
                pvp_multiplier: 0.0,
                coefficient: 0.0,
                variance: 0.0,
                resource_coefficient: 0.0,
                group_size_base_points_coefficient: 0.0,
                effect_misc_value: [0; 2],
                effect_radius_index: [0; 2],
                effect_spell_class_mask: [0; 4],
                implicit_target: [1, 0], // TARGET_UNIT_CASTER
                spell_id: sid as u32,
            });
        }
        let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        );
        spell_store = spell_store.hydrate_effective_core_db2_like_cpp(effective);
        spell_store.install_effective_cast_costs_like_cpp(
            SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp([], []),
        );
        session.set_spell_store(Arc::new(spell_store));
        session.set_spell_chain_store(Arc::new(SpellChainStoreLikeCpp::default()));
        session.set_spell_group_store(Arc::new(SpellGroupStoreLikeCpp::default()));
        session
            .set_spell_group_stack_rule_store(Arc::new(SpellGroupStackRuleStoreLikeCpp::default()));

        let mut proc_store = SpellProcStoreLikeCpp::default();
        proc_store.proc_entries_by_spell_and_difficulty.insert(
            SpellProcKeyLikeCpp {
                spell_id: JUMP_PROC_AURA_SPELL_ID as u32,
                difficulty: 0,
            },
            SpellProcEntryLikeCpp {
                school_mask: 0,
                spell_family_name: 0,
                spell_family_mask: [0; 4],
                proc_flags: [PROC_FLAG_JUMP_LIKE_CPP, 0],
                spell_type_mask: PROC_SPELL_TYPE_MASK_ALL_LIKE_CPP,
                spell_phase_mask: 0,
                hit_mask: 0,
                attributes_mask: 0,
                disable_effects_mask: 0,
                procs_per_minute: 0.0,
                chance: 100.0,
                cooldown_ms: 0,
                charges: 0,
            },
        );
        session.set_spell_proc_store(Arc::new(proc_store));
        assert!(wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true));
        session
            .hub_mut()
            .set_player_moved_unit_guid_like_cpp(player_guid);

        let catalogs = SessionHandlerCatalogsLikeCpp::default();

        Self {
            session,
            catalogs,
            manager,
            send_rx,
            player_guid,
            player_handle: handle,
            observer_cmd_rx,
        }
    }

    async fn dispatch(&mut self, opcode: ClientOpcodes, pkt: WorldPacket) {
        let entry = registered_handler_entries_like_cpp()
            .find(|e| e.opcode == opcode)
            .unwrap_or_else(|| panic!("opcode {opcode:?} must be registered"));
        (entry.handler)(&mut self.session, &self.catalogs, pkt).await;
    }

    fn drain_opcodes(&self) -> Vec<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        while let Ok(raw) = self.send_rx.try_recv() {
            if raw.len() >= 2 {
                let op = u16::from_le_bytes([raw[0], raw[1]]);
                out.push((op, raw[2..].to_vec()));
            }
        }
        out
    }
}

#[tokio::test]
async fn move_init_active_mover_complete_matches_cpp_wrapping_dirty_fields_and_visibility() {
    let mut fx = MovementFixture::new(Position::new(10.0, 20.0, 30.0, 0.0));
    let mut target_unit = Unit::new(false);
    target_unit
        .world_mut()
        .object_mut()
        .create(ObjectGuid::create_player(1, 9999));
    target_unit.world_mut().set_map(MAP_ID, 0).unwrap();
    target_unit
        .world_mut()
        .relocate(Position::new(12.0, 20.0, 30.0, 0.0));
    target_unit.world_mut().object_mut().add_to_world();

    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |player| {
            player
                .unit_mut()
                .set_seer_can_never_see_target_like_cpp(true);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .reset_all_notifies();
            player.clear_data_changes();
        })
        .unwrap();
    }

    let can_see_before = {
        let mgr = fx.manager.lock().unwrap();
        mgr.with_player_like_cpp(fx.player_handle, |player| {
            player
                .unit()
                .can_see_or_detect_unit_like_cpp(&target_unit, false, false, false)
        })
        .unwrap()
    };
    assert!(
        !can_see_before,
        "player without OVERRIDE_TRANSPORT_SERVER_TIME must not see targets yet"
    );

    let before = game_time_ms_like_cpp();
    // `u32::MAX` forces wrapping underflow (`game_time_ms - u32::MAX == game_time_ms + 1`);
    // `saturating_sub` would wrongly clamp to 0.
    fx.dispatch(
        ClientOpcodes::MoveInitActiveMoverComplete,
        move_init_packet(u32::MAX),
    )
    .await;
    let after = game_time_ms_like_cpp();

    // C++ marks dirty UpdateFields for the normal update pass; no standalone UpdateObject here.
    let immediate_packets = fx.drain_opcodes();
    assert!(
        immediate_packets.is_empty(),
        "HandleMoveInitActiveMoverComplete must not send an immediate standalone SMSG_UPDATE_OBJECT; got {:?}",
        immediate_packets
            .iter()
            .map(|(op, _)| *op)
            .collect::<Vec<_>>()
    );

    let (local_flags, transport_time, notify_vis, can_see_after, values_update) = {
        let mgr = fx.manager.lock().unwrap();
        mgr.with_player_like_cpp(fx.player_handle, |player| {
            (
                player.gameplay_state().active_local_flags,
                player.gameplay_state().active_transport_server_time,
                player
                    .unit()
                    .world()
                    .object()
                    .is_need_notify(ObjectNotifyFlags::VISIBILITY_CHANGED),
                player
                    .unit()
                    .can_see_or_detect_unit_like_cpp(&target_unit, false, false, false),
                player.values_update(true),
            )
        })
        .unwrap()
    };

    assert_ne!(
        local_flags & PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME_LIKE_CPP,
        0,
        "PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME must be set"
    );
    let expected_min = before.wrapping_sub(u32::MAX) as i32;
    let expected_max = after.wrapping_sub(u32::MAX) as i32;
    assert!(
        transport_time >= expected_min && transport_time <= expected_max,
        "TransportServerTime must use uint32 wrapping subtraction (got {transport_time}, expected in {expected_min}..={expected_max})"
    );
    assert!(
        notify_vis,
        "HandleMoveInitActiveMoverComplete must mark ObjectNotifyFlags::VISIBILITY_CHANGED"
    );
    assert!(
        can_see_after,
        "setting PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME must clear seer_can_never_see_target directly on Player"
    );

    let active_delta = values_update
        .active_player_data
        .as_ref()
        .expect("ActivePlayerData must be dirty after MoveInitActiveMoverComplete");
    assert!(active_delta.mask.is_set(38), "LocalFlags parent bit 38");
    assert!(active_delta.mask.is_set(69), "LocalFlags bit 69");
    assert!(
        active_delta.mask.is_set(102),
        "TransportServerTime parent bit 102 (UpdateFields.h:734)"
    );
    assert!(
        active_delta.mask.is_set(118),
        "TransportServerTime bit 118 (UpdateFields.h:734)"
    );
    assert_eq!(active_delta.local_flags, local_flags);
    assert_eq!(active_delta.transport_server_time, transport_time);

    let packet_update = player_values_update_to_packet(&values_update)
        .expect("player values update must convert to packet update");
    let pkt_active = packet_update
        .active_player_data
        .expect("packet update must carry ActivePlayerData");
    assert_eq!(pkt_active.local_flags, local_flags);
    assert_eq!(pkt_active.transport_server_time, transport_time);
}

#[tokio::test]
async fn vehicle_passenger_without_allow_turning_returns_early_and_preserves_transport_info() {
    let start_pos = Position::new(10.0, 20.0, 30.0, 0.5);
    let mut fx = MovementFixture::new(start_pos);
    let vehicle_guid = test_vehicle_guid(5500, 1);

    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |player| {
            // Passenger seated on a vehicle WITHOUT VEHICLE_SEAT_FLAG_ALLOW_TURNING.
            player.set_vehicle_seat_like_cpp(Some(0), Some(1234));
        })
        .unwrap();
    }

    let info = MovementInfo {
        guid: fx.player_guid,
        time: 5_000,
        position: Position::new(15.0, 25.0, 35.0, 2.25),
        transport: Some(TransportInfo {
            guid: vehicle_guid,
            x: 1.0,
            y: 2.0,
            z: 3.0,
            o: 0.25,
            seat: 0,
            time: 100,
            prev_time: None,
            vehicle_id: Some(5500),
        }),
        ..MovementInfo::default()
    };

    fx.dispatch(
        ClientOpcodes::MoveHeartbeat,
        movement_packet(ClientOpcodes::MoveHeartbeat, &info),
    )
    .await;

    let (pos_after, transport_after) = {
        let mgr = fx.manager.lock().unwrap();
        mgr.with_player_like_cpp(fx.player_handle, |player| {
            (
                player.unit().world().position(),
                player.gameplay_state().transport.clone(),
            )
        })
        .unwrap()
    };

    assert_eq!(
        pos_after, start_pos,
        "vehicle passenger without ALLOW_TURNING must not update position or orientation"
    );
    assert_eq!(
        transport_after.as_ref().map(|t| t.guid),
        Some(vehicle_guid),
        "C++ MovementHandler.cpp:385 preserves transport info while on a vehicle"
    );
    assert!(
        fx.observer_cmd_rx.try_recv().is_err(),
        "C++ MovementHandler.cpp:421 returns before MoveUpdate broadcast for any vehicle passenger"
    );
}

#[tokio::test]
async fn vehicle_passenger_with_allow_turning_updates_only_orientation_and_interrupts_turning_auras()
 {
    let start_pos = Position::new(10.0, 20.0, 30.0, 0.5);
    let mut fx = MovementFixture::new(start_pos);
    let vehicle_guid = test_vehicle_guid(5500, 1);

    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |player| {
            player.set_vehicle_seat_like_cpp(Some(VEHICLE_SEAT_FLAG_ALLOW_TURNING), Some(1235));
            player
                .unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                    spell_id: TURNING_INTERRUPT_AURA_SPELL_ID,
                    difficulty_id: 0,
                    caster_guid: fx.player_guid,
                    slot: 0,
                    duration_total: 30_000,
                    duration_remaining: 30_000,
                    stack_count: 1,
                    aura_flags: 0x01,
                    effect_mask: 0x01,
                    aura_interrupt_flags:
                        wow_world_entities::SPELL_AURA_INTERRUPT_FLAG_TURNING_LIKE_CPP,
                    aura_interrupt_flags2: 0,
                    represented_effect: None,
                    represented_amount: 0,
                    represented_effect_amounts: Vec::new(),
                    represented_misc_value: None,
                    represented_multiplier: 1.0,
                    applied_at: std::time::Instant::now(),
                });
        })
        .unwrap();
    }

    let info = MovementInfo {
        guid: fx.player_guid,
        time: 6_000,
        position: Position::new(18.0, 28.0, 38.0, 2.75),
        transport: Some(TransportInfo {
            guid: vehicle_guid,
            x: 1.0,
            y: 2.0,
            z: 3.0,
            o: 0.25,
            seat: 1,
            time: 100,
            prev_time: None,
            vehicle_id: Some(5500),
        }),
        ..MovementInfo::default()
    };

    fx.dispatch(
        ClientOpcodes::MoveHeartbeat,
        movement_packet(ClientOpcodes::MoveHeartbeat, &info),
    )
    .await;

    let (pos_after, has_turning_aura) = {
        let mgr = fx.manager.lock().unwrap();
        mgr.with_player_like_cpp(fx.player_handle, |player| {
            (
                player.unit().world().position(),
                player
                    .unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == TURNING_INTERRUPT_AURA_SPELL_ID),
            )
        })
        .unwrap()
    };

    assert_eq!(
        pos_after,
        Position::new(start_pos.x, start_pos.y, start_pos.z, 2.75),
        "ALLOW_TURNING passenger updates only orientation; vehicle remains authoritative for x/y/z"
    );
    assert!(
        !has_turning_aura,
        "ALLOW_TURNING orientation change must interrupt SpellAuraInterruptFlags::Turning auras"
    );
    assert!(
        fx.observer_cmd_rx.try_recv().is_err(),
        "ALLOW_TURNING passenger returns before MoveUpdate broadcast"
    );
}

#[tokio::test]
async fn move_fall_land_ignored_while_in_taxi_flight() {
    let start_pos = Position::new(10.0, 20.0, 200.0, 0.0);
    let mut fx = MovementFixture::new(start_pos);

    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |player| {
            player.set_fall_information_like_cpp(0, 200.0);
            player
                .gameplay_state_mut()
                .taxi
                .replace_destinations_like_cpp(vec![1, 2]);
        })
        .unwrap();
    }

    let info = MovementInfo {
        guid: fx.player_guid,
        time: 7_000,
        position: Position::new(10.0, 20.0, 10.0, 0.0),
        ..MovementInfo::default()
    };

    fx.dispatch(
        ClientOpcodes::MoveFallLand,
        movement_packet(ClientOpcodes::MoveFallLand, &info),
    )
    .await;

    let health_after = {
        let mgr = fx.manager.lock().unwrap();
        mgr.with_player_like_cpp(fx.player_handle, |player| player.unit().data().health)
            .unwrap()
    };
    let packets = fx.drain_opcodes();
    assert_eq!(
        health_after, 100,
        "C++ MovementHandler.cpp:392 ignores HandleFall while plrMover->IsInFlight()"
    );
    assert!(
        !packets
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::EnvironmentalDamageLog as u16),
        "no fall damage log may be emitted while in taxi flight"
    );
}

#[tokio::test]
async fn move_jump_triggers_proc_flag_jump_auras_in_production() {
    let start_pos = Position::new(10.0, 20.0, 30.0, 0.0);
    let mut fx = MovementFixture::new(start_pos);

    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |player| {
            player
                .unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                    spell_id: JUMP_PROC_AURA_SPELL_ID,
                    difficulty_id: 0,
                    caster_guid: fx.player_guid,
                    slot: 0,
                    duration_total: 60_000,
                    duration_remaining: 60_000,
                    stack_count: 1,
                    aura_flags: 0x01,
                    effect_mask: 0x01,
                    aura_interrupt_flags: 0,
                    aura_interrupt_flags2: 0,
                    represented_effect: None,
                    represented_amount: 0,
                    represented_effect_amounts: Vec::new(),
                    represented_misc_value: None,
                    represented_multiplier: 1.0,
                    applied_at: std::time::Instant::now(),
                });
        })
        .unwrap();
    }

    let info = MovementInfo {
        guid: fx.player_guid,
        time: 8_000,
        position: Position::new(10.0, 20.0, 30.5, 0.0),
        ..MovementInfo::default()
    };

    fx.dispatch(
        ClientOpcodes::MoveJump,
        movement_packet(ClientOpcodes::MoveJump, &info),
    )
    .await;

    let active_spells: Vec<i32> = {
        let mgr = fx.manager.lock().unwrap();
        mgr.with_player_like_cpp(fx.player_handle, |player| {
            player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .map(|a| a.spell_id)
                .collect()
        })
        .unwrap()
    };

    assert!(
        active_spells.contains(&JUMP_PROC_BUFF_SPELL_ID),
        "CMSG_MOVE_JUMP must dispatch PROC_FLAG_JUMP aura procs in production; active spells: {active_spells:?}"
    );
}
