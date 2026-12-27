// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.136 integration tests:
//! 1. Live `Unit::MeleeDamageBonusTaken` (`Unit.cpp:7670-7777`) on melee and ranged
//!    direct spells (`creature_damage.rs`) and periodic DoTs (`periodic_tick_and_dispel.rs`):
//!    - Melee spells (`SPELL_DAMAGE_CLASS_MELEE`) apply flat `14` + `125`, pct `87` (even under
//!      `ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS`), `126`, Druid Shred/Maul bleed `255` injection,
//!      and Cheat Death `45182`, without double-counting `14` in `SpellDamageBonusDone`.
//!    - Ranged spells (`SPELL_DAMAGE_CLASS_RANGED`) apply flat `14` + `113` and pct `114`
//!      (ignoring `125`/`126`).
//!    - Periodic melee DoTs (`SPELL_DAMAGE_CLASS_MELEE`) route through `MeleeDamageBonusTaken`
//!      with `is_dot = true`, applying `14` + `125` + `126` + `295`.
//! 2. Live instant current-HP and current-mana shifts on max-HP / max-power auras
//!    (`SpellAuraEffects.cpp:3875-4127`) via `apply_aura_with_effect_mask_like_cpp` and
//!    `remove_aura_like_cpp`:
//!    - `34`/`230`/`250`: adds flat HP on apply, does NOT re-heal on same-stack refresh,
//!      subtracts flat HP on removal clamped to `>= 1` HP while alive.
//!    - `133`/`145`: preserves HP% on apply and removal.
//!    - `132`/`178` (Mana): shifts current mana by `new_max_mana - old_max_mana` on apply/remove.
//!    - `35`/`282`: updates max mana / max health without boosting current HP or current mana.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::{ChrClassesEntry, ChrClassesStore};
use wow_data::spell::attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS;
use wow_data::spell::aura_types::{
    SPELL_AURA_DUMMY, SPELL_AURA_MOD_BASE_HEALTH_PCT, SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
    SPELL_AURA_MOD_DAMAGE_TAKEN, SPELL_AURA_MOD_INCREASE_ENERGY,
    SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT, SPELL_AURA_MOD_INCREASE_HEALTH,
    SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT, SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT,
    SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT,
    SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN, SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN,
    SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT, SPELL_AURA_PERIODIC_DAMAGE,
};
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_SCHOOL_DAMAGE};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, PlayerLevelStats, PlayerStatsStore,
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellClassOptionsEntry, SpellClassOptionsStore, SpellCooldownsStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry,
    SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, SpellCastMetadata};
use wow_map::{MapKey, MapManager};
use wow_session::SessionConnection;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_application::player_aura_application_cx_like_cpp;
use wow_world_core::session::state::SessionFixtures;
use wow_world_core::session::{
    HubMut, SessionCatalogs, SessionCore, SessionHubHostLikeCpp, SessionState, SessionWorldConfig,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_inventory::InventoryState;
use wow_world_loot::LootState;
use wow_world_quest::SessionQuestState;
use wow_world_spell::spell_crit_and_resist::{
    SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP, SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP,
};
use wow_world_spell::{
    SessionSpellState, SpellEffectHostLikeCpp, execute_server_triggered_spell_like_cpp,
    represented_spell_damage_bonus_done_like_cpp, tick_periodic_auras_like_cpp,
};

fn db2_eff(
    id: u32,
    spell_id: u32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc_value: [i32; 2],
    period_ms: i32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura_type as i16,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: period_ms,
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
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: misc_value,
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [6, 0],
    }
}

fn spell_info(
    spell_id: i32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc_value_1: i32,
    amplitude_ms: f32,
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: (aura_type != 0).then_some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_aura: aura_type,
            effect_amplitude: amplitude_ms,
            effect_base_points: base_points,
            effect_misc_value_1: misc_value_1,
            ..Default::default()
        }],
    }
}

fn category_entry(id: u32, spell_id: u32, defense_type: i8) -> SpellCategoriesEntry {
    SpellCategoriesEntry {
        id,
        spell_id,
        difficulty_id: 0,
        category: 0,
        defense_type,
        dispel_type: 0,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    }
}

fn runtime_aura(slot: u8, spell_id: i32, caster_guid: ObjectGuid) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0b01,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    }
}

fn hydrate_store(
    base: SpellStore,
    categories: Vec<SpellCategoriesEntry>,
    misc_entries: Vec<SpellMiscEntry>,
    effects: Vec<SpellEffectDb2Entry>,
) -> (Arc<SpellStore>, Arc<SpellMiscStore>) {
    let misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries.clone()));
    let hydrated = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc_entries),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store)
}

