// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 44 Mage `SpellScript` + `AuraScript` registrations
//! across 47 C++ classes (`spell_mage.cpp`).

use std::collections::HashSet;

use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::classes::mage;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, DelayedScriptEventLikeCpp,
    ScriptActionLikeCpp, SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh,
    SpellScriptCtxLikeCpp, SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

fn mage_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    mage::register(&mut reg);
    reg
}

fn mage_player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = 8;
    snap.health = health;
    snap.max_health = max_health;
    snap.spell_power = 500;
    snap
}

fn creature_snap(
    entry: u32,
    counter: i64,
    health: u64,
    max_health: u64,
) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.entry = entry;
    snap.is_creature = true;
    snap.health = health;
    snap.max_health = max_health;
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

fn assert_cast_bp(
    action: &ScriptActionLikeCpp,
    expected_spell: u32,
    expected_bp: [Option<i32>; 3],
) {
    match action {
        ScriptActionLikeCpp::CastSpell { spell_id, bp, .. } => {
            assert_eq!(*spell_id, expected_spell);
            assert_eq!(*bp, expected_bp);
        }
        other => panic!("expected CastSpell({expected_spell}), got {other:?}"),
    }
}

fn assert_remove_aura(action: &ScriptActionLikeCpp, expected_spell: u32, expected_mode: u8) {
    match action {
        ScriptActionLikeCpp::RemoveAura {
            spell_id,
            remove_mode,
            ..
        } => {
            assert_eq!(*spell_id, expected_spell);
            assert_eq!(*remove_mode, expected_mode);
        }
        other => panic!("expected RemoveAura({expected_spell}), got {other:?}"),
    }
}

#[test]
fn mage_registers_all_44_exact_script_names_and_three_pairs() {
    let reg = mage_registry();
    assert_eq!(mage::SCRIPT_NAMES.len(), 44);
    assert_eq!(reg.len(), 44);

    let mut seen = HashSet::new();
    for &name in mage::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate Mage ScriptName: {name}");
        assert!(reg.contains(name), "missing Mage ScriptName: {name}");
    }

    for pair_name in [
        "spell_mage_cauterize",
        "spell_mage_ray_of_frost",
        "spell_mage_ring_of_frost_freeze",
    ] {
        let (_, binding) = reg
            .get(pair_name)
            .unwrap_or_else(|| panic!("missing pair script: {pair_name}"));
        assert!(binding.has_spell(), "{pair_name} missing SpellScript");
        assert!(binding.has_aura(), "{pair_name} missing AuraScript");
    }
}

#[test]
fn alter_time_aura_and_active_restore_health_pos_and_blink_charges() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (110_909, "spell_mage_alter_time_aura"),
        (127_140, "spell_mage_alter_time_active"),
    ]);
    let mut caster = mage_player(801, 20_000, 30_000);
    caster.x = 10.0;
    caster.y = 20.0;
    caster.z = 5.0;
    caster.o = 1.5;
    caster.active_aura_spell_ids.push(342_249);

    let mut apply_ctx = AuraScriptCtxLikeCpp::new(110_909, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut apply_ctx);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut active_ctx = SpellScriptCtxLikeCpp::new(127_140, caster.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHit, &mut active_ctx);
    assert_eq!(active_ctx.actions.len(), 2);
    assert_remove_aura(&active_ctx.actions[0], 110_909, 5);
    assert_remove_aura(&active_ctx.actions[1], 342_246, 5);

    caster.health = 8_000;
    caster.x = 40.0;
    let mut rem_ctx = AuraScriptCtxLikeCpp::new(110_909, 0, ObjectGuid::EMPTY, caster.clone());
    rem_ctx.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut rem_ctx);
    assert_eq!(rem_ctx.actions.len(), 4);
    assert!(matches!(
        rem_ctx.actions[0],
        ScriptActionLikeCpp::ModifyHealth { delta: 12_000, .. }
    ));
    assert!(matches!(
        rem_ctx.actions[1],
        ScriptActionLikeCpp::Teleport { x, y, z, .. }
            if (x - 10.0).abs() < 1e-4 && (y - 20.0).abs() < 1e-4 && (z - 5.0).abs() < 1e-4
    ));
    assert!(matches!(
        rem_ctx.actions[2],
        ScriptActionLikeCpp::ResetCooldown { spell_id: 1953, .. }
    ));
    assert_cast_bp(&rem_ctx.actions[3], 347_402, [None; 3]);
    assert!(get_aura_script_state_like_cpp(caster.guid, 110_909, caster.guid).is_none());

    // Distance > 100 yards must not restore.
    let mut far_apply = AuraScriptCtxLikeCpp::new(110_909, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut far_apply);
    caster.x = 300.0;
    let mut far_rem = AuraScriptCtxLikeCpp::new(110_909, 0, caster.guid, caster.clone());
    far_rem.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut far_rem);
    assert!(far_rem.actions.is_empty());
    cleanup_all_aura_states_for_unit_like_cpp(caster.guid);
}

