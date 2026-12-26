// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `36` Northrend Zone Shard D `SpellScript` + `AuraScript`
//! registrations (`zone_storm_peaks.cpp`, `zone_wintergrasp.cpp`,
//! `zone_zuldrak.cpp`).

use std::collections::HashSet;

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::zones::{SCRIPT_NAMES_D, register_d};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};

const STORE_PAIRS: &[(u32, &str)] = &[
    (61_319, "spell_jokkum_scriptcast"),
    (56_650, "spell_veranus_summon"),
    (56_763, "spell_close_rift"),
    (56_689, "spell_grip"),
    (60_533, "spell_grab_on"),
    (56_690, "spell_thrust_spear"),
    (60_586, "spell_mighty_spear_thrust"),
    (60_596, "spell_low_health_trigger"),
    (60_776, "spell_jaws_of_death_claw_swipe_pct_damage"),
    (60_864, "spell_jaws_of_death_claw_swipe_pct_damage"),
    (56_705, "spell_claw_swipe_check"),
    (60_587, "spell_fatal_strike"),
    (56_672, "spell_player_mount_wyrm"),
    (55_693, "spell_storm_peaks_remove_collapsing_cave_aura"),
    (56_278, "spell_storm_peaks_read_pronouncement"),
    (56_565, "spell_storm_peaks_bear_flank_master"),
    (56_569, "spell_storm_peaks_bear_flank_fail"),
    (54_581, "spell_storm_peaks_mammoth_explosion_master"),
    (54_892, "spell_storm_peaks_unstable_explosive_detonation"),
    (55_512, "spell_storm_peaks_call_of_earth"),
    (56_664, "spell_wintergrasp_force_building"),
    (61_178, "spell_wintergrasp_grab_passenger"),
    (54_640, "spell_wintergrasp_defender_teleport"),
    (54_643, "spell_wintergrasp_defender_teleport_trigger"),
    (58_549, "spell_wintergrasp_tenacity_refresh"),
    (59_911, "spell_wintergrasp_tenacity_refresh"),
    (51_015, "spell_random_ingredient_aura"),
    (51_154, "spell_random_ingredient_aura"),
    (51_157, "spell_random_ingredient_aura"),
    (51_134, "spell_random_ingredient"),
    (51_105, "spell_random_ingredient"),
    (51_107, "spell_random_ingredient"),
    (51_046, "spell_pot_check"),
    (51_018, "spell_fetch_ingredient_aura"),
    (51_966, "spell_zuldrak_scourge_disguise"),
    (51_971, "spell_zuldrak_scourge_disguise_instability"),
    (52_010, "spell_zuldrak_scourge_disguise_expiring"),
    (52_335, "spell_zuldrak_drop_disguise"),
    (54_089, "spell_zuldrak_drop_disguise"),
    (51_596, "spell_zuldrak_cocooned_not_on_quest"),
    (51_598, "spell_zuldrak_cocooned_on_quest"),
    (52_324, "spell_zuldrak_scourgewagon_explosion"),
    (54_990, "spell_zuldrak_chains_of_the_scourge"),
];

const AURA_SCRIPT_NAMES: &[&str] = &[
    "spell_jokkum_scriptcast",
    "spell_veranus_summon",
    "spell_close_rift",
    "spell_grip",
    "spell_claw_swipe_check",
    "spell_player_mount_wyrm",
    "spell_storm_peaks_read_pronouncement",
    "spell_storm_peaks_bear_flank_fail",
    "spell_wintergrasp_tenacity_refresh",
    "spell_random_ingredient_aura",
    "spell_fetch_ingredient_aura",
    "spell_zuldrak_scourge_disguise",
    "spell_zuldrak_scourge_disguise_instability",
    "spell_zuldrak_scourge_disguise_expiring",
];

struct Harness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl Harness {
    fn new() -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        register_d(&mut reg);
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

    fn run_aura(
        &self,
        hook: Ah,
        spell_id: u32,
        eff: u8,
        owner: &UnitScriptSnapshotLikeCpp,
    ) -> AuraScriptCtxLikeCpp {
        let mut ctx = self_aura(spell_id, eff, owner);
        self.aura(hook, &mut ctx);
        ctx
    }

