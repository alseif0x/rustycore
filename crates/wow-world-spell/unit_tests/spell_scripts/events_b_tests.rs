// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `39` Event Shard B `SpellScript` + `AuraScript`
//! registrations (`midsummer.cpp`, `operation_gnomeregan.cpp`,
//! `pilgrims_bounty.cpp`, `winter_veil.cpp`, `zalazane_fall.cpp`).

use std::collections::HashSet;

use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_data::spell::aura_types;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::events::{SCRIPT_NAMES_B, register_b};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, DelayedScriptEventLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, SpellCastScriptStateLikeCpp,
    SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp, SpellScriptRegistryLikeCpp,
    UnitScriptSnapshotLikeCpp, cleanup_all_aura_states_for_unit_like_cpp,
    dispatch_aura_hook_with_registry_like_cpp, dispatch_spell_hook_with_registry_like_cpp,
    get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};

const STORE_PAIRS: &[(u32, &str)] = &[
    (45_724, "spell_midsummer_braziers_hit"),
    (45_907, "spell_midsummer_torch_target_picker"),
    (46_054, "spell_midsummer_torch_toss_land"),
    (29_705, "spell_midsummer_test_ribbon_pole_channel"),
    (29_726, "spell_midsummer_test_ribbon_pole_channel"),
    (29_727, "spell_midsummer_test_ribbon_pole_channel"),
    (45_406, "spell_midsummer_ribbon_pole_periodic_visual"),
    (45_819, "spell_midsummer_juggle_torch"),
    (45_644, "spell_midsummer_torch_catch"),
    (46_747, "spell_midsummer_fling_torch"),
    (45_669, "spell_midsummer_fling_torch_triggered"),
    (45_671, "spell_midsummer_fling_torch_catch"),
    (45_676, "spell_midsummer_fling_torch_missed"),
    (73_725, "spell_operation_gnomeregan_basic_orders_emote"),
    (73_835, "spell_operation_gnomeregan_basic_orders_emote"),
    (73_836, "spell_operation_gnomeregan_basic_orders_emote"),
    (73_837, "spell_operation_gnomeregan_basic_orders_emote"),
    (73_886, "spell_operation_gnomeregan_basic_orders_emote"),
    (99_999, "spell_operation_gnomeregan_basic_orders_emote"),
    (65_422, "spell_gen_slow_roasted_turkey"),
    (65_420, "spell_gen_cranberry_chutney"),
    (65_419, "spell_gen_spice_bread_stuffing"),
    (65_421, "spell_gen_pumpkin_pie"),
    (65_418, "spell_gen_candied_sweet_potato"),
    (61_784, "spell_pilgrims_bounty_feast_on"),
    (61_842, "spell_pilgrims_bounty_well_fed_turkey"),
    (62_014, "spell_pilgrims_bounty_turkey_tracker"),
    (66_250, "spell_pilgrims_bounty_on_plate_turkey"),
    (66_260, "spell_pilgrims_bounty_on_plate_pie"),
    (61_804, "spell_pilgrims_bounty_a_serving_of_cranberries"),
    (26_218, "spell_winter_veil_mistletoe"),
    (26_275, "spell_winter_veil_px_238_winter_wondervolt"),
    (25_860, "spell_winter_veil_reindeer_transformation"),
    (75_420, "spell_mount_check"),
    (75_102, "spell_voljin_war_drums"),
];

const AURA_SCRIPT_NAMES: &[&str] = &[
    "spell_midsummer_braziers_hit",
    "spell_midsummer_test_ribbon_pole_channel",
    "spell_midsummer_ribbon_pole_periodic_visual",
    "spell_operation_gnomeregan_basic_orders_emote",
    "spell_gen_slow_roasted_turkey",
    "spell_gen_cranberry_chutney",
    "spell_gen_spice_bread_stuffing",
    "spell_gen_pumpkin_pie",
    "spell_gen_candied_sweet_potato",
    "spell_pilgrims_bounty_a_serving_of_cranberries",
    "spell_pilgrims_bounty_a_serving_of_turkey",
    "spell_pilgrims_bounty_a_serving_of_stuffing",
    "spell_pilgrims_bounty_a_serving_of_potatoes",
    "spell_pilgrims_bounty_a_serving_of_pie",
    "spell_mount_check",
];

