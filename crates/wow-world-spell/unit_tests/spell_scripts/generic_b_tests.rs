// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 60 Generic Shard B `SpellScript` + `AuraScript`
//! registrations (`spell_generic.cpp` lines 2032–3584 / `AddSC_generic_spell_scripts`
//! lines 5420–5481).

use std::collections::HashSet;

use wow_constants::{Class, PowerType, ShapeShiftForm, SpellCastResult, UnitFlags};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::aura_types;

use crate::spell_scripts::generic::{SCRIPT_NAMES_B, register_b};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};

fn generic_b_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_b(&mut reg);
    reg
}

fn player_snap(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.health = health;
    snap.max_health = max_health;
    snap.power_type = PowerType::Mana as u8;
    snap.power = 10_000;
    snap.max_power = 10_000;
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
fn generic_b_registers_all_60_exact_script_names_and_pairs() {
    let reg = generic_b_registry();
    assert_eq!(SCRIPT_NAMES_B.len(), 60);
    assert_eq!(reg.len(), 60);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_B {
        assert!(seen.insert(name), "duplicate Generic B ScriptName: {name}");
        assert!(reg.contains(name), "missing Generic B ScriptName: {name}");
    }
    for pair_name in ["spell_gen_replenishment", "spell_gen_running_wild"] {
        let (_, binding) = reg
            .get(pair_name)
            .unwrap_or_else(|| panic!("{pair_name} pair must be registered"));
        assert!(binding.has_spell() && binding.has_aura());
    }
    assert!(!reg.contains("spell_gen_vendor_bark_trigger"));
}

#[test]
fn stats_buff_interrupt_and_all_five_lifebloom_variants() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (20_217, "spell_pal_blessing_of_kings"),
        (1_126, "spell_dru_mark_of_the_wild"),
        (32_748, "spell_gen_interrupt"),
        (43_421, "spell_hexlord_lifebloom"),
        (52_551, "spell_tur_ragepaw_lifebloom"),
        (53_691, "spell_cenarion_scout_lifebloom"),
        (57_762, "spell_twisted_visage_lifebloom"),
        (66_093, "spell_faction_champion_dru_lifebloom"),
    ]);
    let caster = player_snap(9_201, 20_000, 20_000);
    let ally = player_snap(9_202, 20_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut bok = SpellScriptCtxLikeCpp::new(20_217, caster.clone(), Some(ally.clone()), &mut st);
    bok.effect_value = 79_062;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bok);
    assert_cast(&bok.actions[0], 79_062, None);

    st.flag_bits = 1;
    let mut motw = SpellScriptCtxLikeCpp::new(1_126, caster.clone(), Some(ally.clone()), &mut st);
    motw.effect_value = 79_060;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut motw);
    assert_cast(&motw.actions[0], 79_061, None);

    let mut intr = AuraScriptCtxLikeCpp::new(32_748, 0, caster.guid, caster.clone());
    intr.target = Some(ally.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut intr);
    assert!(intr.prevent_default_action);
    assert_cast(&intr.actions[0], 32_747, None);

    for (aura_id, expected_heal) in [
        (43_421, 43_422),
        (52_551, 52_552),
        (53_691, 53_692),
        (57_762, 57_763),
        (66_093, 66_094),
    ] {
        let mut lb = AuraScriptCtxLikeCpp::new(aura_id, 0, caster.guid, ally.clone());
        lb.remove_mode = 1;
        run_aura(&reg, &store, Ah::AfterEffectRemove, &mut lb);
        assert!(lb.actions.is_empty());
        lb.remove_mode = 5;
        run_aura(&reg, &store, Ah::AfterEffectRemove, &mut lb);
        assert_cast(&lb.actions[0], expected_heal, None);
    }
}