fn spawn_dummy(guid: ObjectGuid, hp: u64, max_hp: u64) -> Creature {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
    c.unit_mut().world_mut().object_mut().add_to_world();
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(80);
    c.unit_mut().set_max_health(max_hp);
    c.unit_mut().set_health(hp);
    c.set_ai_identity_runtime(2001, 14, 0, 0);
    c
}

fn creature_hp(manager: &Arc<Mutex<MapManager>>, guid: ObjectGuid) -> u64 {
    manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .unit()
        .data()
        .health
}

#[tokio::test]
async fn live_melee_and_ranged_spells_and_dots_use_melee_damage_bonus_taken_like_cpp() {
    const SPELL_SHRED: u32 = 5_221;
    const SPELL_RANGED_SHOT: u32 = 136_002;
    const SPELL_BLEED_DOT: u32 = 136_003;
    const AURA_FLAT_14: u32 = 136_010;
    const AURA_MELEE_FLAT_125: u32 = 136_011;
    const AURA_RANGED_FLAT_113: u32 = 136_012;
    const AURA_PCT_87: u32 = 136_013;
    const AURA_MELEE_PCT_126: u32 = 136_014;
    const AURA_RANGED_PCT_114: u32 = 136_015;
    const AURA_BLEED_255: u32 = 136_016;
    const AURA_DOT_295: u32 = 136_017;
    const AURA_CHEAT_DEATH: u32 = 45_182;

    let specs: &[(u32, u32, i32, i32, i32, i32)] = &[
        (SPELL_SHRED, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 100, 0, 0),
        (SPELL_RANGED_SHOT, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 100, 0, 0),
        (
            SPELL_BLEED_DOT,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_PERIODIC_DAMAGE,
            100,
            0,
            1_000,
        ),
        (
            AURA_FLAT_14,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_DAMAGE_TAKEN,
            20,
            0x01,
            0,
        ),
        (
            AURA_MELEE_FLAT_125,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN,
            30,
            0,
            0,
        ),
        (
            AURA_RANGED_FLAT_113,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN,
            40,
            0,
            0,
        ),
        (
            AURA_PCT_87,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
            -20,
            0x01,
            0,
        ),
        (
            AURA_MELEE_PCT_126,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT,
            25,
            0,
            0,
        ),
        (
            AURA_RANGED_PCT_114,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT,
            50,
            0,
            0,
        ),
        (
            AURA_BLEED_255,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT,
            30,
            15,
            0,
        ),
        (
            AURA_DOT_295,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN,
            20,
            0x01,
            0,
        ),
        (
            AURA_CHEAT_DEATH,
            SPELL_EFFECT_APPLY_AURA,
            SPELL_AURA_DUMMY,
            -50,
            0,
            0,
        ),
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|&(id, ..)| (id, 0)),
    );
    let mut effects = Vec::with_capacity(specs.len());
    for (idx, &(id, eff, aura, bp, misc1, period)) in specs.iter().enumerate() {
        base.insert(
            id as i32,
            spell_info(id as i32, eff, aura, bp, misc1, period as f32),
        );
        effects.push(db2_eff(
            (idx + 1) as u32,
            id,
            eff,
            aura,
            bp,
            [misc1, 0],
            period,
        ));
    }

    let categories = vec![
        category_entry(1, SPELL_SHRED, SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP),
        category_entry(2, SPELL_RANGED_SHOT, SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP),
        category_entry(3, SPELL_BLEED_DOT, SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP),
    ];
    // Mark SPELL_SHRED with SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS to confirm
    // C++ `MeleeDamageBonusTaken` still applies 87/126/255/45182 (unlike SpellDamageBonusTaken).
    let mut shred_attrs = [0i32; 15];
    shred_attrs[4] = SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS as i32;
    let misc_entries = vec![
        SpellMiscEntry {
            id: 1,
            spell_id: SPELL_SHRED,
            attributes: shred_attrs,
            school_mask: 0x01,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 2,
            spell_id: SPELL_RANGED_SHOT,
            school_mask: 0x01,
            ..Default::default()
        },
        SpellMiscEntry {
            id: 3,
            spell_id: SPELL_BLEED_DOT,
            school_mask: 0x01,
            ..Default::default()
        },
    ];

    let (spell_store, spell_misc_store) = hydrate_store(base, categories, misc_entries, effects);
    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_SHRED as i32,
            modal_next_spell: 0,
            spell_class_set: 7, // SPELLFAMILY_DRUID
            spell_class_mask: [0x0000_8000, 0, 0, 0],
        },
    ]));

    let (_in_tx, packet_rx) = flume::bounded(8);
    let (send_tx, _send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        136,
        "MeleeTakenTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx,
        build_dispatch_table(),
    );

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_guid = ObjectGuid::create_player(1, 136_100);
    let creature_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 1);

    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(0, 0);
        let mut c = spawn_dummy(creature_guid, 10_000, 10_000);
        let auras = &mut c.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(runtime_aura(
            0,
            AURA_FLAT_14 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            1,
            AURA_MELEE_FLAT_125 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            2,
            AURA_RANGED_FLAT_113 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            3,
            AURA_PCT_87 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            4,
            AURA_MELEE_PCT_126 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            5,
            AURA_RANGED_PCT_114 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            6,
            AURA_BLEED_255 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            7,
            AURA_DOT_295 as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            8,
            AURA_CHEAT_DEATH as i32,
            creature_guid,
        ));
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();

        let mut p = Player::new(Some(1), false);
        p.unit_mut().world_mut().object_mut().create(player_guid);
        p.unit_mut().world_mut().set_map(0, 0).unwrap();
        p.unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
        p.unit_mut().world_mut().object_mut().add_to_world();
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(10_000);
        p.unit_mut().set_health(10_000);
        p.unit_mut().set_death_state(DeathState::Alive);
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
    }
    session.set_state(SessionState::LoggedIn);
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_spell_store(Arc::clone(&spell_store));
    session.set_spell_misc_store(Arc::clone(&spell_misc_store));
    session.set_spell_class_options_store(Arc::clone(&class_options));
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    // Confirm SpellDamageBonusDone matches C++ `Unit.cpp:6625, 6669`:
    // physical melee spells (`BonusCoefficient == 0.0`) do not double-count victim `14`,
    // whereas SP-scaling spells (`BonusCoefficient > 0.0`) scale victim `14` by `BonusCoefficient`.
    assert_eq!(
        represented_spell_damage_bonus_done_like_cpp(
            &session,
            SPELL_SHRED as i32,
            0,
            player_guid,
            creature_guid,
            0.0,
            0.0,
            100,
        ),
        100,
        "physical melee spell (BonusCoefficient=0.0) must not add victim 14 in SpellDamageBonusDone"
    );
    assert_eq!(
        represented_spell_damage_bonus_done_like_cpp(
            &session,
            SPELL_SHRED as i32,
            0,
            player_guid,
            creature_guid,
            0.5,
            0.0,
            100,
        ),
        110,
        "hybrid spell (BonusCoefficient=0.5) scales victim 14 (+20 * 0.5 = +10) per Unit.cpp:6625"
    );

    // 1. Live Druid Shred (MELEE + ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS):
    // flat = 20 (14) + 30 (125) = +50 -> 150
    // pct  = 0.8 (87) * 1.25 (126) * 1.3 (255 bleed via Shred mask) * 0.5 (Cheat Death 45182) = 0.65
    // final = trunc(150 * 0.65) = 97
    let hp_before = creature_hp(&manager, creature_guid);
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_SHRED as i32),
            player_guid,
            creature_guid,
            100,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    let hp_after_shred = creature_hp(&manager, creature_guid);
    assert_eq!(
        hp_before - hp_after_shred,
        97,
        "Shred melee spell should apply 14+125 flat, 87*126*255(bleed)*45182 pct = 97"
    );

    // 2. Live Ranged Shot (RANGED):
    // flat = 20 (14) + 40 (113) = +60 -> 160
    // pct  = 0.8 (87) * 1.5 (114) * 0.5 (Cheat Death 45182) = 0.6
    // final = trunc(160 * 0.6) = 96
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_RANGED_SHOT as i32),
            player_guid,
            creature_guid,
            100,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    let hp_after_ranged = creature_hp(&manager, creature_guid);
    assert_eq!(
        hp_after_shred - hp_after_ranged,
        96,
        "Ranged spell should apply 14+113 flat, 87*114*45182 pct = 96"
    );

    // 3. Live Periodic Melee Bleed DoT (SPELL_DAMAGE_CLASS_MELEE + is_dot = true):
    // flat = 20 (14) + 30 (125) = +50 -> 150
    // pct  = 0.8 (87) * 1.25 (126) * 1.2 (295 periodic) * 0.5 (Cheat Death 45182) = 0.6
    // final = trunc(150 * 0.6) = 90
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &guid_gen,
        &spawns,
        SPELL_BLEED_DOT as i32,
        creature_guid,
        SpellCastMetadata {
            cast_flags: 1,
            trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &guid_gen, &spawns).await;
    let hp_after_dot = creature_hp(&manager, creature_guid);
    assert_eq!(
        hp_after_ranged - hp_after_dot,
        90,
        "Melee periodic DoT should route via MeleeDamageBonusTaken with 295 = 90"
    );
}

