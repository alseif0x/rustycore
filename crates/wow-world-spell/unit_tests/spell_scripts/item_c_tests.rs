// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 37 Item Shard C `SpellScript` + `AuraScript`
//! registrations (`spell_item.cpp` lines 2479–3603).

use std::collections::HashSet;

use wow_constants::{Class, PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::{
    PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, PROC_FLAG_DEAL_HELPFUL_SPELL_LIKE_CPP,
};
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::item::{SCRIPT_NAMES_C, register_c};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};

fn item_c_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_c(&mut reg);
    reg
}

fn player_snap(low: i64, class: Class) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.is_alive = true;
    snap.class_id = class as u8;
    snap.race_id = 1;
    snap.health = 10_000;
    snap.max_health = 10_000;
    snap.power_type = PowerType::Mana as u8;
    snap.power = 5_000;
    snap.max_power = 5_000;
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

fn with_flag(flag_bits: u32) -> SpellCastScriptStateLikeCpp {
    SpellCastScriptStateLikeCpp {
        flag_bits,
        ..Default::default()
    }
}

fn with_i32(slot0: i32) -> SpellCastScriptStateLikeCpp {
    SpellCastScriptStateLikeCpp {
        i32_slots: [slot0, 0, 0, 0],
        ..Default::default()
    }
}

