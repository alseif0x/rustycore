// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.202 integration tests: Complete Live Duel Lifecycle
//! (`Spell::EffectDuel`, `HandleCanDuel`, `HandleDuelResponse`, `UpdateDuelFlag`,
//! `CheckDuelDistance`, `Unit::DealDamage` 1-HP interception across spell/melee/periodic/pet,
//! `Player::DuelComplete`, unrelated death interruption, and logout cleanup).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wow_constants::{
    ClientOpcodes, DeathState, PowerType, ServerOpcodes, SpellCastResult, WeaponAttackType,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::area::{AREA_FLAG_ALLOW_DUELING_LIKE_CPP, AreaTableEntry, AreaTableStore};
use wow_data::character_progression::{PowerTypeEntry, PowerTypeStore};
use wow_data::spell::spell_effect_types;
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellClassOptionsStore, SpellCooldownsStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry,
    SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, MapObjectRecord, Player,
    PlayerDeathOperationContext, PlayerDuelCompleteTypeLikeCpp, PlayerDuelStateLikeCpp,
    SPELL_AURA_INTERRUPT_FLAG2_DUEL_END_LIKE_CPP,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, SessionState,
    SharedCanonicalMapManager, WorldSession,
};
use wow_world_application::{
    apply_player_damage_with_native_death_like_cpp, cleanup_shared_runtime_state,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistration,
    PlayerRegistry, PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
    CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp, SessionHubHostLikeCpp,
};
use wow_world_creature::{
    PlayerMeleeAttackerSnapshotLikeCpp, PlayerMeleePhaseStateLikeCpp,
    PlayerMeleeTickOutcomeLikeCpp, run_player_melee_phase_on_manager_like_cpp,
};
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, SPELL_DUEL_BEG_EMOTE_LIKE_CPP, SPELL_DUEL_VICTORY_EMOTE_LIKE_CPP,
    handle_apply_player_melee_result_like_cpp_command_like_cpp,
    tick_player_duel_from_core_like_cpp,
};
use wow_world_social::apply_duel_effect_like_cpp;
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;
use wow_world_test_support::map_objects::shared_map_manager;

const AFLAG_POSITIVE: u32 = 0x0100;
const AFLAG_NEGATIVE: u32 = 0x0010;
const SPELL_DUEL: i32 = 7266;
const SPELL_LETHAL_BOLT: i32 = 97_202;
const AREA_DUEL_ALLOWED: u32 = 12;
const AREA_DUEL_FORBIDDEN: u32 = 1519;