#[test]
fn live_max_health_and_max_power_auras_apply_instant_vital_shifts_like_cpp() {
    const SPELL_FLAT_HP: u32 = 136_101; // 34: +500 flat HP
    const SPELL_PCT_HP: u32 = 136_102; // 133: +50% max HP (preserve HP%)
    const SPELL_PCT_MANA: u32 = 136_103; // 132: +50% max Mana (shift current mana by delta)
    const SPELL_FLAT_MANA: u32 = 136_104; // 35: +200 flat Mana (max only)
    const SPELL_BASE_HP_PCT: u32 = 136_105; // 282: +20% base HP (max only)

    let specs: &[(u32, i32, i32, i32)] = &[
        (SPELL_FLAT_HP, SPELL_AURA_MOD_INCREASE_HEALTH, 500, 0),
        (SPELL_PCT_HP, SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT, 50, 0),
        (
            SPELL_PCT_MANA,
            SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT,
            50,
            PowerType::Mana as i32,
        ),
        (
            SPELL_FLAT_MANA,
            SPELL_AURA_MOD_INCREASE_ENERGY,
            200,
            PowerType::Mana as i32,
        ),
        (SPELL_BASE_HP_PCT, SPELL_AURA_MOD_BASE_HEALTH_PCT, 20, 0),
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|&(id, ..)| (id, 0)),
    );
    let mut effects = Vec::with_capacity(specs.len());
    for (idx, &(id, aura, bp, misc1)) in specs.iter().enumerate() {
        base.insert(
            id as i32,
            spell_info(id as i32, SPELL_EFFECT_APPLY_AURA, aura, bp, misc1, 0.0),
        );
        effects.push(db2_eff(
            (idx + 1) as u32,
            id,
            SPELL_EFFECT_APPLY_AURA,
            aura,
            bp,
            [misc1, 0],
            0,
        ));
    }
    let (spell_store, _) = hydrate_store(base, vec![], vec![], effects);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guid = ObjectGuid::create_player(1, 136_201);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_race(1); // Human
        player.unit_mut().set_class(8); // Mage (Mana primary)
        player.unit_mut().set_level(10);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(500);
        player.unit_mut().set_max_power(PowerType::Mana, 1_000);
        player.unit_mut().set_power(PowerType::Mana, 400);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(1.0, 2.0, 3.0, 0.0))
            .unwrap();
        h
    };

    let (_input, packet_rx) = flume::bounded(8);
    let (send_tx, _send_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::bounded(8);
    let mut core = SessionCore::new_for_world_session_like_cpp(
        1,
        "VitalShiftTester".into(),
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
    core.player_guid = Some(guid);
    core.player_handle_like_cpp = Some(handle);
    core.current_map_id = 0;
    core.state = SessionState::LoggedIn;
    core.canonical_map_manager = Some(Arc::clone(&manager));

    let mut catalogs = SessionCatalogs::default();
    catalogs.spell_catalogs.spell_store = Some(spell_store);
    catalogs.difficulty_store = Some(Arc::new(DifficultyStore::from_ids([])));
    catalogs.player_stats = Some(Arc::new(PlayerStatsStore::from_entries([(
        (1, 8, 10),
        PlayerLevelStats {
            strength: 10,
            agility: 10,
            stamina: 100,
            intellect: 100,
            spirit: 20,
            base_mana: 600,
        },
    )])));
    catalogs.chr.classes_store = Some(Arc::new(ChrClassesStore::from_entries([ChrClassesEntry {
        id: 8,
        attack_power_per_strength: 1,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        ..Default::default()
    }])));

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

    let read_vitals = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                (
                    p.unit().data().health as u32,
                    p.unit().data().max_health as u32,
                    p.unit().get_power(PowerType::Mana),
                    p.unit().get_max_power(PowerType::Mana),
                )
            })
            .unwrap()
    };
    let find_slot = |mgr: &Arc<Mutex<MapManager>>, spell_id: u32| {
        mgr.lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                p.unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .find(|a| a.spell_id == spell_id as i32)
                    .map(|a| a.slot)
            })
            .flatten()
            .unwrap()
    };

    // Establish baseline max_health & max_mana via a quick apply/remove of max-only aura 282.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_BASE_HP_PCT as i32, guid, 30_000, 1, 1).unwrap());
    let slot_282 = find_slot(&manager, SPELL_BASE_HP_PCT);
    with_cx!(cx => cx.remove_aura_like_cpp(slot_282).unwrap());
    let (_, base_max_hp, _, base_max_mana) = read_vitals(&manager);
    assert!(
        base_max_hp >= 500 && base_max_mana >= 500,
        "expected baseline vitals >= 500, got base_max_hp={base_max_hp}, base_max_mana={base_max_mana}"
    );

    // 1. Flat HP aura (34, +500): adds +500 current HP on apply, does NOT re-heal on refresh,
    // and clamps to >= 1 HP on removal when player dropped below 500 HP.
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().set_health(300);
        });
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_FLAT_HP as i32, guid, 30_000, 1, 1).unwrap());
    let (hp, max_hp, _, _) = read_vitals(&manager);
    assert_eq!(max_hp, base_max_hp + 500);
    assert_eq!(hp, 800, "apply 34 (+500) must add +500 current HP");

    // Same-stack refresh must NOT re-heal!
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_FLAT_HP as i32, guid, 30_000, 1, 1).unwrap());
    let (hp_refresh, max_hp_refresh, _, _) = read_vitals(&manager);
    assert_eq!(max_hp_refresh, base_max_hp + 500);
    assert_eq!(hp_refresh, 800, "refresh of 34 must not re-add flat HP");

    // Drop HP to 200 (< 500), then remove 34 -> alive player must clamp to 1 HP, never die!
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().set_health(200);
        });
    let slot_34 = find_slot(&manager, SPELL_FLAT_HP);
    with_cx!(cx => cx.remove_aura_like_cpp(slot_34).unwrap());
    let (hp_rem, max_hp_rem, _, _) = read_vitals(&manager);
    assert_eq!(max_hp_rem, base_max_hp);
    assert_eq!(
        hp_rem, 1,
        "removing 34 on alive player must clamp at >= 1 HP"
    );

    // 2. Percent HP aura (133, +50%): preserves current HP%.
    let half_hp = base_max_hp / 2;
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().set_health(u64::from(half_hp));
        });
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_PCT_HP as i32, guid, 30_000, 1, 1).unwrap());
    let (hp_pct_on, max_hp_pct_on, _, _) = read_vitals(&manager);
    let expected_max_on = (base_max_hp as f32 * 1.5) as u32;
    assert_eq!(max_hp_pct_on, expected_max_on);
    let expected_hp_on =
        (max_hp_pct_on as f32 * (half_hp as f32 * 100.0 / base_max_hp as f32) / 100.0) as u32;
    assert_eq!(hp_pct_on, expected_hp_on, "133 must preserve HP% on apply");
    let slot_133 = find_slot(&manager, SPELL_PCT_HP);
    with_cx!(cx => cx.remove_aura_like_cpp(slot_133).unwrap());
    let (hp_pct_off, max_hp_pct_off, _, _) = read_vitals(&manager);
    assert_eq!(max_hp_pct_off, base_max_hp);
    assert!(
        hp_pct_off.abs_diff(half_hp) <= 1,
        "133 must preserve HP% on remove (got {hp_pct_off}, expected ~{half_hp})"
    );

    // 3. Percent Mana aura (132, +50%): shifts current mana by (new_max_mana - old_max_mana).
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().set_power(PowerType::Mana, 300);
        });
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_PCT_MANA as i32, guid, 30_000, 1, 1).unwrap());
    let (_, _, mana_on, max_mana_on) = read_vitals(&manager);
    let mana_delta = max_mana_on - base_max_mana;
    assert!(mana_delta > 0);
    assert_eq!(
        mana_on,
        300 + mana_delta,
        "132 must shift current mana by max_mana delta on apply"
    );
    let slot_132 = find_slot(&manager, SPELL_PCT_MANA);
    with_cx!(cx => cx.remove_aura_like_cpp(slot_132).unwrap());
    let (_, _, mana_off, max_mana_off) = read_vitals(&manager);
    assert_eq!(max_mana_off, base_max_mana);
    assert_eq!(
        mana_off, 300,
        "132 must shift current mana back by negative max_mana delta on remove"
    );

    // 4. Flat Mana aura (35, +200): raises max mana only, without boosting current mana.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(SPELL_FLAT_MANA as i32, guid, 30_000, 1, 1).unwrap());
    let (_, _, mana_flat, max_mana_flat) = read_vitals(&manager);
    assert_eq!(max_mana_flat, base_max_mana + 200);
    assert_eq!(
        mana_flat, 300,
        "35 must update max mana without boosting current mana"
    );
}
