// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.183 production-linked integration tests:
//! 1. Creature `SpellCastingRequirements::RequiresSpellFocus` nearby spawned same-phase
//!    `GAMEOBJECT_TYPE_SPELL_FOCUS` (`8`) and `GAMEOBJECT_TYPE_UI_LINK` (`48`) 3D scan.
//! 2. `CreatureAggro` `ReputationMgr::GetForcedRankIfAny` precedence over
//!    `CONTESTED_GUARD` + `PLAYER_FLAGS_CONTESTED_PVP` and `UnitFlags2::IGNORE_REPUTATION`.
//! 3. `SpellHistory` event-start cooldowns (`SPELL_ATTR0_COOLDOWN_ON_EVENT` /
//!    `SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT`): `on_hold` on aura apply,
//!    `SMSG_COOLDOWN_EVENT` + real countdown on aura remove (including category sibling
//!    and creature-cast auras).
//! 4. Vehicle-passenger threat & aggro exclusion (`Creature::_IsTargetAcceptable`,
//!    `Creature.cpp:2631`): direct ride and nested `m_vehicle->GetBase()->IsOnVehicle(target)`.

use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, PowerType, ServerOpcodes, UnitFlags2};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::{
    FactionEntry, FactionStore, FactionTemplateEntry, FactionTemplateStore,
};
use wow_data::reputation::ReputationRankLikeCpp;
use wow_data::spell::aura_types::SPELL_AURA_DUMMY;
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_SCHOOL_DAMAGE};
use wow_data::{
    AreaTableStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore,
    SpellCastingRequirementsEntry, SpellCastingRequirementsStore, SpellCategoriesEntry,
    SpellCategoriesStore, SpellCategoryEntry, SpellCategoryStore, SpellCooldownsEntry,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftStore,
};
use wow_entities::{Creature, GameObject, MapObjectRecord, Player, SpellFocusUseSource};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_session::SessionConnection;
use wow_world_application::player_aura_application_cx_like_cpp;
use wow_world_core::session::state::SessionFixtures;
use wow_world_core::session::{
    CreatureAggroConfigLikeCpp, HubMut, SessionCatalogs, SessionCore, SessionState,
    SessionWorldConfig,
};
use wow_world_creature::canonical_creatures::all_canonical_creatures_selection_like_cpp;
use wow_world_creature::{
    AdmittedCanonicalCreatureStoreLikeCpp, run_creature_aggro_phase_on_store_like_cpp,
    run_creature_spell_phase_on_manager_like_cpp,
};
use wow_world_entities::creature_aggro_contracts::CreatureSpellTickOutcomeLikeCpp;
use wow_world_inventory::InventoryState;
use wow_world_loot::LootState;
use wow_world_quest::SessionQuestState;
use wow_world_spell::SessionSpellState;
use wow_world_test_support::creature_ai::{
    aggro_candidate_like_cpp, aggro_hostile_config_like_cpp, creature_ai_spell_test_config_like_cpp,
};

const SPELL_ATTR0_COOLDOWN_ON_EVENT: i32 = 0x0200_0000;
const SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT: i32 = 0x04;
const CONTESTED_GUARD_FLAG: u16 = 0x1000;

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn spawn_turret_and_player(
    creature_counter: i64,
    player_counter: i64,
    spell_id: u32,
) -> (MapManager, ObjectGuid, ObjectGuid) {
    let mut manager = MapManager::new(300_000, 10);
    let _ = manager.create_world_map(0, 0);
    let creature_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 92_400, creature_counter);
    let player_guid = ObjectGuid::create_player(1, player_counter);

    let mut p = Player::new(Some(1), false);
    p.unit_mut().world_mut().object_mut().create(player_guid);
    p.unit_mut().world_mut().set_map(0, 0).unwrap();
    p.unit_mut().set_race(1);
    p.unit_mut().set_class(1);
    p.unit_mut().set_faction(1);
    p.unit_mut().set_level(80);
    p.unit_mut().set_max_health(5_000);
    p.unit_mut().set_health(5_000);
    p.unit_mut().set_death_state(DeathState::Alive);
    p.unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    p.unit_mut().world_mut().object_mut().add_to_world();
    let handle = manager
        .install_detached_player_like_cpp(Box::new(p))
        .unwrap();
    manager
        .attach_player_like_cpp(
            handle,
            MapKey::new(0, 0),
            Position::new(12.0, 10.0, 0.0, 0.0),
        )
        .unwrap();

    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(creature_guid);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(80);
    c.set_faction(14);
    c.unit_mut().set_max_health(5_000);
    c.unit_mut().set_health(5_000);
    c.set_power_type(PowerType::Mana);
    c.unit_mut().set_max_power(PowerType::Mana, 5_000);
    c.unit_mut().set_power(PowerType::Mana, 5_000);
    c.set_spell(0, spell_id);
    c.set_ai_identity_runtime(92_400, 14, 0, 0);
    c.set_ai_identity_names_runtime_like_cpp("TurretAI", "");
    c.unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    c.unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_cast_log_aura_authority_inert_like_cpp(true);
    c.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(42);
    c.enter_combat(player_guid);
    c.unit_mut()
        .subsystems_mut()
        .combat
        .add_threat(player_guid, 10.0);
    c.unit_mut().world_mut().object_mut().add_to_world();
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();

    (manager, creature_guid, player_guid)
}