fn assert_trig(action: &ScriptActionLikeCpp, expected_spell: u32, expected_target: ObjectGuid) {
    assert_cast_flags(
        action,
        expected_spell,
        expected_target,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
}

fn assert_untrig(action: &ScriptActionLikeCpp, expected_spell: u32, expected_target: ObjectGuid) {
    assert_cast_flags(action, expected_spell, expected_target, 0);
}

fn assert_cast_flags(
    action: &ScriptActionLikeCpp,
    expected_spell: u32,
    expected_target: ObjectGuid,
    expected_flags: u32,
) {
    match action {
        ScriptActionLikeCpp::CastSpell {
            spell_id,
            target,
            triggered_flags,
            ..
        } => {
            assert_eq!(*spell_id, expected_spell);
            assert_eq!(*target, expected_target);
            assert_eq!(*triggered_flags, expected_flags);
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
fn item_c_registers_all_37_exact_script_names_with_expected_kinds_and_args() {
    let reg = item_c_registry();
    assert_eq!(SCRIPT_NAMES_C.len(), 37);
    assert_eq!(reg.len(), 37);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_C {
        assert!(seen.insert(name), "duplicate Item C ScriptName: {name}");
        assert!(reg.contains(name), "missing Item C ScriptName: {name}");
    }

    for aura_name in [
        "spell_magic_eater_food",
        "spell_item_nitro_boosts_backfire",
        "spell_item_purified_shard_of_the_scale",
        "spell_item_shiny_shard_of_the_scale",
        "spell_item_soul_preserver",
        "spell_item_sunwell_exalted_caster_neck",
        "spell_item_sunwell_exalted_melee_neck",
        "spell_item_sunwell_exalted_tank_neck",
        "spell_item_sunwell_exalted_healer_neck",
        "spell_item_death_choice",
        "spell_item_lightning_capacitor",
        "spell_item_thunder_capacitor",
        "spell_item_toc25_normal_caster_trinket",
        "spell_item_toc25_heroic_caster_trinket",
    ] {
        let (_, binding) = reg.get(aura_name).expect("aura script registered");
        assert!(binding.has_aura() && !binding.has_spell(), "{aura_name}");
    }

    for (name, a, b) in [
        ("spell_item_purified_shard_of_the_scale", 69_733, 69_729),
        ("spell_item_shiny_shard_of_the_scale", 69_734, 69_730),
        ("spell_item_sunwell_exalted_caster_neck", 45_479, 45_429),
        ("spell_item_sunwell_exalted_melee_neck", 45_480, 45_428),
        ("spell_item_sunwell_exalted_tank_neck", 45_432, 45_431),
        ("spell_item_sunwell_exalted_healer_neck", 45_478, 45_430),
        ("spell_item_lightning_capacitor", 37_658, 37_661),
        ("spell_item_thunder_capacitor", 54_842, 54_843),
        ("spell_item_toc25_normal_caster_trinket", 67_713, 67_714),
        ("spell_item_toc25_heroic_caster_trinket", 67_759, 67_760),
    ] {
        let (_, binding) = reg.get(name).expect("parameterized script registered");
        assert_eq!(binding.args, ScriptArgsLikeCpp::SpellPair(a, b), "{name}");
    }
}

#[test]
fn air_rifle_book_of_glyph_mastery_and_harvester() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (65_580, "spell_item_red_rider_air_rifle"),
        (64_323, "spell_item_book_of_glyph_mastery"),
        (52_479, "spell_item_gift_of_the_harvester"),
    ]);
    let player = player_snap(8_001, Class::Warrior);
    let npc = creature_snap(10_000, 1, 571);

    let (mut hit_target, mut hit_self) = (false, false);
    for _ in 0..200 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx =
            SpellScriptCtxLikeCpp::new(65_580, player.clone(), Some(npc.clone()), &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ctx);
        assert!(ctx.prevent_default_effect && (ctx.state.flag_bits & 1) == 1);
        assert_trig(&ctx.actions[0], 65_582, player.guid);
        match &ctx.actions[1] {
            ScriptActionLikeCpp::CastSpell {
                spell_id: 67_532,
                target,
                triggered_flags: 0,
                ..
            } if *target == npc.guid => hit_target = true,
            ScriptActionLikeCpp::CastSpell {
                spell_id: 65_577,
                target,
                triggered_flags: 0,
                ..
            } if *target == player.guid => hit_self = true,
            other => panic!("unexpected air rifle action: {other:?}"),
        }
        if hit_target && hit_self {
            break;
        }
    }
    assert!(hit_target && hit_self);

    let mut no_tgt_st = SpellCastScriptStateLikeCpp::default();
    let mut no_tgt = SpellScriptCtxLikeCpp::new(65_580, player.clone(), None, &mut no_tgt_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut no_tgt);
    assert!(no_tgt.prevent_default_effect && no_tgt.actions.is_empty());

    let mut b_ok_st = with_i32(57_001);
    let mut b_ok = SpellScriptCtxLikeCpp::new(64_323, player.clone(), None, &mut b_ok_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut b_ok);
    assert_eq!(b_ok.custom_cast_result, None);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut b_ok);
    assert_eq!(b_ok.state.flag_bits & 0b110, 0b110);

    let mut b_full_st = with_flag(1);
    let mut b_full = SpellScriptCtxLikeCpp::new(64_323, player.clone(), None, &mut b_full_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut b_full);
    assert_eq!(b_full.custom_cast_error, Some(62));

    let mut h_ok_st = with_i32(4);
    let mut h_ok = SpellScriptCtxLikeCpp::new(52_479, player.clone(), None, &mut h_ok_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut h_ok);
    assert_eq!(h_ok.custom_cast_result, None);
    let mut h_max_st = with_i32(5);
    let mut h_max = SpellScriptCtxLikeCpp::new(52_479, player, None, &mut h_max_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut h_max);
    assert_eq!(h_max.custom_cast_error, Some(30));
}

