// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 26 Death Knight `SpellScript` + `AuraScript`
//! registrations (`spell_dk.cpp`, Wave `P2.246`).

use std::collections::HashSet;

use wow_constants::SpellCastResult;
use wow_constants::character::CLASS_DEATH_KNIGHT_LIKE_CPP;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::classes::dk;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

fn dk_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    dk::register(&mut reg);
    reg
}

fn dk_player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = CLASS_DEATH_KNIGHT_LIKE_CPP;
    snap.health = health;
    snap.max_health = max_health;
    snap.max_power = 1_000;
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
fn dk_registers_all_26_exact_script_names_with_expected_kinds() {
    let reg = dk_registry();
    assert_eq!(dk::SCRIPT_NAMES.len(), 26);
    assert_eq!(reg.len(), 26);

    let mut seen = HashSet::new();
    for &name in dk::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate DK ScriptName: {name}");
        assert!(reg.contains(name), "missing DK ScriptName: {name}");
    }

    let (_, dnd) = reg
        .get("spell_dk_death_and_decay")
        .expect("spell_dk_death_and_decay must be registered");
    assert!(dnd.has_spell());
    assert!(dnd.has_aura());
}

#[test]
fn death_strike_enabler_rolling_5s_window_and_death_strike_healing() {
    let reg = dk_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (89_832, "spell_dk_death_strike_enabler"),
        (49_998, "spell_dk_death_strike"),
    ]);
    let mut caster = dk_player(701, 25_000, 40_000);
    caster
        .active_aura_spell_ids
        .extend([89_832, 77_513, 137_006]);
    let target = creature_snap(31_146, 701, 100_000);

    let mut actx = AuraScriptCtxLikeCpp::new(89_832, 0, ObjectGuid::EMPTY, caster.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut actx);
    assert!(!actx.allow_proc);

    actx.allow_proc = true;
    actx.proc_damage = 20_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut actx);
    for _ in 0..2 {
        run_aura(&reg, &store, Ah::OnEffectUpdatePeriodic, &mut actx);
    }
    actx.proc_damage = 4_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut actx);
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut actx);
    assert_eq!(actx.amount, 24_000);
    assert!(actx.can_be_recalculated);

    // 25% of 24,000 = 6,000 (> 7% of 40,000 = 2,800), Blood Shield = 3,000, Frost offhand + AfterCast.
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut sctx = SpellScriptCtxLikeCpp::new(49_998, caster.clone(), Some(target), &mut state);
    sctx.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectLaunch, &mut sctx);
    run_spell(&reg, &store, Sh::AfterCast, &mut sctx);
    assert_eq!(sctx.actions.len(), 4);
    assert_cast(&sctx.actions[0], 45_470, Some(6_000));
    assert_cast(&sctx.actions[1], 77_535, Some(3_000));
    assert_cast(&sctx.actions[2], 66_188, None);
    assert_cast(&sctx.actions[3], 180_612, None);

    // Advance 5 seconds -> rolling buffer empties; Death Strike floors to 7% max HP (2,800).
    for _ in 0..5 {
        run_aura(&reg, &store, Ah::OnEffectUpdatePeriodic, &mut actx);
    }
    let mut floor_state = SpellCastScriptStateLikeCpp::default();
    let mut floor_ctx = SpellScriptCtxLikeCpp::new(49_998, caster.clone(), None, &mut floor_state);
    run_spell(&reg, &store, Sh::EffectLaunch, &mut floor_ctx);
    assert_cast(&floor_ctx.actions[0], 45_470, Some(2_800));

    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut actx);
    assert!(get_aura_script_state_like_cpp(caster.guid, 89_832, caster.guid).is_none());
    cleanup_all_aura_states_for_unit_like_cpp(caster.guid);
}

