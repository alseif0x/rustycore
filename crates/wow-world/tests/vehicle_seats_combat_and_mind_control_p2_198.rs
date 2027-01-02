// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.198 integration tests:
//! 1. Live multi-seat vehicle boarding (`SPELL_AURA_CONTROL_VEHICLE = 236`),
//!    `OnCancelExpectedRideVehicleAura` (`0x26E6`), `ControlUpdate` (`0x2647`,
//!    `CONNECTION_TYPE_REALM`), `VehicleSpellInitialize` (`i + 8` buttons,
//!    `SPELL_ATTR5_NOT_AVAILABLE_WHILE_CHARMED` filter), live vehicle combat via
//!    `CMSG_PET_ACTION`, seat switching, passenger ejection,
//!    `CMSG_RIDE_VEHICLE_INTERACT`, and lethal vehicle creature death auto-eject.
//! 2. Live Mind Control / Possess / Charm / Pet Possess (`MOD_POSSESS = 2`,
//!    `MOD_CHARM = 6`, `AOE_CHARM = 177`, `MOD_POSSESS_PET = 378`): faction
//!    swap/restore, `UNIT_FLAG_POSSESSED`/`REMOVE_CLIENT_CONTROL`, `ThreatClear`
//!    (`REALM`), `ControlUpdate` (`REALM`), spell bars (`Possess`/`Charm`/pet-bar
//!    restore), creature aura expiry & player aura removal cleanup.
//! 3. Player native death (`player_death.rs`) and logout (`cleanup.rs`) cleanup
//!    retiring the `player_death.rs:323-338` vehicle/charm native-death blocker.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes, UnitFlags, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::vehicle::{
    VEHICLE_SEAT_FLAG_B_EJECTABLE, VEHICLE_SEAT_FLAG_CAN_CONTROL,
    VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT, VEHICLE_SEAT_FLAG_CAN_SWITCH, VehicleEntry,
    VehicleSeatEntry, VehicleSeatStore, VehicleStore,
};
use wow_data::{
    CreatureTemplateLifecycleModelLikeCpp, CreatureTemplateLifecycleRecordLikeCpp,
    CreatureTemplateLifecycleStoreLikeCpp, EffectiveCoreSpellDb2StoresLikeCpp,
    ServersideSpellStoreLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    ACT_COMMAND_LIKE_CPP, ACT_ENABLED_LIKE_CPP, CharmType, Creature, CreatureCombatLogStatsLikeCpp,
    MapObjectRecord, Pet, PetType, Player, PlayerDeathOperationContext, SpellCastMetadata,
    UNIT_MASK_VEHICLE, make_unit_action_button_like_cpp,
};
use wow_map::MapKey;
use wow_packet::packets::pet::{COMMAND_ABANDON_LIKE_CPP, COMMAND_ATTACK_LIKE_CPP};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_packet::packets::vehicle::{
    EjectPassenger, RequestVehicleNextSeat, RequestVehicleSwitchSeat, RideVehicleInteract,
};
use wow_packet::world_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_application::{cleanup_shared_runtime_state, player_aura_application_cx_like_cpp};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_entities::{
    CombatHandlerCxLikeCpp, CreatureSpawnCatalogsLikeCpp, PlayerMovementHostLikeCpp,
    VehicleHandlerCxLikeCpp, complete_represented_creature_death_state_after_kill_hooks_like_cpp,
    ensure_creature_vehicle_kit_on_map_like_cpp, handle_request_vehicle_switch_seat,
    handle_ride_vehicle_interact,
};
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    on_creature_auras_expired_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const VEHICLE_ID_SIEGE: u32 = 9_100;
const SEAT_DRIVER: u32 = 9_200;
const SEAT_GUNNER: u32 = 9_201;
const SEAT_LOCKED: u32 = 9_202;

const SPELL_RIDE_SEAT0: i32 = 98_301;
const SPELL_RIDE_ANY: i32 = 98_308;
const SPELL_VEH_CANNON: i32 = 98_302;
const SPELL_VEH_BLOCKED_CHARM: i32 = 98_303;
const SPELL_MOD_POSSESS: i32 = 98_304;
const SPELL_MOD_CHARM: i32 = 98_305;
const SPELL_AOE_CHARM: i32 = 98_306;
const SPELL_MOD_POSSESS_PET: i32 = 98_307;

struct P2198Stores {
    spell: Arc<SpellStore>,
    misc: Arc<SpellMiscStore>,
    duration: Arc<SpellDurationStore>,
    vehicle: Arc<VehicleStore>,
    vehicle_seat: Arc<VehicleSeatStore>,
}

fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i16,
    bp: i32,
    implicit0: i16,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: aura,
        effect_aura_period: 0,
        effect_base_points: bp,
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
        effect_misc_value: [0, 0],
        effect_radius_index: [0, 0],
        effect_spell_class_mask: [0; 4],
        implicit_target: [implicit0, 0],
        spell_id: spell_id as u32,
    }
}

fn db2_misc(id: u32, spell_id: i32, attrs: [i32; 15], dur_idx: u16) -> SpellMiscEntry {
    SpellMiscEntry {
        id,
        attributes: attrs,
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: dur_idx,
        range_index: 0,
        school_mask: 0x01,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: spell_id as u32,
    }
}

