// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 32 Item Shard D `SpellScript` + `AuraScript`
//! registrations (`spell_item.cpp` lines 3605–4799).

use std::collections::HashSet;

use wow_constants::{Class, PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::{PROC_HIT_DISPEL_LIKE_CPP, aura_types, spell_effect_types};

use crate::spell_scripts::item::{SCRIPT_NAMES_D, register_d};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, with_aura_script_state_mut_like_cpp,
};

fn item_d_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_d(&mut reg);
    reg
}

fn player_snap(low: i64, class: Class) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.is_alive = true;
    snap.class_id = class as u8;
    snap.health = 10_000;
    snap.max_health = 10_000;
    snap.power_type = PowerType::Mana as u8;
    snap.power = 5_000;
    snap.max_power = 5_000;
    snap
}

fn creature_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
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
fn item_d_registers_all_32_exact_script_names_with_expected_kinds_and_args() {
    let reg = item_d_registry();
    assert_eq!(SCRIPT_NAMES_D.len(), 32);
    assert_eq!(reg.len(), 32);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_D {
        assert!(seen.insert(name), "duplicate Item D ScriptName: {name}");
        assert!(reg.contains(name), "missing Item D ScriptName: {name}");
    }

    let spell_only = [
        "spell_item_taunt_flag_targeting",
        "spell_item_mirrens_drinking_hat",
        "spell_item_mind_control_cap",
        "spell_item_universal_remote",
        "spell_item_mad_alchemists_potion",
        "spell_item_crazy_alchemists_potion",
        "spell_item_eggnog",
        "spell_item_seeping_scourgewing_aoe_check",
        "spell_item_phial_of_the_arcane_tempest_damage",
    ];
    for &name in SCRIPT_NAMES_D {
        let (_, binding) = reg.get(name).expect("script must exist");
        let is_spell = spell_only.contains(&name);
        assert_eq!(binding.has_spell(), is_spell, "spell kind for {name}");
        assert_eq!(binding.has_aura(), !is_spell, "aura kind for {name}");
    }

    for (name, expected_id) in [
        ("spell_item_unstable_power", 24_659_u32),
        ("spell_item_restless_strength", 24_662),
        ("spell_item_shiver_venom_crossbow", 303_559),
        ("spell_item_shiver_venom_lance", 303_562),
    ] {
        let (_, binding) = reg.get(name).expect("parameterized script registered");
        assert_eq!(binding.args, ScriptArgsLikeCpp::SpellId(expected_id));
    }
}