#[test]
fn arcane_barrage_charge_clear_explosion_blazing_and_blizzard() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (44_425, "spell_mage_arcane_barrage"),
        (195_302, "spell_mage_arcane_charge_clear"),
        (1449, "spell_mage_arcane_explosion"),
        (235_313, "spell_mage_blazing_barrier"),
        (190_357, "spell_mage_blizzard_damage"),
    ]);
    let mut caster = mage_player(802, 25_000, 25_000);
    let primary = creature_snap(31_146, 801, 50_000, 50_000);
    let secondary = creature_snap(31_146, 802, 50_000, 50_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut launch =
        SpellScriptCtxLikeCpp::new(44_425, caster.clone(), Some(primary.clone()), &mut st);
    launch.effect_index = 1;
    launch.effect_value = 40;
    run_spell(&reg, &store, Sh::EffectLaunchTarget, &mut launch);

    let mut hit_primary =
        SpellScriptCtxLikeCpp::new(44_425, caster.clone(), Some(primary.clone()), &mut st);
    hit_primary.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut hit_primary);
    assert_eq!(hit_primary.hit_damage, 1_000);

    let mut hit_secondary =
        SpellScriptCtxLikeCpp::new(44_425, caster.clone(), Some(secondary.clone()), &mut st);
    hit_secondary.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut hit_secondary);
    assert_eq!(hit_secondary.hit_damage, 400);

    let mut clear_st = SpellCastScriptStateLikeCpp::default();
    let mut clear_ctx =
        SpellScriptCtxLikeCpp::new(195_302, caster.clone(), Some(caster.clone()), &mut clear_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut clear_ctx);
    assert_remove_aura(&clear_ctx.actions[0], 36_032, 1);

    let mut ae_st = SpellCastScriptStateLikeCpp::default();
    let mut ae_denied = SpellScriptCtxLikeCpp::new(1449, caster.clone(), None, &mut ae_st);
    ae_denied.target_list = vec![primary.guid];
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ae_denied);
    assert!(ae_denied.prevent_default_effect);

    caster.active_aura_spell_ids.extend([137_021, 281_482]);
    ae_st.i32_slots[0] = 100;
    let mut ae_ok = SpellScriptCtxLikeCpp::new(1449, caster.clone(), None, &mut ae_st);
    ae_ok.target_list = vec![primary.guid, secondary.guid, caster.guid];
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ae_ok);
    assert!(!ae_ok.prevent_default_effect);
    ae_ok.effect_index = 2;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ae_ok);
    assert!(!ae_ok.prevent_default_effect);

    let mut barrier = AuraScriptCtxLikeCpp::new(235_313, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut barrier);
    assert!(!barrier.can_be_recalculated);
    assert_eq!(barrier.amount, 3_500);
    barrier.effect_index = 1;
    barrier.target = Some(primary.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut barrier);
    assert!(barrier.prevent_default_action);
    assert_cast_bp(&barrier.actions[0], 235_314, [None; 3]);

    let mut bliz = SpellScriptCtxLikeCpp::new(190_357, caster, Some(primary), &mut clear_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bliz);
    assert!(matches!(
        bliz.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 12_486,
            triggered_flags: 0x0000_0020,
            ..
        }]
    ));
}