fn build_stores() -> P2198Stores {
    use aura_types as at;
    use spell_effect_types as et;

    let mut not_while_charmed = [0i32; 15];
    not_while_charmed[5] = 0x0000_0020; // SPELL_ATTR5_NOT_AVAILABLE_WHILE_CHARMED

    let db2_effects = vec![
        db2_eff(
            1,
            SPELL_RIDE_SEAT0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_CONTROL_VEHICLE as i16,
            1,
            21,
        ),
        db2_eff(
            8,
            SPELL_RIDE_ANY,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_CONTROL_VEHICLE as i16,
            0,
            21,
        ),
        db2_eff(
            2,
            SPELL_VEH_CANNON,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            250,
            6,
        ),
        db2_eff(
            3,
            SPELL_VEH_BLOCKED_CHARM,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            6,
        ),
        db2_eff(
            4,
            SPELL_MOD_POSSESS,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_POSSESS as i16,
            80,
            6,
        ),
        db2_eff(
            5,
            SPELL_MOD_CHARM,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_CHARM as i16,
            80,
            6,
        ),
        db2_eff(
            6,
            SPELL_AOE_CHARM,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_AOE_CHARM as i16,
            80,
            6,
        ),
        db2_eff(
            7,
            SPELL_MOD_POSSESS_PET,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_POSSESS_PET as i16,
            0,
            1,
        ),
    ];
    let misc_entries = vec![
        db2_misc(1, SPELL_RIDE_SEAT0, [0; 15], 1),
        db2_misc(8, SPELL_RIDE_ANY, [0; 15], 1),
        db2_misc(2, SPELL_VEH_CANNON, [0; 15], 0),
        db2_misc(3, SPELL_VEH_BLOCKED_CHARM, not_while_charmed, 0),
        db2_misc(4, SPELL_MOD_POSSESS, [0; 15], 1),
        db2_misc(5, SPELL_MOD_CHARM, [0; 15], 1),
        db2_misc(6, SPELL_AOE_CHARM, [0; 15], 1),
        db2_misc(7, SPELL_MOD_POSSESS_PET, [0; 15], 1),
    ];
    let all_ids = [
        SPELL_RIDE_SEAT0,
        SPELL_RIDE_ANY,
        SPELL_VEH_CANNON,
        SPELL_VEH_BLOCKED_CHARM,
        SPELL_MOD_POSSESS,
        SPELL_MOD_CHARM,
        SPELL_AOE_CHARM,
        SPELL_MOD_POSSESS_PET,
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        all_ids.iter().map(|&sid| (sid as u32, 0u8)),
    );
    for sid in all_ids {
        base.insert(
            sid,
            wow_data::SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: 0,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                aura_type: None,
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: Vec::new(),
            },
        );
    }
    let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries.clone()),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let duration = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 60_000,
        duration_per_level: 0,
        max_duration: 60_000,
    }]));
    let vehicle = Arc::new(VehicleStore::from_entries([VehicleEntry {
        id: VEHICLE_ID_SIEGE,
        flags: 0,
        flags_b: 0,
        seat_ids: [
            SEAT_DRIVER as u16,
            SEAT_GUNNER as u16,
            SEAT_LOCKED as u16,
            0,
            0,
            0,
            0,
            0,
        ],
    }]));
    let vehicle_seat = Arc::new(VehicleSeatStore::from_entries([
        VehicleSeatEntry {
            id: SEAT_DRIVER,
            attachment_offset_x: 1.0,
            attachment_offset_y: 0.0,
            attachment_offset_z: 2.0,
            flags: VEHICLE_SEAT_FLAG_CAN_CONTROL
                | VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT
                | VEHICLE_SEAT_FLAG_CAN_SWITCH,
            flags_b: 0,
            flags_c: 0,
        },
        VehicleSeatEntry {
            id: SEAT_GUNNER,
            attachment_offset_x: -1.0,
            attachment_offset_y: 0.5,
            attachment_offset_z: 2.0,
            flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT | VEHICLE_SEAT_FLAG_CAN_SWITCH,
            flags_b: VEHICLE_SEAT_FLAG_B_EJECTABLE,
            flags_c: 0,
        },
        VehicleSeatEntry {
            id: SEAT_LOCKED,
            attachment_offset_x: 0.0,
            attachment_offset_y: -1.0,
            attachment_offset_z: 2.0,
            flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT,
            flags_b: 0,
            flags_c: 0,
        },
    ]));
    P2198Stores {
        spell,
        misc: Arc::new(SpellMiscStore::from_entries(misc_entries)),
        duration,
        vehicle,
        vehicle_seat,
    }
}

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(5_000);
    u.set_health(5_000);
    u.set_death_state(DeathState::Alive);
    u.set_faction(1);
    u.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    let handle = guard
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    guard
        .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
        .unwrap();
    handle
}

#[allow(clippy::too_many_arguments)]
fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    stores: &P2198Stores,
    guid: ObjectGuid,
    pos: Position,
    hp: u64,
    faction: u32,
    vehicle_id: Option<u32>,
    spells: &[u32],
) {
    let mut creature = Creature::new(false);
    creature.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
        armor: 0,
        ..Default::default()
    });
    for (idx, &sid) in spells.iter().enumerate().take(8) {
        creature.set_spell(idx, sid);
    }
    let u = creature.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(98_801);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(hp);
    u.set_health(hp);
    u.set_death_state(DeathState::Alive);
    u.set_faction(faction);
    u.subsystems_mut()
        .combat
        .initialize_threat_list_capability(true);
    u.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    let map = guard.find_map_mut(0, 0).unwrap().map_mut();
    map.insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
    if let Some(vid) = vehicle_id {
        assert!(ensure_creature_vehicle_kit_on_map_like_cpp(
            map,
            guid,
            vid,
            Some(stores.vehicle.as_ref()),
            Some(stores.vehicle_seat.as_ref()),
        ));
    }
}

