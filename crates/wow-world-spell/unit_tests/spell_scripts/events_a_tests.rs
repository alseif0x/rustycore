// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `35` Shard-A Event `SpellScript` + `AuraScript`
//! registrations (`brewfest.cpp`, `hallows_end.cpp`, `love_is_in_the_air.cpp`,
//! `lunar_festival.cpp`).

use std::collections::HashSet;

use wow_constants::{ChatMsg, Class, UnitStandStateType};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::aura_types;
use wow_entities::{
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};

use crate::spell_scripts::events::{SCRIPT_NAMES_A, register_a};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};

struct Harness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl Harness {
    fn new() -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        register_a(&mut reg);
        let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
            (42_924, "spell_brewfest_giddyup"),
            (43_310, "spell_brewfest_ram"),
            (42_992, "spell_brewfest_ram"),
            (42_993, "spell_brewfest_ram"),
            (42_994, "spell_brewfest_ram"),
            (43_052, "spell_brewfest_ram_fatigue"),
            (43_450, "spell_brewfest_apple_trap"),
            (43_332, "spell_brewfest_exhausted_ram"),
            (
                43_714,
                "spell_brewfest_relay_race_intro_force_player_to_throw",
            ),
            (43_755, "spell_brewfest_relay_race_turn_in"),
            (43_876, "spell_brewfest_dismount_ram"),
            (43_259, "spell_brewfest_barker_bunny"),
            (49_357, "spell_brewfest_mount_transformation"),
            (52_845, "spell_brewfest_mount_transformation"),
            (50_098, "spell_brewfest_botm_the_beast_within"),
            (49_864, "spell_brewfest_botm_gassy"),
            (49_822, "spell_brewfest_botm_bloated"),
            (49_738, "spell_brewfest_botm_internal_combustion"),
            (49_962, "spell_brewfest_botm_jungle_madness"),
            (50_243, "spell_brewfest_botm_teach_language"),
            (42_254, "spell_brewfest_botm_weak_alcohol"),
            (51_694, "spell_brewfest_botm_empty_bottle_throw_resolve"),
            (24_930, "spell_hallow_end_candy"),
            (24_926, "spell_hallow_end_candy_pirate"),
            (24_750, "spell_hallow_end_trick"),
            (24_751, "spell_hallow_end_trick_or_treat"),
            (44_436, "spell_hallow_end_tricky_treat"),
            (24_717, "spell_hallow_end_wand"),
            (24_720, "spell_hallow_end_wand"),
            (24_724, "spell_hallow_end_wand"),
            (191_547, "spell_hallows_end_powder_blast"),
            (45_102, "spell_love_is_in_the_air_romantic_picnic"),
            (26_678, "spell_love_is_in_the_air_create_heart_candy"),
            (70_192, "spell_love_is_in_the_air_fragrant_air_analysis"),
            (71_507, "spell_love_is_in_the_air_heavily_perfumed"),
            (71_508, "spell_love_is_in_the_air_recently_analyzed"),
            (69_438, "spell_love_is_in_the_air_sample_satisfaction"),
            (71_450, "spell_love_is_in_the_air_service_uniform"),
            (71_522, "spell_love_is_in_the_air_cancel_service_uniform"),
            (68_529, "spell_love_is_in_the_air_perfume_cologne_immune"),
            (26_374, "spell_lunar_festival_elune_candle"),
        ]);
        Self { reg, store }
    }

    fn run_spell(&self, hook: Sh, ctx: &mut SpellScriptCtxLikeCpp<'_>) {
        dispatch_spell_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }

    fn cast(
        &self,
        hook: Sh,
        spell_id: u32,
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
    ) -> Vec<ScriptActionLikeCpp> {
        let mut state = SpellCastScriptStateLikeCpp::default();
        let mut ctx =
            SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), target.cloned(), &mut state);
        self.run_spell(hook, &mut ctx);
        ctx.actions
    }

    fn run_aura(&self, hook: Ah, ctx: &mut AuraScriptCtxLikeCpp) {
        dispatch_aura_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }
}

fn player_snap(low: i64, team_is_horde: bool) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.class_id = Class::Warrior as u8;
    snap.level = 80;
    snap.team_is_horde = team_is_horde;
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

