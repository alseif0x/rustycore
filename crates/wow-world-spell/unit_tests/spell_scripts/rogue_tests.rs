// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 29 Rogue `SpellScript` + `AuraScript` registrations
//! across 31 C++ classes (`spell_rogue.cpp`).

use std::collections::HashSet;

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::aura_types;

use crate::spell_scripts::classes::rogue;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

const CLASS_ROGUE: u8 = 4;

fn rogue_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    rogue::register(&mut reg);
    reg
}

fn rogue_player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = CLASS_ROGUE;
    snap.health = health;
    snap.max_health = max_health;
    snap.max_power = 100;
    snap
}

fn creature_snap(entry: u32, counter: i64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.entry = entry;
    snap.is_creature = true;
    snap.health = max_health;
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
fn rogue_registers_all_29_exact_script_names_and_both_pairs() {
    let reg = rogue_registry();
    assert_eq!(rogue::SCRIPT_NAMES.len(), 29);
    assert_eq!(reg.len(), 29);

    let mut seen = HashSet::new();
    for &name in rogue::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate Rogue ScriptName: {name}");
        assert!(reg.contains(name), "missing Rogue ScriptName: {name}");
    }

    for pair_name in ["spell_rog_killing_spree", "spell_rog_tricks_of_the_trade"] {
        let (_, binding) = reg
            .get(pair_name)
            .unwrap_or_else(|| panic!("{pair_name} must be registered"));
        assert!(binding.has_spell(), "{pair_name} missing SpellScript half");
        assert!(binding.has_aura(), "{pair_name} missing AuraScript half");
    }
}

#[test]
fn backstab_blackjack_and_blade_flurry() {
    let reg = rogue_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (53, "spell_rog_backstab"),
        (6_770, "spell_rog_blackjack"),
        (13_877, "spell_rog_blade_flurry"),
    ]);

    let mut attacker = rogue_player(801, 20_000, 20_000);
    let mut victim = creature_snap(31_146, 801, 50_000);
    victim.o = 0.0;
    attacker.x = -2.0;
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut bs_behind =
        SpellScriptCtxLikeCpp::new(53, attacker.clone(), Some(victim.clone()), &mut st);
    bs_behind.effect_index = 1;
    bs_behind.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bs_behind);
    assert_eq!(bs_behind.hit_damage, 1_200);

    attacker.x = 2.0;
    let mut bs_front =
        SpellScriptCtxLikeCpp::new(53, attacker.clone(), Some(victim.clone()), &mut st);
    bs_front.effect_index = 1;
    bs_front.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bs_front);
    assert_eq!(bs_front.hit_damage, 1_000);

    let mut bj_no_tal = AuraScriptCtxLikeCpp::new(6_770, 0, attacker.guid, victim.clone());
    bj_no_tal.target = Some(attacker.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut bj_no_tal);
    assert!(bj_no_tal.actions.is_empty());

    attacker.active_aura_spell_ids.push(379_005);
    let mut bj_ok = AuraScriptCtxLikeCpp::new(6_770, 0, attacker.guid, victim.clone());
    bj_ok.target = Some(attacker.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut bj_ok);
    assert_eq!(bj_ok.actions.len(), 1);
    assert_cast(&bj_ok.actions[0], 394_119, None);

    let mut bf = AuraScriptCtxLikeCpp::new(13_877, 0, attacker.guid, attacker.clone());
    bf.target = Some(victim);
    bf.proc_damage = 1_450;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut bf);
    assert!(bf.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut bf);
    assert!(bf.prevent_default_action);
    assert_eq!(bf.actions.len(), 1);
    assert_cast(&bf.actions[0], 22_482, Some(1_450));
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut bf);
    cleanup_all_aura_states_for_unit_like_cpp(attacker.guid);
}

