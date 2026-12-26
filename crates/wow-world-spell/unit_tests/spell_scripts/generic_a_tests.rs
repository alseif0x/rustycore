// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `56` Shard-1 Generic `SpellScript` + `AuraScript`
//! registrations (`spell_generic.cpp:51-2030`, `AddSC_generic_spell_scripts:5364-5419`).

use std::collections::HashSet;

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::generic::{SCRIPT_NAMES_A, register_a};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

fn generic_a_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_a(&mut reg);
    reg
}

fn player_snap(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.health = health;
    snap.max_health = max_health;
    snap.level = 80;
    snap
}

fn creature_snap(entry: u32, counter: i64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.entry = entry;
    snap.is_creature = true;
    snap.health = max_health;
    snap.max_health = max_health;
    snap.level = 80;
    snap
}

fn run_spell(
    reg: &SpellScriptRegistryLikeCpp,
    store: &SpellScriptNamesStoreLikeCpp,
    hook: Sh,
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
) {
    dispatch_spell_hook_with_registry_like_cpp(reg, Some(store), hook, ctx);
}

fn run_aura(
    reg: &SpellScriptRegistryLikeCpp,
    store: &SpellScriptNamesStoreLikeCpp,
    hook: Ah,
    ctx: &mut AuraScriptCtxLikeCpp,
) {
    dispatch_aura_hook_with_registry_like_cpp(reg, Some(store), hook, ctx);
}

fn assert_cast(action: &ScriptActionLikeCpp, expected_spell: u32, expected_bp0: Option<i32>) {
    match action {
        ScriptActionLikeCpp::CastSpell { spell_id, bp, .. } => {
            assert_eq!(*spell_id, expected_spell);
            assert_eq!(bp[0], expected_bp0);
        }
        other => panic!("expected CastSpell({expected_spell}), got {other:?}"),
    }
}

#[test]
fn generic_a_registers_all_56_exact_script_names_kinds_and_args() {
    let reg = generic_a_registry();
    assert_eq!(SCRIPT_NAMES_A.len(), 56);
    assert_eq!(reg.len(), 56);

    let mut seen = HashSet::new();
    let (mut spells, mut auras, mut pairs) = (0usize, 0usize, 0usize);
    for &name in SCRIPT_NAMES_A {
        assert!(seen.insert(name), "duplicate Generic-A ScriptName: {name}");
        let (_, binding) = reg
            .get(name)
            .unwrap_or_else(|| panic!("missing Generic-A ScriptName: {name}"));
        spells += usize::from(binding.has_spell());
        auras += usize::from(binding.has_aura());
        pairs += usize::from(binding.has_spell() && binding.has_aura());
    }
    assert_eq!((spells, auras, pairs), (34, 24, 2));

    for (name, expected) in [
        (
            "spell_gen_default_count_pct_from_max_hp",
            ScriptArgsLikeCpp::I32(0),
        ),
        (
            "spell_gen_50pct_count_pct_from_max_hp",
            ScriptArgsLikeCpp::I32(50),
        ),
        (
            "spell_gen_sunreaver_disguise",
            ScriptArgsLikeCpp::SpellPair(70_973, 70_974),
        ),
        (
            "spell_gen_silver_covenant_disguise",
            ScriptArgsLikeCpp::SpellPair(70_971, 70_972),
        ),
    ] {
        assert_eq!(reg.get(name).expect(name).1.args, expected);
    }
    for pair in [
        "spell_gen_decay_over_time_fungal_decay",
        "spell_gen_decay_over_time_tail_sting",
    ] {
        let (_, b) = reg.get(pair).expect(pair);
        assert!(b.has_spell() && b.has_aura());
    }
}

