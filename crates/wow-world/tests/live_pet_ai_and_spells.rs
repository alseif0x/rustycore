// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.158 end-to-end tests:
//! 1. Live world-loop PetAI tick (`tick_live_pets_on_maps_at_ms_like_cpp`): follow, chase,
//!    single-authority `swing_timer_ms` melee hit, focus regen, `SpellHistory` cooldown/power-gated
//!    autocast (`SMSG_SPELL_START`/`SMSG_SPELL_GO`/`SMSG_SPELL_NON_MELEE_DAMAGE_LOG`), and
//!    temporary-pet duration expiry (`ClearPetSpells`).
//! 2. Manual pet spell casting via real registered handler dispatch (`CMSG_PET_CAST_SPELL` +
//!    `CMSG_PET_ACTION` `ACT_ENABLED`/`ACT_DISABLED` + `CMSG_PET_SPELL_AUTOCAST` sync),
//!    including `SMSG_PET_CAST_FAILED` (`CONNECTION_TYPE_REALM`), `SMSG_PET_ACTION_FEEDBACK`
//!    (`CONNECTION_TYPE_REALM`), `SMSG_AI_REACTION`, `SMSG_SPELL_PREPARE`, and area-enemy
//!    TargetA filtering.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, PowerType, ServerOpcodes, SpellCastResult};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_data::{SpellEffectInfo, SpellInfo, SpellPowerCostInfoLikeCpp, SpellStore};
use wow_entities::{
    ACT_DISABLED_LIKE_CPP, ACT_ENABLED_LIKE_CPP, ActiveState, CharmInfoState, Creature,
    MapObjectRecord, Pet, PetSpellState, PetSpellType, PetType, Player, ReactState,
    make_unit_action_button_like_cpp,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{CreatureTextCatalogsLikeCpp, tick_live_pets_on_maps_at_ms_like_cpp};

fn make_spell(
    spell_id: i32,
    damage: i32,
    focus_cost: i32,
    recovery_time_ms: u32,
    target_a: u32,
) -> SpellInfo {
    let power_costs = if focus_cost > 0 {
        vec![SpellPowerCostInfoLikeCpp {
            order_index: 0,
            power_type: PowerType::Focus as i8,
            mana_cost: focus_cost,
            mana_cost_per_level: 0,
            mana_per_second: 0,
            power_cost_pct: 0.0,
            power_cost_max_pct: 0.0,
            power_pct_per_second: 0.0,
            required_aura_spell_id: 0,
            optional_cost: 0,
        }]
    } else {
        Vec::new()
    };
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms,
        effect_type: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: damage,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs,
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: damage,
            implicit_target_1: target_a,
            ..Default::default()
        }],
    }
}

fn make_spell_store(spells: impl IntoIterator<Item = SpellInfo>) -> Arc<SpellStore> {
    let mut store = SpellStore::new();
    for info in spells {
        store.insert(info.spell_id, info);
    }
    Arc::new(store)
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

fn build_pet_cast_spell_wire(
    pet_guid: ObjectGuid,
    client_cast_id: ObjectGuid,
    spell_id: i32,
    target_guid: ObjectGuid,
) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_packed_guid(&pet_guid);
    w.write_packed_guid(&client_cast_id);
    w.write_int32(0); // misc0
    w.write_int32(0); // misc1
    w.write_int32(spell_id);
    w.write_uint32(0); // SpellCastVisual
    w.write_float(0.0); // pitch
    w.write_float(0.0); // speed
    w.write_packed_guid(&ObjectGuid::EMPTY); // crafting_npc
    w.write_uint32(0); // currencies
    w.write_uint32(0); // reagents
    w.write_uint32(0); // removed_mods
    w.write_bits(0, 5); // send_cast_flags
    w.write_bit(false); // has_move_update
    w.write_bits(0, 2); // weight_count
    w.write_bit(false); // has_crafting_order
    w.flush_bits();
    // SpellTargetData
    w.write_bits(0x2, 28); // TARGET_FLAG_UNIT
    w.write_bit(false); // has_src
    w.write_bit(false); // has_dst
    w.write_bit(false); // has_orient
    w.write_bit(false); // has_mapid
    w.write_bits(0, 7); // name_len
    w.flush_bits();
    w.write_packed_guid(&target_guid);
    w.write_packed_guid(&ObjectGuid::EMPTY);
    WorldPacket::from_bytes(w.data())
}

