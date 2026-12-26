// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `34` Shard-A Item `SpellScript` + `AuraScript`
//! registrations (`spell_item.cpp:45-1065`, `AddSC_item_spell_scripts:4648-4686`).

use std::collections::HashSet;

use wow_constants::Class;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::{PROC_SPELL_TYPE_HEAL_LIKE_CPP, PROC_SPELL_TYPE_NO_DMG_HEAL_LIKE_CPP};

use crate::spell_scripts::item::{SCRIPT_NAMES_A, register_a};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, DelayedScriptEventLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, SpellCastScriptStateLikeCpp,
    SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp, SpellScriptRegistryLikeCpp,
    UnitScriptSnapshotLikeCpp, cleanup_all_aura_states_for_unit_like_cpp,
    dispatch_aura_hook_with_registry_like_cpp, dispatch_spell_hook_with_registry_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};

fn item_a_registry() -> SpellScriptRegistryLikeCpp {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    register_a(&mut reg);
    reg
}

fn player_snap(low: i64, class: Class, level: u8) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = class as u8;
    snap.level = level;
    snap.health = 20_000;
    snap.max_health = 20_000;
    snap
}

fn creature_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.entry = entry;
    snap.is_creature = true;
    snap.level = 80;
    snap.health = 10_000;
    snap.max_health = 10_000;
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
fn item_a_registers_all_34_exact_script_names_kinds_and_args() {
    let reg = item_a_registry();
    assert_eq!(SCRIPT_NAMES_A.len(), 34);
    assert_eq!(reg.len(), 34);

    let mut seen = HashSet::new();
    let (mut spells, mut auras, mut pairs) = (0usize, 0usize, 0usize);
    for &name in SCRIPT_NAMES_A {
        assert!(seen.insert(name), "duplicate Item-A ScriptName: {name}");
        let (_, b) = reg
            .get(name)
            .unwrap_or_else(|| panic!("missing Item-A ScriptName: {name}"));
        spells += usize::from(b.has_spell());
        auras += usize::from(b.has_aura());
        pairs += usize::from(b.has_spell() && b.has_aura());
    }
    assert_eq!((spells, auras, pairs), (15, 19, 0));

    let args = [
        (
            "spell_item_arcanite_dragonling",
            ScriptArgsLikeCpp::SpellId(19_804),
        ),
        (
            "spell_item_gnomish_battle_chicken",
            ScriptArgsLikeCpp::SpellId(13_166),
        ),
        (
            "spell_item_mechanical_dragonling",
            ScriptArgsLikeCpp::SpellId(4_073),
        ),
        (
            "spell_item_mithril_mechanical_dragonling",
            ScriptArgsLikeCpp::SpellId(12_749),
        ),
        (
            "spell_item_tiny_abomination_in_a_jar",
            ScriptArgsLikeCpp::U32(8),
        ),
        (
            "spell_item_tiny_abomination_in_a_jar_hero",
            ScriptArgsLikeCpp::U32(7),
        ),
        (
            "spell_item_deathbringers_will_normal",
            ScriptArgsLikeCpp::Custom(&[71_484, 71_485, 71_486, 71_491, 71_492]),
        ),
        (
            "spell_item_deathbringers_will_heroic",
            ScriptArgsLikeCpp::Custom(&[71_561, 71_556, 71_558, 71_559, 71_560]),
        ),
        (
            "spell_item_goblin_jumper_cables",
            ScriptArgsLikeCpp::U32Pair(67, 8_338),
        ),
        (
            "spell_item_goblin_jumper_cables_xl",
            ScriptArgsLikeCpp::U32Pair(50, 23_055),
        ),
        (
            "spell_item_gnomish_army_knife",
            ScriptArgsLikeCpp::U32Pair(33, 0),
        ),
    ];
    for (name, expected) in args {
        assert_eq!(reg.get(name).expect(name).1.args, expected);
    }
}