#[test]
fn geyser_vanquished_ashbringer_magic_eater_and_helboar() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (45_890, "spell_item_map_of_the_geyser_fields"),
        (64_981, "spell_item_vanquished_clutches"),
        (28_441, "spell_item_ashbringer"),
        (58_886, "spell_magic_eater_food"),
        (29_276, "spell_item_purify_helboar_meat"),
    ]);
    let player = player_snap(8_002, Class::Mage);
    let mut sinkhole = creature_snap(25_664, 2, 571);
    sinkhole.x = 20.0;

    let mut g_ok_st = SpellCastScriptStateLikeCpp::default();
    let mut g_ok =
        SpellScriptCtxLikeCpp::new(45_890, player.clone(), Some(sinkhole.clone()), &mut g_ok_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut g_ok);
    assert_eq!(g_ok.custom_cast_result, None);
    sinkhole.x = 45.0;
    let mut g_far_st = SpellCastScriptStateLikeCpp::default();
    let mut g_far = SpellScriptCtxLikeCpp::new(
        45_890,
        player.clone(),
        Some(sinkhole.clone()),
        &mut g_far_st,
    );
    run_spell(&reg, &store, Sh::CheckCast, &mut g_far);
    assert_eq!(g_far.custom_cast_error, Some(22));

    let mut v_st = SpellCastScriptStateLikeCpp::default();
    let mut vanq = SpellScriptCtxLikeCpp::new(64_981, player.clone(), None, &mut v_st);
    run_spell(&reg, &store, Sh::EffectHit, &mut vanq);
    assert!(matches!(
        vanq.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 64_982..=64_984,
            ..
        }]
    ));

    let mut ash_npc_st = SpellCastScriptStateLikeCpp::default();
    let mut ash_npc = SpellScriptCtxLikeCpp::new(28_441, sinkhole, None, &mut ash_npc_st);
    run_spell(&reg, &store, Sh::EffectHit, &mut ash_npc);
    assert!(!ash_npc.prevent_default_effect);
    let mut heard = false;
    for _ in 0..800 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ash = SpellScriptCtxLikeCpp::new(28_441, player.clone(), None, &mut st);
        run_spell(&reg, &store, Sh::EffectHit, &mut ash);
        assert!(ash.prevent_default_effect);
        if (ash.state.flag_bits & 1) != 0 {
            assert!((8_906..=8_928).contains(&ash.state.i32_slots[0]));
            heard = true;
            break;
        }
    }
    assert!(heard, "Ashbringer 1/61 sound roll should trigger");

    let mut food_e0 = AuraScriptCtxLikeCpp::new(58_886, 0, player.guid, player.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut food_e0);
    assert!(!food_e0.prevent_default_action && food_e0.actions.is_empty());
    let mut food = AuraScriptCtxLikeCpp::new(58_886, 1, player.guid, player.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut food);
    assert!(food.prevent_default_action);
    assert!(matches!(
        food.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 58_891 | 57_288 | 57_139 | 57_111 | 57_286 | 57_291,
            ..
        }]
    ));

    let mut hb_st = SpellCastScriptStateLikeCpp::default();
    let mut hb = SpellScriptCtxLikeCpp::new(29_276, player, None, &mut hb_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut hb);
    assert!(matches!(
        hb.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 29_277 | 29_278,
            ..
        }]
    ));
}

#[test]
fn nigh_poultryizer_socrethar_and_demon_broiled() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (30_458, "spell_item_nigh_invulnerability"),
        (30_507, "spell_item_poultryizer"),
        (35_745, "spell_item_socrethars_stone"),
        (43_723, "spell_item_demon_broiled_surprise"),
    ]);
    let mut player = player_snap(8_003, Class::Rogue);
    let mut fb = creature_snap(19_973, 3, 530);

    let mut n_no_st = SpellCastScriptStateLikeCpp::default();
    let mut n_no = SpellScriptCtxLikeCpp::new(30_458, player.clone(), None, &mut n_no_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut n_no);
    assert!(n_no.actions.is_empty());
    let mut n_ok_st = SpellCastScriptStateLikeCpp::default();
    let mut n_ok = SpellScriptCtxLikeCpp::new(30_458, player.clone(), None, &mut n_ok_st);
    n_ok.cast_item_entry = Some(23_825);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut n_ok);
    assert!(matches!(
        n_ok.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 30_456 | 30_457,
            ..
        }]
    ));

    let mut p_st = SpellCastScriptStateLikeCpp::default();
    let mut p = SpellScriptCtxLikeCpp::new(30_507, player.clone(), Some(fb.clone()), &mut p_st);
    p.cast_item_entry = Some(23_835);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut p);
    assert!(matches!(
        p.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell { spell_id: 30_501 | 30_504, target, .. }]
            if *target == fb.guid
    ));

    for (area, expected) in [
        (3_900_u32, Some(35_743_u32)),
        (3_742, Some(35_744)),
        (1, None),
    ] {
        player.area_id = area;
        let mut s_st = SpellCastScriptStateLikeCpp::default();
        let mut s = SpellScriptCtxLikeCpp::new(35_745, player.clone(), None, &mut s_st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut s);
        match expected {
            Some(sid) => assert_trig(&s.actions[0], sid, player.guid),
            None => assert!(s.actions.is_empty()),
        }
    }

    let mut db_q_st = with_flag(1);
    let mut db_q = SpellScriptCtxLikeCpp::new(43_723, player.clone(), None, &mut db_q_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut db_q);
    assert_eq!(
        db_q.custom_cast_result,
        Some(SpellCastResult::CantDoThatRightNow as u8)
    );
    let mut db_a_st = SpellCastScriptStateLikeCpp::default();
    let mut db_a =
        SpellScriptCtxLikeCpp::new(43_723, player.clone(), Some(fb.clone()), &mut db_a_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut db_a);
    assert_eq!(
        db_a.custom_cast_result,
        Some(SpellCastResult::NotHere as u8)
    );
    fb.is_alive = false;
    let mut db_ok_st = SpellCastScriptStateLikeCpp::default();
    let mut db_ok = SpellScriptCtxLikeCpp::new(43_723, player.clone(), Some(fb), &mut db_ok_st);
    db_ok.effect_index = 1;
    run_spell(&reg, &store, Sh::CheckCast, &mut db_ok);
    assert_eq!(db_ok.custom_cast_result, None);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut db_ok);
    assert_untrig(&db_ok.actions[0], 43_753, player.guid);
}