#[test]
fn mounted_charge_moss_netherbloom_and_nightmare_vine() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (68_282, "spell_gen_mounted_charge"),
        (68_284, "spell_gen_mounted_charge"),
        (68_498, "spell_gen_mounted_charge"),
        (6_870, "spell_gen_moss_covered_feet"),
        (28_702, "spell_gen_netherbloom"),
        (28_720, "spell_gen_nightmare_vine"),
    ]);
    let mount_guid = ObjectGuid::create_creature_like_cpp(1, 0, 33_790, 1);
    let mut rider = player_snap(9_210, 20_000, 20_000);
    rider.vehicle_guid = Some(mount_guid);
    let mut opp = player_snap(9_211, 20_000, 20_000);
    opp.active_aura_spell_ids.push(64_100);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut mc0 = SpellScriptCtxLikeCpp::new(68_282, rider.clone(), Some(opp.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut mc0);
    assert!(matches!(
        mc0.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell { caster, spell_id: 68_284, triggered_flags: 0, .. }]
            if *caster == mount_guid
    ));

    let mut mc_dmg = SpellScriptCtxLikeCpp::new(68_284, rider.clone(), Some(opp.clone()), &mut st);
    mc_dmg.original_caster_guid = Some(rider.guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut mc_dmg);
    assert_cast(&mc_dmg.actions[0], 68_498, None);

    let mut mc_def = SpellScriptCtxLikeCpp::new(68_498, rider.clone(), Some(opp.clone()), &mut st);
    mc_def.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut mc_def);
    assert!(matches!(
        mc_def.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 64_100,
            delta: -1,
            ..
        }]
    ));

    let mut moss = AuraScriptCtxLikeCpp::new(6_870, 0, rider.guid, rider.clone());
    moss.target = Some(opp.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut moss);
    assert_cast(&moss.actions[0], 6_869, None);

    let mut buffed = opp.clone();
    buffed.active_aura_spell_ids.push(28_705);
    for _ in 0..32 {
        let mut nb =
            SpellScriptCtxLikeCpp::new(28_702, rider.clone(), Some(buffed.clone()), &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut nb);
        assert!(nb.prevent_default_effect && nb.actions.is_empty());
    }
    assert!((0..128).any(|_| {
        let mut nb = SpellScriptCtxLikeCpp::new(28_702, rider.clone(), Some(opp.clone()), &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut nb);
        matches!(nb.actions.first(), Some(ScriptActionLikeCpp::CastSpell { spell_id, .. }) if (28_703..=28_707).contains(spell_id))
    }));
    assert!((0..128).any(|_| {
        let mut nv = SpellScriptCtxLikeCpp::new(28_720, rider.clone(), Some(opp.clone()), &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut nv);
        matches!(
            nv.actions.first(),
            Some(ScriptActionLikeCpp::CastSpell {
                spell_id: 28_721,
                ..
            })
        )
    }));
}

#[test]
fn nitrous_obsidian_oracle_rep_orc_disguise_paralytic_emotes_and_say() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (27_746, "spell_gen_nitrous_boost"),
        (27_539, "spell_gen_obsidian_armor"),
        (53_475, "spell_gen_oracle_wolvar_reputation"),
        (45_759, "spell_gen_orc_disguise"),
        (35_201, "spell_gen_paralytic_poison"),
        (50_000, "spell_gen_prevent_emotes"),
        (50_001, "spell_gen_player_say"),
    ]);
    let p = player_snap(9_215, 20_000, 20_000);
    let opp = player_snap(9_216, 20_000, 20_000);

    let mut nb = AuraScriptCtxLikeCpp::new(27_746, 1, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut nb);
    assert!(matches!(
        nb.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyPower { delta: -10, .. }]
    ));
    let mut oom = p.clone();
    oom.power = 5;
    let mut nb2 = AuraScriptCtxLikeCpp::new(27_746, 1, p.guid, oom);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut nb2);
    assert!(matches!(
        nb2.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 27_746,
            ..
        }]
    ));

    let mut obs = AuraScriptCtxLikeCpp::new(27_539, 0, p.guid, p.clone());
    obs.proc_spell_id = 133;
    obs.amount = 1;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut obs);
    assert!(!obs.allow_proc);
    obs.allow_proc = true;
    obs.amount = 1 << 2;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut obs);
    assert!(obs.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut obs);
    assert_cast(&obs.actions[0], 27_533, None);

    let mut rep_st = SpellCastScriptStateLikeCpp::default();
    let mut rep = SpellScriptCtxLikeCpp::new(53_475, p.clone(), None, &mut rep_st);
    run_spell(&reg, &store, Sh::EffectHit, &mut rep);
    assert_eq!(
        (rep.state.i32_slots[0], rep.state.i32_slots[1]),
        (1_105, 3_000)
    );

    let mut m_st = SpellCastScriptStateLikeCpp::default();
    let mut om = SpellScriptCtxLikeCpp::new(45_759, p.clone(), Some(opp.clone()), &mut m_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut om);
    assert_cast(&om.actions[0], 45_760, None);
    let mut f_st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut of = SpellScriptCtxLikeCpp::new(45_759, p.clone(), Some(opp), &mut f_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut of);
    assert_cast(&of.actions[0], 45_762, None);

    let mut para = AuraScriptCtxLikeCpp::new(35_201, 0, p.guid, p.clone());
    para.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut para);
    assert_cast(&para.actions[0], 35_202, None);

    let mut pe = AuraScriptCtxLikeCpp::new(50_000, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut pe);
    assert_eq!(
        get_aura_script_state_like_cpp(p.guid, 50_000, p.guid)
            .map(|s| s.flag_bits & UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT.bits()),
        Some(UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT.bits())
    );
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut pe);
    assert!(get_aura_script_state_like_cpp(p.guid, 50_000, p.guid).is_none());

    let mut say_st = SpellCastScriptStateLikeCpp::default();
    let mut say = SpellScriptCtxLikeCpp::new(50_001, p.clone(), Some(p.clone()), &mut say_st);
    say.effect_value = 32_100;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut say);
    assert_eq!(say.state.i32_slots[0], 32_100);
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}