#[test]
fn absorb_adaptive_warding_item_only_animal_blood_and_blood_pool() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (1_001, "spell_gen_absorb0_hitlimit1"),
        (28_764, "spell_gen_adaptive_warding"),
        (1_002, "spell_gen_allow_cast_from_item_only"),
        (46_221, "spell_gen_animal_blood"),
        (63_471, "spell_spawn_blood_pool"),
    ]);
    let mut player = player_snap(10_001, 20_000, 20_000);
    (player.x, player.y, player.z) = (12.0, 34.0, 5.0);

    let mut abs = AuraScriptCtxLikeCpp::new(1_001, 0, player.guid, player.clone());
    abs.amount = 250;
    abs.absorb_damage = 900;
    run_aura(&reg, &store, Ah::OnEffectAbsorb, &mut abs);
    assert_eq!(abs.absorbed_amount, 250);

    let mut aw = AuraScriptCtxLikeCpp::new(28_764, 0, player.guid, player.clone());
    aw.proc_spell_id = 133;
    aw.amount = 1 << 2;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut aw);
    assert!(!aw.allow_proc);

    player.active_aura_spell_ids.push(43_024);
    let mut aw_fire = AuraScriptCtxLikeCpp::new(28_764, 0, player.guid, player.clone());
    aw_fire.proc_spell_id = 133;
    aw_fire.amount = 1 << 2;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut aw_fire);
    assert!(aw_fire.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut aw_fire);
    assert_cast(&aw_fire.actions[0], 28_765, None);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut item_only = SpellScriptCtxLikeCpp::new(1_002, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut item_only);
    assert_eq!(
        item_only.custom_cast_result,
        Some(SpellCastResult::CantDoThatRightNow as u8)
    );
    item_only.custom_cast_result = None;
    item_only.cast_item_entry = Some(12_345);
    run_spell(&reg, &store, Sh::CheckCast, &mut item_only);
    assert!(item_only.custom_cast_result.is_none());

    let mut blood = AuraScriptCtxLikeCpp::new(46_221, 0, player.guid, player.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut blood);
    assert_cast(&blood.actions[0], 63_471, None);

    let mut pool = SpellScriptCtxLikeCpp::new(63_471, player, None, &mut st);
    pool.state.flag_bits = 1;
    pool.state.f32_slots[0] = 8.5;
    run_spell(&reg, &store, Sh::DestinationTargetSelect, &mut pool);
    assert_eq!(pool.hit_dest, Some((12.0, 34.0, 8.5)));
}

#[test]
fn arena_drink_fear_av_presence_bandage_mercenary_and_blood_reserve() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (57_073, "spell_gen_arena_drink"),
        (28_313, "spell_gen_aura_of_fear"),
        (22_588, "spell_gen_av_drekthar_presence"),
        (45_544, "spell_gen_bandage"),
        (193_970, "spell_gen_battleground_mercenary_shapeshift"),
        (64_568, "spell_gen_blood_reserve"),
    ]);
    let mut player = player_snap(10_010, 6_000, 20_000);
    player.map_id = 559;
    player.race_id = 1;
    player.class_id = 2;
    let pguid = player.guid;

    let mut drink = AuraScriptCtxLikeCpp::new(57_073, 1, pguid, player.clone());
    drink.is_periodic = true;
    drink.amount = 300;
    for (expected, periodic) in [(0, true), (500, true), (400, true), (300, false)] {
        drink.actions.clear();
        run_aura(&reg, &store, Ah::OnEffectUpdatePeriodic, &mut drink);
        assert!(matches!(
            drink.actions.as_slice(),
            [ScriptActionLikeCpp::ChangeAuraEffectAmount { new_amount, .. }]
                if *new_amount == expected
        ));
        assert_eq!(drink.is_periodic, periodic);
    }
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut drink);

    let mut fear = AuraScriptCtxLikeCpp::new(28_313, 0, pguid, player.clone());
    fear.amount = 100;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut fear);
    assert_cast(&fear.actions[0], 28_314, None);

    let drek = creature_snap(11_946, 10_010, 50_000);
    let mut av = AuraScriptCtxLikeCpp::new(22_588, 0, drek.guid, drek);
    run_aura(&reg, &store, Ah::DoCheckAreaTarget, &mut av);
    assert!(av.allow_proc && !av.prevent_default_action);

    let mut target = player_snap(10_011, 10_000, 20_000);
    target.active_aura_spell_ids.push(11_196);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut band = SpellScriptCtxLikeCpp::new(45_544, player.clone(), Some(target), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut band);
    assert_eq!(
        band.custom_cast_result,
        Some(SpellCastResult::TargetAurastate as u8)
    );

    let mut merc = AuraScriptCtxLikeCpp::new(193_970, 0, pguid, player.clone());
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut merc);
    let mst = get_aura_script_state_like_cpp(pguid, 193_970, pguid).expect("merc state");
    assert_eq!((mst.i32_slots[0], mst.i32_slots[1]), (10, 55_265));
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut merc);

    let mut br = AuraScriptCtxLikeCpp::new(64_568, 0, pguid, player);
    br.amount = 18_000;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut br);
    assert!(br.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut br);
    assert_cast(&br.actions[0], 64_569, Some(18_000));
    cleanup_all_aura_states_for_unit_like_cpp(pguid);
}