const SPELL_ID_ARG_CASES: &[(&str, u32)] = &[
    ("spell_gen_slow_roasted_turkey", 65_414),
    ("spell_gen_cranberry_chutney", 65_412),
    ("spell_gen_spice_bread_stuffing", 65_416),
    ("spell_gen_pumpkin_pie", 65_415),
    ("spell_gen_candied_sweet_potato", 65_410),
    ("spell_pilgrims_bounty_well_fed_turkey", 65_414),
    ("spell_pilgrims_bounty_well_fed_cranberry", 65_412),
    ("spell_pilgrims_bounty_well_fed_stuffing", 65_416),
    ("spell_pilgrims_bounty_well_fed_sweet_potatoes", 65_410),
    ("spell_pilgrims_bounty_well_fed_pie", 65_415),
    ("spell_pilgrims_bounty_a_serving_of_cranberries", 61_833),
    ("spell_pilgrims_bounty_a_serving_of_turkey", 61_835),
    ("spell_pilgrims_bounty_a_serving_of_stuffing", 61_836),
    ("spell_pilgrims_bounty_a_serving_of_potatoes", 61_837),
    ("spell_pilgrims_bounty_a_serving_of_pie", 61_838),
];

const SPELL_QUAD_ARG_CASES: &[(&str, [u32; 4])] = &[
    (
        "spell_pilgrims_bounty_on_plate_turkey",
        [61_928, 66_373, 61_822, 61_807],
    ),
    (
        "spell_pilgrims_bounty_on_plate_cranberries",
        [61_925, 66_372, 61_821, 61_804],
    ),
    (
        "spell_pilgrims_bounty_on_plate_stuffing",
        [61_927, 66_375, 61_823, 61_806],
    ),
    (
        "spell_pilgrims_bounty_on_plate_sweet_potatoes",
        [61_929, 66_376, 61_824, 61_808],
    ),
    (
        "spell_pilgrims_bounty_on_plate_pie",
        [61_926, 66_374, 61_825, 61_805],
    ),
];

struct Harness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl Harness {
    fn new() -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        register_b(&mut reg);
        let store =
            SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp(STORE_PAIRS.iter().copied());
        Self { reg, store }
    }

    fn spell(&self, hook: Sh, ctx: &mut SpellScriptCtxLikeCpp<'_>) {
        dispatch_spell_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }

    fn aura(&self, hook: Ah, ctx: &mut AuraScriptCtxLikeCpp) {
        dispatch_aura_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }

    fn cast(
        &self,
        hook: Sh,
        spell_id: u32,
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
        mut st: SpellCastScriptStateLikeCpp,
    ) -> (Vec<ScriptActionLikeCpp>, bool) {
        let mut ctx =
            SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), target.cloned(), &mut st);
        self.spell(hook, &mut ctx);
        (ctx.actions, ctx.prevent_default_effect)
    }

    fn cast0(
        &self,
        hook: Sh,
        spell_id: u32,
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
    ) -> (Vec<ScriptActionLikeCpp>, bool) {
        self.cast(
            hook,
            spell_id,
            caster,
            target,
            SpellCastScriptStateLikeCpp::default(),
        )
    }
}

fn player_snap(low: i64, horde: bool) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.is_alive = true;
    snap.team_is_horde = horde;
    snap
}

fn creature_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 0);
    snap.entry = entry;
    snap.is_creature = true;
    snap.is_alive = true;
    snap
}

fn self_aura(
    spell_id: u32,
    effect_index: u8,
    owner: &UnitScriptSnapshotLikeCpp,
) -> AuraScriptCtxLikeCpp {
    AuraScriptCtxLikeCpp::new(spell_id, effect_index, owner.guid, owner.clone())
}