#[test]
fn cheat_death_overkill_absorb_and_45182_proc() {
    let reg = rogue_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([(
        31_230,
        "spell_rog_cheat_death",
    )]);

    // Lethal blow above 7% health: casts 31231, 45181, 45182 and lands on 7% max HP (700).
    let mut owner = rogue_player(802, 2_000, 10_000);
    let mut cd = AuraScriptCtxLikeCpp::new(31_230, 0, owner.guid, owner.clone());
    cd.absorb_damage = 5_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorbOverkill, &mut cd);
    assert!(cd.prevent_default_action);
    assert_eq!(cd.absorbed_amount, 3_700);
    assert_eq!(cd.actions.len(), 3);
    assert!(matches!(
        cd.actions[0],
        ScriptActionLikeCpp::CastSpell {
            spell_id: 31_231,
            triggered_flags: 0x0004_0020,
            ..
        }
    ));
    assert!(matches!(
        cd.actions[1],
        ScriptActionLikeCpp::CastSpell {
            spell_id: 45_181,
            triggered_flags: 0x0004_0000,
            ..
        }
    ));
    assert!(matches!(
        cd.actions[2],
        ScriptActionLikeCpp::CastSpell {
            spell_id: 45_182,
            triggered_flags: 0x0004_0000,
            ..
        }
    ));

    // Lethal blow while already below 7% health: full absorb + ModifyHealth up to 700.
    let low_owner = rogue_player(803, 300, 10_000);
    let mut cd_low = AuraScriptCtxLikeCpp::new(31_230, 0, low_owner.guid, low_owner);
    cd_low.absorb_damage = 4_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorbOverkill, &mut cd_low);
    assert_eq!(cd_low.absorbed_amount, 4_000);
    assert_eq!(cd_low.actions.len(), 4);
    assert!(matches!(
        cd_low.actions[3],
        ScriptActionLikeCpp::ModifyHealth { delta: 400, .. }
    ));

    // Cooldown debuff 45181 blocks Cheat Death absorb completely.
    owner.active_aura_spell_ids.push(45_181);
    let mut cd_blocked = AuraScriptCtxLikeCpp::new(31_230, 0, owner.guid, owner);
    cd_blocked.absorb_damage = 5_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorbOverkill, &mut cd_blocked);
    assert_eq!(cd_blocked.absorbed_amount, 0);
    assert!(cd_blocked.actions.is_empty());
}