#[test]
fn burning_determination_cauterize_and_cold_snap() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (198_063, "spell_mage_burning_determination"),
        (86_949, "spell_mage_cauterize"),
        (235_219, "spell_mage_cold_snap"),
    ]);
    let caster = mage_player(803, 5_000, 20_000);

    let mut bd = AuraScriptCtxLikeCpp::new(198_063, 0, caster.guid, caster.clone());
    bd.proc_spell_id = 2139;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut bd);
    assert!(bd.allow_proc);
    bd.proc_spell_id = 133;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut bd);
    assert!(!bd.allow_proc);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut caut_spell = SpellScriptCtxLikeCpp::new(86_949, caster.clone(), None, &mut st);
    caut_spell.effect_index = 2;
    run_spell(&reg, &store, Sh::EffectLaunch, &mut caut_spell);
    assert!(caut_spell.prevent_default_effect);

    let mut caut_aura = AuraScriptCtxLikeCpp::new(86_949, 0, caster.guid, caster.clone());
    caut_aura.absorb_damage = 6_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorb, &mut caut_aura);
    assert_eq!(caut_aura.absorbed_amount, 6_000);
    assert_eq!(caut_aura.actions.len(), 4);
    assert!(matches!(
        caut_aura.actions[0],
        ScriptActionLikeCpp::ModifyHealth { delta: 2_000, .. }
    ));
    assert_cast_bp(&caut_aura.actions[1], 194_329, [None; 3]);
    assert_cast_bp(&caut_aura.actions[2], 87_023, [None; 3]);
    assert_cast_bp(&caut_aura.actions[3], 87_024, [None; 3]);

    let mut caut_overkill = AuraScriptCtxLikeCpp::new(86_949, 0, caster.guid, caster.clone());
    caut_overkill.absorb_damage = 45_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorb, &mut caut_overkill);
    assert!(caut_overkill.prevent_default_action);

    let mut cold_snap = SpellScriptCtxLikeCpp::new(235_219, caster, None, &mut st);
    run_spell(&reg, &store, Sh::EffectHit, &mut cold_snap);
    assert_eq!(cold_snap.actions.len(), 4);
}

#[test]
fn comet_storm_cone_of_cold_conjure_and_ethereal_blink() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (153_595, "spell_mage_comet_storm"),
        (228_601, "spell_mage_comet_storm_damage"),
        (120, "spell_mage_cone_of_cold"),
        (190_336, "spell_mage_conjure_refreshment"),
        (410_939, "spell_mage_ethereal_blink"),
        (410_941, "spell_mage_ethereal_blink_triggered"),
    ]);
    let mut caster = mage_player(804, 25_000, 25_000);
    caster.active_aura_spell_ids.push(410_939);
    let target = creature_snap(31_146, 804, 40_000, 40_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut comet = SpellScriptCtxLikeCpp::new(153_595, caster.clone(), None, &mut st);
    comet.hit_dest = Some((1.0, 2.0, 3.0));
    run_spell(&reg, &store, Sh::EffectHit, &mut comet);
    assert!(matches!(
        comet.actions.as_slice(),
        [ScriptActionLikeCpp::ScheduleDelayedEvent {
            delay_ms: 100..=275,
            event: DelayedScriptEventLikeCpp::CometStorm {
                remaining_comets: 7,
                spell_id: 228_601,
                ..
            },
            ..
        }]
    ));

    let mut comet_dmg = SpellScriptCtxLikeCpp::new(228_601, caster.clone(), None, &mut st);
    comet_dmg.hit_dest = Some((1.0, 2.0, 3.0));
    run_spell(&reg, &store, Sh::EffectHit, &mut comet_dmg);
    assert_cast_bp(&comet_dmg.actions[0], 153_596, [None; 3]);

    let mut coc = SpellScriptCtxLikeCpp::new(120, caster.clone(), Some(target.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut coc);
    assert_cast_bp(&coc.actions[0], 212_792, [None; 3]);

    let mut conj_solo = SpellScriptCtxLikeCpp::new(190_336, caster.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut conj_solo);
    assert_cast_bp(&conj_solo.actions[0], 116_136, [None; 3]);
    let mut grp_st = SpellCastScriptStateLikeCpp {
        flag_bits: mage::CONJURE_REFRESHMENT_IN_GROUP_FLAG,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut conj_grp = SpellScriptCtxLikeCpp::new(190_336, caster.clone(), None, &mut grp_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut conj_grp);
    assert_cast_bp(&conj_grp.actions[0], 167_145, [None; 3]);

    let mut eb_proc = AuraScriptCtxLikeCpp::new(410_939, 1, caster.guid, caster.clone());
    eb_proc.target = Some(target.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut eb_proc);
    assert_cast_bp(&eb_proc.actions[0], 410_941, [None; 3]);

    let mut eb_trig = SpellScriptCtxLikeCpp::new(410_941, caster.clone(), Some(target), &mut st);
    eb_trig.expl_dest = Some((15.0, 0.0, 0.0));
    eb_trig.target_list = vec![caster.guid; 8];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut eb_trig);
    assert_eq!(eb_trig.actions.len(), 2);
    eb_trig.actions.clear();
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut eb_trig);
    assert_cast_bp(&eb_trig.actions[0], 31_589, [Some(-50), None, None]);
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut eb_proc);
    cleanup_all_aura_states_for_unit_like_cpp(caster.guid);
}