fn cast_info(action: &ScriptActionLikeCpp) -> (ObjectGuid, ObjectGuid, u32, u32) {
    match action {
        ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id,
            triggered_flags,
            ..
        } => (*caster, *target, *spell_id, *triggered_flags),
        other => panic!("expected CastSpell, got {other:?}"),
    }
}

fn cast_ids(actions: &[ScriptActionLikeCpp]) -> Vec<u32> {
    actions.iter().map(|a| cast_info(a).2).collect()
}

fn remove_info(action: &ScriptActionLikeCpp) -> (ObjectGuid, u32) {
    match action {
        ScriptActionLikeCpp::RemoveAura {
            target, spell_id, ..
        } => (*target, *spell_id),
        other => panic!("expected RemoveAura, got {other:?}"),
    }
}

#[test]
fn events_b_registers_all_39_exact_script_names_kinds_and_args() {
    let h = Harness::new();
    assert_eq!(SCRIPT_NAMES_B.len(), 39);
    assert_eq!(h.reg.len(), 39);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_B {
        assert!(seen.insert(name), "duplicate Event B ScriptName: {name}");
        assert!(h.reg.contains(name), "missing Event B ScriptName: {name}");
    }
    assert!(!h.reg.contains("spell_brewfest_giddyup"));
    assert!(!h.reg.contains("spell_hallow_end_candy"));

    let aura_names: HashSet<&str> = AURA_SCRIPT_NAMES.iter().copied().collect();
    assert_eq!(aura_names.len(), 15);
    let mut with_args_names = HashSet::new();
    for &name in SCRIPT_NAMES_B {
        let (_, binding) = h.reg.get(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(binding.has_aura(), aura_names.contains(name), "{name}");
        assert_eq!(binding.has_spell(), !aura_names.contains(name), "{name}");
    }
    for &(name, spell_id) in SPELL_ID_ARG_CASES {
        with_args_names.insert(name);
        let (_, b) = h.reg.get(name).unwrap();
        assert_eq!(b.args, ScriptArgsLikeCpp::SpellId(spell_id), "{name}");
    }
    for &(name, [s1, s2, s3, s4]) in SPELL_QUAD_ARG_CASES {
        with_args_names.insert(name);
        let (_, b) = h.reg.get(name).unwrap();
        assert_eq!(b.args, ScriptArgsLikeCpp::SpellQuad(s1, s2, s3, s4));
    }
    for &name in SCRIPT_NAMES_B {
        if !with_args_names.contains(name) {
            assert_eq!(h.reg.get(name).unwrap().1.args, ScriptArgsLikeCpp::None);
        }
    }
}

#[test]
fn midsummer_braziers_picker_toss_and_ribbon_pole() {
    let h = Harness::new();
    let mut alliance = player_snap(29_001, false);
    alliance.active_aura_spell_ids.push(45_716);
    let mut horde = player_snap(29_002, true);
    horde.active_aura_spell_ids.push(46_630);
    let brazier = creature_snap(25_796, 1);

    let mut b_ally = self_aura(45_724, 0, &alliance);
    b_ally.stack_amount = 8;
    h.aura(Ah::AfterEffectApply, &mut b_ally);
    assert_eq!(cast_info(&b_ally.actions[0]).2, 45_719);
    assert_eq!(remove_info(&b_ally.actions[1]), (alliance.guid, 45_724));

    let mut b_short = self_aura(45_724, 0, &alliance);
    b_short.stack_amount = 7;
    h.aura(Ah::AfterEffectApply, &mut b_short);
    assert!(b_short.actions.is_empty());

    let mut b_horde = self_aura(45_724, 0, &horde);
    b_horde.stack_amount = 20;
    h.aura(Ah::AfterEffectApply, &mut b_horde);
    assert_eq!(cast_info(&b_horde.actions[0]).2, 46_651);
    assert_eq!(remove_info(&b_horde.actions[1]), (horde.guid, 45_724));

    let (pick, _) = h.cast0(Sh::EffectHitTarget, 45_907, &alliance, Some(&brazier));
    assert_eq!(cast_ids(&pick), vec![46_901, 45_723]);
    assert_eq!(cast_info(&pick[0]).0, brazier.guid);

    let (land, _) = h.cast0(Sh::EffectHitTarget, 46_054, &alliance, Some(&brazier));
    assert_eq!(cast_info(&land[0]).0, brazier.guid);
    assert_eq!(
        (cast_info(&land[0]).1, cast_info(&land[0]).2),
        (alliance.guid, 45_724)
    );

    let mut pole = player_snap(29_003, false);
    let mut t1 = self_aura(29_705, 1, &pole);
    h.aura(Ah::OnEffectPeriodic, &mut t1);
    assert_eq!(
        (cast_info(&t1.actions[0]).2, cast_info(&t1.actions[1]).2),
        (45_406, 29_175)
    );

    pole.active_aura_spell_ids.extend([29_175, 58_933]);
    with_aura_script_state_mut_like_cpp(pole.guid, 29_175, ObjectGuid::EMPTY, |s| {
        s.i32_slots[0] = 3_420_000;
    });
    let mut t_cap = self_aura(29_726, 1, &pole);
    h.aura(Ah::OnEffectPeriodic, &mut t_cap);
    assert_eq!(
        t_cap.actions[1],
        ScriptActionLikeCpp::SetAuraDuration {
            target: pole.guid,
            spell_id: 29_175,
            caster_filter: None,
            duration_ms: 3_600_000,
            refresh_max: true,
        }
    );
    assert_eq!(cast_info(&t_cap.actions[2]).2, 58_934);

    let mut pole_rem = self_aura(29_727, 1, &pole);
    h.aura(Ah::AfterEffectRemove, &mut pole_rem);
    assert_eq!(remove_info(&pole_rem.actions[0]), (pole.guid, 45_406));

    let mut vis_rem = self_aura(45_406, 0, &pole);
    h.aura(Ah::OnEffectPeriodic, &mut vis_rem);
    assert_eq!(remove_info(&vis_rem.actions[0]), (pole.guid, 45_406));

    pole.active_aura_spell_ids.push(29_705);
    let mut vis_keep = self_aura(45_406, 0, &pole);
    h.aura(Ah::OnEffectPeriodic, &mut vis_keep);
    assert!(vis_keep.actions.is_empty());
    cleanup_all_aura_states_for_unit_like_cpp(pole.guid);
}

#[test]
fn midsummer_juggle_and_torch_catch() {
    let h = Harness::new();
    let mut p = player_snap(29_010, false);
    p.x = 100.0;
    p.y = 200.0;
    p.z = 10.0;

    for (dx, exp_torch, exp_shadow, expect_caster_pos) in [
        (1.0_f32, 45_638_u32, 46_121_u32, true),
        (8.0, 45_792, 46_120, false),
        (18.0, 45_806, 46_118, false),
        (28.0, 45_816, 46_117, false),
    ] {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut j = SpellScriptCtxLikeCpp::new(45_819, p.clone(), None, &mut st);
        j.expl_dest = Some((100.0 + dx, 200.0, 12.0));
        h.spell(Sh::EffectHit, &mut j);
        assert_eq!(
            (cast_info(&j.actions[0]).2, cast_info(&j.actions[1]).2),
            (exp_torch, exp_shadow)
        );
        if expect_caster_pos {
            assert!(matches!(
                j.actions[0],
                ScriptActionLikeCpp::CastSpell { dest: Some((x, y, z)), .. }
                    if (x - 100.0).abs() < 1e-4 && (y - 200.0).abs() < 1e-4 && (z - 10.0).abs() < 1e-4
            ));
        }
    }

    let rewarded_st = SpellCastScriptStateLikeCpp {
        i32_slots: [11_657, 0, 0, 0],
        ..Default::default()
    };
    let (tc, _) = h.cast(Sh::EffectHitTarget, 45_644, &p, Some(&p), rewarded_st);
    assert_eq!(cast_info(&tc[0]), (p.guid, p.guid, 45_280, 0));

    assert!(
        h.cast0(Sh::EffectHitTarget, 45_644, &p, Some(&p))
            .0
            .is_empty()
    );
}

#[test]
fn midsummer_fling_torch_triggered_catch_and_missed() {
    let h = Harness::new();
    let mut p = player_snap(29_012, false);
    p.x = 100.0;
    p.y = 200.0;
    p.z = 10.0;

    let (fling, _) = h.cast0(Sh::EffectHit, 46_747, &p, None);
    assert_eq!(
        (cast_info(&fling[0]).2, cast_info(&fling[0]).3),
        (45_669, TRIGGERED_FULL_MASK_LIKE_CPP)
    );
    assert_eq!(
        (cast_info(&fling[1]).2, cast_info(&fling[1]).3),
        (46_105, 0)
    );

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut miss = SpellScriptCtxLikeCpp::new(45_669, p.clone(), None, &mut st);
    miss.hit_dest = Some((105.0, 200.0, 10.0));
    miss.expl_dest = Some((105.0, 200.0, 10.0));
    h.spell(Sh::EffectHit, &mut miss);
    assert!(miss.prevent_default_effect && cast_info(&miss.actions[0]).2 == 45_676);
    assert_eq!(remove_info(&miss.actions[1]), (p.guid, 45_693));

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut near = SpellScriptCtxLikeCpp::new(45_669, p.clone(), None, &mut st);
    near.hit_dest = Some((102.0, 200.0, 10.0));
    h.spell(Sh::EffectHit, &mut near);
    assert!(!near.prevent_default_effect && near.actions.is_empty());

    let mut st = SpellCastScriptStateLikeCpp {
        i32_slots: [11_657, 0, 0, 0],
        ..Default::default()
    };
    let mut cont = SpellScriptCtxLikeCpp::new(45_671, p.clone(), Some(p.clone()), &mut st);
    cont.expl_dest = Some((100.0, 200.0, 10.0));
    h.spell(Sh::EffectHitTarget, &mut cont);
    assert_eq!(cast_ids(&cont.actions), vec![45_693, 45_669, 46_105]);

    let mut p_done = p.clone();
    p_done.active_aura_stacks.push((45_693, 9));
    p_done.team_is_horde = true;
    let mut st = SpellCastScriptStateLikeCpp {
        i32_slots: [11_925, 0, 0, 0],
        ..Default::default()
    };
    let mut done =
        SpellScriptCtxLikeCpp::new(45_671, p_done.clone(), Some(p_done.clone()), &mut st);
    done.expl_dest = Some((100.0, 200.0, 10.0));
    h.spell(Sh::EffectHitTarget, &mut done);
    assert_eq!(
        (cast_info(&done.actions[0]).2, cast_info(&done.actions[1]).2),
        (46_654, 46_084)
    );
    assert_eq!(remove_info(&done.actions[2]), (p_done.guid, 45_693));

    let other = player_snap(29_013, false);
    for (eff_idx, expected) in [(2_u8, vec![p.guid]), (1, vec![p.guid, other.guid])] {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut filt = SpellScriptCtxLikeCpp::new(45_676, p.clone(), None, &mut st);
        filt.effect_index = eff_idx;
        filt.target_list = vec![p.guid, other.guid];
        h.spell(Sh::ObjectAreaTargetSelect, &mut filt);
        assert_eq!(filt.target_list, expected);
    }
}

#[test]
fn operation_gnomeregan_basic_orders_emote() {
    let h = Harness::new();
    let p = player_snap(29_020, false);
    for (spell_id, expected_emote, expected_is_state) in [
        (73_835_u32, 66_u32, 0_i32),
        (73_836, 15, 0),
        (73_725, 4, 0),
        (73_837, 10, 1),
        (73_886, 30, 1),
    ] {
        let mut ctx = self_aura(spell_id, 0, &p);
        h.aura(Ah::OnEffectPeriodic, &mut ctx);
        assert_eq!(
            ctx.actions[0],
            ScriptActionLikeCpp::ScheduleDelayedEvent {
                owner_guid: p.guid,
                delay_ms: 0,
                event: DelayedScriptEventLikeCpp::PartyTimeEmote {
                    target_guid: p.guid,
                    emote_id: expected_emote,
                    remaining_ticks: 1,
                    interval_ms: 0,
                },
            }
        );
        assert_eq!(remove_info(&ctx.actions[1]), (p.guid, spell_id));
        let st = get_aura_script_state_like_cpp(p.guid, spell_id, p.guid).expect("emote state");
        assert_eq!(st.i32_slots[1], expected_is_state);
    }

    let mut unknown = self_aura(99_999, 0, &p);
    h.aura(Ah::OnEffectPeriodic, &mut unknown);
    assert!(unknown.actions.is_empty());
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}

#[test]
fn pilgrims_bounty_buff_food_and_feast_on() {
    let h = Harness::new();
    let p = player_snap(29_030, false);

    for (food_spell, trigger_spell) in [
        (65_422_u32, 65_414_u32),
        (65_420, 65_412),
        (65_419, 65_416),
        (65_421, 65_415),
        (65_418, 65_410),
    ] {
        let mut t1 = self_aura(food_spell, 2, &p);
        h.aura(Ah::OnEffectPeriodic, &mut t1);
        assert!(t1.prevent_default_action && cast_info(&t1.actions[0]).2 == trigger_spell);

        let mut t2 = self_aura(food_spell, 2, &p);
        h.aura(Ah::OnEffectPeriodic, &mut t2);
        assert!(t2.prevent_default_action && t2.actions.is_empty());

        let mut rem = self_aura(food_spell, 2, &p);
        h.aura(Ah::AfterEffectRemove, &mut rem);

        let mut t3 = self_aura(food_spell, 2, &p);
        h.aura(Ah::OnEffectPeriodic, &mut t3);
        assert_eq!(cast_info(&t3.actions[0]).2, trigger_spell);
    }
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);

    let mut chair = creature_snap(34_812, 1);
    chair.active_aura_stacks.push((61_807, 1));
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut feast = SpellScriptCtxLikeCpp::new(61_784, chair.clone(), Some(p.clone()), &mut st);
    feast.effect_value = 61_807;
    h.spell(Sh::EffectHitTarget, &mut feast);
    assert_eq!(cast_info(&feast.actions[0]).2, 61_826);
    assert!(matches!(
        feast.actions[1],
        ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 61_842,
            original_caster,
            ..
        } if caster == chair.guid && target == p.guid && original_caster == Some(p.guid)
    ));
    assert_eq!(remove_info(&feast.actions[2]), (chair.guid, 61_801));
    assert_eq!(
        feast.actions[3],
        ScriptActionLikeCpp::ModAuraStack {
            target: chair.guid,
            spell_id: 61_807,
            caster_filter: None,
            delta: -1,
        }
    );
}

