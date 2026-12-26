// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 27 Shaman `SpellScript` + `AuraScript`
//! registrations (`spell_shaman.cpp`, Wave `P2.247`).

use std::collections::HashSet;

use wow_constants::Class;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::classes::shaman;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

fn shaman_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    shaman::register(&mut reg);
    reg
}

fn shaman_player(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = Class::Shaman as u8;
    snap.health = health;
    snap.max_health = max_health;
    snap
}

fn class_player(low: i64, class: Class) -> UnitScriptSnapshotLikeCpp {
    let mut snap = shaman_player(low, 20_000, 20_000);
    snap.class_id = class as u8;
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
fn shaman_registers_all_27_exact_script_names_with_expected_kinds() {
    let reg = shaman_registry();
    assert_eq!(shaman::SCRIPT_NAMES.len(), 27);
    assert_eq!(reg.len(), 27);

    let mut seen = HashSet::new();
    for &name in shaman::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate Shaman ScriptName: {name}");
        assert!(reg.contains(name), "missing Shaman ScriptName: {name}");
    }

    let (_, rain) = reg
        .get("spell_sha_healing_rain")
        .expect("spell_sha_healing_rain must be registered");
    assert!(rain.has_spell());
    assert!(rain.has_aura());
}

#[test]
fn elemental_overloads_and_earth_shock() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (45_297, "spell_sha_chain_lightning_overload"),
        (45_297, "spell_sha_mastery_elemental_overload_proc"),
        (45_284, "spell_sha_lightning_bolt_overload"),
        (45_284, "spell_sha_mastery_elemental_overload_proc"),
        (8_042, "spell_sha_earth_shock"),
    ]);

    let mut caster = shaman_player(9_001, 25_000, 25_000);
    caster
        .active_aura_spell_ids
        .extend([343_725, 168_534, 394_651]);
    let target = creature_snap(31_146, 9_001, 100_000);

    // Chain Lightning Overload: 3 targets * 4 Maelstrom = 12, and 85% overload damage.
    let mut cl_state = SpellCastScriptStateLikeCpp {
        i32_slots: [4, 0, 0, 0],
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut cl_ctx =
        SpellScriptCtxLikeCpp::new(45_297, caster.clone(), Some(target.clone()), &mut cl_state);
    cl_ctx.target_list = vec![
        ObjectGuid::create_creature_like_cpp(1, 0, 1, 9_001),
        ObjectGuid::create_creature_like_cpp(1, 0, 1, 9_002),
        ObjectGuid::create_creature_like_cpp(1, 0, 1, 9_003),
    ];
    cl_ctx.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::EffectLaunch, &mut cl_ctx);
    assert_single_cast(&cl_ctx.actions, 218_558, Some(12));
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut cl_ctx);
    assert_eq!(cl_ctx.hit_damage, 850);

    // Lightning Bolt Overload: default 3 Maelstrom, explicit 75% mastery modifier.
    let mut lb_state = SpellCastScriptStateLikeCpp {
        i32_slots: [0, 75, 0, 0],
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut lb_ctx =
        SpellScriptCtxLikeCpp::new(45_284, caster.clone(), Some(target.clone()), &mut lb_state);
    lb_ctx.hit_damage = 2_000;
    run_spell(&reg, &store, Sh::EffectLaunch, &mut lb_ctx);
    assert_single_cast(&lb_ctx.actions, 214_816, Some(3));
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut lb_ctx);
    assert_eq!(lb_ctx.hit_damage, 1_500);

    // Earth Shock consumes T29 2P (+20% explicit -> 1_200) and removes 394_651.
    let mut es_state = SpellCastScriptStateLikeCpp {
        i32_slots: [20, 0, 0, 0],
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut es_ctx = SpellScriptCtxLikeCpp::new(8_042, caster, Some(target), &mut es_state);
    es_ctx.hit_damage = 1_000;
    run_spell(&reg, &store, Sh::OnHit, &mut es_ctx);
    assert_eq!(es_ctx.hit_damage, 1_200);
    assert!(matches!(
        es_ctx.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 394_651,
            ..
        }]
    ));
}