#[test]
fn deadly_poison_envenom_eviscerate_grand_melee_and_honor_among_thieves() {
    let reg = rogue_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (2_818, "spell_rog_deadly_poison"),
        (32_645, "spell_rog_envenom"),
        (196_819, "spell_rog_eviscerate"),
        (193_358, "spell_rog_grand_melee"),
        (198_031, "spell_rog_honor_among_thieves"),
    ]);
    let mut caster = rogue_player(804, 20_000, 20_000);
    caster.combo_points = 5;
    caster.active_aura_spell_ids.extend([37_169, 315_584]);
    let mut target = creature_snap(31_146, 804, 50_000);
    target.active_aura_stacks.push((2_818, 5));

    // Deadly Poison: 5 stacks procs off-weapon poison (315585), never reprocs Deadly Poison (2818).
    let mut dp_st = SpellCastScriptStateLikeCpp::default();
    let mut dp =
        SpellScriptCtxLikeCpp::new(2_818, caster.clone(), Some(target.clone()), &mut dp_st);
    dp.cast_item_guid = Some(ObjectGuid::create_item(1, 500));
    run_spell(&reg, &store, Sh::BeforeHit, &mut dp);
    run_spell(&reg, &store, Sh::AfterHit, &mut dp);
    assert_eq!(dp.actions.len(), 1);
    assert_cast(&dp.actions[0], 315_585, None);

    let mut dp_reproc_st = SpellCastScriptStateLikeCpp::default();
    let mut dp_reproc = SpellScriptCtxLikeCpp::new(
        2_818,
        caster.clone(),
        Some(target.clone()),
        &mut dp_reproc_st,
    );
    dp_reproc.cast_item_guid = Some(ObjectGuid::create_item(1, 500));
    dp_reproc.effect_value = 2_818;
    run_spell(&reg, &store, Sh::BeforeHit, &mut dp_reproc);
    run_spell(&reg, &store, Sh::AfterHit, &mut dp_reproc);
    assert!(dp_reproc.actions.is_empty());

    // Envenom & Eviscerate: (base + 40 T5 2P) * 5 CP.
    for spell_id in [32_645, 196_819] {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut fin =
            SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), Some(target.clone()), &mut st);
        fin.hit_damage = 100;
        run_spell(&reg, &store, Sh::CalcDamage, &mut fin);
        assert_eq!(fin.hit_damage, 700);
    }

    // Grand Melee: adds 2s/CP of Slice and Dice (315496) or extends existing duration.
    let mut gm = AuraScriptCtxLikeCpp::new(193_358, 0, caster.guid, caster.clone());
    gm.proc_spell_id = 193_315;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut gm);
    assert!(!gm.allow_proc);

    gm.allow_proc = true;
    gm.proc_spell_id = 196_819;
    gm.amount = 2;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut gm);
    assert!(gm.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut gm);
    assert!(matches!(
        gm.actions.as_slice(),
        [ScriptActionLikeCpp::AddAura {
            spell_id: 315_496,
            duration_ms: Some(10_000),
            ..
        }]
    ));

    caster.active_aura_spell_ids.push(315_496);
    let mut gm_ext = AuraScriptCtxLikeCpp::new(193_358, 0, caster.guid, caster.clone());
    gm_ext.proc_spell_id = 196_819;
    gm_ext.amount = 2;
    gm_ext.duration_ms = 6_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut gm_ext);
    assert!(matches!(
        gm_ext.actions.as_slice(),
        [ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 315_496,
            duration_ms: 16_000,
            refresh_max: false,
            ..
        }]
    ));

    let mut hat = AuraScriptCtxLikeCpp::new(198_031, 0, caster.guid, caster);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut hat);
    assert!(hat.prevent_default_action);
    assert_eq!(hat.actions.len(), 1);
    assert_cast(&hat.actions[0], 51_699, None);
}

