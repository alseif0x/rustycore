// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral parity tests for all 20 Paladin spell scripts
//! (`spell_paladin.cpp`, Wave `P2.246`).

use std::collections::HashSet;

use wow_constants::{Class, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::classes::paladin;
use crate::spell_scripts::classes::paladin::paladin_1 as p1;
use crate::spell_scripts::classes::paladin::paladin_2 as p2;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp, cleanup_aura_state_like_cpp,
    dispatch_aura_hook_with_registry_like_cpp, dispatch_spell_hook_with_registry_like_cpp,
    get_aura_script_state_like_cpp,
};

fn make_store<const N: usize>(pairs: [(u32, &'static str); N]) -> SpellScriptNamesStoreLikeCpp {
    SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp(pairs)
}

fn paladin_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    paladin::register(&mut reg);
    reg
}

fn player_snap(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut s = UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    (s.health, s.max_health) = (health, max_health);
    s
}

fn creature_snap(entry: u32, counter: i64, alive: bool) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut s = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    (s.entry, s.is_alive) = (entry, alive);
    s
}

fn run_spell(
    reg: &SpellScriptRegistryLikeCpp,
    store: &SpellScriptNamesStoreLikeCpp,
    hook: Sh,
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
) -> usize {
    dispatch_spell_hook_with_registry_like_cpp(reg, Some(store), hook, ctx)
}

fn run_aura(
    reg: &SpellScriptRegistryLikeCpp,
    store: &SpellScriptNamesStoreLikeCpp,
    hook: Ah,
    ctx: &mut AuraScriptCtxLikeCpp,
) -> usize {
    dispatch_aura_hook_with_registry_like_cpp(reg, Some(store), hook, ctx)
}

fn assert_cast(action: &ScriptActionLikeCpp, target: ObjectGuid, spell_id: u32) {
    assert_cast_bp0(action, target, spell_id, None);
}

fn assert_cast_bp(action: &ScriptActionLikeCpp, target: ObjectGuid, spell_id: u32, bp0: i32) {
    assert_cast_bp0(action, target, spell_id, Some(bp0));
}

fn assert_cast_bp0(
    action: &ScriptActionLikeCpp,
    target: ObjectGuid,
    spell_id: u32,
    bp0: Option<i32>,
) {
    let ScriptActionLikeCpp::CastSpell {
        target: actual_target,
        spell_id: actual_spell,
        bp,
        ..
    } = action
    else {
        panic!("expected CastSpell, got {action:?}");
    };
    assert_eq!(
        (*actual_target, *actual_spell, bp[0]),
        (target, spell_id, bp0)
    );
}

fn assert_remove(action: &ScriptActionLikeCpp, target: ObjectGuid, spell_id: u32) {
    let ScriptActionLikeCpp::RemoveAura {
        target: actual_target,
        spell_id: actual_spell,
        ..
    } = action
    else {
        panic!("expected RemoveAura, got {action:?}");
    };
    assert_eq!((*actual_target, *actual_spell), (target, spell_id));
}

#[test]
fn paladin_registers_exact_20_script_names_with_expected_kinds() {
    let reg = paladin_registry();
    assert_eq!(paladin::SCRIPT_NAMES.len(), 20);
    assert_eq!(reg.len(), 20);

    let unique: HashSet<&str> = paladin::SCRIPT_NAMES.iter().copied().collect();
    assert_eq!(unique.len(), 20, "duplicate Paladin ScriptName found");
    for &name in paladin::SCRIPT_NAMES {
        assert!(reg.contains(name), "missing registered script {name}");
    }

    for name in [
        "spell_pal_blessing_of_protection",
        "spell_pal_divine_shield",
        "spell_pal_divine_storm",
        "spell_pal_glyph_of_holy_light",
        "spell_pal_hammer_of_the_righteous",
        "spell_pal_judgment",
        "spell_pal_holy_shock",
        "spell_pal_holy_shock_damage_visual",
        "spell_pal_holy_shock_heal_visual",
        "spell_pal_lay_on_hands",
    ] {
        let (_, b) = reg.get(name).expect("spell binding");
        assert!(b.has_spell() && !b.has_aura(), "{name}");
    }
    for name in [
        "spell_pal_ardent_defender",
        "spell_pal_consecration",
        "spell_pal_grand_crusader",
        "spell_pal_hand_of_sacrifice",
        "spell_pal_infusion_of_light",
        "spell_pal_item_healing_discount",
        "spell_pal_item_t6_trinket",
        "spell_pal_light_s_beacon",
        "spell_pal_t3_6p_bonus",
        "spell_pal_t8_2p_bonus",
    ] {
        let (_, b) = reg.get(name).expect("aura binding");
        assert!(b.has_aura() && !b.has_spell(), "{name}");
    }
}