#[test]
fn darkmoon_greatness_mana_drain_and_taunt_flag_targeting() {
    let reg = item_d_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (57_345, "spell_item_darkmoon_card_greatness"),
        (27_522, "spell_item_mana_drain"),
        (51_640, "spell_item_taunt_flag_targeting"),
    ]);
    let rogue = player_snap(8_101, Class::Rogue);
    let mage = player_snap(8_102, Class::Mage);
    let mut dead_mob = creature_snap(10_001, 1);
    dead_mob.is_alive = false;
    let alive_mob = creature_snap(10_002, 2);

    // Darkmoon Card: Greatness — explicit stats, class inference, and wrong effect negative.
    with_aura_script_state_mut_like_cpp(rogue.guid, 57_345, rogue.guid, |st| {
        st.f32_slots = [100.0, 450.0, 200.0, 0.0];
    });
    let mut dmc_agi = AuraScriptCtxLikeCpp::new(57_345, 0, rogue.guid, rogue.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dmc_agi);
    assert!(dmc_agi.prevent_default_action);
    assert_cast(&dmc_agi.actions[0], 60_233, None);

    let mut dmc_eff1 = AuraScriptCtxLikeCpp::new(57_345, 1, mage.guid, mage.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dmc_eff1);
    assert!(dmc_eff1.actions.is_empty());

    let mut dmc_int = AuraScriptCtxLikeCpp::new(57_345, 0, mage.guid, mage.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dmc_int);
    assert_cast(&dmc_int.actions[0], 60_234, None);

    // Mana Drain — alive self + alive target casts both; dead target skips leech.
    let mut md = AuraScriptCtxLikeCpp::new(27_522, 0, mage.guid, mage.clone());
    md.target = Some(alive_mob.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut md);
    assert!(md.prevent_default_action);
    assert_eq!(md.actions.len(), 2);
    assert_cast(&md.actions[0], 29_471, None);
    assert_cast(&md.actions[1], 27_526, None);

    let mut md_dead = AuraScriptCtxLikeCpp::new(27_522, 0, mage.guid, mage.clone());
    md_dead.target = Some(dead_mob);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut md_dead);
    assert_eq!(md_dead.actions.len(), 1);
    assert_cast(&md_dead.actions[0], 29_471, None);

    // Taunt Flag Targeting — rejects when no player/corpse targets; keeps 1 player/corpse.
    let mut st_empty = SpellCastScriptStateLikeCpp::default();
    let mut tf_empty = SpellScriptCtxLikeCpp::new(51_640, mage.clone(), None, &mut st_empty);
    tf_empty.target_list = vec![alive_mob.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut tf_empty);
    assert!(tf_empty.target_list.is_empty());
    assert_eq!(
        tf_empty.custom_cast_result,
        Some(SpellCastResult::NoValidTargets as u8)
    );

    let corpse = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 0, 0, 0, 77);
    let mut st_ok = SpellCastScriptStateLikeCpp::default();
    let mut tf_ok = SpellScriptCtxLikeCpp::new(51_640, mage, Some(rogue.clone()), &mut st_ok);
    tf_ok.target_list = vec![alive_mob.guid, rogue.guid, corpse];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut tf_ok);
    assert_eq!(tf_ok.target_list.len(), 1);
    assert!(tf_ok.target_list[0].is_player() || tf_ok.target_list[0].is_corpse());
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut tf_ok);
    assert_eq!(tf_ok.state.i32_slots[0], 28_008);
    assert_cast(&tf_ok.actions[0], 51_657, None);

    cleanup_all_aura_states_for_unit_like_cpp(rogue.guid);
}