#[test]
fn anti_magic_shell_absorb_rp_energize_and_volatile_shielding() {
    let reg = dk_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([(
        48_707,
        "spell_dk_anti_magic_shell",
    )]);
    let owner = dk_player(702, 20_000, 20_000);

    let mut ctx = AuraScriptCtxLikeCpp::new(48_707, 0, owner.guid, owner.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut ctx);
    assert_eq!(ctx.amount, 10_000);

    ctx.absorb_damage = 12_000;
    run_aura(&reg, &store, Ah::OnEffectAbsorb, &mut ctx);
    assert_eq!(ctx.absorbed_amount, 10_000);

    // 1,000 absorbed / 20,000 max HP: pct = 2 * 1000 * 100 / 20000 = 10 -> bp0 = 100.
    ctx.caster_guid = ObjectGuid::EMPTY;
    ctx.absorbed_amount = 0;
    ctx.absorb_damage = 1_000;
    run_aura(&reg, &store, Ah::AfterEffectAbsorb, &mut ctx);
    assert_single_cast(&ctx.actions, 49_088, Some(100));

    let mut vs_owner = owner.clone();
    vs_owner.active_aura_spell_ids.push(207_188);
    let mut vs_ctx = AuraScriptCtxLikeCpp::new(48_707, 0, vs_owner.guid, vs_owner);
    vs_ctx.absorb_damage = 2_500;
    run_aura(&reg, &store, Ah::AfterEffectAbsorb, &mut vs_ctx);
    assert!(vs_ctx.actions.is_empty());

    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut vs_ctx);
    assert_single_cast(&vs_ctx.actions, 207_194, Some(3_500));
    cleanup_all_aura_states_for_unit_like_cpp(owner.guid);
}

#[test]
fn death_and_decay_pair_and_death_coil() {
    let reg = dk_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (43_265, "spell_dk_death_and_decay"),
        (47_541, "spell_dk_death_coil"),
    ]);
    let mut caster = dk_player(703, 30_000, 30_000);
    caster.active_aura_spell_ids.extend([206_970, 137_007]);
    let target = creature_snap(31_146, 703, 50_000);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut dnd = SpellScriptCtxLikeCpp::new(43_265, caster.clone(), None, &mut st);
    dnd.expl_dest = Some((10.0, 20.0, 30.0));
    run_spell(&reg, &store, Sh::OnCast, &mut dnd);
    assert!(matches!(
        dnd.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 143_375,
            dest: Some(_),
            ..
        }]
    ));

    let mut dnd_aura = AuraScriptCtxLikeCpp::new(43_265, 2, caster.guid, target.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut dnd_aura);
    assert_single_cast(&dnd_aura.actions, 52_212, None);

    let mut dc = SpellScriptCtxLikeCpp::new(47_541, caster, Some(target), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dc);
    assert_eq!(dc.actions.len(), 2);
    assert_cast(&dc.actions[0], 47_632, None);
    assert_cast(&dc.actions[1], 196_263, None);
}

#[test]
fn death_grip_initial_and_death_gate() {
    let reg = dk_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (49_576, "spell_dk_death_grip_initial"),
        (52_751, "spell_dk_death_gate"),
    ]);
    let mut caster = dk_player(704, 30_000, 30_000);
    caster.active_aura_spell_ids.push(137_008);
    let target = creature_snap(31_146, 704, 50_000);

    let mut grip_st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut grip =
        SpellScriptCtxLikeCpp::new(49_576, caster.clone(), Some(target.clone()), &mut grip_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut grip);
    assert_eq!(grip.custom_cast_result, Some(SpellCastResult::Moving as u8));
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut grip);
    assert_eq!(grip.actions.len(), 3);
    assert_cast(&grip.actions[0], 243_912, None);
    assert!(matches!(
        grip.actions[1],
        ScriptActionLikeCpp::CastSpell {
            caster: c,
            target: t,
            spell_id: 49_575,
            ..
        } if c == target.guid && t == caster.guid
    ));
    assert_cast(&grip.actions[2], 51_399, None);

    let mut warrior = dk_player(709, 10_000, 10_000);
    warrior.class_id = 1;
    let mut gate_st = SpellCastScriptStateLikeCpp::default();
    let mut gate_denied = SpellScriptCtxLikeCpp::new(52_751, warrior, None, &mut gate_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut gate_denied);
    assert_eq!(
        gate_denied.custom_cast_result,
        Some(SpellCastResult::CustomError as u8)
    );
    assert_eq!(gate_denied.custom_cast_error, Some(33));

    let mut gate_ok =
        SpellScriptCtxLikeCpp::new(52_751, caster.clone(), Some(caster), &mut gate_st);
    gate_ok.effect_value = 50_977;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut gate_ok);
    assert!(gate_ok.prevent_default_effect);
    assert!(matches!(
        gate_ok.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 50_977,
            triggered_flags: 0,
            ..
        }]
    ));
}

