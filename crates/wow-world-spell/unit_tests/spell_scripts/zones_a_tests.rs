// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `33` Shard-A Zone `SpellScript` + `AuraScript`
//! registrations (`19` Eastern Kingdoms + `14` Kalimdor).

use std::collections::HashSet;

use wow_constants::{Class, SpellCastResult};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::{
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};

use crate::spell_scripts::zones::{SCRIPT_NAMES_A, register_a};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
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
            (27_686, "spell_razelikh_teleport_group"),
            (70_046, "spell_a_trip_to_ironforge_quest_complete"),
            (70_047, "spell_follow_that_gyrocopter_quest_start"),
            (76_143, "spell_low_health"),
            (17_271, "spell_eastern_plaguelands_test_fetid_skull"),
            (228_928, "spell_stealth_vanessa_human_heritage"),
            (84_238, "spell_silverpine_magical_chains_hauler"),
            (83_173, "spell_silverpine_raise_forsaken_83173"),
            (
                83_149,
                "spell_silverpine_forsaken_trooper_masterscript_high_command",
            ),
            (80_365, "spell_silverpine_flurry_of_claws"),
            (83_840, "spell_silverpine_despawn_all_summons_steel_thunder"),
            (83_838, "spell_silverpine_pick_up_orc_crate"),
            (
                83_902,
                "spell_silverpine_release_diseased_mutant_bush_chicken",
            ),
            (83_919, "spell_silverpine_free_webbed_victim_random"),
            (83_979, "spell_silverpine_bond_of_the_valkyr"),
            (83_990, "spell_silverpine_notify_agatha"),
            (
                83_997,
                "spell_silverpine_forsaken_trooper_masterscript_fenris_isle",
            ),
            (84_053, "spell_silverpine_summon_fenris_keep_actors"),
            (8_856, "spell_undercity_bending_shinbone"),
            (20_783, "spell_destroy_karangs_banner"),
            (29_528, "spell_inoculate_nestlewood"),
            (29_866, "spell_azuremyst_isle_cast_fishing_net"),
            (30_950, "spell_free_webbed"),
            (31_009, "spell_free_webbed_on_quest"),
            (17_009, "spell_voodoo"),
            (42_489, "spell_ooze_zap"),
            (42_485, "spell_ooze_zap_channel_end"),
            (42_492, "spell_energize_aoe"),
            (42_287, "spell_dustwallow_marsh_salvage_wreckage"),
            (88_254, "spell_swipe_honey"),
            (94_064, "spell_beesbees"),
            (88_665, "spell_ruumbos_silly_dance"),
            (24_745, "spell_silithus_summon_cultist_periodic"),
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

fn player_snap(low: i64, map_id: u16) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), map_id);
    snap.is_player = true;
    snap.class_id = Class::Warrior as u8;
    snap.level = 80;
    snap.health = 20_000;
    snap.max_health = 20_000;
    snap
}

fn creature_snap(entry: u32, counter: i64, map_id: u16) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, map_id, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, map_id);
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
fn zones_a_registers_all_33_exact_script_names_kinds_and_no_duplicates() {
    let h = Harness::new();
    assert_eq!(SCRIPT_NAMES_A.len(), 33);
    assert_eq!(h.reg.len(), 33);

    let mut seen = HashSet::new();
    let (mut spells, mut auras, mut pairs) = (0usize, 0usize, 0usize);
    for &name in SCRIPT_NAMES_A {
        assert!(seen.insert(name), "duplicate Zones-A ScriptName: {name}");
        let (_, binding) = h
            .reg
            .get(name)
            .unwrap_or_else(|| panic!("missing Zones-A ScriptName: {name}"));
        assert_eq!(binding.args, ScriptArgsLikeCpp::None);
        spells += usize::from(binding.has_spell());
        auras += usize::from(binding.has_aura());
        pairs += usize::from(binding.has_spell() && binding.has_aura());
    }
    assert_eq!((spells, auras, pairs), (26, 7, 0));
}