fn attach_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    player_guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    name: &str,
    pos: Position,
    stores: &P2198Stores,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    attach_session_with_security(
        canonical,
        registry,
        player_guid,
        handle,
        name,
        pos,
        stores,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn attach_session_with_security(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    player_guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    name: &str,
    pos: Position,
    stores: &P2198Stores,
    security: u8,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (send_tx, send_rx) = flume::bounded(512);
    let (realm_tx, realm_rx) = flume::bounded(512);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        player_guid.counter() as u32,
        name.into(),
        security,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(realm_tx.clone());
    }
    session.set_state(SessionState::LoggedIn);
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
    cat.spell_catalogs.spell_store = Some(Arc::clone(&stores.spell));
    cat.spell_catalogs.spell_misc_store = Some(Arc::clone(&stores.misc));
    cat.spell_catalogs.spell_duration_store = Some(Arc::clone(&stores.duration));
    cat.spell_catalogs.serverside_spell_store =
        Some(Arc::new(ServersideSpellStoreLikeCpp::default()));
    cat.spell_catalogs.spell_area_store =
        Some(Arc::new(wow_data::SpellAreaStoreLikeCpp::default()));
    cat.quests.store = Some(Arc::new(wow_data::quest::QuestStore::default()));
    cat.vehicle_store = Some(Arc::clone(&stores.vehicle));
    cat.vehicle_seat_store = Some(Arc::clone(&stores.vehicle_seat));
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|player| {
        let mut spells = player.spell_runtime_like_cpp().clone();
        spells.set_row_authority_like_cpp(true, true);
        player.replace_spell_runtime_like_cpp(spells);
        player
            .gameplay_state_mut()
            .quests
            .set_status_authority_complete_like_cpp(true);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_persisted_player_aura_authority_complete_like_cpp(true);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
    });

    let mut identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        player_guid.counter() as u32,
        0,
        0,
        1,
        3,
        0,
        0,
        "enUS",
        Some(handle),
    );
    identity.security = security;
    identity.can_be_game_master = security > 0;
    registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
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
    (session, send_rx, realm_rx)
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
        }
    }
    out
}

fn decode_control_updates(pkts: &[(u16, Vec<u8>)]) -> Vec<(ObjectGuid, bool)> {
    pkts.iter()
        .filter(|(op, _)| *op == ServerOpcodes::ControlUpdate as u16)
        .map(|(_, raw)| {
            let mut p = WorldPacket::from_bytes(raw);
            let _ = p.read_uint16().unwrap();
            let guid = p.read_packed_guid().unwrap();
            let on = p.read_bit().unwrap();
            (guid, on)
        })
        .collect()
}

fn decode_pet_spells_messages(pkts: &[(u16, Vec<u8>)]) -> Vec<(ObjectGuid, [u32; 10], Vec<u32>)> {
    pkts.iter()
        .filter(|(op, _)| *op == ServerOpcodes::PetSpellsMessage as u16)
        .map(|(_, raw)| {
            let mut p = WorldPacket::from_bytes(raw);
            let _ = p.read_uint16().unwrap();
            let guid = p.read_packed_guid().unwrap();
            let _ = (
                p.read_uint16().unwrap(),
                p.read_uint16().unwrap(),
                p.read_uint32().unwrap(),
            );
            let _ = (p.read_uint16().unwrap(), p.read_uint8().unwrap());
            let mut btns = [0u32; 10];
            for slot in &mut btns {
                *slot = p.read_uint32().unwrap();
            }
            let n_actions = p.read_uint32().unwrap() as usize;
            let _ = (p.read_uint32().unwrap(), p.read_uint32().unwrap());
            let actions = (0..n_actions).map(|_| p.read_uint32().unwrap()).collect();
            (guid, btns, actions)
        })
        .collect()
}

fn decode_vehicle_monster_moves(pkts: &[(u16, Vec<u8>)]) -> Vec<(ObjectGuid, u32, ObjectGuid, i8)> {
    pkts.iter()
        .filter(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16)
        .map(|(_, raw)| {
            let mut p = WorldPacket::from_bytes(raw);
            let _ = p.read_uint16().unwrap();
            let mover = p.read_packed_guid().unwrap();
            let _ = (
                p.read_float().unwrap(),
                p.read_float().unwrap(),
                p.read_float().unwrap(),
            );
            let _spline_id = p.read_uint32().unwrap();
            let _ = (
                p.read_float().unwrap(),
                p.read_float().unwrap(),
                p.read_float().unwrap(),
            );
            let _crz = p.read_bit().unwrap();
            let _tol = p.read_bits(3).unwrap();
            let flags = p.read_uint32().unwrap();
            let _elapsed = p.read_int32().unwrap();
            let _move_time = p.read_uint32().unwrap();
            let _fade = p.read_uint32().unwrap();
            let _mode = p.read_uint8().unwrap();
            let transport_guid = p.read_packed_guid().unwrap();
            let seat = p.read_int8().unwrap();
            (mover, flags, transport_guid, seat)
        })
        .collect()
}

fn chat_say_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_int32(7);
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::ChatMessageSay as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn build_pet_action_packet(pet_guid: ObjectGuid, action: u32, target: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&pet_guid);
    pkt.write_uint32(action);
    pkt.write_packed_guid(&target);
    pkt.write_float(0.0);
    pkt.write_float(0.0);
    pkt.write_float(0.0);
    pkt
}

async fn cast_spell(
    session: &mut WorldSession,
    item_gen: &ObjectGuidGenerator,
    spawns: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_counter: i64,
) {
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, spell_id as u32, cast_counter);
    let target_data = SpellTargetData {
        flags: 0x02,
        unit: target_guid,
        ..Default::default()
    };
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        item_gen,
        spawns,
        spell_id,
        target_guid,
        cast_id,
        SpellCastVisual::default(),
        target_data,
        SpellCastMetadata {
            from_client: true,
            client_cast_id: Some(cast_id),
            ..Default::default()
        },
    )
    .await;
}