#[test]
fn blood_boil_festering_howling_raise_dead_ghoul_pact_and_vampiric() {
    let reg = dk_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (50_842, "spell_dk_blood_boil"),
        (85_948, "spell_dk_festering_strike"),
        (49_184, "spell_dk_howling_blast"),
        (46_584, "spell_dk_raise_dead"),
        (47_496, "spell_dk_ghoul_explode"),
        (48_743, "spell_dk_death_pact"),
        (55_233, "spell_dk_vampiric_blood"),
    ]);
    let mut caster = dk_player(705, 40_000, 40_000);
    let target = creature_snap(31_146, 705, 80_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut boil =
        SpellScriptCtxLikeCpp::new(50_842, caster.clone(), Some(target.clone()), &mut st);
    run_spell(&reg, &store, Sh::OnHit, &mut boil);
    assert_single_cast(&boil.actions, 55_078, None);

    let mut fester =
        SpellScriptCtxLikeCpp::new(85_948, caster.clone(), Some(target.clone()), &mut st);
    fester.effect_index = 1;
    fester.effect_value = 3;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut fester);
    assert_eq!(fester.actions.len(), 2);
    assert_cast(&fester.actions[0], 194_310, None);
    assert!(matches!(
        fester.actions[1],
        ScriptActionLikeCpp::ModAuraStack {
            spell_id: 194_310,
            delta: 2,
            ..
        }
    ));

    let mut blast = SpellScriptCtxLikeCpp::new(49_184, caster.clone(), Some(target), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut blast);
    assert_single_cast(&blast.actions, 55_095, None);

    let mut raise_ghoul = SpellScriptCtxLikeCpp::new(46_584, caster.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut raise_ghoul);
    assert_single_cast(&raise_ghoul.actions, 52_150, None);
    caster.active_aura_spell_ids.push(207_313);
    let mut raise_belcher = SpellScriptCtxLikeCpp::new(46_584, caster.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut raise_belcher);
    assert_single_cast(&raise_belcher.actions, 212_027, None);

    let ghoul = creature_snap(26_125, 705, 12_000);
    let mut explode = SpellScriptCtxLikeCpp::new(47_496, ghoul.clone(), Some(ghoul), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut explode);
    assert_eq!(explode.hit_damage, 3_000);
    explode.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut explode);
    assert_single_cast(&explode.actions, 43_999, None);

    let mut pact = AuraScriptCtxLikeCpp::new(48_743, 1, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut pact);
    assert_eq!(pact.amount, 12_000);

    let mut vamp = AuraScriptCtxLikeCpp::new(55_233, 1, caster.guid, caster);
    vamp.amount = 15;
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut vamp);
    assert_eq!(vamp.amount, 6_000);
}

#[test]
fn glyph_scourge_strike_drw_mark_necrosis_obliteration_and_t20() {
    let reg = dk_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (69_961, "spell_dk_glyph_of_scourge_strike_script"),
        (49_028, "spell_dk_dancing_rune_weapon"),
        (206_940, "spell_dk_mark_of_blood"),
        (207_346, "spell_dk_necrosis"),
        (207_256, "spell_dk_obliteration"),
        (242_057, "spell_dk_t20_2p_rune_empowered"),
    ]);
    let mut dk_unit = dk_player(706, 30_000, 30_000);
    dk_unit.active_aura_spell_ids.extend([281_238, 51_271]);
    dk_unit.pet_guid = Some(ObjectGuid::create_creature_like_cpp(1, 0, 27_893, 706));
    let mut target = creature_snap(31_146, 706, 100_000);
    target.active_aura_spell_ids.extend([55_078, 55_095]);

    let mut st = SpellCastScriptStateLikeCpp::default();
    for step in 1..=4 {
        let mut ctx =
            SpellScriptCtxLikeCpp::new(69_961, dk_unit.clone(), Some(target.clone()), &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ctx);
        if step <= 3 {
            assert_eq!(ctx.actions.len(), 2);
            let expected_ms = 15_000 + step * 3_000;
            assert!(matches!(
                ctx.actions[0],
                ScriptActionLikeCpp::SetAuraDuration {
                    spell_id: 55_078,
                    duration_ms,
                    refresh_max: true,
                    ..
                } if duration_ms == expected_ms
            ));
        } else {
            assert!(ctx.actions.is_empty());
        }
    }

    let mut drw = AuraScriptCtxLikeCpp::new(49_028, 1, dk_unit.guid, dk_unit.clone());
    drw.target = Some(target.clone());
    drw.proc_spell_id = 49_998;
    drw.proc_damage = 1_600;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut drw);
    assert!(drw.prevent_default_action);
    assert!(matches!(
        drw.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyHealth { delta: -800, .. }]
    ));

    let mut mob = AuraScriptCtxLikeCpp::new(206_940, 0, dk_unit.guid, target.clone());
    mob.target = Some(dk_unit.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut mob);
    assert_single_cast(&mob.actions, 206_945, None);

    let mut nec = AuraScriptCtxLikeCpp::new(207_346, 0, dk_unit.guid, dk_unit.clone());
    nec.target = Some(target.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut nec);
    assert_single_cast(&nec.actions, 216_974, None);

    let mut oblit = AuraScriptCtxLikeCpp::new(207_256, 0, dk_unit.guid, dk_unit.clone());
    oblit.amount = 100;
    run_aura(&reg, &store, Ah::AfterEffectProc, &mut oblit);
    assert_eq!(oblit.actions.len(), 2);
    assert_cast(&oblit.actions[0], 51_124, None);
    assert_cast(&oblit.actions[1], 281_327, None);

    let mut t20 = AuraScriptCtxLikeCpp::new(242_057, 0, dk_unit.guid, dk_unit.clone());
    t20.duration_ms = 12_000;
    t20.proc_spell_id = 49_998;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t20);
    assert!(t20.actions.is_empty());
    t20.proc_spell_id = 152_279;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t20);
    assert!(matches!(
        t20.actions.as_slice(),
        [ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 51_271,
            duration_ms: 13_000,
            refresh_max: false,
            ..
        }]
    ));
    cleanup_all_aura_states_for_unit_like_cpp(dk_unit.guid);
    cleanup_all_aura_states_for_unit_like_cpp(target.guid);
}