#[test]
fn trigger_spell_aegis_and_absorb_eye_of_grillok() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (23_074, "spell_item_arcanite_dragonling"),
        (23_133, "spell_item_gnomish_battle_chicken"),
        (23_076, "spell_item_mechanical_dragonling"),
        (23_075, "spell_item_mithril_mechanical_dragonling"),
        (23_780, "spell_item_aegis_of_preservation"),
        (38_554, "spell_item_absorb_eye_of_grillok"),
    ]);
    let caster = player_snap(20_001, Class::Mage, 80);
    let item_guid = ObjectGuid::create_item(1, 90_001);

    for (cast_spell, expected) in [
        (23_074, 19_804),
        (23_133, 13_166),
        (23_076, 4_073),
        (23_075, 12_749),
    ] {
        let mut st_no = SpellCastScriptStateLikeCpp::default();
        let mut no_item = SpellScriptCtxLikeCpp::new(cast_spell, caster.clone(), None, &mut st_no);
        run_spell(&reg, &store, Sh::EffectHit, &mut no_item);
        assert!(no_item.actions.is_empty());

        let mut st_ok = SpellCastScriptStateLikeCpp::default();
        let mut ok = SpellScriptCtxLikeCpp::new(cast_spell, caster.clone(), None, &mut st_ok);
        ok.cast_item_guid = Some(item_guid);
        run_spell(&reg, &store, Sh::EffectHit, &mut ok);
        assert_cast(&ok.actions[0], expected, None);
    }

    let mut aegis_wrong = AuraScriptCtxLikeCpp::new(23_780, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut aegis_wrong);
    assert!(aegis_wrong.actions.is_empty());

    let mut aegis = AuraScriptCtxLikeCpp::new(23_780, 1, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut aegis);
    assert!(aegis.prevent_default_action);
    assert_cast(&aegis.actions[0], 23_781, None);

    let eye = creature_snap(21_497, 20_001);
    let mut grillok_p = AuraScriptCtxLikeCpp::new(38_554, 0, caster.guid, caster.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut grillok_p);
    assert!(grillok_p.prevent_default_action && grillok_p.actions.is_empty());

    let mut grillok = AuraScriptCtxLikeCpp::new(38_554, 0, caster.guid, eye.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut grillok);
    assert!(grillok.prevent_default_action);
    assert_cast(&grillok.actions[0], 38_495, None);
    assert!(
        get_aura_script_state_like_cpp(eye.guid, 38_554, caster.guid)
            .is_some_and(|st| st.flag_bits == 1 && st.guid_slots[0] == Some(eye.guid))
    );
    cleanup_all_aura_states_for_unit_like_cpp(eye.guid);
}

#[test]
fn blessing_of_faith_and_alchemist_stone() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (37_877, "spell_item_blessing_of_faith"),
        (17_619, "spell_item_alchemist_stone"),
    ]);
    let caster = player_snap(20_002, Class::Priest, 80);

    for (class, expected) in [
        (Class::Druid, Some(37_878)),
        (Class::Paladin, Some(37_879)),
        (Class::Priest, Some(37_880)),
        (Class::Shaman, Some(37_881)),
        (Class::Warrior, None),
    ] {
        let tgt = player_snap(20_003, class, 80);
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut bof = SpellScriptCtxLikeCpp::new(37_877, caster.clone(), Some(tgt), &mut st);
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut bof);
        match expected {
            Some(id) => assert_cast(&bof.actions[0], id, None),
            None => assert!(bof.actions.is_empty()),
        }
    }

    let mut non_pot = AuraScriptCtxLikeCpp::new(17_619, 0, caster.guid, caster.clone());
    non_pot.proc_spell_id = 133;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut non_pot);
    assert!(!non_pot.allow_proc);

    let mut heal_pot = AuraScriptCtxLikeCpp::new(17_619, 0, caster.guid, caster.clone());
    (heal_pot.proc_spell_id, heal_pot.proc_damage) = (43_185, 3_000);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut heal_pot);
    assert!(heal_pot.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut heal_pot);
    assert_cast(&heal_pot.actions[0], 21_399, Some(1_200));

    let mut mana_pot = AuraScriptCtxLikeCpp::new(17_619, 0, caster.guid, caster.clone());
    (mana_pot.proc_spell_id, mana_pot.proc_damage) = (43_186, 4_000);
    run_aura(&reg, &store, Ah::DoCheckProc, &mut mana_pot);
    assert!(mana_pot.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut mana_pot);
    assert_cast(&mana_pot.actions[0], 21_400, Some(1_600));

    let mut fam_heal = AuraScriptCtxLikeCpp::new(17_619, 0, caster.guid, caster.clone());
    (fam_heal.proc_spell_id, fam_heal.amount, fam_heal.proc_heal) = (99_999, 13, 2_500);
    fam_heal.proc_type_mask = PROC_SPELL_TYPE_HEAL_LIKE_CPP;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut fam_heal);
    assert_cast(&fam_heal.actions[0], 21_399, Some(1_000));

    let mut fam_mana = AuraScriptCtxLikeCpp::new(17_619, 0, caster.guid, caster);
    (
        fam_mana.proc_spell_id,
        fam_mana.amount,
        fam_mana.proc_damage,
    ) = (99_998, 13, 1_500);
    fam_mana.proc_type_mask = PROC_SPELL_TYPE_NO_DMG_HEAL_LIKE_CPP;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut fam_mana);
    assert_cast(&fam_mana.actions[0], 21_400, Some(600));
}

