// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 29 Priest Part B `SpellScript` + `AuraScript`
//! registrations (`spell_priest.cpp` lines 1661–2809).

use std::collections::HashSet;

use wow_constants::Class;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::{
    TRIGGERED_IGNORE_GCD_LIKE_CPP, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};

use crate::spell_scripts::classes::priest::{SCRIPT_NAMES_B, register_b};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

const TRIGGERED_IGNORE_CAST_IN_PROGRESS: u32 = 0x0000_0020;

fn priest_b_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_b(&mut reg);
    reg
}

fn priest_player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = Class::Priest as u8;
    snap.health = health;
    snap.max_health = max_health;
    snap.spell_power = 1_000;
    snap
}

fn enemy_creature(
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
fn priest_b_registers_all_29_exact_script_names_with_expected_kinds() {
    let reg = priest_b_registry();
    assert_eq!(SCRIPT_NAMES_B.len(), 29);
    assert_eq!(reg.len(), 29);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_B {
        assert!(seen.insert(name), "duplicate Priest B ScriptName: {name}");
        assert!(reg.contains(name), "missing Priest B ScriptName: {name}");
    }

    let (_, pom) = reg
        .get("spell_pri_prayer_of_mending")
        .expect("spell_pri_prayer_of_mending pair must be registered");
    assert!(pom.has_spell());
    assert!(pom.has_aura());
}

#[test]
fn power_of_the_dark_side_tint_and_penance_damage_heal_bonuses() {
    let reg = priest_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (198_069, "spell_pri_power_of_the_dark_side"),
        (47_666, "spell_pri_power_of_the_dark_side_damage_bonus"),
        (47_750, "spell_pri_power_of_the_dark_side_healing_bonus"),
    ]);
    let mut priest = priest_player(9_101, 20_000, 20_000);

    let mut aura = AuraScriptCtxLikeCpp::new(198_069, 0, priest.guid, priest.clone());
    aura.amount = 50;
    run_aura(&reg, &store, Ah::OnEffectApply, &mut aura);
    assert_eq!(aura.actions.len(), 1);
    assert_cast(&aura.actions[0], 225_795, None);

    priest.active_aura_spell_ids.push(198_069);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut dmg = SpellScriptCtxLikeCpp::new(47_666, priest.clone(), None, &mut st);
    dmg.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::CalcDamage, &mut dmg);
    assert_eq!(dmg.hit_damage, 1_500);

    let mut heal = SpellScriptCtxLikeCpp::new(47_750, priest.clone(), None, &mut st);
    heal.hit_heal = 2_000;
    run_spell(&reg, &store, Sh::CalcHealing, &mut heal);
    assert_eq!(heal.hit_heal, 3_000);

    aura.actions.clear();
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut aura);
    assert!(matches!(
        aura.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 225_795,
            ..
        }]
    ));
    cleanup_all_aura_states_for_unit_like_cpp(priest.guid);
}

