// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 56 Generic Shard C `SpellScript` + `AuraScript`
//! registrations (`spell_generic.cpp` lines 3586–5538).

use std::collections::HashSet;

use wow_constants::{Class, PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::generic::{SCRIPT_NAMES_C, register_c};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, DelayedScriptEventLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, SpellCastScriptStateLikeCpp,
    SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp, SpellScriptRegistryLikeCpp,
    UnitScriptSnapshotLikeCpp, cleanup_all_aura_states_for_unit_like_cpp,
    dispatch_aura_hook_with_registry_like_cpp, dispatch_spell_hook_with_registry_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};

fn generic_c_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_c(&mut reg);
    reg
}

fn player_snap(low: i64, team_is_horde: bool) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.is_alive = true;
    snap.health = 10_000;
    snap.max_health = 10_000;
    snap.power_type = PowerType::Mana as u8;
    snap.power = 5_000;
    snap.max_power = 5_000;
    snap.team_is_horde = team_is_horde;
    snap
}

fn creature_snap(entry: u32, counter: i64, map_id: u16) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, map_id, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, map_id);
    snap.entry = entry;
    snap.is_creature = true;
    snap.is_alive = true;
    snap.health = 20_000;
    snap.max_health = 20_000;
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

fn assert_remove(action: &ScriptActionLikeCpp, expected_spell: u32) {
    match action {
        ScriptActionLikeCpp::RemoveAura { spell_id, .. } => assert_eq!(*spell_id, expected_spell),
        other => panic!("expected RemoveAura({expected_spell}), got {other:?}"),
    }
}

#[test]
fn generic_c_registers_all_56_exact_script_names_with_expected_kinds_and_args() {
    let reg = generic_c_registry();
    assert_eq!(SCRIPT_NAMES_C.len(), 56);
    assert_eq!(reg.len(), 56);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_C {
        assert!(seen.insert(name), "duplicate Generic C ScriptName: {name}");
        assert!(reg.contains(name), "missing Generic C ScriptName: {name}");
    }

    let (_, kaz) = reg
        .get("spell_gen_mark_of_kazrogal_hellfire")
        .expect("Kaz'rogal pair must be registered");
    assert!(kaz.has_spell());
    assert!(kaz.has_aura());

    for (name, expected_text) in [
        ("spell_future_you_whisper_to_controller_random", 2_u32),
        ("spell_wyrmrest_defender_whisper_to_controller_random", 1),
        ("spell_past_you_whisper_to_controller_random", 2),
    ] {
        let (_, binding) = reg.get(name).expect("whisper random script registered");
        assert_eq!(binding.args, ScriptArgsLikeCpp::U32(expected_text));
    }

    for (name, seat_id) in [
        ("spell_gen_eject_passenger_1", 0_i32),
        ("spell_gen_eject_passenger_3", 2),
    ] {
        let (_, binding) = reg.get(name).expect("eject seat script registered");
        assert_eq!(binding.args, ScriptArgsLikeCpp::I32(seat_id));
    }

    for (name, debuff_id) in [
        ("spell_sha_bloodlust", 57_724_u32),
        ("spell_sha_heroism", 57_723),
        ("spell_mage_time_warp", 80_354),
        ("spell_hun_primal_rage", 264_689),
        ("spell_evo_fury_of_the_aspects", 390_435),
        ("spell_item_bloodlust_drums", 57_723),
    ] {
        let (_, binding) = reg.get(name).expect("bloodlust script registered");
        assert_eq!(binding.args, ScriptArgsLikeCpp::SpellId(debuff_id));
    }
}