#[test]
fn earthquake_multiplier_and_tick_deduplication() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (61_882, "spell_sha_earthquake"),
        (77_478, "spell_sha_earthquake_tick"),
    ]);

    let mut caster = shaman_player(9_011, 25_000, 25_000);
    caster
        .active_aura_spell_ids
        .extend([336_217, 384_088, 394_651]);
    let target = creature_snap(31_146, 9_011, 100_000);

    // Multiplicative buffs: 1.0 * 2.2 * 2.0 * 1.15 = 5.06, all 3 auras removed.
    let mut eq_state = SpellCastScriptStateLikeCpp::default();
    let mut eq_ctx = SpellScriptCtxLikeCpp::new(61_882, caster.clone(), None, &mut eq_state);
    eq_ctx.effect_index = 2;
    run_spell(&reg, &store, Sh::EffectLaunch, &mut eq_ctx);
    assert!((eq_ctx.state.f32_slots[0] - 5.06_f32).abs() < 1e-3);
    assert_eq!(eq_ctx.actions.len(), 3);

    // Earthquake tick knocks down at most once per AreaTrigger instance.
    let at_1 = ObjectGuid::create_world_object(HighGuid::AreaTrigger, 0, 1, 0, 0, 8_382, 9_011);
    let at_2 = ObjectGuid::create_world_object(HighGuid::AreaTrigger, 0, 1, 0, 0, 8_382, 9_012);
    let mut tick_state = SpellCastScriptStateLikeCpp::default();
    let mut first_tick = SpellScriptCtxLikeCpp::new(
        77_478,
        caster.clone(),
        Some(target.clone()),
        &mut tick_state,
    );
    first_tick.effect_value = 100;
    first_tick.original_caster_guid = Some(at_1);
    run_spell(&reg, &store, Sh::OnHit, &mut first_tick);
    assert_single_cast(&first_tick.actions, 77_505, None);

    let mut repeat_tick = SpellScriptCtxLikeCpp::new(
        77_478,
        caster.clone(),
        Some(target.clone()),
        &mut tick_state,
    );
    repeat_tick.effect_value = 100;
    repeat_tick.original_caster_guid = Some(at_1);
    run_spell(&reg, &store, Sh::OnHit, &mut repeat_tick);
    assert!(repeat_tick.actions.is_empty());

    let mut other_at_tick = SpellScriptCtxLikeCpp::new(
        77_478,
        caster.clone(),
        Some(target.clone()),
        &mut tick_state,
    );
    other_at_tick.effect_value = 100;
    other_at_tick.original_caster_guid = Some(at_2);
    run_spell(&reg, &store, Sh::OnHit, &mut other_at_tick);
    assert_single_cast(&other_at_tick.actions, 77_505, None);

    cleanup_all_aura_states_for_unit_like_cpp(caster.guid);
    cleanup_all_aura_states_for_unit_like_cpp(target.guid);
}