#[test]
fn killing_spree_pair_kingsbane_main_gauche_pickpocket_prey_and_restless_blades() {
    let reg = rogue_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (51_690, "spell_rog_killing_spree"),
        (385_627, "spell_rog_kingsbane"),
        (76_806, "spell_rog_mastery_main_gauche"),
        (921, "spell_rog_pickpocket"),
        (1_833, "spell_rog_prey_on_the_weak"),
        (79_096, "spell_rog_restless_blades"),
    ]);
    let mut rogue_unit = rogue_player(805, 25_000, 25_000);
    rogue_unit.combo_points = 5;
    rogue_unit.active_aura_spell_ids.push(131_511);
    let enemy = creature_snap(31_146, 805, 50_000);

    let mut ks_st = SpellCastScriptStateLikeCpp::default();
    let mut ks_empty = SpellScriptCtxLikeCpp::new(51_690, rogue_unit.clone(), None, &mut ks_st);
    ks_empty.effect_index = 1;
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut ks_empty);
    assert_eq!(
        ks_empty.custom_cast_result,
        Some(SpellCastResult::OutOfRange as u8)
    );

    let mut ks_aura = AuraScriptCtxLikeCpp::new(51_690, 0, rogue_unit.guid, rogue_unit.clone());
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut ks_aura);
    assert_cast(&ks_aura.actions[0], 61_851, None);

    let mut ks_hit =
        SpellScriptCtxLikeCpp::new(51_690, rogue_unit.clone(), Some(enemy.clone()), &mut ks_st);
    ks_hit.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ks_hit);

    ks_aura.actions.clear();
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut ks_aura);
    assert_eq!(ks_aura.actions.len(), 2);
    assert_cast(&ks_aura.actions[0], 57_840, None);
    assert_cast(&ks_aura.actions[1], 57_841, None);

    ks_aura.actions.clear();
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut ks_aura);
    assert!(matches!(
        ks_aura.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 61_851,
            ..
        }]
    ));

    let mut kb = AuraScriptCtxLikeCpp::new(385_627, 4, rogue_unit.guid, rogue_unit.clone());
    kb.target = Some(enemy.clone());
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut kb);
    assert!(!kb.allow_proc);
    let mut kb_target = enemy.clone();
    kb_target.active_aura_spell_ids.push(385_627);
    kb.allow_proc = true;
    kb.target = Some(kb_target);
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut kb);
    assert!(kb.allow_proc);

    let mut mg = AuraScriptCtxLikeCpp::new(76_806, 0, rogue_unit.guid, rogue_unit.clone());
    mg.proc_damage = 900;
    mg.target = Some(enemy.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut mg);
    assert!(mg.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut mg);
    assert_cast(&mg.actions[0], 86_392, None);

    let mut pp_bad = SpellScriptCtxLikeCpp::new(921, rogue_unit.clone(), None, &mut ks_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut pp_bad);
    assert_eq!(
        pp_bad.custom_cast_result,
        Some(SpellCastResult::BadTargets as u8)
    );
    let mut pp_ok =
        SpellScriptCtxLikeCpp::new(921, rogue_unit.clone(), Some(enemy.clone()), &mut ks_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut pp_ok);
    assert!(pp_ok.custom_cast_result.is_none());

    let mut potw = AuraScriptCtxLikeCpp::new(1_833, 0, rogue_unit.guid, enemy);
    potw.target = Some(rogue_unit.clone());
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut potw);
    assert_cast(&potw.actions[0], 255_909, None);

    let mut rb = AuraScriptCtxLikeCpp::new(79_096, 0, rogue_unit.guid, rogue_unit.clone());
    rb.proc_spell_id = 196_819;
    rb.amount = 10;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut rb);
    assert_eq!(rb.actions.len(), 8);
    assert!(rb.actions.iter().all(|a| matches!(
        a,
        ScriptActionLikeCpp::ModifyCooldown {
            delta_ms: -5_000,
            ..
        }
    )));

    cleanup_all_aura_states_for_unit_like_cpp(rogue_unit.guid);
}

#[test]
fn roll_the_bones_rupture_ruthlessness_and_shadowstrike() {
    let reg = rogue_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (315_508, "spell_rog_roll_the_bones"),
        (1_943, "spell_rog_rupture"),
        (14_161, "spell_rog_ruthlessness"),
        (185_438, "spell_rog_shadowstrike"),
    ]);

    assert_eq!(rogue::roll_the_bones_buff_count(1), 5);
    assert_eq!(rogue::roll_the_bones_buff_count(2), 2);
    assert_eq!(rogue::roll_the_bones_buff_count(20), 2);
    assert_eq!(rogue::roll_the_bones_buff_count(21), 1);
    assert_eq!(rogue::roll_the_bones_buff_count(100), 1);

    let mut caster = rogue_player(806, 20_000, 20_000);
    caster.combo_points = 5;
    caster
        .active_aura_spell_ids
        .extend([193_356, 79_134, 343_160, 343_173, 315_496]);
    let mut rtb_st = SpellCastScriptStateLikeCpp::default();
    rtb_st.i32_slots[0] = 5_000;
    let mut rtb = SpellScriptCtxLikeCpp::new(315_508, caster.clone(), None, &mut rtb_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rtb);
    assert!(matches!(
        rtb.actions[0],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 193_356,
            ..
        }
    ));
    let added_count = rtb.actions[1..]
        .iter()
        .filter(|a| {
            matches!(
                a,
                ScriptActionLikeCpp::AddAura {
                    duration_ms: Some(35_000),
                    ..
                }
            )
        })
        .count();
    assert!(matches!(added_count, 1 | 2 | 5));

    let victim = creature_snap(31_146, 806, 10_000);
    let mut rup = AuraScriptCtxLikeCpp::new(1_943, 0, caster.guid, victim);
    rup.target = Some(caster.clone());
    rup.remove_mode = 6;
    rup.duration_ms = 12_000;
    rup.max_duration_ms = 24_000;
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut rup);
    assert!(matches!(
        rup.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyPower {
            power_type: 3,
            delta: 12,
            ..
        }]
    ));

    let mut ruth = AuraScriptCtxLikeCpp::new(14_161, 0, caster.guid, caster.clone());
    ruth.proc_spell_id = 196_819;
    ruth.amount = 20;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut ruth);
    assert!(matches!(
        ruth.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyComboPoints { delta: 1, .. }]
    ));

    let mut ss_st = SpellCastScriptStateLikeCpp::default();
    let mut ss_check = SpellScriptCtxLikeCpp::new(185_438, caster.clone(), None, &mut ss_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut ss_check);
    let mut unstealthed = caster;
    unstealthed
        .active_aura_spell_ids
        .retain(|&id| id != 343_173);
    let mut ss_hit = SpellScriptCtxLikeCpp::new(185_438, unstealthed, None, &mut ss_st);
    ss_hit.effect_index = 1;
    ss_hit.hit_damage = 2;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ss_hit);
    assert_eq!(ss_hit.hit_damage, 4);
    assert!(matches!(
        ss_hit.actions.as_slice(),
        [ScriptActionLikeCpp::AddAura {
            spell_id: 315_496,
            duration_ms: Some(10_000),
            ..
        }]
    ));
}