fn build_duel_stores() -> (
    Arc<SpellStore>,
    Arc<SpellMiscStore>,
    Arc<PowerTypeStore>,
    Arc<AreaTableStore>,
) {
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_DUEL as u32, 0u8),
        (SPELL_LETHAL_BOLT as u32, 0u8),
    ]);
    base.insert(
        SPELL_DUEL,
        SpellInfo {
            spell_id: SPELL_DUEL,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: spell_effect_types::SPELL_EFFECT_DUEL,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_DUEL,
                effect_misc_value_1: 21680,
                ..Default::default()
            }],
        },
    );
    base.insert(
        SPELL_LETHAL_BOLT,
        SpellInfo {
            spell_id: SPELL_LETHAL_BOLT,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 5_000,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 5_000,
                ..Default::default()
            }],
        },
    );
    let misc_entries = vec![SpellMiscEntry {
        id: 1,
        attributes: [0; 15],
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: 0,
        range_index: 0,
        school_mask: 0x04,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: SPELL_LETHAL_BOLT as u32,
    }];
    let db2_effects = vec![SpellEffectDb2Entry {
        id: 1,
        difficulty_id: 0,
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE as u32,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: 0,
        effect_aura_period: 0,
        effect_base_points: 5_000,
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
        effect_misc_value: [0; 2],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [6, 0],
        spell_id: SPELL_LETHAL_BOLT as u32,
    }];
    let spell_store = Arc::new(base.hydrate_effective_core_db2_like_cpp(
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
    let spell_misc = Arc::new(SpellMiscStore::from_entries(misc_entries));

    let power_types = Arc::new(PowerTypeStore::from_entries([
        PowerTypeEntry {
            id: 1,
            name_global_string_tag: "COMBO_POINTS".into(),
            cost_global_string_tag: String::new(),
            power_type_enum: PowerType::ComboPoints as i8,
            min_power: 0,
            max_base_power: 5,
            center_power: 0,
            default_power: 0,
            display_modifier: 1,
            regen_interrupt_time_ms: 0,
            regen_peace: 0.0,
            regen_combat: 0.0,
            flags: 0,
        },
        PowerTypeEntry {
            id: 2,
            name_global_string_tag: "ENERGY".into(),
            cost_global_string_tag: String::new(),
            power_type_enum: PowerType::Energy as i8,
            min_power: 0,
            max_base_power: 100,
            center_power: 0,
            default_power: 100,
            display_modifier: 1,
            regen_interrupt_time_ms: 0,
            regen_peace: 10.0,
            regen_combat: 10.0,
            flags: 0,
        },
    ]));
    let area_store = Arc::new(AreaTableStore::from_entries([
        AreaTableEntry {
            id: AREA_DUEL_ALLOWED,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: 1,
            exploration_level: 1,
            mount_flags: 0,
            flags: AREA_FLAG_ALLOW_DUELING_LIKE_CPP,
        },
        AreaTableEntry {
            id: AREA_DUEL_FORBIDDEN,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: 2,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
    ]));
    (spell_store, spell_misc, power_types, area_store)
}

fn build_duel_criteria_catalog() -> Arc<CriteriaTreeCatalogLikeCpp> {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    for (cid, tid, ach_id, ctype) in [
        (7601, 7610, 7601, CriteriaTypeLikeCpp::WinDuel),
        (7701, 7710, 7701, CriteriaTypeLikeCpp::LoseDuel),
    ] {
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: cid,
            criteria_type: ctype,
            asset: 0,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: tid,
            parent_id: 0,
            criteria_id: Some(cid),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: Some(ach_id),
        });
    }
    cat.recompute_criteria_flags_cu_like_cpp();
    Arc::new(cat)
}

#[allow(clippy::too_many_arguments)]
fn spawn_duelist(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    name: &str,
    race: u8,
    pos: Position,
    area_id: u32,
    hp: u64,
    power_types: &PowerTypeStore,
) -> wow_map::PlayerHandle {
    let mut guard = canonical.lock().unwrap();
    if guard.find_map(0, 0).is_none() {
        guard.create_map_entry(0, 0, 0, ManagedMapKind::World);
    }
    let mut p = Box::new(Player::new(Some(guid.counter() as u64), false));
    p.unit_mut().world_mut().object_mut().create(guid);
    p.unit_mut().world_mut().set_name(name);
    p.unit_mut().set_race(race);
    p.unit_mut().set_class(4);
    p.unit_mut().set_level(80);
    p.unit_mut().set_max_health(hp);
    p.unit_mut().set_health(hp);
    p.unit_mut().set_death_state(DeathState::Alive);
    p.unit_mut()
        .set_weapon_damage(WeaponAttackType::BaseAttack, 800.0, 800.0);
    p.unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 1000);
    p.unit_mut()
        .set_attack_timer(WeaponAttackType::BaseAttack, 0);
    p.unit_mut().world_mut().set_zone_and_area(area_id, area_id);
    p.set_area_id_like_cpp(area_id);
    p.set_zone_id_like_cpp(area_id);
    p.set_player_aura_authority_complete_like_cpp(true);
    let mut spells = p.spell_runtime_like_cpp().clone();
    spells.set_row_authority_like_cpp(true, true);
    p.replace_spell_runtime_like_cpp(spells);
    p.gameplay_state_mut()
        .quests
        .set_status_authority_complete_like_cpp(true);
    p.unit_mut()
        .subsystems_mut()
        .auras
        .set_persisted_player_aura_authority_complete_like_cpp(true);
    p.inventory_runtime_mut_like_cpp()
        .set_equipment_inventory_authority_complete_like_cpp(true);
    p.unit_mut().set_power_index(PowerType::Energy, Some(0));
    p.unit_mut()
        .set_power_index(PowerType::ComboPoints, Some(1));
    p.unit_mut().set_max_power(PowerType::ComboPoints, 5);
    let _ = power_types;
    let handle = guard.install_detached_player_like_cpp(p).unwrap();
    guard
        .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
        .unwrap();
    handle
}