fn spawn_focus_go(
    manager: &mut MapManager,
    low: i64,
    pos: Position,
    focus_type: u32,
    radius: u32,
    spawned: bool,
    phase_id: Option<u32>,
) -> ObjectGuid {
    let guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 92_450, low);
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(guid);
    go.world_mut().object_mut().set_entry(92_450);
    go.world_mut().set_map(0, 0).unwrap();
    go.world_mut().relocate(pos);
    go.set_represented_spell_focus_use_source_like_cpp(Some(SpellFocusUseSource {
        focus_type,
        radius,
        linked_trap_entry: 0,
    }));
    if !spawned {
        go.set_respawn_delay_time(60);
        go.set_respawn_time(999_999);
    }
    if let Some(pid) = phase_id {
        go.world_mut().phase_shift_mut().insert(pid);
    }
    go.world_mut().object_mut().add_to_world();
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    guid
}

#[test]
fn p2_183_creature_spell_focus_nearby_go_phase_radius_and_despawn_like_cpp() {
    const SPELL_FOCUS_CAST: u32 = 92_401;
    const FOCUS_TYPE: u16 = 777;

    let focus_spell_info = SpellInfo {
        spell_id: SPELL_FOCUS_CAST as i32,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: 100,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: u32::from(FOCUS_TYPE),
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 100,
            implicit_target_1: 6,
            ..Default::default()
        }],
    };
    let mut config = creature_ai_spell_test_config_like_cpp(focus_spell_info, false, 30.0);
    config.spell_casting_requirements_store =
        Some(Arc::new(SpellCastingRequirementsStore::from_entries([
            SpellCastingRequirementsEntry {
                id: 1,
                spell_id: SPELL_FOCUS_CAST as i32,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 0,
                required_aura_vision: 0,
                requires_spell_focus: FOCUS_TYPE,
            },
        ])));
    config.area_table_store = Some(Arc::new(AreaTableStore::from_entries([])));

    let run_once = |manager: &mut MapManager| {
        let (maps, objects) = all_canonical_creatures_selection_like_cpp(manager);
        let mut outcome = CreatureSpellTickOutcomeLikeCpp::default();
        run_creature_spell_phase_on_manager_like_cpp(
            manager,
            &maps,
            &objects,
            &config,
            &mut outcome,
        );
        outcome
    };

    // 1. No focus GO -> Rejected (0 unrepresented, 0 casts).
    let (mut mgr_none, _, _) = spawn_turret_and_player(1, 92_401, SPELL_FOCUS_CAST);
    let out_none = run_once(&mut mgr_none);
    assert_eq!(out_none.spell_casting_requirements_unrepresented, 0);
    assert_eq!(out_none.casts_ready, 0);

    // 2. Despawned focus GO -> Rejected.
    let (mut mgr_despawned, _, _) = spawn_turret_and_player(2, 92_402, SPELL_FOCUS_CAST);
    let _ = spawn_focus_go(
        &mut mgr_despawned,
        10,
        Position::new(11.0, 10.0, 0.0, 0.0),
        u32::from(FOCUS_TYPE),
        10,
        false,
        None,
    );
    let out_despawned = run_once(&mut mgr_despawned);
    assert_eq!(out_despawned.casts_ready, 0);

    // 3. Spawned focus GO in a DIFFERENT phase -> Rejected.
    let (mut mgr_phase, _, _) = spawn_turret_and_player(3, 92_403, SPELL_FOCUS_CAST);
    let _ = spawn_focus_go(
        &mut mgr_phase,
        11,
        Position::new(11.0, 10.0, 0.0, 0.0),
        u32::from(FOCUS_TYPE),
        10,
        true,
        Some(42),
    );
    let out_phase = run_once(&mut mgr_phase);
    assert_eq!(out_phase.casts_ready, 0);

    // 4. Spawned focus GO outside 3D radius (Z=25 > radius=10) -> Rejected.
    let (mut mgr_zfar, _, _) = spawn_turret_and_player(4, 92_404, SPELL_FOCUS_CAST);
    let _ = spawn_focus_go(
        &mut mgr_zfar,
        12,
        Position::new(10.0, 10.0, 25.0, 0.0),
        u32::from(FOCUS_TYPE),
        10,
        true,
        None,
    );
    let out_zfar = run_once(&mut mgr_zfar);
    assert_eq!(out_zfar.casts_ready, 0);

    // 5. Spawned same-phase focus GO inside 3D radius -> ALLOWED & CASTS!
    let (mut mgr_ok, _, _) = spawn_turret_and_player(5, 92_405, SPELL_FOCUS_CAST);
    let _ = spawn_focus_go(
        &mut mgr_ok,
        13,
        Position::new(10.0, 10.0, 5.0, 0.0),
        u32::from(FOCUS_TYPE),
        10,
        true,
        None,
    );
    let out_ok = run_once(&mut mgr_ok);
    assert_eq!(out_ok.spell_casting_requirements_unrepresented, 0);
    assert_eq!(out_ok.casts_ready, 1);
}

