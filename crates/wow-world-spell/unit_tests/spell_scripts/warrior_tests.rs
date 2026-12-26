// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral parity tests for all 27 Warrior spell and aura
//! scripts (`spell_warrior.cpp`, Wave `P2.246`).

use std::collections::HashSet;

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::classes::warrior::{
    self, AURA_REMOVE_BY_DEFAULT, SPELL_VISUAL_BLAZING_CHARGE, SPELL_WARRIOR_BLOODTHIRST_HEAL,
    SPELL_WARRIOR_CHARGE_EFFECT, SPELL_WARRIOR_CHARGE_EFFECT_BLAZING_TRAIL,
    SPELL_WARRIOR_CHARGE_PAUSE_RAGE_DECAY, SPELL_WARRIOR_CHARGE_ROOT_EFFECT,
    SPELL_WARRIOR_CHARGE_SLOW_EFFECT, SPELL_WARRIOR_COLOSSUS_SMASH,
    SPELL_WARRIOR_COLOSSUS_SMASH_AURA, SPELL_WARRIOR_CRITICAL_THINKING_ENERGIZE,
    SPELL_WARRIOR_EXECUTE, SPELL_WARRIOR_FUELED_BY_VIOLENCE_HEAL,
    SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP, SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP_BUFF,
    SPELL_WARRIOR_GLYPH_OF_THE_BLAZING_TRAIL, SPELL_WARRIOR_HEROIC_LEAP_JUMP,
    SPELL_WARRIOR_IGNORE_PAIN, SPELL_WARRIOR_IMPENDING_VICTORY,
    SPELL_WARRIOR_IMPENDING_VICTORY_HEAL, SPELL_WARRIOR_IMPROVED_HEROIC_LEAP,
    SPELL_WARRIOR_IN_FOR_THE_KILL, SPELL_WARRIOR_IN_FOR_THE_KILL_HASTE,
    SPELL_WARRIOR_MORTAL_STRIKE, SPELL_WARRIOR_MORTAL_WOUNDS, SPELL_WARRIOR_RALLYING_CRY,
    SPELL_WARRIOR_SHIELD_BLOCK_AURA, SPELL_WARRIOR_SHIELD_CHARGE_EFFECT, SPELL_WARRIOR_SHIELD_SLAM,
    SPELL_WARRIOR_SHIELD_SLAM_MARKER, SPELL_WARRIOR_SHOCKWAVE_STUN, SPELL_WARRIOR_STOICISM,
    SPELL_WARRIOR_STORM_BOLT_STUN, SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_1,
    SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_2, SPELL_WARRIOR_TAUNT,
    SPELL_WARRIOR_TRAUMA_EFFECT, SPELL_WARRIOR_VICTORIOUS, SPELL_WARRIOR_VICTORY_RUSH_HEAL,
    TRIGGERED_IGNORE_CAST_IN_PROGRESS,
};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as AHook, AuraScriptCtxLikeCpp as AuraCtx, ScriptActionLikeCpp as Action,
    SpellCastScriptStateLikeCpp as CastState, SpellHookKindLikeCpp as SHook,
    SpellScriptCtxLikeCpp as SpellCtx, SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    dispatch_aura_hook_with_registry_like_cpp, dispatch_spell_hook_with_registry_like_cpp,
    get_aura_script_state_like_cpp,
};

const ALL_27: [(u32, &str, bool, bool); 27] = [
    (23_881, "spell_warr_bloodthirst", true, false),
    (384_036, "spell_warr_brutal_vitality", false, true),
    (100, "spell_warr_charge", true, false),
    (126_661, "spell_warr_charge_drop_fire_periodic", false, true),
    (218_104, "spell_warr_charge_effect", true, false),
    (167_105, "spell_warr_colossus_smash", true, false),
    (389_306, "spell_warr_critical_thinking", false, true),
    (236_279, "spell_warr_devastator", false, true),
    (383_103, "spell_warr_fueled_by_violence", false, true),
    (6_544, "spell_warr_heroic_leap", true, false),
    (178_368, "spell_warr_heroic_leap_jump", true, false),
    (202_168, "spell_warr_impending_victory", true, false),
    (5_246, "spell_warr_intimidating_shout", true, false),
    (70_844, "spell_warr_item_t10_prot_4p_bonus", false, true),
    (12_294, "spell_warr_mortal_strike", true, false),
    (97_462, "spell_warr_rallying_cry", true, false),
    (2_565, "spell_warr_shield_block", true, false),
    (385_952, "spell_warr_shield_charge", true, false),
    (46_968, "spell_warr_shockwave", true, false),
    (107_570, "spell_warr_storm_bolt", true, false),
    (384_041, "spell_warr_strategist", false, true),
    (52_437, "spell_warr_sudden_death", false, true),
    (12_328, "spell_warr_sweeping_strikes", false, true),
    (215_538, "spell_warr_trauma", false, true),
    (28_845, "spell_warr_t3_prot_8p_bonus", false, true),
    (32_215, "spell_warr_victorious_state", false, true),
    (34_428, "spell_warr_victory_rush", true, false),
];

