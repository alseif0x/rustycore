// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 62 Druid `SpellScript` + `AuraScript` registrations
//! (`spell_druid.cpp`, all 69 C++ classes including all 5
//! `RegisterSpellAndAuraScriptPair` pairs).

use std::collections::HashSet;

use wow_constants::{Class, PowerType, ShapeShiftForm, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::classes::druid;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, DelayedScriptEventLikeCpp,
    ScriptActionLikeCpp, SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh,
    SpellScriptCtxLikeCpp, SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};

struct Harness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl Harness {
    fn new() -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        druid::register(&mut reg);
        let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
            (774, "spell_dru_abundance"),
            (774, "spell_dru_cultivation"),
            (774, "spell_dru_germination"),
            (22_812, "spell_dru_barkskin"),
            (50_334, "spell_dru_berserk"),
            (203_953, "spell_dru_brambles"),
            (155_835, "spell_dru_bristling_fur"),
            (768, "spell_dru_cat_form"),
            (1_850, "spell_dru_dash"),
            (203_974, "spell_dru_earthwarden"),
            (48_517, "spell_dru_eclipse_aura"),
            (79_577, "spell_dru_eclipse_dummy"),
            (329_910, "spell_dru_eclipse_ooc"),
            (145_205, "spell_dru_efflorescence"),
            (81_262, "spell_dru_efflorescence_dummy"),
            (81_269, "spell_dru_efflorescence_heal"),
            (81_269, "spell_dru_spring_blossoms"),
            (392_124, "spell_dru_embrace_of_the_dream"),
            (392_146, "spell_dru_embrace_of_the_dream_effect"),
            (339, "spell_dru_entangling_roots"),
            (22_568, "spell_dru_ferocious_bite"),
            (37_336, "spell_dru_forms_trinket"),
            (203_964, "spell_dru_galactic_guardian"),
            (24_858, "spell_dru_glyph_of_stars"),
            (210_706, "spell_dru_gore"),
            (99, "spell_dru_incapacitating_roar"),
            (117_679, "spell_dru_incarnation"),
            (33_891, "spell_dru_incarnation_tree_of_life"),
            (740, "spell_dru_inner_peace"),
            (29_166, "spell_dru_innervate"),
            (33_763, "spell_dru_lifebloom"),
            (155_580, "spell_dru_lunar_inspiration"),
            (392_315, "spell_dru_luxuriant_soil"),
            (8_921, "spell_dru_moonfire"),
            (16_864, "spell_dru_omen_of_clarity"),
            (392_303, "spell_dru_power_of_the_archdruid"),
            (5_215, "spell_dru_prowl"),
            (1_079, "spell_dru_rip"),
            (52_610, "spell_dru_savage_roar"),
            (164_812, "spell_dru_shooting_stars"),
            (106_839, "spell_dru_skull_bash"),
            (106_898, "spell_dru_stampeding_roar"),
            (50_286, "spell_dru_starfall_dummy"),
            (340_694, "spell_dru_sudden_ambush"),
            (93_402, "spell_dru_sunfire"),
            (61_336, "spell_dru_survival_instincts"),
            (40_121, "spell_dru_swift_flight_passive"),
            (28_744, "spell_dru_t3_6p_bonus"),
            (28_719, "spell_dru_t3_8p_bonus"),
            (37_288, "spell_dru_t4_2p_bonus"),
            (70_723, "spell_dru_t10_balance_4p_bonus"),
            (70_691, "spell_dru_t10_restoration_4p_bonus"),
            (70_664, "spell_dru_t10_restoration_4p_bonus_dummy"),
            (77_758, "spell_dru_thrash"),
            (192_090, "spell_dru_thrash_aura"),
            (1_066, "spell_dru_travel_form"),
            (783, "spell_dru_travel_form_dummy"),
            (252_216, "spell_dru_tiger_dash"),
            (48_438, "spell_dru_wild_growth"),
            (145_108, "spell_dru_yseras_gift"),
            (145_110, "spell_dru_yseras_gift_group_heal"),
        ]);
        Self { reg, store }
    }

    fn spell(&self, hook: Sh, ctx: &mut SpellScriptCtxLikeCpp<'_>) {
        dispatch_spell_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }

    fn aura(&self, hook: Ah, ctx: &mut AuraScriptCtxLikeCpp) {
        dispatch_aura_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }
}