#[test]
fn ek_blasted_lands_and_coldridge_valley_scripts() {
    let h = Harness::new();
    let p1 = player_snap(30_001, 0);
    let p2 = player_snap(30_002, 0);
    let npc = creature_snap(37_081, 30_001, 0);

    // `spell_razelikh_teleport_group`: solo vs party vs non-player vs dead member.
    assert!(
        h.cast(Sh::EffectHitTarget, 27_686, &npc, Some(&npc))
            .is_empty()
    );
    let solo = h.cast(Sh::EffectHitTarget, 27_686, &npc, Some(&p1));
    assert_cast(&solo[0], 12_885, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut st_party = SpellCastScriptStateLikeCpp::default();
    let mut party =
        SpellScriptCtxLikeCpp::new(27_686, npc.clone(), Some(p1.clone()), &mut st_party);
    party.target_list = vec![p1.guid, p2.guid, npc.guid];
    h.run_spell(Sh::EffectHitTarget, &mut party);
    assert_eq!(party.actions.len(), 2);
    assert_cast(&party.actions[0], 13_142, TRIGGERED_FULL_MASK_LIKE_CPP);
    assert_cast(&party.actions[1], 13_142, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut dead_p1 = p1.clone();
    dead_p1.is_alive = false;
    let mut st_dead = SpellCastScriptStateLikeCpp::default();
    st_dead.flag_bits = 1;
    let mut dead_ctx = SpellScriptCtxLikeCpp::new(27_686, npc.clone(), Some(dead_p1), &mut st_dead);
    h.run_spell(Sh::EffectHitTarget, &mut dead_ctx);
    assert!(dead_ctx.actions.is_empty());

    // `spell_a_trip_to_ironforge_quest_complete` (EFFECT_0) & `spell_follow_that_gyrocopter_quest_start` (EFFECT_1).
    let mut st_trip = SpellCastScriptStateLikeCpp::default();
    let mut trip = SpellScriptCtxLikeCpp::new(70_046, npc.clone(), Some(p1.clone()), &mut st_trip);
    trip.effect_value = 70_048;
    h.run_spell(Sh::EffectHitTarget, &mut trip);
    assert!(trip.prevent_default_effect);
    assert_cast(&trip.actions[0], 70_048, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut st_gyro0 = SpellCastScriptStateLikeCpp::default();
    let mut gyro0 =
        SpellScriptCtxLikeCpp::new(70_047, npc.clone(), Some(p1.clone()), &mut st_gyro0);
    gyro0.effect_value = 70_049;
    h.run_spell(Sh::EffectHitTarget, &mut gyro0);
    assert!(!gyro0.prevent_default_effect && gyro0.actions.is_empty());

    let mut st_gyro1 = SpellCastScriptStateLikeCpp::default();
    let mut gyro1 =
        SpellScriptCtxLikeCpp::new(70_047, npc.clone(), Some(p1.clone()), &mut st_gyro1);
    gyro1.effect_index = 1;
    gyro1.effect_value = 70_049;
    h.run_spell(Sh::EffectHitTarget, &mut gyro1);
    assert!(gyro1.prevent_default_effect);
    assert_cast(&gyro1.actions[0], 70_049, TRIGGERED_FULL_MASK_LIKE_CPP);

    // `spell_low_health`: creature drops to 10% HP; player ignored.
    assert!(
        h.cast(Sh::EffectHitTarget, 76_143, &npc, Some(&p1))
            .is_empty()
    );
    let mut st_low = SpellCastScriptStateLikeCpp::default();
    let mut low = SpellScriptCtxLikeCpp::new(76_143, npc.clone(), Some(npc), &mut st_low);
    h.run_spell(Sh::EffectHitTarget, &mut low);
    assert_eq!(low.state.u64_slots[0], 1_000);
    assert!(matches!(
        low.actions.as_slice(),
        [ScriptActionLikeCpp::ModifyHealth { delta: -9_000, .. }]
    ));
}

#[test]
fn ek_epl_elwynn_and_undercity_scripts() {
    let h = Harness::new();
    let p1 = player_snap(30_005, 0);
    let npc = creature_snap(198_883, 30_005, 0);

    // `spell_eastern_plaguelands_test_fetid_skull`: 50/50 with ignore power/reagent cost flag.
    let skull = h.cast(Sh::EffectHit, 17_271, &p1, None);
    assert!(matches!(
        skull.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 17_269 | 17_270,
            triggered_flags,
            ..
        }] if *triggered_flags == TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP
    ));

    // `spell_stealth_vanessa_human_heritage`: EFFECT_1 display toggle.
    let mut vanessa_e0 = AuraScriptCtxLikeCpp::new(228_928, 0, npc.guid, npc.clone());
    h.run_aura(Ah::AfterEffectApply, &mut vanessa_e0);
    assert_eq!(vanessa_e0.amount, 0);

    let mut vanessa_in = AuraScriptCtxLikeCpp::new(228_928, 1, npc.guid, npc.clone());
    h.run_aura(Ah::AfterEffectApply, &mut vanessa_in);
    assert_eq!(vanessa_in.amount, 71_887);
    assert!(get_aura_script_state_like_cpp(npc.guid, 228_928, npc.guid).is_some());

    let mut vanessa_out = AuraScriptCtxLikeCpp::new(228_928, 1, npc.guid, npc.clone());
    h.run_aura(Ah::AfterEffectRemove, &mut vanessa_out);
    assert_eq!(vanessa_out.amount, 110_980);
    assert!(get_aura_script_state_like_cpp(npc.guid, 228_928, npc.guid).is_none());

    // `spell_undercity_bending_shinbone`: 20% 8854 / 80% 8855 triggered.
    let bone = h.cast(Sh::EffectHit, 8_856, &p1, None);
    assert!(matches!(
        bone.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 8_854 | 8_855,
            triggered_flags,
            ..
        }] if *triggered_flags == TRIGGERED_FULL_MASK_LIKE_CPP
    ));
}