#[test]
fn anger_capacitor_normal_heroic_and_remove() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (71_406, "spell_item_tiny_abomination_in_a_jar"),
        (71_545, "spell_item_tiny_abomination_in_a_jar_hero"),
    ]);
    let mut warrior = player_snap(20_010, Class::Warrior, 80);
    let mob = creature_snap(36_612, 20_010);

    warrior.active_aura_stacks.push((71_432, 6));
    let mut norm_wait = AuraScriptCtxLikeCpp::new(71_406, 0, warrior.guid, warrior.clone());
    norm_wait.target = Some(mob.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut norm_wait);
    assert_eq!(norm_wait.actions.len(), 1);
    assert_cast(&norm_wait.actions[0], 71_432, None);

    let mut hero_fire = AuraScriptCtxLikeCpp::new(71_545, 0, warrior.guid, warrior.clone());
    hero_fire.target = Some(mob.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut hero_fire);
    assert_eq!(hero_fire.actions.len(), 3);
    assert_cast(&hero_fire.actions[0], 71_432, None);
    assert!(matches!(
        hero_fire.actions[1],
        ScriptActionLikeCpp::RemoveAura {
            spell_id: 71_432,
            ..
        }
    ));
    assert_cast(&hero_fire.actions[2], 71_433, None);

    warrior.active_aura_stacks[0] = (71_432, 7);
    let mut saw_oh = false;
    for _ in 0..80 {
        let mut dw = AuraScriptCtxLikeCpp::new(71_406, 0, warrior.guid, warrior.clone());
        dw.amount = 1;
        dw.target = Some(mob.clone());
        run_aura(&reg, &store, Ah::OnEffectProc, &mut dw);
        if matches!(
            dw.actions.get(2),
            Some(ScriptActionLikeCpp::CastSpell {
                spell_id: 71_434,
                ..
            })
        ) {
            saw_oh = true;
            break;
        }
    }
    assert!(saw_oh, "dual-wielding Anger Capacitor should roll off-hand");

    let mut rem = AuraScriptCtxLikeCpp::new(71_406, 0, warrior.guid, warrior);
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut rem);
    assert!(matches!(
        rem.actions.as_slice(),
        [ScriptActionLikeCpp::RemoveAura {
            spell_id: 71_432,
            ..
        }]
    ));
}

