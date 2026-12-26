// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `35` first-half Priest `SpellScript` + `AuraScript`
//! registrations (`spell_priest.cpp:1-1660`, Wave `P2.247`).

use std::collections::HashSet;

use wow_constants::{PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::{PROC_SPELL_TYPE_DAMAGE_LIKE_CPP, PROC_SPELL_TYPE_HEAL_LIKE_CPP};
use wow_entities::{
    TRIGGERED_IGNORE_GCD_LIKE_CPP, TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP,
};

use crate::spell_scripts::classes::priest::{SCRIPT_NAMES_A, register_a};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

fn priest_a_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_a(&mut reg);
    reg
}

fn priest_player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = 5;
    snap.health = health;
    snap.max_health = max_health;
    snap.power_type = PowerType::Mana as u8;
    snap.spell_power = 1_000;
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

fn assert_single_cast(actions: &[ScriptActionLikeCpp], expected_spell: u32, bp0: Option<i32>) {
    assert_eq!(actions.len(), 1, "expected 1 action, got {actions:?}");
    assert_cast(&actions[0], expected_spell, bp0);
}

#[test]
fn priest_a_registers_all_35_exact_script_names_with_kinds_and_args() {
    let reg = priest_a_registry();
    assert_eq!(SCRIPT_NAMES_A.len(), 35);
    assert_eq!(reg.len(), 35);

    let mut seen = HashSet::new();
    let mut spell_count = 0usize;
    let mut aura_count = 0usize;
    for &name in SCRIPT_NAMES_A {
        assert!(seen.insert(name), "duplicate Priest-A ScriptName: {name}");
        let (_, binding) = reg
            .get(name)
            .unwrap_or_else(|| panic!("missing Priest-A ScriptName: {name}"));
        if binding.has_spell() {
            spell_count += 1;
        }
        if binding.has_aura() {
            aura_count += 1;
        }
    }
    assert_eq!(spell_count, 18);
    assert_eq!(aura_count, 17);

    let (_, penance) = reg.get("spell_pri_penance").expect("penance binding");
    assert_eq!(penance.args, ScriptArgsLikeCpp::SpellPair(47_758, 47_757));
    let (_, dark_rep) = reg
        .get("spell_pri_dark_reprimand")
        .expect("dark reprimand binding");
    assert_eq!(
        dark_rep.args,
        ScriptArgsLikeCpp::SpellPair(373_129, 400_171)
    );
}

#[test]
fn angelic_feather_aq_3p_benediction_and_circle_of_healing() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (121_536, "spell_pri_angelic_feather_trigger"),
        (26_169, "spell_pri_aq_3p_bonus"),
        (33_110, "spell_pri_benediction"),
        (204_883, "spell_pri_circle_of_healing"),
    ]);
    let mut priest = priest_player(9_001, 20_000, 20_000);
    let ally = priest_player(9_002, 15_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut feather_near = SpellScriptCtxLikeCpp::new(121_536, priest.clone(), None, &mut st);
    feather_near.hit_dest = Some((1.0, 0.5, 0.0));
    run_spell(&reg, &store, Sh::EffectHit, &mut feather_near);
    assert_single_cast(&feather_near.actions, 121_557, None);

    let mut feather_far = SpellScriptCtxLikeCpp::new(121_536, priest.clone(), None, &mut st);
    feather_far.hit_dest = Some((12.0, 0.0, 0.0));
    run_spell(&reg, &store, Sh::EffectHit, &mut feather_far);
    assert!(matches!(
        feather_far.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 158_624,
            dest: Some(_),
            ..
        }]
    ));

    let mut aq_self = AuraScriptCtxLikeCpp::new(26_169, 0, priest.guid, priest.clone());
    aq_self.target = Some(priest.clone());
    aq_self.proc_heal = 1_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut aq_self);
    assert!(aq_self.prevent_default_action);
    assert!(aq_self.actions.is_empty());

    let mut aq_ally = AuraScriptCtxLikeCpp::new(26_169, 0, priest.guid, priest.clone());
    aq_ally.target = Some(ally.clone());
    aq_ally.proc_heal = 1_250;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut aq_ally);
    assert_single_cast(&aq_ally.actions, 26_170, Some(125));

    priest.active_aura_spell_ids.push(193_157);
    let mut bene = SpellScriptCtxLikeCpp::new(33_110, priest.clone(), Some(ally.clone()), &mut st);
    bene.effect_value = 100;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bene);
    assert_single_cast(&bene.actions, 139, None);

    let ally_guid = ally.guid;
    let mut coh = SpellScriptCtxLikeCpp::new(204_883, priest, Some(ally), &mut st);
    coh.target_list = (9_002..9_010)
        .map(|low| ObjectGuid::create_player(1, low))
        .collect();
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut coh);
    assert_eq!(coh.target_list.len(), 5);
    assert_eq!(coh.target_list[0], ally_guid);
    let uniq: HashSet<ObjectGuid> = coh.target_list.iter().copied().collect();
    assert_eq!(uniq.len(), 5);
}

