// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 38 Item Shard B `SpellScript` + `AuraScript`
//! registrations (`spell_item.cpp` lines 1067–2477 / `AddSC_item_spell_scripts`
//! lines 4687–4724).

use std::collections::HashSet;

use wow_constants::{Class, PowerType};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;

use crate::spell_scripts::item::{SCRIPT_NAMES_B, register_b};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, with_aura_script_state_mut_like_cpp,
};

struct Harness {
    reg: SpellScriptRegistryLikeCpp,
    store: SpellScriptNamesStoreLikeCpp,
}

impl Harness {
    fn new() -> Self {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        register_b(&mut reg);
        let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
            (57_301, "spell_item_great_feast"),
            (57_426, "spell_item_fish_feast"),
            (58_465, "spell_item_gigantic_feast"),
            (58_474, "spell_item_small_feast"),
            (66_476, "spell_item_bountiful_feast"),
            (67_019, "spell_item_flask_of_the_north"),
            (39_372, "spell_item_frozen_shadoweave"),
            (13_280, "spell_item_gnomish_death_ray"),
            (13_234, "spell_item_harm_prevention_belt"),
            (23_645, "spell_item_hourglass_sand"),
            (40_971, "spell_item_crystal_spire_of_karabor"),
            (33_060, "spell_item_make_a_wish"),
            (33_510, "spell_item_mark_of_conquest"),
            (26_465, "spell_item_mercurial_shield"),
            (40_802, "spell_item_mingos_fortune_generator"),
            (71_875, "spell_item_necrotic_touch"),
            (13_120, "spell_item_net_o_matic"),
            (16_589, "spell_item_noggenfogger_elixir"),
            (29_601, "spell_item_pendant_of_the_violet_eye"),
            (26_467, "spell_item_persistent_shield"),
            (37_381, "spell_item_pet_healing"),
            (17_512, "spell_item_piccolo_of_the_flaming_fire"),
            (45_043, "spell_item_power_circle"),
            (8_213, "spell_item_savory_deviate_delight"),
            (48_129, "spell_item_scroll_of_recall"),
            (60_320, "spell_item_scroll_of_recall"),
            (60_321, "spell_item_scroll_of_recall"),
            (23_442, "spell_item_dimensional_ripper_everlook"),
            (36_941, "spell_item_ultrasafe_transporter"),
            (36_890, "spell_item_dimensional_ripper_area52"),
            (71_168, "spell_item_unsated_craving"),
            (71_169, "spell_item_shadows_fate"),
            (71_903, "spell_item_shadowmourne"),
            (71_905, "spell_item_shadowmourne_soul_fragment"),
            (14_537, "spell_item_six_demon_bag"),
            (59_906, "spell_item_swift_hand_justice_dummy"),
            (28_862, "spell_item_the_eye_of_diminution"),
            (59_640, "spell_item_underbelly_elixir"),
            (126_755, "spell_item_wormhole_pandaria"),
            (47_776, "spell_item_worn_troll_dice"),
        ]);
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
        caster: UnitScriptSnapshotLikeCpp,
        target: Option<UnitScriptSnapshotLikeCpp>,
    ) -> (Vec<ScriptActionLikeCpp>, SpellCastScriptStateLikeCpp, bool) {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx = SpellScriptCtxLikeCpp::new(spell_id, caster, target, &mut st);
        self.spell(hook, &mut ctx);
        let actions = ctx.actions;
        let prevented = ctx.prevent_default_effect;
        (actions, st, prevented)
    }
}

fn player_snap(low: i64, health: u64, max_health: u64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    snap.is_player = true;
    snap.is_alive = health > 0;
    snap.health = health;
    snap.max_health = max_health;
    snap.power_type = PowerType::Mana as u8;
    snap.power = 10_000;
    snap.max_power = 10_000;
    snap.level = 80;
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
    snap.is_alive = health > 0;
    snap.health = health;
    snap.max_health = max_health;
    snap.level = 80;
    snap
}

fn self_aura(spell_id: u32, owner: &UnitScriptSnapshotLikeCpp) -> AuraScriptCtxLikeCpp {
    AuraScriptCtxLikeCpp::new(spell_id, 0, owner.guid, owner.clone())
}