#[test]
fn sinister_strike_stealth_symbols_and_tricks_of_the_trade_pair() {
    let reg = rogue_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (193_315, "spell_rog_sinister_strike"),
        (1_784, "spell_rog_stealth"),
        (212_283, "spell_rog_symbols_of_death"),
        (57_934, "spell_rog_tricks_of_the_trade"),
        (59_628, "spell_rog_tricks_of_the_trade_proc"),
    ]);
    let mut caster = rogue_player(807, 20_000, 20_000);
    caster.combo_points = 5;
    caster
        .active_aura_spell_ids
        .extend([37_169, 31_223, 108_209, 343_160, 328_077]);
    let ally = rogue_player(808, 25_000, 25_000);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut sin = SpellScriptCtxLikeCpp::new(193_315, caster.clone(), None, &mut st);
    sin.effect_index = 2;
    sin.hit_damage = 60;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sin);
    assert_eq!(sin.hit_damage, 500);

    let mut stealth = AuraScriptCtxLikeCpp::new(1_784, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut stealth);
    assert_eq!(stealth.actions.len(), 6);
    assert_cast(&stealth.actions[0], 31_665, None);
    assert_cast(&stealth.actions[5], 158_188, None);

    caster.active_aura_spell_ids.push(31_665);
    let mut stealth_rm = AuraScriptCtxLikeCpp::new(1_784, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut stealth_rm);
    assert_eq!(stealth_rm.actions.len(), 5);
    assert!(matches!(
        stealth_rm.actions[0],
        ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 31_665,
            duration_ms: 6_000,
            refresh_max: true,
            ..
        }
    ));

    let mut sod = SpellScriptCtxLikeCpp::new(212_283, caster.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sod);
    assert_cast(&sod.actions[0], 227_151, None);

    // Tricks of the Trade pair: AfterHit records redirect target, OnEffectProc casts 59628.
    let mut tot_spell = SpellScriptCtxLikeCpp::new(57_934, caster.clone(), Some(ally), &mut st);
    run_spell(&reg, &store, Sh::AfterHit, &mut tot_spell);
    let mut tot_aura = AuraScriptCtxLikeCpp::new(57_934, 1, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut tot_aura);
    assert!(tot_aura.prevent_default_action);
    assert_cast(&tot_aura.actions[0], 59_628, None);
    assert!(matches!(
        tot_aura.actions[1],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 57_934,
            remove_mode: 1,
            ..
        }
    ));

    // Default removal while 59628 proc is active does NOT clear redirect threat yet.
    let mut rogue_with_proc = caster.clone();
    rogue_with_proc.active_aura_spell_ids.push(59_628);
    let mut tot_handoff = AuraScriptCtxLikeCpp::new(57_934, 1, caster.guid, rogue_with_proc);
    tot_handoff.remove_mode = 1;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut tot_handoff);
    let state_57934 = get_aura_script_state_like_cpp(caster.guid, 57_934, caster.guid)
        .expect("57934 state must exist");
    assert_eq!(
        state_57934.flag_bits & rogue::TRICKS_REDIRECT_CLEARED_FLAG,
        0
    );

    // Removing 59628 proc aura unregisters redirect threat.
    let mut tot_proc = AuraScriptCtxLikeCpp::new(59_628, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut tot_proc);
    let cleared = get_aura_script_state_like_cpp(caster.guid, 59_628, caster.guid)
        .expect("redirect clear state must be recorded");
    assert_ne!(cleared.flag_bits & rogue::TRICKS_REDIRECT_CLEARED_FLAG, 0);
    cleanup_all_aura_states_for_unit_like_cpp(caster.guid);
}