#[test]
fn trinket_proc_parachute_pet_research_pvp_flight_impairing_and_restoration() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (75_481, "spell_item_petrified_twilight_scale_heroic"),
        (50_002, "spell_gen_proc_charge_drop_only"),
        (45_472, "spell_gen_parachute"),
        (50_003, "spell_gen_pet_summoned"),
        (36_553, "spell_gen_pet_wait"),
        (61_177, "spell_gen_profession_research"),
        (42_292, "spell_gen_pvp_trinket"),
        (50_004, "spell_gen_remove_flight_auras"),
        (20_589, "spell_gen_remove_impairing_auras"),
        (23_493, "spell_gen_restoration"),
    ]);
    let mut p = player_snap(9_220, 4_000, 10_000);
    p.class_id = Class::Warlock as u8;
    p.team_is_horde = true;

    let mut tr = AuraScriptCtxLikeCpp::new(75_481, 0, p.guid, p.clone());
    tr.amount = 35;
    tr.proc_damage = 400;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut tr);
    assert!(!tr.allow_proc);
    tr.allow_proc = true;
    tr.proc_damage = 600;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut tr);
    assert!(tr.allow_proc);

    let mut drop_only = AuraScriptCtxLikeCpp::new(50_002, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnProc, &mut drop_only);
    assert!(drop_only.prevent_default_action);

    let mut para = AuraScriptCtxLikeCpp::new(45_472, 0, p.guid, p.clone());
    para.amount = 1;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut para);
    assert_cast(&para.actions[1], 44_795, None);

    let mut pet_st = SpellCastScriptStateLikeCpp::default();
    pet_st.i32_slots[0] = 77;
    pet_st.i32_slots[1] = 11_859;
    let mut pet = SpellScriptCtxLikeCpp::new(50_003, p.clone(), None, &mut pet_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut pet);
    assert_eq!((pet.state.i32_slots[1], pet.state.i32_slots[2]), (416, 0));

    let mut wait_st = SpellCastScriptStateLikeCpp::default();
    let mut pw = SpellScriptCtxLikeCpp::new(36_553, p.clone(), None, &mut wait_st);
    run_spell(&reg, &store, Sh::EffectHit, &mut pw);
    assert_ne!(pw.state.flag_bits & 1, 0);

    let mut res_st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut rc = SpellScriptCtxLikeCpp::new(61_177, p.clone(), None, &mut res_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut rc);
    assert_eq!(
        rc.custom_cast_result,
        Some(SpellCastResult::CustomError as u8)
    );
    assert_eq!(rc.custom_cast_error, Some(46));
    let mut rh_st = SpellCastScriptStateLikeCpp::default();
    let mut rh = SpellScriptCtxLikeCpp::new(61_177, p.clone(), None, &mut rh_st);
    rh.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rh);
    assert_eq!(rh.state.i32_slots[0], 3);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut pvp = SpellScriptCtxLikeCpp::new(42_292, p.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::AfterCast, &mut pvp);
    assert_cast(&pvp.actions[0], 97_404, None);

    let mut fl = SpellScriptCtxLikeCpp::new(50_004, p.clone(), Some(p.clone()), &mut st);
    fl.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut fl);
    assert_eq!(fl.actions.len(), 2);

    let mut imp = SpellScriptCtxLikeCpp::new(20_589, p.clone(), Some(p.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut imp);
    assert_eq!(imp.actions.len(), 4);

    let mut rest = AuraScriptCtxLikeCpp::new(23_493, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut rest);
    assert!(matches!(
        rest.actions.as_slice(),
        [
            ScriptActionLikeCpp::ModifyHealth { delta: 1_000, .. },
            ScriptActionLikeCpp::ModifyPower { delta: 1_000, .. },
        ]
    ));
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}