struct Harness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl Harness {
    fn all() -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        warrior::register(&mut reg);
        let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp(
            ALL_27.iter().map(|&(sid, name, _, _)| (sid, name)),
        );
        Self { reg, store }
    }

    fn spell(&self, hook: SHook, ctx: &mut SpellCtx<'_>) {
        let _ = dispatch_spell_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }

    fn aura(&self, hook: AHook, ctx: &mut AuraCtx) {
        let _ = dispatch_aura_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }
}

fn player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut s = UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    s.health = health;
    s.max_health = max_health;
    s
}

fn creature(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut s = UnitScriptSnapshotLikeCpp::minimal_like_cpp(
        ObjectGuid::create_creature_like_cpp(1, 0, 12_345, low),
        0,
    );
    s.health = health;
    s.max_health = max_health;
    s
}

fn cast_eq(act: &Action, target: ObjectGuid, spell: u32) {
    match act {
        Action::CastSpell {
            target: t,
            spell_id,
            bp,
            ..
        } => {
            assert_eq!((*t, *spell_id, bp[0]), (target, spell, None));
        }
        other => panic!("expected CastSpell({spell}), got {other:?}"),
    }
}

fn cast_bp0(act: &Action, target: ObjectGuid, spell: u32, bp0: i32) {
    match act {
        Action::CastSpell {
            target: t,
            spell_id,
            bp,
            ..
        } => {
            assert_eq!((*t, *spell_id, bp[0]), (target, spell, Some(bp0)));
        }
        other => panic!("expected CastSpell({spell}, bp0={bp0}), got {other:?}"),
    }
}

fn reset_eq(act: &Action, target: ObjectGuid, spell: u32) {
    assert_eq!(
        *act,
        Action::ResetCooldown {
            target,
            spell_id: spell
        }
    );
}