#[test]
fn bonked_break_shield_necrolyte_cannibalize_chains_and_chaos_blast() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (62_991, "spell_gen_bonked"),
        (62_575, "spell_gen_break_shield"),
        (62_626, "spell_gen_tournament_counterattack"),
        (48_750, "spell_gen_burning_depths_necrolyte_image"),
        (20_577, "spell_gen_cannibalize"),
        (66_020, "spell_gen_chains_of_ice"),
        (37_674, "spell_gen_chaos_blast"),
    ]);
    let caster = player_snap(10_020, 20_000, 20_000);
    let mut target = player_snap(10_021, 20_000, 20_000);
    target
        .active_aura_spell_ids
        .extend([62_991, 62_972, 62_552]);
    target.active_aura_stacks.push((62_991, 3));
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut bonk =
        SpellScriptCtxLikeCpp::new(62_991, caster.clone(), Some(target.clone()), &mut st);
    bonk.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bonk);
    assert_eq!(bonk.actions.len(), 3);
    assert_cast(&bonk.actions[0], 62_994, None);

    let mut brk0 =
        SpellScriptCtxLikeCpp::new(62_575, caster.clone(), Some(target.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut brk0);
    assert_cast(&brk0.actions[0], 62_626, None);

    let mut brk1 =
        SpellScriptCtxLikeCpp::new(62_626, caster.clone(), Some(target.clone()), &mut st);
    brk1.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut brk1);
    assert!(matches!(
        brk1.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 62_552,
            delta: -1,
            ..
        }]
    ));

    let mut necro = AuraScriptCtxLikeCpp::new(48_750, 0, caster.guid, target.clone());
    necro.amount = 48_748;
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut necro);
    assert_cast(&necro.actions[0], 48_748, None);

    let mut cann_st = SpellCastScriptStateLikeCpp::default();
    let mut cann = SpellScriptCtxLikeCpp::new(20_577, caster.clone(), None, &mut cann_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut cann);
    assert_eq!(
        cann.custom_cast_result,
        Some(SpellCastResult::NoEdibleCorpses as u8)
    );
    cann.custom_cast_result = None;
    cann.state.flag_bits = 1;
    run_spell(&reg, &store, Sh::CheckCast, &mut cann);
    assert!(cann.custom_cast_result.is_none());
    run_spell(&reg, &store, Sh::EffectHit, &mut cann);
    assert_cast(&cann.actions[0], 20_578, None);

    let mut coi = AuraScriptCtxLikeCpp::new(66_020, 1, caster.guid, target.clone());
    coi.amount = 10;
    run_aura(&reg, &store, Ah::OnEffectUpdatePeriodic, &mut coi);
    assert!(matches!(
        coi.actions.as_slice(),
        [ScriptActionLikeCpp::ChangeAuraEffectAmount {
            new_amount: -85,
            ..
        }]
    ));
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut coi);

    let mut cb = SpellScriptCtxLikeCpp::new(37_674, caster, Some(target), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut cb);
    assert_cast(&cb.actions[0], 37_675, Some(100));
}

#[test]
fn clear_all_clone_and_consumption_behavior() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (28_471, "spell_clear_all"),
        (57_528, "spell_gen_clone"),
        (41_055, "spell_gen_clone_weapon"),
        (41_054, "spell_gen_clone_weapon_aura"),
        (28_865, "spell_gen_consumption"),
    ]);
    let mut caster = player_snap(10_030, 20_000, 20_000);
    caster.active_aura_spell_ids.extend([100, 200]);
    let target = player_snap(10_031, 40_000, 40_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut clr = SpellScriptCtxLikeCpp::new(28_471, caster.clone(), Some(target.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut clr);
    assert_eq!(clr.actions.len(), 2);

    let mut cln = SpellScriptCtxLikeCpp::new(57_528, caster.clone(), Some(target.clone()), &mut st);
    cln.effect_index = 1;
    cln.effect_value = 45_204;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut cln);
    assert!(cln.prevent_default_effect);
    assert!(matches!(
        cln.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster: c,
            target: t,
            spell_id: 45_204,
            ..
        }] if *c == target.guid && *t == caster.guid
    ));

    let mut cwp = SpellScriptCtxLikeCpp::new(41_055, caster.clone(), Some(target.clone()), &mut st);
    cwp.effect_value = 41_054;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut cwp);
    assert_cast(&cwp.actions[0], 41_054, None);

    let mut cw_aura = AuraScriptCtxLikeCpp::new(41_054, 0, caster.guid, target.clone());
    cw_aura.amount = 49_623;
    run_aura(&reg, &store, Ah::OnEffectApply, &mut cw_aura);
    let cw_st = get_aura_script_state_like_cpp(target.guid, 41_054, caster.guid).expect("cw");
    assert_eq!((cw_st.i32_slots[0], cw_st.i32_slots[2]), (0, 49_623));
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut cw_aura);

    let mut cons = SpellScriptCtxLikeCpp::new(28_865, caster, Some(target), &mut st);
    cons.effect_value = 4_200;
    run_spell(&reg, &store, Sh::CalcDamage, &mut cons);
    assert_eq!(cons.hit_damage, 4_200);
}