#[test]
fn pilgrims_bounty_well_fed_and_tracker() {
    let h = Harness::new();
    let mut p_full = player_snap(29_035, false);
    for helping in [61_841, 61_842, 61_843, 61_844, 61_845] {
        p_full.active_aura_stacks.push((helping, 5));
    }
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut wf = SpellScriptCtxLikeCpp::new(61_842, p_full.clone(), Some(p_full), &mut st);
    wf.effect_index = 1;
    h.spell(Sh::EffectHitTarget, &mut wf);
    assert!(wf.prevent_default_effect && wf.actions.len() == 7);
    assert_eq!(
        (cast_info(&wf.actions[0]).2, cast_info(&wf.actions[1]).2),
        (65_414, 61_849)
    );

    let turkey = creature_snap(32_820, 1);
    let mut p_track = player_snap(29_036, false);
    p_track.active_aura_stacks.push((62_014, 40));
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut trk =
        SpellScriptCtxLikeCpp::new(62_014, turkey.clone(), Some(p_track.clone()), &mut st);
    trk.effect_index = 1;
    h.spell(Sh::EffectHitTarget, &mut trk);
    assert_eq!((trk.state.i32_slots[0], trk.state.flag_bits), (3, 1));
    assert_eq!(cast_info(&trk.actions[0]).2, 62_021);
    assert_eq!(remove_info(&trk.actions[1]), (p_track.guid, 62_014));
    assert_eq!(cast_info(&trk.actions[2]).2, 62_015);

    p_track.active_aura_spell_ids.push(62_021);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut trk_max = SpellScriptCtxLikeCpp::new(62_014, turkey, Some(p_track), &mut st);
    trk_max.effect_index = 1;
    h.spell(Sh::EffectHitTarget, &mut trk_max);
    assert!(trk_max.actions.is_empty());
}