#[test]
fn vendor_bark_wg_water_and_whisper_scripts() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (10_001, "spell_gen_vendor_bark_trigger"),
        (36_444, "spell_gen_wg_water"),
        (29_071, "spell_gen_whisper_gulch_yogg_saron_whisper"),
        (50_000, "spell_gen_whisper_to_controller"),
        (
            50_287,
            "spell_wyrmrest_defender_whisper_to_controller_random",
        ),
    ]);
    let vendor = creature_snap(30_098, 1, 571);
    let player = player_snap(7_001, false);
    let vehicle = creature_snap(33_060, 2, 571);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut bark =
        SpellScriptCtxLikeCpp::new(10_001, vendor.clone(), Some(player.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bark);
    assert_eq!(bark.state.flag_bits, 1);
    assert_eq!(bark.state.guid_slot, Some(vendor.guid));

    let mut wg_p = SpellScriptCtxLikeCpp::new(36_444, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut wg_p);
    assert_eq!(
        wg_p.custom_cast_result,
        Some(SpellCastResult::DontReport as u8)
    );
    st = SpellCastScriptStateLikeCpp::default();
    let mut wg_v = SpellScriptCtxLikeCpp::new(36_444, vehicle, None, &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut wg_v);
    assert_eq!(wg_v.custom_cast_result, None);

    let mut yogg = AuraScriptCtxLikeCpp::new(29_071, 0, player.guid, player.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut yogg);
    assert!(yogg.prevent_default_action);
    assert_cast(&yogg.actions[0], 29_072, None);

    let mut wc_st = SpellCastScriptStateLikeCpp::default();
    let mut whisper = SpellScriptCtxLikeCpp::new(50_000, vendor.clone(), None, &mut wc_st);
    whisper.original_caster_guid = Some(player.guid);
    whisper.effect_value = 32_100;
    run_spell(&reg, &store, Sh::EffectHit, &mut whisper);
    assert_eq!(whisper.state.guid_slot, Some(player.guid));
    assert_eq!(whisper.state.i32_slots[0], 32_100);

    let mut rolled = false;
    for _ in 0..200 {
        let mut r_st = SpellCastScriptStateLikeCpp::default();
        let mut rw =
            SpellScriptCtxLikeCpp::new(50_287, player.clone(), Some(vendor.clone()), &mut r_st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut rw);
        if (rw.state.flag_bits & 1) != 0 {
            assert_eq!(rw.state.i32_slots[0], 1);
            assert_eq!(rw.state.guid_slot, Some(player.guid));
            rolled = true;
            break;
        }
    }
    assert!(rolled, "20% whisper random should trigger");
}