#[test]
fn ardent_defender_overkill_heals_below_threshold_and_absorbs_exact_above() {
    let reg = paladin_registry();
    let store = make_store([(31_850, "spell_pal_ardent_defender")]);

    // Below 30% (1,000 / 10,000): full absorb, cast 66235 bp0 = 2,000, remove 31850.
    let low = player_snap(24_601, 1_000, 10_000);
    let mut ctx = AuraScriptCtxLikeCpp::new(31_850, 2, low.guid, low.clone());
    (ctx.amount, ctx.absorb_damage) = (30, 5_000);
    let ran = run_aura(&reg, &store, Ah::OnEffectAbsorbOverkill, &mut ctx);
    assert!(ran == 1 && ctx.prevent_default_action && ctx.absorbed_amount == 5_000);
    assert_eq!(ctx.actions.len(), 2);
    assert_cast_bp(
        &ctx.actions[0],
        low.guid,
        p1::SPELL_PALADIN_ARDENT_DEFENDER_HEAL,
        2_000,
    );
    assert_remove(&ctx.actions[1], low.guid, 31_850);

    // Above 15% (4,000 / 10,000): absorb 6,000 - (4,000 - 1,500) = 3,500, no heal.
    let high = player_snap(24_602, 4_000, 10_000);
    let mut above = AuraScriptCtxLikeCpp::new(31_850, 2, high.guid, high.clone());
    (above.amount, above.absorb_damage) = (15, 6_000);
    run_aura(&reg, &store, Ah::OnEffectAbsorbOverkill, &mut above);
    assert_eq!(above.absorbed_amount, 3_500);
    assert_eq!(above.actions.len(), 1);
    assert_remove(&above.actions[0], high.guid, 31_850);

    // Non-lethal hit does not consume Ardent Defender.
    let mut safe = AuraScriptCtxLikeCpp::new(31_850, 2, high.guid, high);
    (safe.amount, safe.absorb_damage) = (20, 1_000);
    run_aura(&reg, &store, Ah::OnEffectAbsorbOverkill, &mut safe);
    assert!(safe.absorbed_amount == 0 && safe.actions.is_empty());
}

#[test]
fn hand_of_sacrifice_splits_to_caster_cap_and_removes_on_depletion() {
    let reg = paladin_registry();
    let hos = p1::SPELL_PALADIN_HAND_OF_SACRIFICE;
    let store = make_store([(hos, "spell_pal_hand_of_sacrifice")]);
    let pal = player_snap(24_611, 5_000, 5_000);
    let ally = player_snap(24_612, 10_000, 10_000);

    let mut apply = AuraScriptCtxLikeCpp::new(hos, 0, pal.guid, ally.clone());
    apply.target = Some(pal.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut apply);

    let mut hit1 = AuraScriptCtxLikeCpp::new(hos, 0, ObjectGuid::EMPTY, ally.clone());
    (hit1.amount, hit1.absorb_damage) = (30, 10_000);
    run_aura(&reg, &store, Ah::OnEffectSplit, &mut hit1);
    assert_eq!(hit1.split_damage, 3_000);
    assert_eq!(
        hit1.actions,
        vec![ScriptActionLikeCpp::ModifyHealth {
            target: pal.guid,
            delta: -3_000,
        }]
    );

    let mut hit2 = AuraScriptCtxLikeCpp::new(hos, 0, ObjectGuid::EMPTY, ally.clone());
    (hit2.amount, hit2.absorb_damage) = (30, 10_000);
    run_aura(&reg, &store, Ah::OnEffectSplit, &mut hit2);
    assert!(hit2.split_damage == 2_000 && hit2.actions.len() == 2);
    assert_eq!(
        hit2.actions[0],
        ScriptActionLikeCpp::ModifyHealth {
            target: pal.guid,
            delta: -2_000,
        }
    );
    assert_remove(&hit2.actions[1], ally.guid, hos);

    let mut rem = AuraScriptCtxLikeCpp::new(hos, 0, pal.guid, ally.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut rem);
    assert!(get_aura_script_state_like_cpp(ally.guid, hos, ObjectGuid::EMPTY).is_none());
}