#[test]
fn silverpine_hauler_raise_masterscripts_flurry_and_crates() {
    let h = Harness::new();
    let player = player_snap(30_010, 0);
    let npc = creature_snap(44_592, 30_010, 0);
    let pup = creature_snap(44_914, 30_011, 0);

    // `spell_silverpine_magical_chains_hauler`: casts right (83467) then left (83464).
    let mut chains = AuraScriptCtxLikeCpp::new(84_238, 0, npc.guid, npc.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut chains);
    assert_eq!(chains.actions.len(), 2);
    assert_cast(&chains.actions[0], 83_467, TRIGGERED_FULL_MASK_LIKE_CPP);
    assert_cast(&chains.actions[1], 83_464, TRIGGERED_FULL_MASK_LIKE_CPP);

    // `spell_silverpine_raise_forsaken_83173`: creature-only actions 1 and 2.
    let mut raise_p = AuraScriptCtxLikeCpp::new(83_173, 0, player.guid, player.clone());
    h.run_aura(Ah::OnEffectApply, &mut raise_p);
    assert_eq!(raise_p.amount, 0);

    let mut raise_in = AuraScriptCtxLikeCpp::new(83_173, 0, npc.guid, npc.clone());
    h.run_aura(Ah::OnEffectApply, &mut raise_in);
    assert_eq!(raise_in.amount, 1);
    let mut raise_out = AuraScriptCtxLikeCpp::new(83_173, 0, npc.guid, npc.clone());
    h.run_aura(Ah::OnEffectRemove, &mut raise_out);
    assert_eq!(raise_out.amount, 2);
    cleanup_all_aura_states_for_unit_like_cpp(npc.guid);

    // `spell_silverpine_forsaken_trooper_masterscript_high_command`: exact swapped 33980/33979 mapping.
    for (display_id, expected_spell) in [
        (33_978, 83_150),
        (33_980, 83_163),
        (33_979, 83_164),
        (33_985, 83_168),
        (0, 83_150),
    ] {
        let mut st_hc = SpellCastScriptStateLikeCpp::default();
        st_hc.i32_slots[0] = display_id;
        let mut hc = SpellScriptCtxLikeCpp::new(83_149, npc.clone(), None, &mut st_hc);
        h.run_spell(Sh::EffectHitTarget, &mut hc);
        assert_remove(&hc.actions[0], 80_636);
        assert_cast(&hc.actions[1], expected_spell, TRIGGERED_FULL_MASK_LIKE_CPP);
    }

    // `spell_silverpine_flurry_of_claws`: periodic trigger cast (skips when amount == 0).
    let mut flurry_empty = AuraScriptCtxLikeCpp::new(80_365, 0, npc.guid, npc.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut flurry_empty);
    assert!(flurry_empty.actions.is_empty());

    let mut flurry = AuraScriptCtxLikeCpp::new(80_365, 0, npc.guid, npc);
    flurry.amount = 80_366;
    h.run_aura(Ah::OnEffectPeriodic, &mut flurry);
    assert_cast(&flurry.actions[0], 80_366, TRIGGERED_FULL_MASK_LIKE_CPP);

    // `spell_silverpine_despawn_all_summons_steel_thunder`: only owner's summon despawns in 3000ms.
    let mut st_desp_bad = SpellCastScriptStateLikeCpp::default();
    let mut desp_bad =
        SpellScriptCtxLikeCpp::new(83_840, player.clone(), Some(pup.clone()), &mut st_desp_bad);
    h.run_spell(Sh::EffectHitTarget, &mut desp_bad);
    assert_eq!(desp_bad.state.flag_bits, 0);

    let mut owner = player.clone();
    owner.pet_guid = Some(pup.guid);
    let mut st_desp_ok = SpellCastScriptStateLikeCpp::default();
    let mut desp_ok = SpellScriptCtxLikeCpp::new(83_840, owner, Some(pup.clone()), &mut st_desp_ok);
    h.run_spell(Sh::EffectHitTarget, &mut desp_ok);
    assert_eq!(desp_ok.state.guid_slot, Some(pup.guid));
    assert_eq!(desp_ok.state.i32_slots[0], 3_000);

    // `spell_silverpine_pick_up_orc_crate`: untriggered casts of 83835 and 83843 by hit unit.
    let crate_acts = h.cast(Sh::EffectHitTarget, 83_838, &player, Some(&pup));
    assert_eq!(crate_acts.len(), 2);
    assert_cast(&crate_acts[0], 83_835, 0);
    assert_cast(&crate_acts[1], 83_843, 0);
}