fn assert_cast(action: &ScriptActionLikeCpp, expected_spell: u32, expected_flags: u32) {
    match action {
        ScriptActionLikeCpp::CastSpell {
            spell_id,
            triggered_flags,
            ..
        } => {
            assert_eq!(*spell_id, expected_spell);
            assert_eq!(*triggered_flags, expected_flags);
        }
        other => panic!("expected CastSpell({expected_spell}), got {other:?}"),
    }
}

fn assert_remove(action: &ScriptActionLikeCpp, expected_spell: u32) {
    match action {
        ScriptActionLikeCpp::RemoveAura { spell_id, .. } => {
            assert_eq!(*spell_id, expected_spell);
        }
        other => panic!("expected RemoveAura({expected_spell}), got {other:?}"),
    }
}

#[test]
fn events_a_registers_all_35_exact_script_names_kinds_and_no_duplicates() {
    let h = Harness::new();
    assert_eq!(SCRIPT_NAMES_A.len(), 35);
    assert_eq!(h.reg.len(), 35);

    let mut seen = HashSet::new();
    let (mut spells, mut auras, mut pairs) = (0usize, 0usize, 0usize);
    for &name in SCRIPT_NAMES_A {
        assert!(seen.insert(name), "duplicate Events-A ScriptName: {name}");
        let (_, binding) = h
            .reg
            .get(name)
            .unwrap_or_else(|| panic!("missing Events-A ScriptName: {name}"));
        assert_eq!(binding.args, ScriptArgsLikeCpp::None);
        spells += usize::from(binding.has_spell());
        auras += usize::from(binding.has_aura());
        pairs += usize::from(binding.has_spell() && binding.has_aura());
    }
    assert_eq!((spells, auras, pairs), (18, 17, 0));
}

#[test]
fn brewfest_giddyup_fatigue_apple_trap_and_exhausted_ram() {
    let h = Harness::new();
    let mut rider = player_snap(25_001, false);

    let mut no_ram = AuraScriptCtxLikeCpp::new(42_924, 0, rider.guid, rider.clone());
    h.run_aura(Ah::AfterEffectApply, &mut no_ram);
    assert_remove(&no_ram.actions[0], 42_924);

    rider.active_aura_spell_ids.push(43_883);
    for (stacks, expected_cast) in [(1, 42_992), (6, 42_993), (11, 42_994)] {
        let mut giddy = AuraScriptCtxLikeCpp::new(42_924, 0, rider.guid, rider.clone());
        giddy.stack_amount = stacks;
        h.run_aura(Ah::AfterEffectApply, &mut giddy);
        assert_cast(
            giddy.actions.last().expect("cast"),
            expected_cast,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        );
    }
    let mut rem_def = AuraScriptCtxLikeCpp::new(42_924, 0, rider.guid, rider.clone());
    (rem_def.stack_amount, rem_def.remove_mode) = (0, 1);
    h.run_aura(Ah::OnEffectRemove, &mut rem_def);
    assert_remove(&rem_def.actions[0], 42_992);
    assert_cast(&rem_def.actions[1], 43_310, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut tick = AuraScriptCtxLikeCpp::new(42_924, 0, rider.guid, rider.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut tick);
    assert!(matches!(
        tick.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 42_924,
            delta: -1,
            ..
        }]
    ));

    let mut exhausted = rider.clone();
    exhausted.active_aura_spell_ids.push(43_332);
    let mut blocked = AuraScriptCtxLikeCpp::new(42_924, 0, exhausted.guid, exhausted);
    blocked.stack_amount = 1;
    h.run_aura(Ah::AfterEffectApply, &mut blocked);
    assert!(blocked.actions.is_empty());

    let mut fat_100 = AuraScriptCtxLikeCpp::new(43_052, 0, rider.guid, rider.clone());
    fat_100.stack_amount = 100;
    h.run_aura(Ah::AfterEffectApply, &mut fat_100);
    assert!(fat_100.actions.is_empty());

    let mut fat_101 = AuraScriptCtxLikeCpp::new(43_052, 0, rider.guid, rider.clone());
    fat_101.stack_amount = 101;
    h.run_aura(Ah::AfterEffectApply, &mut fat_101);
    assert_eq!(fat_101.actions.len(), 6);
    assert_cast(&fat_101.actions[5], 43_332, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut apple = AuraScriptCtxLikeCpp::new(43_450, 0, rider.guid, rider.clone());
    h.run_aura(Ah::OnEffectApply, &mut apple);
    assert_remove(&apple.actions[0], 43_052);

    let mut exh_rem = AuraScriptCtxLikeCpp::new(43_332, 0, rider.guid, rider);
    h.run_aura(Ah::OnEffectRemove, &mut exh_rem);
    assert_cast(&exh_rem.actions[0], 43_310, TRIGGERED_FULL_MASK_LIKE_CPP);
}