#[test]
fn count_pct_lance_dalaran_disguise_and_decay_over_time_pairs() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (1_010, "spell_gen_default_count_pct_from_max_hp"),
        (1_011, "spell_gen_50pct_count_pct_from_max_hp"),
        (63_845, "spell_gen_create_lance"),
        (69_672, "spell_gen_sunreaver_disguise"),
        (69_673, "spell_gen_silver_covenant_disguise"),
        (32_065, "spell_gen_decay_over_time_fungal_decay"),
        (36_659, "spell_gen_decay_over_time_tail_sting"),
    ]);
    let caster = player_snap(10_035, 20_000, 20_000);
    let mut target = player_snap(10_036, 40_000, 40_000);
    target.team_is_horde = true;
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut p0 = SpellScriptCtxLikeCpp::new(1_010, caster.clone(), Some(target.clone()), &mut st);
    p0.hit_damage = 25;
    run_spell(&reg, &store, Sh::OnHit, &mut p0);
    assert_eq!(p0.hit_damage, 10_000);

    let mut p50 = SpellScriptCtxLikeCpp::new(1_011, caster.clone(), Some(target.clone()), &mut st);
    run_spell(&reg, &store, Sh::OnHit, &mut p50);
    assert_eq!(p50.hit_damage, 20_000);

    let mut lance =
        SpellScriptCtxLikeCpp::new(63_845, caster.clone(), Some(target.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut lance);
    assert_cast(&lance.actions[0], 63_919, None);

    let mut sun = SpellScriptCtxLikeCpp::new(69_672, caster.clone(), Some(target.clone()), &mut st);
    sun.state.flag_bits = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sun);
    assert_cast(&sun.actions[0], 70_973, None);

    let mut sc_st = SpellCastScriptStateLikeCpp::default();
    let mut sc =
        SpellScriptCtxLikeCpp::new(69_673, caster.clone(), Some(target.clone()), &mut sc_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sc);
    assert_cast(&sc.actions[0], 70_972, None);

    let mut fd_s =
        SpellScriptCtxLikeCpp::new(32_065, caster.clone(), Some(target.clone()), &mut sc_st);
    run_spell(&reg, &store, Sh::AfterHit, &mut fd_s);
    assert!(matches!(
        fd_s.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack { delta: 8, .. }]
    ));

    let mut fd_a = AuraScriptCtxLikeCpp::new(32_065, 0, caster.guid, target.clone());
    (fd_a.duration_ms, fd_a.max_duration_ms) = (5_000, 5_000);
    run_aura(&reg, &store, Ah::OnEffectApply, &mut fd_a);
    assert_eq!((fd_a.duration_ms, fd_a.max_duration_ms), (12_600, 12_600));

    let mut ts_a = AuraScriptCtxLikeCpp::new(36_659, 0, caster.guid, target);
    ts_a.proc_spell_id = 36_659;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut ts_a);
    assert!(ts_a.allow_proc);
    run_aura(&reg, &store, Ah::OnProc, &mut ts_a);
    assert!(matches!(
        ts_a.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack { delta: -1, .. }]
    ));
}