#[test]
fn power_word_radiance_shield_and_solace() {
    let reg = priest_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (194_509, "spell_pri_power_word_radiance"),
        (17, "spell_pri_power_word_shield"),
        (129_250, "spell_pri_power_word_solace"),
    ]);
    let mut disc = priest_player(9_102, 20_000, 20_000);
    let ally = priest_player(9_103, 15_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut rad = SpellScriptCtxLikeCpp::new(194_509, disc.clone(), Some(ally.clone()), &mut st);
    rad.effect_index = 1;
    rad.effect_value = 2;
    rad.target_list = vec![
        ObjectGuid::create_player(1, 9_104),
        ObjectGuid::create_player(1, 9_105),
        ally.guid,
        ObjectGuid::create_player(1, 9_106),
    ];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut rad);
    assert_eq!(rad.target_list.len(), 3);
    assert_eq!(rad.target_list[0], ally.guid);
    rad.effect_index = 0;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rad);
    assert_eq!(rad.state.i32_slots[0], 52_872);

    // PW:S: 1000 * 3.36 * 1.25 (non-Holy) * 0.8 (PvP) = 3360; +200% Rapture = 10080.
    disc.active_aura_spell_ids
        .extend([134_735, 47_536, 197_535, 197_045]);
    let mut pws = AuraScriptCtxLikeCpp::new(17, 0, disc.guid, ally);
    pws.target = Some(disc.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut pws);
    assert!(!pws.can_be_recalculated);
    assert_eq!(pws.amount, 10_080);

    run_aura(&reg, &store, Ah::AfterEffectApply, &mut pws);
    assert_cast(&pws.actions[0], 197_548, None);

    pws.actions.clear();
    pws.remove_mode = 4;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut pws);
    assert!(matches!(
        pws.actions[0],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 197_548,
            ..
        }
    ));
    assert_cast(&pws.actions[1], 47_755, None);

    let mut solace = SpellScriptCtxLikeCpp::new(129_250, disc, None, &mut st);
    solace.effect_index = 1;
    solace.effect_value = 100;
    run_spell(&reg, &store, Sh::EffectLaunch, &mut solace);
    assert!(matches!(
        solace.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 129_253,
            triggered_flags: TRIGGERED_IGNORE_CAST_IN_PROGRESS,
            bp: [Some(1), None, None],
            ..
        }]
    ));
}

#[test]
fn prayer_of_mending_dummy_pair_and_jump_chain() {
    let reg = priest_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (33_076, "spell_pri_prayer_of_mending_dummy"),
        (41_635, "spell_pri_prayer_of_mending"),
        (155_793, "spell_pri_prayer_of_mending_jump"),
    ]);
    let mut priest = priest_player(9_110, 20_000, 20_000);
    priest.active_aura_spell_ids.push(414_553);
    let ally = priest_player(9_111, 18_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut dummy = SpellScriptCtxLikeCpp::new(33_076, priest.clone(), Some(ally.clone()), &mut st);
    dummy.effect_value = 4;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dummy);
    assert_eq!(dummy.actions.len(), 3);
    assert_cast(&dummy.actions[0], 41_635, Some(1_000));
    assert!(matches!(
        dummy.actions[1],
        ScriptActionLikeCpp::ModAuraStack {
            spell_id: 41_635,
            delta: 4,
            ..
        }
    ));
    assert!(matches!(
        dummy.actions[2],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 414_556,
            ..
        }
    ));
    assert!(
        get_aura_script_state_like_cpp(ally.guid, 41_635, priest.guid)
            .is_some_and(|s| (s.flag_bits & 2) != 0)
    );

    let mut pair_st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut pom_spell =
        SpellScriptCtxLikeCpp::new(41_635, priest.clone(), Some(ally.clone()), &mut pair_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut pom_spell);
    assert!(
        get_aura_script_state_like_cpp(ally.guid, 41_635, priest.guid)
            .is_some_and(|s| (s.flag_bits & 2) == 0)
    );

    let mut pom_aura = AuraScriptCtxLikeCpp::new(41_635, 0, priest.guid, ally.clone());
    pom_aura.stack_amount = 5;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut pom_aura);
    assert_eq!(pom_aura.actions.len(), 3);
    assert_cast(&pom_aura.actions[0], 33_110, None);
    assert!(matches!(
        pom_aura.actions[1],
        ScriptActionLikeCpp::CastSpell {
            spell_id: 155_793,
            bp: [Some(4), None, None],
            original_caster: Some(orig),
            ..
        } if orig == priest.guid
    ));
    assert!(matches!(
        pom_aura.actions[2],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 41_635,
            ..
        }
    ));

    let mut jump = SpellScriptCtxLikeCpp::new(155_793, ally.clone(), Some(priest.clone()), &mut st);
    jump.original_caster_guid = Some(priest.guid);
    jump.effect_value = 4;
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 1_234, 1);
    jump.target_list = vec![mob_guid, priest.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut jump);
    assert_eq!(jump.target_list, vec![priest.guid]);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut jump);
    assert_cast(&jump.actions[0], 41_635, Some(1_000));

    cleanup_all_aura_states_for_unit_like_cpp(ally.guid);
    cleanup_all_aura_states_for_unit_like_cpp(priest.guid);
}