#[test]
fn raptor_leviroth_gem_nitro_boosts_and_backfire() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (42_336, "spell_item_complete_raptor_capture"),
        (49_876, "spell_item_impale_leviroth"),
        (23_725, "spell_item_lifegiving_gem"),
        (55_016, "spell_item_nitro_boosts"),
        (54_621, "spell_item_nitro_boosts_backfire"),
    ]);
    let mut player = player_snap(8_004, Class::Hunter);
    player.z = 100.0;
    let raptor = creature_snap(23_873, 4, 530);

    let mut r_st = SpellCastScriptStateLikeCpp::default();
    let mut rap =
        SpellScriptCtxLikeCpp::new(42_336, player.clone(), Some(raptor.clone()), &mut r_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rap);
    assert_eq!(rap.state.guid_slot, Some(raptor.guid));
    assert_trig(&rap.actions[0], 42_337, player.guid);

    let mut lev = creature_snap(26_452, 5, 571);
    lev.health = 19_000;
    let mut l_ok_st = SpellCastScriptStateLikeCpp::default();
    let mut l_ok =
        SpellScriptCtxLikeCpp::new(49_876, player.clone(), Some(lev.clone()), &mut l_ok_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut l_ok);
    assert_trig(&l_ok.actions[0], 49_882, lev.guid);
    lev.health = 18_999;
    let mut l_low_st = SpellCastScriptStateLikeCpp::default();
    let mut l_low = SpellScriptCtxLikeCpp::new(49_876, player.clone(), Some(lev), &mut l_low_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut l_low);
    assert!(l_low.actions.is_empty());

    let mut g_st = SpellCastScriptStateLikeCpp::default();
    let mut gem = SpellScriptCtxLikeCpp::new(23_725, player.clone(), None, &mut g_st);
    run_spell(&reg, &store, Sh::EffectHit, &mut gem);
    assert_trig(&gem.actions[0], 23_782, player.guid);
    assert_trig(&gem.actions[1], 23_783, player.guid);

    let mut nb_st = with_flag(1);
    let mut nb = SpellScriptCtxLikeCpp::new(55_016, player.clone(), None, &mut nb_st);
    nb.cast_item_entry = Some(40_549);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut nb);
    assert_trig(&nb.actions[0], 54_861, player.guid);

    let mut bf = AuraScriptCtxLikeCpp::new(54_621, 1, player.guid, player.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut bf);
    bf.owner.z = 115.0;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut bf);
    assert!(bf.prevent_default_action && bf.actions.is_empty());
    bf.owner.z = 110.0;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut bf);
    assert!(bf.actions.iter().any(|a| matches!(
        a,
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 54_621,
            ..
        }
    )));
    assert!(get_aura_script_state_like_cpp(player.guid, 54_621, player.guid).is_none());
    cleanup_all_aura_states_for_unit_like_cpp(player.guid);
}