#[test]
fn advantage_t10_pvp_4p_rime_army_and_pet_glyph_transforms() {
    let reg = dk_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (70_656, "spell_dk_advantage_t10_4p"),
        (61_257, "spell_dk_pvp_4p_bonus"),
        (59_057, "spell_dk_rime"),
        (127_517, "spell_dk_army_transform"),
        (121_916, "spell_dk_pet_geist_transform"),
        (147_157, "spell_dk_pet_skeleton_transform"),
    ]);
    let dk_unit = dk_player(707, 20_000, 20_000);
    let mut mage = dk_player(708, 20_000, 20_000);
    mage.class_id = 8;

    let mut adv_dk = AuraScriptCtxLikeCpp::new(70_656, 0, dk_unit.guid, dk_unit.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut adv_dk);
    assert!(adv_dk.allow_proc);
    let mut adv_mage = AuraScriptCtxLikeCpp::new(70_656, 0, mage.guid, mage);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut adv_mage);
    assert!(!adv_mage.allow_proc);

    let mut pvp = AuraScriptCtxLikeCpp::new(61_257, 0, dk_unit.guid, dk_unit.clone());
    pvp.proc_spell_id = 122;
    pvp.amount = 1 << 7;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut pvp);
    assert!(pvp.allow_proc);
    pvp.amount = 1 << 12;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut pvp);
    assert!(!pvp.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut pvp);
    assert_single_cast(&pvp.actions, 61_258, None);

    assert!((dk::rime_effective_proc_chance(45, 49_020) - 45.0).abs() < 1e-4);
    assert!((dk::rime_effective_proc_chance(45, 207_230) - 22.5).abs() < 1e-4);
    let mut rime = AuraScriptCtxLikeCpp::new(59_057, 0, dk_unit.guid, dk_unit.clone());
    rime.amount = 100;
    rime.proc_spell_id = 49_020;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut rime);
    assert!(rime.allow_proc);

    let guardian = creature_snap(24_207, 707, 5_000);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 26_125, 707);
    let pet = UnitScriptSnapshotLikeCpp::minimal_like_cpp(pet_guid, 0);
    let mut owner = dk_unit;
    let mut st = SpellCastScriptStateLikeCpp::default();
    let unavail = Some(SpellCastResult::SpellUnavailable as u8);

    for (sid, caster) in [
        (127_517, guardian.clone()),
        (121_916, pet.clone()),
        (147_157, pet.clone()),
    ] {
        let mut denied = SpellScriptCtxLikeCpp::new(sid, caster, Some(owner.clone()), &mut st);
        run_spell(&reg, &store, Sh::CheckCast, &mut denied);
        assert_eq!(denied.custom_cast_result, unavail);
    }

    owner
        .active_aura_spell_ids
        .extend([58_642, 58_640, 146_652]);
    let mut army_ok = SpellScriptCtxLikeCpp::new(127_517, guardian, Some(owner.clone()), &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut army_ok);
    assert!(army_ok.custom_cast_result.is_none());
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut army_ok);
    assert!(matches!(
        army_ok.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 127_525..=127_528 | 127_533 | 127_534,
            ..
        }]
    ));

    for sid in [121_916, 147_157] {
        let mut ok = SpellScriptCtxLikeCpp::new(sid, pet.clone(), Some(owner.clone()), &mut st);
        run_spell(&reg, &store, Sh::CheckCast, &mut ok);
        assert!(ok.custom_cast_result.is_none());
    }
}