#[test]
fn arcane_shroud_madness_dementia_and_brittle_armor() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (26_400, "spell_item_arcane_shroud"),
        (39_446, "spell_item_aura_of_madness"),
        (41_404, "spell_item_dementia"),
        (24_590, "spell_item_brittle_armor"),
    ]);
    let warrior = player_snap(20_011, Class::Warrior, 80);
    let low_lvl = player_snap(20_012, Class::Mage, 60);
    let mob = creature_snap(36_613, 20_011);

    let mut shroud_60 = AuraScriptCtxLikeCpp::new(26_400, 0, low_lvl.guid, low_lvl);
    shroud_60.amount = -70;
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut shroud_60);
    assert_eq!(shroud_60.amount, -70);

    let mut shroud_80 = AuraScriptCtxLikeCpp::new(26_400, 0, warrior.guid, warrior.clone());
    shroud_80.amount = -70;
    run_aura(&reg, &store, Ah::DoEffectCalcAmount, &mut shroud_80);
    assert_eq!(shroud_80.amount, -30);

    let none_cls = player_snap(20_013, Class::None, 80);
    let mut mad_none = AuraScriptCtxLikeCpp::new(39_446, 0, none_cls.guid, none_cls);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut mad_none);
    assert!(mad_none.prevent_default_action && mad_none.actions.is_empty());

    let warrior_madness = [39_511, 40_997, 40_998, 41_002, 41_005, 41_011];
    let mut mad = AuraScriptCtxLikeCpp::new(39_446, 0, warrior.guid, warrior.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut mad);
    assert!(matches!(
        mad.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell { spell_id, .. }] if warrior_madness.contains(spell_id)
    ));
    cleanup_all_aura_states_for_unit_like_cpp(warrior.guid);

    let mut dem = AuraScriptCtxLikeCpp::new(41_404, 0, warrior.guid, warrior.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut dem);
    assert!(dem.prevent_default_action);
    assert!(matches!(
        dem.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 41_406 | 41_409,
            ..
        }]
    ));

    let mut st_none = SpellCastScriptStateLikeCpp::default();
    let mut br_none = SpellScriptCtxLikeCpp::new(24_590, warrior.clone(), None, &mut st_none);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut br_none);
    assert!(br_none.actions.is_empty());

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut brittle = SpellScriptCtxLikeCpp::new(24_590, warrior, Some(mob.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut brittle);
    assert!(matches!(
        brittle.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            target,
            spell_id: 24_575,
            caster_filter: None,
            delta: -1,
        }] if *target == mob.guid
    ));
}

#[test]
fn valanyr_and_deadly_precision_behavior() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (64_411, "spell_item_blessing_of_ancient_kings"),
        (64_415, "spell_item_valanyr_hammer_of_ancient_kings"),
        (71_564, "spell_item_deadly_precision"),
        (71_563, "spell_item_deadly_precision_dummy"),
    ]);
    let healer = player_snap(20_020, Class::Paladin, 80);
    let mut ally = player_snap(20_021, Class::Warrior, 80);

    let mut eq_zero = AuraScriptCtxLikeCpp::new(64_415, 0, healer.guid, healer.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut eq_zero);
    assert!(!eq_zero.allow_proc);

    let mut eq_ok = AuraScriptCtxLikeCpp::new(64_415, 0, healer.guid, healer.clone());
    eq_ok.proc_heal = 4_200;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut eq_ok);
    assert!(eq_ok.allow_proc);

    let mut boak_no_tgt = AuraScriptCtxLikeCpp::new(64_411, 0, healer.guid, healer.clone());
    run_aura(&reg, &store, Ah::DoCheckProc, &mut boak_no_tgt);
    assert!(!boak_no_tgt.allow_proc);

    let mut boak = AuraScriptCtxLikeCpp::new(64_411, 0, healer.guid, healer.clone());
    boak.target = Some(ally.clone());
    boak.proc_heal = 10_000;
    run_aura(&reg, &store, Ah::DoCheckProc, &mut boak);
    assert!(boak.allow_proc);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut boak);
    assert_cast(&boak.actions[0], 64_413, Some(1_500));

    ally.active_aura_spell_ids.push(64_413);
    let mut boak_cap = AuraScriptCtxLikeCpp::new(64_411, 0, healer.guid, healer.clone());
    boak_cap.target = Some(ally.clone());
    boak_cap.proc_heal = 200_000;
    run_aura(&reg, &store, Ah::OnEffectProc, &mut boak_cap);
    assert!(matches!(
        boak_cap.actions.as_slice(),
        [
            ScriptActionLikeCpp::ChangeAuraEffectAmount {
                spell_id: 64_413,
                effect_index: 0,
                new_amount: 20_000,
                ..
            },
            ScriptActionLikeCpp::SetAuraDuration {
                spell_id: 64_413,
                duration_ms: 8_000,
                refresh_max: false,
                ..
            }
        ]
    ));
    cleanup_all_aura_states_for_unit_like_cpp(ally.guid);

    let mut dp = AuraScriptCtxLikeCpp::new(71_564, 0, healer.guid, healer.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dp);
    assert!(dp.prevent_default_action);
    assert!(matches!(
        dp.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            target,
            spell_id: 71_564,
            caster_filter: Some(c),
            delta: -1,
        }] if *target == healer.guid && *c == healer.guid
    ));

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut dp_dummy = SpellScriptCtxLikeCpp::new(71_563, healer.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHit, &mut dp_dummy);
    assert!(matches!(
        dp_dummy.actions.as_slice(),
        [ScriptActionLikeCpp::AddAura {
            caster,
            target,
            spell_id: 71_564,
            duration_ms: Some(20_000),
            stacks: Some(5),
        }] if *caster == healer.guid && *target == healer.guid
    ));
}

