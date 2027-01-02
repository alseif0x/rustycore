// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.127 integration tests:
//! 1. Live `SpellHistory::StartCooldown` haste scaling (`347` `SPELL_AURA_MOD_SPELL_COOLDOWN_BY_HASTE`
//!    and `416` `SPELL_AURA_MOD_COOLDOWN_BY_HASTE_REGEN`, `SpellHistory.cpp:451-462`) gated by
//!    `SpellClassOptionsStore` family/mask matching (`SpellInfo::IsAffected`).
//! 2. Live `Unit::SpellCritChanceTaken` caster `183`
//!    (`SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH`, `!HealthBelowPct(MiscValueB)`) and
//!    victim `308` (`SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES`, caster GUID +
//!    `SpellInfo::IsAffected`) in `creature_damage.rs`.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::DeathState;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_COOLDOWN_BY_HASTE_REGEN, SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES,
    SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH, SPELL_AURA_MOD_SPELL_COOLDOWN_BY_HASTE,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore, SpellCastTimesStore,
    SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore, SpellCategoryEntry,
    SpellCategoryStore, SpellClassOptionsEntry, SpellClassOptionsStore, SpellCooldownsEntry,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellEffectInfo, SpellInfo,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftStore,
};
use wow_entities::{AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, SpellCastMetadata};
use wow_map::{MapKey, MapManager};
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_application::server_normal_cooldown_facts_like_cpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_spell::{
    ServerNormalCooldownMutationLikeCpp, SpellEffectHostLikeCpp,
    server_normal_cooldown_plan_like_cpp,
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
    misc_value_2: i32,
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
            effect_misc_value_2: misc_value_2,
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

#[test]
fn live_cooldown_facts_apply_haste_auras_347_and_416_only_for_matching_spell_family_mask() {
    const SPELL_MATCH: u32 = 127_101;
    const SPELL_OTHER_MASK: u32 = 127_102;
    const AURA_347: u32 = 127_110;
    const AURA_416: u32 = 127_111;

    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_MATCH, 0),
        (SPELL_OTHER_MASK, 0),
        (AURA_347, 0),
        (AURA_416, 0),
    ]);
    spell_store.insert(
        AURA_347 as i32,
        spell_with_effect(
            AURA_347 as i32,
            SPELL_AURA_MOD_SPELL_COOLDOWN_BY_HASTE,
            0,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    spell_store.insert(
        AURA_416 as i32,
        spell_with_effect(
            AURA_416 as i32,
            SPELL_AURA_MOD_COOLDOWN_BY_HASTE_REGEN,
            0,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    let spell_store = Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                SpellCategoriesEntry {
                    id: 1,
                    spell_id: SPELL_MATCH,
                    difficulty_id: 0,
                    category: 8,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 2,
                    spell_id: SPELL_OTHER_MASK,
                    difficulty_id: 0,
                    category: 8,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
            ]),
            SpellMiscStore::from_entries([
                SpellMiscEntry {
                    id: 1,
                    spell_id: SPELL_MATCH,
                    difficulty_id: 0,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 2,
                    spell_id: SPELL_OTHER_MASK,
                    difficulty_id: 0,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
            ]),
            SpellEffectDb2Store::from_entries([
                db2_effect(
                    1,
                    AURA_347,
                    SPELL_AURA_MOD_SPELL_COOLDOWN_BY_HASTE,
                    0,
                    [0, 0],
                    [0x01, 0, 0, 0],
                ),
                db2_effect(
                    2,
                    AURA_416,
                    SPELL_AURA_MOD_COOLDOWN_BY_HASTE_REGEN,
                    0,
                    [0, 0],
                    [0x01, 0, 0, 0],
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([
                SpellCooldownsEntry {
                    id: 1,
                    spell_id: SPELL_MATCH,
                    difficulty_id: 0,
                    category_recovery_time: 20_000,
                    recovery_time: 10_000,
                    start_recovery_time: 0,
                },
                SpellCooldownsEntry {
                    id: 2,
                    spell_id: SPELL_OTHER_MASK,
                    difficulty_id: 0,
                    category_recovery_time: 20_000,
                    recovery_time: 10_000,
                    start_recovery_time: 0,
                },
            ]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_MATCH as i32,
            modal_next_spell: 0,
            spell_class_set: 3, // Mage
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_OTHER_MASK as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0x02, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: AURA_347 as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: AURA_416 as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0; 4],
        },
    ]));
    let spell_categories = Arc::new(SpellCategoryStore::from_entries([SpellCategoryEntry {
        id: 8,
        name: String::new(),
        flags: 0,
        uses_per_week: 0,
        max_charges: 0,
        charge_recovery_time: 0,
        type_mask: 0,
    }]));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guid = ObjectGuid::create_player(1, 127_101);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_mod_spell_haste_like_cpp(0.8);
        player.unit_mut().set_mod_haste_regen_like_cpp(0.75);
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(runtime_aura(0, AURA_347 as i32, guid));
        auras.insert_runtime_application_like_cpp(runtime_aura(1, AURA_416 as i32, guid));
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(1.0, 2.0, 3.0, 0.0))
            .unwrap();
        h
    };

    let (_input, packet_rx) = flume::bounded(8);
    let (send_tx, _send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "CdHaste".into(),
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
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    session.set_spell_store(Arc::clone(&spell_store));
    session.set_spell_category_store(spell_categories);
    session.set_spell_class_options_store(class_options);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));

    let match_info = spell_store.get(SPELL_MATCH as i32).unwrap();
    let match_facts = server_normal_cooldown_facts_like_cpp(
        &session,
        match_info,
        SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(match_facts.spell_cooldown_haste_multiplier, Some(0.8));
    assert_eq!(match_facts.regen_cooldown_haste_multiplier, Some(0.75));
    // 10_000 * 0.8 * 0.75 = 6_000; 20_000 * 0.8 * 0.75 = 12_000.
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(match_facts)
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: SPELL_MATCH,
            item_id: 0,
            cooldown_ms: 6_000,
            category_id: 8,
            category_cooldown_ms: 12_000,
            needs_cooldown_packet: false,
        }
    );

    let other_info = spell_store.get(SPELL_OTHER_MASK as i32).unwrap();
    let other_facts = server_normal_cooldown_facts_like_cpp(
        &session,
        other_info,
        SpellCastMetadata {
            actual_spell_difficulty_id_like_cpp: Some(0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(other_facts.spell_cooldown_haste_multiplier, None);
    assert_eq!(other_facts.regen_cooldown_haste_multiplier, None);
    assert_eq!(
        server_normal_cooldown_plan_like_cpp(other_facts)
            .unwrap()
            .mutation,
        ServerNormalCooldownMutationLikeCpp::StartCooldown {
            spell_id: SPELL_OTHER_MASK,
            item_id: 0,
            cooldown_ms: 10_000,
            category_id: 8,
            category_cooldown_ms: 20_000,
            needs_cooldown_packet: false,
        }
    );
}

#[tokio::test]
async fn live_creature_damage_applies_crit_vs_target_health_183_and_ability_crit_308() {
    const SPELL_A: u32 = 127_201;
    const SPELL_B: u32 = 127_202;
    const AURA_183: u32 = 127_210;
    const AURA_308: u32 = 127_211;

    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_A, 0),
        (SPELL_B, 0),
        (AURA_183, 0),
        (AURA_308, 0),
    ]);
    // 183: +100% crit when target health >= 80% (`MiscValueB = 80`).
    spell_store.insert(
        AURA_183 as i32,
        spell_with_effect(
            AURA_183 as i32,
            SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH,
            100,
            80,
            [0; 4],
        ),
    );
    // 308: +100% crit for caster abilities matching family 3, mask `[0x01, 0, 0, 0]`.
    spell_store.insert(
        AURA_308 as i32,
        spell_with_effect(
            AURA_308 as i32,
            SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES,
            100,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    let spell_store = Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries({
                let mut no_miss = [0i32; 15];
                no_miss[7] = wow_data::spell::attributes::SPELL_ATTR7_NO_ATTACK_MISS as i32;
                [
                    SpellMiscEntry {
                        id: 1,
                        spell_id: SPELL_A,
                        difficulty_id: 0,
                        range_index: 1,
                        school_mask: 1, // Physical -> zero magic resist
                        attributes: no_miss,
                        ..Default::default()
                    },
                    SpellMiscEntry {
                        id: 2,
                        spell_id: SPELL_B,
                        difficulty_id: 0,
                        range_index: 1,
                        school_mask: 1,
                        attributes: no_miss,
                        ..Default::default()
                    },
                ]
            }),
            SpellEffectDb2Store::from_entries([
                db2_effect(
                    1,
                    AURA_183,
                    SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH,
                    100,
                    [0, 80],
                    [0; 4],
                ),
                db2_effect(
                    2,
                    AURA_308,
                    SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES,
                    100,
                    [0, 0],
                    [0x01, 0, 0, 0],
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let class_options = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_A as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_B as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0x02, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: AURA_308 as i32,
            modal_next_spell: 0,
            spell_class_set: 3,
            spell_class_mask: [0; 4],
        },
    ]));

    let (_in_tx, packet_rx) = flume::bounded(8);
    let (send_tx, _send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        127,
        "CritHealthTester".into(),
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

    let player_guid = ObjectGuid::create_player(1, 127_201);
    let other_caster = ObjectGuid::create_player(1, 127_299);
    let target_high_hp =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 127_202);
    let target_low_hp =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 127_203);
    let target_ability_308 =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 2001, 127_204);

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
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(8);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(runtime_aura(0, AURA_183 as i32, player_guid));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let spawn_dummy = |guid: ObjectGuid, hp: u64, max_hp: u64| {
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
        };

        // Target 1: 90% HP (>= 80% threshold) -> caster `183` guarantees crit (100 -> 200).
        map.map_mut()
            .insert_map_object_record(
                MapObjectRecord::new_creature(spawn_dummy(target_high_hp, 9_000, 10_000)).unwrap(),
            )
            .unwrap();
        // Target 2: 50% HP (< 80% threshold) -> caster `183` inactive -> no crit (100 -> 100).
        map.map_mut()
            .insert_map_object_record(
                MapObjectRecord::new_creature(spawn_dummy(target_low_hp, 5_000, 10_000)).unwrap(),
            )
            .unwrap();
        // Target 3: 50% HP (`183` inactive) + victim `308` for `player_guid` (mask 0x01) +
        // victim `308` for `other_caster`: SPELL_A crits (200), SPELL_B does NOT crit (100)!
        let mut c3 = spawn_dummy(target_ability_308, 5_000, 10_000);
        let c3_auras = &mut c3.unit_mut().subsystems_mut().auras;
        c3_auras.insert_runtime_application_like_cpp(runtime_aura(0, AURA_308 as i32, player_guid));
        c3_auras.insert_runtime_application_like_cpp(runtime_aura(
            1,
            AURA_308 as i32,
            other_caster,
        ));
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(c3).unwrap())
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
    session.set_spell_class_options_store(class_options);
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    // Target 1 (>= 80% HP): 183 crits (WotLK 1.5x) -> 9_000 - 150 = 8_850.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_B as i32),
        player_guid,
        target_high_hp,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    // Target 2 (< 80% HP): 183 inactive -> 5_000 - 100 = 4_900.
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_B as i32),
        player_guid,
        target_low_hp,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    // Target 3 (< 80% HP): SPELL_A matches 308 -> crits (-150 -> 4_850); SPELL_B mismatches 308 -> non-crit (-100 -> 4_750).
    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_A as i32),
        player_guid,
        target_ability_308,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();
    let hp3_after_a = {
        let mgr = manager.lock().unwrap();
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(target_ability_308)
            .unwrap()
            .current_hp()
    };
    assert_eq!(
        hp3_after_a, 4_850,
        "SPELL_A matches 308 -> guaranteed WotLK 1.5x (150) crit"
    );

    SpellEffectHostLikeCpp::apply_damage_from_caster_like_cpp(
        &mut session,
        &item_gen,
        Some(SPELL_B as i32),
        player_guid,
        target_ability_308,
        100,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .unwrap();

    let (hp1, hp2, hp3) = {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        (
            map.get_typed_creature(target_high_hp).unwrap().current_hp(),
            map.get_typed_creature(target_low_hp).unwrap().current_hp(),
            map.get_typed_creature(target_ability_308)
                .unwrap()
                .current_hp(),
        )
    };
    assert_eq!(hp1, 8_850, "target >= 80% HP must crit via caster 183");
    assert_eq!(hp2, 4_900, "target < 80% HP must not crit via caster 183");
    assert_eq!(hp3, 4_750, "SPELL_B mismatches 308 mask -> non-crit (-100)");
}