#[test]
fn atonement_effect_trinity_radiance_and_sins_of_the_many() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (81_749, "spell_pri_atonement"),
        (17, "spell_pri_atonement_effect"),
        (2_061, "spell_pri_atonement_effect"),
        (194_509, "spell_pri_atonement_effect"),
        (194_384, "spell_pri_atonement_effect_aura"),
    ]);
    let mut priest = priest_player(9_010, 25_000, 25_000);
    priest.active_aura_spell_ids.push(81_749);
    let ally = priest_player(9_011, 20_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut rad = SpellScriptCtxLikeCpp::new(194_509, priest.clone(), Some(ally.clone()), &mut st);
    run_spell(&reg, &store, Sh::AfterHit, &mut rad);
    assert_eq!(rad.actions.len(), 2);
    assert_cast(&rad.actions[0], 194_384, None);
    assert!(matches!(
        rad.actions[1],
        ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 194_384,
            duration_ms: 9_000,
            refresh_max: true,
            ..
        }
    ));

    let mut trinity_priest = priest.clone();
    trinity_priest.active_aura_spell_ids.push(214_205);
    let mut fh_blocked =
        SpellScriptCtxLikeCpp::new(2_061, trinity_priest.clone(), Some(ally.clone()), &mut st);
    run_spell(&reg, &store, Sh::AfterHit, &mut fh_blocked);
    assert!(fh_blocked.actions.is_empty());
    let mut pws = SpellScriptCtxLikeCpp::new(17, trinity_priest, Some(ally), &mut st);
    run_spell(&reg, &store, Sh::AfterHit, &mut pws);
    assert_single_cast(&pws.actions, 214_206, None);

    // 6th Atonement drops Sins of the Many to 30 across EFFECT_0..=2.
    for low in 9_011..9_017 {
        let target = priest_player(low, 20_000, 20_000);
        let mut eff = AuraScriptCtxLikeCpp::new(194_384, 0, priest.guid, target);
        run_aura(&reg, &store, Ah::OnEffectApply, &mut eff);
        if low == 9_016 {
            assert_eq!(eff.actions.len(), 3);
            assert!(matches!(
                eff.actions[0],
                ScriptActionLikeCpp::ChangeAuraEffectAmount {
                    spell_id: 280_398,
                    effect_index: 0,
                    new_amount: 30,
                    ..
                }
            ));
        }
    }
    let mut cleanup = AuraScriptCtxLikeCpp::new(81_749, 0, priest.guid, priest);
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut cleanup);
}