#[test]
fn healing_rain_pair_and_target_limits() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (73_920, "spell_sha_healing_rain"),
        (73_921, "spell_sha_healing_rain_target_limit"),
        (52_042, "spell_sha_healing_stream_totem_heal"),
    ]);
    let caster = shaman_player(9_002, 20_000, 20_000);
    let dummy_guid = ObjectGuid::create_creature_like_cpp(1, 0, 73_400, 9_002);

    let mut st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(dummy_guid),
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut cast_ctx = SpellScriptCtxLikeCpp::new(73_920, caster.clone(), None, &mut st);
    cast_ctx.expl_dest = Some((12.5, 34.0, 5.5));
    run_spell(&reg, &store, Sh::AfterHit, &mut cast_ctx);
    assert_eq!(cast_ctx.actions.len(), 2);
    assert!(matches!(
        cast_ctx.actions[0],
        ScriptActionLikeCpp::SummonCreature {
            entry: 73_400,
            despawn_ms: 10_000,
            ..
        }
    ));
    assert_cast(&cast_ctx.actions[1], 147_490, None);

    let mut aura_ctx = AuraScriptCtxLikeCpp::new(73_920, 1, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut aura_ctx);
    assert!(matches!(
        aura_ctx.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 73_921,
            dest: Some((x, y, z)),
            ..
        }] if (*x - 12.5_f32).abs() < 1e-4
            && (*y - 34.0_f32).abs() < 1e-4
            && (*z - 5.5_f32).abs() < 1e-4
    ));

    aura_ctx.actions.clear();
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut aura_ctx);
    assert!(matches!(
        aura_ctx.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            target,
            spell_id: 147_490,
            ..
        }] if *target == dummy_guid
    ));
    assert!(get_aura_script_state_like_cpp(caster.guid, 73_920, caster.guid).is_none());

    // Target limits: Healing Rain caps at 6, Healing Stream Totem caps at 1.
    let ten_allies: Vec<ObjectGuid> = (1..=10)
        .map(|idx| ObjectGuid::create_player(1, 9_100 + idx))
        .collect();
    let mut hr_limit = SpellScriptCtxLikeCpp::new(73_921, caster.clone(), None, &mut st);
    hr_limit.target_list.clone_from(&ten_allies);
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut hr_limit);
    assert_eq!(hr_limit.target_list.len(), 6);
    assert!(hr_limit.target_list.iter().all(|g| ten_allies.contains(g)));

    let mut hst_limit = SpellScriptCtxLikeCpp::new(52_042, caster, None, &mut st);
    hst_limit.target_list.clone_from(&ten_allies);
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut hst_limit);
    assert_eq!(hst_limit.target_list.len(), 1);
    assert!(ten_allies.contains(&hst_limit.target_list[0]));
}

#[test]
fn item_t2_lightning_shield_and_mana_surge() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (23_551, "spell_sha_item_lightning_shield"),
        (23_552, "spell_sha_item_lightning_shield_trigger"),
        (23_572, "spell_sha_item_mana_surge"),
    ]);
    let owner = shaman_player(9_003, 20_000, 20_000);
    let enemy = creature_snap(31_146, 9_003, 40_000);

    let mut ls = AuraScriptCtxLikeCpp::new(23_551, 0, owner.guid, owner.clone());
    ls.target = Some(enemy.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut ls);
    assert!(ls.prevent_default_action);
    assert!(matches!(
        ls.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            target,
            spell_id: 23_552,
            ..
        }] if *target == enemy.guid
    ));

    let mut ls_trig = AuraScriptCtxLikeCpp::new(23_552, 0, owner.guid, owner.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut ls_trig);
    assert!(ls_trig.prevent_default_action);
    assert_single_cast(&ls_trig.actions, 27_635, None);

    // Mana Surge: rejects proc without spell, refunds 35% of mana cost (1_000 -> 350).
    let mut ms = AuraScriptCtxLikeCpp::new(23_572, 0, owner.guid, owner);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut ms);
    assert!(!ms.allow_proc);
    ms.allow_proc = true;
    ms.proc_spell_id = 49_273;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut ms);
    assert!(ms.allow_proc);
    ms.amount = 1_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut ms);
    assert!(ms.prevent_default_action);
    assert_single_cast(&ms.actions, 23_571, Some(350));
}