    fn cast_st(
        &self,
        hook: Sh,
        spell_id: u32,
        eff: (u8, i32),
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
        mut st: SpellCastScriptStateLikeCpp,
    ) -> (Vec<ScriptActionLikeCpp>, bool, SpellCastScriptStateLikeCpp) {
        let mut ctx =
            SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), target.cloned(), &mut st);
        ctx.effect_index = eff.0;
        ctx.effect_value = eff.1;
        self.spell(hook, &mut ctx);
        (ctx.actions, ctx.prevent_default_effect, st)
    }

    fn cast_eff(
        &self,
        hook: Sh,
        spell_id: u32,
        eff: (u8, i32),
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
    ) -> (Vec<ScriptActionLikeCpp>, bool, SpellCastScriptStateLikeCpp) {
        self.cast_st(
            hook,
            spell_id,
            eff,
            caster,
            target,
            SpellCastScriptStateLikeCpp::default(),
        )
    }

    fn hit_target(
        &self,
        spell_id: u32,
        eff: (u8, i32),
        caster: &UnitScriptSnapshotLikeCpp,
        target: &UnitScriptSnapshotLikeCpp,
    ) -> (Vec<ScriptActionLikeCpp>, bool, SpellCastScriptStateLikeCpp) {
        self.cast_eff(Sh::EffectHitTarget, spell_id, eff, caster, Some(target))
    }

    fn cast0(
        &self,
        hook: Sh,
        spell_id: u32,
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
    ) -> Vec<ScriptActionLikeCpp> {
        self.cast_eff(hook, spell_id, (0, 0), caster, target).0
    }

    fn check_cast(
        &self,
        spell_id: u32,
        target: &UnitScriptSnapshotLikeCpp,
        flag_bits: u32,
    ) -> Option<u8> {
        let mut st = SpellCastScriptStateLikeCpp {
            flag_bits,
            ..Default::default()
        };
        let mut ctx =
            SpellScriptCtxLikeCpp::new(spell_id, target.clone(), Some(target.clone()), &mut st);
        self.spell(Sh::CheckCast, &mut ctx);
        ctx.custom_cast_result
    }
}

fn player_snap(low: i64, horde: bool) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 571);
    snap.is_player = true;
    snap.is_alive = true;
    snap.team_is_horde = horde;
    snap
}

fn creature_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 571, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 571);
    snap.entry = entry;
    snap.is_creature = true;
    snap.is_alive = true;
    snap
}