#[test]
fn turn_the_tables_vanish_and_venomous_wounds() {
    let reg = rogue_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (198_020, "spell_rog_turn_the_tables"),
        (198_023, "spell_rog_turn_the_tables_periodic_check"),
        (1_856, "spell_rog_vanish"),
        (11_327, "spell_rog_vanish_aura"),
        (79_134, "spell_rog_venomous_wounds"),
    ]);
    let caster = rogue_player(809, 20_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    // Turn the Tables: accepts Kidney Shot (408), rejects non-stun (193315).
    let mut ttt = AuraScriptCtxLikeCpp::new(198_020, 0, caster.guid, caster.clone());
    ttt.proc_spell_id = 408;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut ttt);
    assert!(ttt.allow_proc);
    ttt.proc_spell_id = 193_315;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut ttt);
    assert!(!ttt.allow_proc);

    // Periodic check waits while stunned, grants 198027 and removes self when stun ends.
    let mut stunned = caster.clone();
    stunned.active_aura_spell_ids.push(408);
    let mut ttt_wait = AuraScriptCtxLikeCpp::new(198_023, 0, caster.guid, stunned);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut ttt_wait);
    assert!(ttt_wait.actions.is_empty());

    let mut ttt_go = AuraScriptCtxLikeCpp::new(198_023, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut ttt_go);
    assert!(ttt_go.prevent_default_action);
    assert_cast(&ttt_go.actions[0], 198_027, None);
    assert!(matches!(
        ttt_go.actions[1],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 198_023,
            ..
        }
    ));

    // Vanish SpellScript removes stalked auras and casts 11327 + 158188; Vanish Aura casts 1784.
    let mut van = SpellScriptCtxLikeCpp::new(1_856, caster.clone(), Some(caster.clone()), &mut st);
    van.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectLaunchTarget, &mut van);
    assert!(van.prevent_default_effect);
    assert_eq!(van.actions.len(), 3);
    assert!(matches!(
        van.actions[0],
        ScriptActionLikeCpp::RemoveAurasByType { aura_type, .. }
            if aura_type == aura_types::SPELL_AURA_MOD_STALKED as u16
    ));
    assert_cast(&van.actions[1], 11_327, None);
    assert_cast(&van.actions[2], 158_188, None);

    let mut van_aura = AuraScriptCtxLikeCpp::new(11_327, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut van_aura);
    assert_cast(&van_aura.actions[0], 1_784, None);

    // Venomous Wounds EFFECT_1 energizes Energy by ctx.amount.
    let mut vw = AuraScriptCtxLikeCpp::new(79_134, 1, caster.guid, caster);
    vw.amount = 8;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut vw);
    assert!(matches!(
        vw.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyPower {
            power_type: 3,
            delta: 8,
            ..
        }]
    ));
}