#[allow(clippy::too_many_arguments)]
fn attach_duel_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    guid: ObjectGuid,
    name: &str,
    race: u8,
    pos: Position,
    handle: wow_map::PlayerHandle,
    spell_store: &Arc<SpellStore>,
    spell_misc: &Arc<SpellMiscStore>,
    area_store: &Arc<AreaTableStore>,
    criteria: Option<Arc<CriteriaTreeCatalogLikeCpp>>,
) -> (WorldSession, flume::Receiver<Vec<u8>>, PlayerRegistration) {
    let (send_tx, send_rx) = flume::bounded(512);
    let (realm_tx, _realm_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut s = WorldSession::new(
        guid.counter() as u32,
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
    s.set_canonical_map_manager(Arc::clone(canonical));
    s.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut s);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.directory.criteria_tree_catalog = criteria;
    }
    s.set_state(SessionState::LoggedIn);
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut s);
    cat.spell_catalogs.spell_store = Some(Arc::clone(spell_store));
    cat.spell_catalogs.spell_misc_store = Some(Arc::clone(spell_misc));
    cat.spell_catalogs
        .set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
    cat.spell_catalogs.serverside_spell_store =
        Some(Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()));
    cat.quests.store = Some(Arc::new(wow_data::quest::QuestStore::default()));
    cat.area_table_store = Some(Arc::clone(area_store));

    let registration = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                race,
                4,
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
            command_tx: s.session_command_tx(),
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
    (s, send_rx, registration)
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push((u16::from_le_bytes([bytes[0], bytes[1]]), bytes));
        }
    }
    out
}

fn duel_response_packet(arbiter_guid: ObjectGuid, accepted: bool, forfeited: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bytes(&arbiter_guid.to_raw_bytes());
    pkt.write_bit(accepted);
    pkt.write_bit(forfeited);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

#[tokio::test]
async fn duel_area_flag_social_ignore_and_midpoint_arbiter_spawn_like_cpp() {
    let (spell_store, spell_misc, power_types, area_store) = build_duel_stores();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::default());
    let g1 = ObjectGuid::create_player(1, 202_101);
    let g2 = ObjectGuid::create_player(1, 202_102);
    let h1 = spawn_duelist(
        &canonical,
        g1,
        "Arthas",
        1,
        Position::new(10.0, 20.0, 5.0, 1.0),
        AREA_DUEL_FORBIDDEN,
        1_000,
        &power_types,
    );
    let h2 = spawn_duelist(
        &canonical,
        g2,
        "Uther",
        1,
        Position::new(18.0, 26.0, 5.0, 0.0),
        AREA_DUEL_ALLOWED,
        1_000,
        &power_types,
    );
    let (mut s1, rx1, _) = attach_duel_session(
        &canonical,
        &registry,
        g1,
        "Arthas",
        1,
        Position::new(10.0, 20.0, 5.0, 1.0),
        h1,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );
    let (mut s2, rx2, _) = attach_duel_session(
        &canonical,
        &registry,
        g2,
        "Uther",
        1,
        Position::new(18.0, 26.0, 5.0, 0.0),
        h2,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );

    // 1. Disallowed area rejects with SPELL_FAILED_NO_DUELING (102).
    assert!(!apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    let pkts = drain_packets(&rx1);
    let (_, failed_bytes) = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CastFailed as u16)
        .expect("CastFailed");
    let mut reader = WorldPacket::from_bytes(failed_bytes);
    reader.skip_opcode();
    let _cast_id = reader.read_packed_guid().unwrap();
    assert_eq!(reader.read_int32().unwrap(), SPELL_DUEL);
    let _vis_id = reader.read_uint32().unwrap();
    assert_eq!(
        reader.read_int32().unwrap(),
        SpellCastResult::NoDueling as i32
    );

    // 2. Move caster into allowed area, but target ignores caster -> silent rejection.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let p1 = map.get_typed_player_mut(g1).unwrap();
        p1.unit_mut()
            .world_mut()
            .set_zone_and_area(AREA_DUEL_ALLOWED, AREA_DUEL_ALLOWED);
        p1.set_area_id_like_cpp(AREA_DUEL_ALLOWED);
        map.get_typed_player_mut(g2)
            .unwrap()
            .gameplay_state_mut()
            .social
            .ignore_guids
            .push(g1);
    }
    assert!(!apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    assert!(drain_packets(&rx1).is_empty());

    // 3. Clear ignore -> spawns midpoint arbiter GO (14.0, 23.0, 5.0) & sets DuelArbiter!
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(g2)
            .unwrap()
            .gameplay_state_mut()
            .social
            .ignore_guids
            .clear();
    }
    assert!(apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    s2.run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    assert!(
        drain_packets(&rx1)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelRequested as u16)
    );
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelRequested as u16)
    );

    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    let p1 = map.get_typed_player(g1).unwrap();
    let p2 = map.get_typed_player(g2).unwrap();
    let arbiter = p1.duel_arbiter_like_cpp().expect("caster arbiter");
    assert_eq!(p2.duel_arbiter_like_cpp(), Some(arbiter));
    assert_eq!(p1.data().duel_arbiter, arbiter);
    assert!(
        p1.unit()
            .subsystems()
            .control
            .owned_gameobjects
            .contains(&arbiter)
    );
    let go = map
        .get_typed_game_object(arbiter)
        .expect("arbiter GO on canonical Map");
    assert_eq!(go.world().object().entry(), 21680);
    assert!((go.world().position().x - 14.0).abs() < 0.01);
    assert!((go.world().position().y - 23.0).abs() < 0.01);
}