#[test]
fn atonement_proc_passive_abyssal_reverie_and_lights_wrath() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (81_749, "spell_pri_atonement"),
        (81_751, "spell_pri_abyssal_reverie"),
        (194_384, "spell_pri_atonement_effect_aura"),
        (195_178, "spell_pri_atonement_passive"),
        (373_178, "spell_pri_lights_wrath"),
    ]);
    let mut priest = priest_player(9_020, 25_000, 25_000);
    priest.active_aura_spell_ids.extend([81_749, 373_054]);
    let ally1 = priest_player(9_021, 20_000, 20_000);
    let ally2 = priest_player(9_022, 20_000, 20_000);
    for ally in [&ally1, &ally2] {
        let mut eff = AuraScriptCtxLikeCpp::new(194_384, 0, priest.guid, ally.clone());
        run_aura(&reg, &store, Ah::OnEffectApply, &mut eff);
    }

    let mut atone = AuraScriptCtxLikeCpp::new(81_749, 0, priest.guid, priest.clone());
    atone.amount = 40;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut atone);
    assert!(!atone.allow_proc);
    atone.allow_proc = true;
    atone.proc_spell_id = 589;
    atone.proc_damage = 1_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut atone);
    assert_eq!(atone.actions.len(), 2);
    assert_cast(&atone.actions[0], 81_751, Some(400));
    assert_cast(&atone.actions[1], 81_751, Some(400));

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut abys = SpellScriptCtxLikeCpp::new(81_751, priest.clone(), Some(ally1.clone()), &mut st);
    abys.hit_heal = 400;
    run_spell(&reg, &store, Sh::CalcHealing, &mut abys);
    assert_eq!(abys.hit_heal, 440);

    let fiend = creature_snap(19_668, 9_020, 5_000);
    let mut passive = AuraScriptCtxLikeCpp::new(195_178, 0, priest.guid, fiend);
    passive.proc_spell_id = 585;
    passive.proc_damage = 500;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut passive);
    assert_eq!(passive.actions.len(), 2);
    assert_cast(&passive.actions[0], 81_751, Some(200));

    let mut abys_holy = SpellScriptCtxLikeCpp::new(81_751, priest.clone(), Some(ally1), &mut st);
    abys_holy.hit_heal = 400;
    run_spell(&reg, &store, Sh::CalcHealing, &mut abys_holy);
    assert_eq!(abys_holy.hit_heal, 400);

    let mut lw = SpellScriptCtxLikeCpp::new(373_178, priest, Some(ally2), &mut st);
    run_spell(&reg, &store, Sh::BeforeCast, &mut lw);
    assert_eq!(lw.actions.len(), 2);
    assert_cast(&lw.actions[0], 215_795, None);
    lw.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::CalcDamage, &mut lw);
    assert_eq!(lw.hit_damage, 1_300);

    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut atone);
}

#[test]
fn divine_image_family_and_stack_timer() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (392_988, "spell_pri_divine_image"),
        (405_216, "spell_pri_divine_image_spell_triggered"),
        (405_963, "spell_pri_divine_image_stack_timer"),
    ]);
    let mut priest = priest_player(9_030, 25_000, 25_000);
    let ally = priest_player(9_031, 18_000, 25_000);

    let mut summon = AuraScriptCtxLikeCpp::new(392_988, 0, priest.guid, priest.clone());
    summon.proc_spell_id = 2_050;
    summon.target = Some(ally.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut summon);
    assert_eq!(summon.actions.len(), 3);
    assert_cast(&summon.actions[0], 392_990, None);
    assert_cast(&summon.actions[1], 196_809, None);
    assert_cast(&summon.actions[2], 405_963, None);

    let mut image = creature_snap(198_236, 9_030, 10_000);
    image.x = 25.0;
    priest.pet_guid = Some(image.guid);
    let mut empower = AuraScriptCtxLikeCpp::new(392_988, 0, priest.guid, priest.clone());
    empower.target = Some(image);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut empower);
    assert_eq!(empower.actions.len(), 3);
    assert!(matches!(
        empower.actions[0],
        ScriptActionLikeCpp::Teleport { .. }
    ));
    assert_cast(&empower.actions[1], 409_387, None);
    assert_cast(&empower.actions[2], 405_963, None);

    let mut trig = AuraScriptCtxLikeCpp::new(405_216, 0, priest.guid, priest.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut trig);
    assert!(trig.allow_proc);
    trig.proc_spell_id = 585;
    trig.target = Some(ally);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut trig);
    assert_single_cast(&trig.actions, 196_811, None);
    trig.actions.clear();
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut trig);
    assert!(matches!(
        trig.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 405_963,
            ..
        }]
    ));

    let priest_guid = priest.guid;
    let mut timer = AuraScriptCtxLikeCpp::new(405_963, 0, priest_guid, priest);
    timer.max_duration_ms = 10_000;
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut timer);
    timer.max_duration_ms = 15_000;
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut timer);
    timer.amplitude_ms = 10_000;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut timer);
    assert!(matches!(
        timer.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 405_963,
            delta: -1,
            ..
        }]
    ));
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut timer);
    assert!(get_aura_script_state_like_cpp(priest_guid, 405_963, priest_guid).is_none());
    cleanup_all_aura_states_for_unit_like_cpp(priest_guid);
}