#[test]
fn pilgrims_bounty_on_plate_and_serving() {
    let h = Harness::new();
    let table_guid = ObjectGuid::create_vehicle_like_cpp(1, 0, 32_823, 1);
    let mut chair_a = creature_snap(34_812, 10);
    chair_a.vehicle_guid = Some(table_guid);
    let mut chair_b = creature_snap(34_812, 11);
    chair_b.vehicle_guid = Some(table_guid);
    let plate = creature_snap(32_839, 12);
    let caster_plr = player_snap(29_040, false);
    let mut target_plr = player_snap(29_041, false);
    target_plr.vehicle_guid = Some(chair_b.guid);

    let mut st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(plate.guid),
        ..Default::default()
    };
    let mut pass =
        SpellScriptCtxLikeCpp::new(66_250, chair_a.clone(), Some(chair_b.clone()), &mut st);
    pass.original_caster_guid = Some(caster_plr.guid);
    h.spell(Sh::EffectHitTarget, &mut pass);
    assert_eq!(cast_ids(&pass.actions), vec![66_373, 61_822, 61_807]);

    let mut st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(plate.guid),
        ..Default::default()
    };
    let mut ff = SpellScriptCtxLikeCpp::new(66_260, chair_a.clone(), Some(target_plr), &mut st);
    ff.original_caster_guid = Some(caster_plr.guid);
    h.spell(Sh::EffectHitTarget, &mut ff);
    assert_eq!(cast_ids(&ff.actions), vec![66_374, 61_926, 61_805]);
    assert_eq!(cast_info(&ff.actions[2]).1, chair_b.guid);

    let mut other_chair = creature_snap(34_812, 13);
    other_chair.vehicle_guid = Some(ObjectGuid::create_vehicle_like_cpp(1, 0, 32_823, 2));
    let mut st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(plate.guid),
        ..Default::default()
    };
    let mut diff_tbl =
        SpellScriptCtxLikeCpp::new(66_250, chair_a.clone(), Some(other_chair), &mut st);
    diff_tbl.original_caster_guid = Some(caster_plr.guid);
    h.spell(Sh::EffectHitTarget, &mut diff_tbl);
    assert!(diff_tbl.actions.is_empty());

    let mut srv_apply = self_aura(61_804, 0, &chair_a);
    srv_apply.amount = 61_798;
    srv_apply.target = Some(plate.clone());
    h.aura(Ah::AfterEffectApply, &mut srv_apply);
    assert_eq!(cast_ids(&srv_apply.actions), vec![61_798, 61_833]);

    let mut srv_rem = self_aura(61_804, 0, &chair_a);
    srv_rem.amount = 61_798;
    h.aura(Ah::OnEffectRemove, &mut srv_rem);
    assert_eq!(remove_info(&srv_rem.actions[0]), (chair_a.guid, 61_798));
    assert_eq!(remove_info(&srv_rem.actions[1]), (plate.guid, 61_833));
}