fn with_auras(base: &UnitScriptSnapshotLikeCpp, ids: &[u32]) -> UnitScriptSnapshotLikeCpp {
    let mut snap = base.clone();
    snap.active_aura_spell_ids.extend_from_slice(ids);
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

fn mod_stack_info(action: &ScriptActionLikeCpp) -> (ObjectGuid, u32, Option<ObjectGuid>, i32) {
    match action {
        ScriptActionLikeCpp::ModAuraStack {
            target,
            spell_id,
            caster_filter,
            delta,
        } => (*target, *spell_id, *caster_filter, *delta),
        other => panic!("expected ModAuraStack, got {other:?}"),
    }
}

fn state_slot0(owner: ObjectGuid, spell_id: u32) -> i32 {
    get_aura_script_state_like_cpp(owner, spell_id, owner)
        .unwrap()
        .i32_slots[0]
}

#[test]
fn zones_d_registers_all_36_exact_script_names_kinds_and_args() {
    let h = Harness::new();
    assert_eq!(SCRIPT_NAMES_D.len(), 36);
    assert_eq!(h.reg.len(), 36);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_D {
        assert!(seen.insert(name), "duplicate Zone D ScriptName: {name}");
        assert!(h.reg.contains(name), "missing Zone D ScriptName: {name}");
    }
    assert!(!h.reg.contains("spell_shredder_delivery"));
    assert!(!h.reg.contains("spell_midsummer_braziers_hit"));

    let aura_names: HashSet<&str> = AURA_SCRIPT_NAMES.iter().copied().collect();
    assert_eq!(aura_names.len(), 14);
    for &name in SCRIPT_NAMES_D {
        let (_, binding) = h.reg.get(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(binding.has_aura(), aura_names.contains(name), "{name}");
        assert_eq!(binding.has_spell(), !aura_names.contains(name), "{name}");
        let expected_args = match name {
            "spell_thrust_spear" => ScriptArgsLikeCpp::I32(5),
            "spell_mighty_spear_thrust" => ScriptArgsLikeCpp::I32(15),
            _ => ScriptArgsLikeCpp::None,
        };
        assert_eq!(binding.args, expected_args, "{name}");
    }
}

#[test]
fn storm_peaks_jokkum_veranus_and_close_rift() {
    let h = Harness::new();
    let p = player_snap(49_001, false);
    let rift = creature_snap(30_300, 1);
    let trig = TRIGGERED_FULL_MASK_LIKE_CPP;

    let jokkum = h.run_aura(Ah::OnEffectApply, 61_319, 0, &p);
    assert_eq!(
        cast_info(&jokkum.actions[0]),
        (p.guid, p.guid, 56_541, trig)
    );
    let bad = h.run_aura(Ah::OnEffectApply, 61_319, 1, &p);
    assert!(bad.actions.is_empty());

    let veranus = h.run_aura(Ah::OnEffectApply, 56_650, 0, &p);
    assert_eq!(
        cast_info(&veranus.actions[0]),
        (p.guid, p.guid, 56_649, trig)
    );

    for tick in 1..=5 {
        let r = h.run_aura(Ah::OnEffectPeriodic, 56_763, 0, &rift);
        if tick < 5 {
            assert!(r.actions.is_empty());
        } else {
            assert_eq!(
                cast_info(&r.actions[0]),
                (rift.guid, ObjectGuid::EMPTY, 61_665, trig)
            );
        }
    }
    let _ = h.run_aura(Ah::AfterEffectRemove, 56_763, 0, &rift);
    assert!(get_aura_script_state_like_cpp(rift.guid, 56_763, rift.guid).is_none());
    cleanup_all_aura_states_for_unit_like_cpp(rift.guid);
}

#[test]
fn storm_peaks_wyrm_grip_ticks_and_drop() {
    let h = Harness::new();
    let wyrm = creature_snap(30_275, 10);
    let trig = TRIGGERED_FULL_MASK_LIKE_CPP;
    let mut stacks = 50u8;
    for tick in 1..=23 {
        let mut grip = self_aura(56_689, 0, &wyrm);
        grip.stack_amount = stacks;
        h.aura(Ah::OnEffectPeriodic, &mut grip);
        let expected = if tick <= 15 {
            1
        } else if tick <= 22 {
            2
        } else {
            3
        };
        assert_eq!(grip.actions.len(), expected, "tick {tick}");
        stacks = grip.stack_amount;
    }
    assert_eq!(stacks, 18);

    let mut low = self_aura(56_689, 0, &wyrm);
    low.stack_amount = 15;
    h.aura(Ah::OnEffectPeriodic, &mut low);
    let st_warn = get_aura_script_state_like_cpp(wyrm.guid, 56_689, wyrm.guid).unwrap();
    assert!(st_warn.i32_slots[1] == 3 && (st_warn.flag_bits & 2) != 0);

    let mut repeat = self_aura(56_689, 0, &wyrm);
    repeat.stack_amount = 12;
    h.aura(Ah::OnEffectPeriodic, &mut repeat);
    assert_eq!(
        get_aura_script_state_like_cpp(wyrm.guid, 56_689, wyrm.guid)
            .unwrap()
            .flag_bits
            & 2,
        0
    );

    let mut rem_def = self_aura(56_689, 0, &wyrm);
    rem_def.remove_mode = 1;
    h.aura(Ah::AfterEffectRemove, &mut rem_def);
    assert!(rem_def.actions.is_empty());

    let mut rem_exp = self_aura(56_689, 0, &wyrm);
    rem_exp.remove_mode = 5;
    h.aura(Ah::AfterEffectRemove, &mut rem_exp);
    assert_eq!(
        cast_info(&rem_exp.actions[0]),
        (wyrm.guid, ObjectGuid::EMPTY, 60_603, trig)
    );
    cleanup_all_aura_states_for_unit_like_cpp(wyrm.guid);
}

#[test]
fn storm_peaks_wyrm_grab_and_spear_thrusts() {
    let h = Harness::new();
    let no_grip = creature_snap(30_275, 12);
    let wyrm = with_auras(&creature_snap(30_275, 11), &[56_689]);

    let (grab, _, _) = h.hit_target(60_533, (0, 10), &wyrm, &wyrm);
    assert_eq!(
        mod_stack_info(&grab[0]),
        (wyrm.guid, 56_689, Some(wyrm.guid), 10)
    );
    assert!(
        h.hit_target(60_533, (0, 10), &no_grip, &no_grip)
            .0
            .is_empty()
    );

    for (spell_id, delta) in [(56_690_u32, -5_i32), (60_586, -15)] {
        let (acts, _, _) = h.hit_target(spell_id, (1, 0), &wyrm, &wyrm);
        assert_eq!(mod_stack_info(&acts[0]), (wyrm.guid, 56_689, None, delta));
        assert!(h.hit_target(spell_id, (0, 0), &wyrm, &wyrm).0.is_empty());
        assert!(
            h.hit_target(spell_id, (1, 0), &no_grip, &no_grip)
                .0
                .is_empty()
        );
    }
}

#[test]
fn storm_peaks_wyrm_triggers_claw_swipe_fatal_and_mount() {
    let h = Harness::new();
    let wyrm = creature_snap(30_275, 13);
    let mut rider = player_snap(49_002, false);
    rider.max_health = 20_000;
    let trig = TRIGGERED_FULL_MASK_LIKE_CPP;

    let (lht, _, _) = h.hit_target(60_596, (0, 60_603), &wyrm, &rider);
    assert_eq!(
        cast_info(&lht[0]),
        (rider.guid, ObjectGuid::EMPTY, 60_603, trig)
    );

    let mut pct_st = SpellCastScriptStateLikeCpp::default();
    let mut pct_ctx =
        SpellScriptCtxLikeCpp::new(60_776, wyrm.clone(), Some(rider.clone()), &mut pct_st);
    pct_ctx.effect_value = 15;
    h.spell(Sh::EffectLaunchTarget, &mut pct_ctx);
    assert_eq!(pct_ctx.effect_value, 3_000);

    let _ = h.run_aura(Ah::AfterEffectApply, 56_705, 0, &wyrm);
    assert_eq!(state_slot0(wyrm.guid, 56_705), 1);
    let mut dodging = rider.clone();
    dodging.active_aura_spell_ids.push(56_704);
    let mut cs_dodge = self_aura(56_705, 0, &wyrm);
    cs_dodge.amount = 60_776;
    cs_dodge.target = Some(dodging);
    h.aura(Ah::AfterEffectRemove, &mut cs_dodge);
    assert!(cs_dodge.actions.is_empty() && state_slot0(wyrm.guid, 56_705) == 2);
    let mut cs_hit = self_aura(56_705, 0, &wyrm);
    cs_hit.amount = 60_776;
    cs_hit.target = Some(rider.clone());
    h.aura(Ah::AfterEffectRemove, &mut cs_hit);
    assert_eq!(
        cast_info(&cs_hit.actions[0]),
        (wyrm.guid, ObjectGuid::EMPTY, 60_776, 0)
    );
    cleanup_all_aura_states_for_unit_like_cpp(wyrm.guid);

    let (miss_acts, _, miss_st) = h.hit_target(60_587, (0, 0), &wyrm, &wyrm);
    assert!(miss_acts.is_empty() && miss_st.i32_slots[1] == 5);
    let mut pry = with_auras(&wyrm, &[56_706]);
    pry.active_aura_stacks.push((56_706, 10));
    let (hit_acts, _, _) = h.hit_target(60_587, (0, 0), &pry, &pry);
    assert_eq!(
        cast_info(&hit_acts[0]),
        (pry.guid, ObjectGuid::EMPTY, 60_881, trig)
    );

    let mount = h.run_aura(Ah::AfterEffectRemove, 56_672, 0, &rider);
    assert_eq!(
        cast_info(&mount.actions[0]),
        (rider.guid, ObjectGuid::EMPTY, 56_673, trig)
    );
}

#[test]
fn storm_peaks_quests_cave_pronouncement_bear_mammoth_explosive_and_earth() {
    let h = Harness::new();
    let p = player_snap(49_003, true);
    let mob = creature_snap(29_400, 1);

    let (cave, _, _) = h.hit_target(55_693, (0, 55_486), &p, &p);
    assert_eq!(remove_info(&cave[0]), (p.guid, 55_486));

    let pron = h.run_aura(Ah::AfterEffectApply, 56_278, 0, &p);
    assert!(matches!(
        pron.actions[0],
        ScriptActionLikeCpp::KillCredit { player, creature_entry: 30_210 } if player == p.guid
    ));
    let pron_st = get_aura_script_state_like_cpp(p.guid, 56_278, p.guid).unwrap();
    assert_eq!(
        (pron_st.i32_slots[0], pron_st.i32_slots[1]),
        (30_906, 30_907)
    );
    let pron_mob = h.run_aura(Ah::AfterEffectApply, 56_278, 0, &mob);
    assert!(pron_mob.actions.is_empty());

    let flank = h.cast0(Sh::EffectHitTarget, 56_565, &p, Some(&p));
    let (fc, ft, fspell, fflags) = cast_info(&flank[0]);
    assert_eq!((fc, ft, fflags), (p.guid, p.guid, 0));
    assert!([56_566, 56_569].contains(&fspell));

    let _ = h.run_aura(Ah::AfterEffectApply, 56_569, 0, &p);
    assert_eq!(state_slot0(p.guid, 56_569), 30_986);
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);

    let mammoth = h.cast0(Sh::EffectHit, 54_581, &mob, None);
    assert_eq!(
        cast_ids(&mammoth),
        [
            3_617, 57_444, 54_627, 54_627, 54_627, 54_628, 54_628, 54_628, 54_623, 54_623
        ]
    );

    let (_, _, det_st) = h.cast_eff(Sh::EffectHit, 54_892, (1, 0), &p, None);
    assert_eq!((det_st.i32_slots[0], det_st.i32_slots[1]), (40_686, 1));
    assert_eq!(det_st.guid_slot, Some(p.guid));
    let (_, _, det_mob) = h.cast_eff(Sh::EffectHit, 54_892, (1, 0), &mob, None);
    assert_eq!(det_mob.flag_bits, 0);

    let earth = h.cast0(Sh::EffectHit, 55_512, &p, None);
    let trig = TRIGGERED_FULL_MASK_LIKE_CPP;
    assert!((2..=6).contains(&earth.len()));
    assert!(
        earth
            .iter()
            .all(|a| cast_info(a) == (p.guid, p.guid, 55_528, trig))
    );
}

#[test]
fn wintergrasp_building_passenger_and_teleports() {
    let h = Harness::new();
    let mut ally = player_snap(49_010, false);
    ally.zone_id = 4_197;
    ally.x = 4_510.5;
    ally.y = 2_820.25;
    ally.z = 405.0;
    let mut horde = player_snap(49_011, true);
    horde.zone_id = 4_197;
    let veh = creature_snap(28_312, 1);

    let (fb, fb_prev, _) = h.hit_target(56_664, (0, 56_663), &veh, &ally);
    assert!(fb_prev && cast_info(&fb[0]) == (ally.guid, ally.guid, 56_663, 0));

    let (gp, _, _) = h.hit_target(61_178, (0, 0), &veh, &ally);
    assert_eq!(cast_info(&gp[0]), (ally.guid, veh.guid, 60_968, 0));
    assert!(h.hit_target(61_178, (0, 0), &veh, &veh).0.is_empty());

    let bad = Some(SpellCastResult::BadTargets as u8);
    assert_eq!(h.check_cast(54_640, &ally, 1 | 2), bad);
    assert_eq!(h.check_cast(54_640, &horde, 1 | 2), None);
    horde.active_aura_spell_ids.push(54_643);
    assert_eq!(h.check_cast(54_640, &horde, 1 | 2), bad);
    let mut sota = player_snap(49_012, false);
    sota.map_id = 607;
    sota.zone_id = 4_384;
    assert_eq!(h.check_cast(54_640, &sota, 0), None);

    let mut tt_st = SpellCastScriptStateLikeCpp::default();
    let mut tt_ctx = SpellScriptCtxLikeCpp::new(54_643, veh, Some(ally), &mut tt_st);
    h.spell(Sh::EffectHitTarget, &mut tt_ctx);
    let (tx, ty, tz) = tt_ctx.expl_dest.unwrap();
    assert!(
        (tx - 4_510.5).abs() < 1e-4 && (ty - 2_820.25).abs() < 1e-4 && (tz - 405.0).abs() < 1e-4
    );
    assert_eq!(tt_st.i32_slots[0], 571);
}

#[test]
fn wintergrasp_tenacity_refresh_and_remove() {
    let h = Harness::new();
    let ally = player_snap(49_013, false);
    let veh = creature_snap(28_312, 2);

    let trig = TRIGGERED_FULL_MASK_LIKE_CPP;
    with_aura_script_state_mut_like_cpp(ally.guid, 58_549, ally.guid, |st| {
        st.i32_slots[0] = 36;
    });
    let mut ten = self_aura(58_549, 2, &ally);
    ten.amount = 58_551;
    ten.duration_ms = 5_000;
    ten.max_duration_ms = 20_000;
    h.aura(Ah::OnEffectPeriodic, &mut ten);
    assert!(ten.prevent_default_action && ten.duration_ms == 20_000);
    assert!(matches!(
        ten.actions[0],
        ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 58_551,
            triggered_flags,
            bp: [Some(36), Some(36), None],
            triggering_aura_spell_id: Some(58_549),
            ..
        } if caster == ally.guid && target == ObjectGuid::EMPTY && triggered_flags == trig
    ));
    assert!(matches!(
        ten.actions[1],
        ScriptActionLikeCpp::SetAuraDuration {
            target,
            spell_id: 58_549,
            duration_ms: 20_000,
            refresh_max: false,
            ..
        } if target == ally.guid
    ));
    let mut ten_rem = self_aura(58_549, 2, &ally);
    ten_rem.amount = 58_551;
    h.aura(Ah::AfterEffectRemove, &mut ten_rem);
    assert_eq!(remove_info(&ten_rem.actions[0]), (ally.guid, 58_551));

    let mut vten = self_aura(59_911, 2, &veh);
    vten.max_duration_ms = 20_000;
    h.aura(Ah::OnEffectPeriodic, &mut vten);
    assert!(vten.prevent_default_action && vten.actions.len() == 1);
    cleanup_all_aura_states_for_unit_like_cpp(ally.guid);
}