#[tokio::test]
async fn p2_198_vehicle_boarding_seats_combat_and_death_eject_like_cpp() {
    let stores = build_stores();
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();

    let p1_guid = ObjectGuid::create_player(1, 98_001);
    let p2_guid = ObjectGuid::create_player(1, 98_002);
    let veh_guid = ObjectGuid::create_world_object(HighGuid::Vehicle, 0, 1, 0, 0, 98_801, 1);
    let mob_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 98_802, 2);

    let p1_handle = spawn_player(&canonical, p1_guid, Position::new(10.0, 10.0, 0.0, 0.0));
    let p2_handle = spawn_player(&canonical, p2_guid, Position::new(11.0, 10.0, 0.0, 0.0));
    spawn_creature(
        &canonical,
        &stores,
        veh_guid,
        Position::new(12.0, 10.0, 0.0, 0.0),
        10_000,
        1,
        Some(VEHICLE_ID_SIEGE),
        &[SPELL_VEH_CANNON as u32, SPELL_VEH_BLOCKED_CHARM as u32],
    );
    spawn_creature(
        &canonical,
        &stores,
        mob_guid,
        Position::new(25.0, 10.0, 0.0, 0.0),
        1_000,
        14,
        None,
        &[],
    );

    let (mut s1, rx1_inst, rx1_realm) = attach_session(
        &canonical,
        &registry,
        p1_guid,
        p1_handle,
        "Driver",
        Position::new(10.0, 10.0, 0.0, 0.0),
        &stores,
    );
    let (mut s2, rx2_inst, rx2_realm) = attach_session(
        &canonical,
        &registry,
        p2_guid,
        p2_handle,
        "Gunner",
        Position::new(11.0, 10.0, 0.0, 0.0),
        &stores,
    );

    // 1. Live SPELL_AURA_CONTROL_VEHICLE (236) boarding onto driver seat 0.
    cast_spell(&mut s1, &item_gen, &spawns, SPELL_RIDE_SEAT0, veh_guid, 1).await;
    let inst1 = drain_opcodes(&rx1_inst);
    let realm1 = drain_opcodes(&rx1_realm);
    assert!(
        inst1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::OnCancelExpectedRideVehicleAura as u16)
    );
    assert!(
        inst1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveRoot as u16),
        "boarding must emit SMSG_MOVE_ROOT"
    );
    // C++ `Opcodes.cpp:1178`: `SMSG_BREAK_TARGET` uses `CONNECTION_TYPE_REALM`.
    assert!(
        realm1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BreakTarget as u16),
        "boarding must emit SMSG_BREAK_TARGET on REALM"
    );
    assert!(
        inst1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "boarding must emit UnitData UpdateObject"
    );
    assert!(
        decode_vehicle_monster_moves(&inst1).contains(&(p1_guid, 0x0000_8000, veh_guid, 0)),
        "boarding must emit TransportEnter OnMonsterMove to passenger"
    );
    let inst2_board = drain_opcodes(&rx2_inst);
    assert!(
        decode_vehicle_monster_moves(&inst2_board).contains(&(p1_guid, 0x0000_8000, veh_guid, 0)),
        "boarding must broadcast TransportEnter OnMonsterMove to nearby players"
    );
    assert_eq!(decode_control_updates(&realm1), vec![(veh_guid, true)]);
    assert!(
        decode_control_updates(&inst1).is_empty(),
        "ControlUpdate must use REALM"
    );
    let pet_bars = decode_pet_spells_messages(&inst1);
    assert_eq!(pet_bars.len(), 1);
    assert_eq!(pet_bars[0].0, veh_guid);
    assert_eq!(
        pet_bars[0].1[0],
        make_unit_action_button_like_cpp(SPELL_VEH_CANNON as u32, 8)
    );
    assert_eq!(
        wow_entities::unit_action_button_action_like_cpp(pet_bars[0].1[1]),
        0,
        "SPELL_ATTR5_NOT_AVAILABLE_WHILE_CHARMED filtered"
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let p1 = map.get_typed_player(p1_guid).unwrap();
        assert_eq!(p1.unit().subsystems().vehicle.vehicle_guid, Some(veh_guid));
        assert_eq!(p1.unit().subsystems().vehicle.seat_id, Some(0));
        assert_eq!(p1.unit().subsystems().control.charmed_guid, Some(veh_guid));
        let veh = map.get_typed_creature(veh_guid).unwrap();
        assert_eq!(
            veh.unit().subsystems().control.charm_type,
            Some(CharmType::Vehicle)
        );
        assert!(
            veh.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::POSSESSED)
        );
    }

    // 2. Live vehicle combat via CMSG_PET_ACTION (button flag = 8) damaging hostile mob.
    let action_btn = make_unit_action_button_like_cpp(SPELL_VEH_CANNON as u32, 8);
    {
        let mut cx = CombatHandlerCxLikeCpp::new(SessionHubHostLikeCpp::hub_mut(&mut s1));
        cx.handle_pet_action(build_pet_action_packet(veh_guid, action_btn, mob_guid))
            .await;
    }
    let combat_pkts = drain_opcodes(&rx1_inst);
    assert!(
        combat_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
    );
    assert!(
        combat_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellNonMeleeDamageLog as u16)
    );
    {
        let guard = canonical.lock().unwrap();
        let mob = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert_eq!(mob.current_hp(), 750);
        assert_eq!(
            mob.unit().subsystems().combat.threat_value(veh_guid),
            Some(250.0)
        );
    }

    // 3. Switch seat 0 (controlling) -> seat 1 (passenger): releases vehicle charm & bar.
    {
        let mut cx = VehicleHandlerCxLikeCpp::new(SessionHubHostLikeCpp::hub_mut(&mut s1));
        assert!(
            cx.handle_request_vehicle_next_seat(RequestVehicleNextSeat)
                .await
        );
    }
    let inst_sw = drain_opcodes(&rx1_inst);
    let realm_sw = drain_opcodes(&rx1_realm);
    assert_eq!(
        decode_control_updates(&realm_sw),
        vec![(veh_guid, false), (p1_guid, true)]
    );
    assert_eq!(decode_pet_spells_messages(&inst_sw)[0].0, ObjectGuid::EMPTY);
    assert!(
        inst_sw
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "seat switch must emit UnitData UpdateObject"
    );
    assert!(
        decode_vehicle_monster_moves(&inst_sw).contains(&(p1_guid, 0x0000_8000, veh_guid, 1)),
        "seat switch must emit TransportEnter OnMonsterMove for new seat"
    );

    // Switch back seat 1 -> seat 0: re-acquires vehicle control.
    handle_request_vehicle_switch_seat(
        &mut s1,
        RequestVehicleSwitchSeat {
            vehicle: veh_guid,
            seat_index: 0,
        },
    )
    .await;
    assert_eq!(
        decode_control_updates(&drain_opcodes(&rx1_realm)),
        vec![(veh_guid, true)]
    );
    let _ = drain_opcodes(&rx1_inst);

    // 4. CMSG_RIDE_VEHICLE_INTERACT onto creature is rejected (`VehicleHandler.cpp:175`);
    //    P2 boards first empty seat (seat 1) via SPELL_AURA_CONTROL_VEHICLE (bp=0 -> seat -1),
    //    then driver P1 ejects P2 from ejectable seat 1.
    handle_ride_vehicle_interact(&mut s2, RideVehicleInteract { vehicle: veh_guid }).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(p2_guid)
            .unwrap()
            .unit()
            .subsystems()
            .vehicle
            .vehicle_guid,
        None,
        "CMSG_RIDE_VEHICLE_INTERACT only boards player multi-passenger mounts"
    );
    cast_spell(&mut s2, &item_gen, &spawns, SPELL_RIDE_ANY, veh_guid, 10).await;
    let _ = (drain_opcodes(&rx2_inst), drain_opcodes(&rx2_realm));
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(p2_guid)
            .unwrap()
            .unit()
            .subsystems()
            .vehicle
            .seat_id,
        Some(1)
    );
    {
        let mut cx = VehicleHandlerCxLikeCpp::new(SessionHubHostLikeCpp::hub_mut(&mut s1));
        cx.handle_eject_passenger(EjectPassenger { passenger: p2_guid })
            .await;
    }
    let inst2_eject = drain_opcodes(&rx2_inst);
    assert!(
        inst2_eject
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveUnroot as u16),
        "eject must emit SMSG_MOVE_UNROOT"
    );
    assert!(
        inst2_eject
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "eject must emit UnitData UpdateObject"
    );
    assert!(
        inst2_eject
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16),
        "eject must clear SPELL_AURA_CONTROL_VEHICLE via AuraUpdate"
    );
    assert!(
        decode_vehicle_monster_moves(&inst2_eject).contains(&(
            p2_guid,
            0x0001_0000,
            ObjectGuid::EMPTY,
            -1
        )),
        "eject must emit TransportExit OnMonsterMove"
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(p2_guid)
            .unwrap()
            .unit()
            .subsystems()
            .vehicle
            .vehicle_guid,
        None
    );

    // P2 boards seat 2 (non-ejectable, non-switchable): both eject and NextSeat rejected.
    assert_eq!(
        wow_world_entities::enter_vehicle_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&s2),
            Some(stores.spell.as_ref()),
            Some(stores.vehicle.as_ref()),
            Some(stores.vehicle_seat.as_ref()),
            p2_guid,
            veh_guid,
            2,
        ),
        Some(2)
    );
    {
        let mut cx = VehicleHandlerCxLikeCpp::new(SessionHubHostLikeCpp::hub_mut(&mut s1));
        cx.handle_eject_passenger(EjectPassenger { passenger: p2_guid })
            .await;
    }
    {
        let mut cx = VehicleHandlerCxLikeCpp::new(SessionHubHostLikeCpp::hub_mut(&mut s2));
        assert!(
            !cx.handle_request_vehicle_next_seat(RequestVehicleNextSeat)
                .await
        );
    }
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(p2_guid)
            .unwrap()
            .unit()
            .subsystems()
            .vehicle
            .seat_id,
        Some(2)
    );

    // 5. Vehicle creature lethal death auto-ejects ALL seated passengers & uninstalls kit.
    let _ = (drain_opcodes(&rx1_inst), drain_opcodes(&rx1_realm));
    {
        let mut guard = canonical.lock().unwrap();
        let veh = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(veh_guid)
            .unwrap();
        assert!(veh.take_damage_before_death_state_like_cpp(20_000));
    }
    let _ = complete_represented_creature_death_state_after_kill_hooks_like_cpp(
        &mut s1, mob_guid, veh_guid,
    );
    let inst1_death = drain_opcodes(&rx1_inst);
    assert!(
        inst1_death
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveUnroot as u16),
        "vehicle death eject must emit SMSG_MOVE_UNROOT"
    );
    assert!(
        decode_vehicle_monster_moves(&inst1_death).contains(&(
            p1_guid,
            0x0001_0000,
            ObjectGuid::EMPTY,
            -1
        )),
        "vehicle death eject must emit TransportExit OnMonsterMove"
    );
    assert_eq!(
        decode_control_updates(&drain_opcodes(&rx1_realm)),
        vec![(veh_guid, false), (p1_guid, true)]
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_player(p1_guid)
                .unwrap()
                .unit()
                .subsystems()
                .vehicle
                .vehicle_guid,
            None
        );
        assert_eq!(
            map.get_typed_player(p2_guid)
                .unwrap()
                .unit()
                .subsystems()
                .vehicle
                .vehicle_guid,
            None
        );
        assert!(
            map.get_typed_creature(veh_guid)
                .unwrap()
                .unit()
                .subsystems()
                .vehicle
                .kit
                .is_none()
        );
    }
}