#[test]
fn mirrens_hat_mind_control_cap_universal_remote_and_zandalarian_charms() {
    let reg = item_d_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (29_830, "spell_item_mirrens_drinking_hat"),
        (13_180, "spell_item_mind_control_cap"),
        (8_344, "spell_item_universal_remote"),
        (24_658, "spell_item_unstable_power"),
        (24_661, "spell_item_restless_strength"),
    ]);
    let player = player_snap(8_110, Class::Warrior);
    let mob = creature_snap(10_010, 3);
    let item_guid = ObjectGuid::create_item(1, 501);

    // Mirren's Drinking Hat — rolls one of the 3 beer spells onto self; eff 1 ignored.
    let mut hat_st = SpellCastScriptStateLikeCpp::default();
    let mut hat = SpellScriptCtxLikeCpp::new(29_830, player.clone(), None, &mut hat_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut hat);
    assert!(matches!(
        hat.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 29_827..=29_829,
            ..
        }]
    ));
    let mut hat1_st = SpellCastScriptStateLikeCpp::default();
    let mut hat1 = SpellScriptCtxLikeCpp::new(29_830, player.clone(), None, &mut hat1_st);
    hat1.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut hat1);
    assert!(hat1.actions.is_empty());

    // Mind Control Cap & Universal Remote — fail closed without cast item (`Load()`).
    for sid in [13_180_u32, 8_344] {
        let mut st_no_item = SpellCastScriptStateLikeCpp::default();
        let mut ctx =
            SpellScriptCtxLikeCpp::new(sid, player.clone(), Some(mob.clone()), &mut st_no_item);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ctx);
        assert!(ctx.actions.is_empty(), "spell {sid} requires cast item");
    }

    let mut mc_st = SpellCastScriptStateLikeCpp::default();
    let mut mc = SpellScriptCtxLikeCpp::new(13_180, player.clone(), Some(mob.clone()), &mut mc_st);
    mc.cast_item_guid = Some(item_guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut mc);
    assert!(matches!(
        mc.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 13_181 | 67_809,
            ..
        }]
    ));

    let mut ur_st = SpellCastScriptStateLikeCpp::default();
    let mut ur = SpellScriptCtxLikeCpp::new(8_344, player.clone(), Some(mob), &mut ur_st);
    ur.cast_item_guid = Some(item_guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ur);
    assert!(matches!(
        ur.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 8_345..=8_347,
            cast_item_guid: Some(g),
            ..
        }] if *g == item_guid
    ));

    // Zandalarian Charms — reject self-spell, allow other spell, drop 1 stack.
    for (aura_id, stack_id) in [(24_658_u32, 24_659_u32), (24_661, 24_662)] {
        let mut zc = AuraScriptCtxLikeCpp::new(aura_id, 0, player.guid, player.clone());
        zc.proc_spell_id = aura_id;
        run_aura(&reg, &store, Ah::DoCheckProc, &mut zc);
        assert!(!zc.allow_proc);
        zc.allow_proc = true;
        zc.proc_spell_id = 133;
        run_aura(&reg, &store, Ah::DoCheckProc, &mut zc);
        assert!(zc.allow_proc);
        run_aura(&reg, &store, Ah::OnEffectProc, &mut zc);
        assert!(zc.prevent_default_action);
        assert!(matches!(
            zc.actions.as_slice(),
            [ScriptActionLikeCpp::ModAuraStack {
                spell_id,
                delta: -1,
                ..
            }] if *spell_id == stack_id
        ));
    }
}

#[test]
fn aura_proc_remove_scripts_alchemist_potions_and_eggnog() {
    let reg = item_d_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (28_200, "spell_item_talisman_of_ascendance"),
        (45_040, "spell_item_battle_trance"),
        (90_900, "spell_item_world_queller_focus"),
        (118_089, "spell_item_water_strider"),
        (144_671, "spell_item_brutal_kinship"),
        (45_051, "spell_item_mad_alchemists_potion"),
        (53_750, "spell_item_crazy_alchemists_potion"),
        (21_149, "spell_item_eggnog"),
    ]);
    let mut mage = player_snap(8_120, Class::Mage);
    let mut warrior = player_snap(8_121, Class::Warrior);
    warrior.power_type = PowerType::Rage as u8;
    warrior.is_in_combat = true;

    // 5 AuraProcRemove scripts remove triggered child aura on eff 0; eff 1 ignored.
    for (aura_id, amount_trigger, expected_remove) in [
        (28_200_u32, 28_204_i32, 28_204_u32),
        (45_040, 0, 45_041),
        (90_900, 90_901, 90_901),
        (118_089, 127_273, 127_273),
        (144_671, 144_672, 144_672),
    ] {
        let mut rem = AuraScriptCtxLikeCpp::new(aura_id, 0, mage.guid, mage.clone());
        rem.amount = amount_trigger;
        run_aura(&reg, &store, Ah::OnEffectRemove, &mut rem);
        assert_remove(&rem.actions[0], expected_remove);
        let mut rem1 = AuraScriptCtxLikeCpp::new(aura_id, 1, mage.guid, mage.clone());
        rem1.amount = amount_trigger;
        run_aura(&reg, &store, Ah::OnEffectRemove, &mut rem1);
        assert!(rem1.actions.is_empty());
    }

    // Mad Alchemist's Potion — active Flask blocks all grouped elixirs; only 28489/28496 may fire.
    mage.active_aura_spell_ids.push(53_755);
    for _ in 0..60 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut mad = SpellScriptCtxLikeCpp::new(45_051, mage.clone(), None, &mut st);
        run_spell(&reg, &store, Sh::AfterCast, &mut mad);
        if let Some(ScriptActionLikeCpp::CastSpell { spell_id, .. }) = mad.actions.first() {
            assert!(
                matches!(*spell_id, 28_489 | 28_496),
                "grouped elixir {spell_id} must be blocked while Flask is active"
            );
        }
    }

    // Crazy Alchemist's Potion — warrior in combat excludes Nightmares (53753) and Mana (43186).
    for _ in 0..80 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut crazy = SpellScriptCtxLikeCpp::new(53_750, warrior.clone(), None, &mut st);
        run_spell(&reg, &store, Sh::AfterCast, &mut crazy);
        match crazy.actions.as_slice() {
            [ScriptActionLikeCpp::CastSpell { spell_id, .. }] => {
                assert_ne!(*spell_id, 53_753);
                assert_ne!(*spell_id, 43_186);
            }
            other => panic!("expected 1 potion cast, got {other:?}"),
        }
    }

    // Egg Nog — EFFECT_0 ignored; EFFECT_2 rolls Reindeer (21936) or Snowman (21980).
    let mut st_eff0 = SpellCastScriptStateLikeCpp::default();
    let mut egg0 =
        SpellScriptCtxLikeCpp::new(21_149, mage.clone(), Some(mage.clone()), &mut st_eff0);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut egg0);
    assert!(egg0.actions.is_empty());

    let mut egg_fired = false;
    for _ in 0..100 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut egg = SpellScriptCtxLikeCpp::new(21_149, mage.clone(), Some(mage.clone()), &mut st);
        egg.effect_index = 2;
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut egg);
        if let Some(ScriptActionLikeCpp::CastSpell { spell_id, .. }) = egg.actions.first() {
            assert!(matches!(*spell_id, 21_936 | 21_980));
            egg_fired = true;
            break;
        }
    }
    assert!(egg_fired, "40% Egg Nog proc should fire within 100 rolls");
}