#[tokio::test]
async fn duel_countdown_in_progress_and_out_of_bounds_flee_lifecycle_like_cpp() {
    let (spell_store, spell_misc, power_types, area_store) = build_duel_stores();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::default());
    let g1 = ObjectGuid::create_player(1, 202_201);
    let g2 = ObjectGuid::create_player(1, 202_202);
    let h1 = spawn_duelist(
        &canonical,
        g1,
        "Jaina",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        1_000,
        &power_types,
    );
    let h2 = spawn_duelist(
        &canonical,
        g2,
        "Thrall",
        2,
        Position::new(4.0, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        1_000,
        &power_types,
    );
    let (mut s1, rx1, _) = attach_duel_session(
        &canonical,
        &registry,
        g1,
        "Jaina",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        h1,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );
    let (mut s2, rx2, _) = attach_duel_session(
        &canonical,
        &registry,
        g2,
        "Thrall",
        2,
        Position::new(4.0, 0.0, 0.0, 0.0),
        h2,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );

    assert!(apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    s2.run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    let arbiter = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(g1)
        .unwrap()
        .duel_arbiter_like_cpp()
        .unwrap();
    drain_packets(&rx1);
    drain_packets(&rx2);

    // 1. Initiator CANNOT accept own duel (DuelHandler.cpp:61).
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::DuelResponse)
        .unwrap();
    let hc = SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(&mut s1, &hc, duel_response_packet(arbiter, true, false)).await;
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(g1)
            .unwrap()
            .duel_info_like_cpp()
            .unwrap()
            .state,
        PlayerDuelStateLikeCpp::Challenged
    );

    // 2. Target accepts -> Countdown + SMSG_DUEL_COUNTDOWN(3000) to both.
    (entry.handler)(&mut s2, &hc, duel_response_packet(arbiter, true, false)).await;
    s1.run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    assert!(
        drain_packets(&rx1)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelCountdown as u16)
    );
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelCountdown as u16)
    );

    let start_secs = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(g2)
        .unwrap()
        .duel_runtime_like_cpp()
        .unwrap()
        .start_time_secs;
    assert!(
        !tick_player_duel_from_core_like_cpp(SessionHubHostLikeCpp::core(&s2), start_secs - 1)
            .started_in_progress
    );
    let started = tick_player_duel_from_core_like_cpp(SessionHubHostLikeCpp::core(&s2), start_secs);
    assert!(started.started_in_progress);
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_player(g1)
                .unwrap()
                .duel_info_like_cpp()
                .unwrap()
                .state,
            PlayerDuelStateLikeCpp::InProgress
        );
        assert_eq!(map.get_typed_player(g1).unwrap().duel_team_like_cpp(), 1);
        assert_eq!(map.get_typed_player(g2).unwrap().duel_team_like_cpp(), 2);
    }

    // 3. Target runs > 50y from arbiter (at x=2.0) -> SMSG_DUEL_OUT_OF_BOUNDS.
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(g2)
        .unwrap()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(60.0, 0.0, 0.0, 0.0));
    let oob = tick_player_duel_from_core_like_cpp(SessionHubHostLikeCpp::core(&s2), start_secs + 1);
    assert!(oob.went_out_of_bounds);
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelOutOfBounds as u16)
    );

    // 4. Target returns <= 40y -> SMSG_DUEL_IN_BOUNDS & clears deadline.
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(g2)
        .unwrap()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(35.0, 0.0, 0.0, 0.0));
    let ib = tick_player_duel_from_core_like_cpp(SessionHubHostLikeCpp::core(&s2), start_secs + 5);
    assert!(ib.returned_in_bounds);
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelInBounds as u16)
    );

    // 5. Target flees again and stays OOB >= 10s -> DUEL_FLED!
    canonical
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(g2)
        .unwrap()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(80.0, 0.0, 0.0, 0.0));
    assert!(
        tick_player_duel_from_core_like_cpp(SessionHubHostLikeCpp::core(&s2), start_secs + 6)
            .went_out_of_bounds
    );
    drain_packets(&rx1);
    drain_packets(&rx2);
    let fled =
        tick_player_duel_from_core_like_cpp(SessionHubHostLikeCpp::core(&s2), start_secs + 16);
    let completed = fled.completed.expect("DUEL_FLED completion");
    assert_eq!(
        completed.complete_type,
        Some(PlayerDuelCompleteTypeLikeCpp::Fled)
    );
    assert!(completed.arbiter_removed);
    assert!(completed.victory_spell_cast);
    let pkts2 = drain_packets(&rx2);
    assert!(
        pkts2
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelComplete as u16)
    );
    let (_, winner_bytes) = pkts2
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::DuelWinner as u16)
        .expect("DuelWinner");
    let mut w = WorldPacket::from_bytes(winner_bytes);
    w.skip_opcode();
    let beaten_len = w.read_bits(6).unwrap() as usize;
    let winner_len = w.read_bits(6).unwrap() as usize;
    assert!(w.read_bit().unwrap(), "Fled bit must be true");
    let _ = (w.read_uint32().unwrap(), w.read_uint32().unwrap());
    assert_eq!(w.read_string(beaten_len).unwrap(), "Thrall");
    assert_eq!(w.read_string(winner_len).unwrap(), "Jaina");

    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    assert!(
        map.get_typed_game_object(arbiter).is_none(),
        "arbiter flag must despawn"
    );
    assert!(
        map.get_typed_player(g1)
            .unwrap()
            .duel_info_like_cpp()
            .is_none()
    );
    assert!(
        map.get_typed_player(g2)
            .unwrap()
            .duel_info_like_cpp()
            .is_none()
    );
    assert_eq!(map.get_typed_player(g1).unwrap().duel_team_like_cpp(), 0);
}

