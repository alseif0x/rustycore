// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.197 integration tests:
//! 1. Live threat wire packets (`SMSG_HIGHEST_THREAT_UPDATE = 0x26D9`,
//!    `SMSG_THREAT_UPDATE = 0x26DA`, `SMSG_THREAT_REMOVE = 0x26DB` on `INSTANCE`;
//!    `SMSG_THREAT_CLEAR = 0x26DC` on `REALM`), `1_000 ms` throttling, offline
//!    omission, victim-switch `HighestThreatUpdate`, and phase/range filtering.
//! 2. Canonical `RedirectThreat` (`SPELL_EFFECT_REDIRECT_THREAT` `130`, Misdirection
//!    `34477`/`35079`, Tricks of the Trade `57934`/`59628`), anti-recursion
//!    (`ignore_redirects = true`), partial redirect split, periodic DoT redirect,
//!    vehicle-base threat forwarding & accessory exclusion, and aura-removal cleanup.
//! 3. `SPELL_EFFECT_SANCTUARY`, `SPELL_AURA_FEIGN_DEATH`, creature evade, and lethal
//!    creature death threat-remove / `REALM` `ThreatClear` broadcasts.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, ServerOpcodes, UnitFlags};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, AuraRef, Creature, CreatureCombatLogStatsLikeCpp, MapObjectRecord,
    PhaseShift, Player, SpellCastMetadata, ThreatOnlineState, UNIT_MASK_ACCESSORY,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_packet::world_packet::WorldPacket;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::tick_creature_threat_network_sync_on_maps_like_cpp;
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, SPELL_HUNTER_MISDIRECTION_LIKE_CPP,
    SPELL_HUNTER_MISDIRECTION_PROC_LIKE_CPP, SPELL_ROGUE_TRICKS_OF_THE_TRADE_LIKE_CPP,
    add_threat_with_redirects_on_map_like_cpp, on_player_redirect_aura_removed_like_cpp,
    register_redirect_threat_on_map_like_cpp,
};
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    tick_periodic_auras_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_BOLT_200: i32 = 97_101;
const SPELL_BOLT_100: i32 = 97_102;
const SPELL_DOT_80: i32 = 97_103;
const SPELL_KILL_10000: i32 = 97_104;
const SPELL_SANCTUARY_DROP: i32 = 97_105;
const SPELL_FEIGN_DEATH_TEST: i32 = 97_106;
const SPELL_MISDIRECTION_TEST: i32 = SPELL_HUNTER_MISDIRECTION_LIKE_CPP;
const SPELL_TRICKS_70_TEST: i32 = SPELL_ROGUE_TRICKS_OF_THE_TRADE_LIKE_CPP;