#[tokio::test]
async fn p2_198_mind_control_possess_charm_pet_possess_and_expiry_like_cpp() {
    let stores = build_stores();
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 20);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();

    let p1_guid = ObjectGuid::create_player(1, 98_011);
    let target_mob = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 98_811, 11);
    let enemy_mob = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 98_812, 12);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 98_813, 13);

    let p1_handle = spawn_player(&canonical, p1_guid, Position::new(10.0, 10.0, 0.0, 0.0));
    spawn_creature(
        &canonical,
        &stores,
        target_mob,
        Position::new(14.0, 10.0, 0.0, 0.0),
        2_000,
        14,
        None,
        &[SPELL_VEH_CANNON as u32],
    );
    spawn_creature(
        &canonical,
        &stores,
        enemy_mob,
        Position::new(18.0, 10.0, 0.0, 0.0),
        1_000,
        14,
        None,
        &[],
    );
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let _ = wow_world_entities::add_threat_with_redirects_on_map_like_cpp(
            map, target_mob, p1_guid, 300.0, false,
        );
        let mut pet = Pet::new(p1_guid, PetType::Hunter);
        let pu = pet.creature_mut().unit_mut();
        pu.world_mut().object_mut().create(pet_guid);
        pu.world_mut().set_map(0, 0).unwrap();
        pu.world_mut().relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        pu.set_max_health(2_000);
        pu.set_health(2_000);
        pu.set_death_state(DeathState::Alive);
        pu.set_faction(1);
        pu.subsystems_mut().control.owner_guid = Some(p1_guid);
        pu.world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();
        let p1 = map.get_typed_player_mut(p1_guid).unwrap();
        p1.unit_mut()
            .subsystems_mut()
            .control
            .set_pet_guid(pet_guid);
        p1.gameplay_state_mut().pet_guid = Some(pet_guid);
    }

    let (mut s1, rx1_inst, rx1_realm) = attach_session(
        &canonical,
        &registry,
        p1_guid,
        p1_handle,
        "Priest",
        Position::new(10.0, 10.0, 0.0, 0.0),
        &stores,
    );

    // 1. Live SPELL_AURA_MOD_POSSESS (2) on hostile mob with threat.
    cast_spell(
        &mut s1,
        &item_gen,
        &spawns,
        SPELL_MOD_POSSESS,
        target_mob,
        1,
    )
    .await;
    let inst1 = drain_opcodes(&rx1_inst);
    let realm1 = drain_opcodes(&rx1_realm);
    assert_eq!(decode_control_updates(&realm1), vec![(target_mob, true)]);
    assert!(
        realm1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ThreatClear as u16)
    );
    assert_eq!(decode_pet_spells_messages(&inst1).len(), 1);
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let mob = map.get_typed_creature(target_mob).unwrap();
        assert_eq!(mob.unit().data().faction_template, 1);
        assert!(
            mob.unit()
                .has_unit_state(UnitState::CHARMED.bits() | UnitState::POSSESSED.bits())
        );
        assert!(
            mob.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::POSSESSED)
        );
        assert!(
            map.get_typed_player(p1_guid)
                .unwrap()
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::REMOVE_CLIENT_CONTROL)
        );
    }

    // Possessed mob casts spell via CMSG_PET_ACTION (ACT_ENABLED) and receives COMMAND_ATTACK.
    let cast_btn = make_unit_action_button_like_cpp(SPELL_VEH_CANNON as u32, ACT_ENABLED_LIKE_CPP);
    let atk_btn =
        make_unit_action_button_like_cpp(u32::from(COMMAND_ATTACK_LIKE_CPP), ACT_COMMAND_LIKE_CPP);
    {
        let mut cx = CombatHandlerCxLikeCpp::new(SessionHubHostLikeCpp::hub_mut(&mut s1));
        cx.handle_pet_action(build_pet_action_packet(target_mob, cast_btn, enemy_mob))
            .await;
        cx.handle_pet_action(build_pet_action_packet(target_mob, atk_btn, enemy_mob))
            .await;
    }
    assert!(
        drain_opcodes(&rx1_inst)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetMode as u16)
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(enemy_mob)
            .unwrap()
            .current_hp(),
        750
    );

    // Creature aura expiry restores faction, clears flags, emits ControlUpdate + RemoveControlBar.
    let _ = (drain_opcodes(&rx1_inst), drain_opcodes(&rx1_realm));
    on_creature_auras_expired_like_cpp(&mut s1, &[(target_mob, SPELL_MOD_POSSESS)]);
    assert_eq!(
        decode_control_updates(&drain_opcodes(&rx1_realm)),
        vec![(target_mob, false), (p1_guid, true)]
    );
    assert_eq!(
        decode_pet_spells_messages(&drain_opcodes(&rx1_inst))[0].0,
        ObjectGuid::EMPTY
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let mob = map.get_typed_creature(target_mob).unwrap();
        assert_eq!(mob.unit().data().faction_template, 14);
        assert!(
            !mob.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::POSSESSED)
        );
        assert!(
            !map.get_typed_player(p1_guid)
                .unwrap()
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::REMOVE_CLIENT_CONTROL)
        );
    }

    // 2. Live SPELL_AURA_MOD_CHARM (6) -> CharmType::Charm (no ControlUpdate); COMMAND_ABANDON releases.
    cast_spell(&mut s1, &item_gen, &spawns, SPELL_MOD_CHARM, target_mob, 2).await;
    assert!(decode_control_updates(&drain_opcodes(&rx1_realm)).is_empty());
    assert_eq!(
        decode_pet_spells_messages(&drain_opcodes(&rx1_inst)).len(),
        1
    );
    {
        let mut cx = CombatHandlerCxLikeCpp::new(SessionHubHostLikeCpp::hub_mut(&mut s1));
        let abandon = make_unit_action_button_like_cpp(
            u32::from(COMMAND_ABANDON_LIKE_CPP),
            ACT_COMMAND_LIKE_CPP,
        );
        cx.handle_pet_action(build_pet_action_packet(
            target_mob,
            abandon,
            ObjectGuid::EMPTY,
        ))
        .await;
    }
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(target_mob)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .charmer_guid,
        None
    );

    // 3. Live SPELL_AURA_AOE_CHARM (177) + expiry cleanup.
    cast_spell(&mut s1, &item_gen, &spawns, SPELL_AOE_CHARM, target_mob, 3).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(target_mob)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .charm_type,
        Some(CharmType::Charm)
    );
    on_creature_auras_expired_like_cpp(&mut s1, &[(target_mob, SPELL_AOE_CHARM)]);
    let _ = (drain_opcodes(&rx1_inst), drain_opcodes(&rx1_realm));

    // 4. Live SPELL_AURA_MOD_POSSESS_PET (378) + aura removal restores owner pet bar.
    cast_spell(
        &mut s1,
        &item_gen,
        &spawns,
        SPELL_MOD_POSSESS_PET,
        p1_guid,
        4,
    )
    .await;
    assert_eq!(
        decode_control_updates(&drain_opcodes(&rx1_realm)),
        vec![(pet_guid, true)]
    );
    let _ = drain_opcodes(&rx1_inst);
    let aura_slot = SessionHubHostLikeCpp::core(&s1)
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .find(|a| a.spell_id == SPELL_MOD_POSSESS_PET)
                .map(|a| a.slot)
        })
        .flatten()
        .expect("MOD_POSSESS_PET aura installed on player");
    {
        let mut spell_state = wow_world_spell::SessionSpellState::new_like_cpp();
        let mut inv = wow_world_inventory::InventoryState::new_like_cpp();
        let loot = wow_world_loot::LootState::new_like_cpp();
        let quests = wow_world_quest::SessionQuestState::new();
        let hub = SessionHubHostLikeCpp::hub_mut(&mut s1);
        let mut cx = player_aura_application_cx_like_cpp(
            hub,
            &mut spell_state,
            &mut inv,
            &loot,
            &quests,
            false,
        );
        cx.remove_aura_like_cpp(aura_slot).unwrap();
    }
    assert_eq!(
        decode_control_updates(&drain_opcodes(&rx1_realm)),
        vec![(pet_guid, false), (p1_guid, true)]
    );
    let restored_bars = decode_pet_spells_messages(&drain_opcodes(&rx1_inst));
    assert_eq!(restored_bars.len(), 1);
    assert_eq!(
        restored_bars[0].0, pet_guid,
        "MOD_POSSESS_PET unapply restores pet bar"
    );
}