#[tokio::test]
async fn duel_spell_fatal_blow_interception_clamps_1hp_strips_auras_clears_cp_and_awards_criteria()
{
    let (spell_store, spell_misc, power_types, area_store) = build_duel_stores();
    let criteria = build_duel_criteria_catalog();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::default());
    let g1 = ObjectGuid::create_player(1, 202_301);
    let g2 = ObjectGuid::create_player(1, 202_302);
    let h1 = spawn_duelist(
        &canonical,
        g1,
        "Varian",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        1_000,
        &power_types,
    );
    let h2 = spawn_duelist(
        &canonical,
        g2,
        "Garrosh",
        2,
        Position::new(5.0, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        500,
        &power_types,
    );
    let (mut s1, rx1, _) = attach_duel_session(
        &canonical,
        &registry,
        g1,
        "Varian",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        h1,
        &spell_store,
        &spell_misc,
        &area_store,
        Some(Arc::clone(&criteria)),
    );
    let (mut s2, rx2, _) = attach_duel_session(
        &canonical,
        &registry,
        g2,
        "Garrosh",
        2,
        Position::new(5.0, 0.0, 0.0, 0.0),
        h2,
        &spell_store,
        &spell_misc,
        &area_store,
        Some(Arc::clone(&criteria)),
    );

    assert!(apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    s2.run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    let arbiter = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(g1)
        .unwrap()
        .duel_arbiter_like_cpp()
        .unwrap();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::DuelResponse)
        .unwrap();
    let hc = SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(&mut s2, &hc, duel_response_packet(arbiter, true, false)).await;
    let start_secs = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(g2)
        .unwrap()
        .duel_runtime_like_cpp()
        .unwrap()
        .start_time_secs;
    assert!(
        tick_player_duel_from_core_like_cpp(SessionHubHostLikeCpp::core(&s2), start_secs)
            .started_in_progress
    );

    let before_start = Instant::now()
        .checked_sub(Duration::from_secs(60))
        .unwrap_or_else(Instant::now);
    let after_start = Instant::now() + Duration::from_secs(1);
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(g1)
            .unwrap()
            .unit_mut()
            .set_power(PowerType::ComboPoints, 4);
        let p2 = map.get_typed_player_mut(g2).unwrap();
        p2.unit_mut().set_power(PowerType::ComboPoints, 3);
        for (slot, spell_id, caster, flags, flags2, applied_at) in [
            (0u8, 80001i32, g1, AFLAG_NEGATIVE, 0u32, after_start),
            (1u8, 80002i32, g1, AFLAG_POSITIVE, 0u32, after_start),
            (2u8, 80003i32, g1, AFLAG_NEGATIVE, 0u32, before_start),
            (
                3u8,
                80004i32,
                g2,
                AFLAG_POSITIVE,
                SPELL_AURA_INTERRUPT_FLAG2_DUEL_END_LIKE_CPP,
                before_start,
            ),
        ] {
            let app = AuraApplicationLikeCpp {
                spell_id,
                difficulty_id: 0,
                caster_guid: caster,
                slot,
                duration_total: 10_000,
                duration_remaining: 10_000,
                stack_count: 1,
                aura_flags: flags,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: flags2,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at,
            };
            p2.insert_player_visible_aura_like_cpp(app);
            p2.unit_mut()
                .subsystems_mut()
                .auras
                .applied_auras
                .push(AppliedAuraRef::new(spell_id as u32, caster, slot, 1));
        }
    }
    drain_packets(&rx1);
    drain_packets(&rx2);

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let target_data = SpellTargetData {
        unit: g2,
        ..Default::default()
    };
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, SPELL_LETHAL_BOLT as u32, 1);
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut s1,
        &item_gen,
        &spawns,
        SPELL_LETHAL_BOLT,
        g2,
        cast_id,
        SpellCastVisual::default(),
        target_data,
        Default::default(),
    )
    .await;

    let pkts1 = drain_packets(&rx1);
    let pkts2 = drain_packets(&rx2);
    assert!(
        pkts1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelComplete as u16)
    );
    assert!(
        pkts1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelWinner as u16)
    );
    assert!(
        pkts1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CriteriaUpdate as u16)
    );
    assert!(
        !pkts1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PvpCredit as u16)
    );
    assert!(
        pkts2
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelComplete as u16)
    );
    assert!(
        pkts2
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
    );
    assert!(
        pkts2
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PowerUpdate as u16)
    );

    let spell_go_ids: Vec<i32> = pkts1
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .filter_map(|(_, b)| {
            let mut r = WorldPacket::from_bytes(b);
            r.skip_opcode();
            let _caster = r.read_packed_guid().ok()?;
            let _cast_unit = r.read_packed_guid().ok()?;
            let _cast_id = r.read_packed_guid().ok()?;
            let _orig = r.read_packed_guid().ok()?;
            r.read_int32().ok()
        })
        .collect();
    assert!(spell_go_ids.contains(&(SPELL_DUEL_BEG_EMOTE_LIKE_CPP as i32)));
    assert!(spell_go_ids.contains(&(SPELL_DUEL_VICTORY_EMOTE_LIKE_CPP as i32)));

    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    let p1 = map.get_typed_player(g1).unwrap();
    let p2 = map.get_typed_player(g2).unwrap();
    assert_eq!(p2.unit().data().health, 1);
    assert_eq!(p2.unit().death_state(), DeathState::Alive);
    assert!(map.get_typed_game_object(arbiter).is_none());
    assert_eq!(p1.get_power(PowerType::ComboPoints), 0);
    assert_eq!(p2.get_power(PowerType::ComboPoints), 0);
    let remaining_slots: Vec<u8> = p2
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .keys()
        .copied()
        .collect();
    assert!(!remaining_slots.contains(&0));
    assert!(remaining_slots.contains(&1));
    assert!(remaining_slots.contains(&2));
    assert!(!remaining_slots.contains(&3));
}