struct P2197Stores {
    spell: Arc<SpellStore>,
    misc: Arc<SpellMiscStore>,
    duration: Arc<SpellDurationStore>,
}

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    phase_id: Option<u32>,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    if let Some(pid) = phase_id {
        *u.world_mut().phase_shift_mut() = PhaseShift::from_phases([pid]);
    }
    u.set_level(80);
    u.set_max_health(15_000);
    u.set_health(15_000);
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

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    hp: u64,
    faction: u32,
) {
    let mut creature = Creature::new(false);
    creature.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
        armor: 0,
        ..Default::default()
    });
    let u = creature.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(97_801);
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
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn db2_eff(
    id: u32,
    spell_id: i32,
    effect_index: i32,
    effect: u32,
    aura: i16,
    bp: i32,
    period: i32,
    implicit0: i16,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index,
        effect,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: aura,
        effect_aura_period: period,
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

fn db2_misc(
    id: u32,
    spell_id: i32,
    attrs: [i32; 15],
    dur_idx: u16,
    school_mask: u8,
) -> SpellMiscEntry {
    SpellMiscEntry {
        id,
        attributes: attrs,
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: dur_idx,
        range_index: 0,
        school_mask,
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

fn build_stores() -> P2197Stores {
    use aura_types as at;
    use spell_effect_types as et;

    // Keep synthetic threat-test damage spells deterministic under WotLK 4% base magic miss
    // (`PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP = 0.0`) and crit rolls.
    let mut deterministic_hit = [0i32; 15];
    deterministic_hit[2] = wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT as i32;
    deterministic_hit[3] = wow_data::spell::attributes::SPELL_ATTR3_ALWAYS_HIT as i32;

    let db2_effects = vec![
        db2_eff(
            1,
            SPELL_BOLT_200,
            0,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            200,
            0,
            6,
        ),
        db2_eff(
            2,
            SPELL_BOLT_100,
            0,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            0,
            6,
        ),
        db2_eff(
            3,
            SPELL_DOT_80,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_PERIODIC_DAMAGE as i16,
            80,
            2000,
            6,
        ),
        db2_eff(
            4,
            SPELL_KILL_10000,
            0,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            10_000,
            0,
            6,
        ),
        db2_eff(
            5,
            SPELL_SANCTUARY_DROP,
            0,
            et::SPELL_EFFECT_SANCTUARY,
            0,
            0,
            0,
            1,
        ),
        db2_eff(
            6,
            SPELL_FEIGN_DEATH_TEST,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_FEIGN_DEATH as i16,
            0,
            0,
            1,
        ),
        db2_eff(
            7,
            SPELL_MISDIRECTION_TEST,
            0,
            et::SPELL_EFFECT_REDIRECT_THREAT,
            0,
            100,
            0,
            21,
        ),
        db2_eff(
            8,
            SPELL_TRICKS_70_TEST,
            0,
            et::SPELL_EFFECT_REDIRECT_THREAT,
            0,
            70,
            0,
            21,
        ),
    ];
    let misc_entries = vec![
        db2_misc(1, SPELL_BOLT_200, deterministic_hit, 0, 0x04),
        db2_misc(2, SPELL_BOLT_100, deterministic_hit, 0, 0x04),
        db2_misc(3, SPELL_DOT_80, deterministic_hit, 1, 0x20),
        db2_misc(4, SPELL_KILL_10000, deterministic_hit, 0, 0x04),
        db2_misc(5, SPELL_SANCTUARY_DROP, [0; 15], 0, 0x01),
        db2_misc(6, SPELL_FEIGN_DEATH_TEST, [0; 15], 1, 0x01),
        db2_misc(7, SPELL_MISDIRECTION_TEST, [0; 15], 1, 0x01),
        db2_misc(8, SPELL_TRICKS_70_TEST, [0; 15], 1, 0x01),
    ];
    let all_ids = [
        SPELL_BOLT_200,
        SPELL_BOLT_100,
        SPELL_DOT_80,
        SPELL_KILL_10000,
        SPELL_SANCTUARY_DROP,
        SPELL_FEIGN_DEATH_TEST,
        SPELL_MISDIRECTION_TEST,
        SPELL_TRICKS_70_TEST,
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
        duration: 12_000,
        duration_per_level: 0,
        max_duration: 12_000,
    }]));
    P2197Stores {
        spell,
        misc: Arc::new(SpellMiscStore::from_entries(misc_entries)),
        duration,
    }
}

fn register_viewer(
    registry: &Arc<PlayerRegistry>,
    player_guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    name: &str,
    pos: Position,
) -> (flume::Receiver<Vec<u8>>, flume::Receiver<Vec<u8>>) {
    let (send_tx, send_rx) = flume::bounded(512);
    let (realm_tx, realm_rx) = flume::bounded(512);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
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
    (send_rx, realm_rx)
}

fn attach_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    player_guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    name: &str,
    pos: Position,
    stores: &P2197Stores,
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
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
    cat.spell_catalogs.spell_store = Some(Arc::clone(&stores.spell));
    cat.spell_catalogs.spell_misc_store = Some(Arc::clone(&stores.misc));
    cat.spell_catalogs.spell_duration_store = Some(Arc::clone(&stores.duration));

    registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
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

fn decode_highest_threat(raw: &[u8]) -> (ObjectGuid, ObjectGuid, Vec<(ObjectGuid, i64)>) {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::HighestThreatUpdate as u16
    );
    let unit = pkt.read_packed_guid().unwrap();
    let highest = pkt.read_packed_guid().unwrap();
    let n = pkt.read_int32().unwrap() as usize;
    let mut list = Vec::with_capacity(n);
    for _ in 0..n {
        list.push((pkt.read_packed_guid().unwrap(), pkt.read_int64().unwrap()));
    }
    (unit, highest, list)
}

