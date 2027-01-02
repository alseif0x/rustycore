// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.133 integration tests:
//! 1. Live `Unit::SpellDamageBonusTaken` (`Unit.cpp:6775-6858`) in `creature_damage.rs` &
//!    `periodic_tick_and_dispel.rs`: mechanic `255` (even under `ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS`),
//!    periodic `295`, `87`, and Sanctified Wrath `123` bypass on DoT ticks (creature & player).
//! 2. Live `Unit::SpellDamageBonusDone` (`Unit.cpp:6625, 6643-6655`) & `SpellHealingBonusDone`
//!    (`Unit.cpp:7124, 7132-7139, 7155-7169`): victim `14`, `165`, ranged `127`, creature `115`,
//!    and health-leech / periodic-leech `DoneTotal = 0`.
//! 3. Live `WorldObject::SpellHitResult` -> `Unit::MeleeSpellHitResult` (`Unit.cpp:2500-2557`):
//!    `SPELL_DAMAGE_CLASS_{MELEE,RANGED,NONE}`, `54`/`184`/`185`, `117` (`SPELL_MISS_RESIST`),
//!    ranged `287` (`SPELL_MISS_DEFLECT`), `SPELL_ATTR0_NO_ACTIVE_DEFENSE`, and `CONTROLLED`.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, ServerOpcodes, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::attributes::{
    SPELL_ATTR0_NO_ACTIVE_DEFENSE, SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS,
};
use wow_data::spell::aura_types::{
    SPELL_AURA_DEFLECT_SPELLS, SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS,
    SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE, SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE,
    SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, SPELL_AURA_MOD_DAMAGE_TAKEN, SPELL_AURA_MOD_HEALING,
    SPELL_AURA_MOD_HIT_CHANCE, SPELL_AURA_MOD_IGNORE_TARGET_RESIST,
    SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT, SPELL_AURA_MOD_MECHANIC_RESISTANCE,
    SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN, SPELL_AURA_PERIODIC_DAMAGE, SPELL_AURA_PERIODIC_LEECH,
    SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS,
};
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_HEALTH_LEECH, SPELL_EFFECT_SCHOOL_DAMAGE};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellClassOptionsStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, PlayerEffectiveCombatStatsLikeCpp,
    SpellCastMetadata,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::spell_crit_and_resist::{
    SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP, SPELL_DAMAGE_CLASS_NONE_LIKE_CPP,
    SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP, SPELL_MISS_DEFLECT_LIKE_CPP, SPELL_MISS_MISS_LIKE_CPP,
    SPELL_MISS_RESIST_LIKE_CPP,
};
use wow_world_spell::{
    SpellEffectHostLikeCpp, execute_server_triggered_spell_like_cpp,
    represented_spell_damage_bonus_done_like_cpp, represented_spell_healing_bonus_done_like_cpp,
    tick_periodic_auras_like_cpp,
};

fn db2_eff(
    id: u32,
    spell_id: u32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    misc_value: [i32; 2],
    mechanic: i32,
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
        effect_mechanic: mechanic,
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

fn category_entry(id: u32, spell_id: u32, defense_type: i8, mechanic: i8) -> SpellCategoriesEntry {
    SpellCategoriesEntry {
        id,
        spell_id,
        difficulty_id: 0,
        category: 0,
        defense_type,
        dispel_type: 0,
        mechanic,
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
    base: wow_data::SpellStore,
    categories: Vec<SpellCategoriesEntry>,
    misc_entries: Vec<SpellMiscEntry>,
    effects: Vec<SpellEffectDb2Entry>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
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

fn make_session(name: &str) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_in_tx, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let session = WorldSession::new(
        133,
        name.into(),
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
    (session, send_rx)
}

fn spawn_dummy(guid: ObjectGuid, hp: u64, max_hp: u64) -> Creature {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 10.0, 0.0, std::f32::consts::PI));
    c.unit_mut().world_mut().object_mut().add_to_world();
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(80);
    c.unit_mut().set_max_health(max_hp);
    c.unit_mut().set_health(hp);
    c.set_ai_identity_runtime(2001, 14, 0, 0);
    c
}

fn collect_spell_miss_codes(rx: &flume::Receiver<Vec<u8>>, expected_spell: i32) -> Vec<u8> {
    let mut codes = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() < 2 {
            continue;
        }
        let opcode = u16::from_le_bytes([bytes[0], bytes[1]]);
        if opcode != ServerOpcodes::SpellMissLog as u16 {
            continue;
        }
        let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
        let spell_id = pkt.read_int32().unwrap();
        let _caster = pkt.read_packed_guid().unwrap();
        let count = pkt.read_uint32().unwrap();
        for _ in 0..count {
            let _victim = pkt.read_packed_guid().unwrap();
            let reason = pkt.read_uint8().unwrap();
            let _has_debug = pkt.read_bit().unwrap();
            if spell_id == expected_spell {
                codes.push(reason);
            }
        }
    }
    codes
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
        .current_hp()
        .into()
}