#[test]
fn vehicle_eject_gm_freeze_stand_landmine_and_clear_debuffs() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (50_630, "spell_gen_eject_all_passengers"),
        (60_603, "spell_gen_eject_passenger"),
        (63_109, "spell_gen_eject_passenger_1"),
        (63_110, "spell_gen_eject_passenger_3"),
        (9_454, "spell_gen_gm_freeze"),
        (10_002, "spell_gen_stand"),
        (54_402, "spell_gen_landmine_knockback_achievement"),
        (34_098, "spell_gen_clear_debuffs"),
    ]);
    let mut hunter = player_snap(7_010, false);
    hunter.class_id = Class::Hunter as u8;
    let pet_guid = ObjectGuid::create_creature_like_cpp(1, 0, 12_345, 99);
    hunter.pet_guid = Some(pet_guid);
    hunter.active_aura_stacks.push((54_402, 10));
    let vehicle = creature_snap(33_060, 3, 571);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut ej_all =
        SpellScriptCtxLikeCpp::new(50_630, hunter.clone(), Some(vehicle.clone()), &mut st);
    run_spell(&reg, &store, Sh::AfterHit, &mut ej_all);
    assert_eq!(
        ej_all.actions,
        vec![ScriptActionLikeCpp::EjectVehiclePassenger {
            vehicle_guid: vehicle.guid,
            seat_id: None,
        }]
    );

    for (sid, eff_val, seat) in [(60_603_u32, 4_i32, 3_i8), (63_109, 0, 0), (63_110, 0, 2)] {
        let mut ej =
            SpellScriptCtxLikeCpp::new(sid, hunter.clone(), Some(vehicle.clone()), &mut st);
        ej.effect_value = eff_val;
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ej);
        assert_eq!(
            ej.actions,
            vec![ScriptActionLikeCpp::EjectVehiclePassenger {
                vehicle_guid: vehicle.guid,
                seat_id: Some(seat),
            }]
        );
    }

    let mut freeze = AuraScriptCtxLikeCpp::new(9_454, 0, hunter.guid, hunter.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut freeze);
    let frozen = get_aura_script_state_like_cpp(hunter.guid, 9_454, hunter.guid)
        .expect("freeze state stored");
    assert_eq!(frozen.i32_slots[0], 35);
    assert_eq!(frozen.guid_slots[0], Some(pet_guid));
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut freeze);
    assert!(get_aura_script_state_like_cpp(hunter.guid, 9_454, hunter.guid).is_none());

    let mut stand =
        SpellScriptCtxLikeCpp::new(10_002, hunter.clone(), Some(vehicle.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut stand);
    assert_eq!(stand.state.guid_slot, Some(vehicle.guid));

    let mut lm = SpellScriptCtxLikeCpp::new(54_402, hunter.clone(), Some(hunter.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut lm);
    assert_cast(&lm.actions[0], 57_064, None);

    let mut clear =
        SpellScriptCtxLikeCpp::new(34_098, hunter.clone(), Some(hunter.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut clear);
    assert!(matches!(
        clear.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAurasByDispelMask { max_count: 255, .. }]
    ));

    cleanup_all_aura_states_for_unit_like_cpp(hunter.guid);
}

#[test]
fn mixology_bonus_and_pony_plague_stasis_vehicle_link() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (3_219, "spell_gen_mixology_bonus"),
        (21_920, "spell_gen_mixology_bonus"),
        (53_758, "spell_gen_mixology_bonus"),
        (53_755, "spell_gen_mixology_bonus"),
        (28_514, "spell_gen_mixology_bonus"),
        (54_452, "spell_gen_mixology_bonus"),
        (28_518, "spell_gen_mixology_bonus"),
        (67_048, "spell_gen_pony_mount_check"),
        (40_349, "spell_corrupting_plague_aura"),
        (40_306, "spell_stasis_field_aura"),
        (47_962, "spell_gen_vehicle_control_link"),
    ]);

    let mut alchemist = player_snap(7_020, false);
    alchemist.active_aura_spell_ids.push(53_042);
    alchemist.known_spell_ids.push(3_736);
    for (sid, eff, base, exp) in [
        (3_219_u32, 0_u8, 20_i32, 40_i32),
        (21_920, 0, 50, 90),
        (53_758, 0, 1_300, 1_950),
        (53_755, 0, 125, 172),
        (28_514, 0, -30, -40),
        (54_452, 2, 24, 32),
        (28_518, 0, 500, 710),
        (28_518, 1, 10, 15),
    ] {
        let mut mix = AuraScriptCtxLikeCpp::new(sid, eff, alchemist.guid, alchemist.clone());
        mix.amount = base;
        run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut mix);
        assert_eq!(mix.amount, exp, "mixology spell {sid} eff {eff}");
    }

    let squire = creature_snap(33_238, 9, 0);
    let mut pony = AuraScriptCtxLikeCpp::new(67_048, 0, squire.guid, squire.clone());
    pony.target = Some(alchemist.clone());
    pony.amount = 1;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut pony);
    assert_eq!(
        get_aura_script_state_like_cpp(squire.guid, 67_048, squire.guid).map(|s| s.i32_slots[0]),
        Some(29_736)
    );

    let flayer = creature_snap(22_175, 10, 530);
    let lizard = creature_snap(22_255, 11, 530);
    let mut plague = AuraScriptCtxLikeCpp::new(40_349, 0, alchemist.guid, alchemist.clone());
    plague.target = Some(flayer);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut plague);
    assert!(!plague.prevent_default_action);
    plague.target = Some(lizard.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut plague);
    assert!(plague.prevent_default_action);

    let mut stasis = AuraScriptCtxLikeCpp::new(40_306, 0, alchemist.guid, alchemist.clone());
    stasis.target = Some(lizard);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut stasis);
    assert!(!stasis.prevent_default_action);

    let mut vcl = AuraScriptCtxLikeCpp::new(47_962, 1, alchemist.guid, alchemist);
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut vcl);
    assert_remove(&vcl.actions[0], 47_963);
    cleanup_all_aura_states_for_unit_like_cpp(squire.guid);
}

