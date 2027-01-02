// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.130 integration tests:
//! 1. Live `handle_fall_like_cpp` (`Player.cpp:25945`) resolving DB2 runtime
//!    `SPELL_AURA_MODIFY_FALL_DAMAGE_PCT` (`374`) alongside `436` environmental damage taken.
//! 2. Live `WorldObject::MagicSpellHitResult` (`Object.cpp:2533-2667`) in `creature_damage.rs`:
//!    victim `186` (`SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE`), caster `55`
//!    (`SPELL_AURA_MOD_SPELL_HIT_CHANCE`), `SPELL_ATTR3_ALWAYS_HIT`, victim `287`
//!    (`SPELL_AURA_DEFLECT_SPELLS`), `UnitState::CONTROLLED`, and `SMSG_SPELL_MISS_LOG`.
//! 3. Live `Unit::SpellDamageBonusTaken` (`Unit.cpp:6798-6855`) in `creature_damage.rs`:
//!    caster-filtered `270` (`SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER`) and `271`
//!    (`SPELL_AURA_MOD_SPELL_DAMAGE_FROM_CASTER`), `SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS`,
//!    and Sanctified Wrath `SPELL_AURA_MOD_IGNORE_TARGET_RESIST` (`123`) damage-reduction bypass.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, ServerOpcodes, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::attributes::{
    SPELL_ATTR3_ALWAYS_HIT, SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS,
};
use wow_data::spell::aura_types::{
    SPELL_AURA_DEFLECT_SPELLS, SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE,
    SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN,
    SPELL_AURA_MOD_IGNORE_TARGET_RESIST, SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER,
    SPELL_AURA_MOD_SPELL_DAMAGE_FROM_CASTER, SPELL_AURA_MOD_SPELL_HIT_CHANCE,
    SPELL_AURA_MODIFY_FALL_DAMAGE_PCT,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesStore, SpellClassOptionsEntry,
    SpellClassOptionsStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_entities::{AppliedAuraRef, AuraApplicationLikeCpp, Creature, MapObjectRecord, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::movement::MovementInfo;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::{CreatureSpawnCatalogsLikeCpp, handle_fall_like_cpp};
use wow_world_spell::SpellEffectHostLikeCpp;
use wow_world_spell::spell_crit_and_resist::{
    SPELL_MISS_DEFLECT_LIKE_CPP, SPELL_MISS_MISS_LIKE_CPP,
};

fn db2_effect(
    id: u32,
    spell_id: u32,
    aura_type: i32,
    base_points: i32,
    misc_value: [i32; 2],
    class_mask: [u32; 4],
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id,
        difficulty_id: 0,
        effect_index: 0,
        effect: 6,
        effect_aura: aura_type as i16,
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
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: misc_value,
        effect_radius_index: [0; 2],
        effect_spell_class_mask: class_mask,
        implicit_target: [1, 0],
    }
}

fn spell_with_effect(
    spell_id: i32,
    aura_type: i32,
    base_points: i32,
    misc_value_1: i32,
    class_mask: [u32; 4],
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 6,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: 6,
            effect_aura: aura_type,
            effect_base_points: base_points,
            effect_misc_value_1: misc_value_1,
            effect_spell_class_mask: class_mask,
            ..Default::default()
        }],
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

fn drain_spell_miss_reasons(rx: &flume::Receiver<Vec<u8>>) -> Vec<(i32, u8)> {
    let mut out = Vec::new();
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
            out.push((spell_id, reason));
        }
    }
    out
}

fn hydrate_spell_store(
    base: wow_data::SpellStore,
    misc_entries: Vec<SpellMiscEntry>,
    effects: Vec<SpellEffectDb2Entry>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries.clone()));
    let hydrated = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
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