#[test]
fn silverpine_chicken_webbed_and_valkyr_scripts() {
    let h = Harness::new();
    let player = player_snap(30_020, 0);
    let ettin = creature_snap(44_367, 30_020, 0);
    let chicken = creature_snap(44_935, 30_021, 0);

    // `spell_silverpine_release_diseased_mutant_bush_chicken`: EFFECT_1 only + range & ownership.
    let mut st_chk0 = SpellCastScriptStateLikeCpp::default();
    let mut chk0 =
        SpellScriptCtxLikeCpp::new(83_902, player.clone(), Some(ettin.clone()), &mut st_chk0);
    chk0.target_list = vec![chicken.guid];
    h.run_spell(Sh::EffectHitTarget, &mut chk0);
    assert_eq!(chk0.state.flag_bits, 0);

    let mut st_chk1 = SpellCastScriptStateLikeCpp::default();
    let mut chk1 =
        SpellScriptCtxLikeCpp::new(83_902, player.clone(), Some(ettin.clone()), &mut st_chk1);
    chk1.effect_index = 1;
    chk1.target_list = vec![chicken.guid];
    h.run_spell(Sh::EffectHitTarget, &mut chk1);
    assert_eq!(chk1.state.guid_slot, Some(chicken.guid));
    assert_eq!(chk1.state.i32_slots[0], 44_935);

    // `spell_silverpine_free_webbed_victim_random`: summons one of 3 foes or nothing.
    let mut saw_summon = false;
    let mut saw_empty = false;
    for _ in 0..100 {
        let acts = h.cast(Sh::EffectHitTarget, 83_919, &player, Some(&ettin));
        if acts.is_empty() {
            saw_empty = true;
        } else {
            assert!(matches!(
                acts.as_slice(),
                [ScriptActionLikeCpp::SummonCreature {
                    entry: 44_547 | 1_766 | 1_797,
                    ..
                }]
            ));
            saw_summon = true;
        }
        if saw_summon && saw_empty {
            break;
        }
    }
    assert!(saw_summon && saw_empty);

    // `spell_silverpine_bond_of_the_valkyr`: apply summons Agatha (83982), remove removes it.
    let mut bond_in = AuraScriptCtxLikeCpp::new(83_979, 0, player.guid, player.clone());
    h.run_aura(Ah::OnEffectApply, &mut bond_in);
    assert_cast(&bond_in.actions[0], 83_982, TRIGGERED_FULL_MASK_LIKE_CPP);
    let mut bond_out = AuraScriptCtxLikeCpp::new(83_979, 0, player.guid, player);
    h.run_aura(Ah::OnEffectRemove, &mut bond_out);
    assert_remove(&bond_out.actions[0], 83_982);
}