#[test]
fn holy_shock_handles_friend_vs_foe_facing_and_visual_crits() {
    let reg = paladin_registry();
    let store = make_store([
        (20_473, "spell_pal_holy_shock"),
        (
            p2::SPELL_PALADIN_HOLY_SHOCK_DAMAGE,
            "spell_pal_holy_shock_damage_visual",
        ),
        (
            p2::SPELL_PALADIN_HOLY_SHOCK_HEALING,
            "spell_pal_holy_shock_heal_visual",
        ),
    ]);

    let caster = player_snap(24_621, 5_000, 5_000);
    let ally = player_snap(24_622, 3_000, 5_000);
    let mut front = creature_snap(1_234, 24_623, true);
    front.x = 10.0;
    let mut behind = creature_snap(1_234, 24_624, true);
    behind.x = -10.0;
    let dead = creature_snap(1_234, 24_625, false);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut fctx = SpellScriptCtxLikeCpp::new(20_473, caster.clone(), Some(ally.clone()), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut fctx);
    assert_eq!(fctx.custom_cast_result, None);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut fctx);
    assert_cast(
        &fctx.actions[0],
        ally.guid,
        p2::SPELL_PALADIN_HOLY_SHOCK_HEALING,
    );

    let mut ectx = SpellScriptCtxLikeCpp::new(20_473, caster.clone(), Some(front.clone()), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut ectx);
    assert_eq!(ectx.custom_cast_result, None);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ectx);
    assert_cast(
        &ectx.actions[0],
        front.guid,
        p2::SPELL_PALADIN_HOLY_SHOCK_DAMAGE,
    );

    let mut back = SpellScriptCtxLikeCpp::new(20_473, caster.clone(), Some(behind), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut back);
    assert_eq!(
        back.custom_cast_result,
        Some(SpellCastResult::UnitNotInfront as u8)
    );

    let mut dctx = SpellScriptCtxLikeCpp::new(20_473, caster.clone(), Some(dead), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut dctx);
    assert_eq!(
        dctx.custom_cast_result,
        Some(SpellCastResult::BadTargets as u8)
    );

    for (sid, normal, crit, target) in [
        (
            p2::SPELL_PALADIN_HOLY_SHOCK_DAMAGE,
            p2::PALADIN_VISUAL_SPELL_HOLY_SHOCK_DAMAGE,
            p2::PALADIN_VISUAL_SPELL_HOLY_SHOCK_DAMAGE_CRIT,
            front,
        ),
        (
            p2::SPELL_PALADIN_HOLY_SHOCK_HEALING,
            p2::PALADIN_VISUAL_SPELL_HOLY_SHOCK_HEAL,
            p2::PALADIN_VISUAL_SPELL_HOLY_SHOCK_HEAL_CRIT,
            ally,
        ),
    ] {
        let mut vst = SpellCastScriptStateLikeCpp::default();
        let mut vctx = SpellScriptCtxLikeCpp::new(sid, caster.clone(), Some(target), &mut vst);
        run_spell(&reg, &store, Sh::AfterHit, &mut vctx);
        assert_eq!(u32::try_from(vctx.state.i32_slots[0]), Ok(normal));
        vctx.state.flag_bits |= paladin::SPELL_STATE_FLAG_HIT_CRIT;
        run_spell(&reg, &store, Sh::AfterHit, &mut vctx);
        assert_eq!(u32::try_from(vctx.state.i32_slots[0]), Ok(crit));
    }
}

