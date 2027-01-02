// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Issue #33 `[M3.4] Proc system (proc flags/chance/charges/ppm -> trigger spell)`:
//! Deterministic coverage of C++ `Unit::ProcSkillsAndAuras` / `Aura::GetProcEffectMask`
//! / `Aura::PrepareProcToTrigger` / `ConsumeProcCharges` / `AuraEffect::HandleProc`
//! plus end-to-end spell cast, periodic DoT tick, and weapon-enchant melee procs.

use super::*;
use crate::handlers::test_support::session_helpers::creature_spawn_catalogs;
use std::time::{Duration, Instant};
use wow_constants::{EnchantmentSlot, SpellItemEnchantmentFlags, UnitFlags};
use wow_data::spell::{
    PROC_ATTR_TRIGGERED_CAN_PROC_LIKE_CPP, PROC_ATTR_USE_STACKS_FOR_CHARGES_LIKE_CPP,
    PROC_FLAG_DEAL_HARMFUL_PERIODIC_LIKE_CPP, PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP,
    PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP, PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP,
    PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP, PROC_FLAG_TAKE_MELEE_SWING_LIKE_CPP,
    PROC_HIT_NORMAL_LIKE_CPP, PROC_SPELL_PHASE_HIT_LIKE_CPP, PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
    SpellProcEntryLikeCpp, SpellProcKeyLikeCpp, SpellProcStoreLikeCpp, attributes, aura_types,
    spell_effect_types,
};
use wow_data::spell_item_enchantment::{
    SpellEnchantProcEntryLikeCpp, SpellEnchantProcStoreLikeCpp, SpellItemEnchantmentEntry,
    SpellItemEnchantmentStore,
};
use wow_entities::{Creature, EQUIPMENT_SLOT_MAINHAND, Item};
use wow_world_spell::{
    PROC_CHAIN_HARD_LIMIT_LIKE_CPP, ProcEventRuntimeInfoLikeCpp,
    insert_player_visible_aura_like_cpp, sync_player_cc_unit_flags_like_cpp,
    tick_periodic_auras_like_cpp, trigger_auras_proc_on_event_with_clock_and_roller_like_cpp,
};

const PROC_AURA_ICD_CHARGES_ID: i32 = 33_101;
const PROC_AURA_STACKS_ID: i32 = 33_102;
const PROC_AURA_FAIL_BURN_ICD_ID: i32 = 33_103;
const PROC_AURA_WITH_VALUE_ID: i32 = 33_104;
const PROC_AURA_TRIGGER_DMG_ID: i32 = 33_105;
const PROC_AURA_BREAK_FEAR_ID: i32 = 33_106;
const PROC_AURA_SELF_LOOP_ID: i32 = 33_107;
const PROC_AURA_NO_TRIGGERED_ID: i32 = 33_108;
const PROC_AURA_ALLOW_TRIGGERED_ID: i32 = 33_109;
const PROC_AURA_MISSING_SPELL_ID: i32 = 33_110;
const PROC_AURA_PERIODIC_ID: i32 = 33_111;
const PROC_AURA_SPELL_BONUS_DMG_ID: i32 = 33_112;
const TRIGGERED_HEAL_ID: i32 = 33_201;
const TRIGGERED_VAL_HEAL_ID: i32 = 33_202;
const CAST_DAMAGE_SPELL_ID: i32 = 33_203;
const PERIODIC_DOT_ID: i32 = 33_204;
const ENCHANT_PROC_SPELL_ID: i32 = 33_205;
const ENCHANT_ID: u32 = 33_301;

fn make_spell(spell_id: i32, effects: Vec<wow_data::SpellEffectInfo>) -> SpellInfo {
    let mut spell = minimal_spell();
    spell.spell_id = spell_id;
    spell.effects = effects;
    spell
}

