// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests covering all `33` Warlock `SpellScript` + `AuraScript`
//! registrations and core gameplay behaviors (`P2.246`).

use std::collections::HashSet;

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::aura_types;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::classes::warlock;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as AHk, AuraScriptCtxLikeCpp, ScriptActionLikeCpp as Act,
    ScriptArgsLikeCpp, SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as SHk,
    SpellScriptCtxLikeCpp, SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp,
};

fn build_warlock_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    warlock::register(&mut reg);
    reg
}

fn run_spell(
    reg: &SpellScriptRegistryLikeCpp,
    store: &SpellScriptNamesStoreLikeCpp,
    hook: SHk,
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
) -> usize {
    dispatch_spell_hook_with_registry_like_cpp(reg, Some(store), hook, ctx)
}

fn run_aura(
    reg: &SpellScriptRegistryLikeCpp,
    store: &SpellScriptNamesStoreLikeCpp,
    hook: AHk,
    ctx: &mut AuraScriptCtxLikeCpp,
) -> usize {
    dispatch_aura_hook_with_registry_like_cpp(reg, Some(store), hook, ctx)
}

fn player_snap(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.health = health;
    snap.max_health = max_health;
    snap
}

fn creature_snap(
    entry: u32,
    counter: i64,
    health: u64,
    max_health: u64,
) -> UnitScriptSnapshotLikeCpp {
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(
        ObjectGuid::create_creature_like_cpp(1, 0, entry, counter),
        0,
    );
    snap.entry = entry;
    snap.health = health;
    snap.max_health = max_health;
    snap
}

fn has_cast(actions: &[Act], expected_spell: u32) -> bool {
    actions
        .iter()
        .any(|a| matches!(a, Act::CastSpell { spell_id, .. } if *spell_id == expected_spell))
}

fn has_remove(actions: &[Act], expected_spell: u32) -> bool {
    actions
        .iter()
        .any(|a| matches!(a, Act::RemoveAura { spell_id, .. } if *spell_id == expected_spell))
}

#[test]
fn warlock_registry_registers_all_33_exact_script_names() {
    let reg = build_warlock_registry();
    assert_eq!(warlock::SCRIPT_NAMES.len(), 33);
    assert_eq!(reg.len(), 33);

    let mut seen = HashSet::new();
    for &name in warlock::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate Warlock ScriptName: {name}");
        assert!(reg.contains(name), "missing Warlock ScriptName: {name}");
    }

    let (_, burning_rush) = reg.get("spell_warl_burning_rush").expect("pair");
    assert!(burning_rush.has_spell() && burning_rush.has_aura());
    assert_eq!(
        reg.get("spell_warl_t4_2p_bonus_shadow")
            .expect("t4s")
            .1
            .args,
        ScriptArgsLikeCpp::SpellId(37_379)
    );
    assert_eq!(
        reg.get("spell_warl_t4_2p_bonus_fire").expect("t4f").1.args,
        ScriptArgsLikeCpp::SpellId(37_378)
    );
}

#[test]
fn unstable_affliction_after_dispel_triggers_31117_with_9x_bp0() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([(
        30_108,
        "spell_warl_unstable_affliction",
    )]);
    let warlock_guid = ObjectGuid::create_player(1, 9_101);
    let dispeller = ObjectGuid::create_player(1, 9_103);

    let mut ctx =
        AuraScriptCtxLikeCpp::new(30_108, 0, warlock_guid, player_snap(9_102, 10_000, 10_000));
    ctx.amount = 350;
    ctx.dispeller_guid = Some(dispeller);
    assert_eq!(run_aura(&reg, &store, AHk::AfterDispel, &mut ctx), 1);
    assert_eq!(
        ctx.actions,
        vec![Act::CastSpell {
            caster: warlock_guid,
            target: dispeller,
            spell_id: 31_117,
            dest: None,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [Some(3_150), None, None],
            original_caster: Some(warlock_guid),
            triggering_aura_spell_id: Some(30_108),
            cast_item_guid: None,
        }]
    );

    let mut no_disp =
        AuraScriptCtxLikeCpp::new(30_108, 0, warlock_guid, player_snap(9_104, 10_000, 10_000));
    no_disp.amount = 350;
    run_aura(&reg, &store, AHk::AfterDispel, &mut no_disp);
    assert!(no_disp.actions.is_empty());
}