fn druid_player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = Class::Druid as u8;
    snap.health = health;
    snap.max_health = max_health;
    snap.power_type = PowerType::Mana as u8;
    snap.power = 10_000;
    snap.max_power = 10_000;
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

fn actx(
    spell: u32,
    eff: u8,
    caster: ObjectGuid,
    owner: &UnitScriptSnapshotLikeCpp,
) -> AuraScriptCtxLikeCpp {
    AuraScriptCtxLikeCpp::new(spell, eff, caster, owner.clone())
}

fn sctx<'a>(
    spell: u32,
    caster: &UnitScriptSnapshotLikeCpp,
    target: Option<&UnitScriptSnapshotLikeCpp>,
    st: &'a mut SpellCastScriptStateLikeCpp,
) -> SpellScriptCtxLikeCpp<'a> {
    SpellScriptCtxLikeCpp::new(spell, caster.clone(), target.cloned(), st)
}

fn assert_cast(action: &ScriptActionLikeCpp, expected_spell: u32, expected_bp0: Option<i32>) {
    assert!(
        matches!(action, ScriptActionLikeCpp::CastSpell { spell_id, bp, .. } if *spell_id == expected_spell && bp[0] == expected_bp0),
        "expected CastSpell({expected_spell}, {expected_bp0:?}), got {action:?}"
    );
}

fn assert_one_cast(actions: &[ScriptActionLikeCpp], expected_spell: u32, bp0: Option<i32>) {
    assert_eq!(actions.len(), 1, "expected 1 action, got {actions:?}");
    assert_cast(&actions[0], expected_spell, bp0);
}

fn assert_remove(action: &ScriptActionLikeCpp, expected_spell: u32) {
    assert!(
        matches!(action, ScriptActionLikeCpp::RemoveAura { spell_id, .. } if *spell_id == expected_spell),
        "expected RemoveAura({expected_spell}), got {action:?}"
    );
}

fn assert_reset_cd(action: &ScriptActionLikeCpp, expected_spell: u32) {
    assert!(
        matches!(action, ScriptActionLikeCpp::ResetCooldown { spell_id, .. } if *spell_id == expected_spell),
        "expected ResetCooldown({expected_spell}), got {action:?}"
    );
}

fn assert_mod_stack(action: &ScriptActionLikeCpp, expected_spell: u32, expected_delta: i32) {
    assert!(
        matches!(action, ScriptActionLikeCpp::ModAuraStack { spell_id, delta, .. } if *spell_id == expected_spell && *delta == expected_delta),
        "expected ModAuraStack({expected_spell}, {expected_delta}), got {action:?}"
    );
}

fn assert_add_aura(action: &ScriptActionLikeCpp, expected_spell: u32, expected_stacks: u8) {
    assert!(
        matches!(action, ScriptActionLikeCpp::AddAura { spell_id, stacks, .. } if *spell_id == expected_spell && *stacks == Some(expected_stacks)),
        "expected AddAura({expected_spell}, {expected_stacks}), got {action:?}"
    );
}

fn assert_eclipse_delay(action: &ScriptActionLikeCpp, expected_spell: u32) {
    assert!(
        matches!(
            action,
            ScriptActionLikeCpp::ScheduleDelayedEvent {
                delay_ms: 1_000,
                event: DelayedScriptEventLikeCpp::InitializeEclipseCounters { spell_id, .. },
                ..
            } if *spell_id == expected_spell
        ),
        "expected InitializeEclipseCounters({expected_spell}), got {action:?}"
    );
}

#[test]
fn druid_registers_all_62_exact_script_names_and_all_5_pairs() {
    let h = Harness::new();
    assert_eq!(druid::SCRIPT_NAMES.len(), 62);
    assert_eq!(h.reg.len(), 62);
    let mut seen = HashSet::new();
    for &name in druid::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate Druid ScriptName: {name}");
        assert!(h.reg.contains(name), "missing Druid ScriptName: {name}");
    }
    for pair in [
        "spell_dru_entangling_roots",
        "spell_dru_savage_roar",
        "spell_dru_travel_form_dummy",
        "spell_dru_tiger_dash",
        "spell_dru_wild_growth",
    ] {
        let (_, b) = h.reg.get(pair).unwrap_or_else(|| panic!("missing {pair}"));
        assert!(b.has_spell() && b.has_aura(), "{pair} must be a pair");
    }
}