#[test]
fn defend_despawn_divine_storm_knockback_and_ethereal_family() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (62_552, "spell_gen_defend"),
        (1_020, "spell_gen_despawn_aura"),
        (1_021, "spell_gen_despawn_self"),
        (1_022, "spell_gen_despawn_target"),
        (70_769, "spell_gen_divine_storm_cd_reset"),
        (61_698, "spell_gen_ds_flush_knockback"),
        (50_051, "spell_ethereal_pet_aura"),
        (50_052, "spell_ethereal_pet_onsummon"),
        (50_055, "spell_ethereal_pet_aura_remove"),
        (50_101, "spell_steal_essence_visual"),
    ]);
    let mut player = player_snap(10_040, 20_000, 20_000);
    let mob = creature_snap(27_914, 10_040, 10_000);
    let mut spout = creature_snap(32_000, 10_041, 10_000);
    spout.x = 10.0;
    player.pet_guid = Some(mob.guid);

    let mut def = AuraScriptCtxLikeCpp::new(62_552, 0, player.guid, player.clone());
    def.stack_amount = 2;
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut def);
    assert_cast(&def.actions[3], 63_131, None);

    let mut desp_a = AuraScriptCtxLikeCpp::new(1_020, 0, mob.guid, mob.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut desp_a);
    assert!(
        get_aura_script_state_like_cpp(mob.guid, 1_020, mob.guid)
            .is_some_and(|st| st.flag_bits == 1)
    );
    cleanup_all_aura_states_for_unit_like_cpp(mob.guid);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut dself = SpellScriptCtxLikeCpp::new(1_021, mob.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dself);
    assert_eq!(dself.state.guid_slot, Some(mob.guid));

    let mut st2 = SpellCastScriptStateLikeCpp::default();
    let mut dtgt = SpellScriptCtxLikeCpp::new(1_022, player.clone(), Some(mob.clone()), &mut st2);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dtgt);
    assert_eq!(dtgt.state.guid_slot, Some(mob.guid));

    let mut ds = SpellScriptCtxLikeCpp::new(70_769, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ds);
    assert!(matches!(
        ds.actions.as_slice(),
        [ScriptActionLikeCpp::ResetCooldown {
            spell_id: 53_385,
            ..
        }]
    ));

    let mut kb = SpellScriptCtxLikeCpp::new(61_698, player.clone(), Some(spout), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut kb);
    assert!(matches!(
        kb.actions.as_slice(),
        [ScriptActionLikeCpp::KnockbackOrJump {
            horizontal_speed,
            dest: None,
            ..
        }] if (*horizontal_speed - 50.0).abs() < 1e-3
    ));

    let mut eth = AuraScriptCtxLikeCpp::new(50_051, 0, player.guid, player.clone());
    eth.target = Some(mob.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut eth);
    assert_cast(&eth.actions[0], 50_101, None);

    let mut on_s = SpellScriptCtxLikeCpp::new(50_052, mob.clone(), Some(player.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut on_s);
    assert_cast(&on_s.actions[0], 50_051, None);

    let mut rem = SpellScriptCtxLikeCpp::new(50_055, mob.clone(), Some(player.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rem);
    assert!(matches!(
        rem.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 50_055,
            ..
        }]
    ));

    let mut vis = AuraScriptCtxLikeCpp::new(50_101, 0, mob.guid, player.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut vis);
    assert_cast(&vis.actions[0], 50_063, None);
    cleanup_all_aura_states_for_unit_like_cpp(player.guid);
}

#[test]
fn feast_feign_death_furious_rage_gold_and_fishing() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (66_477, "spell_gen_feast"),
        (53_840, "spell_gen_feign_death_all_flags"),
        (53_841, "spell_gen_feign_death_all_flags_uninteractible"),
        (35_357, "spell_gen_feign_death_no_dyn_flag"),
        (58_951, "spell_gen_feign_death_no_prevent_emotes"),
        (35_491, "spell_gen_furious_rage"),
        (46_642, "spell_gen_5000_gold"),
        (131_474, "spell_gen_fishing"),
    ]);
    let player = player_snap(10_050, 20_000, 25_000);
    let mob = creature_snap(12_345, 10_050, 50_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut feast =
        SpellScriptCtxLikeCpp::new(66_477, player.clone(), Some(player.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut feast);
    assert_eq!(feast.actions.len(), 3);
    assert_cast(&feast.actions[0], 66_622, None);
    assert_cast(&feast.actions[1], 66_041, None);
    assert_cast(&feast.actions[2], 66_478, None);

    for (spell_id, expected_bits) in [
        (53_840, 0b10_0111),
        (53_841, 0b11_1111),
        (35_357, 0b10_0110),
        (58_951, 0b10_0011),
    ] {
        let mut fd = AuraScriptCtxLikeCpp::new(spell_id, 0, mob.guid, mob.clone());
        run_aura(&reg, &store, Ah::OnEffectApply, &mut fd);
        assert_eq!(
            get_aura_script_state_like_cpp(mob.guid, spell_id, mob.guid)
                .expect("fd")
                .flag_bits,
            expected_bits
        );
        run_aura(&reg, &store, Ah::OnEffectRemove, &mut fd);
    }

    let mut rage = AuraScriptCtxLikeCpp::new(35_491, 0, mob.guid, mob);
    rage.remove_mode = 3;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut rage);
    assert!(rage.actions.is_empty());
    rage.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut rage);
    assert_cast(&rage.actions[0], 35_492, None);

    let mut gold =
        SpellScriptCtxLikeCpp::new(46_642, player.clone(), Some(player.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut gold);
    assert_eq!(gold.state.i32_slots[0], 50_000_000);

    let mut f_st = SpellCastScriptStateLikeCpp::default();
    let mut no_pole = SpellScriptCtxLikeCpp::new(131_474, player.clone(), None, &mut f_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut no_pole);
    assert_cast(&no_pole.actions[0], 131_476, None);
    f_st.flag_bits = 1;
    let mut with_pole = SpellScriptCtxLikeCpp::new(131_474, player, None, &mut f_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut with_pole);
    assert_cast(&with_pole.actions[0], 131_490, None);
}