#[test]
fn devour_magic_dispel_heals_felhunter_and_glyphed_owner() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([(
        19_505,
        "spell_warl_devour_magic",
    )]);
    let owner_guid = ObjectGuid::create_player(1, 9_110);
    let mut pet = creature_snap(417, 9_111, 4_000, 8_000);
    pet.active_aura_spell_ids.push(56_249);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(19_505, pet.clone(), None, &mut state);
    ctx.effect_value = 1_200;
    ctx.original_caster_guid = Some(owner_guid);

    assert_eq!(
        run_spell(&reg, &store, SHk::EffectSuccessfulDispel, &mut ctx),
        1
    );
    assert_eq!(ctx.actions.len(), 2);
    assert!(matches!(
        ctx.actions[0],
        Act::CastSpell { caster, target, spell_id: 19_658, bp: [Some(1_200), None, None], .. }
            if caster == pet.guid && target == pet.guid
    ));
    assert!(matches!(
        ctx.actions[1],
        Act::CastSpell { caster, target, spell_id: 19_658, bp: [Some(1_200), None, None], .. }
            if caster == owner_guid && target == owner_guid
    ));
}

#[test]
fn chaos_bolt_forces_crit_and_scales_damage_by_spell_crit_pct() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([(
        116_858,
        "spell_warl_chaos_bolt",
    )]);
    let mut state = SpellCastScriptStateLikeCpp::default();
    state.f32_slots[0] = 25.0;
    let mut ctx = SpellScriptCtxLikeCpp::new(
        116_858,
        player_snap(9_120, 10_000, 10_000),
        None,
        &mut state,
    );
    ctx.hit_damage = 2_000;

    run_spell(&reg, &store, SHk::CalcCritChance, &mut ctx);
    run_spell(&reg, &store, SHk::CalcDamage, &mut ctx);
    assert!((ctx.crit_chance_mod - 100.0).abs() < 1e-4);
    assert_eq!(ctx.hit_damage, 2_500);

    let mut npc_st = SpellCastScriptStateLikeCpp::default();
    let mut npc = SpellScriptCtxLikeCpp::new(
        116_858,
        creature_snap(100, 9_121, 5_000, 5_000),
        None,
        &mut npc_st,
    );
    npc.hit_damage = 2_000;
    run_spell(&reg, &store, SHk::CalcDamage, &mut npc);
    assert_eq!(npc.hit_damage, 2_000);
}

#[test]
fn banish_and_burning_rush_enforce_expected_guards() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (710, "spell_warl_banish"),
        (111_400, "spell_warl_burning_rush"),
    ]);

    let caster = player_snap(9_130, 10_000, 10_000);
    let mut banished = creature_snap(4_000, 9_131, 5_000, 5_000);
    banished.active_aura_spell_ids.push(710);
    let mut b_st = SpellCastScriptStateLikeCpp::default();
    let mut b_ctx = SpellScriptCtxLikeCpp::new(710, caster, Some(banished), &mut b_st);
    run_spell(&reg, &store, SHk::BeforeHit, &mut b_ctx);
    assert!(b_ctx.prevent_hit_aura && has_remove(&b_ctx.actions, 710));

    let low_hp = player_snap(9_132, 400, 10_000);
    let mut br_st = SpellCastScriptStateLikeCpp::default();
    let mut br = SpellScriptCtxLikeCpp::new(111_400, low_hp.clone(), None, &mut br_st);
    run_spell(&reg, &store, SHk::CheckCast, &mut br);
    assert_eq!(
        br.custom_cast_result,
        Some(SpellCastResult::CustomError as u8)
    );
    assert_eq!(br.custom_cast_error, Some(150));

    let mut br_aura = AuraScriptCtxLikeCpp::new(111_400, 1, low_hp.guid, low_hp);
    br_aura.amount = 4;
    run_aura(&reg, &store, AHk::OnEffectPeriodic, &mut br_aura);
    assert!(br_aura.prevent_default_action && has_remove(&br_aura.actions, 111_400));
}