#[test]
fn brewfest_ram_periodic_fatigue_and_quest_bunnies() {
    let h = Harness::new();
    let mut rider = player_snap(25_002, true);

    let mut gallop_first = AuraScriptCtxLikeCpp::new(42_994, 1, rider.guid, rider.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut gallop_first);
    assert!(matches!(
        gallop_first.actions.as_slice(),
        [ScriptActionLikeCpp::AddAura {
            spell_id: 43_052,
            stacks: Some(5),
            ..
        }]
    ));

    rider.active_aura_spell_ids.push(43_052);
    for tick_num in 2..=8 {
        let mut gallop = AuraScriptCtxLikeCpp::new(42_994, 1, rider.guid, rider.clone());
        h.run_aura(Ah::OnEffectPeriodic, &mut gallop);
        assert!(matches!(
            gallop.actions[0],
            ScriptActionLikeCpp::ModAuraStack {
                spell_id: 43_052,
                delta: 4,
                ..
            }
        ));
        if tick_num == 8 {
            assert_cast(&gallop.actions[1], 43_347, TRIGGERED_FULL_MASK_LIKE_CPP);
        }
    }

    let mut neutral = AuraScriptCtxLikeCpp::new(43_310, 1, rider.guid, rider.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut neutral);
    assert!(matches!(
        neutral.actions.as_slice(),
        [ScriptActionLikeCpp::ModAuraStack {
            spell_id: 43_052,
            delta: -4,
            ..
        }]
    ));

    for tick_num in 1..=4 {
        let mut trot = AuraScriptCtxLikeCpp::new(42_992, 1, rider.guid, rider.clone());
        h.run_aura(Ah::OnEffectPeriodic, &mut trot);
        assert!(matches!(
            trot.actions[0],
            ScriptActionLikeCpp::ModAuraStack {
                spell_id: 43_052,
                delta: -2,
                ..
            }
        ));
        if tick_num == 4 {
            assert_cast(&trot.actions[1], 43_345, TRIGGERED_FULL_MASK_LIKE_CPP);
        }
    }

    let mut wrong_eff = AuraScriptCtxLikeCpp::new(42_993, 0, rider.guid, rider.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut wrong_eff);
    assert!(wrong_eff.actions.is_empty());

    for tick_num in 1..=8 {
        let mut canter = AuraScriptCtxLikeCpp::new(42_993, 1, rider.guid, rider.clone());
        h.run_aura(Ah::OnEffectPeriodic, &mut canter);
        assert_cast(&canter.actions[0], 43_052, TRIGGERED_FULL_MASK_LIKE_CPP);
        if tick_num == 8 {
            assert_cast(&canter.actions[1], 43_346, TRIGGERED_FULL_MASK_LIKE_CPP);
        }
    }
    cleanup_all_aura_states_for_unit_like_cpp(rider.guid);
}