#[test]
fn rocket_boots_injector_and_pygmy_oil() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (30_451, "spell_item_rocket_boots"),
        (67_489, "spell_item_runic_healing_injector"),
        (53_804, "spell_item_pygmy_oil"),
    ]);
    let mut eng = player_snap(8_005, Class::Hunter);
    eng.known_spell_ids.push(51_306);
    let plain = player_snap(8_008, Class::Hunter);

    let mut rb_w_st = with_flag(1);
    let mut rb_w = SpellScriptCtxLikeCpp::new(30_451, eng.clone(), None, &mut rb_w_st);
    run_spell(&reg, &store, Sh::CheckCast, &mut rb_w);
    assert_eq!(
        rb_w.custom_cast_result,
        Some(SpellCastResult::OnlyAbovewater as u8)
    );
    let mut rb_ok_st = SpellCastScriptStateLikeCpp::default();
    let mut rb_ok = SpellScriptCtxLikeCpp::new(30_451, eng.clone(), None, &mut rb_ok_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rb_ok);
    assert!(matches!(
        rb_ok.actions[0],
        ScriptActionLikeCpp::ResetCooldown {
            spell_id: 30_452,
            ..
        }
    ));
    assert_trig(&rb_ok.actions[1], 30_452, eng.guid);

    let mut ie_st = SpellCastScriptStateLikeCpp::default();
    let mut ie = SpellScriptCtxLikeCpp::new(67_489, eng.clone(), None, &mut ie_st);
    ie.hit_heal = 4_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ie);
    assert_eq!(ie.hit_heal, 5_000);
    let mut ip_st = SpellCastScriptStateLikeCpp::default();
    let mut ip = SpellScriptCtxLikeCpp::new(67_489, plain, None, &mut ip_st);
    ip.hit_heal = 4_000;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ip);
    assert_eq!(ip.hit_heal, 4_000);

    let mut py_ref_snap = eng.clone();
    py_ref_snap.active_aura_spell_ids.push(53_806);
    let mut pr_st = SpellCastScriptStateLikeCpp::default();
    let mut pr = SpellScriptCtxLikeCpp::new(53_804, py_ref_snap, None, &mut pr_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut pr);
    assert!(matches!(
        pr.actions.as_slice(),
        [ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 53_806,
            duration_ms: 600_000,
            ..
        }]
    ));

    let mut py_five = eng.clone();
    py_five.active_aura_stacks.push((53_805, 5));
    let mut transformed = false;
    for _ in 0..100 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx = SpellScriptCtxLikeCpp::new(53_804, py_five.clone(), None, &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ctx);
        if ctx.actions.len() == 2 {
            assert_remove(&ctx.actions[0], 53_805);
            assert_trig(&ctx.actions[1], 53_806, eng.guid);
            transformed = true;
            break;
        }
    }
    assert!(transformed);
}