#[tokio::test]
async fn direct_and_periodic_spell_damage_taken_honors_mechanic_255_periodic_295_attr4_and_bypass_123()
 {
    const MECH_BLEED: i32 = 15;
    const SPELL_BLEED_DIRECT: u32 = 133_001;
    const SPELL_BLEED_DIRECT_IGNORE: u32 = 133_002;
    const SPELL_DOT_NORMAL: u32 = 133_003;
    const SPELL_DOT_IGNORE: u32 = 133_004;
    const AURA_255_BLEED: u32 = 133_010;
    const AURA_295_PERIODIC: u32 = 133_011;
    const AURA_87_REDUCE: u32 = 133_012;
    const AURA_123_BYPASS: u32 = 133_013;

    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_BLEED_DIRECT, 0),
        (SPELL_BLEED_DIRECT_IGNORE, 0),
        (SPELL_DOT_NORMAL, 0),
        (SPELL_DOT_IGNORE, 0),
        (AURA_255_BLEED, 0),
        (AURA_295_PERIODIC, 0),
        (AURA_87_REDUCE, 0),
        (AURA_123_BYPASS, 0),
    ]);
    for &(id, aura, bp, misc, amp) in &[
        (SPELL_DOT_NORMAL, SPELL_AURA_PERIODIC_DAMAGE, 100, 0, 1000.0),
        (SPELL_DOT_IGNORE, SPELL_AURA_PERIODIC_DAMAGE, 100, 0, 1000.0),
        (
            AURA_255_BLEED,
            SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT,
            30,
            MECH_BLEED,
            0.0,
        ),
        (
            AURA_295_PERIODIC,
            SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN,
            50,
            0x20,
            0.0,
        ),
        (
            AURA_87_REDUCE,
            SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
            -50,
            0x20,
            0.0,
        ),
        (
            AURA_123_BYPASS,
            SPELL_AURA_MOD_IGNORE_TARGET_RESIST,
            50,
            0x20,
            0.0,
        ),
    ] {
        store.insert(id as i32, spell_info(id as i32, 6, aura, bp, misc, amp));
    }

    let attr4_ignore = [
        0,
        0,
        0,
        0,
        SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS as i32,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let (spell_store, misc_store) = hydrate_store(
        store,
        vec![
            category_entry(
                1,
                SPELL_BLEED_DIRECT,
                SPELL_DAMAGE_CLASS_NONE_LIKE_CPP,
                MECH_BLEED as i8,
            ),
            category_entry(
                2,
                SPELL_BLEED_DIRECT_IGNORE,
                SPELL_DAMAGE_CLASS_NONE_LIKE_CPP,
                MECH_BLEED as i8,
            ),
            category_entry(
                3,
                SPELL_DOT_NORMAL,
                SPELL_DAMAGE_CLASS_NONE_LIKE_CPP,
                MECH_BLEED as i8,
            ),
            category_entry(
                4,
                SPELL_DOT_IGNORE,
                SPELL_DAMAGE_CLASS_NONE_LIKE_CPP,
                MECH_BLEED as i8,
            ),
        ],
        vec![
            SpellMiscEntry {
                id: 1,
                spell_id: SPELL_BLEED_DIRECT,
                school_mask: 0x20,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 2,
                spell_id: SPELL_BLEED_DIRECT_IGNORE,
                school_mask: 0x20,
                attributes: attr4_ignore,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 3,
                spell_id: SPELL_DOT_NORMAL,
                school_mask: 0x20,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 4,
                spell_id: SPELL_DOT_IGNORE,
                school_mask: 0x20,
                attributes: attr4_ignore,
                ..Default::default()
            },
        ],
        vec![
            db2_eff(
                1,
                SPELL_DOT_NORMAL,
                6,
                SPELL_AURA_PERIODIC_DAMAGE,
                100,
                [0, 0],
                0,
                1_000,
            ),
            db2_eff(
                2,
                SPELL_DOT_IGNORE,
                6,
                SPELL_AURA_PERIODIC_DAMAGE,
                100,
                [0, 0],
                0,
                1_000,
            ),
            db2_eff(
                3,
                AURA_255_BLEED,
                6,
                SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT,
                30,
                [MECH_BLEED, 0],
                0,
                0,
            ),
            db2_eff(
                4,
                AURA_295_PERIODIC,
                6,
                SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN,
                50,
                [0x20, 0],
                0,
                0,
            ),
            db2_eff(
                5,
                AURA_87_REDUCE,
                6,
                SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
                -50,
                [0x20, 0],
                0,
                0,
            ),
            db2_eff(
                6,
                AURA_123_BYPASS,
                6,
                SPELL_AURA_MOD_IGNORE_TARGET_RESIST,
                50,
                [0x20, 0],
                0,
                0,
            ),
        ],
    );

    let (mut session, _rx) = make_session("DamageTakenTester");
    let player_guid = ObjectGuid::create_player(1, 133_101);
    let creature_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 133_102);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_level(80);
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let mut c = spawn_dummy(creature_guid, 10_000, 10_000);
        let auras = &mut c.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(runtime_aura(
            0,
            AURA_255_BLEED as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            1,
            AURA_87_REDUCE as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            2,
            AURA_295_PERIODIC as i32,
            creature_guid,
        ));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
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
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(misc_store);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    // 1. Direct Bleed spell: `255` (1.3) * `87` (0.5) = 0.65 -> 65 (`295` NOT applied).
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_BLEED_DIRECT as i32),
            player_guid,
            creature_guid,
            100,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    let hp1 = creature_hp(&manager, creature_guid);
    assert_eq!(hp1, 10_000 - 65);

    // 2. `SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS` ignores `87` (-50%) but STILL applies `255` (+30%) -> 130.
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_BLEED_DIRECT_IGNORE as i32),
            player_guid,
            creature_guid,
            100,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    let hp2 = creature_hp(&manager, creature_guid);
    assert_eq!(hp2, hp1 - 130);

    // 3. Live cast + periodic DoT tick on creature applies `255` (1.3) * `87` (0.5) * `295` (1.5) = 0.975 -> 97.
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &guid_gen,
        &spawns,
        SPELL_DOT_NORMAL as i32,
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
    let hp3 = creature_hp(&manager, creature_guid);
    assert_eq!(hp3, hp2 - 97);

    // 4. Caster Sanctified Wrath `123` (50% bypass) with only `87` (-50%) on creature -> 0.75x -> 75 damage.
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let p = map.get_typed_player_mut(player_guid).unwrap();
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                0,
                AURA_123_BYPASS as i32,
                player_guid,
            ));
        let c = map.get_typed_creature_mut(creature_guid).unwrap();
        c.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(0);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(2);
    }
    tick_periodic_auras_like_cpp(&mut session, 1_000, &guid_gen, &spawns).await;
    let hp4 = creature_hp(&manager, creature_guid);
    assert_eq!(hp4, hp3 - 75);

    // 5. Player-victim DoT with `SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS` ignores `87` & `295`
    //    while keeping `255` (+30%) -> `100 * 1.3 = 130`.
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let pa = &mut p.unit_mut().subsystems_mut().auras;
        pa.insert_runtime_application_like_cpp(runtime_aura(
            1,
            AURA_255_BLEED as i32,
            creature_guid,
        ));
        pa.insert_runtime_application_like_cpp(runtime_aura(
            2,
            AURA_87_REDUCE as i32,
            creature_guid,
        ));
        pa.insert_runtime_application_like_cpp(runtime_aura(
            3,
            AURA_295_PERIODIC as i32,
            creature_guid,
        ));
        pa.insert_runtime_application_like_cpp(runtime_aura(
            4,
            SPELL_DOT_IGNORE as i32,
            creature_guid,
        ));
    }
    tick_periodic_auras_like_cpp(&mut session, 1_000, &guid_gen, &spawns).await;
    let player_hp = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(player_hp, 5_000 - 130);
}