fn make_test_session(name: &str) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_in_tx, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let session = WorldSession::new(
        130,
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

#[tokio::test]
async fn live_handle_fall_applies_db2_modify_fall_damage_pct_374_and_environmental_436() {
    const AURA_374: u32 = 130_001;
    const AURA_436: u32 = 130_002;
    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (AURA_374, 0),
        (AURA_436, 0),
    ]);
    spell_store.insert(
        AURA_374 as i32,
        spell_with_effect(
            AURA_374 as i32,
            SPELL_AURA_MODIFY_FALL_DAMAGE_PCT,
            -50,
            0,
            [0; 4],
        ),
    );
    spell_store.insert(
        AURA_436 as i32,
        spell_with_effect(
            AURA_436 as i32,
            SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN,
            -50,
            0,
            [0; 4],
        ),
    );
    let (spell_store, _misc_store) = hydrate_spell_store(
        spell_store,
        vec![],
        vec![
            db2_effect(
                1,
                AURA_374,
                SPELL_AURA_MODIFY_FALL_DAMAGE_PCT,
                -50,
                [0, 0],
                [0; 4],
            ),
            db2_effect(
                2,
                AURA_436,
                SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN,
                -50,
                [0, 0],
                [0; 4],
            ),
        ],
    );

    let (mut session, _send_rx) = make_test_session("FallAuraTester");
    let player_guid = ObjectGuid::create_player(1, 130_101);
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
            .relocate(Position::new(0.0, 0.0, 150.0, 0.0));
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        player.unit_mut().set_level(80);
        player.set_fall_information_like_cpp(1_000, 150.0);
        // Live DB2 runtime aura `374` (-50% fall damage), with `represented_effect: None`.
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(0, AURA_374 as i32, player_guid));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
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
    session.set_spell_store(spell_store);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
    session.set_spell_group_store(Arc::new(wow_data::SpellGroupStoreLikeCpp::default()));
    session.set_spell_chain_store(Arc::new(wow_data::SpellChainStoreLikeCpp::default()));
    session.set_spell_group_stack_rule_store(Arc::new(
        wow_data::SpellGroupStackRuleStoreLikeCpp::default(),
    ));

    let mut info = MovementInfo::default();
    info.position.z = 100.0; // z_diff = 50 -> base damage = floor((0.018*50 - 0.2426)*1000) = 657
    info.jump.fall_time = 1_500;
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);

    let fall_only_374 = handle_fall_like_cpp(&mut session, &info, &catalogs, &item_gen)
        .await
        .expect("fall with 374 (-50%) should deal 328 damage");
    assert_eq!(fall_only_374.damage, 328);
    assert_eq!(fall_only_374.final_damage, 328);

    // Reset health & stack `436` (-50% environmental damage taken) on top of `374`:
    // `damage` after `374` stays 328, while `EnvironmentalDamage` (`436`) halves `final_damage` to 164.
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|player| {
            player.unit_mut().set_health(1_000);
            player.set_fall_information_like_cpp(1_000, 150.0);
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            let mut aura_436 = runtime_aura(1, AURA_436 as i32, player_guid);
            aura_436.represented_effect_amounts.push(
                wow_entities::RepresentedAuraEffectAmountLikeCpp {
                    effect_index: 0,
                    amount: -50,
                },
            );
            auras.insert_runtime_application_like_cpp(aura_436);
            let aura_ref = AppliedAuraRef::new(AURA_436, player_guid, 1, 0b01);
            auras.register_applied_aura_effect_like_cpp(
                aura_ref,
                SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN,
                -50,
                0,
            );
        })
        .unwrap();

    let fall_374_and_436 = handle_fall_like_cpp(&mut session, &info, &catalogs, &item_gen)
        .await
        .expect("fall with 374 (-50%) and 436 (-50%) should deal 164 final damage");
    assert_eq!(fall_374_and_436.damage, 328);
    assert_eq!(fall_374_and_436.final_damage, 164);
}