#[test]
fn replenishment_running_wild_two_forms_darkflight_and_health_removal() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (57_669, "spell_gen_replenishment"),
        (61_782, "spell_gen_replenishment"),
        (87_840, "spell_gen_running_wild"),
        (68_996, "spell_gen_two_forms"),
        (68_992, "spell_gen_darkflight"),
        (38_772, "spell_gen_remove_on_health_pct"),
        (31_956, "spell_gen_remove_on_full_health"),
        (70_292, "spell_gen_remove_on_full_health_pct"),
    ]);
    let mut p = player_snap(9_230, 10_000, 10_000);
    p.max_power = 20_000;
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut arena_p = p.clone();
    arena_p.map_id = 559;
    let mut rep_s = SpellScriptCtxLikeCpp::new(57_669, arena_p, None, &mut st);
    rep_s.target_list = (1..=12).map(|i| ObjectGuid::create_player(1, i)).collect();
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut rep_s);
    assert_eq!(rep_s.target_list, vec![p.guid]);

    let mut raid_s = SpellScriptCtxLikeCpp::new(57_669, p.clone(), None, &mut st);
    raid_s.target_list = (1..=15).map(|i| ObjectGuid::create_player(1, i)).collect();
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut raid_s);
    assert_eq!(raid_s.target_list.len(), 10);

    let mut rep_a = AuraScriptCtxLikeCpp::new(57_669, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut rep_a);
    assert_eq!(rep_a.amount, 40);
    let mut inf_a = AuraScriptCtxLikeCpp::new(61_782, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut inf_a);
    assert_eq!(inf_a.amount, 50);

    let mut rw_s = SpellScriptCtxLikeCpp::new(87_840, p.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::BeforeCast, &mut rw_s);
    assert_cast(&rw_s.actions[0], 97_709, None);
    with_aura_script_state_mut_like_cpp(p.guid, 87_840, p.guid, |s| s.i32_slots[1] = 31_700);
    let mut rw_a = AuraScriptCtxLikeCpp::new(87_840, 1, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut rw_a);
    assert_cast(&rw_a.actions[0], 31_700, None);
    assert_eq!(
        get_aura_script_state_like_cpp(p.guid, 87_840, p.guid).map(|s| s.i32_slots[0]),
        Some(73_200)
    );

    let mut combat_p = p.clone();
    combat_p.is_in_combat = true;
    let mut tf_chk = SpellScriptCtxLikeCpp::new(68_996, combat_p, None, &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut tf_chk);
    assert_eq!(tf_chk.custom_cast_error, Some(128));
    let mut tf_cast = SpellScriptCtxLikeCpp::new(68_996, p.clone(), Some(p.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut tf_cast);
    assert_cast(&tf_cast.actions[0], 97_709, Some(1));
    let mut worgen = p.clone();
    worgen.active_aura_spell_ids.push(97_709);
    let mut tf_rm = SpellScriptCtxLikeCpp::new(68_996, worgen.clone(), Some(worgen), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut tf_rm);
    assert!(matches!(
        tf_rm.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAurasByType { aura_type: 358, .. }]
    ));

    let mut df = SpellScriptCtxLikeCpp::new(68_992, p.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::AfterCast, &mut df);
    assert_cast(&df.actions[0], 97_709, None);

    let mut hp_pct = AuraScriptCtxLikeCpp::new(38_772, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut hp_pct);
    assert!(hp_pct.prevent_default_action && hp_pct.actions.len() == 1);
    let mut full1 = AuraScriptCtxLikeCpp::new(31_956, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut full1);
    assert!(full1.actions.is_empty());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut full1);
    assert_eq!(full1.actions.len(), 1);
    let mut full_pct = AuraScriptCtxLikeCpp::new(70_292, 2, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut full_pct);
    assert_eq!(full_pct.actions.len(), 1);
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}