#[test]
fn sephuzs_secret_amalgams_spine_demon_checks_and_darkshire_seal() {
    let reg = item_d_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (208_051, "spell_item_sephuzs_secret"),
        (215_266, "spell_item_amalgams_seventh_spine"),
        (215_267, "spell_item_amalgams_seventh_spine_mana_restore"),
        (228_445, "spell_item_set_march_of_the_legion"),
        (234_113, "spell_item_seal_of_darkshire_nobility"),
        (247_625, "spell_item_lightblood_elixir"),
    ]);
    let mut priest = player_snap(8_130, Class::Priest);
    let ally = player_snap(8_131, Class::Warrior);
    let demon = creature_snap(34_780, 10);
    let beast = creature_snap(10_050, 11);

    // Sephuz's Secret — dispel/CC allows; non-CC & cooldown block; OnEffectProc casts CD + buff.
    let mut seph = AuraScriptCtxLikeCpp::new(208_051, 0, priest.guid, priest.clone());
    seph.proc_hit_mask = PROC_HIT_DISPEL_LIKE_CPP;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut seph);
    assert!(seph.allow_proc);
    seph.proc_hit_mask = 0;
    seph.proc_spell_id = 8_122;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut seph);
    assert!(seph.allow_proc);
    seph.proc_spell_id = 133;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut seph);
    assert!(!seph.allow_proc);

    let mut seph_cd = AuraScriptCtxLikeCpp::new(208_051, 0, priest.guid, priest.clone());
    seph_cd.owner.active_aura_spell_ids.push(226_262);
    seph_cd.proc_hit_mask = PROC_HIT_DISPEL_LIKE_CPP;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut seph_cd);
    assert!(!seph_cd.allow_proc);

    let mut seph_proc = AuraScriptCtxLikeCpp::new(208_051, 0, priest.guid, priest.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut seph_proc);
    assert!(seph_proc.prevent_default_action);
    assert_cast(&seph_proc.actions[0], 226_262, None);
    assert_cast(&seph_proc.actions[1], 208_052, None);

    // Amalgam's Seventh Spine — 5000ms periodic; Discipline casts 225294 & removes 225366.
    priest.known_spell_ids.push(137_030);
    let mut spine = AuraScriptCtxLikeCpp::new(215_266, 0, priest.guid, priest.clone());
    run_aura(&reg, &store, Ah::DoEffectCalcPeriodic, &mut spine);
    assert!(spine.is_periodic);
    assert_eq!(spine.amplitude_ms, 5_000);
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut spine);
    assert!(spine.prevent_default_action);
    assert_cast(&spine.actions[0], 225_294, None);
    assert_remove(&spine.actions[1], 225_366);

    // Amalgam's Mana Restore — only on expire (5), requires caster to hold 215266, passes bp0.
    priest.active_aura_spell_ids.push(215_266);
    let mut restore_no = AuraScriptCtxLikeCpp::new(215_267, 1, priest.guid, ally.clone());
    restore_no.remove_mode = 1;
    restore_no.target = Some(priest.clone());
    restore_no.amount = 4_200;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut restore_no);
    assert!(restore_no.actions.is_empty());

    let mut restore_ok = AuraScriptCtxLikeCpp::new(215_267, 1, priest.guid, ally);
    restore_ok.remove_mode = 5;
    restore_ok.target = Some(priest.clone());
    restore_ok.amount = 4_200;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut restore_ok);
    assert_cast(&restore_ok.actions[0], 215_270, Some(4_200));

    // March of the Legion & Lightblood Elixir — allow Demon, reject Beast.
    for sid in [228_445_u32, 247_625] {
        let mut d_ok = AuraScriptCtxLikeCpp::new(sid, 0, priest.guid, priest.clone());
        d_ok.target = Some(demon.clone());
        run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut d_ok);
        assert!(d_ok.allow_proc, "spell {sid} must proc on Demon");

        let mut d_no = AuraScriptCtxLikeCpp::new(sid, 0, priest.guid, priest.clone());
        d_no.target = Some(beast.clone());
        run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut d_no);
        assert!(!d_no.allow_proc, "spell {sid} must reject non-Demon");
    }

    // Seal of Darkshire Nobility — allows without cooldown aura, rejects with it.
    let mut seal_ok = AuraScriptCtxLikeCpp::new(234_113, 0, priest.guid, priest.clone());
    seal_ok.amount = 234_115;
    seal_ok.target = Some(beast.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut seal_ok);
    assert!(seal_ok.allow_proc);

    let mut beast_cd = beast;
    beast_cd.active_aura_spell_ids.push(234_115);
    let mut seal_no = AuraScriptCtxLikeCpp::new(234_113, 0, priest.guid, priest);
    seal_no.amount = 234_115;
    seal_no.target = Some(beast_cd);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut seal_no);
    assert!(!seal_no.allow_proc);
}