fn proc_entry(flags0: u32, chance: f32, cooldown_ms: u32, charges: u32) -> SpellProcEntryLikeCpp {
    SpellProcEntryLikeCpp {
        school_mask: 0,
        spell_family_name: 0,
        spell_family_mask: [0; 4],
        proc_flags: [flags0, 0],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: 0,
        attributes_mask: 0,
        disable_effects_mask: 0,
        procs_per_minute: 0.0,
        chance,
        cooldown_ms,
        charges,
    }
}

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    position: Position,
    health: u64,
) {
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature.unit_mut().world_mut().object_mut().set_entry(9001);
    creature.unit_mut().world_mut().set_map(571, 0).unwrap();
    creature.unit_mut().world_mut().relocate(position);
    creature.unit_mut().world_mut().set_combat_reach(1.5);
    creature.unit_mut().set_bounding_radius(0.5);
    creature.unit_mut().set_level(60);
    creature.unit_mut().set_max_health(health.max(1));
    creature.unit_mut().set_health(health);
    creature
        .unit_mut()
        .set_death_state(wow_constants::DeathState::Alive);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    canonical
        .lock()
        .unwrap()
        .find_map_mut(571, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(wow_entities::MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn creature_health(canonical: &SharedCanonicalMapManager, guid: ObjectGuid) -> u64 {
    canonical
        .lock()
        .unwrap()
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .unit()
        .data()
        .health
}

fn setup_proc_session() -> (
    WorldSession,
    SharedCanonicalMapManager,
    ObjectGuid,
    ObjectGuid,
) {
    let (mut session, _, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 33_001);
    let creature_guid = test_creature_guid(33_101);
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);

    install_canonical_player(&mut session, &canonical, player_guid, 571, 0, pos);
    spawn_creature(&canonical, creature_guid, pos, 5_000);
    session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(wow_data::SpellXSpellVisualStore::from_entries(
            [],
        ))),
        ..Default::default()
    });
    let _ = session.core.mutate_canonical_player_like_cpp(|player| {
        player.unit_mut().set_level(60);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(500);
    });

    let mut spell_store = crate::selected_spell_fixtures::canonical_spell_store([
        (PROC_AURA_ICD_CHARGES_ID as u32, 0),
        (PROC_AURA_STACKS_ID as u32, 0),
        (PROC_AURA_FAIL_BURN_ICD_ID as u32, 0),
        (PROC_AURA_WITH_VALUE_ID as u32, 0),
        (PROC_AURA_TRIGGER_DMG_ID as u32, 0),
        (PROC_AURA_BREAK_FEAR_ID as u32, 0),
        (PROC_AURA_SELF_LOOP_ID as u32, 0),
        (PROC_AURA_NO_TRIGGERED_ID as u32, 0),
        (PROC_AURA_ALLOW_TRIGGERED_ID as u32, 0),
        (PROC_AURA_MISSING_SPELL_ID as u32, 0),
        (PROC_AURA_PERIODIC_ID as u32, 0),
        (PROC_AURA_SPELL_BONUS_DMG_ID as u32, 0),
        (TRIGGERED_HEAL_ID as u32, 0),
        (TRIGGERED_VAL_HEAL_ID as u32, 0),
        (CAST_DAMAGE_SPELL_ID as u32, 0),
        (PERIODIC_DOT_ID as u32, 0),
        (ENCHANT_PROC_SPELL_ID as u32, 0),
    ]);

    let aura_trigger_eff = |trigger_spell: i32| wow_data::SpellEffectInfo {
        effect_index: 0,
        effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: aura_types::SPELL_AURA_PROC_TRIGGER_SPELL,
        effect_trigger_spell: trigger_spell,
        ..Default::default()
    };

    spell_store.insert(
        PROC_AURA_ICD_CHARGES_ID,
        make_spell(
            PROC_AURA_ICD_CHARGES_ID,
            vec![aura_trigger_eff(TRIGGERED_HEAL_ID)],
        ),
    );
    spell_store.insert(
        PROC_AURA_STACKS_ID,
        make_spell(
            PROC_AURA_STACKS_ID,
            vec![aura_trigger_eff(TRIGGERED_HEAL_ID)],
        ),
    );
    spell_store.insert(
        PROC_AURA_FAIL_BURN_ICD_ID,
        make_spell(
            PROC_AURA_FAIL_BURN_ICD_ID,
            vec![aura_trigger_eff(TRIGGERED_HEAL_ID)],
        ),
    );
    let mut burn_attrs = [0u32; 15];
    burn_attrs[0] = attributes::SPELL_ATTR0_PROC_FAILURE_BURNS_CHARGE;
    burn_attrs[2] = attributes::SPELL_ATTR2_PROC_COOLDOWN_ON_FAILURE;
    spell_store.insert_spell_misc_attributes_for_difficulty_like_cpp(
        PROC_AURA_FAIL_BURN_ICD_ID,
        0,
        burn_attrs,
    );

    spell_store.insert(
        PROC_AURA_WITH_VALUE_ID,
        make_spell(
            PROC_AURA_WITH_VALUE_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE,
                effect_trigger_spell: TRIGGERED_VAL_HEAL_ID,
                effect_base_points: 123,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        PROC_AURA_TRIGGER_DMG_ID,
        make_spell(
            PROC_AURA_TRIGGER_DMG_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PROC_TRIGGER_DAMAGE,
                effect_base_points: 75,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        PROC_AURA_BREAK_FEAR_ID,
        make_spell(
            PROC_AURA_BREAK_FEAR_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_MOD_FEAR,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        PROC_AURA_SELF_LOOP_ID,
        make_spell(
            PROC_AURA_SELF_LOOP_ID,
            vec![aura_trigger_eff(CAST_DAMAGE_SPELL_ID)],
        ),
    );
    spell_store.insert(
        PROC_AURA_NO_TRIGGERED_ID,
        make_spell(
            PROC_AURA_NO_TRIGGERED_ID,
            vec![aura_trigger_eff(TRIGGERED_HEAL_ID)],
        ),
    );
    spell_store.insert(
        PROC_AURA_ALLOW_TRIGGERED_ID,
        make_spell(
            PROC_AURA_ALLOW_TRIGGERED_ID,
            vec![aura_trigger_eff(TRIGGERED_HEAL_ID)],
        ),
    );
    spell_store.insert(
        PROC_AURA_MISSING_SPELL_ID,
        make_spell(PROC_AURA_MISSING_SPELL_ID, vec![aura_trigger_eff(999_999)]),
    );
    spell_store.insert(
        PROC_AURA_PERIODIC_ID,
        make_spell(
            PROC_AURA_PERIODIC_ID,
            vec![aura_trigger_eff(TRIGGERED_HEAL_ID)],
        ),
    );
    spell_store.insert(
        PROC_AURA_SPELL_BONUS_DMG_ID,
        make_spell(
            PROC_AURA_SPELL_BONUS_DMG_ID,
            vec![aura_trigger_eff(ENCHANT_PROC_SPELL_ID)],
        ),
    );

    spell_store.insert(
        TRIGGERED_HEAL_ID,
        make_spell(
            TRIGGERED_HEAL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_HEAL,
                effect_base_points: 40,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        TRIGGERED_VAL_HEAL_ID,
        make_spell(
            TRIGGERED_VAL_HEAL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_HEAL,
                effect_base_points: 10,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        CAST_DAMAGE_SPELL_ID,
        make_spell(
            CAST_DAMAGE_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 50,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert(
        PERIODIC_DOT_ID,
        make_spell(
            PERIODIC_DOT_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_types::SPELL_AURA_PERIODIC_DAMAGE,
                effect_base_points: 30,
                effect_amplitude: 2000.0,
                ..Default::default()
            }],
        ),
    );
    spell_store.insert_spell_effect_aura_period_like_cpp(PERIODIC_DOT_ID, 0, 0, 2_000);
    spell_store.insert(
        ENCHANT_PROC_SPELL_ID,
        make_spell(
            ENCHANT_PROC_SPELL_ID,
            vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 85,
                ..Default::default()
            }],
        ),
    );
    let mut no_miss = [0u32; 15];
    no_miss[7] = attributes::SPELL_ATTR7_NO_ATTACK_MISS;
    for sid in [CAST_DAMAGE_SPELL_ID, ENCHANT_PROC_SPELL_ID] {
        spell_store.insert_spell_misc_attributes_for_difficulty_like_cpp(sid, 0, no_miss);
    }

    let mut proc_store = SpellProcStoreLikeCpp::default();
    let mut put_proc = |id: i32, entry: SpellProcEntryLikeCpp| {
        proc_store.proc_entries_by_spell_and_difficulty.insert(
            SpellProcKeyLikeCpp {
                spell_id: id as u32,
                difficulty: 0,
            },
            entry,
        );
    };
    put_proc(
        PROC_AURA_ICD_CHARGES_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 50.0, 2000, 2),
    );
    let mut stack_entry = proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 100.0, 0, 0);
    stack_entry.attributes_mask = PROC_ATTR_USE_STACKS_FOR_CHARGES_LIKE_CPP;
    put_proc(PROC_AURA_STACKS_ID, stack_entry);
    put_proc(
        PROC_AURA_FAIL_BURN_ICD_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 50.0, 3000, 1),
    );
    put_proc(
        PROC_AURA_WITH_VALUE_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 100.0, 0, 0),
    );
    put_proc(
        PROC_AURA_TRIGGER_DMG_ID,
        proc_entry(PROC_FLAG_TAKE_MELEE_SWING_LIKE_CPP, 100.0, 0, 0),
    );
    put_proc(
        PROC_AURA_BREAK_FEAR_ID,
        proc_entry(PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP, 100.0, 0, 0),
    );
    put_proc(
        PROC_AURA_SELF_LOOP_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 100.0, 0, 0),
    );
    put_proc(
        PROC_AURA_NO_TRIGGERED_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 100.0, 0, 0),
    );
    let mut allow_trig = proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 100.0, 0, 0);
    allow_trig.attributes_mask = PROC_ATTR_TRIGGERED_CAN_PROC_LIKE_CPP;
    put_proc(PROC_AURA_ALLOW_TRIGGERED_ID, allow_trig);
    put_proc(
        PROC_AURA_MISSING_SPELL_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 100.0, 0, 1),
    );
    put_proc(
        PROC_AURA_PERIODIC_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_PERIODIC_LIKE_CPP, 100.0, 0, 0),
    );
    put_proc(
        PROC_AURA_SPELL_BONUS_DMG_ID,
        proc_entry(PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 100.0, 0, 0),
    );

    session.catalogs.spell_catalogs.spell_store = Some(Arc::new(spell_store));
    session.catalogs.spell_catalogs.spell_proc_store = Some(Arc::new(proc_store));
    let creature_spawns = creature_spawn_catalogs(&session);
    session.spell_state.creature_spawns = Some(Arc::new(creature_spawns));

    (session, canonical, player_guid, creature_guid)
}