#[test]
fn forbearance_scripts_gate_and_trigger_markers_and_final_stand() {
    let reg = paladin_registry();
    let store = make_store([
        (633, "spell_pal_lay_on_hands"),
        (1_022, "spell_pal_blessing_of_protection"),
        (642, "spell_pal_divine_shield"),
    ]);
    let mut caster = player_snap(24_631, 5_000, 5_000);
    let mut blocked = player_snap(24_632, 2_000, 5_000);
    blocked.active_aura_spell_ids = vec![paladin::SPELL_PALADIN_FORBEARANCE];
    let clean = player_snap(24_633, 2_000, 5_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    for sid in [633_u32, 1_022_u32] {
        let mut bad =
            SpellScriptCtxLikeCpp::new(sid, caster.clone(), Some(blocked.clone()), &mut st);
        run_spell(&reg, &store, Sh::CheckCast, &mut bad);
        assert_eq!(
            bad.custom_cast_result,
            Some(SpellCastResult::TargetAurastate as u8)
        );

        let mut ok = SpellScriptCtxLikeCpp::new(sid, caster.clone(), Some(clean.clone()), &mut st);
        run_spell(&reg, &store, Sh::CheckCast, &mut ok);
        assert_eq!(ok.custom_cast_result, None);
        run_spell(&reg, &store, Sh::AfterHit, &mut ok);
        assert_eq!(ok.actions.len(), 2);
        assert_cast(
            &ok.actions[0],
            clean.guid,
            paladin::SPELL_PALADIN_FORBEARANCE,
        );
        assert_cast(
            &ok.actions[1],
            clean.guid,
            paladin::SPELL_PALADIN_IMMUNE_SHIELD_MARKER,
        );
    }

    caster.active_aura_spell_ids = vec![p1::SPELL_PALADIN_FINAL_STAND];
    let mut ds = SpellScriptCtxLikeCpp::new(642, caster.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::AfterCast, &mut ds);
    assert_eq!(ds.actions.len(), 3);
    assert_cast(
        &ds.actions[0],
        ObjectGuid::EMPTY,
        p1::SPELL_PALADIN_FINAL_STAND_EFFECT,
    );
    assert_cast(
        &ds.actions[1],
        caster.guid,
        paladin::SPELL_PALADIN_FORBEARANCE,
    );
    assert_cast(
        &ds.actions[2],
        caster.guid,
        paladin::SPELL_PALADIN_IMMUNE_SHIELD_MARKER,
    );

    caster
        .active_aura_spell_ids
        .push(paladin::SPELL_PALADIN_FORBEARANCE);
    let mut ds_bad = SpellScriptCtxLikeCpp::new(642, caster, None, &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut ds_bad);
    assert_eq!(
        ds_bad.custom_cast_result,
        Some(SpellCastResult::TargetAurastate as u8)
    );
}

#[test]
fn light_s_beacon_filters_beacon_target_and_triggers_scaled_heal() {
    let reg = paladin_registry();
    let store = make_store([(53_651, "spell_pal_light_s_beacon")]);
    let pal = player_snap(24_641, 8_000, 8_000);
    let mut beacon = player_snap(24_642, 4_000, 10_000);
    beacon.active_aura_spell_ids = vec![p2::SPELL_PALADIN_BEACON_OF_LIGHT];
    let other = player_snap(24_643, 3_000, 8_000);

    let mut apply = AuraScriptCtxLikeCpp::new(53_651, 0, beacon.guid, pal.clone());
    apply.amount = 50;
    run_aura(&reg, &store, Ah::OnEffectApply, &mut apply);

    let mut chk = AuraScriptCtxLikeCpp::new(53_651, 0, beacon.guid, pal.clone());
    chk.target = Some(beacon.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut chk);
    assert!(!chk.allow_proc);

    let mut pctx = AuraScriptCtxLikeCpp::new(53_651, 0, beacon.guid, pal.clone());
    (pctx.target, pctx.proc_heal) = (Some(other), 2_400);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut pctx);
    assert!(pctx.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut pctx);
    assert!(pctx.prevent_default_action && pctx.actions.len() == 1);
    assert_cast_bp(
        &pctx.actions[0],
        beacon.guid,
        p2::SPELL_PALADIN_BEACON_OF_LIGHT_HEAL,
        1_200,
    );
    cleanup_aura_state_like_cpp(pal.guid, 53_651, beacon.guid);
}