#[test]
fn highfather_scourgewing_grips_and_zanjir_cloak() {
    let reg = item_d_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (253_287, "spell_item_highfathers_machination"),
        (253_323, "spell_item_seeping_scourgewing"),
        (255_861, "spell_item_seeping_scourgewing_aoe_check"),
        (295_175, "spell_item_grips_of_forsaken_sanity"),
        (302_385, "spell_item_zanjir_scaleguard_greatcloak"),
    ]);
    let healer = player_snap(8_140, Class::Paladin);
    let mut ally = player_snap(8_141, Class::Hunter);
    let mob_a = creature_snap(10_060, 20);
    let mob_b = creature_snap(10_061, 21);

    // Highfather's Machination — procs only below pct after damage; healer heals ally.
    ally.health = 5_500;
    let mut hf = AuraScriptCtxLikeCpp::new(253_287, 0, healer.guid, ally.clone());
    hf.amount = 50;
    hf.proc_damage = 400;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut hf);
    assert!(!hf.allow_proc);
    hf.allow_proc = true;
    hf.proc_damage = 600;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut hf);
    assert!(hf.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut hf);
    assert!(hf.prevent_default_action);
    assert!(matches!(
        hf.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 253_288,
            ..
        }] if *caster == healer.guid && *target == ally.guid
    ));

    // Seeping Scourgewing + AoE Check (1 target casts 255609; 2 targets skips).
    let mut ss = AuraScriptCtxLikeCpp::new(253_323, 0, ally.guid, ally.clone());
    ss.target = Some(mob_a.clone());
    run_aura(&reg, &store, Ah::AfterEffectProc, &mut ss);
    assert_cast(&ss.actions[0], 255_861, None);

    let mut st_iso = SpellCastScriptStateLikeCpp::default();
    let mut aoe1 =
        SpellScriptCtxLikeCpp::new(255_861, ally.clone(), Some(mob_a.clone()), &mut st_iso);
    aoe1.target_list = vec![mob_a.guid];
    run_spell(&reg, &store, Sh::AfterHit, &mut aoe1);
    assert_cast(&aoe1.actions[0], 255_609, None);

    let mut st_aoe2 = SpellCastScriptStateLikeCpp::default();
    let mut aoe2 =
        SpellScriptCtxLikeCpp::new(255_861, ally.clone(), Some(mob_a.clone()), &mut st_aoe2);
    aoe2.target_list = vec![mob_a.guid, mob_b.guid];
    run_spell(&reg, &store, Sh::AfterHit, &mut aoe2);
    assert!(aoe2.actions.is_empty());

    // Grips of Forsaken Sanity — >= 90% health passes, < 90% rejects.
    let mut grips_low = AuraScriptCtxLikeCpp::new(295_175, 0, ally.guid, ally.clone());
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut grips_low);
    assert!(!grips_low.allow_proc);
    ally.health = 9_000;
    let mut grips_ok = AuraScriptCtxLikeCpp::new(295_175, 0, ally.guid, ally);
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut grips_ok);
    assert!(grips_ok.allow_proc);

    // Zanjir Scaleguard Greatcloak — accepts Resurrection / SPELL_EFFECT_RESURRECT, rejects Fireball.
    let mut cloak = AuraScriptCtxLikeCpp::new(302_385, 0, healer.guid, healer);
    cloak.proc_spell_id = 7_328;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut cloak);
    assert!(cloak.allow_proc);
    cloak.proc_spell_id = 133;
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut cloak);
    assert!(!cloak.allow_proc);
    cloak.allow_proc = true;
    cloak.amount = i32::try_from(spell_effect_types::SPELL_EFFECT_RESURRECT).expect("fits i32");
    run_aura(&reg, &store, Ah::DoCheckEffectProc, &mut cloak);
    assert!(cloak.allow_proc);
}