#[tokio::test]
async fn duel_melee_and_native_periodic_and_pet_fatal_blow_interception_like_cpp() {
    let (spell_store, spell_misc, power_types, area_store) = build_duel_stores();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::default());
    let g1 = ObjectGuid::create_player(1, 202_401);
    let g2 = ObjectGuid::create_player(1, 202_402);
    let h1 = spawn_duelist(
        &canonical,
        g1,
        "Tirion",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        1_000,
        &power_types,
    );
    let h2 = spawn_duelist(
        &canonical,
        g2,
        "Saurfang",
        2,
        Position::new(1.5, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        200,
        &power_types,
    );
    let (mut s1, rx1, reg1) = attach_duel_session(
        &canonical,
        &registry,
        g1,
        "Tirion",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        h1,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );
    let (mut s2, rx2, _) = attach_duel_session(
        &canonical,
        &registry,
        g2,
        "Saurfang",
        2,
        Position::new(1.5, 0.0, 0.0, 0.0),
        h2,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );

    // Part A: Melee 1-HP interception + immediate completion via ApplyPlayerMeleeResultLikeCpp.
    assert!(apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    s2.run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(g1)
            .unwrap()
            .set_duel_opponent_in_progress_like_cpp(g2);
        map.get_typed_player_mut(g2)
            .unwrap()
            .set_duel_opponent_in_progress_like_cpp(g1);
        let u1 = map.get_typed_player_mut(g1).unwrap().unit_mut();
        let _ = u1.attack_like_cpp(g2, true, true, true);
    }
    drain_packets(&rx1);
    drain_packets(&rx2);

    let mut phase_state = PlayerMeleePhaseStateLikeCpp::default();
    let mut melee_outcome = PlayerMeleeTickOutcomeLikeCpp::default();
    let cfg = CreatureAggroConfigLikeCpp::default();
    {
        let mut guard = canonical.lock().unwrap();
        run_player_melee_phase_on_manager_like_cpp(
            &mut guard,
            &[PlayerMeleeAttackerSnapshotLikeCpp {
                registration: reg1,
                player_guid: g1,
                map_id: 0,
                instance_id: 0,
                in_combat_mirror: false,
                tap_group_guids: Vec::new(),
            }],
            100,
            &mut phase_state,
            &cfg,
            &mut melee_outcome,
        );
    }
    assert_eq!(melee_outcome.player_hits, 1);
    for cmd in melee_outcome.commands {
        handle_apply_player_melee_result_like_cpp_command_like_cpp(&mut s1, cmd);
    }
    assert!(
        drain_packets(&rx1)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelComplete as u16)
    );
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelWinner as u16)
    );
    {
        let guard = canonical.lock().unwrap();
        let p2 = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(g2)
            .unwrap();
        assert_eq!(p2.unit().data().health, 1);
        assert_eq!(p2.unit().death_state(), DeathState::Alive);
        assert!(p2.duel_info_like_cpp().is_none());
    }

    // Part B: Native damage (DoT / pet spell) from opponent's controlled minion -> clamps to 1 HP!
    let minion_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 29264, 9001);
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(g2)
            .unwrap()
            .unit_mut()
            .set_health(300);
        let mut minion = Creature::new(false);
        minion
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(minion_guid);
        minion.unit_mut().world_mut().object_mut().set_entry(29264);
        let _ = minion.unit_mut().world_mut().set_map(0, 0);
        minion
            .unit_mut()
            .world_mut()
            .relocate(Position::new(1.0, 0.0, 0.0, 0.0));
        minion.unit_mut().subsystems_mut().control.owner_guid = Some(g1);
        let _ = map.insert_map_object_record(MapObjectRecord::new_creature(minion).unwrap());
    }
    assert!(apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(g1)
            .unwrap()
            .set_duel_opponent_in_progress_like_cpp(g2);
        map.get_typed_player_mut(g2)
            .unwrap()
            .set_duel_opponent_in_progress_like_cpp(g1);
    }
    drain_packets(&rx2);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let res = apply_player_damage_with_native_death_like_cpp(
        &mut s2,
        1_000,
        PlayerDeathOperationContext::new(minion_guid, true),
        &spawns,
        &item_gen,
    )
    .await
    .expect("pet duel damage");
    assert!(!res.killed);
    assert_eq!(res.health_after, 1);
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelComplete as u16)
    );
}