#[test]
fn zuldrak_finklestein_alchemist_apprentice_chain() {
    let h = Harness::new();
    let p = player_snap(49_020, false);
    let fink = creature_snap(28_205, 1);

    for (aura_id, expected) in [(51_015_u32, 51_134_u32), (51_154, 51_105), (51_157, 51_107)] {
        let ctx = h.run_aura(Ah::OnEffectPeriodic, aura_id, 0, &p);
        assert_eq!(cast_info(&ctx.actions[0]), (p.guid, p.guid, expected, 0));
    }

    let trig = TRIGGERED_FULL_MASK_LIKE_CPP;
    let (ri_acts, _, ri_st) = h.hit_target(51_107, (0, 0), &fink, &p);
    let (rc, rt, rspell, rflags) = cast_info(&ri_acts[0]);
    assert_eq!((rc, rt, rflags), (fink.guid, p.guid, trig));
    assert!([51_093, 51_095, 51_097, 51_100, 51_102].contains(&rspell));
    assert!((21..=25).contains(&ri_st.i32_slots[0]));
    assert!(h.hit_target(51_134, (0, 0), &p, &p).0.is_empty());

    let p_easy = with_auras(&p, &[51_018, 51_047, 51_216]);
    let (easy, _, easy_st) = h.cast_st(
        Sh::EffectHitTarget,
        51_046,
        (0, 0),
        &p_easy,
        Some(&p_easy),
        SpellCastScriptStateLikeCpp {
            guid_slot: Some(fink.guid),
            ..Default::default()
        },
    );
    assert_eq!(cast_info(&easy[0]), (p.guid, p.guid, 51_025, 0));
    assert_eq!(remove_info(&easy[1]), (p.guid, 51_018));
    assert_eq!(remove_info(&easy[2]), (p.guid, 51_047));
    assert!(easy_st.i32_slots[1] == 38_338 && (easy_st.flag_bits & (1 << 2)) != 0);

    let p_hard = with_auras(&p, &[51_102, 51_104, 51_216]);
    let (hard, _, _) = h.cast_st(
        Sh::EffectHitTarget,
        51_046,
        (0, 0),
        &fink,
        Some(&p_hard),
        SpellCastScriptStateLikeCpp {
            i32_slots: [12_541, 0, 0, 0],
            ..Default::default()
        },
    );
    assert_eq!(remove_info(&hard[3]), (p.guid, 51_216));
    assert_eq!(cast_info(&hard[4]), (p.guid, p.guid, 51_111, 0));

    let p_wrong = with_auras(&p, &[51_018, 51_216]);
    let (ruin, _, ruin_st) = h.hit_target(51_046, (0, 0), &fink, &p_wrong);
    assert_eq!(remove_info(&ruin[2]), (p.guid, 51_216));
    assert!(ruin_st.i32_slots[2] == 4 && (ruin_st.flag_bits & (1 << 4)) != 0);

    for (mode, expects_remove) in [(5u8, true), (1, false)] {
        let mut ctx = AuraScriptCtxLikeCpp::new(51_018, 0, fink.guid, p_wrong.clone());
        ctx.remove_mode = mode;
        ctx.target = Some(fink.clone());
        h.aura(Ah::OnEffectRemove, &mut ctx);
        if expects_remove {
            assert_eq!(remove_info(&ctx.actions[0]), (p.guid, 51_216));
        } else {
            assert!(ctx.actions.is_empty());
        }
    }
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}