#[test]
fn feel_the_burn_fingers_firestarter_flame_on_and_flurry() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (383_395, "spell_mage_feel_the_burn"),
        (112_965, "spell_mage_fingers_of_frost"),
        (133, "spell_mage_firestarter"),
        (321_712, "spell_mage_firestarter_dots"),
        (205_029, "spell_mage_flame_on"),
        (44_614, "spell_mage_flurry"),
        (228_354, "spell_mage_flurry_damage"),
    ]);
    let mut caster = mage_player(805, 25_000, 25_000);
    caster.active_aura_spell_ids.extend([383_391, 205_026]);
    let high_hp = creature_snap(31_146, 805, 95_000, 100_000);
    let low_hp = creature_snap(31_146, 806, 50_000, 100_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut ftb = AuraScriptCtxLikeCpp::new(383_395, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut ftb);
    assert!(!ftb.can_be_recalculated);
    assert_eq!(ftb.amount, 2);

    let mut fof = AuraScriptCtxLikeCpp::new(112_965, 0, caster.guid, caster.clone());
    fof.amount = 100;
    fof.proc_spell_id = 116;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut fof);
    assert!(fof.allow_proc);
    run_aura(&reg, &store, Ah::AfterEffectProc, &mut fof);
    assert_cast_bp(&fof.actions[0], 44_544, [None; 3]);
    fof.effect_index = 1;
    fof.proc_spell_id = 84_721;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut fof);
    assert!(fof.allow_proc);
    fof.proc_spell_id = 116;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut fof);
    assert!(!fof.allow_proc);

    let mut fire_high =
        SpellScriptCtxLikeCpp::new(133, caster.clone(), Some(high_hp.clone()), &mut st);
    run_spell(&reg, &store, Sh::CalcCritChance, &mut fire_high);
    assert!((fire_high.crit_chance_mod - 100.0).abs() < 1e-4);
    let mut fire_low = SpellScriptCtxLikeCpp::new(133, caster.clone(), Some(low_hp), &mut st);
    run_spell(&reg, &store, Sh::CalcCritChance, &mut fire_low);
    assert!(fire_low.crit_chance_mod.abs() < 1e-4);

    let mut fire_dot = AuraScriptCtxLikeCpp::new(321_712, 0, caster.guid, high_hp.clone());
    fire_dot.target = Some(caster.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcCritChance, &mut fire_dot);
    assert!((fire_dot.crit_chance_mod - 100.0).abs() < 1e-4);

    let mut flame_on = AuraScriptCtxLikeCpp::new(205_029, 1, caster.guid, caster.clone());
    flame_on.amount = 2;
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut flame_on);
    assert_eq!(flame_on.amount, -16);

    let mut flurry =
        SpellScriptCtxLikeCpp::new(44_614, caster.clone(), Some(high_hp.clone()), &mut st);
    flurry.effect_value = 3;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut flurry);
    assert!(matches!(
        flurry.actions.as_slice(),
        [ScriptActionLikeCpp::ScheduleDelayedEvent {
            delay_ms: 300..=400,
            event: DelayedScriptEventLikeCpp::Flurry {
                remaining_bolts: 2,
                spell_id: 228_596,
                ..
            },
            ..
        }]
    ));

    let mut flurry_dmg = SpellScriptCtxLikeCpp::new(228_354, caster, Some(high_hp), &mut st);
    flurry_dmg.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut flurry_dmg);
    assert_cast_bp(&flurry_dmg.actions[0], 228_358, [None; 3]);
}