#[test]
fn silverpine_agatha_fenris_and_actors_scripts() {
    let h = Harness::new();
    let mut player = player_snap(30_025, 0);
    let other_player = player_snap(30_026, 0);
    let agatha = creature_snap(44_951, 30_025, 0);
    let refugee = creature_snap(44_954, 30_026, 0);

    // `spell_silverpine_notify_agatha`: Agatha casts 83993 when owned by target; rejects wrong owner.
    player.pet_guid = Some(agatha.guid);
    let mut st_bad_owner = SpellCastScriptStateLikeCpp::default();
    let mut bad_owner = SpellScriptCtxLikeCpp::new(
        83_990,
        refugee.clone(),
        Some(player.clone()),
        &mut st_bad_owner,
    );
    bad_owner.original_caster_guid = Some(other_player.guid);
    h.run_spell(Sh::EffectHitTarget, &mut bad_owner);
    assert!(bad_owner.actions.is_empty());

    let notify = h.cast(Sh::EffectHitTarget, 83_990, &refugee, Some(&player));
    assert!(matches!(
        notify.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id: 83_993,
            ..
        }] if *caster == agatha.guid && *target == refugee.guid
    ));

    // `spell_silverpine_forsaken_trooper_masterscript_fenris_isle`: creature-only + gender fallback.
    assert!(
        h.cast(Sh::EffectHitTarget, 83_997, &player, None)
            .is_empty()
    );
    let mut st_fem = SpellCastScriptStateLikeCpp::default();
    st_fem.flag_bits = 1;
    let mut fen_fem = SpellScriptCtxLikeCpp::new(83_997, refugee.clone(), None, &mut st_fem);
    h.run_spell(Sh::EffectHitTarget, &mut fen_fem);
    assert_cast(&fen_fem.actions[0], 84_002, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut st_d2 = SpellCastScriptStateLikeCpp::default();
    st_d2.i32_slots[0] = 33_979;
    let mut fen_d2 = SpellScriptCtxLikeCpp::new(83_997, refugee, None, &mut st_d2);
    h.run_spell(Sh::EffectHitTarget, &mut fen_d2);
    assert_cast(&fen_d2.actions[0], 83_999, TRIGGERED_FULL_MASK_LIKE_CPP);

    // `spell_silverpine_summon_fenris_keep_actors`: all 8 actors summoned in exact order.
    let actors = h.cast(Sh::EffectHitTarget, 84_053, &player, Some(&player));
    let ids: Vec<u32> = actors
        .iter()
        .filter_map(|act| match act {
            ScriptActionLikeCpp::CastSpell { spell_id, .. } => Some(*spell_id),
            _ => None,
        })
        .collect();
    assert_eq!(
        ids,
        [
            84_054, 84_055, 84_056, 84_057, 84_058, 84_059, 84_060, 84_061
        ]
    );
}

#[test]
fn kalimdor_ashenvale_azuremyst_bloodmyst_and_durotar_scripts() {
    let h = Harness::new();
    let player = player_snap(30_030, 1);
    let owlkin = creature_snap(16_518, 30_030, 1);
    let banner = ObjectGuid::create_gameobject_like_cpp(1, 1, 178_205, 30_030);

    // `spell_destroy_karangs_banner`: marks nearest GO 178205 for deletion when in range.
    let mut st_ban = SpellCastScriptStateLikeCpp::default();
    let mut ban = SpellScriptCtxLikeCpp::new(20_783, player.clone(), None, &mut st_ban);
    ban.target_list = vec![banner];
    h.run_spell(Sh::AfterCast, &mut ban);
    assert_eq!(ban.state.guid_slot, Some(banner));
    assert_eq!(ban.state.i32_slots[0], 178_205);

    let mut st_ban_far = SpellCastScriptStateLikeCpp::default();
    (st_ban_far.f32_slots[0], st_ban_far.f32_slots[1]) = (10.0, 25.0);
    let mut ban_far = SpellScriptCtxLikeCpp::new(20_783, player.clone(), None, &mut st_ban_far);
    ban_far.target_list = vec![banner];
    h.run_spell(Sh::AfterCast, &mut ban_far);
    assert_eq!(ban_far.state.flag_bits, 0);

    // `spell_inoculate_nestlewood`: blocks player target, allows creature target.
    let mut inoc_p = AuraScriptCtxLikeCpp::new(29_528, 0, player.guid, player.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut inoc_p);
    assert!(inoc_p.prevent_default_action);
    let mut inoc_c = AuraScriptCtxLikeCpp::new(29_528, 0, player.guid, owlkin.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut inoc_c);
    assert!(!inoc_c.prevent_default_action);

    // `spell_azuremyst_isle_cast_fishing_net`: untriggered 29867 or 29869.
    let net = h.cast(Sh::EffectHit, 29_866, &player, None);
    assert!(matches!(
        net.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 29_867 | 29_869,
            triggered_flags: 0,
            ..
        }]
    ));

    // `spell_free_webbed` & `spell_free_webbed_on_quest`.
    let free = h.cast(Sh::EffectHit, 30_950, &player, None);
    assert!(matches!(
        free.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 30_954..=30_963,
            triggered_flags,
            ..
        }] if *triggered_flags == TRIGGERED_FULL_MASK_LIKE_CPP
    ));
    let mut saw_researcher = false;
    for _ in 0..80 {
        let acts = h.cast(Sh::EffectHitTarget, 31_009, &player, Some(&owlkin));
        if let [
            ScriptActionLikeCpp::CastSpell {
                caster,
                target,
                spell_id: 31_010,
                ..
            },
        ] = acts.as_slice()
        {
            assert_eq!(*caster, owlkin.guid);
            assert_eq!(*target, player.guid);
            saw_researcher = true;
            break;
        }
    }
    assert!(saw_researcher, "expected 34% branch casting 31010");

    // `spell_voodoo`: untriggered cast of one of the 7 voodoo spells.
    let voodoo = h.cast(Sh::EffectHitTarget, 17_009, &player, Some(&owlkin));
    assert!(matches!(
        voodoo.as_slice(),
        [
            ScriptActionLikeCpp::CastSpell {
                spell_id: 16_707..=16_709 | 16_711..=16_713 | 16_716,
                triggered_flags: 0,
                ..
            },
        ]
    ));
}