#[test]
fn holy_10_1_class_set_2pc_and_4pc_scripts() {
    let reg = priest_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (405_554, "spell_pri_holy_10_1_class_set_2pc"),
        (411_097, "spell_pri_holy_10_1_class_set_2pc_chooser"),
        (155_793, "spell_pri_holy_10_1_class_set_4pc"),
        (41_635, "spell_pri_holy_10_1_class_set_4pc_aura"),
    ]);
    let mut priest = priest_player(9_115, 20_000, 20_000);
    priest.active_aura_spell_ids.push(405_556);
    let ally = priest_player(9_116, 18_000, 20_000);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 1_234, 2);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut set2 = AuraScriptCtxLikeCpp::new(405_554, 0, priest.guid, priest.clone());
    set2.amount = 100;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut set2);
    assert!(set2.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut set2);
    assert_cast(&set2.actions[0], 411_097, Some(4));

    let mut choose =
        SpellScriptCtxLikeCpp::new(411_097, priest.clone(), Some(ally.clone()), &mut st);
    choose.effect_value = 4;
    choose.target_list = vec![mob_guid, ally.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut choose);
    assert_eq!(choose.target_list, vec![ally.guid]);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut choose);
    assert_cast(&choose.actions[0], 41_635, Some(1_000));

    let mut jump4 =
        SpellScriptCtxLikeCpp::new(155_793, ally.clone(), Some(priest.clone()), &mut st);
    jump4.original_caster_guid = Some(priest.guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut jump4);
    assert!(matches!(
        jump4.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 409_479,
            triggered_flags: TRIGGERED_IGNORE_GCD_LIKE_CPP,
            ..
        }]
    ));

    let mut expire = AuraScriptCtxLikeCpp::new(41_635, 0, priest.guid, ally.clone());
    expire.target = Some(priest.clone());
    expire.remove_mode = 5;
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut expire);
    assert_cast(&expire.actions[0], 409_479, None);

    cleanup_all_aura_states_for_unit_like_cpp(ally.guid);
    cleanup_all_aura_states_for_unit_like_cpp(priest.guid);
}