#[test]
fn frostbolt_hyper_ice_barrier_ice_block_ice_lance_ignite_and_gems() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (116, "spell_mage_frostbolt"),
        (386_737, "spell_mage_hyper_impact"),
        (11_426, "spell_mage_ice_barrier"),
        (45_438, "spell_mage_ice_block"),
        (30_455, "spell_mage_ice_lance"),
        (228_598, "spell_mage_ice_lance_damage"),
        (12_846, "spell_mage_ignite"),
        (37_447, "spell_mage_imp_mana_gems"),
    ]);
    let mut caster = mage_player(806, 25_000, 25_000);
    caster
        .active_aura_spell_ids
        .extend([44_544, 155_149, 12_472, 278_309]);
    let primary = creature_snap(31_146, 807, 60_000, 60_000);
    let secondary = creature_snap(31_146, 808, 60_000, 60_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut fb = SpellScriptCtxLikeCpp::new(116, caster.clone(), Some(primary.clone()), &mut st);
    run_spell(&reg, &store, Sh::OnHit, &mut fb);
    assert_cast_bp(&fb.actions[0], 205_708, [None; 3]);

    let mut hi = AuraScriptCtxLikeCpp::new(386_737, 0, caster.guid, caster.clone());
    hi.target = Some(primary.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut hi);
    assert_cast_bp(&hi.actions[0], 157_980, [None; 3]);

    let mut ib = AuraScriptCtxLikeCpp::new(11_426, 0, caster.guid, caster.clone());
    ib.amount = 1_000;
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut ib);
    assert_eq!(ib.amount, 6_000);
    ib.target = Some(primary.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut ib);
    assert_cast_bp(&ib.actions[0], 205_708, [None; 3]);

    let mut blk_st = SpellCastScriptStateLikeCpp::default();
    let mut blk = SpellScriptCtxLikeCpp::new(45_438, caster.clone(), None, &mut blk_st);
    blk.target_list = vec![caster.guid];
    run_spell(&reg, &store, Sh::ObjectTargetSelect, &mut blk);
    assert_eq!(blk.target_list.len(), 1);
    blk.effect_index = 5;
    run_spell(&reg, &store, Sh::ObjectTargetSelect, &mut blk);
    assert!(blk.target_list.is_empty());

    let mut socks_caster = caster.clone();
    socks_caster.active_aura_spell_ids.push(320_913);
    let mut blk_socks = SpellScriptCtxLikeCpp::new(45_438, socks_caster, None, &mut blk_st);
    blk_socks.target_list = vec![caster.guid];
    run_spell(&reg, &store, Sh::ObjectTargetSelect, &mut blk_socks);
    assert!(blk_socks.target_list.is_empty());
    blk_socks.effect_index = 5;
    blk_socks.target_list = vec![caster.guid];
    run_spell(&reg, &store, Sh::ObjectTargetSelect, &mut blk_socks);
    assert_eq!(blk_socks.target_list.len(), 1);

    let mut il_st = SpellCastScriptStateLikeCpp::default();
    let mut il_launch =
        SpellScriptCtxLikeCpp::new(30_455, caster.clone(), Some(primary.clone()), &mut il_st);
    run_spell(&reg, &store, Sh::EffectLaunchTarget, &mut il_launch);
    let mut il_hit_primary =
        SpellScriptCtxLikeCpp::new(30_455, caster.clone(), Some(primary.clone()), &mut il_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut il_hit_primary);
    assert_eq!(il_hit_primary.actions.len(), 3);
    assert_cast_bp(&il_hit_primary.actions[1], 278_310, [None; 3]);
    assert_cast_bp(&il_hit_primary.actions[2], 228_598, [None, Some(0), None]);

    let mut il_hit_secondary =
        SpellScriptCtxLikeCpp::new(30_455, caster.clone(), Some(secondary), &mut il_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut il_hit_secondary);
    assert_cast_bp(&il_hit_secondary.actions[0], 228_598, [None, Some(1), None]);

    let mut dmg_st = SpellCastScriptStateLikeCpp::default();
    dmg_st.i32_slots[1] = 1;
    let mut il_dmg = SpellScriptCtxLikeCpp::new(228_598, caster.clone(), None, &mut dmg_st);
    il_dmg.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut il_dmg);
    assert_eq!(il_dmg.hit_damage, 650);

    let mut ign = AuraScriptCtxLikeCpp::new(12_846, 0, caster.guid, caster.clone());
    ign.target = Some(primary);
    ign.amount = 40;
    ign.proc_damage = 2_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut ign);
    assert_cast_bp(&ign.actions[0], 12_654, [Some(400), None, None]);

    let mut gem = AuraScriptCtxLikeCpp::new(37_447, 1, caster.guid, caster);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut gem);
    assert_cast_bp(&gem.actions[0], 37_445, [None; 3]);
}