#[test]
fn kalimdor_dustwallow_marsh_scripts() {
    let h = Harness::new();
    let mut player = player_snap(30_040, 1);
    let ooze = creature_snap(4_393, 30_040, 1);
    let other_mob = creature_snap(4_394, 30_041, 1);

    // `spell_ooze_zap`: CheckCast requires aura + expl target; dummy casts effect_value.
    let mut st_oz_no = SpellCastScriptStateLikeCpp::default();
    let mut oz_no =
        SpellScriptCtxLikeCpp::new(42_489, player.clone(), Some(ooze.clone()), &mut st_oz_no);
    h.run_spell(Sh::CheckCast, &mut oz_no);
    assert_eq!(
        oz_no.custom_cast_result,
        Some(SpellCastResult::CantDoThatRightNow as u8)
    );

    player.active_aura_spell_ids.push(42_492);
    let mut st_oz_nt = SpellCastScriptStateLikeCpp::default();
    let mut oz_nt = SpellScriptCtxLikeCpp::new(42_489, player.clone(), None, &mut st_oz_nt);
    h.run_spell(Sh::CheckCast, &mut oz_nt);
    assert_eq!(
        oz_nt.custom_cast_result,
        Some(SpellCastResult::BadTargets as u8)
    );

    let mut st_oz_hit = SpellCastScriptStateLikeCpp::default();
    let mut oz_hit =
        SpellScriptCtxLikeCpp::new(42_489, player.clone(), Some(ooze.clone()), &mut st_oz_hit);
    oz_hit.effect_value = 42_483;
    h.run_spell(Sh::EffectHitTarget, &mut oz_hit);
    assert!(oz_hit.prevent_default_effect);
    assert_cast(&oz_hit.actions[0], 42_483, TRIGGERED_FULL_MASK_LIKE_CPP);

    // `spell_ooze_zap_channel_end`: credit cast + kill target.
    let end = h.cast(Sh::EffectHitTarget, 42_485, &player, Some(&ooze));
    assert_cast(&end[0], 42_486, TRIGGERED_FULL_MASK_LIKE_CPP);
    assert!(matches!(
        end[1],
        ScriptActionLikeCpp::ModifyHealth { delta: -10_000, .. }
    ));

    // `spell_energize_aoe`: keeps players + appends caster; EffectHitTarget casts effect_value.
    let mut st_en = SpellCastScriptStateLikeCpp::default();
    let mut en = SpellScriptCtxLikeCpp::new(42_492, ooze.clone(), None, &mut st_en);
    en.target_list = vec![player.guid, other_mob.guid];
    h.run_spell(Sh::ObjectAreaTargetSelect, &mut en);
    assert_eq!(en.target_list, [player.guid, ooze.guid]);

    let mut st_en_hit = SpellCastScriptStateLikeCpp::default();
    let mut en_hit = SpellScriptCtxLikeCpp::new(42_492, ooze, None, &mut st_en_hit);
    en_hit.effect_value = 42_493;
    h.run_spell(Sh::EffectHitTarget, &mut en_hit);
    assert!(en_hit.prevent_default_effect);
    assert_cast(&en_hit.actions[0], 42_493, TRIGGERED_FULL_MASK_LIKE_CPP);

    // `spell_dustwallow_marsh_salvage_wreckage`: untriggered 42288 or 42289.
    let salv = h.cast(Sh::EffectHit, 42_287, &player, None);
    assert!(matches!(
        salv.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 42_288 | 42_289,
            triggered_flags: 0,
            ..
        }]
    ));
}