#[test]
fn seaforium_spectator_spirit_healer_tournament_and_teleporting() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (52_408, "spell_gen_seaforium_blast"),
        (60_916, "spell_gen_spectator_cheer_trigger"),
        (17_251, "spell_gen_spirit_healer_res"),
        (62_946, "spell_gen_summon_tournament_mount"),
        (41_213, "spell_gen_throw_shield"),
        (62_875, "spell_gen_tournament_duel"),
        (63_328, "spell_gen_tournament_pennant"),
        (59_315, "spell_gen_teleporting"),
    ]);
    let mut p = player_snap(9_240, 20_000, 20_000);
    let mut p2 = player_snap(9_241, 20_000, 20_000);
    let npc = creature_snap(6_491, 1, 10_000, 10_000);
    let mut st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..SpellCastScriptStateLikeCpp::default()
    };

    let mut sea = SpellScriptCtxLikeCpp::new(52_408, npc.clone(), None, &mut st);
    sea.effect_index = 1;
    sea.original_caster_guid = Some(p.guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sea);
    assert_cast(&sea.actions[0], 60_937, None);

    assert!((0..64).any(|_| {
        let mut cst = SpellCastScriptStateLikeCpp::default();
        let mut ch = SpellScriptCtxLikeCpp::new(60_916, npc.clone(), None, &mut cst);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ch);
        (ch.state.flag_bits & 1) != 0 && [4, 5, 21].contains(&ch.state.i32_slots[0])
    }));

    let mut sh_st = SpellCastScriptStateLikeCpp::default();
    let mut sh = SpellScriptCtxLikeCpp::new(17_251, npc.clone(), Some(npc.clone()), &mut sh_st);
    sh.original_caster_guid = Some(p.guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sh);
    assert_eq!(
        (sh.state.i32_slots[0], sh.state.guid_slot),
        (18, Some(npc.guid))
    );

    p.shapeshift_form = ShapeShiftForm::CatForm as u8;
    let mut tm = SpellScriptCtxLikeCpp::new(62_946, p.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut tm);
    assert!(matches!(
        tm.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAurasByType { aura_type, .. }]
            if *aura_type == aura_types::SPELL_AURA_MOD_SHAPESHIFT as u16
    ));
    assert_eq!(tm.custom_cast_error, Some(60));

    let mut ts = SpellScriptCtxLikeCpp::new(41_213, p.clone(), Some(p2.clone()), &mut st);
    ts.effect_index = 1;
    ts.effect_value = 41_214;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ts);
    assert_cast(&ts.actions[0], 41_214, None);

    p2.active_aura_spell_ids.push(63_034);
    p2.vehicle_guid = Some(npc.guid);
    let mut td = SpellScriptCtxLikeCpp::new(62_875, npc, Some(p2.clone()), &mut st);
    td.original_caster_guid = Some(p.guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut td);
    assert_cast(&td.actions[0], 62_875, None);

    let mut pen = AuraScriptCtxLikeCpp::new(63_328, 0, p.guid, p.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut pen);
    assert_eq!(pen.actions.len(), 1);

    p2.area_id = 4_637;
    let mut tel_dn = SpellScriptCtxLikeCpp::new(59_315, p.clone(), Some(p2), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut tel_dn);
    assert_cast(&tel_dn.actions[0], 59_316, None);
    let mut tel_up = SpellScriptCtxLikeCpp::new(59_315, p.clone(), Some(p), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut tel_up);
    assert_cast(&tel_up.actions[0], 59_314, None);
}