#[tokio::test]
async fn duel_unrelated_death_and_logout_cleanup_interrupt_duel_like_cpp() {
    let (spell_store, spell_misc, power_types, area_store) = build_duel_stores();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::default());
    let g1 = ObjectGuid::create_player(1, 202_501);
    let g2 = ObjectGuid::create_player(1, 202_502);
    let mob = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 6, 999);
    let h1 = spawn_duelist(
        &canonical,
        g1,
        "Khadgar",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        500,
        &power_types,
    );
    let h2 = spawn_duelist(
        &canonical,
        g2,
        "Medivh",
        1,
        Position::new(2.0, 0.0, 0.0, 0.0),
        AREA_DUEL_ALLOWED,
        500,
        &power_types,
    );
    let (mut s1, rx1, _) = attach_duel_session(
        &canonical,
        &registry,
        g1,
        "Khadgar",
        1,
        Position::new(0.0, 0.0, 0.0, 0.0),
        h1,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );
    let (_s2, rx2, _) = attach_duel_session(
        &canonical,
        &registry,
        g2,
        "Medivh",
        1,
        Position::new(2.0, 0.0, 0.0, 0.0),
        h2,
        &spell_store,
        &spell_misc,
        &area_store,
        None,
    );

    // Part A: Unrelated mob kills player during duel -> player dies & duel is DUEL_INTERRUPTED!
    assert!(apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    let arbiter1 = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(g1)
        .unwrap()
        .duel_arbiter_like_cpp()
        .unwrap();
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(g1)
            .unwrap()
            .set_duel_opponent_in_progress_like_cpp(g2);
        map.get_typed_player_mut(g2)
            .unwrap()
            .set_duel_opponent_in_progress_like_cpp(g1);
    }
    drain_packets(&rx1);
    drain_packets(&rx2);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let death = apply_player_damage_with_native_death_like_cpp(
        &mut s1,
        1_000,
        PlayerDeathOperationContext::new(mob, false),
        &spawns,
        &item_gen,
    )
    .await
    .expect("unrelated lethal hit");
    assert!(death.killed);
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelComplete as u16)
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_game_object(arbiter1).is_none());
        assert!(
            map.get_typed_player(g2)
                .unwrap()
                .duel_info_like_cpp()
                .is_none()
        );
    }

    // Part B: Logout cleanup interrupts an active duel & removes arbiter flag (`Player.cpp:381`).
    {
        let mut guard = canonical.lock().unwrap();
        let p1 = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(g1)
            .unwrap();
        p1.unit_mut().set_death_state(DeathState::Alive);
        p1.unit_mut().set_health(500);
    }
    assert!(apply_duel_effect_like_cpp(&mut s1, SPELL_DUEL, 21680, g2));
    let arbiter2 = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(g1)
        .unwrap()
        .duel_arbiter_like_cpp()
        .unwrap();
    drain_packets(&rx2);
    let _ = cleanup_shared_runtime_state(&mut s1);
    assert!(
        drain_packets(&rx2)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelComplete as u16)
    );
    let guard = canonical.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    assert!(map.get_typed_game_object(arbiter2).is_none());
    assert!(
        map.get_typed_player(g2)
            .unwrap()
            .duel_info_like_cpp()
            .is_none()
    );
}