#[test]
fn brewfest_relay_race_dismount_and_barker_bunny() {
    let h = Harness::new();
    let alliance = player_snap(25_010, false);
    let horde = player_snap(25_011, true);
    let npc = creature_snap(24_364, 25_010);

    let mut st_throw = SpellCastScriptStateLikeCpp::default();
    let mut force_throw =
        SpellScriptCtxLikeCpp::new(43_714, npc.clone(), Some(alliance.clone()), &mut st_throw);
    force_throw.effect_value = 43_660;
    h.run_spell(Sh::EffectHitTarget, &mut force_throw);
    let expected_flags =
        TRIGGERED_FULL_MASK_LIKE_CPP & !TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP;
    assert!(force_throw.prevent_default_effect);
    assert!(matches!(
        force_throw.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 43_660,
            triggered_flags,
            ..
        }] if *caster == alliance.guid && target.is_empty() && *triggered_flags == expected_flags
    ));

    let mut st_no_ram = SpellCastScriptStateLikeCpp::default();
    let mut turn_no =
        SpellScriptCtxLikeCpp::new(43_755, npc.clone(), Some(alliance.clone()), &mut st_no_ram);
    h.run_spell(Sh::EffectHitTarget, &mut turn_no);
    assert!(turn_no.prevent_default_effect && turn_no.actions.is_empty());

    let mut swift_rider = alliance.clone();
    swift_rider.active_aura_spell_ids.push(43_880);
    let mut st_turn = SpellCastScriptStateLikeCpp::default();
    st_turn.i32_slots[0] = 60_000;
    let mut turn_ok =
        SpellScriptCtxLikeCpp::new(43_755, npc.clone(), Some(swift_rider), &mut st_turn);
    h.run_spell(Sh::EffectHitTarget, &mut turn_ok);
    assert!(matches!(
        turn_ok.actions[0],
        ScriptActionLikeCpp::SetAuraDuration {
            spell_id: 43_880,
            duration_ms: 90_000,
            refresh_max: false,
            ..
        }
    ));
    assert_cast(&turn_ok.actions[1], 44_501, TRIGGERED_FULL_MASK_LIKE_CPP);

    let dismount = h.cast(Sh::EffectHitTarget, 43_876, &alliance, None);
    assert_remove(&dismount[0], 43_883);

    let mut bark_npc = AuraScriptCtxLikeCpp::new(43_259, 1, npc.guid, npc.clone());
    bark_npc.amount = 11_407;
    h.run_aura(Ah::OnEffectApply, &mut bark_npc);
    assert!(get_aura_script_state_like_cpp(npc.guid, 43_259, npc.guid).is_none());

    let mut bark = AuraScriptCtxLikeCpp::new(43_259, 1, horde.guid, horde.clone());
    bark.amount = 11_407;
    h.run_aura(Ah::OnEffectApply, &mut bark);
    let bark_st = get_aura_script_state_like_cpp(horde.guid, 43_259, horde.guid).expect("bark");
    assert!([23_520, 23_521, 23_522, 23_523].contains(&bark_st.i32_slots[0]));
    assert_eq!(bark_st.i32_slots[1], i32::from(ChatMsg::Say as u8));
    cleanup_all_aura_states_for_unit_like_cpp(horde.guid);
}

#[test]
fn brewfest_mount_transform_and_botm_scripts() {
    let h = Harness::new();
    let alliance = player_snap(25_020, false);
    let horde = player_snap(25_021, true);
    let npc = creature_snap(10_001, 25_020);

    assert!(h.cast(Sh::EffectHit, 49_357, &alliance, None).is_empty());
    for (caster, spell_id, speed, expected_mount) in [
        (&alliance, 49_357, 2.0_f32, 43_900),
        (&alliance, 49_357, 1.6_f32, 43_899),
        (&horde, 49_357, 2.0_f32, 49_379),
        (&horde, 49_357, 1.6_f32, 49_378),
        (&horde, 52_845, 2.0_f32, 43_900),
        (&alliance, 52_845, 1.6_f32, 49_378),
    ] {
        let mut st_mount = SpellCastScriptStateLikeCpp::default();
        (st_mount.flag_bits, st_mount.f32_slots[0]) = (1, speed);
        let mut ctx = SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), None, &mut st_mount);
        h.run_spell(Sh::EffectHit, &mut ctx);
        assert!(matches!(
            ctx.actions[0],
            ScriptActionLikeCpp::RemoveAurasByType { aura_type, .. }
                if aura_type == aura_types::SPELL_AURA_MOUNTED as u16
        ));
        assert_cast(
            &ctx.actions[1],
            expected_mount,
            TRIGGERED_FULL_MASK_LIKE_CPP,
        );
    }

    for (aura_spell, expected_cast, expected_flags) in [
        (50_098, 50_099, 0),
        (49_864, 49_860, TRIGGERED_FULL_MASK_LIKE_CPP),
        (49_822, 50_072, TRIGGERED_FULL_MASK_LIKE_CPP),
        (49_738, 49_737, TRIGGERED_FULL_MASK_LIKE_CPP),
    ] {
        let mut ctx = AuraScriptCtxLikeCpp::new(aura_spell, 0, alliance.guid, alliance.clone());
        h.run_aura(Ah::AfterEffectRemove, &mut ctx);
        assert_cast(&ctx.actions[0], expected_cast, expected_flags);
    }

    for (cast_spell, expected) in [(49_962, 50_010), (42_254, 51_655)] {
        let acts = h.cast(Sh::AfterCast, cast_spell, &alliance, None);
        assert_cast(&acts[0], expected, TRIGGERED_FULL_MASK_LIKE_CPP);
    }

    assert_cast(
        &h.cast(Sh::EffectHit, 50_243, &alliance, None)[0],
        50_242,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
    assert_cast(
        &h.cast(Sh::EffectHit, 50_243, &horde, None)[0],
        50_246,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
    assert!(h.cast(Sh::EffectHit, 50_243, &npc, None).is_empty());

    let hit_unit = h.cast(Sh::EffectHitTarget, 51_694, &alliance, Some(&npc));
    assert!(matches!(
        hit_unit.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            target,
            spell_id: 51_695,
            dest: None,
            ..
        }] if *target == npc.guid
    ));

    let mut st_ground = SpellCastScriptStateLikeCpp::default();
    let mut hit_ground = SpellScriptCtxLikeCpp::new(51_694, alliance, None, &mut st_ground);
    hit_ground.hit_dest = Some((10.0, 20.0, 30.0));
    h.run_spell(Sh::EffectHitTarget, &mut hit_ground);
    assert!(matches!(
        hit_ground.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            target,
            spell_id: 51_697,
            dest: Some((x, y, z)),
            ..
        }] if target.is_empty() && (*x - 10.0).abs() < 0.01 && (*y - 20.0).abs() < 0.01 && (*z - 30.0).abs() < 0.01
    ));
}