#[test]
fn divine_service_shadow_energize_empowered_renew_epiphany_and_devourer() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (33_110, "spell_pri_divine_service"),
        (122_121, "spell_pri_divine_star_shadow"),
        (120_644, "spell_pri_halo_shadow"),
        (391_339, "spell_pri_empowered_renew"),
        (414_553, "spell_pri_epiphany"),
        (415_673, "spell_pri_essence_devourer_heal"),
    ]);
    let mut priest = priest_player(9_040, 20_000, 30_000);
    priest.active_aura_spell_ids.push(391_233);
    let mut ally = priest_player(9_041, 15_000, 30_000);
    ally.active_aura_spell_ids.push(41_635);
    ally.active_aura_stacks.push((41_635, 5));
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut ds = SpellScriptCtxLikeCpp::new(33_110, priest.clone(), Some(ally.clone()), &mut st);
    ds.hit_heal = 1_000;
    run_spell(&reg, &store, Sh::CalcHealing, &mut ds);
    assert_eq!(ds.hit_heal, 1_200);

    let mut dstar = SpellScriptCtxLikeCpp::new(122_121, priest.clone(), None, &mut st);
    dstar.effect_index = 2;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dstar);
    assert!(dstar.prevent_default_effect);

    priest.power_type = PowerType::Insanity as u8;
    let mut halo = SpellScriptCtxLikeCpp::new(120_644, priest.clone(), None, &mut st);
    halo.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut halo);
    assert!(!halo.prevent_default_effect);

    let mut er = AuraScriptCtxLikeCpp::new(391_339, 0, priest.guid, priest.clone());
    er.target = Some(ally);
    er.proc_heal = 2_000;
    er.amount = 10;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut er);
    assert_single_cast(&er.actions, 391_359, Some(200));

    let mut epi = AuraScriptCtxLikeCpp::new(414_553, 0, priest.guid, priest.clone());
    epi.amount = 0;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut epi);
    assert!(!epi.allow_proc);
    epi.allow_proc = true;
    epi.amount = 100;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut epi);
    assert!(epi.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut epi);
    assert_eq!(epi.actions.len(), 2);
    assert!(matches!(
        epi.actions[0],
        ScriptActionLikeCpp::ResetCooldown {
            spell_id: 33_076,
            ..
        }
    ));
    assert_cast(&epi.actions[1], 414_556, None);

    let mut dev = SpellScriptCtxLikeCpp::new(415_673, priest, None, &mut st);
    dev.target_list = (9_041..9_045)
        .map(|low| ObjectGuid::create_player(1, low))
        .collect();
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut dev);
    assert_eq!(dev.target_list.len(), 1);
}

#[test]
fn evangelism_focused_mending_and_guardian_spirit() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (246_287, "spell_pri_evangelism"),
        (33_110, "spell_pri_focused_mending"),
        (47_788, "spell_pri_guardian_spirit"),
    ]);
    let mut priest = priest_player(9_050, 20_000, 30_000);
    priest.active_aura_spell_ids.push(372_354);
    let mut ally = priest_player(9_051, 10_000, 40_000);
    ally.active_aura_spell_ids.push(194_384);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut evang =
        SpellScriptCtxLikeCpp::new(246_287, priest.clone(), Some(ally.clone()), &mut st);
    evang.effect_value = 6;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut evang);
    assert!(matches!(
        evang.actions.as_slice(),
        [ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 194_384,
            duration_ms: 21_000,
            refresh_max: true,
            ..
        }]
    ));

    let mut fm_st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut fm = SpellScriptCtxLikeCpp::new(33_110, priest.clone(), Some(ally.clone()), &mut fm_st);
    fm.hit_heal = 1_000;
    run_spell(&reg, &store, Sh::CalcHealing, &mut fm);
    assert_eq!(fm.hit_heal, 1_450);

    let ally_guid = ally.guid;
    let mut gs = AuraScriptCtxLikeCpp::new(47_788, 1, priest.guid, ally);
    gs.amount = 40;
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut gs);
    assert_eq!(gs.amount, -1);
    gs.absorb_damage = 5_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorb, &mut gs);
    assert_eq!(gs.absorbed_amount, 0);
    assert!(gs.actions.is_empty());

    gs.absorb_damage = 12_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorb, &mut gs);
    assert_eq!(gs.absorbed_amount, 12_000);
    assert_eq!(gs.actions.len(), 2);
    assert!(matches!(
        gs.actions[0],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 47_788,
            remove_mode: 4,
            ..
        }
    ));
    assert_cast(&gs.actions[1], 48_153, Some(16_000));
    cleanup_all_aura_states_for_unit_like_cpp(ally_guid);
}