fn single_cast(actions: &[ScriptActionLikeCpp]) -> Option<(ObjectGuid, ObjectGuid, u32)> {
    match actions {
        [
            ScriptActionLikeCpp::CastSpell {
                caster,
                target,
                spell_id,
                ..
            },
        ] => Some((*caster, *target, *spell_id)),
        _ => None,
    }
}

fn single_remove(actions: &[ScriptActionLikeCpp]) -> Option<(ObjectGuid, u32)> {
    match actions {
        [
            ScriptActionLikeCpp::RemoveAura {
                target, spell_id, ..
            },
        ] => Some((*target, *spell_id)),
        _ => None,
    }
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
fn item_b_registers_all_38_exact_script_names_kinds_and_args() {
    let h = Harness::new();
    assert_eq!(SCRIPT_NAMES_B.len(), 38);
    assert_eq!(h.reg.len(), 38);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_B {
        assert!(seen.insert(name), "duplicate Item B ScriptName: {name}");
        assert!(h.reg.contains(name), "missing Item B ScriptName: {name}");
    }
    assert!(!h.reg.contains("spell_item_fate_rune_of_unsurpassed_vigor"));
    assert!(!h.reg.contains("spell_item_red_rider_air_rifle"));

    let aura_names: HashSet<&str> = [
        "spell_item_frozen_shadoweave",
        "spell_item_harm_prevention_belt",
        "spell_item_crystal_spire_of_karabor",
        "spell_item_mark_of_conquest",
        "spell_item_necrotic_touch",
        "spell_item_pendant_of_the_violet_eye",
        "spell_item_persistent_shield",
        "spell_item_pet_healing",
        "spell_item_power_circle",
        "spell_item_unsated_craving",
        "spell_item_shadows_fate",
        "spell_item_shadowmourne",
        "spell_item_shadowmourne_soul_fragment",
        "spell_item_swift_hand_justice_dummy",
        "spell_item_the_eye_of_diminution",
    ]
    .into_iter()
    .collect();
    for &name in SCRIPT_NAMES_B {
        let (_, binding) = h.reg.get(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(binding.has_aura(), aura_names.contains(name), "{name}");
        assert_eq!(binding.has_spell(), !aura_names.contains(name), "{name}");
    }
    for (name, text_id) in [
        ("spell_item_great_feast", 31_843),
        ("spell_item_fish_feast", 31_844),
        ("spell_item_gigantic_feast", 31_846),
        ("spell_item_small_feast", 31_845),
        ("spell_item_bountiful_feast", 35_153),
    ] {
        let (_, binding) = h.reg.get(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(binding.args, ScriptArgsLikeCpp::U32(text_id));
    }
}

#[test]
fn feasts_and_flask_of_the_north() {
    let h = Harness::new();
    let p = player_snap(19_201, 20_000, 20_000);
    for (spell_id, text_id) in [
        (57_301, 31_843_i32),
        (57_426, 31_844),
        (58_465, 31_846),
        (58_474, 31_845),
        (66_476, 35_153),
    ] {
        let (_, st, _) = h.cast(Sh::EffectHit, spell_id, p.clone(), None);
        assert_eq!(
            (st.i32_slots[0], st.guid_slot, st.flag_bits),
            (text_id, Some(p.guid), 1)
        );
    }
    let mut wrong_st = SpellCastScriptStateLikeCpp::default();
    let mut wrong = SpellScriptCtxLikeCpp::new(57_301, p.clone(), None, &mut wrong_st);
    wrong.effect_index = 1;
    h.spell(Sh::EffectHit, &mut wrong);
    assert_eq!(wrong.state.flag_bits, 0);

    for (class, allowed) in [
        (Class::Mage, &[67_016_u32][..]),
        (Class::Warrior, &[67_018][..]),
        (Class::Rogue, &[67_017][..]),
        (Class::Paladin, &[67_016, 67_018][..]),
        (Class::Shaman, &[67_016, 67_017][..]),
    ] {
        let mut caster = p.clone();
        caster.class_id = class as u8;
        let (acts, _, _) = h.cast(Sh::EffectHit, 67_019, caster, None);
        assert!(allowed.contains(&single_cast(&acts).expect("flask").2));
    }
    let mut unknown = p;
    unknown.class_id = Class::Monk as u8;
    assert!(h.cast(Sh::EffectHit, 67_019, unknown, None).0.is_empty());
}

#[test]
fn shadoweave_death_ray_belt_hourglass_and_karabor() {
    let h = Harness::new();
    let p = player_snap(19_202, 20_000, 20_000);
    let mob = creature_snap(1_234, 1, 10_000, 10_000);

    let mut fs = self_aura(39_372, &p);
    fs.proc_damage = 1_500;
    fs.amount = 2;
    h.aura(Ah::OnEffectProc, &mut fs);
    assert!(fs.prevent_default_action);
    assert_cast(&fs.actions[0], 39_373, Some(30));

    let mut fs_zero = self_aura(39_372, &p);
    h.aura(Ah::OnEffectProc, &mut fs_zero);
    assert!(fs_zero.prevent_default_action && fs_zero.actions.is_empty());

    let (mut hit_target, mut hit_self) = (false, false);
    for _ in 0..160 {
        let (acts, _, _) = h.cast(Sh::EffectHitTarget, 13_280, p.clone(), Some(mob.clone()));
        match single_cast(&acts) {
            Some((_, tgt, 13_279)) if tgt == mob.guid => hit_target = true,
            Some((_, tgt, 13_493)) if tgt == p.guid => hit_self = true,
            other => panic!("unexpected death ray cast: {other:?}"),
        }
    }
    assert!(hit_target && hit_self);
    assert!(
        h.cast(Sh::EffectHitTarget, 13_280, p.clone(), None)
            .0
            .is_empty()
    );

    let mut belt = self_aura(13_234, &p);
    h.aura(Ah::OnProc, &mut belt);
    assert!(!belt.prevent_default_action);
    assert_cast(&belt.actions[0], 13_235, None);

    let (hs_acts, _, _) = h.cast(Sh::EffectHit, 23_645, p.clone(), None);
    assert_eq!(single_remove(&hs_acts), Some((p.guid, 23_170)));

    let mut karabor = self_aura(40_971, &p);
    karabor.target = Some(player_snap(19_203, 7_000, 10_000));
    karabor.proc_heal = 2_000;
    h.aura(Ah::DoCheckProc, &mut karabor);
    assert!(karabor.allow_proc);

    let mut karabor_hi = self_aura(40_971, &p);
    karabor_hi.target = Some(player_snap(19_204, 7_500, 10_000));
    karabor_hi.proc_heal = 2_000;
    h.aura(Ah::DoCheckProc, &mut karabor_hi);
    assert!(!karabor_hi.allow_proc);

    let mut karabor_zero = self_aura(40_971, &p);
    karabor_zero.target = Some(mob);
    h.aura(Ah::DoCheckProc, &mut karabor_zero);
    assert!(!karabor_zero.allow_proc);
}

#[test]
fn wish_conquest_mercurial_mingo_necrotic_net_noggenfogger() {
    let h = Harness::new();
    let p = player_snap(19_205, 20_000, 20_000);
    let mob = creature_snap(2_222, 1, 10_000, 10_000);

    let (wish, _, _) = h.cast(Sh::EffectHit, 33_060, p.clone(), None);
    assert!(
        [33_053, 33_057, 33_059, 33_062, 33_064].contains(&single_cast(&wish).expect("wish").2)
    );
    assert!(
        h.cast(Sh::EffectHit, 33_060, mob.clone(), None)
            .0
            .is_empty()
    );

    let mut moc = self_aura(33_510, &p);
    moc.proc_type_mask = 0x0000_0100;
    h.aura(Ah::OnEffectProc, &mut moc);
    assert!(moc.prevent_default_action);
    assert_cast(&moc.actions[0], 39_599, None);

    let mut moc_melee = self_aura(33_510, &p);
    moc_melee.proc_type_mask = 0x0000_0004;
    h.aura(Ah::OnEffectProc, &mut moc_melee);
    assert!(!moc_melee.prevent_default_action && moc_melee.actions.is_empty());

    let (ms, _, _) = h.cast(Sh::EffectHitTarget, 26_465, p.clone(), Some(p.clone()));
    assert_eq!(
        ms,
        vec![ScriptActionLikeCpp::ModAuraStack {
            target: p.guid,
            spell_id: 26_464,
            caster_filter: None,
            delta: -1,
        }]
    );

    let (mf, _, _) = h.cast(Sh::EffectHit, 40_802, p.clone(), None);
    let mf_id = single_cast(&mf).expect("fortune").2;
    assert!(
        (40_804..=40_809).contains(&mf_id)
            || mf_id == 40_908
            || (40_910..=40_916).contains(&mf_id)
            || (40_918..=40_923).contains(&mf_id)
    );

    let mut nt = self_aura(71_875, &p);
    nt.target = Some(mob.clone());
    h.aura(Ah::DoCheckProc, &mut nt);
    assert!(nt.allow_proc);
    nt.proc_damage = 4_000;
    nt.amount = 10;
    h.aura(Ah::OnEffectProc, &mut nt);
    assert!(nt.prevent_default_action);
    assert_cast(&nt.actions[0], 71_879, Some(400));

    let mut nt_dead = self_aura(71_875, &p);
    nt_dead.target = Some(creature_snap(2_222, 2, 0, 10_000));
    h.aura(Ah::DoCheckProc, &mut nt_dead);
    assert!(!nt_dead.allow_proc);

    let (net, _, _) = h.cast(Sh::EffectHitTarget, 13_120, p.clone(), Some(mob.clone()));
    let (_, net_tgt, net_id) = single_cast(&net).expect("net");
    assert_eq!(net_tgt, mob.guid);
    assert!([16_566, 13_119, 13_099].contains(&net_id));

    let (nog, _, _) = h.cast(Sh::EffectHit, 16_589, p, None);
    assert!([16_595, 16_593, 16_591].contains(&single_cast(&nog).expect("nog").2));
    assert!(h.cast(Sh::EffectHit, 16_589, mob, None).0.is_empty());
}

#[test]
fn pendant_and_persistent_shield() {
    let h = Harness::new();
    let p = player_snap(19_210, 20_000, 20_000);
    let mut ally = player_snap(19_211, 20_000, 20_000);

    let mut pend_no_spell = self_aura(29_601, &p);
    h.aura(Ah::DoCheckProc, &mut pend_no_spell);
    assert!(!pend_no_spell.allow_proc);

    with_aura_script_state_mut_like_cpp(p.guid, 29_601, p.guid, |st| {
        st.i32_slots[0] = i32::from(PowerType::Mana as u8);
        st.i32_slots[1] = 250;
        st.flag_bits = 1;
    });
    let mut pend_ok = self_aura(29_601, &p);
    pend_ok.proc_spell_id = 2_060;
    h.aura(Ah::DoCheckProc, &mut pend_ok);
    assert!(pend_ok.allow_proc);

    with_aura_script_state_mut_like_cpp(p.guid, 29_601, p.guid, |st| st.i32_slots[1] = 0);
    let mut pend_free = self_aura(29_601, &p);
    pend_free.proc_spell_id = 2_060;
    h.aura(Ah::DoCheckProc, &mut pend_free);
    assert!(!pend_free.allow_proc);
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);

    let mut ps_zero = self_aura(26_467, &p);
    h.aura(Ah::DoCheckProc, &mut ps_zero);
    assert!(!ps_zero.allow_proc);

    let mut ps1 = self_aura(26_467, &p);
    ps1.target = Some(ally.clone());
    ps1.proc_heal = 2_000;
    h.aura(Ah::DoCheckProc, &mut ps1);
    assert!(ps1.allow_proc);
    h.aura(Ah::OnEffectProc, &mut ps1);
    assert_cast(&ps1.actions[0], 26_470, Some(300));

    ally.active_aura_spell_ids.push(26_470);
    let mut ps_weak = self_aura(26_467, &p);
    ps_weak.target = Some(ally.clone());
    ps_weak.proc_heal = 1_000;
    h.aura(Ah::OnEffectProc, &mut ps_weak);
    assert!(ps_weak.actions.is_empty());

    let mut ps_strong = self_aura(26_467, &p);
    ps_strong.target = Some(ally.clone());
    ps_strong.proc_heal = 3_000;
    h.aura(Ah::OnEffectProc, &mut ps_strong);
    assert_cast(&ps_strong.actions[0], 26_470, Some(450));
    cleanup_all_aura_states_for_unit_like_cpp(ally.guid);
}

#[test]
fn pet_healing_piccolo_and_power_circle() {
    let h = Harness::new();
    let p = player_snap(19_212, 20_000, 20_000);
    let ally = player_snap(19_213, 20_000, 20_000);
    let mob = creature_snap(3_333, 1, 10_000, 10_000);

    let mut ph = self_aura(37_381, &p);
    ph.proc_damage = 2_000;
    ph.amount = 15;
    h.aura(Ah::OnEffectProc, &mut ph);
    assert!(ph.prevent_default_action);
    assert_cast(&ph.actions[0], 37_382, Some(300));

    let (_, pic_st, pic_prev) = h.cast(Sh::EffectHitTarget, 17_512, p.clone(), Some(ally.clone()));
    assert!(pic_prev && pic_st.i32_slots[0] == 10 && pic_st.guid_slot == Some(ally.guid));
    assert_eq!(pic_st.flag_bits, 1);

    let (_, mob_st, mob_prev) = h.cast(Sh::EffectHitTarget, 17_512, p.clone(), Some(mob));
    assert!(mob_prev && mob_st.flag_bits == 0);

    let mut pc_ok = self_aura(45_043, &p);
    pc_ok.target = Some(p.clone());
    h.aura(Ah::DoCheckAreaTarget, &mut pc_ok);
    assert!(pc_ok.allow_proc && !pc_ok.prevent_default_action);

    let mut pc_other = self_aura(45_043, &p);
    pc_other.target = Some(ally);
    h.aura(Ah::DoCheckAreaTarget, &mut pc_other);
    assert!(!pc_other.allow_proc && pc_other.prevent_default_action);

    let mut pc_apply = self_aura(45_043, &p);
    pc_apply.duration_ms = 12_000;
    h.aura(Ah::AfterEffectApply, &mut pc_apply);
    assert_cast(&pc_apply.actions[0], 45_044, None);
    assert_eq!(
        pc_apply.actions[1],
        ScriptActionLikeCpp::SetAuraDuration {
            target: p.guid,
            spell_id: 45_044,
            caster_filter: None,
            duration_ms: 12_000,
            refresh_max: false,
        }
    );

    let mut pc_rem = self_aura(45_043, &p);
    h.aura(Ah::AfterEffectRemove, &mut pc_rem);
    assert_eq!(single_remove(&pc_rem.actions), Some((p.guid, 45_044)));
}

#[test]
fn savory_recall_and_transporters() {
    let h = Harness::new();
    let mut alliance = player_snap(19_220, 20_000, 20_000);
    alliance.team_is_horde = false;
    let mut horde = player_snap(19_221, 20_000, 20_000);
    horde.team_is_horde = true;

    let (male, _, _) = h.cast(Sh::EffectHit, 8_213, alliance.clone(), None);
    assert!([8_219, 8_221].contains(&single_cast(&male).expect("male").2));
    let mut fem_st = SpellCastScriptStateLikeCpp::default();
    fem_st.flag_bits = 1;
    let mut fem = SpellScriptCtxLikeCpp::new(8_213, alliance.clone(), None, &mut fem_st);
    h.spell(Sh::EffectHit, &mut fem);
    assert!([8_220, 8_222].contains(&single_cast(&fem.actions).expect("female").2));

    let mut lvl40 = alliance.clone();
    lvl40.level = 40;
    let (safe, _, safe_prev) = h.cast(Sh::EffectHitTarget, 48_129, lvl40, None);
    assert!(!safe_prev && safe.is_empty());

    let (alliance_fail, _, alliance_prevented) =
        h.cast(Sh::EffectHitTarget, 48_129, alliance.clone(), None);
    assert!(alliance_prevented);
    assert_cast(&alliance_fail[0], 60_444, None);
    assert!(
        (60_323..=60_330).contains(&single_cast(&alliance_fail[1..]).expect("alliance fail").2)
    );

    let (horde_fail, _, horde_prevented) = h.cast(Sh::EffectHitTarget, 60_320, horde.clone(), None);
    assert!(horde_prevented);
    assert_cast(&horde_fail[0], 60_444, None);
    assert!((60_328..=60_335).contains(&single_cast(&horde_fail[1..]).expect("horde fail").2));
    let (ok80, _, ok80_prev) = h.cast(Sh::EffectHitTarget, 60_321, horde.clone(), None);
    assert!(!ok80_prev && ok80.is_empty());

    let (mut ev_hits, mut tosh_hits, mut area_hits) = (0_u32, 0_u32, 0_u32);
    for _ in 0..160 {
        if let Some((_, _, id)) = single_cast(
            &h.cast(Sh::EffectHitTarget, 23_442, alliance.clone(), None)
                .0,
        ) {
            assert!([23_445, 23_449].contains(&id));
            ev_hits += 1;
        }
        if let Some((_, _, id)) = single_cast(
            &h.cast(Sh::EffectHitTarget, 36_941, alliance.clone(), None)
                .0,
        ) {
            assert!([36_893, 36_895, 36_900, 36_901, 36_897, 36_940, 23_445].contains(&id));
            tosh_hits += 1;
        }
        if let Some((_, _, id)) =
            single_cast(&h.cast(Sh::EffectHitTarget, 36_890, horde.clone(), None).0)
        {
            assert!([36_895, 36_900, 36_901, 36_899].contains(&id));
            area_hits += 1;
        }
    }
    assert!(ev_hits > 0 && tosh_hits > 0 && area_hits > 0);
}

#[test]
fn unsated_craving_and_shadows_fate() {
    let h = Harness::new();
    let p = player_snap(19_230, 30_000, 30_000);
    let mob = creature_snap(36_626, 1, 100_000, 100_000);
    let sindragosa = creature_snap(36_853, 2, 100_000, 100_000);

    let mut uc_ok = self_aura(71_168, &p);
    uc_ok.target = Some(mob.clone());
    h.aura(Ah::DoCheckProc, &mut uc_ok);
    assert!(uc_ok.allow_proc);

    let mut uc_player = self_aura(71_168, &p);
    uc_player.target = Some(p.clone());
    h.aura(Ah::DoCheckProc, &mut uc_player);
    assert!(!uc_player.allow_proc);

    with_aura_script_state_mut_like_cpp(p.guid, 71_168, p.guid, |st| st.flag_bits = 1 << 1);
    let mut uc_summon = self_aura(71_168, &p);
    uc_summon.target = Some(mob.clone());
    h.aura(Ah::DoCheckProc, &mut uc_summon);
    assert!(!uc_summon.allow_proc);

    let mut uc_sindra = self_aura(71_168, &p);
    uc_sindra.target = Some(sindragosa);
    h.aura(Ah::DoCheckProc, &mut uc_sindra);
    assert!(uc_sindra.allow_proc);
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);

    let mut sf = AuraScriptCtxLikeCpp::new(71_169, 0, p.guid, mob.clone());
    h.aura(Ah::OnProc, &mut sf);
    assert!(sf.prevent_default_action);
    assert_eq!(single_cast(&sf.actions), Some((mob.guid, p.guid, 71_203)));
}

#[test]
fn shadowmourne_and_soul_fragment() {
    let h = Harness::new();
    let mut p = player_snap(19_231, 30_000, 30_000);
    let mob = creature_snap(36_626, 3, 100_000, 100_000);

    let mut sm = self_aura(71_903, &p);
    sm.target = Some(mob.clone());
    h.aura(Ah::DoCheckProc, &mut sm);
    assert!(sm.allow_proc);
    h.aura(Ah::OnEffectProc, &mut sm);
    assert_eq!(single_cast(&sm.actions), Some((p.guid, p.guid, 71_905)));

    p.active_aura_stacks.push((71_905, 9));
    let mut sm_10 = self_aura(71_903, &p);
    sm_10.target = Some(mob.clone());
    h.aura(Ah::OnEffectProc, &mut sm_10);
    assert_eq!(sm_10.actions.len(), 3);
    assert_cast(&sm_10.actions[0], 71_905, None);
    assert_eq!(
        single_cast(&sm_10.actions[1..2]),
        Some((p.guid, mob.guid, 71_904))
    );
    assert_eq!(single_remove(&sm_10.actions[2..3]), Some((p.guid, 71_905)));

    let mut sm_buffed = p.clone();
    sm_buffed.active_aura_spell_ids.push(73_422);
    let mut sm_block = self_aura(71_903, &sm_buffed);
    sm_block.target = Some(mob);
    h.aura(Ah::DoCheckProc, &mut sm_block);
    assert!(!sm_block.allow_proc);

    let mut sm_rem = self_aura(71_903, &p);
    h.aura(Ah::AfterEffectRemove, &mut sm_rem);
    assert_eq!(single_remove(&sm_rem.actions), Some((p.guid, 71_905)));

    for (stacks, expected_len) in [(1_u8, 1_usize), (6, 2), (10, 2), (4, 0)] {
        let mut frag = self_aura(71_905, &p);
        frag.stack_amount = stacks;
        h.aura(Ah::AfterEffectApply, &mut frag);
        assert_eq!(frag.actions.len(), expected_len);
    }
    let mut frag_rem = self_aura(71_905, &p);
    h.aura(Ah::AfterEffectRemove, &mut frag_rem);
    assert_eq!(frag_rem.actions.len(), 2);
}

#[test]
fn six_demon_bag_swift_hand_eye_underbelly_wormhole_and_dice() {
    let h = Harness::new();
    let p = player_snap(19_240, 25_000, 25_000);
    let mob = creature_snap(4_444, 1, 10_000, 10_000);
    let item_guid = ObjectGuid::create_item(1, 77_340);

    for _ in 0..128 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut sdb = SpellScriptCtxLikeCpp::new(14_537, p.clone(), Some(mob.clone()), &mut st);
        sdb.cast_item_guid = Some(item_guid);
        h.spell(Sh::EffectHitTarget, &mut sdb);
        let (_, tgt, id) = single_cast(&sdb.actions).expect("six demon bag");
        assert!([11_538, 14_621, 14_642, 15_662, 21_179, 25_189].contains(&id));
        if id == 14_642 {
            assert_eq!(tgt, p.guid);
        } else if id != 14_621 {
            assert_eq!(tgt, mob.guid);
        }
        assert!(matches!(
            sdb.actions[0],
            ScriptActionLikeCpp::CastSpell { cast_item_guid, .. } if cast_item_guid == Some(item_guid)
        ));
    }

    let mut shj = self_aura(59_906, &p);
    shj.amount = 2;
    h.aura(Ah::OnEffectProc, &mut shj);
    assert!(shj.prevent_default_action);
    assert_cast(&shj.actions[0], 59_913, Some(500));

    let mut eye_high = self_aura(28_862, &p);
    eye_high.amount = -35;
    h.aura(Ah::DoEffectCalcAmount, &mut eye_high);
    assert_eq!(eye_high.amount, -15);

    let mut cap_player = p.clone();
    cap_player.level = 60;
    let mut eye_at_cap = self_aura(28_862, &cap_player);
    eye_at_cap.amount = -35;
    h.aura(Ah::DoEffectCalcAmount, &mut eye_at_cap);
    assert_eq!(eye_at_cap.amount, -35);

    let (ub, _, _) = h.cast(Sh::EffectHit, 59_640, p.clone(), None);
    assert!([59_645, 59_831, 59_843].contains(&single_cast(&ub).expect("underbelly").2));

    let (wh, _, wh_prev) = h.cast(Sh::EffectHitTarget, 126_755, p.clone(), Some(p.clone()));
    assert!(wh_prev && (126_756..=126_764).contains(&single_cast(&wh).expect("wormhole").2));

    let (_, dice_st, _) = h.cast(Sh::EffectHitTarget, 47_776, p, Some(mob.clone()));
    assert_eq!(
        (dice_st.i32_slots[0], dice_st.guid_slot, dice_st.flag_bits),
        (26_152, Some(mob.guid), 1)
    );
    assert!((1..=6).contains(&dice_st.i32_slots[1]) && (1..=6).contains(&dice_st.i32_slots[2]));
    assert_eq!(
        h.cast(Sh::EffectHitTarget, 47_776, mob, None).1.flag_bits,
        0
    );
}