#[test]
fn hallows_end_candy_trick_and_treat_scripts() {
    let h = Harness::new();
    let mut caster = player_snap(25_030, false);
    let target = player_snap(25_031, false);
    let npc = creature_snap(10_002, 25_030);

    let candy = h.cast(Sh::EffectHit, 24_930, &caster, None);
    assert!(matches!(
        candy.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 24_924..=24_927,
            ..
        }]
    ));

    let mut pirate_f = AuraScriptCtxLikeCpp::new(24_926, 0, caster.guid, caster.clone());
    pirate_f.amount = 1;
    h.run_aura(Ah::AfterEffectApply, &mut pirate_f);
    assert_cast(&pirate_f.actions[0], 44_742, TRIGGERED_FULL_MASK_LIKE_CPP);
    let mut pirate_f_rem = AuraScriptCtxLikeCpp::new(24_926, 0, caster.guid, caster.clone());
    h.run_aura(Ah::AfterEffectRemove, &mut pirate_f_rem);
    assert_remove(&pirate_f_rem.actions[0], 44_742);

    let mut pirate_m = AuraScriptCtxLikeCpp::new(24_926, 0, caster.guid, caster.clone());
    h.run_aura(Ah::AfterEffectApply, &mut pirate_m);
    assert_cast(&pirate_m.actions[0], 44_743, TRIGGERED_FULL_MASK_LIKE_CPP);

    assert!(
        h.cast(Sh::EffectHitTarget, 24_750, &caster, Some(&npc))
            .is_empty()
    );
    let mut st_trick_f = SpellCastScriptStateLikeCpp::default();
    st_trick_f.flag_bits = 1;
    let mut trick_f = SpellScriptCtxLikeCpp::new(
        24_750,
        caster.clone(),
        Some(target.clone()),
        &mut st_trick_f,
    );
    h.run_spell(Sh::EffectHitTarget, &mut trick_f);
    assert!(matches!(
        trick_f.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 24_709 | 24_711 | 24_713 | 24_723 | 24_736 | 24_753,
            ..
        }]
    ));

    let tot = h.cast(Sh::EffectHitTarget, 24_751, &caster, Some(&target));
    assert!(matches!(
        tot[0],
        ScriptActionLikeCpp::CastSpell {
            spell_id: 24_714 | 24_715,
            ..
        }
    ));
    assert_cast(&tot[1], 24_755, TRIGGERED_FULL_MASK_LIKE_CPP);

    caster.active_aura_spell_ids.push(42_965);
    caster.active_aura_stacks.push((42_919, 3));
    assert!(
        h.cast(Sh::EffectHitTarget, 44_436, &caster, None)
            .is_empty()
    );

    caster.active_aura_stacks[0] = (42_919, 4);
    let mut saw_tummy = false;
    for _ in 0..80 {
        let acts = h.cast(Sh::EffectHitTarget, 44_436, &caster, None);
        if !acts.is_empty() {
            assert_cast(&acts[0], 42_966, TRIGGERED_FULL_MASK_LIKE_CPP);
            saw_tummy = true;
            break;
        }
    }
    assert!(
        saw_tummy,
        "Tricky Treat should proc Upset Tummy at >3 stacks"
    );
}