#[test]
fn simple_single_trigger_spell_and_aura_scripts() {
    let h = Harness::new();
    let mut druid = druid_player(800, 30_000, 30_000);
    druid.active_aura_spell_ids.extend([203_953, 70_718]);
    let enemy = creature_snap(31_146, 800, 50_000);
    let mut st = SpellCastScriptStateLikeCpp::default();
    for (spell, eff, hook, expected) in [
        (22_812, 2, Ah::OnEffectPeriodic, 213_709),
        (203_974, 0, Ah::OnEffectProc, 203_975),
        (33_891, 2, Ah::AfterEffectApply, 117_679),
        (155_580, 0, Ah::AfterEffectApply, 155_627),
        (16_864, 0, Ah::OnEffectProc, 70_721),
        (61_336, 0, Ah::AfterEffectApply, 50_322),
        (37_288, 0, Ah::OnEffectProc, 37_238),
    ] {
        let mut ctx = actx(spell, eff, druid.guid, &druid);
        h.aura(hook, &mut ctx);
        assert_one_cast(&ctx.actions, expected, None);
    }
    for (spell, expected) in [(8_921, 164_812), (93_402, 164_815), (77_758, 192_090)] {
        let mut ctx = sctx(spell, &druid, Some(&enemy), &mut st);
        h.spell(Sh::EffectHitTarget, &mut ctx);
        assert_one_cast(&ctx.actions, expected, None);
    }
    for (spell, form_spell) in [(99, 5_487), (106_898, 5_487), (5_215, 768), (252_216, 768)] {
        let mut ctx = sctx(spell, &druid, None, &mut st);
        h.spell(Sh::BeforeCast, &mut ctx);
        assert_one_cast(&ctx.actions, form_spell, None);
    }
}

#[test]
fn abundance_cultivation_brambles_bristling_cat_dash_berserk_and_tiger_dash() {
    let h = Harness::new();
    let mut caster = druid_player(801, 20_000, 20_000);
    caster
        .active_aura_spell_ids
        .extend([207_383, 207_640, 200_390]);
    let injured = druid_player(802, 10_000, 20_000);

    let mut abund = actx(774, 0, caster.guid, &injured);
    abund.target = Some(caster.clone());
    h.aura(Ah::AfterEffectApply, &mut abund);
    assert_one_cast(&abund.actions, 207_640, None);
    abund.actions.clear();
    abund.remove_mode = 0x08;
    h.aura(Ah::AfterEffectApply, &mut abund);
    assert!(matches!(
        abund.actions[0],
        ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 207_640,
            ..
        }
    ));
    abund.actions.clear();
    abund.remove_mode = 1;
    h.aura(Ah::AfterEffectRemove, &mut abund);
    assert_mod_stack(&abund.actions[0], 207_640, -1);

    let mut cult = actx(774, 0, caster.guid, &injured);
    cult.target = Some(caster.clone());
    h.aura(Ah::OnEffectPeriodic, &mut cult);
    assert_one_cast(&cult.actions, 200_389, None);

    let mut brambles = actx(203_953, 0, caster.guid, &caster);
    brambles.target = Some(creature_snap(31_146, 801, 50_000));
    brambles.amount = 500;
    brambles.absorb_damage = 800;
    h.aura(Ah::OnEffectAbsorb, &mut brambles);
    assert!(brambles.prevent_default_action && brambles.absorbed_amount == 500);
    h.aura(Ah::AfterEffectAbsorb, &mut brambles);
    assert_one_cast(&brambles.actions, 203_958, Some(500));

    let mut bear = druid_player(803, 50_000, 50_000);
    bear.power_type = PowerType::Rage as u8;
    bear.max_power = 1_000;
    let mut fur = actx(155_835, 0, bear.guid, &bear);
    fur.proc_damage = 5_000;
    h.aura(Ah::OnEffectProc, &mut fur);
    assert_one_cast(&fur.actions, 204_031, Some(100));

    let mut cat = actx(768, 0, bear.guid, &bear);
    h.aura(Ah::AfterEffectRemove, &mut cat);
    assert_remove(&cat.actions[0], 5_215);
    let mut dash = actx(1_850, 0, bear.guid, &bear);
    dash.amount = 70;
    h.aura(Ah::DoEffectCalcAmount, &mut dash);
    assert_eq!(dash.amount, 0);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut berserk = sctx(50_334, &bear, None, &mut st);
    h.spell(Sh::BeforeCast, &mut berserk);
    h.spell(Sh::AfterCast, &mut berserk);
    assert_cast(&berserk.actions[0], 5_487, None);
    assert_reset_cd(&berserk.actions[1], 33_917);
    assert_reset_cd(&berserk.actions[2], 77_758);
    assert_reset_cd(&berserk.actions[3], 6_795);

    let mut td = actx(252_216, 1, bear.guid, &bear);
    td.amount = 25;
    h.aura(Ah::OnEffectPeriodic, &mut td);
    h.aura(Ah::OnEffectPeriodic, &mut td);
    assert!(matches!(
        td.actions[1],
        ScriptActionLikeCpp::ChangeAuraEffectAmount {
            effect_index: 0,
            new_amount: 150,
            ..
        }
    ));
    h.aura(Ah::AfterEffectRemove, &mut td);
    assert!(get_aura_script_state_like_cpp(bear.guid, 252_216, bear.guid).is_none());
    cleanup_all_aura_states_for_unit_like_cpp(bear.guid);
}