fn add_player_aura(
    session: &mut WorldSession,
    spell_id: i32,
    caster: ObjectGuid,
    slot: u8,
    stacks: u8,
) {
    let app = wow_entities::AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: caster,
        slot,
        duration_total: 30_000,
        duration_remaining: 30_000,
        stack_count: stacks,
        aura_flags: 0x09,
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    };
    assert!(insert_player_visible_aura_like_cpp(session, app));
}

#[tokio::test]
async fn proc_trigger_spell_chance_icd_charges_stacks_and_failure_burn_like_cpp() {
    let (mut session, _canonical, player_guid, _creature_guid) = setup_proc_session();
    let generators = s12::id_gens(&session);
    let spawns = creature_spawn_catalogs(&session);
    let t0 = Instant::now();

    add_player_aura(&mut session, PROC_AURA_ICD_CHARGES_ID, player_guid, 0, 1);
    let event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: player_guid,
        action_target_guid: player_guid,
        type_mask_actor: [PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 0],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        triggering_spell_id: Some(CAST_DAMAGE_SPELL_ID),
        ..Default::default()
    };

    // 1. Failed roll (false) does not trigger, does not drop charge, does not set ICD.
    let mut always_fail = |_chance: f32| false;
    let res0 = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &event,
        t0,
        &mut always_fail,
    )
    .await;
    assert_eq!(res0.triggered_auras, 0);
    assert!(res0.triggered_spells.is_empty());

    // 2. Successful roll at t0 fires heal (+40 HP), drops charge 2 -> 1, sets 2000ms ICD.
    let mut always_pass = |chance: f32| {
        assert!((chance - 50.0).abs() < 1e-4);
        true
    };
    let res1 = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &event,
        t0,
        &mut always_pass,
    )
    .await;
    assert_eq!(res1.triggered_spells, vec![TRIGGERED_HEAL_ID]);
    assert!(res1.expired_slots.is_empty());
    let hp_after_1 = session
        .core
        .with_owned_player_like_cpp(|p| p.unit().data().health)
        .unwrap();
    assert_eq!(hp_after_1, 540);

    // 3. Within ICD (t0 + 1000ms) -> blocked.
    let res_icd = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &event,
        t0 + Duration::from_millis(1000),
        &mut always_pass,
    )
    .await;
    assert_eq!(res_icd.triggered_auras, 0);

    // 4. After ICD (t0 + 2000ms) -> fires 2nd proc, drops charge 1 -> 0, removes aura.
    let res2 = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &event,
        t0 + Duration::from_millis(2000),
        &mut always_pass,
    )
    .await;
    assert_eq!(res2.triggered_spells, vec![TRIGGERED_HEAL_ID]);
    assert_eq!(res2.expired_slots, vec![0]);
    let still_present = session
        .core
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .contains_key(&0)
        })
        .unwrap();
    assert!(!still_present);

    // 5. PROC_ATTR_USE_STACKS_FOR_CHARGES decrements stacks (2 -> 1 -> 0 + remove).
    add_player_aura(&mut session, PROC_AURA_STACKS_ID, player_guid, 1, 2);
    let mut pass_any = |_: f32| true;
    let s1 = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &event,
        t0,
        &mut pass_any,
    )
    .await;
    assert_eq!(s1.triggered_spells, vec![TRIGGERED_HEAL_ID]);
    assert!(s1.expired_slots.is_empty());
    let stacks_left = session
        .core
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .get(&1)
                .map(|a| a.stack_count)
        })
        .flatten();
    assert_eq!(stacks_left, Some(1));

    let s2 = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &event,
        t0,
        &mut pass_any,
    )
    .await;
    assert_eq!(s2.expired_slots, vec![1]);

    // 6. SPELL_ATTR0_PROC_FAILURE_BURNS_CHARGE burns the 1 charge & removes aura on failed roll!
    add_player_aura(&mut session, PROC_AURA_FAIL_BURN_ICD_ID, player_guid, 2, 1);
    let burn_res = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &event,
        t0,
        &mut always_fail,
    )
    .await;
    assert_eq!(burn_res.triggered_auras, 0);
    assert_eq!(burn_res.expired_slots, vec![2]);
}