#[test]
fn hallows_end_wand_powder_blast_and_lunar_elune_candle() {
    let h = Harness::new();
    let caster = player_snap(25_035, false);
    let target = player_snap(25_036, false);
    let omen = creature_snap(15_467, 25_035);
    let mob = creature_snap(10_003, 25_035);

    let mut st_pirate = SpellCastScriptStateLikeCpp::default();
    st_pirate.flag_bits = 1;
    let mut wand_pf =
        SpellScriptCtxLikeCpp::new(24_717, caster.clone(), Some(target.clone()), &mut st_pirate);
    h.run_spell(Sh::AfterHit, &mut wand_pf);
    assert_cast(&wand_pf.actions[0], 24_709, TRIGGERED_FULL_MASK_LIKE_CPP);

    let wand_rand = h.cast(Sh::AfterHit, 24_720, &caster, Some(&target));
    assert!(matches!(
        wand_rand.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 24_717 | 24_718 | 24_719 | 24_724 | 24_733 | 24_737 | 24_741,
            ..
        }]
    ));
    assert!(
        h.cast(Sh::AfterHit, 24_724, &caster, Some(&target))
            .is_empty()
    );

    let mut powder = AuraScriptCtxLikeCpp::new(191_547, 0, caster.guid, caster.clone());
    powder.target = Some(mob.clone());
    h.run_aura(Ah::OnEffectProc, &mut powder);
    assert_cast(&powder.actions[0], 21_912, 0);
    assert!(matches!(
        powder.actions[1],
        ScriptActionLikeCpp::CastSpell {
            caster: c,
            target: t,
            spell_id: 191_546,
            triggered_flags: 0,
            ..
        } if c == mob.guid && t == caster.guid
    ));

    let elune_omen = h.cast(Sh::EffectHitTarget, 26_374, &caster, Some(&omen));
    assert!(matches!(
        elune_omen.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 26_622 | 26_624 | 26_625 | 26_649,
            ..
        }]
    ));
    let elune_other = h.cast(Sh::EffectHitTarget, 26_374, &caster, Some(&mob));
    assert_cast(&elune_other[0], 26_636, TRIGGERED_FULL_MASK_LIKE_CPP);
}

#[test]
fn love_is_in_the_air_picnic_candy_and_analysis_scripts() {
    let h = Harness::new();
    let mut alice = player_snap(25_040, false);
    let mut bob = player_snap(25_041, false);
    let mob = creature_snap(10_004, 25_040);

    let mut rp_apply = AuraScriptCtxLikeCpp::new(45_102, 0, alice.guid, alice.clone());
    h.run_aura(Ah::AfterEffectApply, &mut rp_apply);
    assert_cast(&rp_apply.actions[0], 45_103, 0);

    bob.active_aura_spell_ids.push(45_102);
    let mut rp_pair = AuraScriptCtxLikeCpp::new(45_102, 0, alice.guid, alice.clone());
    rp_pair.target = Some(bob);
    h.run_aura(Ah::OnEffectPeriodic, &mut rp_pair);
    assert_cast(&rp_pair.actions[0], 45_119, 0);
    assert!(matches!(
        rp_pair.actions[1],
        ScriptActionLikeCpp::CastSpell {
            spell_id: 45_120 | 45_121,
            triggered_flags: 0,
            ..
        }
    ));
    assert_cast(&rp_pair.actions[2], 45_123, TRIGGERED_FULL_MASK_LIKE_CPP);
    assert_cast(&rp_pair.actions[3], 45_123, TRIGGERED_FULL_MASK_LIKE_CPP);

    alice.active_aura_spell_ids.push(45_123);
    let mut rp_alone = AuraScriptCtxLikeCpp::new(45_102, 0, alice.guid, alice.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut rp_alone);
    assert_remove(&rp_alone.actions[2], 45_123);

    with_aura_script_state_mut_like_cpp(alice.guid, 45_102, alice.guid, |st| {
        st.i32_slots[0] = i32::from(UnitStandStateType::Stand as u8);
    });
    let mut rp_stand = AuraScriptCtxLikeCpp::new(45_102, 0, alice.guid, alice.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut rp_stand);
    assert_remove(&rp_stand.actions[0], 45_123);
    assert_remove(&rp_stand.actions[1], 45_102);
    cleanup_all_aura_states_for_unit_like_cpp(alice.guid);

    let candy = h.cast(Sh::EffectHit, 26_678, &alice, None);
    assert!(matches!(
        candy.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 26_668 | 26_670 | 26_671 | 26_672 | 26_673 | 26_674 | 26_675 | 26_676,
            triggered_flags: 0,
            ..
        }]
    ));

    let mut st_frag = SpellCastScriptStateLikeCpp::default();
    let mut fragrant = SpellScriptCtxLikeCpp::new(70_192, alice.clone(), Some(mob), &mut st_frag);
    fragrant.effect_value = 71_507;
    h.run_spell(Sh::EffectHitTarget, &mut fragrant);
    assert_remove(&fragrant.actions[0], 71_507);

    let mut perfumed = AuraScriptCtxLikeCpp::new(71_507, 0, alice.guid, alice.clone());
    perfumed.amount = 71_508;
    h.run_aura(Ah::AfterEffectRemove, &mut perfumed);
    assert_cast(&perfumed.actions[0], 71_508, 0);

    let mut analyzed_def = AuraScriptCtxLikeCpp::new(71_508, 0, alice.guid, alice.clone());
    analyzed_def.remove_mode = 1;
    h.run_aura(Ah::AfterEffectRemove, &mut analyzed_def);
    assert!(analyzed_def.actions.is_empty());

    let mut analyzed_exp = AuraScriptCtxLikeCpp::new(71_508, 0, alice.guid, alice);
    analyzed_exp.remove_mode = 5;
    h.run_aura(Ah::AfterEffectRemove, &mut analyzed_exp);
    assert_cast(&analyzed_exp.actions[0], 71_507, 0);
}