#[test]
fn freezing_circle_charmed_cooldown_cannon_submerged_and_decimatus() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (34_779, "spell_freezing_circle"),
        (43_000, "spell_gen_charmed_unit_spell_cooldown"),
        (42_578, "spell_gen_cannon_blast"),
        (37_751, "spell_gen_submerged"),
        (169_869, "spell_gen_decimatus_transformation_sickness"),
    ]);
    let player = player_snap(7_021, false);
    let flayer = creature_snap(22_175, 12, 530);
    let boss_pos = creature_snap(36_494, 13, 658);
    let mut fc_st = SpellCastScriptStateLikeCpp {
        flag_bits: 0b11,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut fc = SpellScriptCtxLikeCpp::new(34_779, boss_pos, Some(player.clone()), &mut fc_st);
    fc.effect_index = 1;
    fc.effect_value = 6_500;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut fc);
    assert_eq!(fc.state.i32_slots[0], 70_276);
    assert_eq!(fc.hit_damage, 6_500);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut cd = SpellScriptCtxLikeCpp::new(43_000, flayer.clone(), None, &mut st);
    cd.original_caster_guid = Some(player.guid);
    cd.effect_value = 15_000;
    run_spell(&reg, &store, Sh::OnCast, &mut cd);
    assert!(matches!(
        cd.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyCooldown {
            spell_id: 43_000,
            delta_ms: 15_000,
            ..
        }]
    ));

    let mut cannon =
        SpellScriptCtxLikeCpp::new(42_578, player.clone(), Some(flayer.clone()), &mut st);
    cannon.effect_value = 900;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut cannon);
    assert_cast(&cannon.actions[0], 42_576, Some(900));

    let mut sub_st = SpellCastScriptStateLikeCpp::default();
    let mut sub =
        SpellScriptCtxLikeCpp::new(37_751, player.clone(), Some(flayer.clone()), &mut sub_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut sub);
    assert_eq!(sub.state.i32_slots[0], 9);

    let mut dec = SpellScriptCtxLikeCpp::new(169_869, flayer, Some(player), &mut st);
    dec.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dec);
    assert!(matches!(
        dec.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyHealth { delta: -7_500, .. }]
    ));
}