#[test]
fn eclipse_dummy_delayed_init_procs_ooc_and_eclipse_aura_cycle() {
    let h = Harness::new();
    let mut druid = druid_player(805, 25_000, 25_000);
    druid.active_aura_spell_ids.push(79_577);

    let mut dummy = actx(79_577, 0, druid.guid, &druid);
    dummy.amount = 2;
    h.aura(Ah::AfterEffectApply, &mut dummy);
    assert_eq!(dummy.actions.len(), 2);
    assert_eclipse_delay(&dummy.actions[0], 326_053);
    assert_eclipse_delay(&dummy.actions[1], 326_055);
    dummy.actions.clear();
    dummy.entering_combat = false;
    h.aura(Ah::OnEnterLeaveCombat, &mut dummy);
    assert_one_cast(&dummy.actions, 329_910, None);

    let mut ooc = actx(329_910, 0, druid.guid, &druid);
    h.aura(Ah::OnEffectPeriodic, &mut ooc);
    assert_add_aura(&ooc.actions[0], 326_053, 2);
    assert_add_aura(&ooc.actions[1], 326_055, 2);

    let mut cnt = druid.clone();
    cnt.active_aura_spell_ids.extend([326_053, 326_055]);
    cnt.active_aura_stacks.extend([(326_053, 2), (326_055, 2)]);
    let mut p2 = actx(79_577, 0, druid.guid, &cnt);
    p2.proc_spell_id = 2_912;
    h.aura(Ah::OnProc, &mut p2);
    assert_mod_stack(&p2.actions[0], 326_053, -1);

    cnt.active_aura_stacks = vec![(326_053, 1), (326_055, 2)];
    let mut p1 = actx(79_577, 0, druid.guid, &cnt);
    p1.proc_spell_id = 194_153;
    h.aura(Ah::OnProc, &mut p1);
    assert_cast(&p1.actions[0], 48_517, None);
    assert_remove(&p1.actions[1], 326_053);
    assert_remove(&p1.actions[2], 326_055);

    let mut solar_rm = actx(48_517, 0, druid.guid, &druid);
    h.aura(Ah::AfterEffectRemove, &mut solar_rm);
    assert_add_aura(&solar_rm.actions[0], 326_055, 2);
    dummy.actions.clear();
    h.aura(Ah::AfterEffectRemove, &mut dummy);
    assert_eq!(dummy.actions.len(), 2);
    cleanup_all_aura_states_for_unit_like_cpp(druid.guid);
}