#[tokio::test]
async fn p2_198_player_native_death_and_logout_cleanup_retire_vehicle_charm_blocker_like_cpp() {
    let stores = build_stores();
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 50);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();

    let p1_guid = ObjectGuid::create_player(1, 98_021);
    let p2_guid = ObjectGuid::create_player(1, 98_022);
    let veh_guid = ObjectGuid::create_world_object(HighGuid::Vehicle, 0, 1, 0, 0, 98_821, 21);
    let charm_mob = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 98_822, 22);

    let p1_handle = spawn_player(&canonical, p1_guid, Position::new(20.0, 20.0, 0.0, 0.0));
    let p2_handle = spawn_player(&canonical, p2_guid, Position::new(21.0, 20.0, 0.0, 0.0));
    spawn_creature(
        &canonical,
        &stores,
        veh_guid,
        Position::new(22.0, 20.0, 0.0, 0.0),
        10_000,
        1,
        Some(VEHICLE_ID_SIEGE),
        &[SPELL_VEH_CANNON as u32],
    );
    spawn_creature(
        &canonical,
        &stores,
        charm_mob,
        Position::new(25.0, 20.0, 0.0, 0.0),
        2_000,
        14,
        None,
        &[SPELL_VEH_CANNON as u32],
    );

    let (mut s1, rx1_inst, rx1_realm) = attach_session(
        &canonical,
        &registry,
        p1_guid,
        p1_handle,
        "DyingDriver",
        Position::new(20.0, 20.0, 0.0, 0.0),
        &stores,
    );
    let (mut s2, _rx2_inst, _rx2_realm) = attach_session(
        &canonical,
        &registry,
        p2_guid,
        p2_handle,
        "LogoutPassenger",
        Position::new(21.0, 20.0, 0.0, 0.0),
        &stores,
    );

    // 1. P1 rides vehicle (vehicle_guid + charmed_guid + controlled_guids) and dies via native lethal damage.
    cast_spell(&mut s1, &item_gen, &spawns, SPELL_RIDE_SEAT0, veh_guid, 1).await;
    let _ = (drain_opcodes(&rx1_inst), drain_opcodes(&rx1_realm));
    let death = PlayerMovementHostLikeCpp::apply_native_player_damage_like_cpp(
        &mut s1,
        10_000,
        PlayerDeathOperationContext::new(charm_mob, false),
        &Default::default(),
        &item_gen,
    )
    .await
    .expect("player native death with active vehicle/charm must succeed (blocker retired)");
    assert!(death.killed);
    assert!(decode_control_updates(&drain_opcodes(&rx1_realm)).contains(&(veh_guid, false)));
    {
        let guard = canonical.lock().unwrap();
        let p1 = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(p1_guid)
            .unwrap();
        assert_eq!(p1.unit().death_state(), DeathState::JustDied);
        assert_eq!(p1.unit().subsystems().vehicle.vehicle_guid, None);
        assert_eq!(p1.unit().subsystems().control.charmed_guid, None);
        assert!(p1.unit().subsystems().control.controlled_guids.is_empty());
    }

    // 2. P2 boards seat 0 and charms charm_mob, then logs out via cleanup_shared_runtime_state.
    cast_spell(&mut s2, &item_gen, &spawns, SPELL_RIDE_SEAT0, veh_guid, 2).await;
    cast_spell(&mut s2, &item_gen, &spawns, SPELL_MOD_CHARM, charm_mob, 3).await;
    let _ = cleanup_shared_runtime_state(&mut s2);
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let veh = map.get_typed_creature(veh_guid).unwrap();
        let seat0 = veh
            .unit()
            .subsystems()
            .vehicle
            .kit
            .as_ref()
            .unwrap()
            .vehicle
            .as_ref()
            .unwrap()
            .seats()
            .get(&0)
            .unwrap();
        assert!(seat0.passenger.is_empty(), "logout vacated vehicle seat 0");
        let mob = map.get_typed_creature(charm_mob).unwrap();
        assert_eq!(
            mob.unit().subsystems().control.charmer_guid,
            None,
            "logout released charm"
        );
        assert_eq!(
            mob.unit().data().faction_template,
            14,
            "logout restored creature faction"
        );
    }
}