#[test]
fn zuldrak_disguise_cocooned_scourgewagon_and_chains() {
    let h = Harness::new();
    let p = player_snap(49_030, true);
    let mob = creature_snap(28_600, 1);
    let trig = TRIGGERED_FULL_MASK_LIKE_CPP;

    let sd_app = h.run_aura(Ah::OnEffectApply, 51_966, 0, &p);
    assert_eq!(
        cast_info(&sd_app.actions[0]),
        (p.guid, p.guid, 51_971, trig)
    );
    let sd_rem = h.run_aura(Ah::OnEffectRemove, 51_966, 0, &p);
    assert_eq!(remove_info(&sd_rem.actions[0]), (p.guid, 51_971));

    let mut inst = h.run_aura(Ah::DoEffectCalcPeriodic, 51_971, 0, &p);
    assert!(inst.is_periodic && (30_000..=240_000).contains(&inst.amplitude_ms));
    inst.amplitude_ms = 0;
    h.aura(Ah::OnEffectUpdatePeriodic, &mut inst);
    assert!(inst.is_periodic && (30_000..=240_000).contains(&inst.amplitude_ms));
    h.aura(Ah::OnEffectPeriodic, &mut inst);
    assert_eq!(cast_info(&inst.actions[0]), (p.guid, p.guid, 52_010, trig));

    let disguised = with_auras(&p, &[51_966]);
    let _ = h.run_aura(Ah::OnEffectApply, 52_010, 0, &disguised);
    assert_eq!(state_slot0(p.guid, 52_010), 28_891);
    let exp_rem = h.run_aura(Ah::AfterEffectRemove, 52_010, 0, &disguised);
    assert_eq!(remove_info(&exp_rem.actions[0]), (p.guid, 51_966));
    assert!(get_aura_script_state_like_cpp(p.guid, 52_010, p.guid).is_none());

    let drop_hit = h.cast0(Sh::AfterHit, 54_089, &mob, Some(&disguised));
    assert_eq!(cast_info(&drop_hit[0]), (p.guid, p.guid, 52_010, trig));
    assert!(h.cast0(Sh::AfterHit, 52_335, &mob, Some(&p)).is_empty());

    let coc_no = h.cast0(Sh::EffectHitTarget, 51_596, &mob, Some(&p));
    assert_eq!(cast_info(&coc_no[0]), (p.guid, mob.guid, 51_597, 0));
    let coc_on = h.cast0(Sh::EffectHitTarget, 51_598, &mob, Some(&p));
    let (cc, ct, cspell, cflags) = cast_info(&coc_on[0]);
    assert_eq!((cc, ct, cflags), (p.guid, mob.guid, 0));
    assert!([51_597, 51_599].contains(&cspell));

    let wagon = h.cast0(Sh::EffectHit, 52_324, &mob, None);
    assert_eq!(
        cast_ids(&wagon),
        [52_325, 52_329, 52_330, 52_332, 52_332, 52_332, 52_332]
    );

    let (chains, _, _) = h.hit_target(54_990, (1, 54_991), &p, &mob);
    assert_eq!(cast_info(&chains[0]), (mob.guid, p.guid, 54_991, 0));
    assert!(h.hit_target(54_990, (0, 54_991), &p, &mob).0.is_empty());
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}