#[test]
fn purge_the_wicked_rapture_sins_spirit_and_shadow_covenant() {
    let reg = priest_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (204_197, "spell_pri_purge_the_wicked"),
        (204_215, "spell_pri_purge_the_wicked_dummy"),
        (47_536, "spell_pri_rapture"),
        (280_391, "spell_pri_sins_of_the_many"),
        (20_711, "spell_pri_spirit_of_redemption"),
        (314_867, "spell_pri_shadow_covenant"),
    ]);
    let mut priest = priest_player(9_120, 4_000, 20_000);
    priest.active_aura_spell_ids.push(373_003);
    let mut mob1 = enemy_creature(31_146, 1, 50_000, 50_000);
    mob1.active_aura_spell_ids.push(204_213);
    let mob2 = enemy_creature(31_146, 2, 50_000, 50_000);
    let mob3 = enemy_creature(31_146, 3, 50_000, 50_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut ptw = SpellScriptCtxLikeCpp::new(204_197, priest.clone(), Some(mob1.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ptw);
    assert_cast(&ptw.actions[0], 204_215, None);

    let mut ptw_d =
        SpellScriptCtxLikeCpp::new(204_215, priest.clone(), Some(mob1.clone()), &mut st);
    ptw_d.effect_index = 1;
    ptw_d.target_list = vec![
        mob1.guid,
        mob2.guid,
        mob3.guid,
        enemy_creature(31_146, 4, 1, 1).guid,
    ];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut ptw_d);
    assert_eq!(ptw_d.target_list, vec![mob2.guid, mob3.guid]);
    ptw_d.target = Some(mob2);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ptw_d);
    assert_cast(&ptw_d.actions[0], 204_213, None);

    let ally = priest_player(9_121, 10_000, 20_000);
    let mut rap_st = SpellCastScriptStateLikeCpp::default();
    let mut rap =
        SpellScriptCtxLikeCpp::new(47_536, priest.clone(), Some(ally.clone()), &mut rap_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rap);
    run_spell(&reg, &store, Sh::AfterCast, &mut rap);
    let expected_flags = TRIGGERED_IGNORE_GCD_LIKE_CPP
        | TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP
        | TRIGGERED_IGNORE_CAST_IN_PROGRESS;
    assert!(matches!(
        rap.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 17,
            target,
            triggered_flags,
            ..
        }] if *target == ally.guid && *triggered_flags == expected_flags
    ));

    let mut sins = AuraScriptCtxLikeCpp::new(280_391, 0, priest.guid, priest.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut sins);
    assert_cast(&sins.actions[0], 280_398, None);
    sins.actions.clear();
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut sins);
    assert!(matches!(
        sins.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 280_398,
            ..
        }]
    ));

    let mut sor = AuraScriptCtxLikeCpp::new(20_711, 0, priest.guid, priest.clone());
    sor.absorb_damage = 5_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorbOverkill, &mut sor);
    assert_eq!(sor.absorbed_amount, 5_000);
    assert_cast(&sor.actions[0], 27_827, None);
    assert!(matches!(
        sor.actions[1],
        ScriptActionLikeCpp::ModifyHealth { delta: 16_000, .. }
    ));

    let mut cov = SpellScriptCtxLikeCpp::new(314_867, priest, Some(ally.clone()), &mut st);
    cov.effect_index = 1;
    cov.effect_value = 2;
    let other_player = ObjectGuid::create_player(1, 9_122);
    cov.target_list = vec![ally.guid, mob1.guid, other_player];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut cov);
    assert_eq!(cov.target_list, vec![ally.guid, other_player]);
}

#[test]
fn shadow_mend_and_trail_of_light() {
    let reg = priest_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (186_263, "spell_pri_shadow_mend"),
        (187_464, "spell_pri_shadow_mend_periodic_damage"),
        (200_128, "spell_pri_trail_of_light"),
    ]);
    let mut priest = priest_player(9_130, 20_000, 20_000);
    let mut ally_a = priest_player(9_131, 10_000, 20_000);
    ally_a.is_in_combat = true;
    let ally_b = priest_player(9_132, 20_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut sm = SpellScriptCtxLikeCpp::new(186_263, priest.clone(), Some(ally_a.clone()), &mut st);
    sm.hit_heal = 2_000;
    run_spell(&reg, &store, Sh::AfterHit, &mut sm);
    assert!(matches!(
        sm.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 187_464,
            bp: [Some(100), Some(1_000), None],
            ..
        }]
    ));

    priest.active_aura_spell_ids.push(193_063);
    let mut sm_self =
        SpellScriptCtxLikeCpp::new(186_263, priest.clone(), Some(priest.clone()), &mut st);
    sm_self.hit_heal = 2_000;
    run_spell(&reg, &store, Sh::AfterHit, &mut sm_self);
    assert_cast(&sm_self.actions[0], 193_065, Some(100));

    let mut smp = AuraScriptCtxLikeCpp::new(187_464, 0, priest.guid, ally_a.clone());
    smp.amount = 100;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut smp);
    assert_cast(&smp.actions[0], 186_439, Some(100));
    smp.actions.clear();
    smp.effect_index = 1;
    smp.amount = 500;
    smp.proc_damage = 600;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut smp);
    assert_eq!(smp.amount, -100);
    assert!(matches!(
        smp.actions[1],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 187_464,
            ..
        }
    ));

    let mut tol = AuraScriptCtxLikeCpp::new(200_128, 0, priest.guid, priest.clone());
    tol.amount = 35;
    tol.target = Some(ally_a.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut tol);
    assert!(!tol.allow_proc);
    tol.allow_proc = true;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut tol);
    assert!(!tol.allow_proc);
    tol.allow_proc = true;
    tol.target = Some(ally_b);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut tol);
    assert!(tol.allow_proc);
    tol.proc_heal = 1_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut tol);
    assert!(matches!(
        tol.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 234_946,
            target,
            bp: [Some(350), None, None],
            ..
        }] if *target == ally_a.guid
    ));

    cleanup_all_aura_states_for_unit_like_cpp(priest.guid);
    cleanup_all_aura_states_for_unit_like_cpp(ally_a.guid);
}