#[test]
fn compass_chicken_muisek_soulcatcher_and_toy_train() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (67_024, "spell_item_unusual_compass"),
        (51_036, "spell_item_chicken_cover"),
        (11_885, "spell_item_muisek_vessel"),
        (46_485, "spell_item_greatmothers_soulcatcher"),
        (61_551, "spell_item_toy_train_set_pulse"),
    ]);
    let p1 = player_snap(8_006, Class::Priest);
    let p2 = player_snap(8_007, Class::Shaman);
    let mut chicken = creature_snap(28_161, 6, 571);

    let mut comp_st = SpellCastScriptStateLikeCpp::default();
    let mut comp = SpellScriptCtxLikeCpp::new(67_024, p1.clone(), None, &mut comp_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut comp);
    assert_eq!(comp.state.flag_bits & 1, 1);
    assert!((0.0..std::f32::consts::TAU).contains(&comp.state.f32_slots[0]));

    let mut chk_st = SpellCastScriptStateLikeCpp::default();
    let mut chk =
        SpellScriptCtxLikeCpp::new(51_036, p1.clone(), Some(chicken.clone()), &mut chk_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut chk);
    assert_trig(&chk.actions[0], 51_037, p1.guid);
    assert!(matches!(
        chk.actions[1],
        ScriptActionLikeCpp::ModifyHealth { delta, .. } if delta < 0
    ));
    chicken.active_aura_spell_ids.push(51_959);
    let mut chk_net_st = SpellCastScriptStateLikeCpp::default();
    let mut chk_net =
        SpellScriptCtxLikeCpp::new(51_036, p1.clone(), Some(chicken.clone()), &mut chk_net_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut chk_net);
    assert!(chk_net.actions.is_empty());

    let mut mui_alive_st = SpellCastScriptStateLikeCpp::default();
    let mut mui_alive =
        SpellScriptCtxLikeCpp::new(11_885, p1.clone(), Some(chicken.clone()), &mut mui_alive_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut mui_alive);
    assert_eq!(mui_alive.state.flag_bits, 0);
    chicken.is_alive = false;
    let mut mui_dead_st = SpellCastScriptStateLikeCpp::default();
    let mut mui_dead =
        SpellScriptCtxLikeCpp::new(11_885, p1.clone(), Some(chicken.clone()), &mut mui_dead_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut mui_dead);
    assert_eq!(mui_dead.state.guid_slot, Some(chicken.guid));
    assert_eq!(mui_dead.state.flag_bits & 1, 1);

    let mut gm_none_st = SpellCastScriptStateLikeCpp::default();
    let mut gm_none = SpellScriptCtxLikeCpp::new(46_485, p1.clone(), None, &mut gm_none_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut gm_none);
    assert!(gm_none.actions.is_empty());
    let mut gm_st = SpellCastScriptStateLikeCpp::default();
    let mut gm = SpellScriptCtxLikeCpp::new(46_485, p1.clone(), Some(chicken.clone()), &mut gm_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut gm);
    assert_untrig(&gm.actions[0], 46_486, p1.guid);

    let mut tr_st = SpellCastScriptStateLikeCpp::default();
    let mut tr = SpellScriptCtxLikeCpp::new(61_551, p1.clone(), Some(p2.clone()), &mut tr_st);
    tr.target_list = vec![p1.guid, chicken.guid, p2.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut tr);
    assert_eq!(tr.target_list, vec![p1.guid, p2.guid]);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut tr);
    assert_eq!(tr.state.i32_slots[0], 275);
    assert_eq!(tr.state.i32_slots[1], 264);
}

#[test]
fn shard_of_scale_soul_preserver_and_sunwell_necks() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (69_755, "spell_item_purified_shard_of_the_scale"),
        (69_739, "spell_item_shiny_shard_of_the_scale"),
        (60_510, "spell_item_soul_preserver"),
        (45_481, "spell_item_sunwell_exalted_caster_neck"),
        (45_482, "spell_item_sunwell_exalted_melee_neck"),
        (45_483, "spell_item_sunwell_exalted_tank_neck"),
        (45_484, "spell_item_sunwell_exalted_healer_neck"),
    ]);
    let paladin = player_snap(8_010, Class::Paladin);
    let enemy = creature_snap(36_597, 7, 631);

    for (aura_id, heal_proc, dmg_proc) in [
        (69_755_u32, 69_733_u32, 69_729_u32),
        (69_739, 69_734, 69_730),
    ] {
        let mut s = AuraScriptCtxLikeCpp::new(aura_id, 0, paladin.guid, paladin.clone());
        s.target = Some(enemy.clone());
        s.proc_type_mask =
            PROC_FLAG_DEAL_HELPFUL_SPELL_LIKE_CPP | PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP;
        run_aura(&reg, &store, Ah::OnEffectProc, &mut s);
        assert!(s.prevent_default_action && s.actions.len() == 2);
        assert_trig(&s.actions[0], heal_proc, enemy.guid);
        assert_trig(&s.actions[1], dmg_proc, enemy.guid);
    }

    for (class, expected) in [
        (Class::Druid, Some(60_512_u32)),
        (Class::Paladin, Some(60_513)),
        (Class::Priest, Some(60_514)),
        (Class::Shaman, Some(60_515)),
        (Class::Warrior, None),
    ] {
        let healer = player_snap(8_020 + i64::from(class as u8), class);
        let mut sp = AuraScriptCtxLikeCpp::new(60_510, 0, healer.guid, healer.clone());
        run_aura(&reg, &store, Ah::OnEffectProc, &mut sp);
        assert!(sp.prevent_default_action);
        match expected {
            Some(sid) => assert_trig(&sp.actions[0], sid, healer.guid),
            None => assert!(sp.actions.is_empty()),
        }
    }

    let mut npc_chk = AuraScriptCtxLikeCpp::new(45_481, 0, enemy.guid, enemy.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut npc_chk);
    assert!(!npc_chk.allow_proc);

    for (neck_id, aldor_spell, scryer_spell) in [
        (45_481_u32, 45_479_u32, 45_429_u32),
        (45_482, 45_480, 45_428),
        (45_483, 45_432, 45_431),
        (45_484, 45_478, 45_430),
    ] {
        with_aura_script_state_mut_like_cpp(paladin.guid, neck_id, paladin.guid, |st| {
            st.flag_bits = 0b11;
        });
        let mut nk = AuraScriptCtxLikeCpp::new(neck_id, 0, paladin.guid, paladin.clone());
        nk.target = Some(enemy.clone());
        run_aura(&reg, &store, Ah::OnEffectProc, &mut nk);
        assert_eq!(nk.actions.len(), 2);
        assert_trig(&nk.actions[0], aldor_spell, enemy.guid);
        assert_trig(&nk.actions[1], scryer_spell, enemy.guid);
    }
    cleanup_all_aura_states_for_unit_like_cpp(paladin.guid);
}