#[tokio::test]
async fn spell_damage_and_healing_bonus_done_honor_victim_14_115_165_127_and_leech_suppression() {
    const SPELL_FIRE_DMG: u32 = 133_101;
    const SPELL_RANGED_SHOT: u32 = 133_102;
    const SPELL_HEAL_NORMAL: u32 = 133_103;
    const SPELL_HEALTH_LEECH: u32 = 133_104;
    const SPELL_PERIODIC_LEECH: u32 = 133_105;
    const AURA_14_DMG_TAKEN: u32 = 133_110;
    const AURA_165_MELEE_AP: u32 = 133_111;
    const AURA_127_RANGED_AP: u32 = 133_112;
    const AURA_115_MOD_HEAL: u32 = 133_113;

    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_FIRE_DMG, 0),
        (SPELL_RANGED_SHOT, 0),
        (SPELL_HEAL_NORMAL, 0),
        (SPELL_HEALTH_LEECH, 0),
        (SPELL_PERIODIC_LEECH, 0),
        (AURA_14_DMG_TAKEN, 0),
        (AURA_165_MELEE_AP, 0),
        (AURA_127_RANGED_AP, 0),
        (AURA_115_MOD_HEAL, 0),
    ]);
    store.insert(
        SPELL_HEALTH_LEECH as i32,
        spell_info(
            SPELL_HEALTH_LEECH as i32,
            SPELL_EFFECT_HEALTH_LEECH,
            0,
            50,
            0,
            0.0,
        ),
    );
    store.insert(
        SPELL_PERIODIC_LEECH as i32,
        spell_info(
            SPELL_PERIODIC_LEECH as i32,
            6,
            SPELL_AURA_PERIODIC_LEECH,
            50,
            0,
            1000.0,
        ),
    );
    for &(id, aura, bp, misc) in &[
        (AURA_14_DMG_TAKEN, SPELL_AURA_MOD_DAMAGE_TAKEN, 200, 0x04),
        (
            AURA_165_MELEE_AP,
            SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS,
            400,
            0,
        ),
        (
            AURA_127_RANGED_AP,
            SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS,
            600,
            0,
        ),
        (AURA_115_MOD_HEAL, SPELL_AURA_MOD_HEALING, 120, 0x02),
    ] {
        store.insert(id as i32, spell_info(id as i32, 6, aura, bp, misc, 0.0));
    }

    let (spell_store, misc_store) = hydrate_store(
        store,
        vec![
            category_entry(1, SPELL_FIRE_DMG, SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP, 0),
            category_entry(2, SPELL_RANGED_SHOT, SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP, 0),
        ],
        vec![
            SpellMiscEntry {
                id: 1,
                spell_id: SPELL_FIRE_DMG,
                school_mask: 0x04,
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
                spell_id: SPELL_HEAL_NORMAL,
                school_mask: 0x02,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 4,
                spell_id: SPELL_HEALTH_LEECH,
                school_mask: 0x20,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 5,
                spell_id: SPELL_PERIODIC_LEECH,
                school_mask: 0x20,
                ..Default::default()
            },
        ],
        vec![
            db2_eff(
                1,
                SPELL_HEALTH_LEECH,
                SPELL_EFFECT_HEALTH_LEECH,
                0,
                50,
                [0, 0],
                0,
                0,
            ),
            db2_eff(
                2,
                SPELL_PERIODIC_LEECH,
                6,
                SPELL_AURA_PERIODIC_LEECH,
                50,
                [0, 0],
                0,
                1000,
            ),
            db2_eff(
                3,
                AURA_14_DMG_TAKEN,
                6,
                SPELL_AURA_MOD_DAMAGE_TAKEN,
                200,
                [0x04, 0],
                0,
                0,
            ),
            db2_eff(
                4,
                AURA_165_MELEE_AP,
                6,
                SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS,
                400,
                [0, 0],
                0,
                0,
            ),
            db2_eff(
                5,
                AURA_127_RANGED_AP,
                6,
                SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS,
                600,
                [0, 0],
                0,
                0,
            ),
            db2_eff(
                6,
                AURA_115_MOD_HEAL,
                6,
                SPELL_AURA_MOD_HEALING,
                120,
                [0x02, 0],
                0,
                0,
            ),
        ],
    );

    let (mut session, _rx) = make_session("BonusDoneTester");
    let player_guid = ObjectGuid::create_player(1, 133_201);
    let creature_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 133_202);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_level(80);
        let mut stats = PlayerEffectiveCombatStatsLikeCpp::default();
        stats.spell_power = 100;
        stats.attack_power = 200;
        stats.ranged_attack_power = 300;
        stats.mod_damage_done_percent = [1.0; 7];
        stats.mod_healing_done_percent = 1.0;
        player.replace_effective_combat_stats_like_cpp(stats);
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let mut c = spawn_dummy(creature_guid, 10_000, 10_000);
        let auras = &mut c.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(runtime_aura(
            0,
            AURA_14_DMG_TAKEN as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            1,
            AURA_165_MELEE_AP as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            2,
            AURA_127_RANGED_AP as i32,
            creature_guid,
        ));
        auras.insert_runtime_application_like_cpp(runtime_aura(
            3,
            AURA_115_MOD_HEAL as i32,
            creature_guid,
        ));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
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
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(misc_store);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));

    // 1. Fire spell: `(100 + 200)*0.5 = 150` SP + `(200 + 400)*0.25 = 150` AP -> `100 + 300 = 400`.
    assert_eq!(
        represented_spell_damage_bonus_done_like_cpp(
            &session,
            SPELL_FIRE_DMG as i32,
            0,
            player_guid,
            creature_guid,
            0.5,
            0.25,
            100
        ),
        400
    );
    // 2. Ranged spell: `(300 + 600)*0.5 = 450` ranged AP -> `100 + 450 = 550`.
    assert_eq!(
        represented_spell_damage_bonus_done_like_cpp(
            &session,
            SPELL_RANGED_SHOT as i32,
            0,
            player_guid,
            creature_guid,
            0.0,
            0.5,
            100
        ),
        550
    );
    // 3. Direct heal on creature target with victim `115` (+120 Holy): `(100 + 120)*0.5 = 110` -> `210`.
    assert_eq!(
        represented_spell_healing_bonus_done_like_cpp(
            &session,
            SPELL_HEAL_NORMAL as i32,
            player_guid,
            creature_guid,
            0.5,
            0.0,
            100
        ),
        210
    );
    // 4. Health-leech (`9`) & periodic-leech (`53`) zero `DoneTotal` (`Unit.cpp:7155-7169`).
    assert_eq!(
        represented_spell_healing_bonus_done_like_cpp(
            &session,
            SPELL_HEALTH_LEECH as i32,
            player_guid,
            creature_guid,
            1.0,
            0.5,
            100
        ),
        100
    );
    assert_eq!(
        represented_spell_healing_bonus_done_like_cpp(
            &session,
            SPELL_PERIODIC_LEECH as i32,
            player_guid,
            creature_guid,
            1.0,
            0.5,
            100
        ),
        100
    );
}