#[test]
fn deathbringers_will_dice_and_goblin_gadgets() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (71_519, "spell_item_deathbringers_will_normal"),
        (71_562, "spell_item_deathbringers_will_heroic"),
        (47_770, "spell_item_decahedral_dwarven_dice"),
        (23_134, "spell_item_goblin_bomb_dispenser"),
        (46_203, "spell_item_goblin_weather_machine"),
    ]);
    let mage = player_snap(20_030, Class::Mage, 80);
    let hunter = player_snap(20_031, Class::Hunter, 80);
    let druid = player_snap(20_032, Class::Druid, 80);
    let mob = creature_snap(1_000, 20_030);
    let item_guid = ObjectGuid::create_item(1, 90_002);

    let mut dbw_mage = AuraScriptCtxLikeCpp::new(71_519, 0, mage.guid, mage.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dbw_mage);
    assert!(dbw_mage.prevent_default_action && dbw_mage.actions.is_empty());

    let mut dbw_norm = AuraScriptCtxLikeCpp::new(71_519, 0, hunter.guid, hunter.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dbw_norm);
    assert!(matches!(
        dbw_norm.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 71_485 | 71_486 | 71_491,
            ..
        }]
    ));

    let mut dbw_hero = AuraScriptCtxLikeCpp::new(71_562, 0, druid.guid, druid);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dbw_hero);
    assert!(matches!(
        dbw_hero.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 71_556 | 71_560 | 71_561,
            ..
        }]
    ));

    let mut st_dmob = SpellCastScriptStateLikeCpp::default();
    let mut dice_mob = SpellScriptCtxLikeCpp::new(47_770, mob, Some(hunter.clone()), &mut st_dmob);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dice_mob);
    assert_eq!(dice_mob.state.flag_bits, 0);

    let mut st_dice = SpellCastScriptStateLikeCpp::default();
    let mut dice =
        SpellScriptCtxLikeCpp::new(47_770, mage.clone(), Some(hunter.clone()), &mut st_dice);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dice);
    assert_eq!(dice.state.i32_slots[0], 26_147);
    assert!((1..=100).contains(&dice.state.i32_slots[1]));
    assert_eq!(dice.state.guid_slot, Some(hunter.guid));

    let mut st_bno = SpellCastScriptStateLikeCpp::default();
    let mut bomb_no = SpellScriptCtxLikeCpp::new(23_134, mage.clone(), None, &mut st_bno);
    run_spell(&reg, &store, Sh::EffectHit, &mut bomb_no);
    assert!(bomb_no.actions.is_empty());

    let mut st_bomb = SpellCastScriptStateLikeCpp::default();
    let mut bomb = SpellScriptCtxLikeCpp::new(23_134, mage.clone(), None, &mut st_bomb);
    bomb.cast_item_guid = Some(item_guid);
    run_spell(&reg, &store, Sh::EffectHit, &mut bomb);
    assert!(matches!(
        bomb.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 13_258 | 13_261,
            cast_item_guid: Some(g),
            ..
        }] if *g == item_guid
    ));

    let mut st_w = SpellCastScriptStateLikeCpp::default();
    let mut weather = SpellScriptCtxLikeCpp::new(46_203, mage, Some(hunter.clone()), &mut st_w);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut weather);
    assert!(matches!(
        weather.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 46_736 | 46_738 | 46_739 | 46_740,
            ..
        }] if *caster == hunter.guid && *target == hunter.guid
    ));
}