#[test]
fn demonic_circle_summon_range_and_teleport_cleanse() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (48_018, "spell_warl_demonic_circle_summon"),
        (48_020, "spell_warl_demonic_circle_teleport"),
    ]);

    let mut w = player_snap(9_140, 10_000, 10_000);
    w.map_id = 571;
    (w.x, w.y, w.z, w.o) = (100.0, 200.0, 50.0, 1.5);

    let mut apply = AuraScriptCtxLikeCpp::new(48_018, 0, w.guid, w.clone());
    run_aura(&reg, &store, AHk::OnEffectApply, &mut apply);

    let mut near = w.clone();
    near.x = 120.0;
    let mut near_tick = AuraScriptCtxLikeCpp::new(48_018, 0, w.guid, near);
    run_aura(&reg, &store, AHk::OnEffectPeriodic, &mut near_tick);
    assert!(has_cast(&near_tick.actions, 62_388));

    let mut far = w.clone();
    far.x = 160.0;
    let mut far_tick = AuraScriptCtxLikeCpp::new(48_018, 0, w.guid, far);
    run_aura(&reg, &store, AHk::OnEffectPeriodic, &mut far_tick);
    assert!(has_remove(&far_tick.actions, 62_388));

    let mut tp = AuraScriptCtxLikeCpp::new(48_020, 0, w.guid, w.clone());
    run_aura(&reg, &store, AHk::OnEffectApply, &mut tp);
    assert!(matches!(
        tp.actions[0],
        Act::Teleport { map_id: 571, x, y, z, o, .. }
            if (x - 100.0).abs() < 1e-4 && (y - 200.0).abs() < 1e-4
                && (z - 50.0).abs() < 1e-4 && (o - 1.5).abs() < 1e-4
    ));
    assert!(tp.actions.iter().any(|a| matches!(
        a,
        Act::RemoveAurasByType { aura_type, .. }
            if i32::from(*aura_type) == aura_types::SPELL_AURA_MOD_DECREASE_SPEED
    )));

    let mut rem = AuraScriptCtxLikeCpp::new(48_018, 0, w.guid, w.clone());
    run_aura(&reg, &store, AHk::OnEffectRemove, &mut rem);
    assert!(has_remove(&rem.actions, 62_388));
    let _ = cleanup_aura_state_like_cpp(w.guid, 48_018, w.guid);
}

#[test]
fn seed_of_corruption_filter_detonation_and_generic_guard() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (27_285, "spell_warl_seed_of_corruption"),
        (27_243, "spell_warl_seed_of_corruption_dummy"),
        (32_863, "spell_warl_seed_of_corruption_generic"),
    ]);

    let carrier = creature_snap(5_001, 9_151, 5_000, 5_000);
    let bystander = ObjectGuid::create_creature_like_cpp(1, 0, 5_002, 9_152);
    let mut aoe_st = SpellCastScriptStateLikeCpp::default();
    let mut aoe = SpellScriptCtxLikeCpp::new(
        27_285,
        player_snap(9_150, 10_000, 10_000),
        Some(carrier.clone()),
        &mut aoe_st,
    );
    aoe.target_list = vec![carrier.guid, bystander];
    run_spell(&reg, &store, SHk::ObjectAreaTargetSelect, &mut aoe);
    assert_eq!(aoe.target_list, vec![bystander]);

    let caster_guid = ObjectGuid::create_player(1, 9_150);
    let mut caster_snap = player_snap(9_150, 10_000, 10_000);
    caster_snap.spell_power = 1_000;
    let mut calc = AuraScriptCtxLikeCpp::new(27_243, 2, caster_guid, carrier.clone());
    calc.target = Some(caster_snap);
    calc.amount = 150;
    run_aura(&reg, &store, AHk::DoEffectCalcAmount, &mut calc);
    assert_eq!(calc.amount, 1_500);

    let mut proc1 = AuraScriptCtxLikeCpp::new(27_243, 2, caster_guid, carrier.clone());
    proc1.proc_damage = 600;
    run_aura(&reg, &store, AHk::OnEffectProc, &mut proc1);
    assert_eq!(proc1.amount, 900);

    let mut proc2 = AuraScriptCtxLikeCpp::new(27_243, 2, caster_guid, carrier);
    proc2.proc_damage = 950;
    run_aura(&reg, &store, AHk::OnEffectProc, &mut proc2);
    assert!(has_cast(&proc2.actions, 27_285));

    let dying = player_snap(9_155, 100, 10_000);
    let mut generic_seed = AuraScriptCtxLikeCpp::new(32_863, 1, caster_guid, dying.clone());
    generic_seed.amount = 2_000;
    generic_seed.proc_damage = 100;
    run_aura(&reg, &store, AHk::OnEffectProc, &mut generic_seed);
    assert_eq!(generic_seed.amount, 1_900);
    assert!(!has_cast(&generic_seed.actions, 32_865));
    let _ = cleanup_aura_state_like_cpp(dying.guid, 32_863, caster_guid);
}