#[test]
fn p2_183_forced_reputation_beats_contested_guard_and_ignore_reputation_like_cpp() {
    const GUARD_FACTION_TEMPLATE: u32 = 1001;
    const GUARD_FACTION: u32 = 72;
    const PLAYER_FACTION_TEMPLATE: u32 = 1;

    let mut config = CreatureAggroConfigLikeCpp {
        faction_template_store: Some(Arc::new(FactionTemplateStore::from_entries([
            FactionTemplateEntry {
                id: GUARD_FACTION_TEMPLATE,
                faction: GUARD_FACTION as u16,
                flags: CONTESTED_GUARD_FLAG,
                faction_group: 1,
                friend_group: 7,
                enemy_group: 0,
                enemies: [0; 8],
                friend: [0; 8],
            },
            FactionTemplateEntry {
                id: PLAYER_FACTION_TEMPLATE,
                faction: 1,
                flags: 0,
                faction_group: 2,
                friend_group: 2,
                enemy_group: 4,
                enemies: [0; 8],
                friend: [0; 8],
            },
        ]))),
        faction_store: Some(Arc::new(FactionStore::from_entries([FactionEntry {
            id: GUARD_FACTION,
            reputation_race_mask: [0; 4],
            reputation_index: 5,
            parent_faction_id: 0,
            friendship_rep_id: 0,
            flags: 0,
            paragon_faction_id: 0,
            renown_faction_id: 0,
            renown_currency_id: 0,
            reputation_class_mask: [0; 4],
            reputation_flags: [0; 4],
            reputation_base: [0; 4],
            reputation_max: [0; 4],
            parent_faction_mod: [0.0; 2],
            parent_faction_cap: [0; 2],
        }]))),
        ..Default::default()
    };
    config.creature_aggro_rate = 1.0;

    let spawn_guard = |low: i64| {
        let mut mgr = MapManager::new(300_000, 10);
        mgr.create_world_map(0, 0);
        let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 92_410, low);
        let mut guard = Creature::new(false);
        guard.unit_mut().world_mut().object_mut().create(guid);
        guard.unit_mut().world_mut().set_map(0, 0).unwrap();
        guard
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
        guard.unit_mut().set_death_state(DeathState::Alive);
        guard.unit_mut().set_level(80);
        guard.unit_mut().set_max_health(5_000);
        guard.unit_mut().set_health(5_000);
        guard.set_faction(GUARD_FACTION_TEMPLATE);
        guard.set_ai_identity_runtime(92_410, GUARD_FACTION_TEMPLATE, 0, 0);
        guard.unit_mut().world_mut().object_mut().add_to_world();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(guard).unwrap())
            .unwrap();
        mgr
    };

    let player_guid = ObjectGuid::create_player(1, 92_411);

    // 1. Contested PvP player without forced rank -> CONTESTED_GUARD aggros (Hostile).
    let mut mgr1 = spawn_guard(1);
    let mut cand1 = aggro_candidate_like_cpp(player_guid, Position::new(12.0, 10.0, 0.0, 0.0));
    cand1.player_is_contested_pvp = true;
    let (maps1, objs1) = all_canonical_creatures_selection_like_cpp(&mgr1);
    let mut store1 = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr1, &maps1, &objs1);
    let out1 = run_creature_aggro_phase_on_store_like_cpp(&mut store1, None, &[cand1], &config);
    assert_eq!(
        out1.aggro_starts, 1,
        "CONTESTED_GUARD must aggro contested PvP player"
    );

    // 2. Forced Friendly rank MUST beat CONTESTED_GUARD + PLAYER_FLAGS_CONTESTED_PVP (`Object.cpp:2748`).
    let mut mgr2 = spawn_guard(2);
    let mut cand2 = aggro_candidate_like_cpp(player_guid, Position::new(12.0, 10.0, 0.0, 0.0));
    cand2.player_is_contested_pvp = true;
    cand2.player_forced_reputation_ranks = vec![(GUARD_FACTION, ReputationRankLikeCpp::Friendly)];
    let (maps2, objs2) = all_canonical_creatures_selection_like_cpp(&mgr2);
    let mut store2 = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr2, &maps2, &objs2);
    let out2 = run_creature_aggro_phase_on_store_like_cpp(&mut store2, None, &[cand2], &config);
    assert_eq!(
        out2.aggro_starts, 0,
        "GetForcedRankIfAny(Friendly) must take precedence over CONTESTED_GUARD"
    );
    assert_eq!(out2.hostility_rejections, 1);

    // 3. Forced Hostile rank beats friendly faction template AND UnitFlags2::IGNORE_REPUTATION.
    let mut mgr3 = spawn_guard(3);
    let mut cand3 = aggro_candidate_like_cpp(player_guid, Position::new(12.0, 10.0, 0.0, 0.0));
    cand3.player_unit_flags2 = UnitFlags2::IGNORE_REPUTATION.bits();
    cand3.player_forced_reputation_ranks = vec![(GUARD_FACTION, ReputationRankLikeCpp::Hostile)];
    let (maps3, objs3) = all_canonical_creatures_selection_like_cpp(&mgr3);
    let mut store3 = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr3, &maps3, &objs3);
    let out3 = run_creature_aggro_phase_on_store_like_cpp(&mut store3, None, &[cand3], &config);
    assert_eq!(
        out3.aggro_starts, 1,
        "GetForcedRankIfAny(Hostile) must override IGNORE_REPUTATION and friendly template"
    );
}