#[test]
fn defibrillate_desperate_defense_deviate_fish_and_party_time() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (8_342, "spell_item_goblin_jumper_cables"),
        (22_999, "spell_item_goblin_jumper_cables_xl"),
        (54_732, "spell_item_gnomish_army_knife"),
        (33_896, "spell_item_desperate_defense"),
        (8_063, "spell_item_deviate_fish"),
        (8_067, "spell_item_party_time"),
    ]);
    let warrior = player_snap(20_040, Class::Warrior, 80);
    let ally = player_snap(20_041, Class::Druid, 80);
    let mob = creature_snap(1_234, 20_040);
    let item_guid = ObjectGuid::create_item(1, 90_003);

    for (defib_spell, fail_opt) in [(8_342, Some(8_338)), (22_999, Some(23_055)), (54_732, None)] {
        let (mut saw_fail, mut saw_ok) = (false, false);
        for _ in 0..120 {
            let mut st_d = SpellCastScriptStateLikeCpp::default();
            let mut d = SpellScriptCtxLikeCpp::new(
                defib_spell,
                warrior.clone(),
                Some(ally.clone()),
                &mut st_d,
            );
            d.cast_item_guid = Some(item_guid);
            run_spell(&reg, &store, Sh::EffectHitTarget, &mut d);
            if d.prevent_default_effect {
                saw_fail = true;
                match fail_opt {
                    Some(fail_id) => assert_cast(&d.actions[0], fail_id, None),
                    None => assert!(d.actions.is_empty()),
                }
            } else {
                saw_ok = true;
                assert!(d.actions.is_empty());
            }
            if saw_fail && saw_ok {
                break;
            }
        }
        assert!(saw_fail && saw_ok);
    }

    let mut dd_wrong = AuraScriptCtxLikeCpp::new(33_896, 0, warrior.guid, warrior.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dd_wrong);
    assert!(dd_wrong.actions.is_empty());

    let mut dd = AuraScriptCtxLikeCpp::new(33_896, 2, warrior.guid, warrior.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut dd);
    assert!(dd.prevent_default_action);
    assert_cast(&dd.actions[0], 33_898, None);

    let mut st_dfm = SpellCastScriptStateLikeCpp::default();
    let mut df_mob = SpellScriptCtxLikeCpp::new(8_063, mob.clone(), None, &mut st_dfm);
    run_spell(&reg, &store, Sh::EffectHit, &mut df_mob);
    assert!(df_mob.actions.is_empty());

    let mut st_df = SpellCastScriptStateLikeCpp::default();
    let mut df = SpellScriptCtxLikeCpp::new(8_063, warrior.clone(), None, &mut st_df);
    run_spell(&reg, &store, Sh::EffectHit, &mut df);
    assert!(matches!(
        df.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 8_064 | 8_065 | 8_066 | 8_067 | 8_068 | 8_070,
            ..
        }]
    ));

    let mut pt_mob = AuraScriptCtxLikeCpp::new(8_067, 0, mob.guid, mob);
    run_aura(&reg, &store, Ah::OnEffectApply, &mut pt_mob);
    assert!(pt_mob.actions.is_empty());

    let mut pt = AuraScriptCtxLikeCpp::new(8_067, 0, warrior.guid, warrior.clone());
    pt.amount = 1;
    run_aura(&reg, &store, Ah::OnEffectApply, &mut pt);
    assert!(matches!(
        pt.actions.as_slice(),
        [ScriptActionLikeCpp::ScheduleDelayedEvent {
            owner_guid,
            delay_ms: 5_000 | 10_000 | 15_000,
            event: DelayedScriptEventLikeCpp::PartyTimeEmote {
                target_guid,
                emote_id: 4 | 11 | 19 | 21,
                remaining_ticks,
                ..
            },
        }] if *owner_guid == warrior.guid && *target_guid == warrior.guid && *remaining_ticks >= 8
    ));
}