#[test]
fn holy_mending_holy_words_salvation_and_t6_trinket() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (391_154, "spell_pri_holy_mending"),
        (63_733, "spell_pri_holy_words"),
        (265_202, "spell_pri_holy_word_salvation"),
        (2_050, "spell_pri_holy_word_salvation_cooldown_reduction"),
        (40_438, "spell_pri_item_t6_trinket"),
    ]);
    let mut priest = priest_player(9_060, 20_000, 20_000);
    priest.known_spell_ids.push(265_202);
    let mut ally = priest_player(9_061, 15_000, 20_000);
    ally.active_aura_spell_ids.push(139);

    let mut hm = AuraScriptCtxLikeCpp::new(391_154, 0, priest.guid, priest.clone());
    hm.target = Some(ally.clone());
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut hm);
    assert!(hm.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut hm);
    assert_single_cast(&hm.actions, 391_156, None);

    for (proc_id, expected_spell, expected_delta) in [
        (2_060, 2_050, -6_000),
        (596, 34_861, -6_000),
        (139, 34_861, -2_000),
        (585, 88_625, -4_000),
    ] {
        let mut hw = AuraScriptCtxLikeCpp::new(63_733, 0, priest.guid, priest.clone());
        hw.proc_spell_id = proc_id;
        run_aura(&reg, &store, Ah::OnEffectProc, &mut hw);
        assert!(matches!(
            hw.actions.as_slice(),
            [ScriptActionLikeCpp::ModifyCooldown {
                spell_id,
                delta_ms,
                ..
            }] if *spell_id == expected_spell && *delta_ms == expected_delta
        ));
    }

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut salv = SpellScriptCtxLikeCpp::new(265_202, priest.clone(), Some(ally), &mut st);
    salv.effect_index = 1;
    salv.effect_value = 2;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut salv);
    assert_eq!(salv.actions.len(), 3);
    assert_cast(&salv.actions[0], 41_635, Some(1_000));
    assert!(matches!(
        salv.actions[1],
        ScriptActionLikeCpp::ModAuraStack {
            spell_id: 41_635,
            delta: 1,
            ..
        }
    ));
    assert_cast(&salv.actions[2], 139, None);

    let mut salv_cd = SpellScriptCtxLikeCpp::new(2_050, priest.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::AfterCast, &mut salv_cd);
    assert!(matches!(
        salv_cd.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyCooldown {
            spell_id: 265_202,
            delta_ms: -30_000,
            ..
        }]
    ));

    let mut t6 = AuraScriptCtxLikeCpp::new(40_438, 0, priest.guid, priest);
    t6.proc_type_mask = PROC_SPELL_TYPE_HEAL_LIKE_CPP | PROC_SPELL_TYPE_DAMAGE_LIKE_CPP;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t6);
    assert_eq!(t6.actions.len(), 2);
    assert_cast(&t6.actions[0], 40_440, None);
    assert_cast(&t6.actions[1], 40_441, None);
}

#[test]
fn leap_levitate_mind_bomb_and_painful_punishment() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (92_833, "spell_pri_leap_of_faith_effect_trigger"),
        (1_706, "spell_pri_levitate"),
        (205_369, "spell_pri_mind_bomb"),
        (390_686, "spell_pri_painful_punishment"),
    ]);
    let priest = priest_player(9_070, 20_000, 20_000);
    let ally = priest_player(9_071, 15_000, 20_000);
    let mut enemy = creature_snap(31_146, 9_070, 50_000);
    enemy.active_aura_spell_ids.extend([589, 204_213]);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut leap = SpellScriptCtxLikeCpp::new(92_833, priest.clone(), Some(ally.clone()), &mut st);
    leap.effect_value = 92_832;
    leap.hit_dest = Some((5.0, 6.0, 7.0));
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut leap);
    assert!(matches!(
        leap.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 92_832,
            dest: Some(_),
            triggered_flags: 0,
            ..
        }] if *caster == ally.guid && *target == priest.guid
    ));

    let mut levi = SpellScriptCtxLikeCpp::new(1_706, priest.clone(), Some(ally), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut levi);
    assert_single_cast(&levi.actions, 111_759, None);

    let mut bomb = AuraScriptCtxLikeCpp::new(205_369, 0, priest.guid, enemy.clone());
    bomb.remove_mode = 3;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut bomb);
    assert!(bomb.actions.is_empty());
    bomb.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut bomb);
    assert_single_cast(&bomb.actions, 226_943, None);

    let mut pp = AuraScriptCtxLikeCpp::new(390_686, 0, priest.guid, priest);
    pp.target = Some(enemy);
    pp.duration_ms = 10_000;
    pp.amount = 1_500;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut pp);
    assert_eq!(pp.actions.len(), 2);
    assert!(matches!(
        pp.actions[0],
        ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 589,
            duration_ms: 11_500,
            refresh_max: false,
            ..
        }
    ));
    assert!(matches!(
        pp.actions[1],
        ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 204_213,
            duration_ms: 11_500,
            refresh_max: false,
            ..
        }
    ));
}