#[test]
fn winter_veil_mistletoe_wondervolt_and_reindeer() {
    let h = Harness::new();
    let p = player_snap(29_050, false);
    let ally = player_snap(29_051, false);
    let mob = creature_snap(40_256, 1);

    let (mist, _) = h.cast0(Sh::EffectHitTarget, 26_218, &p, Some(&ally));
    assert!([26_206, 26_207, 45_036].contains(&cast_info(&mist[0]).2));
    assert!(
        h.cast0(Sh::EffectHitTarget, 26_218, &p, Some(&mob))
            .0
            .is_empty()
    );

    let (wv, wv_prev) = h.cast0(Sh::EffectHitTarget, 26_275, &p, Some(&ally));
    assert!(wv_prev && [26_157, 26_272, 26_273, 26_274].contains(&cast_info(&wv[0]).2));

    let mut already_wv = ally;
    already_wv.active_aura_spell_ids.push(26_272);
    let (wv_skip, skip_prev) = h.cast0(Sh::EffectHitTarget, 26_275, &p, Some(&already_wv));
    assert!(skip_prev && wv_skip.is_empty());

    for (fly, run, expected) in [
        (4.1_f32, 2.0_f32, 44_827_u32),
        (3.8, 2.0, 44_825),
        (1.6, 2.0, 44_824),
        (1.0, 2.0, 25_859),
        (1.0, 1.6, 25_858),
    ] {
        let st = SpellCastScriptStateLikeCpp {
            flag_bits: 1,
            f32_slots: [fly, run],
            ..Default::default()
        };
        let (rein, _) = h.cast(Sh::EffectHit, 25_860, &p, None, st);
        assert_eq!(
            rein[0],
            ScriptActionLikeCpp::RemoveAurasByType {
                target: p.guid,
                aura_type: aura_types::SPELL_AURA_MOUNTED as u16,
            }
        );
        assert_eq!(cast_info(&rein[1]).2, expected);
    }
    assert!(h.cast0(Sh::EffectHit, 25_860, &p, None).0.is_empty());
}