#[test]
fn consecration_divine_storm_glyph_grand_crusader_and_hotr_behave_faithfully() {
    let reg = paladin_registry();
    let store = make_store([
        (26_573, "spell_pal_consecration"),
        (53_385, "spell_pal_divine_storm"),
        (54_968, "spell_pal_glyph_of_holy_light"),
        (85_043, "spell_pal_grand_crusader"),
        (53_595, "spell_pal_hammer_of_the_righteous"),
    ]);

    let mut owner = player_snap(24_651, 5_000, 5_000);
    (owner.x, owner.y, owner.z) = (12.0, 34.0, 5.0);
    let mut cons = AuraScriptCtxLikeCpp::new(26_573, 0, owner.guid, owner.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut cons);
    cons.owner.x = 99.0;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut cons);
    assert!(matches!(
        cons.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell { spell_id: p1::SPELL_PALADIN_CONSECRATION_DAMAGE, dest: Some((x, y, z)), .. }]
            if (*x - 12.0).abs() < 1e-4 && (*y - 34.0).abs() < 1e-4 && (*z - 5.0).abs() < 1e-4
    ));
    cleanup_aura_state_like_cpp(owner.guid, 26_573, owner.guid);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut ds = SpellScriptCtxLikeCpp::new(53_385, owner.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::OnCast, &mut ds);
    assert_eq!(
        u32::try_from(ds.state.i32_slots[0]),
        Ok(p1::PALADIN_VISUAL_KIT_DIVINE_STORM)
    );

    let mut gohl = SpellScriptCtxLikeCpp::new(54_968, owner.clone(), None, &mut st);
    gohl.target_list = (1..=8).map(|i| ObjectGuid::create_player(1, i)).collect();
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut gohl);
    assert_eq!(gohl.target_list.len(), 5);

    let mob = creature_snap(99, 24_652, true);
    let mut gc_mob = AuraScriptCtxLikeCpp::new(85_043, 0, mob.guid, mob);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut gc_mob);
    assert!(!gc_mob.allow_proc);

    let mut gc_pc = AuraScriptCtxLikeCpp::new(85_043, 0, owner.guid, owner.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut gc_pc);
    assert!(gc_pc.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut gc_pc);
    assert_eq!(
        gc_pc.actions,
        vec![ScriptActionLikeCpp::ResetCooldown {
            target: owner.guid,
            spell_id: p1::SPELL_PALADIN_AVENGERS_SHIELD
        }]
    );

    let enemy = creature_snap(100, 24_653, true);
    let mut hotr = SpellScriptCtxLikeCpp::new(53_595, owner.clone(), Some(enemy.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut hotr);
    assert!(hotr.actions.is_empty());

    owner.active_aura_spell_ids = vec![p1::SPELL_PALADIN_CONSECRATION_PROTECTION_AURA];
    let mut hotr_ok = SpellScriptCtxLikeCpp::new(53_595, owner, Some(enemy.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut hotr_ok);
    assert_cast(
        &hotr_ok.actions[0],
        enemy.guid,
        p1::SPELL_PALADIN_HAMMER_OF_THE_RIGHTEOUS_AOE,
    );
}

#[test]
fn infusion_of_light_and_judgment_behave_faithfully() {
    let reg = paladin_registry();
    let store = make_store([
        (54_149, "spell_pal_infusion_of_light"),
        (20_271, "spell_pal_judgment"),
    ]);
    let mut caster = player_snap(24_661, 8_000, 8_000);

    let mut iol = AuraScriptCtxLikeCpp::new(54_149, 0, caster.guid, caster.clone());
    iol.proc_spell_id = 19_750;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut iol);
    assert!(iol.allow_proc);
    (iol.effect_index, iol.proc_spell_id) = (1, paladin::SPELL_PALADIN_HOLY_LIGHT);
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut iol);
    assert!(iol.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut iol);
    assert_cast(
        &iol.actions[0],
        caster.guid,
        p1::SPELL_PALADIN_INFUSION_OF_LIGHT_ENERGIZE,
    );

    caster.known_spell_ids = vec![
        p2::SPELL_PALADIN_JUDGMENT_PROT_RET_R3,
        p2::SPELL_PALADIN_JUDGMENT_HOLY_R3,
    ];
    let enemy = creature_snap(500, 24_663, true);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut judg = SpellScriptCtxLikeCpp::new(20_271, caster.clone(), Some(enemy.clone()), &mut st);
    run_spell(&reg, &store, Sh::OnHit, &mut judg);
    assert_eq!(judg.actions.len(), 2);
    assert_cast(
        &judg.actions[0],
        caster.guid,
        p2::SPELL_PALADIN_JUDGMENT_GAIN_HOLY_POWER,
    );
    assert_cast(
        &judg.actions[1],
        enemy.guid,
        p2::SPELL_PALADIN_JUDGMENT_HOLY_R3_DEBUFF,
    );
}