#[test]
fn warrior_registers_all_27_exact_script_names_and_kinds() {
    assert_eq!(warrior::SCRIPT_NAMES.len(), 27);
    let unique: HashSet<&str> = warrior::SCRIPT_NAMES.iter().copied().collect();
    assert_eq!(unique.len(), 27);
    let h = Harness::all();
    assert_eq!(h.reg.len(), 27);

    for (idx, (_, name, has_spell, has_aura)) in ALL_27.iter().enumerate() {
        assert_eq!(warrior::SCRIPT_NAMES[idx], *name);
        let (_, b) = h.reg.get(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!((b.has_spell(), b.has_aura()), (*has_spell, *has_aura));
    }
}

#[test]
fn bloodthirst_mortal_strike_shield_block_shield_charge_and_storm_bolt() {
    let h = Harness::all();
    let caster = player(101, 5_000, 10_000);
    let target = creature(201, 8_000, 8_000);

    let mut st = CastState::default();
    let mut bt = SpellCtx::new(23_881, caster.clone(), Some(target.clone()), &mut st);
    h.spell(SHook::EffectHit, &mut bt);
    assert!(bt.actions.is_empty());
    bt.effect_index = 3;
    h.spell(SHook::EffectHit, &mut bt);
    cast_eq(&bt.actions[0], caster.guid, SPELL_WARRIOR_BLOODTHIRST_HEAL);

    for (sid, eff, want, self_cast) in [
        (12_294, 0, SPELL_WARRIOR_MORTAL_WOUNDS, false),
        (2_565, 0, SPELL_WARRIOR_SHIELD_BLOCK_AURA, true),
        (385_952, 0, SPELL_WARRIOR_SHIELD_CHARGE_EFFECT, false),
        (107_570, 1, SPELL_WARRIOR_STORM_BOLT_STUN, false),
    ] {
        let mut s = CastState::default();
        let mut c = SpellCtx::new(sid, caster.clone(), Some(target.clone()), &mut s);
        c.effect_index = eff;
        h.spell(SHook::EffectHitTarget, &mut c);
        let t = if self_cast { caster.guid } else { target.guid };
        cast_eq(&c.actions[0], t, want);
    }
}

#[test]
fn charge_blazing_trail_charge_effect_and_drop_fire_periodic() {
    let h = Harness::all();
    let mut caster = player(102, 10_000, 10_000);
    let target = creature(202, 10_000, 10_000);

    let mut st = CastState::default();
    let mut c = SpellCtx::new(100, caster.clone(), Some(target.clone()), &mut st);
    h.spell(SHook::EffectHitTarget, &mut c);
    cast_eq(&c.actions[0], target.guid, SPELL_WARRIOR_CHARGE_EFFECT);

    caster
        .active_aura_spell_ids
        .push(SPELL_WARRIOR_GLYPH_OF_THE_BLAZING_TRAIL);
    let mut st2 = CastState::default();
    let mut c2 = SpellCtx::new(100, caster.clone(), Some(target.clone()), &mut st2);
    h.spell(SHook::EffectHitTarget, &mut c2);
    cast_eq(
        &c2.actions[0],
        target.guid,
        SPELL_WARRIOR_CHARGE_EFFECT_BLAZING_TRAIL,
    );

    let mut est = CastState::default();
    let mut e = SpellCtx::new(218_104, caster.clone(), Some(target.clone()), &mut est);
    h.spell(SHook::EffectLaunchTarget, &mut e);
    assert_eq!(e.actions.len(), 3);
    cast_bp0(
        &e.actions[0],
        caster.guid,
        SPELL_WARRIOR_CHARGE_PAUSE_RAGE_DECAY,
        0,
    );
    assert!(matches!(
        e.actions[0],
        Action::CastSpell {
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            ..
        }
    ));
    cast_eq(&e.actions[1], target.guid, SPELL_WARRIOR_CHARGE_ROOT_EFFECT);
    cast_eq(&e.actions[2], target.guid, SPELL_WARRIOR_CHARGE_SLOW_EFFECT);

    let mut fire = AuraCtx::new(126_661, 0, caster.guid, caster.clone());
    fire.amplitude_ms = 250;
    h.aura(AHook::OnEffectPeriodic, &mut fire);
    assert!(fire.prevent_default_action);
    let saved = get_aura_script_state_like_cpp(caster.guid, 126_661, caster.guid).expect("saved");
    let visual_i32 = i32::try_from(SPELL_VISUAL_BLAZING_CHARGE).expect("visual id fits i32");
    assert_eq!(saved.i32_slots, [visual_i32, 0, 60, 120, 180, 240]);
    h.aura(AHook::AfterEffectRemove, &mut fire);
    assert!(get_aura_script_state_like_cpp(caster.guid, 126_661, caster.guid).is_none());
}

#[test]
fn colossus_smash_in_for_the_kill_base_and_execute_haste() {
    let h = Harness::all();
    let mut caster = player(103, 10_000, 10_000);
    caster
        .active_aura_spell_ids
        .push(SPELL_WARRIOR_IN_FOR_THE_KILL);

    for (hp, bp0) in [(5_000_u64, 10_i32), (1_500_u64, 20_i32)] {
        let target = creature(203, hp, 10_000);
        let mut st = CastState::default();
        let mut hit = SpellCtx::new(167_105, caster.clone(), Some(target.clone()), &mut st);
        h.spell(SHook::OnHit, &mut hit);
        cast_eq(
            &hit.actions[0],
            target.guid,
            SPELL_WARRIOR_COLOSSUS_SMASH_AURA,
        );

        let mut after = SpellCtx::new(167_105, caster.clone(), None, &mut st);
        h.spell(SHook::AfterCast, &mut after);
        cast_bp0(
            &after.actions[0],
            caster.guid,
            SPELL_WARRIOR_IN_FOR_THE_KILL_HASTE,
            bp0,
        );
    }
}

#[test]
fn brutal_vitality_fueled_by_violence_and_critical_thinking() {
    let h = Harness::all();
    let mut owner = player(104, 10_000, 10_000);
    owner.active_aura_spell_ids.push(SPELL_WARRIOR_IGNORE_PAIN);

    let mut bv = AuraCtx::new(384_036, 0, owner.guid, owner.clone());
    bv.amount = 10;
    bv.proc_damage = 1_500;
    h.aura(AHook::AfterEffectProc, &mut bv);
    bv.proc_damage = 500;
    h.aura(AHook::AfterEffectProc, &mut bv);
    h.aura(AHook::OnEffectPeriodic, &mut bv);
    assert_eq!(
        bv.actions,
        vec![Action::ChangeAuraEffectAmount {
            target: owner.guid,
            spell_id: SPELL_WARRIOR_IGNORE_PAIN,
            effect_index: 0,
            new_amount: 200,
        }]
    );
    bv.actions.clear();
    h.aura(AHook::OnEffectPeriodic, &mut bv);
    assert!(bv.actions.is_empty());
    h.aura(AHook::AfterEffectRemove, &mut bv);

    let mut fbv = AuraCtx::new(383_103, 0, owner.guid, owner.clone());
    fbv.proc_damage = 1_000;
    h.aura(AHook::OnProc, &mut fbv);
    assert!(fbv.prevent_default_action);
    h.aura(AHook::OnEffectPeriodic, &mut fbv);
    cast_bp0(
        &fbv.actions[0],
        owner.guid,
        SPELL_WARRIOR_FUELED_BY_VIOLENCE_HEAL,
        650,
    );
    h.aura(AHook::AfterEffectRemove, &mut fbv);

    let mut ct = AuraCtx::new(389_306, 1, owner.guid, owner.clone());
    ct.amount = 20;
    ct.proc_spell_id = SPELL_WARRIOR_EXECUTE;
    h.aura(AHook::AfterEffectProc, &mut ct);
    cast_bp0(
        &ct.actions[0],
        owner.guid,
        SPELL_WARRIOR_CRITICAL_THINKING_ENERGIZE,
        40,
    );
    ct.actions.clear();
    ct.proc_spell_id = 100;
    h.aura(AHook::AfterEffectProc, &mut ct);
    assert!(ct.actions.is_empty());
}

#[test]
fn heroic_leap_elevation_jump_and_intimidating_shout_filter() {
    let h = Harness::all();
    let mut caster = player(105, 10_000, 10_000);
    caster.z = 10.0;

    let mut st = CastState::default();
    let mut leap = SpellCtx::new(6_544, caster.clone(), None, &mut st);
    h.spell(SHook::CheckCast, &mut leap);
    assert_eq!(
        leap.custom_cast_result,
        Some(SpellCastResult::NoValidTargets as u8)
    );

    leap.custom_cast_result = None;
    leap.expl_dest = Some((10.0, 0.0, 15.0));
    h.spell(SHook::CheckCast, &mut leap);
    assert_eq!(leap.custom_cast_result, Some(SpellCastResult::NoPath as u8));

    leap.custom_cast_result = None;
    leap.expl_dest = Some((20.0, 5.0, 12.0));
    leap.hit_dest = Some((20.0, 5.0, 12.0));
    h.spell(SHook::CheckCast, &mut leap);
    assert_eq!(leap.custom_cast_result, None);
    h.spell(SHook::EffectHit, &mut leap);
    cast_eq(
        &leap.actions[0],
        ObjectGuid::EMPTY,
        SPELL_WARRIOR_HEROIC_LEAP_JUMP,
    );

    caster
        .active_aura_spell_ids
        .push(SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP);
    caster
        .active_aura_spell_ids
        .push(SPELL_WARRIOR_IMPROVED_HEROIC_LEAP);
    let mut jst = CastState::default();
    let mut jump = SpellCtx::new(178_368, caster.clone(), None, &mut jst);
    jump.effect_index = 1;
    h.spell(SHook::EffectHit, &mut jump);
    cast_eq(
        &jump.actions[0],
        caster.guid,
        SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP_BUFF,
    );
    reset_eq(&jump.actions[1], caster.guid, SPELL_WARRIOR_TAUNT);

    let primary = creature(205, 5_000, 5_000);
    let secondary = creature(206, 5_000, 5_000);
    let mut shout_st = CastState::default();
    let mut before = SpellCtx::new(5_246, caster.clone(), Some(primary.clone()), &mut shout_st);
    h.spell(SHook::BeforeCast, &mut before);
    let mut sel = SpellCtx::new(5_246, caster, None, &mut shout_st);
    sel.effect_index = 1;
    sel.target_list = vec![primary.guid, secondary.guid];
    h.spell(SHook::ObjectAreaTargetSelect, &mut sel);
    assert_eq!(sel.target_list, vec![secondary.guid]);
}

#[test]
fn rallying_cry_t10_prot_4p_and_shockwave_cooldown_reduction() {
    let h = Harness::all();
    let caster = player(106, 20_000, 40_000);
    let ally = player(107, 15_000, 30_000);

    let mut st = CastState::default();
    let mut rc = SpellCtx::new(97_462, caster.clone(), Some(ally.clone()), &mut st);
    rc.effect_value = 15;
    h.spell(SHook::EffectHitTarget, &mut rc);
    cast_bp0(&rc.actions[0], ally.guid, SPELL_WARRIOR_RALLYING_CRY, 4_500);

    let mut t10 = AuraCtx::new(70_844, 0, caster.guid, caster.clone());
    h.aura(AHook::OnProc, &mut t10);
    assert!(t10.prevent_default_action);
    cast_bp0(&t10.actions[0], caster.guid, SPELL_WARRIOR_STOICISM, 8_000);

    for (hits, expect_cd) in [(2_i64, false), (3_i64, true)] {
        let mut sw = CastState::default();
        for id in 0..hits {
            let foe = creature(210 + id, 1_000, 1_000);
            let mut hit = SpellCtx::new(46_968, caster.clone(), Some(foe.clone()), &mut sw);
            h.spell(SHook::EffectHitTarget, &mut hit);
            cast_eq(&hit.actions[0], foe.guid, SPELL_WARRIOR_SHOCKWAVE_STUN);
        }
        let mut after = SpellCtx::new(46_968, caster.clone(), None, &mut sw);
        h.spell(SHook::AfterCast, &mut after);
        if expect_cd {
            assert_eq!(
                after.actions,
                vec![Action::ModifyCooldown {
                    target: caster.guid,
                    spell_id: 46_968,
                    delta_ms: -20_000,
                }]
            );
        } else {
            assert!(after.actions.is_empty());
        }
    }
}

#[test]
fn devastator_strategist_and_sudden_death_cooldown_resets() {
    let h = Harness::all();
    let owner = player(108, 10_000, 10_000);

    let mut dev = AuraCtx::new(236_279, 0, owner.guid, owner.clone());
    dev.amount = 100;
    h.aura(AHook::OnEffectProc, &mut dev);
    reset_eq(&dev.actions[0], owner.guid, SPELL_WARRIOR_SHIELD_SLAM);
    cast_eq(
        &dev.actions[1],
        owner.guid,
        SPELL_WARRIOR_SHIELD_SLAM_MARKER,
    );
    assert!(matches!(
        dev.actions[1],
        Action::CastSpell {
            triggered_flags: TRIGGERED_IGNORE_CAST_IN_PROGRESS,
            ..
        }
    ));

    let mut strat = AuraCtx::new(384_041, 0, owner.guid, owner.clone());
    strat.amount = 0;
    h.aura(AHook::DoCheckEffectProc, &mut strat);
    assert!(!strat.allow_proc);
    strat.amount = 100;
    h.aura(AHook::DoCheckEffectProc, &mut strat);
    assert!(strat.allow_proc);
    h.aura(AHook::OnEffectProc, &mut strat);
    reset_eq(&strat.actions[0], owner.guid, SPELL_WARRIOR_SHIELD_SLAM);
    cast_eq(
        &strat.actions[1],
        owner.guid,
        SPELL_WARRIOR_SHIELD_SLAM_MARKER,
    );

    let mut sd = AuraCtx::new(52_437, 0, owner.guid, owner.clone());
    h.aura(AHook::AfterEffectApply, &mut sd);
    reset_eq(&sd.actions[0], owner.guid, SPELL_WARRIOR_COLOSSUS_SMASH);

    let npc = creature(218, 5_000, 5_000);
    let mut sd_npc = AuraCtx::new(52_437, 0, npc.guid, npc);
    h.aura(AHook::AfterEffectApply, &mut sd_npc);
    assert!(sd_npc.actions.is_empty());
}

#[test]
fn sweeping_strikes_trauma_and_t3_prot_8p_bonus() {
    let h = Harness::all();
    let owner = player(109, 5_000, 10_000);
    let healthy = creature(219, 8_000, 10_000);
    let low = creature(220, 1_500, 10_000);

    let mut ss = AuraCtx::new(12_328, 0, owner.guid, owner.clone());
    h.aura(AHook::DoCheckProc, &mut ss);
    assert!(!ss.allow_proc);
    ss.target = Some(healthy.clone());
    h.aura(AHook::DoCheckProc, &mut ss);
    assert!(ss.allow_proc);
    ss.proc_damage = 1_200;
    ss.proc_spell_id = SPELL_WARRIOR_MORTAL_STRIKE;
    h.aura(AHook::OnEffectProc, &mut ss);
    assert!(ss.prevent_default_action);
    cast_bp0(
        &ss.actions[0],
        healthy.guid,
        SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_1,
        1_200,
    );

    ss.actions.clear();
    ss.proc_spell_id = SPELL_WARRIOR_EXECUTE;
    h.aura(AHook::OnEffectProc, &mut ss);
    cast_eq(
        &ss.actions[0],
        healthy.guid,
        SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_2,
    );

    ss.actions.clear();
    ss.target = Some(low.clone());
    h.aura(AHook::OnEffectProc, &mut ss);
    cast_bp0(
        &ss.actions[0],
        low.guid,
        SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_1,
        1_200,
    );
    h.aura(AHook::AfterEffectRemove, &mut ss);

    let mut tr = AuraCtx::new(215_538, 0, owner.guid, owner.clone());
    tr.target = Some(healthy.clone());
    tr.amount = 25;
    tr.proc_damage = 1_200;
    h.aura(AHook::OnEffectProc, &mut tr);
    cast_bp0(
        &tr.actions[0],
        healthy.guid,
        SPELL_WARRIOR_TRAUMA_EFFECT,
        100,
    );

    let mut t3 = AuraCtx::new(28_845, 0, owner.guid, owner);
    t3.proc_damage = 1_000;
    h.aura(AHook::DoCheckProc, &mut t3);
    assert!(!t3.allow_proc);
    t3.allow_proc = true;
    t3.proc_damage = 3_500;
    h.aura(AHook::DoCheckProc, &mut t3);
    assert!(t3.allow_proc);
}

#[test]
fn victory_rush_impending_victory_and_victorious_state() {
    let h = Harness::all();
    let arms = player(110, 8_000, 10_000);
    let mut fury = player(111, 8_000, 10_000);
    fury.known_spell_ids.push(23_881);

    for (sid, heal) in [
        (34_428, SPELL_WARRIOR_VICTORY_RUSH_HEAL),
        (202_168, SPELL_WARRIOR_IMPENDING_VICTORY_HEAL),
    ] {
        let mut st = CastState::default();
        let mut c = SpellCtx::new(sid, arms.clone(), None, &mut st);
        h.spell(SHook::AfterCast, &mut c);
        cast_eq(&c.actions[0], arms.guid, heal);
        assert_eq!(
            c.actions[1],
            Action::RemoveAura {
                target: arms.guid,
                spell_id: SPELL_WARRIOR_VICTORIOUS,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            }
        );
    }

    let mut vs_arms = AuraCtx::new(32_215, 0, arms.guid, arms.clone());
    h.aura(AHook::OnEffectProc, &mut vs_arms);
    assert!(!vs_arms.prevent_default_action);
    reset_eq(
        &vs_arms.actions[0],
        arms.guid,
        SPELL_WARRIOR_IMPENDING_VICTORY,
    );

    let mut vs_fury = AuraCtx::new(32_215, 0, fury.guid, fury.clone());
    h.aura(AHook::OnEffectProc, &mut vs_fury);
    assert!(vs_fury.prevent_default_action);
    reset_eq(
        &vs_fury.actions[0],
        fury.guid,
        SPELL_WARRIOR_IMPENDING_VICTORY,
    );
}