#[tokio::test]
async fn proc_trigger_spell_with_value_trigger_damage_and_breakable_cc_like_cpp() {
    let (mut session, canonical, player_guid, creature_guid) = setup_proc_session();
    let generators = s12::id_gens(&session);
    let spawns = creature_spawn_catalogs(&session);
    let t0 = Instant::now();
    let mut pass = |_: f32| true;

    // 1. SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE overrides base_points (10 -> 123).
    add_player_aura(&mut session, PROC_AURA_WITH_VALUE_ID, player_guid, 0, 1);
    let spell_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: player_guid,
        action_target_guid: player_guid,
        type_mask_actor: [PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 0],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        triggering_spell_id: Some(CAST_DAMAGE_SPELL_ID),
        ..Default::default()
    };
    let r = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &spell_event,
        t0,
        &mut pass,
    )
    .await;
    assert_eq!(r.triggered_spells, vec![TRIGGERED_VAL_HEAL_ID]);
    let hp_after = session
        .core
        .with_owned_player_like_cpp(|p| p.unit().data().health)
        .unwrap();
    assert_eq!(
        hp_after, 623,
        "SPELLVALUE_BASE_POINT0 must heal 123, not 10"
    );

    // 2. SPELL_AURA_PROC_TRIGGER_DAMAGE retaliates for 75 dmg & breakable Fear breaks on taken hit.
    add_player_aura(&mut session, PROC_AURA_TRIGGER_DMG_ID, player_guid, 1, 1);
    add_player_aura(&mut session, PROC_AURA_BREAK_FEAR_ID, creature_guid, 2, 1);
    sync_player_cc_unit_flags_like_cpp(&mut session);
    let feared_before = session
        .core
        .with_owned_player_like_cpp(|p| (p.unit().data().flags & UnitFlags::FLEEING.bits()) != 0)
        .unwrap();
    assert!(feared_before);

    let taken_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: creature_guid,
        action_target_guid: player_guid,
        type_mask_actor: [0, 0],
        type_mask_action_target: [
            PROC_FLAG_TAKE_MELEE_SWING_LIKE_CPP | PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP,
            0,
        ],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        damage_amount: 50,
        ..Default::default()
    };
    let r2 = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &taken_event,
        t0,
        &mut pass,
    )
    .await;
    assert_eq!(r2.triggered_damage_effects, 1);
    assert_eq!(r2.broken_cc_slots, vec![2]);

    assert_eq!(creature_health(&canonical, creature_guid), 4925);
    let feared_after = session
        .core
        .with_owned_player_like_cpp(|p| (p.unit().data().flags & UnitFlags::FLEEING.bits()) != 0)
        .unwrap();
    assert!(
        !feared_after,
        "breakable Fear must clear UnitFlags::FLEEING"
    );
}