#[test]
fn paladin_item_and_tier_bonuses_match_cpp_formulas() {
    let reg = paladin_registry();
    let store = make_store([
        (37_705, "spell_pal_item_healing_discount"),
        (40_470, "spell_pal_item_t6_trinket"),
        (28_789, "spell_pal_t3_6p_bonus"),
        (64_890, "spell_pal_t8_2p_bonus"),
    ]);
    let caster = player_snap(24_671, 8_000, 8_000);
    let mut ally = player_snap(24_672, 6_000, 8_000);

    let mut disc = AuraScriptCtxLikeCpp::new(37_705, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut disc);
    assert!(disc.prevent_default_action);
    assert_cast(
        &disc.actions[0],
        caster.guid,
        p2::SPELL_PALADIN_ITEM_HEALING_TRANCE,
    );

    assert_eq!(
        p2::resolve_t6_trinket_proc_spell_and_chance(48_782),
        Some((p2::SPELL_PALADIN_ENDURING_LIGHT, 15))
    );
    assert_eq!(
        p2::resolve_t6_trinket_proc_spell_and_chance(20_271),
        Some((p2::SPELL_PALADIN_ENDURING_JUDGEMENT, 50))
    );
    assert_eq!(p2::resolve_t6_trinket_proc_spell_and_chance(99_999), None);
    let mut t6 = AuraScriptCtxLikeCpp::new(40_470, 0, caster.guid, caster.clone());
    t6.proc_spell_id = 99_999;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t6);
    assert!(t6.prevent_default_action && t6.actions.is_empty());

    let t3_targets = [
        (Class::Priest, Some(p2::SPELL_PALADIN_HOLY_POWER_MP5)),
        (Class::Mage, Some(p2::SPELL_PALADIN_HOLY_POWER_SPELL_POWER)),
        (
            Class::Rogue,
            Some(p2::SPELL_PALADIN_HOLY_POWER_ATTACK_POWER),
        ),
        (Class::Warrior, Some(p2::SPELL_PALADIN_HOLY_POWER_ARMOR)),
        (Class::DeathKnight, None),
    ];
    for (class, expected) in t3_targets {
        ally.class_id = class as u8;
        let mut t3 = AuraScriptCtxLikeCpp::new(28_789, 0, caster.guid, caster.clone());
        t3.target = Some(ally.clone());
        run_aura(&reg, &store, Ah::OnEffectProc, &mut t3);
        assert!(t3.prevent_default_action);
        match expected {
            Some(id) => assert_cast(&t3.actions[0], ally.guid, id),
            None => assert!(t3.actions.is_empty()),
        }
    }

    let mut t8 = AuraScriptCtxLikeCpp::new(64_890, 0, caster.guid, caster.clone());
    (t8.target, t8.amount, t8.proc_heal) = (Some(ally.clone()), 15, 6_000);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t8);
    assert!(t8.prevent_default_action);
    assert_cast_bp(
        &t8.actions[0],
        ally.guid,
        p2::SPELL_PALADIN_HOLY_MENDING,
        300,
    );
    cleanup_aura_state_like_cpp(caster.guid, 64_890, caster.guid);
}