#[test]
fn tier_bonuses_twist_of_fate_and_vampiric_scripts() {
    let reg = priest_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (28_809, "spell_pri_t3_4p_bonus"),
        (37_594, "spell_pri_t5_heal_2p_bonus"),
        (70_770, "spell_pri_t10_heal_2p_bonus"),
        (109_142, "spell_pri_twist_of_fate"),
        (15_286, "spell_pri_vampiric_embrace"),
        (15_290, "spell_pri_vampiric_embrace_target"),
        (34_914, "spell_pri_vampiric_touch"),
    ]);
    let priest = priest_player(9_140, 20_000, 20_000);
    let ally_a = priest_player(9_141, 10_000, 20_000);
    let ally_b = priest_player(9_142, 20_000, 20_000);
    let low_mob = enemy_creature(31_146, 9, 3_000, 10_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut t3 = AuraScriptCtxLikeCpp::new(28_809, 0, priest.guid, priest.clone());
    t3.target = Some(ally_a.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t3);
    assert!(t3.prevent_default_action);
    assert_cast(&t3.actions[0], 28_810, None);

    let mut t5 = AuraScriptCtxLikeCpp::new(37_594, 0, priest.guid, priest.clone());
    t5.proc_heal = 500;
    t5.target = Some(ally_a.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut t5);
    assert!(!t5.allow_proc);
    t5.allow_proc = true;
    t5.target = Some(ally_b.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut t5);
    assert!(t5.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t5);
    assert_cast(&t5.actions[0], 37_595, None);

    let mut t10 = AuraScriptCtxLikeCpp::new(70_770, 0, priest.guid, priest.clone());
    t10.amount = 33;
    t10.proc_heal = 3_000;
    t10.target = Some(ally_a.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t10);
    assert_cast(&t10.actions[0], 70_772, Some(330));

    let mut tof = AuraScriptCtxLikeCpp::new(109_142, 0, priest.guid, priest.clone());
    tof.amount = 35;
    tof.target = Some(low_mob.clone());
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut tof);
    assert!(tof.allow_proc);
    tof.target = Some(ally_b.clone());
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut tof);
    assert!(!tof.allow_proc);

    let mut ve = AuraScriptCtxLikeCpp::new(15_286, 0, priest.guid, priest.clone());
    ve.proc_damage = 2_000;
    ve.proc_spell_id = 49_821;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut ve);
    assert!(!ve.allow_proc);
    ve.allow_proc = true;
    ve.proc_spell_id = 589;
    ve.amount = 50;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut ve);
    assert!(ve.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut ve);
    assert!(matches!(
        ve.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 15_290,
            bp: [Some(500), Some(1_000), None],
            ..
        }]
    ));
    let mut vet = SpellScriptCtxLikeCpp::new(15_290, priest.clone(), None, &mut st);
    vet.target_list = vec![priest.guid, ally_a.guid, ally_b.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut vet);
    assert_eq!(vet.target_list, vec![ally_a.guid, ally_b.guid]);

    let mut vt = AuraScriptCtxLikeCpp::new(34_914, 1, priest.guid, low_mob);
    vt.amount = 250;
    run_aura(&reg, &store, Ah::AfterDispel, &mut vt);
    assert_cast(&vt.actions[0], 64_085, Some(2_000));
    vt.actions.clear();
    vt.target = Some(ally_a);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut vt);
    assert!(!vt.allow_proc);
    vt.allow_proc = true;
    vt.target = Some(priest);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut vt);
    assert!(vt.allow_proc);
    vt.effect_index = 2;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut vt);
    assert_cast(&vt.actions[0], 57_669, None);
}