#[test]
fn soul_swap_copies_dots_blocks_same_target_and_exhales() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (86_121, "spell_warl_soul_swap"),
        (86_211, "spell_warl_soul_swap_override"),
        (92_795, "spell_warl_soul_swap_dot_marker"),
        (86_213, "spell_warl_soul_swap_exhale"),
    ]);

    let mut w = player_snap(9_160, 10_000, 10_000);
    let mut src = creature_snap(6_001, 9_161, 8_000, 8_000);
    src.active_aura_spell_ids = vec![172, 980, 30_108, 999_999];
    let dst = creature_snap(6_002, 9_162, 8_000, 8_000);

    let mut st1 = SpellCastScriptStateLikeCpp::default();
    let mut swap = SpellScriptCtxLikeCpp::new(86_121, w.clone(), Some(src.clone()), &mut st1);
    run_spell(&reg, &store, SHk::EffectHitTarget, &mut swap);
    assert!(has_cast(&swap.actions, 86_211) && has_cast(&swap.actions, 92_795));

    w.active_aura_spell_ids.push(86_211);
    let mut ov = AuraScriptCtxLikeCpp::new(86_211, 0, w.guid, w.clone());
    run_aura(&reg, &store, AHk::OnEffectApply, &mut ov);
    let mut st2 = SpellCastScriptStateLikeCpp::default();
    let mut mark = SpellScriptCtxLikeCpp::new(92_795, src.clone(), Some(w.clone()), &mut st2);
    run_spell(&reg, &store, SHk::EffectHitTarget, &mut mark);

    let mut st3 = SpellCastScriptStateLikeCpp::default();
    let mut bad = SpellScriptCtxLikeCpp::new(86_213, w.clone(), Some(src.clone()), &mut st3);
    run_spell(&reg, &store, SHk::CheckCast, &mut bad);
    assert_eq!(
        bad.custom_cast_result,
        Some(SpellCastResult::BadTargets as u8)
    );

    let mut st4 = SpellCastScriptStateLikeCpp::default();
    let mut exhale = SpellScriptCtxLikeCpp::new(86_213, w, Some(dst.clone()), &mut st4);
    run_spell(&reg, &store, SHk::EffectHitTarget, &mut exhale);
    let added: Vec<u32> = exhale
        .actions
        .iter()
        .filter_map(|a| match a {
            Act::AddAura {
                target, spell_id, ..
            } if *target == dst.guid => Some(*spell_id),
            _ => None,
        })
        .collect();
    assert_eq!(added, vec![172, 980, 30_108]);
    let removed_src = exhale
        .actions
        .iter()
        .filter(|a| matches!(a, Act::RemoveAura { target, .. } if *target == src.guid))
        .count();
    assert_eq!(removed_src, 3);
}

#[test]
fn soulshatter_dark_pact_drain_soul_and_t4_2p_behaviors() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (29_858, "spell_warl_soulshatter"),
        (108_416, "spell_warl_dark_pact"),
        (198_590, "spell_warl_drain_soul"),
        (37_377, "spell_warl_t4_2p_bonus_shadow"),
        (39_437, "spell_warl_t4_2p_bonus_fire"),
    ]);

    let w = player_snap(9_170, 10_000, 10_000);
    let mut mob = creature_snap(7_001, 9_171, 5_000, 5_000);
    mob.is_in_combat = true;
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut ss = SpellScriptCtxLikeCpp::new(29_858, w.clone(), Some(mob.clone()), &mut st);
    run_spell(&reg, &store, SHk::EffectHitTarget, &mut ss);
    assert!(has_cast(&ss.actions, 32_835));

    let mut dp_owner = player_snap(9_172, 10_000, 10_000);
    dp_owner.spell_power = 400;
    let mut dp = AuraScriptCtxLikeCpp::new(108_416, 0, dp_owner.guid, dp_owner);
    run_aura(&reg, &store, AHk::DoEffectCalcAmount, &mut dp);
    assert!(!dp.can_be_recalculated && dp.amount == 6_000);
    assert!(matches!(
        dp.actions.as_slice(),
        [Act::ModifyHealth { delta: -2_000, .. }]
    ));

    let mut ds = AuraScriptCtxLikeCpp::new(198_590, 0, w.guid, mob);
    ds.remove_mode = 6;
    run_aura(&reg, &store, AHk::AfterEffectRemove, &mut ds);
    assert!(has_cast(&ds.actions, 205_292));

    let mut t4s = AuraScriptCtxLikeCpp::new(37_377, 0, w.guid, w.clone());
    run_aura(&reg, &store, AHk::OnEffectProc, &mut t4s);
    assert!(has_cast(&t4s.actions, 37_379));

    let mut t4f = AuraScriptCtxLikeCpp::new(39_437, 0, w.guid, w);
    run_aura(&reg, &store, AHk::OnEffectProc, &mut t4f);
    assert!(has_cast(&t4f.actions, 37_378));
}