#[test]
fn item_t6_trinket_and_t10_elemental_2p() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (40_463, "spell_sha_item_t6_trinket"),
        (70_811, "spell_sha_item_t10_elemental_2p_bonus"),
    ]);
    let owner = shaman_player(9_013, 20_000, 20_000);
    let enemy = creature_snap(31_146, 9_013, 40_000);

    assert_eq!(
        shaman::resolve_t6_trinket_proc_spell_and_chance(49_276),
        Some((40_465, 10))
    );
    assert_eq!(
        shaman::resolve_t6_trinket_proc_spell_and_chance(49_238),
        Some((40_465, 15))
    );
    assert_eq!(
        shaman::resolve_t6_trinket_proc_spell_and_chance(17_364),
        Some((40_466, 50))
    );
    assert_eq!(
        shaman::resolve_t6_trinket_proc_spell_and_chance(8_042),
        None
    );

    let mut t6_miss = AuraScriptCtxLikeCpp::new(40_463, 0, owner.guid, owner.clone());
    t6_miss.proc_spell_id = 8_042;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t6_miss);
    assert!(t6_miss.prevent_default_action);
    assert!(t6_miss.actions.is_empty());

    let mut procced_power_surge = false;
    for _ in 0..64 {
        let mut t6_hit = AuraScriptCtxLikeCpp::new(40_463, 0, owner.guid, owner.clone());
        t6_hit.proc_spell_id = 17_364;
        run_aura(&reg, &store, Ah::OnEffectProc, &mut t6_hit);
        if matches!(
            t6_hit.actions.as_slice(),
            [ScriptActionLikeCpp::CastSpell {
                spell_id: 40_466,
                ..
            }]
        ) {
            procced_power_surge = true;
            break;
        }
    }
    assert!(procced_power_surge);

    // T10 Elemental 2P: reduces Elemental Mastery cooldown on players only.
    let mut t10_2p = AuraScriptCtxLikeCpp::new(70_811, 0, owner.guid, owner);
    t10_2p.amount = 2_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t10_2p);
    assert!(t10_2p.prevent_default_action);
    assert!(matches!(
        t10_2p.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyCooldown {
            spell_id: 16_166,
            delta_ms: -2_000,
            ..
        }]
    ));

    let mut t10_2p_npc = AuraScriptCtxLikeCpp::new(70_811, 0, enemy.guid, enemy);
    t10_2p_npc.amount = 2_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t10_2p_npc);
    assert!(t10_2p_npc.actions.is_empty());
}

#[test]
fn lava_burst_and_lava_surge_proc_scripts() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (51_505, "spell_sha_lava_burst"),
        (77_756, "spell_sha_lava_surge"),
        (77_762, "spell_sha_lava_surge_proc"),
    ]);
    let mut caster = shaman_player(9_004, 20_000, 20_000);
    caster
        .active_aura_spell_ids
        .extend([201_909, 77_762, 279_830]);
    let target = creature_snap(31_146, 9_004, 50_000);

    // Lava Burst spreads Path of Flames and resets Lava Burst cooldown if Lava Surge unconsumed.
    let mut lb_st = SpellCastScriptStateLikeCpp::default();
    let mut lb_ctx =
        SpellScriptCtxLikeCpp::new(51_505, caster.clone(), Some(target.clone()), &mut lb_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut lb_ctx);
    run_spell(&reg, &store, Sh::AfterCast, &mut lb_ctx);
    assert_eq!(lb_ctx.actions.len(), 2);
    assert_cast(&lb_ctx.actions[0], 210_621, None);
    assert!(matches!(
        lb_ctx.actions[1],
        ScriptActionLikeCpp::ResetCooldown {
            spell_id: 51_505,
            ..
        }
    ));

    // When Lava Surge was already consumed as a spellmod on this cast, no ResetCooldown is emitted.
    let mut consumed_st = SpellCastScriptStateLikeCpp {
        flag_bits: 0x0001,
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut consumed_ctx =
        SpellScriptCtxLikeCpp::new(51_505, caster.clone(), None, &mut consumed_st);
    run_spell(&reg, &store, Sh::AfterCast, &mut consumed_ctx);
    assert!(consumed_ctx.actions.is_empty());

    // Lava Surge chance helper + DoCheckEffectProc + OnEffectProc.
    assert_eq!(shaman::lava_surge_effective_proc_chance(10, false, 0), 10);
    assert_eq!(shaman::lava_surge_effective_proc_chance(10, true, 0), 15);
    let mut surge = AuraScriptCtxLikeCpp::new(77_756, 0, caster.guid, caster.clone());
    surge.amount = 95;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut surge);
    assert!(surge.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut surge);
    assert!(surge.prevent_default_action);
    assert_single_cast(&surge.actions, 77_762, None);

    // Lava Surge Proc resets Lava Burst cooldown for player casters only.
    let mut proc_ok = SpellScriptCtxLikeCpp::new(77_762, caster, None, &mut lb_st);
    run_spell(&reg, &store, Sh::AfterHit, &mut proc_ok);
    assert!(matches!(
        proc_ok.actions.as_slice(),
        [ScriptActionLikeCpp::ResetCooldown {
            spell_id: 51_505,
            ..
        }]
    ));
    let mut proc_npc = SpellScriptCtxLikeCpp::new(77_762, target, None, &mut lb_st);
    run_spell(&reg, &store, Sh::AfterHit, &mut proc_npc);
    assert!(proc_npc.actions.is_empty());
}