#[test]
fn p2_183_event_start_cooldown_aura_apply_on_hold_and_remove_sends_cooldown_event_like_cpp() {
    const SPELL_EVENT_ATTR: i32 = 92_421;
    const SPELL_EVENT_CAT_A: i32 = 92_422;
    const SPELL_EVENT_CAT_B: i32 = 92_423;
    const SPELL_CREATURE_EVENT: i32 = 92_424;
    const EVENT_CAT_ID: u32 = 9_242;

    let mut attrs_event = [0i32; 15];
    attrs_event[0] = SPELL_ATTR0_COOLDOWN_ON_EVENT;
    let misc_row = |id: u32, spell_id: i32, attributes: [i32; 15]| SpellMiscEntry {
        id,
        attributes,
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: 1,
        range_index: 0,
        school_mask: 1,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: spell_id as u32,
    };
    let eff_row = |id: u32, spell_id: i32| SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect: SPELL_EFFECT_APPLY_AURA,
        effect_aura: SPELL_AURA_DUMMY as i16,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: 0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 0.0,
        effect_chain_targets: 0,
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
        effect_base_points: 0,
        effect_die_sides: 0,
        effect_misc_value: [0, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    };

    let base_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_EVENT_ATTR as u32, 0),
        (SPELL_EVENT_CAT_A as u32, 0),
        (SPELL_EVENT_CAT_B as u32, 0),
        (SPELL_CREATURE_EVENT as u32, 0),
    ]);
    let spell_store = Arc::new(base_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                SpellCategoriesEntry {
                    id: 1,
                    spell_id: SPELL_EVENT_CAT_A as u32,
                    difficulty_id: 0,
                    category: EVENT_CAT_ID as i16,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 2,
                    spell_id: SPELL_EVENT_CAT_B as u32,
                    difficulty_id: 0,
                    category: EVENT_CAT_ID as i16,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
            ]),
            SpellMiscStore::from_entries([
                misc_row(1, SPELL_EVENT_ATTR, attrs_event),
                misc_row(2, SPELL_EVENT_CAT_A, [0; 15]),
                misc_row(3, SPELL_EVENT_CAT_B, [0; 15]),
                misc_row(4, SPELL_CREATURE_EVENT, attrs_event),
            ]),
            SpellEffectDb2Store::from_entries([
                eff_row(1, SPELL_EVENT_ATTR),
                eff_row(2, SPELL_EVENT_CAT_A),
                eff_row(3, SPELL_EVENT_CAT_B),
                eff_row(4, SPELL_CREATURE_EVENT),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([
                SpellCooldownsEntry {
                    id: 1,
                    difficulty_id: 0,
                    category_recovery_time: 0,
                    recovery_time: 30_000,
                    start_recovery_time: 0,
                    spell_id: SPELL_EVENT_ATTR as u32,
                },
                SpellCooldownsEntry {
                    id: 2,
                    difficulty_id: 0,
                    category_recovery_time: 25_000,
                    recovery_time: 25_000,
                    start_recovery_time: 0,
                    spell_id: SPELL_EVENT_CAT_A as u32,
                },
                SpellCooldownsEntry {
                    id: 3,
                    difficulty_id: 0,
                    category_recovery_time: 20_000,
                    recovery_time: 20_000,
                    start_recovery_time: 0,
                    spell_id: SPELL_EVENT_CAT_B as u32,
                },
                SpellCooldownsEntry {
                    id: 4,
                    difficulty_id: 0,
                    category_recovery_time: 0,
                    recovery_time: 40_000,
                    start_recovery_time: 0,
                    spell_id: SPELL_CREATURE_EVENT as u32,
                },
            ]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_guid = ObjectGuid::create_player(1, 92_421);
    let creature_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 92_420, 1);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(1.0, 2.0, 3.0, 0.0))
            .unwrap();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(creature_guid);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().object_mut().add_to_world();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
        h
    };
    let (_input, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::bounded(8);
    let mut core = SessionCore::new_for_world_session_like_cpp(
        1,
        "EventCd".into(),
        0,
        2,
        2,
        54261,
        "enUS".into(),
        command_tx,
        command_rx,
        SessionConnection::new(send_tx, packet_rx),
        Vec::new(),
    );
    core.player_guid = Some(player_guid);
    core.player_handle_like_cpp = Some(handle);
    core.current_map_id = 0;
    core.state = SessionState::LoggedIn;
    core.canonical_map_manager = Some(Arc::clone(&manager));

    let mut catalogs = SessionCatalogs::default();
    catalogs.spell_catalogs.spell_store = Some(spell_store);
    catalogs.spell_catalogs.spell_category_store =
        Some(Arc::new(SpellCategoryStore::from_entries([
            SpellCategoryEntry {
                id: EVENT_CAT_ID,
                name: String::new(),
                flags: SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT,
                uses_per_week: 0,
                max_charges: 0,
                charge_recovery_time: 0,
                type_mask: 0,
            },
        ])));
    catalogs.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    let config = SessionWorldConfig::default();
    let mut fixtures = SessionFixtures::default();
    let mut spell_state = SessionSpellState::new_like_cpp();
    let mut inventory = InventoryState::new_like_cpp();
    let loot = LootState::new_like_cpp();
    let quest_state = SessionQuestState::new();

    macro_rules! with_cx {
        ($cx:ident => $body:expr) => {{
            let hub = HubMut {
                core: &mut core,
                catalogs: &catalogs,
                config: &config,
                fixtures: &mut fixtures,
            };
            let mut $cx = player_aura_application_cx_like_cpp(
                hub,
                &mut spell_state,
                &mut inventory,
                &loot,
                &quest_state,
                false,
            );
            $body
        }};
    }

    let read_player_cd = |spell_id: u32| {
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                p.unit().subsystems().spells.history.cooldown(spell_id)
            })
            .flatten()
    };

    // 1. Apply SPELL_ATTR0_COOLDOWN_ON_EVENT aura -> on_hold = true, NO CooldownEvent packet.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_EVENT_ATTR, player_guid, 15_000, 1, 1).unwrap());
    let cd_held =
        read_player_cd(SPELL_EVENT_ATTR as u32).expect("on_hold cooldown placed on apply");
    assert!(cd_held.on_hold);
    let pkts = drain_packets(&send_rx);
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CooldownEvent as u16),
        "apply must not emit SMSG_COOLDOWN_EVENT"
    );

    // 2. Remove aura -> SMSG_COOLDOWN_EVENT emitted, on_hold released to real 30s countdown.
    with_cx!(cx => cx.remove_aura_like_cpp(0).unwrap());
    let cd_active = read_player_cd(SPELL_EVENT_ATTR as u32).expect("active cooldown after remove");
    assert!(!cd_active.on_hold);
    assert!(
        cd_active.cooldown_end_ms < cd_held.cooldown_end_ms,
        "real 30s cooldown must overwrite InfinityCooldownDelay on_hold entry"
    );
    let cd_events: Vec<(i32, bool)> = drain_packets(&send_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::CooldownEvent as u16)
        .map(|(_, body)| {
            let mut r = WorldPacket::from_bytes(&body);
            (r.read_int32().unwrap(), r.read_bit().unwrap())
        })
        .collect();
    assert_eq!(cd_events, vec![(SPELL_EVENT_ATTR, false)]);

    // 3. Category-gated sibling release: apply A (holds category), then apply & remove B ->
    //    emits CooldownEvent for sibling A then B when B removes (if A still held category).
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_EVENT_CAT_A, player_guid, 15_000, 1, 1).unwrap());
    // Seed category_cooldowns[EVENT_CAT_ID] -> SPELL_EVENT_CAT_A, then apply B & restore A as holder
    // to prove SendCooldownEvent walks _categoryCooldowns[category] before emitting B.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_EVENT_CAT_B, player_guid, 15_000, 1, 1).unwrap());
    {
        let mut mgr = manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(handle, |p| {
            p.unit_mut()
                .subsystems_mut()
                .spells
                .history
                .category_cooldowns
                .insert(EVENT_CAT_ID, SPELL_EVENT_CAT_A as u32);
        });
    }
    let _ = drain_packets(&send_rx);
    with_cx!(cx => cx.remove_aura_like_cpp(1).unwrap());
    let cat_events: Vec<i32> = drain_packets(&send_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::CooldownEvent as u16)
        .map(|(_, body)| WorldPacket::from_bytes(&body).read_int32().unwrap())
        .collect();
    assert_eq!(cat_events, vec![SPELL_EVENT_CAT_A, SPELL_EVENT_CAT_B]);
    assert!(!read_player_cd(SPELL_EVENT_CAT_A as u32).unwrap().on_hold);
    assert!(!read_player_cd(SPELL_EVENT_CAT_B as u32).unwrap().on_hold);

    // 4. Creature-cast event-cooldown aura removed from player starts creature's cooldown
    //    without sending SMSG_COOLDOWN_EVENT to the target player.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_CREATURE_EVENT, creature_guid, 15_000, 1, 1).unwrap());
    let _ = drain_packets(&send_rx);
    with_cx!(cx => cx.remove_aura_like_cpp(1).unwrap());
    assert!(
        !drain_packets(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CooldownEvent as u16),
        "creature caster must not send SMSG_COOLDOWN_EVENT to victim player"
    );
    let creature_cd = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(creature_guid)
        .unwrap()
        .unit()
        .subsystems()
        .spells
        .history
        .cooldown(SPELL_CREATURE_EVENT as u32);
    assert!(creature_cd.is_some_and(|cd| !cd.on_hold));
}