#[tokio::test]
async fn proc_recursion_guards_and_missing_triggered_spell_like_cpp() {
    let (mut session, _canonical, player_guid, _creature_guid) = setup_proc_session();
    let generators = s12::id_gens(&session);
    let spawns = creature_spawn_catalogs(&session);
    let t0 = Instant::now();
    let mut pass = |_: f32| true;

    // 1. Self-proc guard: triggering_aura_spell_id == aura.spell_id is blocked.
    add_player_aura(&mut session, PROC_AURA_SELF_LOOP_ID, player_guid, 0, 1);
    let self_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: player_guid,
        action_target_guid: player_guid,
        type_mask_actor: [PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 0],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        triggering_spell_id: Some(CAST_DAMAGE_SPELL_ID),
        triggering_spell_triggered_by_aura_spell_id: Some(PROC_AURA_SELF_LOOP_ID),
        ..Default::default()
    };
    let r_self = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &self_event,
        t0,
        &mut pass,
    )
    .await;
    assert_eq!(r_self.triggered_auras, 0);

    // 2. Triggered-spell guard vs PROC_ATTR_TRIGGERED_CAN_PROC.
    add_player_aura(&mut session, PROC_AURA_NO_TRIGGERED_ID, player_guid, 1, 1);
    add_player_aura(
        &mut session,
        PROC_AURA_ALLOW_TRIGGERED_ID,
        player_guid,
        2,
        1,
    );
    let trig_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: player_guid,
        action_target_guid: player_guid,
        type_mask_actor: [PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 0],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        triggering_spell_id: Some(CAST_DAMAGE_SPELL_ID),
        triggering_spell_is_triggered: true,
        ..Default::default()
    };
    let r_trig = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &trig_event,
        t0,
        &mut pass,
    )
    .await;
    assert_eq!(r_trig.triggered_auras, 1);
    assert_eq!(r_trig.triggered_spells, vec![TRIGGERED_HEAL_ID]);

    // 3. Proc chain hard limit (>= 10) aborts cleanly.
    let mut chain_event = trig_event.clone();
    chain_event.triggering_spell_proc_chain_length = PROC_CHAIN_HARD_LIMIT_LIKE_CPP;
    let r_chain = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &chain_event,
        t0,
        &mut pass,
    )
    .await;
    assert_eq!(r_chain.triggered_auras, 0);

    // 4. Non-existent triggered spell does not panic and still consumes charge -> removes aura.
    add_player_aura(&mut session, PROC_AURA_MISSING_SPELL_ID, player_guid, 3, 1);
    let normal_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: player_guid,
        action_target_guid: player_guid,
        type_mask_actor: [PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 0],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        triggering_spell_id: Some(CAST_DAMAGE_SPELL_ID),
        ..Default::default()
    };
    let r_miss = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &normal_event,
        t0,
        &mut pass,
    )
    .await;
    assert!(r_miss.expired_slots.contains(&3));
}