#[test]
fn natures_guardian_spirit_wolf_and_tidal_waves() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (30_884, "spell_sha_natures_guardian"),
        (2_645, "spell_sha_spirit_wolf"),
        (51_564, "spell_sha_tidal_waves"),
    ]);
    let mut caster = shaman_player(9_014, 5_000, 20_000);
    caster.active_aura_spell_ids.extend([260_878, 2_645]);

    // Nature's Guardian: 5_000 / 20_000 = 25% (< 30% -> true); 15_000 / 20_000 = 75% (false).
    let mut ng_low = AuraScriptCtxLikeCpp::new(30_884, 0, caster.guid, caster.clone());
    ng_low.amount = 30;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut ng_low);
    assert!(ng_low.allow_proc);
    let high_hp = shaman_player(9_005, 15_000, 20_000);
    let mut ng_high = AuraScriptCtxLikeCpp::new(30_884, 0, high_hp.guid, high_hp);
    ng_high.amount = 30;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut ng_high);
    assert!(!ng_high.allow_proc);

    // Spirit Wolf applies periodic on Ghost Wolf + Talent and strips both on remove.
    let mut sw = AuraScriptCtxLikeCpp::new(2_645, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut sw);
    assert_single_cast(&sw.actions, 260_882, None);
    sw.actions.clear();
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut sw);
    assert_eq!(sw.actions.len(), 2);
    assert!(matches!(
        sw.actions[0],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 260_882,
            ..
        }
    ));
    assert!(matches!(
        sw.actions[1],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 260_881,
            ..
        }
    ));

    // Tidal Waves sets BP0 = -amount and BP1 = +amount.
    let mut tw = AuraScriptCtxLikeCpp::new(51_564, 0, caster.guid, caster);
    tw.amount = 30;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut tw);
    assert!(tw.prevent_default_action);
    assert!(matches!(
        tw.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 53_390,
            bp: [Some(-30), Some(30), None],
            ..
        }]
    ));
}

#[test]
fn tier_bonuses_t3_and_windfury_weapon() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (28_823, "spell_sha_t3_6p_bonus"),
        (28_820, "spell_sha_t3_8p_bonus"),
        (33_757, "spell_sha_windfury_weapon"),
    ]);
    let mut owner = shaman_player(9_006, 20_000, 20_000);
    let enemy = creature_snap(31_146, 9_006, 80_000);

    // T3 6P class-specific buffs + Death Knight skipped.
    for (class, expected_spell) in [
        (Class::Paladin, Some(28_824)),
        (Class::Mage, Some(28_825)),
        (Class::Rogue, Some(28_826)),
        (Class::Warrior, Some(28_827)),
        (Class::DeathKnight, None),
    ] {
        let mut ctx = AuraScriptCtxLikeCpp::new(28_823, 0, owner.guid, owner.clone());
        ctx.target = Some(class_player(9_020, class));
        run_aura(&reg, &store, Ah::OnEffectProc, &mut ctx);
        assert!(ctx.prevent_default_action);
        match expected_spell {
            Some(sid) => assert_single_cast(&ctx.actions, sid, None),
            None => assert!(ctx.actions.is_empty()),
        }
    }

    // T3 8P removes itself when Lightning Shield is absent, keeps itself when present.
    let mut t3_8p_missing = AuraScriptCtxLikeCpp::new(28_820, 1, owner.guid, owner.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut t3_8p_missing);
    assert!(t3_8p_missing.prevent_default_action);
    assert!(matches!(
        t3_8p_missing.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 28_820,
            ..
        }]
    ));
    owner.active_aura_spell_ids.push(49_281);
    let mut t3_8p_active = AuraScriptCtxLikeCpp::new(28_820, 1, owner.guid, owner.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut t3_8p_active);
    assert!(t3_8p_active.actions.is_empty());

    // Windfury Weapon enchants main-hand item for players and no-ops without weapon or on NPCs.
    let weapon_guid = ObjectGuid::create_item(1, 9_050);
    let mut wf_st = SpellCastScriptStateLikeCpp::default();
    let mut wf_ok = SpellScriptCtxLikeCpp::new(33_757, owner.clone(), None, &mut wf_st);
    wf_ok.cast_item_guid = Some(weapon_guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut wf_ok);
    assert!(wf_ok.prevent_default_effect);
    assert!(matches!(
        wf_ok.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 334_302,
            cast_item_guid: Some(item),
            ..
        }] if *item == weapon_guid
    ));

    let mut wf_unarmed = SpellScriptCtxLikeCpp::new(33_757, owner, None, &mut wf_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut wf_unarmed);
    assert!(wf_unarmed.prevent_default_effect);
    assert!(wf_unarmed.actions.is_empty());

    let mut wf_npc = SpellScriptCtxLikeCpp::new(33_757, enemy, None, &mut wf_st);
    wf_npc.cast_item_guid = Some(weapon_guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut wf_npc);
    assert!(!wf_npc.prevent_default_effect);
    assert!(wf_npc.actions.is_empty());
}