#[test]
fn incanters_flow_living_bomb_polymorph_prismatic_and_radiant_spark() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (1463, "spell_mage_incanters_flow"),
        (44_457, "spell_mage_living_bomb"),
        (44_461, "spell_mage_living_bomb_explosion"),
        (217_694, "spell_mage_living_bomb_periodic"),
        (32_826, "spell_mage_polymorph_visual"),
        (235_450, "spell_mage_prismatic_barrier"),
        (376_103, "spell_mage_radiant_spark"),
    ]);
    let caster = mage_player(807, 20_000, 20_000);
    let target = creature_snap(31_146, 809, 40_000, 40_000);
    let bystander = creature_snap(31_146, 810, 40_000, 40_000);

    let mut flow = AuraScriptCtxLikeCpp::new(1463, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut flow);
    assert!(flow.actions.is_empty());
    flow.owner.is_in_combat = true;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut flow);
    assert_cast_bp(&flow.actions[0], 116_267, [None; 3]);
    flow.actions.clear();
    flow.owner.active_aura_spell_ids.push(116_267);
    flow.owner.active_aura_stacks.push((116_267, 5));
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut flow);
    assert!(flow.actions.is_empty());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut flow);
    assert!(matches!(
        flow.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 116_267,
            delta: -1,
            ..
        }]
    ));
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut flow);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut lb = SpellScriptCtxLikeCpp::new(44_457, caster.clone(), Some(target.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut lb);
    assert!(lb.prevent_default_effect);
    assert_cast_bp(&lb.actions[0], 217_694, [None, None, Some(1)]);

    let mut lb_per = AuraScriptCtxLikeCpp::new(217_694, 2, caster.guid, target.clone());
    lb_per.amount = 1;
    lb_per.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut lb_per);
    assert_cast_bp(&lb_per.actions[0], 44_461, [Some(1), None, None]);

    let mut lb_exp =
        SpellScriptCtxLikeCpp::new(44_461, caster.clone(), Some(target.clone()), &mut st);
    lb_exp.effect_index = 1;
    lb_exp.target_list = vec![target.guid, bystander.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut lb_exp);
    assert_eq!(lb_exp.target_list, vec![bystander.guid]);
    lb_exp.target = Some(bystander);
    lb_exp.effect_value = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut lb_exp);
    assert_cast_bp(&lb_exp.actions[0], 217_694, [None, None, Some(0)]);

    let aurosalia = creature_snap(18_744, 811, 5_000, 5_000);
    let mut poly = SpellScriptCtxLikeCpp::new(32_826, caster.clone(), Some(aurosalia), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut poly);
    assert!(matches!(
        poly.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 32_813 | 32_816..=32_820,
            ..
        }]
    ));

    let mut pb = AuraScriptCtxLikeCpp::new(235_450, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut pb);
    assert_eq!(pb.amount, 4_000);

    let mut spark_target = target;
    spark_target.active_aura_spell_ids.push(376_104);
    spark_target.active_aura_stacks.push((376_104, 4));
    let mut rs = AuraScriptCtxLikeCpp::new(376_103, 2, caster.guid, caster.clone());
    rs.target = Some(spark_target);
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut rs);
    assert!(rs.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut rs);
    assert!(rs.prevent_default_action);
    assert_remove_aura(&rs.actions[0], 376_104, 1);
    assert_cast_bp(&rs.actions[1], 376_105, [None; 3]);
    cleanup_all_aura_states_for_unit_like_cpp(caster.guid);
}