#[test]
fn shard_c2_encounters_kazrogal_face_rage_war_mode_and_defender() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (189_491, "spell_gen_anetheron_summon_towering_infernal"),
        (189_512, "spell_gen_mark_of_kazrogal_hellfire"),
        (189_517, "spell_gen_azgalor_rain_of_fire_hellfire_citadel"),
        (99_947, "spell_gen_face_rage"),
        (187_213, "spell_gen_impatient_mind"),
        (
            209_352,
            "spell_gen_boost_2_0_paladin_priest_watch_for_shield",
        ),
        (269_083, "spell_gen_war_mode_enlisted"),
        (316_998, "spell_defender_of_azeroth_death_gate_selector"),
        (316_997, "spell_defender_of_azeroth_speak_with_mograine"),
    ]);

    let player = player_snap(7_024, false);
    let horde = player_snap(7_025, true);
    let boss = creature_snap(95_408, 15, 1_448);
    let mograine = creature_snap(161_709, 16, 0);
    let mut st = SpellCastScriptStateLikeCpp::default();

    for (sid, trig) in [(189_491_u32, 189_492_u32), (189_517, 189_518)] {
        let mut dum = SpellScriptCtxLikeCpp::new(sid, boss.clone(), Some(player.clone()), &mut st);
        dum.effect_value = i32::try_from(trig).expect("fits i32");
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut dum);
        assert_cast(&dum.actions[0], trig, None);
    }

    let mut warrior = player_snap(7_026, false);
    warrior.power_type = PowerType::Rage as u8;
    let mut kaz_sp =
        SpellScriptCtxLikeCpp::new(189_512, boss.clone(), Some(warrior.clone()), &mut st);
    kaz_sp.target_list = vec![player.guid, warrior.guid, ObjectGuid::create_item(1, 50)];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut kaz_sp);
    assert_eq!(kaz_sp.target_list, vec![player.guid]);

    let mut oom = player_snap(7_027, false);
    oom.power = 0;
    let mut kaz_au = AuraScriptCtxLikeCpp::new(189_512, 0, boss.guid, oom);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut kaz_au);
    assert_eq!(kaz_au.duration_ms, 0);
    assert_cast(&kaz_au.actions[0], 189_515, None);
    assert!(matches!(
        kaz_au.actions[1],
        ScriptActionLikeCpp::SetAuraDuration { duration_ms: 0, .. }
    ));

    let mut fr = AuraScriptCtxLikeCpp::new(99_947, 0, boss.guid, player.clone());
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut fr);
    assert_remove(&fr.actions[0], 99_948);

    let mut imp = AuraScriptCtxLikeCpp::new(187_213, 0, boss.guid, player.clone());
    imp.amount = 187_214;
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut imp);
    assert_remove(&imp.actions[0], 187_214);

    let mut watch = AuraScriptCtxLikeCpp::new(209_352, 0, player.guid, player.clone());
    watch.proc_spell_id = 642;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut watch);
    assert!(watch.allow_proc);
    watch.proc_spell_id = 133;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut watch);
    assert!(!watch.allow_proc);

    let mut wm = AuraScriptCtxLikeCpp::new(269_083, 0, horde.guid, horde.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut wm);
    assert_eq!(wm.amount, 10);
    assert_eq!(
        get_aura_script_state_like_cpp(horde.guid, 269_083, horde.guid).map(|s| s.i32_slots[2]),
        Some(17_042)
    );

    let mut dg_st = SpellCastScriptStateLikeCpp::default();
    let mut dg =
        SpellScriptCtxLikeCpp::new(316_998, horde.clone(), Some(horde.clone()), &mut dg_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dg);
    assert_eq!(dg.state.i32_slots[0], 8_618);
    assert_cast(&dg.actions[0], 317_000, None);

    let mut spk_st = SpellCastScriptStateLikeCpp::default();
    let mut spk = SpellScriptCtxLikeCpp::new(316_997, player, Some(mograine), &mut spk_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut spk);
    assert_eq!(spk.state.i32_slots[0], 25);
    assert_eq!(spk.state.flag_bits, 0b11);

    cleanup_all_aura_states_for_unit_like_cpp(horde.guid);
}