#[tokio::test]
async fn end_to_end_spell_cast_periodic_dot_and_weapon_enchant_procs_like_cpp() {
    let (mut session, canonical, player_guid, creature_guid) = setup_proc_session();
    let generators = s12::id_gens(&session);
    let spawns = creature_spawn_catalogs(&session);

    // 1. Real spell damage execution (50 dmg) triggers PROC_AURA_SPELL_BONUS_DMG_ID (+85 dmg -> 4865).
    add_player_aura(
        &mut session,
        PROC_AURA_SPELL_BONUS_DMG_ID,
        player_guid,
        0,
        1,
    );
    let mut meta = SpellCastMetadata::default();
    meta.caster_guid_override = Some(player_guid);
    wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        CAST_DAMAGE_SPELL_ID,
        creature_guid,
        ObjectGuid::EMPTY,
        Default::default(),
        Default::default(),
        meta,
    )
    .await
    .expect("damage spell executes");
    assert_eq!(creature_health(&canonical, creature_guid), 5_000 - 50 - 85);

    // 2. Periodic DoT tick on player triggers PROC_AURA_PERIODIC_ID (+40 heal).
    let _ = remove_aura(&mut session, 0);
    add_player_aura(&mut session, PROC_AURA_PERIODIC_ID, player_guid, 0, 1);
    add_player_aura(&mut session, PERIODIC_DOT_ID, player_guid, 1, 1);
    let _ = session.core.mutate_canonical_player_like_cpp(|p| {
        p.unit_mut().set_health(500);
    });
    tick_periodic_auras_like_cpp(&mut session, 2000, generators.item.as_ref(), &spawns).await;
    let hp_after_dot_and_proc = session
        .core
        .with_owned_player_like_cpp(|p| p.unit().data().health)
        .unwrap();
    // 500 - 30 (DoT) + 40 (periodic proc heal) = 510!
    assert_eq!(hp_after_dot_and_proc, 510);

    // 3. Main-hand weapon COMBAT_SPELL enchantment procs ENCHANT_PROC_SPELL_ID (85 dmg) on swing!
    let ench_entry = SpellItemEnchantmentEntry {
        id: ENCHANT_ID,
        effect_arg: [ENCHANT_PROC_SPELL_ID as u32, 0, 0],
        effect_scaling_points: [0.0; 3],
        effect_points_min: [0; 3],
        item_visual: 0,
        flags: SpellItemEnchantmentFlags::empty(),
        required_skill_id: 0,
        required_skill_rank: 0,
        item_level: 0,
        charges: 0,
        effect: [1, 0, 0], // ITEM_ENCHANTMENT_TYPE_COMBAT_SPELL
        condition_id: 0,
        min_level: 0,
        max_level: 0,
    };
    let ench_store = SpellItemEnchantmentStore::from_entries([ench_entry]);
    session.catalogs.spell_catalogs.spell_item_enchantment_store = Some(Arc::new(ench_store));

    let mut ench_proc_store = SpellEnchantProcStoreLikeCpp::default();
    ench_proc_store.entries_by_enchant_id.insert(
        ENCHANT_ID,
        SpellEnchantProcEntryLikeCpp {
            chance: 0.0,
            procs_per_minute: 12.0,
            hit_mask: 0,
            attributes_mask: 0,
        },
    );
    session.catalogs.spell_catalogs.spell_enchant_proc_store = Some(Arc::new(ench_proc_store));

    let weapon_guid = ObjectGuid::create_item(1, 33_999);
    let _ = session.core.mutate_canonical_player_like_cpp(|player| {
        let mut weapon = Item::new(0);
        weapon.object_mut().create(weapon_guid);
        weapon.object_mut().set_entry(19019);
        weapon.set_enchantment(
            EnchantmentSlot::EnhancementPermanent,
            ENCHANT_ID as i32,
            0,
            0,
        );
        player
            .store_item_object(EQUIPMENT_SLOT_MAINHAND, &mut weapon, 1)
            .expect("equip mainhand");
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(weapon);
    });

    let pre_hp = creature_health(&canonical, creature_guid);
    let melee_event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: player_guid,
        action_target_guid: creature_guid,
        type_mask_actor: [
            PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP | PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP,
            0,
        ],
        spell_type_mask: PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: 1,
        weapon_speed_ms: Some(2500),
        ..Default::default()
    };
    let mut pass_on_ppm = |chance: f32| {
        // 2500ms * 12 PPM / 600 = 50.0%
        assert!((chance - 50.0).abs() < 1e-4);
        true
    };
    let r_ench = trigger_auras_proc_on_event_with_clock_and_roller_like_cpp(
        &mut session,
        generators.item.as_ref(),
        &spawns,
        &melee_event,
        Instant::now(),
        &mut pass_on_ppm,
    )
    .await;
    assert_eq!(r_ench.triggered_spells, vec![ENCHANT_PROC_SPELL_ID]);
    let post_hp = creature_health(&canonical, creature_guid);
    assert_eq!(pre_hp - post_hp, 85);
}