#[test]
fn shiver_venom_weapons_phial_of_arcane_tempest_and_infurious_mettle() {
    let reg = item_d_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (303_358, "spell_item_shiver_venom_crossbow"),
        (303_361, "spell_item_shiver_venom_lance"),
        (302_774, "spell_item_phial_of_the_arcane_tempest_damage"),
        (302_769, "spell_item_phial_of_the_arcane_tempest_periodic"),
        (410_530, "spell_item_infurious_crafted_gear_mettle"),
    ]);
    let healer = player_snap(8_142, Class::Paladin);
    let hunter = player_snap(8_143, Class::Hunter);
    let mut mob_a = creature_snap(10_062, 22);
    let mob_b = creature_snap(10_063, 23);

    // Shiver Venom Crossbow & Lance — require Shiver Venom (301624) on target, pass bp0.
    for (aura_id, expected_proc) in [(303_358_u32, 303_559_u32), (303_361, 303_562)] {
        let mut sv_no = AuraScriptCtxLikeCpp::new(aura_id, 1, hunter.guid, hunter.clone());
        sv_no.target = Some(mob_a.clone());
        sv_no.amount = 1_234;
        run_aura(&reg, &store, Ah::OnEffectProc, &mut sv_no);
        assert!(sv_no.actions.is_empty());

        mob_a.active_aura_spell_ids.push(301_624);
        let mut sv_ok = AuraScriptCtxLikeCpp::new(aura_id, 1, hunter.guid, hunter.clone());
        sv_ok.target = Some(mob_a.clone());
        sv_ok.amount = 1_234;
        run_aura(&reg, &store, Ah::OnEffectProc, &mut sv_ok);
        assert_cast(&sv_ok.actions[0], expected_proc, Some(1_234));
        mob_a.active_aura_spell_ids.clear();
    }

    // Phial of the Arcane Tempest — single-target damage adds 1 stack; 2 targets skips.
    let mut phial_caster = healer.clone();
    phial_caster.active_aura_spell_ids.push(302_769);
    let mut ph_st1 = SpellCastScriptStateLikeCpp::default();
    let mut ph1 = SpellScriptCtxLikeCpp::new(
        302_774,
        phial_caster.clone(),
        Some(mob_a.clone()),
        &mut ph_st1,
    );
    ph1.target_list = vec![mob_a.guid];
    run_spell(&reg, &store, Sh::AfterCast, &mut ph1);
    assert!(matches!(
        ph1.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 302_769,
            delta: 1,
            ..
        }]
    ));
    let mut ph_st2 = SpellCastScriptStateLikeCpp::default();
    let mut ph2 =
        SpellScriptCtxLikeCpp::new(302_774, phial_caster, Some(mob_a.clone()), &mut ph_st2);
    ph2.target_list = vec![mob_a.guid, mob_b.guid];
    run_spell(&reg, &store, Sh::AfterCast, &mut ph2);
    assert!(ph2.actions.is_empty());

    // Phial periodic — drops 300ms per stack above 1; 1 stack keeps period unchanged.
    let mut ph_per1 = AuraScriptCtxLikeCpp::new(302_769, 0, healer.guid, healer.clone());
    ph_per1.amplitude_ms = 3_000;
    ph_per1.stack_amount = 1;
    run_aura(&reg, &store, Ah::DoEffectCalcPeriodic, &mut ph_per1);
    assert_eq!(ph_per1.amplitude_ms, 3_000);
    ph_per1.stack_amount = 4;
    run_aura(&reg, &store, Ah::DoEffectCalcPeriodic, &mut ph_per1);
    assert_eq!(ph_per1.amplitude_ms, 2_100);

    // Infurious Crafted Gear Mettle — requires CC aura landed on target; cooldown blocks.
    let mut mettle = AuraScriptCtxLikeCpp::new(410_530, 0, healer.guid, healer.clone());
    mettle.proc_spell_id = 853;
    mettle.amount = aura_types::SPELL_AURA_MOD_STUN;
    mettle.target = Some(mob_a.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut mettle);
    assert!(!mettle.allow_proc, "CC aura absent on target must reject");

    mob_a.active_aura_spell_ids.push(853);
    mettle.allow_proc = true;
    mettle.target = Some(mob_a);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut mettle);
    assert!(mettle.allow_proc);
    run_aura(&reg, &store, Ah::AfterProc, &mut mettle);
    assert_cast(&mettle.actions[0], 410_532, None);

    let mut mettle_cd = AuraScriptCtxLikeCpp::new(410_530, 0, healer.guid, healer);
    mettle_cd.owner.active_aura_spell_ids.push(410_532);
    mettle_cd.proc_hit_mask = PROC_HIT_DISPEL_LIKE_CPP;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut mettle_cd);
    assert!(!mettle_cd.allow_proc);
}