#[test]
fn shard_c3_pet_anchor_mount_and_ancestral_call() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (118_301, "spell_summon_battle_pet"),
        (132_334, "spell_gen_trainer_heal_cooldown"),
        (45_313, "spell_gen_anchor_here"),
        (147_066, "spell_gen_mount_check_aura"),
        (274_738, "spell_gen_ancestral_call"),
    ]);
    let alliance = player_snap(7_030, false);
    let horde = player_snap(7_031, true);
    let mut mob = creature_snap(29_000, 20, 571);
    mob.x = 12.5;
    mob.y = -4.25;
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut bp = SpellScriptCtxLikeCpp::new(118_301, alliance.clone(), None, &mut st);
    bp.effect_value = 61_234;
    bp.hit_dest = Some((10.0, 20.0, 30.0));
    run_spell(&reg, &store, Sh::EffectHit, &mut bp);
    assert!(bp.prevent_default_effect);
    assert!(matches!(
        bp.actions.as_slice(),
        [ScriptActionLikeCpp::SummonCreature { entry: 61_234, .. }]
    ));

    let mut thc = AuraScriptCtxLikeCpp::new(132_334, 0, alliance.guid, alliance.clone());
    thc.max_duration_ms = 480_000;
    run_aura(&reg, &store, Ah::OnEffectApply, &mut thc);
    assert!(matches!(
        thc.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyCooldown {
            spell_id: 125_439,
            delta_ms: 480_000,
            ..
        }]
    ));

    let mut anc_st = SpellCastScriptStateLikeCpp::default();
    let mut anc =
        SpellScriptCtxLikeCpp::new(45_313, alliance.clone(), Some(mob.clone()), &mut anc_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut anc);
    assert_eq!(anc.state.guid_slot, Some(mob.guid));
    assert!((anc.state.f32_slots[0] - 12.5).abs() < 0.01);

    let mut mca = AuraScriptCtxLikeCpp::new(147_066, 0, alliance.guid, mob.clone());
    mca.target = Some(alliance);
    mca.amount = 29_736;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut mca);
    assert_eq!(
        get_aura_script_state_like_cpp(mob.guid, 147_066, mca.caster_guid).map(|s| s.i32_slots[0]),
        Some(29_736)
    );

    let mut ac = SpellScriptCtxLikeCpp::new(274_738, horde, None, &mut st);
    run_spell(&reg, &store, Sh::OnCast, &mut ac);
    assert!(matches!(
        ac.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 274_739..=274_742,
            ..
        }]
    ));
    cleanup_all_aura_states_for_unit_like_cpp(mob.guid);
}

#[test]
fn shard_c3_eject_3_8_reverse_cast_despawn_and_skinning() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (83_477, "spell_gen_eject_passengers_3_8"),
        (83_781, "spell_gen_reverse_cast_target_to_caster_triggered"),
        (84_065, "spell_gen_despawn_all_summons_owned_by_caster"),
        (8_613, "spell_gen_skinning"),
    ]);
    let mut alliance = player_snap(7_032, false);
    let horde = player_snap(7_033, true);
    let mob = creature_snap(29_000, 21, 571);
    alliance.pet_guid = Some(mob.guid);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut ej38 = SpellScriptCtxLikeCpp::new(83_477, alliance.clone(), Some(mob.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ej38);
    assert_eq!(ej38.actions.len(), 6);

    let mut rev = SpellScriptCtxLikeCpp::new(83_781, alliance.clone(), Some(mob.clone()), &mut st);
    rev.effect_value = 46_598;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rev);
    assert!(matches!(
        rev.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 46_598,
            ..
        }] if *caster == mob.guid && *target == alliance.guid
    ));

    let mut desp_st = SpellCastScriptStateLikeCpp::default();
    let mut desp =
        SpellScriptCtxLikeCpp::new(84_065, alliance.clone(), Some(mob.clone()), &mut desp_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut desp);
    assert_eq!(desp.state.guid_slot, Some(mob.guid));

    let mut skin_h = SpellScriptCtxLikeCpp::new(8_613, horde, Some(mob.clone()), &mut st);
    skin_h.effect_value = 2_557;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut skin_h);
    assert_cast(&skin_h.actions[0], 265_872, None);
    let mut skin_a = SpellScriptCtxLikeCpp::new(8_613, alliance, Some(mob), &mut st);
    skin_a.effect_value = 2_557;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut skin_a);
    assert_cast(&skin_a.actions[0], 265_870, None);
    skin_a.actions.clear();
    skin_a.effect_value = 2_564;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut skin_a);
    assert!(skin_a.actions.is_empty());
}