#[test]
fn love_is_in_the_air_sample_uniform_and_immune_scripts() {
    let h = Harness::new();
    let player = player_snap(25_045, false);

    let mut saw_remove = false;
    for _ in 0..80 {
        let mut sample = AuraScriptCtxLikeCpp::new(69_438, 0, player.guid, player.clone());
        h.run_aura(Ah::OnEffectPeriodic, &mut sample);
        if !sample.actions.is_empty() {
            assert_remove(&sample.actions[0], 69_438);
            saw_remove = true;
            break;
        }
    }
    assert!(
        saw_remove,
        "Sample Satisfaction should remove at 30% chance"
    );

    let mut uni_f = AuraScriptCtxLikeCpp::new(71_450, 0, player.guid, player.clone());
    uni_f.amount = 1;
    h.run_aura(Ah::AfterEffectApply, &mut uni_f);
    assert_eq!(uni_f.amount, 31_003);
    let mut uni_rem = AuraScriptCtxLikeCpp::new(71_450, 0, player.guid, player.clone());
    uni_rem.amount = 71_522;
    h.run_aura(Ah::AfterEffectRemove, &mut uni_rem);
    assert_remove(&uni_rem.actions[0], 71_522);

    let mut st_cancel0 = SpellCastScriptStateLikeCpp::default();
    let mut cancel_e0 = SpellScriptCtxLikeCpp::new(
        71_522,
        player.clone(),
        Some(player.clone()),
        &mut st_cancel0,
    );
    cancel_e0.effect_index = 0;
    h.run_spell(Sh::EffectHitTarget, &mut cancel_e0);
    assert!(cancel_e0.actions.is_empty());

    let mut st_cancel1 = SpellCastScriptStateLikeCpp::default();
    let mut cancel_e1 = SpellScriptCtxLikeCpp::new(
        71_522,
        player.clone(),
        Some(player.clone()),
        &mut st_cancel1,
    );
    cancel_e1.effect_index = 1;
    h.run_spell(Sh::EffectHitTarget, &mut cancel_e1);
    assert_remove(&cancel_e1.actions[0], 71_450);

    for (eff_idx, spell_val, expect_some) in [
        (0, 68_641_u32, true),
        (1, 68_607_u32, true),
        (2, 68_607_u32, false),
    ] {
        let mut st_imm = SpellCastScriptStateLikeCpp::default();
        let mut immune = SpellScriptCtxLikeCpp::new(68_529, player.clone(), None, &mut st_imm);
        immune.effect_index = eff_idx;
        immune.effect_value = i32::try_from(spell_val).expect("spell id fits i32");
        h.run_spell(Sh::EffectHit, &mut immune);
        if expect_some {
            assert_remove(&immune.actions[0], spell_val);
        } else {
            assert!(immune.actions.is_empty());
        }
    }
}