#[tokio::test]
async fn melee_ranged_and_none_dmg_class_spell_hit_result_honor_54_184_185_117_287_and_no_active_defense()
 {
    const MECH_SNARE: i32 = 11;
    const SPELL_MELEE: u32 = 133_201;
    const SPELL_MELEE_SNARE: u32 = 133_202;
    const SPELL_RANGED: u32 = 133_203;
    const SPELL_RANGED_NO_DEFENSE: u32 = 133_204;
    const SPELL_NONE_CLASS: u32 = 133_205;
    const AURA_184_MELEE_HIT: u32 = 133_210;
    const AURA_185_RANGED_HIT: u32 = 133_211;
    const AURA_54_HIT: u32 = 133_212;
    const AURA_117_SNARE_RESIST: u32 = 133_213;
    const AURA_287_DEFLECT: u32 = 133_214;

    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_MELEE, 0),
        (SPELL_MELEE_SNARE, 0),
        (SPELL_RANGED, 0),
        (SPELL_RANGED_NO_DEFENSE, 0),
        (SPELL_NONE_CLASS, 0),
        (AURA_184_MELEE_HIT, 0),
        (AURA_185_RANGED_HIT, 0),
        (AURA_54_HIT, 0),
        (AURA_117_SNARE_RESIST, 0),
        (AURA_287_DEFLECT, 0),
    ]);
    for &(id, aura, bp, misc) in &[
        (
            AURA_184_MELEE_HIT,
            SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE,
            -120,
            0,
        ),
        (
            AURA_185_RANGED_HIT,
            SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE,
            -120,
            0,
        ),
        (AURA_54_HIT, SPELL_AURA_MOD_HIT_CHANCE, 120, 0),
        (
            AURA_117_SNARE_RESIST,
            SPELL_AURA_MOD_MECHANIC_RESISTANCE,
            100,
            MECH_SNARE,
        ),
        (AURA_287_DEFLECT, SPELL_AURA_DEFLECT_SPELLS, 100, 0),
    ] {
        store.insert(id as i32, spell_info(id as i32, 6, aura, bp, misc, 0.0));
    }

    let attr0_no_def = [
        SPELL_ATTR0_NO_ACTIVE_DEFENSE as i32,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let (spell_store, misc_store) = hydrate_store(
        store,
        vec![
            category_entry(1, SPELL_MELEE, SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP, 0),
            category_entry(
                2,
                SPELL_MELEE_SNARE,
                SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP,
                MECH_SNARE as i8,
            ),
            category_entry(3, SPELL_RANGED, SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP, 0),
            category_entry(
                4,
                SPELL_RANGED_NO_DEFENSE,
                SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP,
                0,
            ),
            category_entry(5, SPELL_NONE_CLASS, SPELL_DAMAGE_CLASS_NONE_LIKE_CPP, 0),
        ],
        vec![
            SpellMiscEntry {
                id: 1,
                spell_id: SPELL_MELEE,
                school_mask: 0x01,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 2,
                spell_id: SPELL_MELEE_SNARE,
                school_mask: 0x01,
                attributes: attr0_no_def,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 3,
                spell_id: SPELL_RANGED,
                school_mask: 0x01,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 4,
                spell_id: SPELL_RANGED_NO_DEFENSE,
                school_mask: 0x01,
                attributes: attr0_no_def,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 5,
                spell_id: SPELL_NONE_CLASS,
                school_mask: 0x01,
                ..Default::default()
            },
        ],
        vec![
            db2_eff(
                1,
                SPELL_MELEE,
                SPELL_EFFECT_SCHOOL_DAMAGE,
                0,
                100,
                [0, 0],
                0,
                0,
            ),
            db2_eff(
                2,
                AURA_184_MELEE_HIT,
                6,
                SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE,
                -120,
                [0, 0],
                0,
                0,
            ),
            db2_eff(
                3,
                AURA_185_RANGED_HIT,
                6,
                SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE,
                -120,
                [0, 0],
                0,
                0,
            ),
            db2_eff(
                4,
                AURA_54_HIT,
                6,
                SPELL_AURA_MOD_HIT_CHANCE,
                125,
                [0, 0],
                0,
                0,
            ),
            db2_eff(
                5,
                AURA_117_SNARE_RESIST,
                6,
                SPELL_AURA_MOD_MECHANIC_RESISTANCE,
                100,
                [MECH_SNARE, 0],
                0,
                0,
            ),
            db2_eff(
                6,
                AURA_287_DEFLECT,
                6,
                SPELL_AURA_DEFLECT_SPELLS,
                100,
                [0, 0],
                0,
                0,
            ),
        ],
    );

    let (mut session, send_rx) = make_session("MeleeSpellHitTester");
    let player_guid = ObjectGuid::create_player(1, 133_301);
    let target_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 133_302);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_level(80);
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let mut c = spawn_dummy(target_guid, 10_000, 10_000);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                0,
                AURA_184_MELEE_HIT as i32,
                target_guid,
            ));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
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
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(misc_store);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);

    // 1. Melee spell against victim `184` (-120) misses (`SPELL_MISS_MISS = 1`), HP untouched.
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_MELEE as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(
        collect_spell_miss_codes(&send_rx, SPELL_MELEE as i32),
        vec![SPELL_MISS_MISS_LIKE_CPP]
    );
    assert_eq!(creature_hp(&manager, target_guid), 10_000);

    // 2. `SPELL_DAMAGE_CLASS_NONE` (`0`) always hits even with `184` (-120) active.
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_NONE_CLASS as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(creature_hp(&manager, target_guid), 9_800);

    // 3. Caster `54` (+120) cancels victim `184` (-120) -> melee spell hits (`9_800 -> 9_600`).
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(0, AURA_54_HIT as i32, player_guid));
    }
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_MELEE as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(creature_hp(&manager, target_guid), 9_600);

    // 4. Victim `117` (100% snare resist) forces `SPELL_MISS_RESIST` (`2`) even with `NO_ACTIVE_DEFENSE`.
    {
        let mut mgr = manager.lock().unwrap();
        let c = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(target_guid)
            .unwrap();
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                1,
                AURA_117_SNARE_RESIST as i32,
                target_guid,
            ));
    }
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_MELEE_SNARE as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(
        collect_spell_miss_codes(&send_rx, SPELL_MELEE_SNARE as i32),
        vec![SPELL_MISS_RESIST_LIKE_CPP]
    );

    // 5. Victim `287` deflects `SPELL_RANGED`, NOT `SPELL_MELEE`, NOT `NO_ACTIVE_DEFENSE`
    //    (keeping caster `54` active for deterministic 0% base miss), and removing `54` +
    //    applying `185` (-120) causes `SPELL_RANGED` to miss even when `CONTROLLED`.
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let c = map.get_typed_creature_mut(target_guid).unwrap();
        let auras = &mut c.unit_mut().subsystems_mut().auras;
        auras.remove_runtime_application_like_cpp(0);
        auras.remove_runtime_application_like_cpp(1);
        auras.insert_runtime_application_like_cpp(runtime_aura(
            2,
            AURA_287_DEFLECT as i32,
            target_guid,
        ));
    }
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_RANGED as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(
        collect_spell_miss_codes(&send_rx, SPELL_RANGED as i32),
        vec![SPELL_MISS_DEFLECT_LIKE_CPP]
    );

    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_MELEE as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(creature_hp(&manager, target_guid), 9_400);

    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_RANGED_NO_DEFENSE as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(creature_hp(&manager, target_guid), 9_200);

    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        map.get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .remove_runtime_application_like_cpp(0);
        let c = map.get_typed_creature_mut(target_guid).unwrap();
        c.unit_mut().add_unit_state(UnitState::CONTROLLED.bits());
        c.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                3,
                AURA_185_RANGED_HIT as i32,
                target_guid,
            ));
    }
    session
        .apply_damage_from_caster_like_cpp(
            &guid_gen,
            Some(SPELL_RANGED as i32),
            player_guid,
            target_guid,
            200,
            ObjectGuid::EMPTY,
            0,
        )
        .await
        .unwrap();
    assert_eq!(
        collect_spell_miss_codes(&send_rx, SPELL_RANGED as i32),
        vec![SPELL_MISS_MISS_LIKE_CPP]
    );
}