#[tokio::test]
async fn p2_198_npc_add_temp_vehicle_spawns_highguid_vehicle_and_boards_like_cpp() {
    let stores = build_stores();
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 90);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();

    let gm_guid = ObjectGuid::create_player(1, 98_099);
    let gm_handle = spawn_player(&canonical, gm_guid, Position::new(30.0, 30.0, 0.0, 0.0));
    let (mut gm, rx_inst, rx_realm) = attach_session_with_security(
        &canonical,
        &registry,
        gm_guid,
        gm_handle,
        "VehicleGm",
        Position::new(30.0, 30.0, 0.0, 0.0),
        &stores,
        3,
    );

    let mut tpl = CreatureTemplateLifecycleRecordLikeCpp {
        entry: 24_418,
        name: "Steel Gate Flying Machine".into(),
        faction: 35,
        npc_flags: 0x0100_0000, // UNIT_NPC_FLAG_SPELLCLICK
        scale: 1.25,
        unit_flags: 0,
        unit_flags2: 2048,
        unit_flags3: 0,
        vehicle_id: VEHICLE_ID_SIEGE,
        models: vec![CreatureTemplateLifecycleModelLikeCpp {
            creature_display_id: 22_749,
            display_scale: 1.0,
            probability: 1.0,
        }],
        ..Default::default()
    };
    tpl.spells[0] = SPELL_VEH_CANNON as u32;
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut gm);
    cat.creatures.template_lifecycle_store_like_cpp = Some(Arc::new(
        CreatureTemplateLifecycleStoreLikeCpp::from_templates([tpl]),
    ));

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let chat_entry = registered_handler_entries_like_cpp()
        .into_iter()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageSay)
        .unwrap();
    (chat_entry.handler)(&mut gm, &catalogs, chat_say_packet(".npc add temp 24418")).await;
    let _ = (drain_opcodes(&rx_inst), drain_opcodes(&rx_realm));

    let spawned_guid = {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let guids = map.admitted_creature_guids_like_cpp();
        assert_eq!(guids.len(), 1, ".npc add temp 24418 must spawn one vehicle");
        let guid = guids[0];
        assert!(
            guid.is_vehicle(),
            "vehicle spawn must use HighGuid::Vehicle"
        );
        let c = map.get_typed_creature(guid).unwrap();
        assert_eq!(c.npc_flags(), 0x0100_0000);
        assert_eq!(c.unit().unit_flags2_like_cpp().bits(), 2048);
        assert!((c.unit().world().object().scale() - 1.25).abs() < 1e-5);
        assert_eq!(c.unit().data().display_id, 22_749);
        assert_eq!(c.spells()[0], SPELL_VEH_CANNON as u32);
        assert_eq!(c.lifecycle_metadata().vehicle_id, Some(VEHICLE_ID_SIEGE));
        assert!(c.has_unit_type_mask_like_cpp(UNIT_MASK_VEHICLE));
        assert!(
            c.unit().subsystems().vehicle.kit.is_some(),
            ".npc add temp must install the Vehicle kit"
        );
        guid
    };

    // Board the .npc add temp HighGuid::Vehicle immediately via SPELL_AURA_CONTROL_VEHICLE.
    cast_spell(
        &mut gm,
        &item_gen,
        &spawns,
        SPELL_RIDE_SEAT0,
        spawned_guid,
        1,
    )
    .await;
    let inst = drain_opcodes(&rx_inst);
    let realm = drain_opcodes(&rx_realm);
    assert_eq!(decode_control_updates(&realm), vec![(spawned_guid, true)]);
    assert!(
        inst.iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveRoot as u16)
    );
    assert!(decode_vehicle_monster_moves(&inst).contains(&(gm_guid, 0x0000_8000, spawned_guid, 0)));
}