#[test]
fn exclude_aura_triggers_and_pvp_wotf_shared_cd() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (50_010, "spell_gen_trigger_exclude_caster_aura_spell"),
        (50_011, "spell_gen_trigger_exclude_target_aura_spell"),
        (42_292, "spell_pvp_trinket_shared_cd"),
        (7_744, "spell_wotf_shared_cd"),
    ]);
    let p = player_snap(9_250, 20_000, 20_000);
    let p2 = player_snap(9_251, 20_000, 20_000);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut exc_c = SpellScriptCtxLikeCpp::new(50_010, p.clone(), None, &mut st);
    exc_c.effect_value = 55_001;
    run_spell(&reg, &store, Sh::AfterCast, &mut exc_c);
    assert!(matches!(
        exc_c.actions.as_slice(),
        [ScriptActionLikeCpp::AddAura {
            spell_id: 55_001,
            ..
        }]
    ));
    let mut exc_t = SpellScriptCtxLikeCpp::new(50_011, p.clone(), Some(p2.clone()), &mut st);
    exc_t.effect_value = 55_002;
    run_spell(&reg, &store, Sh::AfterHit, &mut exc_t);
    assert!(matches!(
        exc_t.actions.as_slice(),
        [ScriptActionLikeCpp::AddAura { target, spell_id: 55_002, .. }] if *target == p2.guid
    ));

    let mut scd1 = SpellScriptCtxLikeCpp::new(42_292, p.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::AfterCast, &mut scd1);
    assert!(matches!(
        scd1.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 72_752,
            triggered_flags: 0,
            ..
        }]
    ));
    let mut scd2 = SpellScriptCtxLikeCpp::new(7_744, p, None, &mut st);
    run_spell(&reg, &store, Sh::AfterCast, &mut scd2);
    assert!(matches!(
        scd2.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 72_757,
            triggered_flags: 0,
            ..
        }]
    ));
}

#[test]
fn turkey_marker_foam_sword_vampiric_touch_and_vehicle_scaling() {
    let reg = generic_b_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (25_281, "spell_gen_turkey_marker"),
        (62_007, "spell_gen_upper_deck_create_foam_sword"),
        (52_723, "spell_gen_vampiric_touch"),
        (66_668, "spell_gen_vehicle_scaling"),
        (65_266, "spell_gen_vehicle_scaling"),
    ]);
    let p = player_snap(9_255, 20_000, 20_000);
    let npc = creature_snap(33_060, 1, 10_000, 10_000);

    with_aura_script_state_mut_like_cpp(p.guid, 25_281, p.guid, |s| {
        s.flag_bits = 1;
        s.i32_slots[0] = 1_000;
    });
    let mut tm = AuraScriptCtxLikeCpp::new(25_281, 0, p.guid, p.clone());
    tm.max_duration_ms = 30_000;
    tm.stack_amount = 1;
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut tm);
    assert!(tm.actions.is_empty());
    with_aura_script_state_mut_like_cpp(p.guid, 25_281, p.guid, |s| s.i32_slots[0] = 20_000);
    tm.stack_amount = 15;
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut tm);
    assert_cast(&tm.actions[0], 25_285, None);
    tm.actions.clear();
    with_aura_script_state_mut_like_cpp(p.guid, 25_281, p.guid, |s| s.i32_slots[0] = 35_000);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut tm);
    assert!(matches!(
        tm.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 25_281,
            delta: -1,
            ..
        }]
    ));

    let mut fs_st = SpellCastScriptStateLikeCpp::default();
    let mut fs = SpellScriptCtxLikeCpp::new(62_007, p.clone(), Some(p.clone()), &mut fs_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut fs);
    assert!([45_061, 45_176, 45_177, 45_178, 45_179].contains(&fs.state.i32_slots[0]));

    let mut vt = AuraScriptCtxLikeCpp::new(52_723, 0, p.guid, p.clone());
    vt.proc_damage = 1_200;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut vt);
    assert_cast(&vt.actions[0], 52_724, Some(600));

    with_aura_script_state_mut_like_cpp(npc.guid, 66_668, p.guid, |s| s.f32_slots[0] = 245.0);
    let mut vs_gear = AuraScriptCtxLikeCpp::new(66_668, 0, p.guid, npc.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut vs_gear);
    assert_eq!(vs_gear.amount, 40);
    with_aura_script_state_mut_like_cpp(npc.guid, 65_266, p.guid, |s| s.f32_slots[0] = 200.0);
    let mut vs_def = AuraScriptCtxLikeCpp::new(65_266, 2, p.guid, npc.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut vs_def);
    assert_eq!(vs_def.amount, 30);

    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
    cleanup_all_aura_states_for_unit_like_cpp(npc.guid);
}