#[test]
fn kalimdor_felwood_and_silithus_scripts() {
    let h = Harness::new();
    let player = player_snap(30_050, 1);
    let honey = creature_snap(47_308, 30_050, 1);

    // `spell_swipe_honey`: CheckCast out-of-range without honey bunny; Hit adds 62820 + bees or despawn.
    let mut st_sw_no = SpellCastScriptStateLikeCpp::default();
    let mut sw_no = SpellScriptCtxLikeCpp::new(88_254, player.clone(), None, &mut st_sw_no);
    h.run_spell(Sh::CheckCast, &mut sw_no);
    assert_eq!(
        sw_no.custom_cast_result,
        Some(SpellCastResult::OutOfRange as u8)
    );

    let mut saw_bees = false;
    let mut saw_despawn = false;
    for _ in 0..80 {
        let mut st_sw = SpellCastScriptStateLikeCpp::default();
        let mut sw =
            SpellScriptCtxLikeCpp::new(88_254, player.clone(), Some(honey.clone()), &mut st_sw);
        h.run_spell(Sh::EffectHitTarget, &mut sw);
        assert_eq!(sw.state.i32_slots[0], 62_820);
        if !sw.actions.is_empty() {
            assert_cast(&sw.actions[0], 94_064, 0);
            saw_bees = true;
        } else if (sw.state.flag_bits & (1 << 1)) != 0 {
            saw_despawn = true;
        }
        if saw_bees && saw_despawn {
            break;
        }
    }
    assert!(saw_bees && saw_despawn);

    // `spell_beesbees`: creature casts 88425 untriggered onto player; player caster ignored.
    assert!(
        h.cast(Sh::EffectHitTarget, 94_064, &player, Some(&player))
            .is_empty()
    );
    let mut st_bees = SpellCastScriptStateLikeCpp::default();
    let mut bees =
        SpellScriptCtxLikeCpp::new(94_064, honey.clone(), Some(player.clone()), &mut st_bees);
    h.run_spell(Sh::EffectHitTarget, &mut bees);
    assert_cast(&bees.actions[0], 88_425, 0);
    assert_eq!(bees.state.guid_slot, Some(honey.guid));

    // `spell_ruumbos_silly_dance`: dance emote + 2 summons on Kalimdor (map 1), 0 on EK (map 0).
    let dance_kal = h.cast(Sh::EffectHitTarget, 88_665, &player, Some(&player));
    assert_eq!(dance_kal.len(), 2);
    assert!(matches!(
        dance_kal[0],
        ScriptActionLikeCpp::SummonCreature {
            entry: 47_556,
            map_id: 1,
            despawn_ms: 20_000,
            ..
        }
    ));
    assert!(matches!(
        dance_kal[1],
        ScriptActionLikeCpp::SummonCreature {
            entry: 47_558,
            map_id: 1,
            despawn_ms: 20_000,
            ..
        }
    ));
    let ek_player = player_snap(30_051, 0);
    assert!(
        h.cast(Sh::EffectHitTarget, 88_665, &ek_player, Some(&ek_player))
            .is_empty()
    );

    // `spell_silithus_summon_cultist_periodic`: prevents default and casts without ignoring reagent cost.
    let mut sil = AuraScriptCtxLikeCpp::new(24_745, 0, player.guid, player);
    sil.amount = 24_744;
    h.run_aura(Ah::OnEffectPeriodic, &mut sil);
    assert!(sil.prevent_default_action);
    let expected_flags =
        TRIGGERED_FULL_MASK_LIKE_CPP & !TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP;
    assert!(matches!(
        sil.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 24_744,
            triggered_flags,
            triggering_aura_spell_id: Some(24_745),
            ..
        }] if *triggered_flags == expected_flags
    ));
}