fn build_pet_action_wire(
    pet_guid: ObjectGuid,
    flag: u8,
    action_id: u32,
    target_guid: ObjectGuid,
) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_packed_guid(&pet_guid);
    w.write_uint32((u32::from(flag) << 24) | (action_id & 0x00FF_FFFF));
    w.write_packed_guid(&target_guid);
    w.write_float(0.0);
    w.write_float(0.0);
    w.write_float(0.0);
    WorldPacket::from_bytes(w.data())
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn setup_world_and_session(
    spell_store: Arc<SpellStore>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    Arc<Mutex<MapManager>>,
    Arc<PlayerRegistry>,
    ObjectGuid,
    ObjectGuid,
    ObjectGuid,
) {
    let owner_guid = ObjectGuid::create_player(1, 58_001);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 58_100, 1);
    let mob_guid = ObjectGuid::create_creature_like_cpp(0, 0, 58_200, 1);
    let owner_pos = Position::new(100.0, 100.0, 0.0, 0.0);

    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);

    let mut owner = Player::new(Some(58_001), false);
    owner.unit_mut().world_mut().object_mut().create(owner_guid);
    owner.unit_mut().set_max_health(2_000);
    owner.unit_mut().set_health(2_000);
    owner.unit_mut().set_death_state(DeathState::Alive);
    owner
        .unit_mut()
        .subsystems_mut()
        .control
        .set_pet_guid(pet_guid);
    let handle = mgr
        .install_detached_player_like_cpp(Box::new(owner))
        .unwrap();
    mgr.attach_player_like_cpp(handle, MapKey::new(0, 0), owner_pos)
        .unwrap();

    let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
    let mut pet = Pet::new(owner_guid, PetType::Hunter);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(pet_guid);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .set_map(0, 0)
        .unwrap();
    pet.creature_mut().unit_mut().set_level(20);
    pet.creature_mut().unit_mut().set_max_health(1_000);
    pet.creature_mut().unit_mut().set_health(1_000);
    pet.creature_mut()
        .unit_mut()
        .set_death_state(DeathState::Alive);
    pet.creature_mut().set_power_type(PowerType::Focus);
    pet.creature_mut()
        .unit_mut()
        .set_max_power(PowerType::Focus, 100);
    pet.creature_mut()
        .unit_mut()
        .set_power(PowerType::Focus, 50);
    pet.creature_mut().set_react_state(ReactState::Defensive);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(80.0, 100.0, 0.0, 0.0));
    pet.add_spell(
        17253,
        ActiveState::Disabled,
        PetSpellState::Unchanged,
        PetSpellType::Normal,
    );
    pet.add_spell(
        99001,
        ActiveState::Disabled,
        PetSpellState::Unchanged,
        PetSpellType::Normal,
    );
    let mut ci = CharmInfoState::default();
    ci.command_state = wow_packet::packets::pet::COMMAND_FOLLOW_LIKE_CPP;
    ci.action_bar[3] = make_unit_action_button_like_cpp(17253, ACT_DISABLED_LIKE_CPP);
    pet.creature_mut()
        .unit_mut()
        .subsystems_mut()
        .control
        .charm_info = Some(ci);
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_pet(pet).unwrap())
        .unwrap();

    let mut mob = Creature::new(false);
    mob.unit_mut().world_mut().object_mut().create(mob_guid);
    mob.unit_mut().world_mut().set_map(0, 0).unwrap();
    mob.unit_mut().set_max_health(1_000);
    mob.unit_mut().set_health(1_000);
    mob.unit_mut().set_death_state(DeathState::Alive);
    mob.unit_mut()
        .world_mut()
        .relocate(Position::new(108.0, 100.0, 0.0, 0.0));
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(mob).unwrap())
        .unwrap();

    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        "Hunter",
        owner_guid.counter() as u32,
        0,
        0,
        1,
        3,
        0,
        2,
        "enUS",
        Some(handle),
    );
    let visible = SharedClientVisibleGuidsLikeCpp::default();
    visible.insert(pet_guid);
    visible.insert(mob_guid);
    let _ = registry.register_or_replace(
        owner_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: owner_pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 20,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx.clone(),
            realm_send_tx: rtx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: visible,
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    let mut session = WorldSession::new(
        owner_guid.counter() as u32,
        "P2158_Hunter".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(owner_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().world_mut().object_mut().add_to_world());
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
    }
    session.set_state(SessionState::LoggedIn);

    (
        session, srx, rrx, canonical, registry, owner_guid, pet_guid, mob_guid,
    )
}