#[test]
fn haunt_healthstone_sayaad_seduction_chaotic_energies_and_rain_of_fire() {
    let reg = build_warlock_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (48_181, "spell_warl_haunt"),
        (6_262, "spell_warl_healthstone_heal"),
        (77_220, "spell_warl_chaotic_energies"),
        (366_330, "spell_warl_random_sayaad"),
        (6_358, "spell_warl_seduction"),
        (5_740, "spell_warl_rain_of_fire"),
    ]);

    let mut w = player_snap(9_180, 10_000, 10_000);
    let mut mob = creature_snap(7_100, 9_181, 5_000, 5_000);
    mob.active_aura_spell_ids.push(32_409);

    let mut h_st = SpellCastScriptStateLikeCpp::default();
    let mut haunt = SpellScriptCtxLikeCpp::new(48_181, w.clone(), Some(mob.clone()), &mut h_st);
    haunt.hit_damage = 1_400;
    run_spell(&reg, &store, SHk::AfterHit, &mut haunt);
    assert!(matches!(
        haunt.actions.as_slice(),
        [Act::ChangeAuraEffectAmount {
            effect_index: 1,
            new_amount: 1_400,
            ..
        }]
    ));

    let mut hs_st = SpellCastScriptStateLikeCpp::default();
    let mut hs = SpellScriptCtxLikeCpp::new(6_262, w.clone(), None, &mut hs_st);
    hs.hit_heal = 25;
    run_spell(&reg, &store, SHk::CalcHealing, &mut hs);
    assert_eq!(hs.hit_heal, 2_500);

    let mut ce = AuraScriptCtxLikeCpp::new(77_220, 2, w.guid, w.clone());
    ce.amount = 30;
    ce.absorb_damage = 1_000;
    run_aura(&reg, &store, AHk::OnEffectAbsorb, &mut ce);
    assert!((100..=200).contains(&ce.absorbed_amount));

    w.pet_guid = Some(ObjectGuid::create_world_object(
        HighGuid::Pet,
        0,
        1,
        0,
        0,
        1_863,
        9_182,
    ));
    let mut rs_st = SpellCastScriptStateLikeCpp::default();
    let mut rs = SpellScriptCtxLikeCpp::new(366_330, w.clone(), None, &mut rs_st);
    run_spell(&reg, &store, SHk::EffectHit, &mut rs);
    assert_eq!(rs.actions.len(), 3);

    let mut sed_caster = creature_snap(1_863, 9_183, 4_000, 4_000);
    sed_caster.active_aura_spell_ids.push(56_250);
    let mut sed_st = SpellCastScriptStateLikeCpp::default();
    let mut sed = SpellScriptCtxLikeCpp::new(6_358, sed_caster, Some(mob.clone()), &mut sed_st);
    run_spell(&reg, &store, SHk::EffectHitTarget, &mut sed);
    assert_eq!(sed.actions.len(), 4);
    assert!(matches!(
        sed.actions[3],
        Act::AddAura {
            spell_id: 32_409,
            ..
        }
    ));

    let mut rof = AuraScriptCtxLikeCpp::new(5_740, 3, w.guid, w);
    rof.target = Some(mob);
    run_aura(&reg, &store, AHk::OnEffectPeriodic, &mut rof);
    assert!(has_cast(&rof.actions, 42_223));
}