#[test]
fn p2_183_vehicle_passenger_threat_and_aggro_exclusion_like_cpp() {
    let config = aggro_hostile_config_like_cpp();
    let player_guid = ObjectGuid::create_player(1, 92_431);
    let rider_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 92_430, 1);
    let base_veh_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 92_431, 2);

    let spawn_mob =
        |mgr: &mut MapManager, guid: ObjectGuid, entry: u32, veh: Option<ObjectGuid>| {
            let mut c = Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(guid);
            c.unit_mut().world_mut().set_map(0, 0).unwrap();
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
            c.unit_mut().set_death_state(DeathState::Alive);
            c.unit_mut().set_level(80);
            c.unit_mut().set_max_health(5_000);
            c.unit_mut().set_health(5_000);
            c.set_faction(14);
            c.set_ai_identity_runtime(entry, 14, 0, 0);
            if let Some(v) = veh {
                c.unit_mut()
                    .subsystems_mut()
                    .vehicle
                    .enter_vehicle(v, Some(0));
            }
            c.unit_mut().world_mut().object_mut().add_to_world();
            mgr.find_map_mut(0, 0)
                .unwrap()
                .map_mut()
                .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
                .unwrap();
        };

    let cand = aggro_candidate_like_cpp(player_guid, Position::new(12.0, 10.0, 0.0, 0.0));

    // 1. Direct ride: creature riding player_guid rejects aggro AND takes existing threat offline.
    let mut mgr1 = MapManager::new(300_000, 10);
    mgr1.create_world_map(0, 0);
    spawn_mob(&mut mgr1, rider_guid, 92_430, Some(player_guid));
    let (maps1, objs1) = all_canonical_creatures_selection_like_cpp(&mgr1);
    let mut store1 = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr1, &maps1, &objs1);
    let out1 =
        run_creature_aggro_phase_on_store_like_cpp(&mut store1, None, &[cand.clone()], &config);
    assert_eq!(
        out1.aggro_starts, 0,
        "creature riding player must not aggro player"
    );
    assert_eq!(out1.targetability_rejections, 1);

    // Put player into rider's threat list -> must transition offline and evade!
    mgr1.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(rider_guid, |c| {
            c.enter_combat(player_guid);
            c.unit_mut()
                .subsystems_mut()
                .combat
                .add_threat(player_guid, 50.0);
        });
    let (maps1b, objs1b) = all_canonical_creatures_selection_like_cpp(&mgr1);
    let mut store1b =
        AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr1, &maps1b, &objs1b);
    let out1b =
        run_creature_aggro_phase_on_store_like_cpp(&mut store1b, None, &[cand.clone()], &config);
    assert_eq!(
        out1b.evades_started, 1,
        "direct vehicle base threat must go offline and evade"
    );

    // 2. Nested ride (`m_vehicle->GetBase()->IsOnVehicle(target)`):
    //    rider rides base_veh_guid, which rides player_guid -> rider rejects player_guid!
    let mut mgr2 = MapManager::new(300_000, 10);
    mgr2.create_world_map(0, 0);
    spawn_mob(&mut mgr2, base_veh_guid, 92_431, Some(player_guid));
    spawn_mob(&mut mgr2, rider_guid, 92_430, Some(base_veh_guid));
    let (maps2, objs2) = all_canonical_creatures_selection_like_cpp(&mgr2);
    let mut store2 = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr2, &maps2, &objs2);
    let out2 =
        run_creature_aggro_phase_on_store_like_cpp(&mut store2, None, &[cand.clone()], &config);
    assert_eq!(
        out2.aggro_starts, 0,
        "nested vehicle passenger must not aggro root vehicle player"
    );
    assert_eq!(out2.targetability_rejections, 2);

    // 3. After exiting vehicle, rider immediately aggros player_guid.
    mgr2.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(rider_guid, |c| {
            c.unit_mut().subsystems_mut().vehicle.exit_vehicle();
        });
    let (maps3, objs3) = all_canonical_creatures_selection_like_cpp(&mgr2);
    let mut store3 = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(&mut mgr2, &maps3, &objs3);
    let out3 = run_creature_aggro_phase_on_store_like_cpp(&mut store3, None, &[cand], &config);
    assert_eq!(
        out3.aggro_starts, 1,
        "exiting vehicle restores normal aggro"
    );
}