fn decode_threat_update(raw: &[u8]) -> (ObjectGuid, Vec<(ObjectGuid, i64)>) {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::ThreatUpdate as u16
    );
    let unit = pkt.read_packed_guid().unwrap();
    let n = pkt.read_int32().unwrap() as usize;
    let mut list = Vec::with_capacity(n);
    for _ in 0..n {
        list.push((pkt.read_packed_guid().unwrap(), pkt.read_int64().unwrap()));
    }
    (unit, list)
}

fn decode_threat_remove(raw: &[u8]) -> (ObjectGuid, ObjectGuid) {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::ThreatRemove as u16
    );
    (
        pkt.read_packed_guid().unwrap(),
        pkt.read_packed_guid().unwrap(),
    )
}

fn decode_threat_clear(raw: &[u8]) -> ObjectGuid {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::ThreatClear as u16
    );
    pkt.read_packed_guid().unwrap()
}

#[tokio::test]
async fn p2_197_threat_packets_wire_sync_throttling_highest_switch_and_phase_isolation() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let tank_guid = ObjectGuid::create_player(1, 9701);
    let dps_guid = ObjectGuid::create_player(1, 9702);
    let phased_guid = ObjectGuid::create_player(1, 9703);
    let far_guid = ObjectGuid::create_player(1, 9704);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 97_801, 9701);

    let tank_h = spawn_player(
        &canonical,
        tank_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        None,
    );
    let dps_h = spawn_player(
        &canonical,
        dps_guid,
        Position::new(4.0, 0.0, 0.0, 0.0),
        None,
    );
    let phased_h = spawn_player(
        &canonical,
        phased_guid,
        Position::new(2.0, 0.0, 0.0, 0.0),
        Some(777),
    );
    let far_h = spawn_player(
        &canonical,
        far_guid,
        Position::new(500.0, 0.0, 0.0, 0.0),
        None,
    );
    spawn_creature(
        &canonical,
        mob_guid,
        Position::new(2.0, 0.0, 0.0, 0.0),
        50_000,
        14,
    );

    let (mut tank_sess, tank_rx, _tank_realm) = attach_session(
        &canonical,
        &registry,
        tank_guid,
        tank_h,
        "Tank",
        Position::new(0.0, 0.0, 0.0, 0.0),
        &stores,
    );
    let (dps_rx, _dps_realm) = register_viewer(
        &registry,
        dps_guid,
        dps_h,
        "Dps",
        Position::new(4.0, 0.0, 0.0, 0.0),
    );
    let (phased_rx, _) = register_viewer(
        &registry,
        phased_guid,
        phased_h,
        "Phased",
        Position::new(2.0, 0.0, 0.0, 0.0),
    );
    let (far_rx, _) = register_viewer(
        &registry,
        far_guid,
        far_h,
        "Far",
        Position::new(500.0, 0.0, 0.0, 0.0),
    );

    // 1. Initial pull by Tank -> immediate SMSG_HIGHEST_THREAT_UPDATE to same-phase nearby viewers.
    cast_spell(
        &mut tank_sess,
        &item_gen,
        &spawns,
        SPELL_BOLT_200,
        mob_guid,
        1,
    )
    .await;
    let hi_pkts: Vec<_> = drain_opcodes(&dps_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::HighestThreatUpdate as u16)
        .collect();
    assert_eq!(
        hi_pkts.len(),
        1,
        "pull must immediately broadcast HighestThreatUpdate"
    );
    let (u, hi, list) = decode_highest_threat(&hi_pkts[0].1);
    assert_eq!(u, mob_guid);
    assert_eq!(hi, tank_guid);
    assert_eq!(list, vec![(tank_guid, 20_000)]);
    assert!(
        drain_opcodes(&phased_rx).is_empty(),
        "different-phase player must not receive threat sync"
    );
    assert!(
        drain_opcodes(&far_rx).is_empty(),
        "out-of-range player must not receive threat sync"
    );
    let _ = drain_opcodes(&tank_rx);

    // 2. Add DPS threat below 110% -> throttled until 1_000 ms elapsed.
    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        add_threat_with_redirects_on_map_like_cpp(map, mob_guid, dps_guid, 150.0, false);
    }
    assert_eq!(
        tick_creature_threat_network_sync_on_maps_like_cpp(&canonical, &registry, 400),
        0
    );
    assert_eq!(
        tick_creature_threat_network_sync_on_maps_like_cpp(&canonical, &registry, 400),
        0
    );
    assert!(
        drain_opcodes(&dps_rx).is_empty(),
        "ThreatUpdate must be throttled below 1000ms"
    );

    assert!(tick_creature_threat_network_sync_on_maps_like_cpp(&canonical, &registry, 300) >= 2);
    let upd_pkts: Vec<_> = drain_opcodes(&dps_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::ThreatUpdate as u16)
        .collect();
    assert_eq!(upd_pkts.len(), 1);
    let (u, list) = decode_threat_update(&upd_pkts[0].1);
    assert_eq!(u, mob_guid);
    assert_eq!(list, vec![(tank_guid, 20_000), (dps_guid, 15_000)]);

    // 3. Offline ref emits ThreatRemove and is omitted from subsequent ThreatUpdate.
    {
        let mut g = canonical.lock().unwrap();
        let mob = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        mob.unit_mut()
            .subsystems_mut()
            .combat
            .set_threat_online_state(dps_guid, ThreatOnlineState::Offline);
    }
    let _ = tick_creature_threat_network_sync_on_maps_like_cpp(&canonical, &registry, 1_000);
    let pkts = drain_opcodes(&dps_rx);
    let rem = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ThreatRemove as u16)
        .expect("ThreatRemove on Offline");
    assert_eq!(decode_threat_remove(&rem.1), (mob_guid, dps_guid));
    let upd = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ThreatUpdate as u16)
        .expect("ThreatUpdate without offline ref");
    let (_, list) = decode_threat_update(&upd.1);
    assert_eq!(
        list,
        vec![(tank_guid, 20_000)],
        "offline ref must be omitted from ThreatUpdate"
    );

    // 4. Bring DPS back online above 130% and reselect_victim -> immediate HighestThreatUpdate.
    {
        let mut g = canonical.lock().unwrap();
        let mob = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        let combat = &mut mob.unit_mut().subsystems_mut().combat;
        combat.set_threat_online_state(dps_guid, ThreatOnlineState::Online);
        combat.add_threat(dps_guid, 250.0); // 150 + 250 = 400 > 200 * 1.3
        assert_eq!(combat.reselect_victim(&HashSet::new()), Some(dps_guid));
    }
    let _ = tick_creature_threat_network_sync_on_maps_like_cpp(&canonical, &registry, 0);
    let pkts = drain_opcodes(&dps_rx);
    let hi = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::HighestThreatUpdate as u16)
        .expect("victim switch must immediately emit HighestThreatUpdate");
    let (_, new_hi, list) = decode_highest_threat(&hi.1);
    assert_eq!(new_hi, dps_guid);
    assert_eq!(list, vec![(dps_guid, 40_000), (tank_guid, 20_000)]);
}