#[test]
fn death_choice_and_trinket_stack_procs_and_removal() {
    let reg = item_c_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (67_702, "spell_item_death_choice"),
        (67_771, "spell_item_death_choice"),
        (37_657, "spell_item_lightning_capacitor"),
        (54_841, "spell_item_thunder_capacitor"),
        (67_712, "spell_item_toc25_normal_caster_trinket"),
        (67_758, "spell_item_toc25_heroic_caster_trinket"),
    ]);
    let paladin = player_snap(8_030, Class::Paladin);
    let rogue = player_snap(8_031, Class::Rogue);
    let enemy = creature_snap(36_597, 8, 631);

    with_aura_script_state_mut_like_cpp(rogue.guid, 67_702, rogue.guid, |st| {
        st.f32_slots[0] = 500.0;
        st.f32_slots[1] = 500.0;
    });
    let mut dc_tie = AuraScriptCtxLikeCpp::new(67_702, 0, rogue.guid, rogue.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dc_tie);
    assert_trig(&dc_tie.actions[0], 67_703, rogue.guid);

    let mut dc_h = AuraScriptCtxLikeCpp::new(67_771, 0, paladin.guid, paladin.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dc_h);
    assert_trig(&dc_h.actions[0], 67_773, paladin.guid);

    for (aura_id, stack_id, trig_id, req_stacks) in [
        (37_657_u32, 37_658_u32, 37_661_u32, 3_u8),
        (54_841, 54_842, 54_843, 4),
        (67_712, 67_713, 67_714, 8),
        (67_758, 67_759, 67_760, 8),
    ] {
        let mut building = paladin.clone();
        building.active_aura_stacks.push((stack_id, req_stacks - 2));
        let mut p1 = AuraScriptCtxLikeCpp::new(aura_id, 0, paladin.guid, building);
        p1.amount = i32::from(req_stacks);
        p1.target = Some(enemy.clone());
        run_aura(&reg, &store, Ah::OnEffectProc, &mut p1);
        assert_eq!(p1.actions.len(), 1);
        assert_trig(&p1.actions[0], stack_id, paladin.guid);

        let mut ready = paladin.clone();
        ready.active_aura_stacks.push((stack_id, req_stacks - 1));
        let mut p2 = AuraScriptCtxLikeCpp::new(aura_id, 0, paladin.guid, ready);
        p2.amount = i32::from(req_stacks);
        p2.target = Some(enemy.clone());
        run_aura(&reg, &store, Ah::OnEffectProc, &mut p2);
        assert_eq!(p2.actions.len(), 3);
        assert_trig(&p2.actions[0], stack_id, paladin.guid);
        assert_remove(&p2.actions[1], stack_id);
        assert_trig(&p2.actions[2], trig_id, enemy.guid);

        let mut rem = AuraScriptCtxLikeCpp::new(aura_id, 0, paladin.guid, paladin.clone());
        run_aura(&reg, &store, Ah::AfterEffectRemove, &mut rem);
        assert_remove(&rem.actions[0], stack_id);
    }

    cleanup_all_aura_states_for_unit_like_cpp(paladin.guid);
    cleanup_all_aura_states_for_unit_like_cpp(rogue.guid);
}