#[test]
fn transporters_gift_of_naaru_and_mount_check() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (23_442, "spell_gen_gadgetzan_transporter_backfire"),
        (28_880, "spell_gen_gift_of_naaru"),
        (23_440, "spell_gen_gnomish_transporter"),
        (69_641, "spell_gen_gryphon_wyvern_mount_check"),
    ]);
    let player = player_snap(10_060, 20_000, 25_000);
    let mob = creature_snap(12_346, 10_060, 50_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut gad = SpellScriptCtxLikeCpp::new(23_442, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut gad);
    assert!(matches!(
        gad.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 23_444 | 23_445 | 36_902,
            triggered_flags,
            ..
        }] if *triggered_flags == TRIGGERED_FULL_MASK_LIKE_CPP
    ));

    let mut naaru = AuraScriptCtxLikeCpp::new(28_880, 0, player.guid, player.clone());
    (naaru.max_duration_ms, naaru.amplitude_ms) = (15_000, 3_000);
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut naaru);
    assert_eq!(naaru.amount, 1_000);

    let mut gnome = SpellScriptCtxLikeCpp::new(23_440, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut gnome);
    assert!(matches!(
        gnome.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 23_441 | 23_446,
            ..
        }]
    ));

    let mut owner = player;
    owner.shapeshift_form = 29;
    let mut pet = AuraScriptCtxLikeCpp::new(69_641, 0, mob.guid, mob.clone());
    pet.target = Some(owner);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut pet);
    assert_eq!(
        get_aura_script_state_like_cpp(mob.guid, 69_641, mob.guid)
            .expect("mount")
            .flag_bits,
        1
    );
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut pet);
}

#[test]
fn hate_reduction_spells_apply_expected_threat_deltas() {
    let reg = generic_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (9_204, "spell_gen_hate_to_zero"),
        (63_984, "spell_gen_hate_to_zero_caster_target"),
        (19_707, "spell_gen_hate_to_50"),
        (26_886, "spell_gen_hate_to_75"),
    ]);
    let player = player_snap(10_065, 20_000, 25_000);
    let mob = creature_snap(12_347, 10_065, 50_000);
    let cases = [
        (9_204, true, -1_000.0_f32),
        (63_984, false, -1_000.0_f32),
        (19_707, true, -500.0_f32),
        (26_886, true, -250.0_f32),
    ];
    for (sid, mob_casts, exp_delta) in cases {
        let (c_snap, t_snap) = if mob_casts {
            (mob.clone(), player.clone())
        } else {
            (player.clone(), mob.clone())
        };
        let mut hst = SpellCastScriptStateLikeCpp {
            f32_slots: [1_000.0, 0.0],
            ..SpellCastScriptStateLikeCpp::default()
        };
        let mut hctx = SpellScriptCtxLikeCpp::new(sid, c_snap, Some(t_snap), &mut hst);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut hctx);
        assert!(matches!(
            hctx.actions.as_slice(),
            [ScriptActionLikeCpp::AddThreat {
                creature,
                target,
                amount,
            }] if *creature == mob.guid
                && *target == player.guid
                && (*amount - exp_delta).abs() < 1e-3
        ));
    }
}