#[tokio::test]
async fn p2_197_misdirection_tricks_redirect_threat_anti_recursion_vehicle_and_aura_cleanup() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let hunter_guid = ObjectGuid::create_player(1, 9711);
    let tank_guid = ObjectGuid::create_player(1, 9712);
    let offtank_guid = ObjectGuid::create_player(1, 9713);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 97_801, 9711);
    let mob2_guid = ObjectGuid::create_creature_like_cpp(1, 0, 97_801, 9712);
    let veh_guid = ObjectGuid::create_creature_like_cpp(1, 0, 97_802, 9713);
    let acc_guid = ObjectGuid::create_creature_like_cpp(1, 0, 97_803, 9714);

    let hunter_h = spawn_player(
        &canonical,
        hunter_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        None,
    );
    let tank_h = spawn_player(
        &canonical,
        tank_guid,
        Position::new(3.0, 0.0, 0.0, 0.0),
        None,
    );
    let _offtank_h = spawn_player(
        &canonical,
        offtank_guid,
        Position::new(4.0, 0.0, 0.0, 0.0),
        None,
    );
    spawn_creature(
        &canonical,
        mob_guid,
        Position::new(2.0, 0.0, 0.0, 0.0),
        50_000,
        14,
    );
    spawn_creature(
        &canonical,
        mob2_guid,
        Position::new(2.0, 2.0, 0.0, 0.0),
        50_000,
        14,
    );
    spawn_creature(
        &canonical,
        veh_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        50_000,
        1,
    );
    spawn_creature(
        &canonical,
        acc_guid,
        Position::new(5.0, 0.0, 0.0, 0.0),
        50_000,
        1,
    );

    let (mut hunter_sess, _hunter_rx, _) = attach_session(
        &canonical,
        &registry,
        hunter_guid,
        hunter_h,
        "Hunter",
        Position::new(0.0, 0.0, 0.0, 0.0),
        &stores,
    );
    let (tank_rx, _) = register_viewer(
        &registry,
        tank_guid,
        tank_h,
        "Tank",
        Position::new(3.0, 0.0, 0.0, 0.0),
    );

    // 1. Hunter casts Misdirection (34477, 100%) on Tank; Tank also redirects 100% to Offtank
    //    to prove anti-recursion (`ignore_redirects = true`).
    cast_spell(
        &mut hunter_sess,
        &item_gen,
        &spawns,
        SPELL_MISDIRECTION_TEST,
        tank_guid,
        10,
    )
    .await;
    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        assert!(register_redirect_threat_on_map_like_cpp(
            map,
            tank_guid,
            SPELL_TRICKS_70_TEST,
            offtank_guid,
            100
        ));
    }

    // Hunter deals 200 spell damage to mob -> 200 to Tank, 0 to Hunter, 0 to Offtank!
    cast_spell(
        &mut hunter_sess,
        &item_gen,
        &spawns,
        SPELL_BOLT_200,
        mob_guid,
        11,
    )
    .await;
    {
        let g = canonical.lock().unwrap();
        let mob = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        let combat = &mob.unit().subsystems().combat;
        assert_eq!(combat.threat_value(tank_guid), Some(200.0));
        assert_eq!(combat.threat_value(hunter_guid), Some(0.0));
        assert_eq!(
            combat.threat_value(offtank_guid),
            None,
            "anti-recursion must block second-hop redirect"
        );
        assert_eq!(mob.ai_ownership().combat_target, Some(tank_guid));
    }
    let hi = drain_opcodes(&tank_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::HighestThreatUpdate as u16)
        .expect("Misdirection pull must broadcast HighestThreatUpdate for Tank");
    assert_eq!(decode_highest_threat(&hi.1).1, tank_guid);

    // 2. Periodic DoT tick under Misdirection also redirects 100% threat to Tank.
    cast_spell(
        &mut hunter_sess,
        &item_gen,
        &spawns,
        SPELL_DOT_80,
        mob_guid,
        12,
    )
    .await;
    tick_periodic_auras_like_cpp(&mut hunter_sess, 2_100, &item_gen, &spawns).await;
    {
        let g = canonical.lock().unwrap();
        let mob = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert_eq!(
            mob.unit().subsystems().combat.threat_value(tank_guid),
            Some(280.0)
        );
        assert_eq!(
            mob.unit().subsystems().combat.threat_value(hunter_guid),
            Some(0.0)
        );
    }

    // 3. Aura removal lifecycle: removing 34477 while 35079 (Proc) is present keeps redirect;
    //    removing 35079 unregisters redirect.
    {
        let mut g = canonical.lock().unwrap();
        let p = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(hunter_guid)
            .unwrap();
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id: SPELL_HUNTER_MISDIRECTION_PROC_LIKE_CPP,
                difficulty_id: 0,
                caster_guid: hunter_guid,
                slot: 3,
                duration_total: 4_000,
                duration_remaining: 4_000,
                stack_count: 1,
                aura_flags: 0x0104,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
        on_player_redirect_aura_removed_like_cpp(p, SPELL_HUNTER_MISDIRECTION_LIKE_CPP);
        assert_eq!(
            p.unit()
                .subsystems()
                .combat
                .lookup_redirect_threat_like_cpp(SPELL_HUNTER_MISDIRECTION_LIKE_CPP),
            Some((tank_guid, 100)),
            "34477 removal while 35079 proc aura is active must retain redirect"
        );
        p.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(3);
        on_player_redirect_aura_removed_like_cpp(p, SPELL_HUNTER_MISDIRECTION_PROC_LIKE_CPP);
        assert_eq!(
            p.unit()
                .subsystems()
                .combat
                .lookup_redirect_threat_like_cpp(SPELL_HUNTER_MISDIRECTION_LIKE_CPP),
            None,
            "35079 proc removal must unregister redirect"
        );
    }

    // 4. Partial 70% Tricks of the Trade split (70 to Tank, 30 to Hunter).
    cast_spell(
        &mut hunter_sess,
        &item_gen,
        &spawns,
        SPELL_TRICKS_70_TEST,
        tank_guid,
        13,
    )
    .await;
    cast_spell(
        &mut hunter_sess,
        &item_gen,
        &spawns,
        SPELL_BOLT_100,
        mob2_guid,
        14,
    )
    .await;
    {
        let g = canonical.lock().unwrap();
        let mob2 = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob2_guid)
            .unwrap();
        assert_eq!(
            mob2.unit().subsystems().combat.threat_value(tank_guid),
            Some(70.0)
        );
        assert_eq!(
            mob2.unit().subsystems().combat.threat_value(hunter_guid),
            Some(30.0)
        );
    }

    // 5. Vehicle-base forwarding + UNIT_MASK_ACCESSORY suppression (`ThreatManager.cpp:365-371`).
    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(offtank_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .vehicle
            .vehicle_guid = Some(veh_guid);
        let acc = map.get_typed_creature_mut(acc_guid).unwrap();
        acc.add_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY);
        acc.unit_mut().subsystems_mut().vehicle.vehicle_guid = Some(veh_guid);

        add_threat_with_redirects_on_map_like_cpp(map, mob2_guid, offtank_guid, 120.0, false);
        add_threat_with_redirects_on_map_like_cpp(map, mob2_guid, acc_guid, 80.0, false);

        let mob2 = map.get_typed_creature(mob2_guid).unwrap();
        assert_eq!(
            mob2.unit().subsystems().combat.threat_value(veh_guid),
            Some(200.0)
        );
        assert_eq!(
            mob2.unit().subsystems().combat.threat_value(offtank_guid),
            Some(0.0)
        );
        assert_eq!(
            mob2.unit().subsystems().combat.threat_value(acc_guid),
            None,
            "accessory cannot hold threat"
        );
    }
}