#[tokio::test]
async fn live_creature_damage_magic_spell_hit_result_miss_55_186_and_deflect_287() {
    const SPELL_FIRE: u32 = 130_101;
    const SPELL_FROST: u32 = 130_102;
    const SPELL_FIRE_ALWAYS_HIT: u32 = 130_103;
    const AURA_186_FIRE: u32 = 130_110;
    const AURA_55_HIT: u32 = 130_111;
    const AURA_287_DEFLECT: u32 = 130_112;

    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_FIRE, 0),
        (SPELL_FROST, 0),
        (SPELL_FIRE_ALWAYS_HIT, 0),
        (AURA_186_FIRE, 0),
        (AURA_55_HIT, 0),
        (AURA_287_DEFLECT, 0),
    ]);
    spell_store.insert(
        AURA_186_FIRE as i32,
        spell_with_effect(
            AURA_186_FIRE as i32,
            SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE,
            -120,
            0x04, // Fire
            [0; 4],
        ),
    );
    spell_store.insert(
        AURA_55_HIT as i32,
        spell_with_effect(
            AURA_55_HIT as i32,
            SPELL_AURA_MOD_SPELL_HIT_CHANCE,
            120,
            0,
            [0; 4],
        ),
    );
    spell_store.insert(
        AURA_287_DEFLECT as i32,
        spell_with_effect(
            AURA_287_DEFLECT as i32,
            SPELL_AURA_DEFLECT_SPELLS,
            100,
            0,
            [0; 4],
        ),
    );
    let (spell_store, spell_misc_store) = hydrate_spell_store(
        spell_store,
        vec![
            SpellMiscEntry {
                id: 1,
                spell_id: SPELL_FIRE,
                difficulty_id: 0,
                range_index: 1,
                school_mask: 0x04,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 2,
                spell_id: SPELL_FROST,
                difficulty_id: 0,
                range_index: 1,
                school_mask: 0x10,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 3,
                spell_id: SPELL_FIRE_ALWAYS_HIT,
                difficulty_id: 0,
                range_index: 1,
                school_mask: 0x04,
                attributes: [
                    0,
                    0,
                    0,
                    SPELL_ATTR3_ALWAYS_HIT as i32,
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
                ],
                ..Default::default()
            },
        ],
        vec![
            db2_effect(
                1,
                AURA_186_FIRE,
                SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE,
                -120,
                [0x04, 0],
                [0; 4],
            ),
            db2_effect(
                2,
                AURA_55_HIT,
                SPELL_AURA_MOD_SPELL_HIT_CHANCE,
                120,
                [0, 0],
                [0; 4],
            ),
            db2_effect(
                3,
                AURA_287_DEFLECT,
                SPELL_AURA_DEFLECT_SPELLS,
                100,
                [0, 0],
                [0; 4],
            ),
        ],
    );

    let (mut session, send_rx) = make_test_session("SpellHitTester");
    let player_guid = ObjectGuid::create_player(1, 130_201);
    let target_186 = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 130_202);
    let target_287 = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 130_203);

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

        let mut c1 = spawn_dummy(target_186, 10_000, 10_000);
        c1.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(0, AURA_186_FIRE as i32, target_186));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c1).unwrap())
            .unwrap();

        let mut c2 = spawn_dummy(target_287, 10_000, 10_000);
        c2.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                0,
                AURA_287_DEFLECT as i32,
                target_287,
            ));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c2).unwrap())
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
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(spell_misc_store);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let hp_of = |guid: ObjectGuid| {
        let mgr = manager.lock().unwrap();
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .unwrap()
            .current_health()
    };

    // 1. Fire spell vs victim with `186` (-120% Fire) -> deterministic MISS + SMSG_SPELL_MISS_LOG(1).
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE as i32),
        player_guid,
        target_186,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_186), 10_000);
    assert_eq!(
        drain_spell_miss_reasons(&send_rx),
        vec![(SPELL_FIRE as i32, SPELL_MISS_MISS_LIKE_CPP)]
    );

    // 2. Frost spell (non-Fire) vs same target -> hits cleanly (10_000 -> 9_900).
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FROST as i32),
        player_guid,
        target_186,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_186), 9_900);
    assert!(drain_spell_miss_reasons(&send_rx).is_empty());

    // 3. Fire spell with `SPELL_ATTR3_ALWAYS_HIT` ignores victim `186` (9_900 -> 9_800).
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE_ALWAYS_HIT as i32),
        player_guid,
        target_186,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_186), 9_800);

    // 4. Caster gains `55` (+120% spell hit) -> Fire spell now overcomes victim `186` (9_800 -> 9_700).
    SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|player| {
            player
                .unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(runtime_aura(
                    0,
                    AURA_55_HIT as i32,
                    player_guid,
                ));
        })
        .unwrap();
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE as i32),
        player_guid,
        target_186,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_186), 9_700);

    // 5. Victim with `287` (100% deflect) deflects Fire spell -> 0 damage + SMSG_SPELL_MISS_LOG(9).
    let _ = drain_spell_miss_reasons(&send_rx);
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE as i32),
        player_guid,
        target_287,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_287), 10_000);
    assert_eq!(
        drain_spell_miss_reasons(&send_rx),
        vec![(SPELL_FIRE as i32, SPELL_MISS_DEFLECT_LIKE_CPP)]
    );

    // 6. Controlled victim (`UNIT_STATE_CONTROLLED`) cannot deflect -> hits cleanly (10_000 -> 9_900).
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(target_287)
            .unwrap()
            .unit_mut()
            .add_unit_state(UnitState::CONTROLLED.bits());
    }
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE as i32),
        player_guid,
        target_287,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_287), 9_900);
}