#[test]
fn tier_bonuses_t8_t9_t10_elemental_and_restoration() {
    let reg = shaman_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (64_928, "spell_sha_t8_elemental_4p_bonus"),
        (67_228, "spell_sha_t9_elemental_4p_bonus"),
        (70_817, "spell_sha_t10_elemental_4p_bonus"),
        (70_808, "spell_sha_t10_restoration_4p_bonus"),
    ]);
    let owner = shaman_player(9_016, 20_000, 20_000);
    let mut enemy = creature_snap(31_146, 9_016, 80_000);

    // T8 Elemental 4P: 8% of 10_000 = 800 / 2 ticks = 400.
    let mut t8_ctx = AuraScriptCtxLikeCpp::new(64_928, 0, owner.guid, owner.clone());
    t8_ctx.target = Some(enemy.clone());
    t8_ctx.amount = 8;
    t8_ctx.proc_damage = 10_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t8_ctx);
    assert_single_cast(&t8_ctx.actions, 64_930, Some(400));

    // T9 Elemental 4P: 10% of 9_000 = 900 / 3 ticks = 300.
    let mut t9_ctx = AuraScriptCtxLikeCpp::new(67_228, 0, owner.guid, owner.clone());
    t9_ctx.target = Some(enemy.clone());
    t9_ctx.amount = 10;
    t9_ctx.proc_damage = 9_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t9_ctx);
    assert_single_cast(&t9_ctx.actions, 71_824, Some(300));

    // T10 Elemental 4P: no-ops without Flame Shock, extends and refreshes max when present.
    let mut t10_no_fs = AuraScriptCtxLikeCpp::new(70_817, 0, owner.guid, owner.clone());
    t10_no_fs.target = Some(enemy.clone());
    t10_no_fs.amount = 6;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t10_no_fs);
    assert!(t10_no_fs.actions.is_empty());

    enemy.active_aura_spell_ids.push(49_233);
    let mut t10_elem = AuraScriptCtxLikeCpp::new(70_817, 0, owner.guid, owner.clone());
    t10_elem.target = Some(enemy);
    t10_elem.amount = 6;
    t10_elem.duration_ms = 15_000;
    t10_elem.max_duration_ms = 18_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t10_elem);
    assert!(matches!(
        t10_elem.actions.as_slice(),
        [ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 49_233,
            duration_ms: 21_000,
            refresh_max: true,
            ..
        }]
    ));

    // T10 Restoration 4P: 25% of 12_000 = 3_000 / 3 ticks = 1_000.
    let mut t10_resto = AuraScriptCtxLikeCpp::new(70_808, 0, owner.guid, owner.clone());
    t10_resto.target = Some(owner);
    t10_resto.amount = 25;
    t10_resto.proc_heal = 12_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut t10_resto);
    assert_single_cast(&t10_resto.actions, 70_809, Some(1_000));
}