#[test]
fn efflorescence_embrace_entangling_roots_and_ferocious_bite() {
    let h = Harness::new();
    let mut druid = druid_player(806, 30_000, 30_000);
    druid.active_aura_spell_ids.extend([207_385, 102_543]);
    druid.power_type = PowerType::Energy as u8;
    druid.power = 12;
    let summon = creature_snap(47_649, 806, 100);
    let enemy = creature_snap(31_146, 806, 50_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut eff = sctx(145_205, &druid, Some(&summon), &mut st);
    eff.effect_index = 2;
    h.spell(Sh::EffectLaunch, &mut eff);
    h.spell(Sh::AfterCast, &mut eff);
    assert_cast(&eff.actions[1], 81_262, None);

    let mut eff_d = actx(81_262, 0, druid.guid, &summon);
    h.aura(Ah::OnEffectPeriodic, &mut eff_d);
    assert_one_cast(&eff_d.actions, 81_269, None);

    let mut eff_h = sctx(81_269, &druid, Some(&druid), &mut st);
    eff_h.target_list = (1..=6)
        .map(|i| ObjectGuid::create_player(1, 900 + i))
        .collect();
    h.spell(Sh::ObjectAreaTargetSelect, &mut eff_h);
    h.spell(Sh::EffectHitTarget, &mut eff_h);
    assert_eq!(eff_h.target_list.len(), 3);
    assert_one_cast(&eff_h.actions, 207_386, None);

    let mut embrace = actx(392_124, 0, druid.guid, &druid);
    embrace.amount = 100;
    h.aura(Ah::DoCheckEffectProc, &mut embrace);
    h.aura(Ah::OnEffectProc, &mut embrace);
    assert!(embrace.allow_proc);
    assert_one_cast(&embrace.actions, 392_146, None);

    let mut ally = druid_player(807, 20_000, 20_000);
    ally.active_aura_spell_ids.push(774);
    let mut emb = sctx(392_146, &druid, Some(&ally), &mut st);
    emb.target_list = vec![druid.guid, ally.guid];
    h.spell(Sh::ObjectAreaTargetSelect, &mut emb);
    h.spell(Sh::EffectHitTarget, &mut emb);
    assert_eq!(emb.target_list, vec![ally.guid]);
    assert_one_cast(&emb.actions, 392_147, None);

    let mut roots = sctx(339, &druid, Some(&enemy), &mut st);
    roots.effect_index = 1;
    roots.target_list = vec![enemy.guid];
    h.spell(Sh::ObjectTargetSelect, &mut roots);
    assert!(roots.target.is_none() && roots.target_list.is_empty());
    let mut roots_a = actx(339, 0, druid.guid, &enemy);
    roots_a.proc_spell_id = 102_359;
    h.aura(Ah::DoCheckProc, &mut roots_a);
    assert!(!roots_a.allow_proc);

    let mut fb_st = SpellCastScriptStateLikeCpp::default();
    let mut fb = sctx(22_568, &druid, Some(&enemy), &mut fb_st);
    fb.effect_index = 1;
    fb.effect_value = 24;
    h.spell(Sh::EffectLaunchTarget, &mut fb);
    h.spell(Sh::EffectHitTarget, &mut fb);
    assert_eq!(fb.effect_value, 12);
    fb.effect_index = 0;
    fb.hit_damage = 1_500;
    h.spell(Sh::EffectHitTarget, &mut fb);
    assert_eq!(fb.hit_damage, 3_000);
}

#[test]
fn trinket_galactic_germination_glyph_gore_innervate_and_lifebloom() {
    let h = Harness::new();
    let mut druid = druid_player(808, 30_000, 30_000);
    druid.shapeshift_form = ShapeShiftForm::CatForm as u8;
    druid
        .active_aura_spell_ids
        .extend([155_675, 114_301, 326_228]);
    let enemy = creature_snap(31_146, 808, 40_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut trink = actx(37_336, 0, druid.guid, &druid);
    h.aura(Ah::DoCheckProc, &mut trink);
    h.aura(Ah::OnEffectProc, &mut trink);
    assert!(trink.allow_proc);
    assert_one_cast(&trink.actions, 37_341, None);

    let mut gg = actx(203_964, 0, druid.guid, &druid);
    gg.target = Some(enemy);
    gg.proc_damage = 400;
    h.aura(Ah::OnEffectProc, &mut gg);
    assert_cast(&gg.actions[0], 164_812, None);
    assert_cast(&gg.actions[1], 213_708, None);

    let mut ally = druid_player(809, 25_000, 25_000);
    ally.active_aura_spell_ids.push(774);
    let mut germ = sctx(774, &druid, Some(&ally), &mut st);
    h.spell(Sh::ObjectTargetSelect, &mut germ);
    assert!(germ.target.is_none());
    assert_one_cast(&germ.actions, 155_777, None);

    let mut stars = actx(24_858, 1, druid.guid, &druid);
    h.aura(Ah::OnEffectApply, &mut stars);
    assert_one_cast(&stars.actions, 114_302, None);
    stars.actions.clear();
    h.aura(Ah::OnEffectRemove, &mut stars);
    assert_remove(&stars.actions[0], 114_302);

    let mut gore = actx(210_706, 0, druid.guid, &druid);
    gore.amount = 100;
    h.aura(Ah::DoCheckEffectProc, &mut gore);
    h.aura(Ah::OnEffectProc, &mut gore);
    assert!(gore.allow_proc);
    assert_cast(&gore.actions[0], 93_622, None);
    assert_reset_cd(&gore.actions[1], 33_917);

    let mut inc = actx(117_679, 0, druid.guid, &druid);
    h.aura(Ah::AfterEffectRemove, &mut inc);
    assert_remove(&inc.actions[0], 33_891);
    let mut tranq = sctx(740, &druid, Some(&druid), &mut st);
    tranq.effect_index = 3;
    h.spell(Sh::ObjectTargetSelect, &mut tranq);
    assert!(tranq.target.is_none());

    let mut warrior = druid_player(810, 30_000, 30_000);
    warrior.class_id = Class::Warrior as u8;
    let mut inn_bad = sctx(29_166, &druid, Some(&warrior), &mut st);
    h.spell(Sh::CheckCast, &mut inn_bad);
    assert_eq!(
        inn_bad.custom_cast_result,
        Some(SpellCastResult::BadTargets as u8)
    );
    let mut priest = druid_player(811, 25_000, 25_000);
    priest.class_id = Class::Priest as u8;
    priest.active_aura_spell_ids.push(137_031);
    let mut inn_ok = sctx(29_166, &druid, Some(&priest), &mut st);
    h.spell(Sh::CheckCast, &mut inn_ok);
    h.spell(Sh::OnHit, &mut inn_ok);
    assert!(inn_ok.custom_cast_result.is_none());
    assert_one_cast(&inn_ok.actions, 29_166, Some(-50));

    let t6 = druid::item_t6_trinket_proc_entry;
    assert_eq!(t6(2_912), Some((40_445, 25)));
    assert_eq!(t6(774), Some((40_446, 25)));
    assert_eq!(t6(33_917), Some((40_452, 40)));
    let mut lb = actx(33_763, 0, druid.guid, &priest);
    lb.remove_mode = 5;
    h.aura(Ah::AfterEffectRemove, &mut lb);
    assert_one_cast(&lb.actions, 33_778, None);
}

#[test]
fn rip_savage_roar_skull_bash_starfall_and_passives() {
    let h = Harness::new();
    let mut druid = druid_player(814, 25_000, 30_000);
    druid.combo_points = 5;
    druid.attack_power = 4_000;
    druid
        .active_aura_spell_ids
        .extend([34_241, 392_302, 202_342]);
    druid.known_spell_ids.push(90_265);
    let ally = druid_player(815, 20_000, 20_000);
    let enemy = creature_snap(31_146, 814, 60_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut rip = actx(1_079, 0, druid.guid, &enemy);
    rip.target = Some(druid.clone());
    rip.amount = 100;
    h.aura(Ah::DoEffectCalcAmount, &mut rip);
    assert!(!rip.can_be_recalculated && rip.amount == 335);

    let mut sr = sctx(52_610, &druid, None, &mut st);
    h.spell(Sh::CheckCast, &mut sr);
    assert_eq!(
        sr.custom_cast_result,
        Some(SpellCastResult::OnlyShapeshift as u8)
    );
    let mut sr_a = actx(52_610, 1, druid.guid, &druid);
    h.aura(Ah::AfterEffectApply, &mut sr_a);
    assert_one_cast(&sr_a.actions, 62_071, None);
    sr_a.actions.clear();
    h.aura(Ah::AfterEffectRemove, &mut sr_a);
    assert_remove(&sr_a.actions[0], 62_071);

    let mut sb = sctx(106_839, &druid, Some(&enemy), &mut st);
    h.spell(Sh::EffectHitTarget, &mut sb);
    assert_cast(&sb.actions[0], 221_514, None);
    assert_cast(&sb.actions[1], 93_985, None);

    let mut moonkin = druid.clone();
    moonkin.shapeshift_form = ShapeShiftForm::MoonkinForm as u8;
    let mut star = sctx(50_286, &moonkin, Some(&enemy), &mut st);
    star.target_list = (1..=5)
        .map(|i| ObjectGuid::create_creature_like_cpp(1, 0, 31_146, 950 + i))
        .collect();
    star.effect_value = 50_288;
    h.spell(Sh::ObjectAreaTargetSelect, &mut star);
    h.spell(Sh::EffectHitTarget, &mut star);
    assert_eq!(star.target_list.len(), 2);
    assert_one_cast(&star.actions, 50_288, None);
    let mut bear = druid.clone();
    bear.shapeshift_form = ShapeShiftForm::BearForm as u8;
    let mut star_rm = sctx(50_286, &bear, Some(&enemy), &mut st);
    h.spell(Sh::EffectHitTarget, &mut star_rm);
    assert_remove(&star_rm.actions[0], 48_505);

    let mut pota = actx(392_303, 0, druid.guid, &druid);
    pota.target = Some(ally.clone());
    pota.proc_spell_id = 774;
    h.aura(Ah::OnEffectProc, &mut pota);
    assert_one_cast(&pota.actions, 774, None);
    let mut soil = actx(392_315, 0, druid.guid, &druid);
    soil.target = Some(ally);
    soil.amount = 100;
    h.aura(Ah::OnEffectProc, &mut soil);
    assert_one_cast(&soil.actions, 774, None);

    let mut sa = actx(340_694, 0, druid.guid, &druid);
    sa.proc_spell_id = 1_079;
    sa.amount = 20;
    h.aura(Ah::DoCheckEffectProc, &mut sa);
    assert!(sa.allow_proc);
    let mut sfp = actx(40_121, 1, druid.guid, &druid);
    sfp.amount = 280;
    h.aura(Ah::DoEffectCalcAmount, &mut sfp);
    assert_eq!(sfp.amount, 310);

    with_aura_script_state_mut_like_cpp(druid.guid, 202_342, druid.guid, |s| s.i32_slots[0] = 100);
    let mut ss = actx(164_812, 1, druid.guid, &enemy);
    ss.target = Some(druid.clone());
    h.aura(Ah::OnEffectPeriodic, &mut ss);
    assert_one_cast(&ss.actions, 202_497, None);
    cleanup_all_aura_states_for_unit_like_cpp(druid.guid);
}

#[test]
fn tier_bonuses_and_thrash() {
    let h = Harness::new();
    let mut druid = druid_player(818, 25_000, 30_000);
    druid.active_aura_spell_ids.push(203_962);
    let ally = druid_player(819, 20_000, 20_000);
    let enemy = creature_snap(31_146, 818, 60_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut t3_6 = actx(28_744, 0, druid.guid, &druid);
    t3_6.target = Some(ally.clone());
    h.aura(Ah::OnEffectProc, &mut t3_6);
    assert_one_cast(&t3_6.actions, 28_750, None);
    let mut t3_8 = actx(28_719, 0, druid.guid, &druid);
    t3_8.proc_spell_id = 48_378;
    t3_8.amount = 30;
    h.aura(Ah::OnEffectProc, &mut t3_8);
    assert_one_cast(&t3_8.actions, 28_742, Some(384));

    let mut t10_b = actx(70_723, 0, druid.guid, &druid);
    t10_b.target = Some(enemy.clone());
    t10_b.proc_damage = 10_000;
    t10_b.amount = 7;
    h.aura(Ah::OnEffectProc, &mut t10_b);
    assert_one_cast(&t10_b.actions, 71_023, Some(350));

    let mut t10_solo = sctx(70_691, &druid, None, &mut st);
    h.spell(Sh::ObjectAreaTargetSelect, &mut t10_solo);
    assert_eq!(t10_solo.target_list, vec![druid.guid]);
    let mut grp_st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut t10_empty = sctx(70_691, &druid, Some(&ally), &mut grp_st);
    t10_empty.target_list = vec![ally.guid];
    h.spell(Sh::ObjectAreaTargetSelect, &mut t10_empty);
    assert_eq!(
        t10_empty.custom_cast_result,
        Some(SpellCastResult::DontReport as u8)
    );
    let mut t10_d = actx(70_664, 0, druid.guid, &druid);
    t10_d.proc_spell_id = 774;
    t10_d.proc_heal = 1_200;
    t10_d.target = Some(ally.clone());
    h.aura(Ah::DoCheckProc, &mut t10_d);
    h.aura(Ah::OnEffectProc, &mut t10_d);
    assert!(t10_d.allow_proc);
    assert_one_cast(&t10_d.actions, 70_691, Some(1_200));

    let mut thrash_a = actx(192_090, 0, druid.guid, &enemy);
    thrash_a.target = Some(druid.clone());
    h.aura(Ah::OnEffectPeriodic, &mut thrash_a);
    assert_one_cast(&thrash_a.actions, 203_961, None);
}

#[test]
fn travel_form_wild_growth_and_yseras_gift() {
    let h = Harness::new();
    let mut druid = druid_player(820, 25_000, 30_000);
    druid
        .active_aura_spell_ids
        .extend([33_891, 70_658, 276_012]);
    druid.known_spell_ids.push(34_091);
    let ally = druid_player(821, 20_000, 20_000);

    let tf = druid::travel_form_get_form_spell_id;
    assert_eq!(tf(&druid, 0, 0, false), 40_120);
    assert_eq!(tf(&druid, 1, 0, false), 1_066);
    let mut in_st = SpellCastScriptStateLikeCpp {
        flag_bits: 1 << 1,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut tf_in = sctx(783, &druid, None, &mut in_st);
    h.spell(Sh::CheckCast, &mut tf_in);
    assert_eq!(
        tf_in.custom_cast_result,
        Some(SpellCastResult::OnlyOutdoors as u8)
    );

    let mut tf_d = actx(783, 0, druid.guid, &druid);
    h.aura(Ah::OnEffectApply, &mut tf_d);
    assert_one_cast(&tf_d.actions, 40_120, None);
    tf_d.actions.clear();
    h.aura(Ah::AfterEffectRemove, &mut tf_d);
    assert_eq!(tf_d.actions.len(), 4);
    let mut tf_aq = actx(1_066, 0, druid.guid, &druid);
    tf_aq.remove_mode = 2;
    h.aura(Ah::OnEffectRemove, &mut tf_aq);
    h.aura(Ah::AfterEffectRemove, &mut tf_aq);
    assert_one_cast(&tf_aq.actions, 40_120, None);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut wg = sctx(48_438, &druid, None, &mut st);
    wg.target_list = (1..=10)
        .map(|i| ObjectGuid::create_player(1, 960 + i))
        .collect();
    h.spell(Sh::ObjectAreaTargetSelect, &mut wg);
    assert_eq!(wg.target_list.len(), 7);
    let mut wg_a = actx(48_438, 0, druid.guid, &ally);
    wg_a.target = Some(druid.clone());
    wg_a.amount = 1_000;
    h.aura(Ah::OnEffectUpdatePeriodic, &mut wg_a);
    assert_eq!(wg_a.amount, 1_060);
    h.aura(Ah::OnEffectUpdatePeriodic, &mut wg_a);
    assert_eq!(wg_a.amount, 1_046);
    h.aura(Ah::AfterEffectRemove, &mut wg_a);

    let mut yg = actx(145_108, 0, druid.guid, &druid);
    yg.amount = 3;
    h.aura(Ah::OnEffectPeriodic, &mut yg);
    assert_one_cast(&yg.actions, 145_109, Some(900));
    let full = druid_player(822, 30_000, 30_000);
    let mut yg_f = actx(145_108, 0, full.guid, &full);
    yg_f.amount = 3;
    h.aura(Ah::OnEffectPeriodic, &mut yg_f);
    assert_one_cast(&yg_f.actions, 145_110, Some(900));
    let mut yg_g = sctx(145_110, &full, None, &mut st);
    yg_g.target_list = (1..=4)
        .map(|i| ObjectGuid::create_player(1, 980 + i))
        .collect();
    h.spell(Sh::ObjectAreaTargetSelect, &mut yg_g);
    assert_eq!(yg_g.target_list.len(), 1);
    cleanup_all_aura_states_for_unit_like_cpp(druid.guid);
}