#[tokio::test]
async fn live_pet_ai_world_tick_drives_follow_chase_melee_autocast_and_expiry() {
    let bite_id = 17253u32;
    let spell_store = make_spell_store([
        make_spell(bite_id as i32, 65, 25, 4_000, 6), // TARGET_UNIT_TARGET_ENEMY
    ]);
    let (mut session, srx, _rrx, canonical, registry, owner_guid, pet_guid, mob_guid) =
        setup_world_and_session(Arc::clone(&spell_store));
    let catalogs_session = SessionHandlerCatalogsLikeCpp::default();
    let mut catalogs = CreatureTextCatalogsLikeCpp::default();
    catalogs.spell_store = Some(spell_store);
    let group_fn = |_: ObjectGuid| None;
    let mut dirty_maps = Vec::new();

    // 1. Pet is 20 yd behind owner in COMMAND_FOLLOW -> world tick moves pet and emits OnMonsterMove.
    let delivered = tick_live_pets_on_maps_at_ms_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &group_fn,
        1_000,
        10_000,
        &mut dirty_maps,
    );
    assert!(delivered > 0);
    let ops = drain_opcodes(&srx);
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16)
    );

    // 2. Enable autocast via real CMSG_PET_SPELL_AUTOCAST handler -> syncs both action_bar and pet.autospells().
    let mut auto_pkt = WorldPacket::new_empty();
    auto_pkt.write_packed_guid(&pet_guid);
    auto_pkt.write_uint32(bite_id);
    auto_pkt.write_bit(true);
    auto_pkt.flush_bits();
    dispatch(
        &mut session,
        &catalogs_session,
        ClientOpcodes::PetSpellAutocast,
        WorldPacket::from_bytes(auto_pkt.data()),
    )
    .await;
    let autospells = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_pet(pet_guid)
        .unwrap()
        .autospells()
        .to_vec();
    assert_eq!(autospells, vec![bite_id]);

    // 3. Move pet close to mob and make owner attack mob -> Defensive pet acquires target, hits melee AND autocasts Bite.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(owner_guid)
            .unwrap()
            .unit_mut()
            .set_attacking(Some(mob_guid));
        let _ = map.relocate_map_object_like_cpp(pet_guid, Position::new(106.0, 100.0, 0.0, 0.0));
    }
    let _ = drain_opcodes(&srx);
    let delivered = tick_live_pets_on_maps_at_ms_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &group_fn,
        500,
        11_000,
        &mut dirty_maps,
    );
    assert!(delivered >= 4);
    let ops = drain_opcodes(&srx);
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::AttackerStateUpdate as u16),
        "Pet melee hit must emit AttackerStateUpdate"
    );
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellStart as u16),
        "Pet autocast must emit SpellStart"
    );
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16),
        "Pet autocast must emit SpellGo"
    );
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellNonMeleeDamageLog as u16),
        "Pet autocast must emit SpellNonMeleeDamageLog"
    );

    let (mob_hp_after_first, pet_focus_after_first, swing_after_first) = {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let mob_hp = map.get_typed_creature(mob_guid).unwrap().current_health();
        let pet = map.get_typed_pet(pet_guid).unwrap();
        (
            mob_hp,
            pet.creature().unit().get_power(PowerType::Focus),
            pet.creature().ai_ownership().swing_timer_ms,
        )
    };
    assert_eq!(
        mob_hp_after_first,
        1_000 - 20 - 65,
        "20 melee (C++ lvl20 base weapon avg 15..25) + 65 Bite"
    );
    assert_eq!(pet_focus_after_first, 25, "50 - 25 Bite Focus cost");
    assert_eq!(
        swing_after_first, 2_000,
        "Single-authority swing timer reset to 2000ms"
    );

    // 4. Next tick 500ms later: Bite is on 4s cooldown and swing timer has 1500ms left -> no duplicate cast/swing.
    let _ = tick_live_pets_on_maps_at_ms_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &group_fn,
        500,
        11_500,
        &mut dirty_maps,
    );
    assert!(
        drain_opcodes(&srx).is_empty(),
        "No duplicate autocast or swing while on cooldown"
    );

    // 5. After 4500ms, cooldown expired and focus regenerated -> Bite fires again!
    let _ = tick_live_pets_on_maps_at_ms_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &group_fn,
        4_500,
        16_000,
        &mut dirty_maps,
    );
    let ops = drain_opcodes(&srx);
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
    );

    // 6. Temporary pet duration expiry despawns pet, clears owner pet_guid, marks dirty_maps, and sends ClearPetSpells.
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(pet_guid)
            .unwrap()
            .set_duration(500);
    }
    dirty_maps.clear();
    let _ = tick_live_pets_on_maps_at_ms_like_cpp(
        &catalogs,
        &canonical,
        &registry,
        &group_fn,
        600,
        16_600,
        &mut dirty_maps,
    );
    assert!(dirty_maps.contains(&(0, 0)));
    let ops = drain_opcodes(&srx);
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::PetSpellsMessage as u16)
    );
    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    assert!(map.get_typed_pet(pet_guid).is_none());
    assert_eq!(
        map.get_typed_player(owner_guid)
            .unwrap()
            .unit()
            .subsystems()
            .control
            .pet_guid(),
        ObjectGuid::EMPTY
    );
}