#[test]
fn zalazane_fall_mount_check_and_war_drums() {
    let h = Harness::new();
    let p = player_snap(29_055, true);
    let volunteer = creature_snap(40_264, 5);
    let mut mounted_owner = p.clone();
    mounted_owner
        .active_aura_spell_ids
        .push(aura_types::SPELL_AURA_MOUNTED as u32);
    with_aura_script_state_mut_like_cpp(volunteer.guid, 75_420, volunteer.guid, |s| {
        s.i32_slots[0] = 6_473;
        s.f32_slots[0] = 2.0;
        s.f32_slots[1] = 1.0;
    });

    let mut mc_mount = self_aura(75_420, 0, &volunteer);
    mc_mount.target = Some(mounted_owner);
    h.aura(Ah::OnEffectPeriodic, &mut mc_mount);
    let mc_st = get_aura_script_state_like_cpp(volunteer.guid, 75_420, volunteer.guid).unwrap();
    assert_eq!(mc_st.i32_slots[1], 6_473);
    assert!((mc_st.f32_slots[2] - 2.0).abs() < 1e-4 && (mc_st.f32_slots[3] - 1.0).abs() < 1e-4);

    let mut mc_dismount = self_aura(75_420, 0, &volunteer);
    mc_dismount.target = Some(p.clone());
    h.aura(Ah::OnEffectPeriodic, &mut mc_dismount);
    let mc_st2 = get_aura_script_state_like_cpp(volunteer.guid, 75_420, volunteer.guid).unwrap();
    assert_eq!(mc_st2.i32_slots[1], 0);
    cleanup_all_aura_states_for_unit_like_cpp(volunteer.guid);

    let citizen1 = creature_snap(40_256, 1);
    let citizen2 = creature_snap(40_257, 2);
    let other_npc = creature_snap(12_345, 3);
    for (npc, expected) in [
        (&citizen1, Some(75_088_u32)),
        (&citizen2, Some(75_086)),
        (&other_npc, None),
    ] {
        let (drums, _) = h.cast0(Sh::EffectHitTarget, 75_102, &p, Some(npc));
        if let Some(exp) = expected {
            assert_eq!(cast_info(&drums[0]), (p.guid, npc.guid, exp, 0));
        } else {
            assert!(drums.is_empty());
        }
    }
}