#[tokio::test]
async fn p2_197_sanctuary_feign_death_evade_and_creature_death_threat_clear_realm() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let player_guid = ObjectGuid::create_player(1, 9721);
    let viewer_guid = ObjectGuid::create_player(1, 9722);
    let mob_sanc = ObjectGuid::create_creature_like_cpp(1, 0, 97_801, 9721);
    let mob_fd = ObjectGuid::create_creature_like_cpp(1, 0, 97_801, 9722);
    let mob_evade = ObjectGuid::create_creature_like_cpp(1, 0, 97_801, 9723);
    let mob_kill = ObjectGuid::create_creature_like_cpp(1, 0, 97_801, 9724);

    let player_h = spawn_player(
        &canonical,
        player_guid,
        Position::new(0.0, 0.0, 0.0, 0.0),
        None,
    );
    let viewer_h = spawn_player(
        &canonical,
        viewer_guid,
        Position::new(2.0, 0.0, 0.0, 0.0),
        None,
    );
    spawn_creature(
        &canonical,
        mob_sanc,
        Position::new(1.0, 0.0, 0.0, 0.0),
        50_000,
        14,
    );
    spawn_creature(
        &canonical,
        mob_fd,
        Position::new(1.0, 1.0, 0.0, 0.0),
        50_000,
        14,
    );
    spawn_creature(
        &canonical,
        mob_evade,
        Position::new(1.0, 2.0, 0.0, 0.0),
        50_000,
        14,
    );
    spawn_creature(
        &canonical,
        mob_kill,
        Position::new(1.0, 3.0, 0.0, 0.0),
        500,
        14,
    );

    let (mut sess, _p_rx, _p_realm) = attach_session(
        &canonical,
        &registry,
        player_guid,
        player_h,
        "Hunter",
        Position::new(0.0, 0.0, 0.0, 0.0),
        &stores,
    );
    let (viewer_rx, viewer_realm_rx) = register_viewer(
        &registry,
        viewer_guid,
        viewer_h,
        "Viewer",
        Position::new(2.0, 0.0, 0.0, 0.0),
    );

    // 1. EffectSanctuary (outside dungeon) removes player threat & emits SMSG_THREAT_REMOVE.
    cast_spell(&mut sess, &item_gen, &spawns, SPELL_BOLT_200, mob_sanc, 20).await;
    let _ = drain_opcodes(&viewer_rx);
    cast_spell(
        &mut sess,
        &item_gen,
        &spawns,
        SPELL_SANCTUARY_DROP,
        player_guid,
        21,
    )
    .await;
    let rem = drain_opcodes(&viewer_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::ThreatRemove as u16)
        .expect("EffectSanctuary outside dungeon must emit SMSG_THREAT_REMOVE");
    assert_eq!(decode_threat_remove(&rem.1), (mob_sanc, player_guid));

    // 2. Feign Death (SPELL_AURA_FEIGN_DEATH = 66) outside dungeon drops threat & emits SMSG_THREAT_REMOVE.
    cast_spell(&mut sess, &item_gen, &spawns, SPELL_BOLT_200, mob_fd, 22).await;
    let _ = drain_opcodes(&viewer_rx);
    cast_spell(
        &mut sess,
        &item_gen,
        &spawns,
        SPELL_FEIGN_DEATH_TEST,
        player_guid,
        23,
    )
    .await;
    let rem_fd = drain_opcodes(&viewer_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::ThreatRemove as u16)
        .expect("Feign Death outside dungeon must emit SMSG_THREAT_REMOVE");
    assert_eq!(decode_threat_remove(&rem_fd.1), (mob_fd, player_guid));

    // 3. Creature evade clears threat and broadcasts SMSG_THREAT_CLEAR (0x26DC) on REALM connection!
    cast_spell(&mut sess, &item_gen, &spawns, SPELL_BOLT_200, mob_evade, 24).await;
    let _ = drain_opcodes(&viewer_rx);
    let _ = drain_opcodes(&viewer_realm_rx);
    {
        let mut g = canonical.lock().unwrap();
        let mob = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_evade)
            .unwrap();
        mob.unit_mut().subsystems_mut().combat.clear_threat();
        mob.unit_mut()
            .set_unit_flags_like_cpp(UnitFlags::NON_ATTACKABLE);
    }
    let _ = tick_creature_threat_network_sync_on_maps_like_cpp(&canonical, &registry, 0);
    assert!(
        !drain_opcodes(&viewer_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ThreatClear as u16),
        "SMSG_THREAT_CLEAR must NOT be sent on INSTANCE connection"
    );
    let clr_evade = drain_opcodes(&viewer_realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::ThreatClear as u16)
        .expect("evade must broadcast SMSG_THREAT_CLEAR on CONNECTION_TYPE_REALM");
    assert_eq!(decode_threat_clear(&clr_evade.1), mob_evade);

    // 4. Lethal creature kill clears threat and broadcasts SMSG_THREAT_CLEAR (0x26DC) on REALM!
    cast_spell(&mut sess, &item_gen, &spawns, SPELL_BOLT_100, mob_kill, 25).await;
    let _ = drain_opcodes(&viewer_rx);
    let _ = drain_opcodes(&viewer_realm_rx);
    cast_spell(
        &mut sess,
        &item_gen,
        &spawns,
        SPELL_KILL_10000,
        mob_kill,
        26,
    )
    .await;
    assert!(
        !drain_opcodes(&viewer_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ThreatClear as u16),
        "lethal kill SMSG_THREAT_CLEAR must NOT go over INSTANCE"
    );
    let clr_kill = drain_opcodes(&viewer_realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::ThreatClear as u16)
        .expect("lethal kill must broadcast SMSG_THREAT_CLEAR on CONNECTION_TYPE_REALM");
    assert_eq!(decode_threat_clear(&clr_kill.1), mob_kill);
    let _ = (
        AuraRef::new(0, ObjectGuid::EMPTY),
        HashMap::<u32, u32>::new(),
    );
}