#[tokio::test]
async fn pet_cast_spell_and_pet_action_enforce_cooldown_power_dead_and_area_target_parity() {
    let bite_id = 17253u32;
    let aoe_id = 99001u32;
    let spell_store = make_spell_store([
        make_spell(bite_id as i32, 80, 30, 5_000, 6), // TARGET_UNIT_TARGET_ENEMY
        make_spell(aoe_id as i32, 40, 0, 0, 15),      // TARGET_UNIT_SRC_AREA_ENEMY
    ]);
    let (mut session, srx, rrx, canonical, _registry, _owner_guid, pet_guid, mob_guid) =
        setup_world_and_session(spell_store);
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // 1. CMSG_PET_CAST_SPELL executes live spell, emits AIReaction + SpellPrepare + SpellStart + SpellGo + DamageLog.
    let client_cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, bite_id, 77);
    let pkt = build_pet_cast_spell_wire(pet_guid, client_cast_id, bite_id as i32, mob_guid);
    dispatch(&mut session, &catalogs, ClientOpcodes::PetCastSpell, pkt).await;

    let inst_ops = drain_opcodes(&srx);
    let realm_ops = drain_opcodes(&rrx);
    assert!(realm_ops.is_empty());
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AiReaction as u16)
    );
    let prepare_raw = inst_ops
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::SpellPrepare as u16)
        .expect("CMSG_PET_CAST_SPELL must emit SpellPrepare")
        .1
        .clone();
    let mut prepare_pkt = WorldPacket::from_bytes(&prepare_raw[2..]);
    assert_eq!(prepare_pkt.read_packed_guid().unwrap(), client_cast_id);
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellStart as u16)
    );
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
    );
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellNonMeleeDamageLog as u16)
    );
    let mob_hp = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob_guid)
        .unwrap()
        .current_health();
    assert_eq!(mob_hp, 920);

    // 2. Immediate repeat while on cooldown -> SMSG_PET_CAST_FAILED(NotReady) on REALM socket!
    let pkt2 = build_pet_cast_spell_wire(pet_guid, client_cast_id, bite_id as i32, mob_guid);
    dispatch(&mut session, &catalogs, ClientOpcodes::PetCastSpell, pkt2).await;
    assert!(drain_opcodes(&srx).is_empty());
    let realm_ops = drain_opcodes(&rrx);
    let fail_raw = realm_ops
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PetCastFailed as u16)
        .expect("Cooldown failure must send PetCastFailed on realm socket")
        .1
        .clone();
    let mut fail_pkt = WorldPacket::from_bytes(&fail_raw[2..]);
    assert_eq!(fail_pkt.read_packed_guid().unwrap(), client_cast_id);
    assert_eq!(fail_pkt.read_int32().unwrap(), bite_id as i32);
    assert_eq!(
        fail_pkt.read_int32().unwrap(),
        SpellCastResult::NotReady as i32
    );

    // 3. Clear cooldown but keep focus at 20 (< 30 cost) -> PetCastFailed(NoPower) on REALM socket.
    {
        let mut guard = canonical.lock().unwrap();
        let pet = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(pet_guid)
            .unwrap();
        pet.creature_mut()
            .unit_mut()
            .subsystems_mut()
            .spells
            .history
            .reset_all_cooldowns();
    }
    let pkt3 = build_pet_cast_spell_wire(pet_guid, client_cast_id, bite_id as i32, mob_guid);
    dispatch(&mut session, &catalogs, ClientOpcodes::PetCastSpell, pkt3).await;
    let realm_ops = drain_opcodes(&rrx);
    let fail_raw = realm_ops
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PetCastFailed as u16)
        .expect("Insufficient Focus must send PetCastFailed(NoPower)")
        .1
        .clone();
    let mut fail_pkt = WorldPacket::from_bytes(&fail_raw[2..]);
    let _ = fail_pkt.read_packed_guid().unwrap();
    let _ = fail_pkt.read_int32().unwrap();
    assert_eq!(
        fail_pkt.read_int32().unwrap(),
        SpellCastResult::NoPower as i32
    );

    // 4. CMSG_PET_ACTION with area-enemy TargetA (15) is silently rejected (`PetHandler.cpp:307-311`).
    let aoe_act = build_pet_action_wire(pet_guid, ACT_ENABLED_LIKE_CPP, aoe_id, mob_guid);
    dispatch(&mut session, &catalogs, ClientOpcodes::PetAction, aoe_act).await;
    assert!(drain_opcodes(&srx).is_empty());
    assert!(drain_opcodes(&rrx).is_empty());

    // 5. Refill Focus -> CMSG_PET_ACTION ACT_DISABLED triggers Bite directly WITHOUT PetMode or SpellPrepare.
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(pet_guid)
            .unwrap()
            .creature_mut()
            .unit_mut()
            .set_power(PowerType::Focus, 100);
    }
    let bite_act = build_pet_action_wire(pet_guid, ACT_DISABLED_LIKE_CPP, bite_id, mob_guid);
    dispatch(&mut session, &catalogs, ClientOpcodes::PetAction, bite_act).await;
    let inst_ops = drain_opcodes(&srx);
    assert!(
        !inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetMode as u16)
    );
    assert!(
        !inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellPrepare as u16)
    );
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AiReaction as u16)
    );
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
    );
    let (mob_hp2, pet_attacking) = {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        (
            map.get_typed_creature(mob_guid).unwrap().current_health(),
            map.get_typed_pet(pet_guid)
                .unwrap()
                .creature()
                .unit()
                .attacking(),
        )
    };
    assert_eq!(mob_hp2, 840);
    assert_eq!(pet_attacking, Some(mob_guid));

    // 6. Dead pet: CMSG_PET_CAST_SPELL -> PetCastFailed(CasterDead); CMSG_PET_ACTION -> PetActionFeedback(DEAD) on realm.
    {
        let mut guard = canonical.lock().unwrap();
        let pet = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(pet_guid)
            .unwrap();
        pet.creature_mut().unit_mut().set_health(0);
        pet.creature_mut()
            .unit_mut()
            .set_death_state(DeathState::Dead);
    }
    let dead_cast = build_pet_cast_spell_wire(pet_guid, client_cast_id, bite_id as i32, mob_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::PetCastSpell,
        dead_cast,
    )
    .await;
    let realm_ops = drain_opcodes(&rrx);
    let fail_raw = realm_ops
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PetCastFailed as u16)
        .expect("Dead pet PetCastSpell must send PetCastFailed")
        .1
        .clone();
    let mut fail_pkt = WorldPacket::from_bytes(&fail_raw[2..]);
    let _ = fail_pkt.read_packed_guid().unwrap();
    let _ = fail_pkt.read_int32().unwrap();
    assert_eq!(
        fail_pkt.read_int32().unwrap(),
        SpellCastResult::CasterDead as i32
    );

    let dead_act = build_pet_action_wire(pet_guid, ACT_ENABLED_LIKE_CPP, bite_id, mob_guid);
    dispatch(&mut session, &catalogs, ClientOpcodes::PetAction, dead_act).await;
    let realm_ops = drain_opcodes(&rrx);
    assert!(
        realm_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetActionFeedback as u16),
        "Dead pet PetAction must send PetActionFeedback on realm socket"
    );
}