#[test]
fn shard_c3_bloodlust_spirit_heal_major_healing_and_random_aggro_taunt() {
    let reg = generic_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (2_825, "spell_sha_bloodlust"),
        (22_012, "spell_gen_spirit_heal_aoe"),
        (156_758, "spell_gen_spirit_heal_personal"),
        (22_011, "spell_gen_spirit_heal_channel"),
        (2_584, "spell_gen_waiting_to_resurrect"),
        (157_982, "spell_gen_major_healing_cooldown_modifier"),
        (271_466, "spell_gen_major_healing_cooldown_modifier_aura"),
        (50_230, "spell_gen_random_aggro_taunt"),
    ]);
    let alliance = player_snap(7_040, false);
    let horde = player_snap(7_041, true);
    let mob = creature_snap(29_000, 22, 571);
    let spirit_guide = creature_snap(13_116, 23, 529);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut sated = player_snap(7_042, false);
    sated.active_aura_spell_ids.push(57_724);
    let mut bl = SpellScriptCtxLikeCpp::new(2_825, horde.clone(), Some(sated.clone()), &mut st);
    bl.target_list = vec![horde.guid, sated.guid, alliance.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut bl);
    assert_eq!(bl.target_list, vec![horde.guid, alliance.guid]);
    bl.target = Some(alliance.clone());
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut bl);
    assert_cast(&bl.actions[0], 57_724, None);

    with_aura_script_state_mut_like_cpp(alliance.guid, 2_584, ObjectGuid::EMPTY, |s| {
        s.guid_slots[0] = Some(spirit_guide.guid);
    });
    let mut sh_aoe = SpellScriptCtxLikeCpp::new(22_012, spirit_guide.clone(), None, &mut st);
    sh_aoe.target_list = vec![alliance.guid, horde.guid, mob.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut sh_aoe);
    assert_eq!(sh_aoe.target_list, vec![alliance.guid]);

    let mut sh_pers = AuraScriptCtxLikeCpp::new(156_758, 0, spirit_guide.guid, alliance.clone());
    sh_pers.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut sh_pers);
    assert_cast(&sh_pers.actions[0], 156_763, None);

    let mut sh_chan = AuraScriptCtxLikeCpp::new(22_011, 0, spirit_guide.guid, spirit_guide.clone());
    sh_chan.remove_mode = 1;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut sh_chan);
    assert!(sh_chan.actions.is_empty());
    sh_chan.remove_mode = 5;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut sh_chan);
    assert_eq!(
        sh_chan.actions,
        vec![ScriptActionLikeCpp::ScheduleDelayedEvent {
            owner_guid: spirit_guide.guid,
            delay_ms: 1_000,
            event: DelayedScriptEventLikeCpp::RecastSpiritHealChannel {
                caster_guid: spirit_guide.guid,
                spell_id: 22_011,
            },
        }]
    );

    let mut wtr = AuraScriptCtxLikeCpp::new(2_584, 0, spirit_guide.guid, alliance.clone());
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut wtr);
    assert!(get_aura_script_state_like_cpp(alliance.guid, 2_584, ObjectGuid::EMPTY).is_none());

    let mut mhc = SpellScriptCtxLikeCpp::new(157_982, alliance.clone(), None, &mut st);
    mhc.hit_heal = 1_000;
    run_spell(&reg, &store, Sh::CalcHealing, &mut mhc);
    assert_eq!(mhc.hit_heal, 2_000);

    let mut mhc_a = AuraScriptCtxLikeCpp::new(271_466, 0, alliance.guid, alliance.clone());
    mhc_a.amount = 500;
    run_aura(&reg, &store, Ah::DoEffectCalcDamageAndHealing, &mut mhc_a);
    assert_eq!(mhc_a.damage_bonus, 500);

    let mut taunt = SpellScriptCtxLikeCpp::new(50_230, mob.clone(), Some(horde.clone()), &mut st);
    taunt.target_list = vec![alliance.guid, horde.guid];
    taunt.effect_value = 355;
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut taunt);
    assert_eq!(taunt.target_list.len(), 1);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut taunt);
    assert!(matches!(
        taunt.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 355,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            ..
        }] if *caster == horde.guid && *target == mob.guid
    ));

    cleanup_all_aura_states_for_unit_like_cpp(alliance.guid);
    cleanup_all_aura_states_for_unit_like_cpp(horde.guid);
}