#[test]
fn ray_of_frost_ring_of_frost_supernova_touch_of_magi_and_we_freeze() {
    let reg = mage_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (205_021, "spell_mage_ray_of_frost"),
        (136_511, "spell_mage_ring_of_frost"),
        (82_691, "spell_mage_ring_of_frost_freeze"),
        (157_980, "spell_mage_supernova"),
        (210_824, "spell_mage_touch_of_the_magi_aura"),
        (33_395, "spell_mage_water_elemental_freeze"),
    ]);
    let caster = mage_player(808, 25_000, 25_000);
    let mut enemy = creature_snap(31_146, 812, 80_000, 80_000);
    let other_enemy = creature_snap(31_146, 813, 80_000, 80_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut ray_spell =
        SpellScriptCtxLikeCpp::new(205_021, caster.clone(), Some(enemy.clone()), &mut st);
    run_spell(&reg, &store, Sh::OnHit, &mut ray_spell);
    assert_cast_bp(&ray_spell.actions[0], 269_748, [None; 3]);
    let mut ray_aura = AuraScriptCtxLikeCpp::new(205_021, 1, caster.guid, enemy.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut ray_aura);
    assert!(ray_aura.actions.is_empty());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut ray_aura);
    assert_cast_bp(&ray_aura.actions[0], 208_141, [None; 3]);
    ray_aura.actions.clear();
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut ray_aura);
    assert_remove_aura(&ray_aura.actions[0], 269_748, 1);

    let mut minion = creature_snap(44_199, 814, 1_000, 1_000);
    minion.x = 10.0;
    let mut rof = AuraScriptCtxLikeCpp::new(136_511, 0, caster.guid, caster.clone());
    rof.target = Some(minion);
    run_aura(&reg, &store, Ah::OnEffectApply, &mut rof);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut rof);
    assert_cast_bp(&rof.actions[0], 82_691, [None; 3]);
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut rof);

    enemy.x = 18.0;
    assert!(mage::ring_of_frost_target_eligible(
        &enemy,
        (10.0, 0.0, 0.0),
        10.0
    ));
    enemy.x = 12.0;
    assert!(!mage::ring_of_frost_target_eligible(
        &enemy,
        (10.0, 0.0, 0.0),
        10.0
    ));
    let mut roff_spell =
        SpellScriptCtxLikeCpp::new(82_691, caster.clone(), Some(enemy.clone()), &mut st);
    roff_spell.expl_dest = Some((10.0, 0.0, 0.0));
    roff_spell.target_list = vec![enemy.guid, ObjectGuid::create_item(1, 99), other_enemy.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut roff_spell);
    assert_eq!(roff_spell.target_list, vec![other_enemy.guid]);

    let mut roff_aura = AuraScriptCtxLikeCpp::new(82_691, 0, caster.guid, enemy.clone());
    roff_aura.remove_mode = 1;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut roff_aura);
    assert_cast_bp(&roff_aura.actions[0], 91_264, [None; 3]);

    let mut sn_st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(enemy.guid),
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut sn_primary =
        SpellScriptCtxLikeCpp::new(157_980, caster.clone(), Some(enemy.clone()), &mut sn_st);
    sn_primary.effect_index = 1;
    sn_primary.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sn_primary);
    assert_eq!(sn_primary.hit_damage, 2_000);
    let mut sn_secondary =
        SpellScriptCtxLikeCpp::new(157_980, caster.clone(), Some(other_enemy), &mut sn_st);
    sn_secondary.effect_index = 1;
    sn_secondary.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sn_secondary);
    assert_eq!(sn_secondary.hit_damage, 1_000);

    let mut totm = AuraScriptCtxLikeCpp::new(210_824, 0, caster.guid, enemy.clone());
    totm.target = Some(caster.clone());
    totm.proc_damage = 4_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut totm);
    assert_eq!(totm.amount, 1_000);
    totm.actions.clear();
    totm.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut totm);
    assert_cast_bp(&totm.actions[0], 210_833, [Some(1_000), None, None]);

    let we = creature_snap(510, 815, 10_000, 10_000);
    let mut we_ctx = SpellScriptCtxLikeCpp::new(33_395, we, Some(enemy.clone()), &mut st);
    we_ctx.original_caster_guid = Some(caster.guid);
    run_spell(&reg, &store, Sh::AfterHit, &mut we_ctx);
    assert_cast_bp(&we_ctx.actions[0], 44_544, [None; 3]);
    cleanup_all_aura_states_for_unit_like_cpp(caster.guid);
    cleanup_all_aura_states_for_unit_like_cpp(enemy.guid);
}