#[test]
fn penance_dark_reprimand_channeled_and_power_leech_passive() {
    let reg = priest_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (47_540, "spell_pri_penance"),
        (400_169, "spell_pri_dark_reprimand"),
        (47_758, "spell_pri_penance_or_dark_reprimand_channeled"),
        (262_484, "spell_pri_power_leech_passive"),
        (284_621, "spell_pri_power_leech_passive"),
    ]);
    let mut priest = priest_player(9_080, 20_000, 20_000);
    let ally = priest_player(9_081, 18_000, 20_000);
    let mut enemy = creature_snap(31_146, 9_080, 50_000);
    enemy.x = -10.0;
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut behind =
        SpellScriptCtxLikeCpp::new(47_540, priest.clone(), Some(enemy.clone()), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut behind);
    assert_eq!(
        behind.custom_cast_result,
        Some(SpellCastResult::UnitNotInfront as u8)
    );
    enemy.is_alive = false;
    let mut dead_target =
        SpellScriptCtxLikeCpp::new(47_540, priest.clone(), Some(enemy.clone()), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut dead_target);
    assert_eq!(
        dead_target.custom_cast_result,
        Some(SpellCastResult::BadTargets as u8)
    );
    enemy.is_alive = true;
    enemy.x = 10.0;

    let expected_flags =
        TRIGGERED_IGNORE_GCD_LIKE_CPP | TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP;
    for (cast_spell, target_snap, expected_channel) in [
        (47_540, ally.clone(), 47_757),
        (47_540, enemy.clone(), 47_758),
        (400_169, ally, 400_171),
        (400_169, enemy, 373_129),
    ] {
        let mut ctx =
            SpellScriptCtxLikeCpp::new(cast_spell, priest.clone(), Some(target_snap), &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ctx);
        assert!(matches!(
            ctx.actions.as_slice(),
            [ScriptActionLikeCpp::CastSpell {
                spell_id,
                triggered_flags,
                ..
            }] if *spell_id == expected_channel && *triggered_flags == expected_flags
        ));
    }

    let mut chan = AuraScriptCtxLikeCpp::new(47_758, 0, priest.guid, priest.clone());
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut chan);
    assert!(matches!(
        chan.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 198_069,
            ..
        }]
    ));

    let fiend = creature_snap(19_668, 9_080, 5_000);
    let mindbender = creature_snap(62_982, 9_080, 5_000);
    priest.active_aura_spell_ids.push(415_479);

    let mut pl_disc = AuraScriptCtxLikeCpp::new(262_484, 0, priest.guid, fiend);
    pl_disc.target = Some(priest.clone());
    pl_disc.amount = 50;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut pl_disc);
    assert!(!pl_disc.allow_proc);
    pl_disc.allow_proc = true;
    pl_disc.proc_damage = 100;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut pl_disc);
    assert_eq!(pl_disc.actions.len(), 2);
    assert_cast(&pl_disc.actions[0], 343_727, Some(5));
    assert_cast(&pl_disc.actions[1], 415_673, None);

    priest.power_type = PowerType::Insanity as u8;
    let mut pl_shadow = AuraScriptCtxLikeCpp::new(284_621, 0, priest.guid, mindbender);
    pl_shadow.target = Some(priest);
    pl_shadow.proc_damage = 100;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut pl_shadow);
    assert_eq!(pl_shadow.actions.len(), 2);
    assert_cast(&pl_shadow.actions[0], 200_010, Some(2));
    assert_cast(&pl_shadow.actions[1], 415_676, None);
}