#[tokio::test]
async fn live_creature_damage_bonus_taken_270_271_ignore_attr4_and_sanctified_wrath() {
    const SPELL_FIRE_MATCH: u32 = 130_201;
    const SPELL_FIRE_OTHER_MASK: u32 = 130_202;
    const SPELL_FIRE_IGNORE_MODS: u32 = 130_203;
    const AURA_270_FIRE: u32 = 130_210;
    const AURA_271_ABILITY: u32 = 130_211;
    const AURA_123_BYPASS: u32 = 130_212;

    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_FIRE_MATCH, 0),
        (SPELL_FIRE_OTHER_MASK, 0),
        (SPELL_FIRE_IGNORE_MODS, 0),
        (AURA_270_FIRE, 0),
        (AURA_271_ABILITY, 0),
        (AURA_123_BYPASS, 0),
    ]);
    spell_store.insert(
        AURA_270_FIRE as i32,
        spell_with_effect(
            AURA_270_FIRE as i32,
            SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER,
            50,
            0x04, // Fire
            [0; 4],
        ),
    );
    spell_store.insert(
        AURA_271_ABILITY as i32,
        spell_with_effect(
            AURA_271_ABILITY as i32,
            SPELL_AURA_MOD_SPELL_DAMAGE_FROM_CASTER,
            20,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    spell_store.insert(
        AURA_123_BYPASS as i32,
        spell_with_effect(
            AURA_123_BYPASS as i32,
            SPELL_AURA_MOD_IGNORE_TARGET_RESIST,
            50,
            0x04, // Fire
            [0; 4],
        ),
    );
    let (spell_store, spell_misc_store) = hydrate_spell_store(
        spell_store,
        vec![
            SpellMiscEntry {
                id: 1,
                spell_id: SPELL_FIRE_MATCH,
                difficulty_id: 0,
                range_index: 1,
                school_mask: 0x04,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 2,
                spell_id: SPELL_FIRE_OTHER_MASK,
                difficulty_id: 0,
                range_index: 1,
                school_mask: 0x04,
                ..Default::default()
            },
            SpellMiscEntry {
                id: 3,
                spell_id: SPELL_FIRE_IGNORE_MODS,
                difficulty_id: 0,
                range_index: 1,
                school_mask: 0x04,
                attributes: [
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
                ],
                ..Default::default()
            },
        ],
        vec![
            db2_effect(
                1,
                AURA_270_FIRE,
                SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER,
                50,
                [0x04, 0],
                [0; 4],
            ),
            db2_effect(
                2,
                AURA_271_ABILITY,
                SPELL_AURA_MOD_SPELL_DAMAGE_FROM_CASTER,
                20,
                [0, 0],
                [0x01, 0, 0, 0],
            ),
            db2_effect(
                3,
                AURA_123_BYPASS,
                SPELL_AURA_MOD_IGNORE_TARGET_RESIST,
                50,
                [0x04, 0],
                [0; 4],
            ),
        ],
    );
    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_FIRE_MATCH as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_FIRE_OTHER_MASK as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0x02, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: AURA_271_ABILITY as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0; 4],
        },
    ]));

    let (mut session, _send_rx) = make_test_session("DamageTakenTester");
    let player_guid = ObjectGuid::create_player(1, 130_301);
    let other_caster = ObjectGuid::create_player(1, 130_399);
    let target_caster_mods =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 130_302);
    let target_sanctified =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 130_303);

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
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(
                0,
                AURA_123_BYPASS as i32,
                player_guid,
            ));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        // Target 1: caster-filtered `270` (+50% Fire from player) + `270` (+50% from OTHER caster,
        // must be ignored!) + `271` (+20% mask 0x01 from player).
        let mut c1 = spawn_dummy(target_caster_mods, 10_000, 10_000);
        let a1 = &mut c1.unit_mut().subsystems_mut().auras;
        a1.insert_runtime_application_like_cpp(runtime_aura(0, AURA_270_FIRE as i32, player_guid));
        a1.insert_runtime_application_like_cpp(runtime_aura(1, AURA_270_FIRE as i32, other_caster));
        a1.insert_runtime_application_like_cpp(runtime_aura(
            2,
            AURA_271_ABILITY as i32,
            player_guid,
        ));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c1).unwrap())
            .unwrap();

        // Target 2: `87` (-50% Fire damage taken). Caster has `123` (50% Sanctified Wrath bypass) ->
        // effective damage reduction becomes 25% -> 0.75x multiplier -> 100 deals 75.
        let mut c2 = spawn_dummy(target_sanctified, 10_000, 10_000);
        let aura_ref = AppliedAuraRef::new(130_299, target_sanctified, 0, 0b01);
        c2.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                aura_ref,
                SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
                -50,
                0x04,
            );
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c2).unwrap())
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
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(spell_misc_store);
    session.set_spell_class_options_store(class_options);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let hp_of = |guid: ObjectGuid| {
        let mgr = manager.lock().unwrap();
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .unwrap()
            .current_health()
    };

    // 1. SPELL_FIRE_MATCH: 100 * 1.5 (270) * 1.2 (271) = 180 -> 10_000 - 180 = 9_820.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE_MATCH as i32),
        player_guid,
        target_caster_mods,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_caster_mods), 9_820);

    // 2. SPELL_FIRE_OTHER_MASK: only `270` applies (1.5x) -> 150 -> 9_820 - 150 = 9_670.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE_OTHER_MASK as i32),
        player_guid,
        target_caster_mods,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_caster_mods), 9_670);

    // 3. SPELL_FIRE_IGNORE_MODS (`SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS`): 1.0x -> 100 -> 9_570.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE_IGNORE_MODS as i32),
        player_guid,
        target_caster_mods,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_caster_mods), 9_570);

    // 4. Sanctified Wrath bypass on victim `87` (-50% Fire) with caster `123` (50% Fire) -> 75 dmg.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_FIRE_MATCH as i32),
        player_guid,
        target_sanctified,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    assert_eq!(hp_of(target_sanctified), 9_925);
}