#[test]
fn dire_brew_eye_of_the_beast_echoes_of_light_extract_gas_and_fate_rune() {
    let reg = item_a_registry();
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
        (51_010, "spell_item_dire_brew"),
        (59_915, "spell_item_discerning_eye_beast_dummy"),
        (71_610, "spell_item_echoes_of_light"),
        (30_427, "spell_item_extract_gas"),
        (7_434, "spell_item_fate_rune_of_unsurpassed_vigor"),
    ]);
    let mut warrior = player_snap(20_050, Class::Warrior, 80);
    let mut priest = player_snap(20_051, Class::Priest, 80);
    let mob = creature_snap(1_235, 20_050);

    for (class, female, expected_model) in [
        (Class::Warrior, false, 25_232),
        (Class::Paladin, true, 25_236),
        (Class::Hunter, false, 25_231),
        (Class::Shaman, true, 25_235),
        (Class::Rogue, false, 25_230),
        (Class::Druid, true, 25_234),
        (Class::Priest, false, 25_229),
        (Class::Mage, true, 25_233),
    ] {
        let p = player_snap(20_055, class, 80);
        let mut brew = AuraScriptCtxLikeCpp::new(51_010, 0, p.guid, p.clone());
        brew.amount = i32::from(female);
        run_aura(&reg, &store, Ah::AfterEffectApply, &mut brew);
        assert_eq!(brew.amount, expected_model);
        run_aura(&reg, &store, Ah::AfterEffectRemove, &mut brew);
        assert!(get_aura_script_state_like_cpp(p.guid, 51_010, p.guid).is_none());
    }

    let mut eye_beast = AuraScriptCtxLikeCpp::new(59_915, 0, priest.guid, priest.clone());
    run_aura(&reg, &store, Ah::OnEffectProc, &mut eye_beast);
    assert!(eye_beast.prevent_default_action);
    assert_cast(&eye_beast.actions[0], 59_914, None);

    (warrior.health, priest.health) = (16_000, 6_000);
    let other_guid = ObjectGuid::create_player(1, 20_059);
    let mut st_echo = SpellCastScriptStateLikeCpp::default();
    let mut echo =
        SpellScriptCtxLikeCpp::new(71_610, warrior.clone(), Some(priest.clone()), &mut st_echo);
    echo.target_list = vec![warrior.guid, other_guid, priest.guid];
    run_spell(&reg, &store, Sh::ObjectAreaTargetSelect, &mut echo);
    assert_eq!(echo.target_list, vec![priest.guid]);

    let gas = creature_snap(24_879, 20_050);
    let mut gas_bad = AuraScriptCtxLikeCpp::new(30_427, 0, warrior.guid, mob.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut gas_bad);
    assert!(get_aura_script_state_like_cpp(mob.guid, 30_427, warrior.guid).is_none());

    let mut gas_no_loot = AuraScriptCtxLikeCpp::new(30_427, 0, warrior.guid, gas.clone());
    gas_no_loot.amount = -1;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut gas_no_loot);
    assert!(get_aura_script_state_like_cpp(gas.guid, 30_427, warrior.guid).is_none());

    let mut gas_ok = AuraScriptCtxLikeCpp::new(30_427, 0, warrior.guid, gas.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut gas_ok);
    assert!(
        get_aura_script_state_like_cpp(gas.guid, 30_427, warrior.guid)
            .is_some_and(|st| st.flag_bits == 0b11 && st.i32_slots[0] == 24_879)
    );
    cleanup_all_aura_states_for_unit_like_cpp(gas.guid);

    with_aura_script_state_mut_like_cpp(mob.guid, 30_427, warrior.guid, |st| {
        st.i32_slots[1] = 13;
    });
    let mut gas_tagged = AuraScriptCtxLikeCpp::new(30_427, 0, warrior.guid, mob.clone());
    gas_tagged.amount = 44_444;
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut gas_tagged);
    assert!(
        get_aura_script_state_like_cpp(mob.guid, 30_427, warrior.guid)
            .is_some_and(|st| st.flag_bits == 0b11 && st.i32_slots[0] == 44_444)
    );
    cleanup_all_aura_states_for_unit_like_cpp(mob.guid);

    let mut fate = AuraScriptCtxLikeCpp::new(7_434, 0, warrior.guid, warrior);
    run_aura(&reg, &store, Ah::OnEffectProc, &mut fate);
    assert!(fate.prevent_default_action);
    assert_cast(&fate.actions[0], 25_733, None);
}
