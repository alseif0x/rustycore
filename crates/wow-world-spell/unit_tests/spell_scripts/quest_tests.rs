// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `61` Quest `SpellScript` + `AuraScript` registrations
//! (`spell_quest.cpp`).

use std::collections::HashSet;
use std::f32::consts::PI;

use wow_constants::{Race, ShapeShiftForm, SpellCastResult};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::quest;
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
};

/// Representative spell IDs in exact 1-to-1 order with `quest::SCRIPT_NAMES` (61 entries).
const ALL_QUEST_SPELL_IDS: [u32; 61] = [
    8_913, 9_712, 19_512, 34_665, 43_874, 50_133, 43_882, 44_936, 46_023, 49_587, 51_840, 54_798,
    52_090, 54_190, 59_643, 4_336, 50_546, 49_213, 49_370, 40_113, 40_112, 40_119, 40_056, 39_844,
    50_894, 55_368, 53_350, 59_318, 59_303, 12_601, 57_385, 59_576, 59_579, 52_593, 76_245, 59_590,
    52_510, 46_444, 48_681, 48_682, 51_858, 52_694, 51_769, 51_770, 55_516, 55_421, 61_752, 66_744,
    39_238, 93_072, 53_034, 49_285, 62_665, 43_972, 43_375, 43_376, 43_378, 19_548, 53_099, 24_194,
    68_682,
];

fn quest_reg_and_store() -> (SpellScriptRegistryLikeCpp, SpellScriptNamesStoreLikeCpp) {
    let mut reg = SpellScriptRegistryLikeCpp::new();
    quest::register(&mut reg);
    assert_eq!(ALL_QUEST_SPELL_IDS.len(), quest::SCRIPT_NAMES.len());
    let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp(
        ALL_QUEST_SPELL_IDS
            .into_iter()
            .zip(quest::SCRIPT_NAMES.iter().copied()),
    );
    (reg, store)
}

fn player_snap(low: i64, team_is_horde: bool) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 571);
    snap.is_player = true;
    snap.team_is_horde = team_is_horde;
    snap.health = 10_000;
    snap.max_health = 10_000;
    snap
}

fn creature_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 571, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 571);
    snap.entry = entry;
    snap.is_creature = true;
    snap.health = 5_000;
    snap.max_health = 5_000;
    snap
}

fn vehicle_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_vehicle_like_cpp(1, 571, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 571);
    snap.entry = entry;
    snap.is_creature = true;
    snap.health = 20_000;
    snap.max_health = 20_000;
    snap
}

fn st_guid(guid: ObjectGuid) -> SpellCastScriptStateLikeCpp {
    SpellCastScriptStateLikeCpp {
        guid_slot: Some(guid),
        ..SpellCastScriptStateLikeCpp::default()
    }
}

fn sctx<'a>(
    sid: u32,
    caster: UnitScriptSnapshotLikeCpp,
    target: Option<UnitScriptSnapshotLikeCpp>,
    state: &'a mut SpellCastScriptStateLikeCpp,
) -> SpellScriptCtxLikeCpp<'a> {
    SpellScriptCtxLikeCpp::new(sid, caster, target, state)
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

fn assert_kill_credit(action: &ScriptActionLikeCpp, expected_entry: u32) {
    match action {
        ScriptActionLikeCpp::KillCredit { creature_entry, .. } => {
            assert_eq!(*creature_entry, expected_entry);
        }
        other => panic!("expected KillCredit({expected_entry}), got {other:?}"),
    }
}

fn assert_summon(action: &ScriptActionLikeCpp, expected_entry: u32) {
    match action {
        ScriptActionLikeCpp::SummonCreature { entry, .. } => assert_eq!(*entry, expected_entry),
        other => panic!("expected SummonCreature({expected_entry}), got {other:?}"),
    }
}

fn assert_remove_aura(action: &ScriptActionLikeCpp, expected_spell: u32) {
    match action {
        ScriptActionLikeCpp::RemoveAura { spell_id, .. } => assert_eq!(*spell_id, expected_spell),
        other => panic!("expected RemoveAura({expected_spell}), got {other:?}"),
    }
}

#[test]
fn quest_registers_all_61_exact_script_names_with_expected_kinds() {
    let (reg, _) = quest_reg_and_store();
    assert_eq!(quest::SCRIPT_NAMES.len(), 61);
    assert_eq!(reg.len(), 61);

    let aura_only: HashSet<&str> = HashSet::from([
        "spell_q2203_thaumaturgy_channel",
        "spell_q11396_11399_force_shield_arcane_purple_x3",
        "spell_q12851_going_bearback",
        "spell_q11010_q11102_q11023_aggro_check_aura",
        "spell_q11010_q11102_q11023_aggro_burst",
        "spell_q12730_quenching_mist",
        "spell_q13264_q13276_q13288_q13289_burst_at_the_seams_59579",
        "spell_q13264_q13276_q13288_q13289_bloated_abom_feign_death",
        "spell_q12619_emblazon_runeblade",
        "spell_q10929_fumping",
        "spell_quest_taming_the_beast",
    ]);

    let mut seen = HashSet::new();
    for &name in quest::SCRIPT_NAMES {
        assert!(seen.insert(name), "duplicate Quest ScriptName: {name}");
        let (_, binding) = reg
            .get(name)
            .unwrap_or_else(|| panic!("missing Quest ScriptName: {name}"));
        if aura_only.contains(name) {
            assert!(binding.has_aura() && !binding.has_spell(), "{name}");
        } else {
            assert!(binding.has_spell() && !binding.has_aura(), "{name}");
        }
    }
}

#[test]
fn update_entry_loaders_thaumaturgy_salve_and_shields() {
    let (reg, store) = quest_reg_and_store();
    let horde = player_snap(101, true);
    let alliance = player_snap(102, false);
    let item_guid = ObjectGuid::create_item(1, 501);
    let mut st = SpellCastScriptStateLikeCpp::default();

    for (sid, eff, orig, new_e) in [
        (8_913, 1u8, 1_200, 24_782),
        (34_665, 0u8, 16_880, 16_992),
        (44_936, 0u8, 24_918, 24_955),
    ] {
        let mut ctx = sctx(sid, horde.clone(), Some(creature_snap(orig, 1)), &mut st);
        ctx.effect_index = eff;
        run_spell(&reg, &store, Sh::EffectHitTarget, &mut ctx);
        assert_eq!(ctx.actions.len(), 2);
        assert_summon(&ctx.actions[0], new_e);
        assert!(matches!(
            ctx.actions[1],
            ScriptActionLikeCpp::AddThreat { .. }
        ));
    }

    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 571, 0, 1_200, 10);
    let mut pet = UnitScriptSnapshotLikeCpp::minimal_like_cpp(pet_guid, 571);
    pet.entry = 1_200;
    let mut pet_ctx = sctx(8_913, horde.clone(), Some(pet), &mut st);
    pet_ctx.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut pet_ctx);
    assert!(pet_ctx.actions.is_empty());

    let mut thaum = AuraScriptCtxLikeCpp::new(9_712, 0, horde.guid, horde.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut thaum);
    assert!(thaum.prevent_default_action);
    assert_cast(&thaum.actions[0], 21_029, 0);

    let gazelle = creature_snap(12_296, 11);
    let mut salve_no = sctx(19_512, horde.clone(), Some(gazelle.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut salve_no);
    assert!(salve_no.actions.is_empty());

    let mut salve_h = sctx(19_512, horde.clone(), Some(gazelle), &mut st);
    salve_h.cast_item_guid = Some(item_guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut salve_h);
    assert_kill_credit(&salve_h.actions[1], 12_297);

    let mut salve_a = sctx(19_512, alliance, Some(creature_snap(12_298, 12)), &mut st);
    salve_a.cast_item_guid = Some(item_guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut salve_a);
    assert_kill_credit(&salve_a.actions[1], 12_299);

    let mut crystal = creature_snap(24_485, 13);
    let mut shield = AuraScriptCtxLikeCpp::new(43_874, 0, crystal.guid, crystal.clone());
    run_aura(&reg, &store, Ah::OnEffectApply, &mut shield);
    assert_eq!(
        get_aura_script_state_like_cpp(crystal.guid, 43_874, crystal.guid)
            .unwrap()
            .flag_bits,
        quest::FORCE_SHIELD_IMMUNE_TO_PC_BIT | quest::FORCE_SHIELD_ROOTED_BIT
    );
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut shield);
    assert_eq!(
        get_aura_script_state_like_cpp(crystal.guid, 43_874, crystal.guid)
            .unwrap()
            .flag_bits,
        quest::FORCE_SHIELD_ROOTED_BIT
    );
    cleanup_all_aura_states_for_unit_like_cpp(crystal.guid);

    crystal.active_aura_spell_ids.push(43_874);
    let mut ctrl = sctx(50_133, horde.clone(), Some(crystal.clone()), &mut st);
    ctrl.cast_item_guid = Some(item_guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut ctrl);
    assert_cast(&ctrl.actions[0], 43_878, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut dummy = sctx(43_882, horde, Some(crystal), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut dummy);
    assert_remove_aura(&dummy.actions[0], 43_874);
}

#[test]
fn screwdriver_seeds_fruit_bearback_knife_lifeblood_and_standard() {
    let (reg, store) = quest_reg_and_store();
    let player = player_snap(201, true);
    let vehicle = vehicle_snap(31_721, 201);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let bot = creature_snap(25_758, 14);
    let mut screw = sctx(46_023, player.clone(), Some(bot), &mut st);
    screw.cast_item_guid = Some(ObjectGuid::create_item(1, 502));
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut screw);
    assert_cast(&screw.actions[0], 46_058, TRIGGERED_FULL_MASK_LIKE_CPP);
    assert_cast(&screw.actions[1], 46_027, TRIGGERED_FULL_MASK_LIKE_CPP);

    let wyrm = creature_snap(26_841, 15);
    let mut seeds = sctx(49_587, player.clone(), Some(wyrm), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut seeds);
    assert_summon(&seeds.actions[0], 27_821);

    assert_eq!(quest::select_fruit_tosser_spell(0, 50), 51_836);
    assert_eq!(quest::select_fruit_tosser_spell(1, 50), 51_837);
    assert_eq!(quest::select_fruit_tosser_spell(2, 50), 51_839);
    assert_eq!(quest::select_fruit_tosser_spell(3, 50), 51_836);
    assert_eq!(quest::select_fruit_tosser_spell(2, 4), 52_070);
    let mut fruit = sctx(51_840, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHit, &mut fruit);
    assert_eq!(fruit.actions.len(), 1);

    let mut worg = creature_snap(29_358, 20);
    let mut bear = AuraScriptCtxLikeCpp::new(54_798, 0, player.guid, worg.clone());
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut bear);
    assert_eq!(bear.actions.len(), 3);
    assert_cast(&bear.actions[0], 58_183, TRIGGERED_FULL_MASK_LIKE_CPP);
    worg.active_aura_spell_ids.push(54_683);
    let mut bear_dup = AuraScriptCtxLikeCpp::new(54_798, 0, player.guid, worg);
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut bear_dup);
    assert!(bear_dup.actions.is_empty());

    let mob = creature_snap(28_600, 21);
    let mut knife = sctx(52_090, player.clone(), Some(mob.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut knife);
    assert_kill_credit(&knife.actions[0], 28_622);

    let mut life_st = SpellCastScriptStateLikeCpp::default();
    let mut life = sctx(54_190, player.clone(), Some(mob), &mut life_st);
    life.effect_value = 54_195;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut life);
    assert_kill_credit(&life.actions[0], 29_303);
    assert_cast(&life.actions[1], 54_195, TRIGGERED_FULL_MASK_LIKE_CPP);
    assert_eq!(life.state.i32_slots[1], 2_000);

    let mut hill = creature_snap(31_765, 22);
    hill.active_aura_spell_ids.push(4_339);
    let mut std_st = st_guid(player.guid);
    let mut standard = sctx(59_643, vehicle, Some(hill), &mut std_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut standard);
    assert_eq!(standard.state.i32_slots[0], quest::EMOTE_ONESHOT_ROAR);
    assert_kill_credit(&standard.actions[0], 31_766);
    assert_remove_aura(&standard.actions[1], 4_339);
    assert_cast(&standard.actions[2], 59_642, TRIGGERED_FULL_MASK_LIKE_CPP);
}

#[test]
fn jets_wyrmrest_bombing_run_zuldrak_dest_offsets_and_cannons() {
    let (reg, store) = quest_reg_and_store();
    let mut flyer = player_snap(301, true);
    flyer.shapeshift_form = ShapeShiftForm::FlightForm as u8;
    let vehicle = vehicle_snap(27_629, 301);
    let cannon = creature_snap(23_082, 30);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut jet_st = st_guid(creature_snap(31_760, 23).guid);
    let mut jets = sctx(4_336, vehicle.clone(), None, &mut jet_st);
    run_spell(&reg, &store, Sh::OnCast, &mut jets);
    assert_cast(&jets.actions[0], 4_340, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut focus = sctx(50_546, flyer.clone(), Some(cannon.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut focus);
    assert_cast(&focus.actions[0], 47_390, 0);

    let mut gossip = sctx(49_213, flyer.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut gossip);
    assert_cast(&gossip.actions[0], 49_207, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut wyrm_st = st_guid(flyer.guid);
    let mut destab = sctx(49_370, vehicle.clone(), Some(cannon.clone()), &mut wyrm_st);
    destab.original_caster_guid = Some(vehicle.guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut destab);
    assert_kill_credit(&destab.actions[0], 27_698);

    let mut aggro_aura = AuraScriptCtxLikeCpp::new(40_113, 0, cannon.guid, cannon.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut aggro_aura);
    assert_cast(&aggro_aura.actions[0], 40_112, 0);

    let mut chk_no = sctx(39_844, player_snap(302, true), None, &mut st);
    run_spell(&reg, &store, Sh::CheckCast, &mut chk_no);
    assert_eq!(
        chk_no.custom_cast_result,
        Some(SpellCastResult::CantDoThatRightNow as u8)
    );

    let mut aggro = sctx(40_112, cannon.clone(), Some(flyer.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut aggro);
    assert_cast(
        &aggro.actions[0],
        40_110,
        quest::TRIGGERED_IGNORE_CASTER_MOUNTED_OR_ON_VEHICLE,
    );

    let mut burst = AuraScriptCtxLikeCpp::new(40_119, 0, cannon.guid, cannon.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut burst);
    assert_cast(&burst.actions[0], 40_056, 0);

    let mut loc = sctx(40_056, cannon, Some(flyer.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHit, &mut loc);
    assert_summon(&loc.actions[0], 23_082);

    let mut basilisk = creature_snap(28_202, 31);
    basilisk.active_aura_stacks.push((50_894, 5));
    let mut rat_st = SpellCastScriptStateLikeCpp::default();
    let mut rat = sctx(50_894, flyer.clone(), Some(basilisk), &mut rat_st);
    rat.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut rat);
    assert_cast(&rat.actions[0], 50_928, TRIGGERED_FULL_MASK_LIKE_CPP);

    for (sid, dz) in [(55_368, 20.0_f32), (59_303, 20.0_f32), (12_601, 2.5_f32)] {
        let mut dctx = sctx(sid, flyer.clone(), None, &mut st);
        dctx.hit_dest = Some((1.0, 2.0, 30.0));
        run_spell(&reg, &store, Sh::DestinationTargetSelect, &mut dctx);
        assert!((dctx.hit_dest.unwrap().2 - (30.0 + dz)).abs() < 1e-4);
    }

    let mut mist = AuraScriptCtxLikeCpp::new(53_350, 0, flyer.guid, flyer.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut mist);
    assert_remove_aura(&mist.actions[0], 53_504);

    let decoy = creature_snap(31_578, 32);
    let mut grab = sctx(59_318, flyer.clone(), Some(decoy), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut grab);
    assert_cast(&grab.actions[0], 59_319, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut c_tgt = sctx(57_385, flyer, None, &mut st);
    c_tgt.expl_dest = Some((1.0, 2.0, 3.0));
    c_tgt.effect_value = 57_386;
    run_spell(&reg, &store, Sh::EffectHit, &mut c_tgt);
    assert_cast(&c_tgt.actions[0], 57_386, TRIGGERED_FULL_MASK_LIKE_CPP);
}

#[test]
fn burst_at_the_seams_and_weakness_to_lightning() {
    let (reg, store) = quest_reg_and_store();
    let player = player_snap(401, false);
    let abom = creature_snap(31_692, 33);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut b59576 = sctx(59_576, abom.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut b59576);
    assert_eq!(b59576.actions.len(), 9);

    let mut b59579 = AuraScriptCtxLikeCpp::new(59_579, 0, abom.guid, creature_snap(31_142, 34));
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut b59579);
    assert_eq!(b59579.actions.len(), 6);
    b59579.actions.clear();
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut b59579);
    assert_cast(&b59579.actions[0], 59_590, TRIGGERED_FULL_MASK_LIKE_CPP);
    assert_cast(&b59579.actions[1], 59_580, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut feign = AuraScriptCtxLikeCpp::new(52_593, 0, abom.guid, abom.clone());
    run_aura(&reg, &store, Ah::AfterEffectApply, &mut feign);
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut feign);
    assert_eq!(
        get_aura_script_state_like_cpp(abom.guid, 52_593, abom.guid)
            .unwrap()
            .flag_bits,
        quest::ABOM_FLAG_FAKE_DEAD_BIT
            | quest::ABOM_FLAG_FEIGN_DEATH_BIT
            | quest::ABOM_FLAG_REACT_PASSIVE_BIT
            | quest::ABOM_FLAG_DESPAWNED_BIT
    );
    cleanup_all_aura_states_for_unit_like_cpp(abom.guid);

    let mut abom_out = abom.clone();
    abom_out.area_id = 9_999;
    let mut area_st = SpellCastScriptStateLikeCpp::default();
    let mut area = sctx(76_245, abom.clone(), Some(abom_out), &mut area_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut area);
    assert_ne!(area.state.flag_bits & quest::QUEST_STATE_DESPAWN_BIT, 0);

    let mut assign_st = st_guid(player.guid);
    let mut assign = sctx(59_590, abom.clone(), Some(abom.clone()), &mut assign_st);
    assign.effect_value = 59_591;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut assign);
    assert_cast(&assign.actions[0], 59_591, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut b52510_st = SpellCastScriptStateLikeCpp {
        i32_slots: [20, 0, 0, 0],
        ..SpellCastScriptStateLikeCpp::default()
    };
    let troll = creature_snap(29_099, 35);
    let mut b52510 = sctx(52_510, abom.clone(), Some(troll), &mut b52510_st);
    b52510.original_caster_guid = Some(player.guid);
    b52510.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut b52510);
    assert_eq!(b52510.actions.len(), 7);
    assert_cast(&b52510.actions[6], 52_616, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut weak_st = st_guid(player.guid);
    let mut weak = sctx(46_444, player, Some(abom), &mut weak_st);
    weak.effect_value = 46_445;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut weak);
    assert_cast(&weak.actions[0], 46_445, TRIGGERED_FULL_MASK_LIKE_CPP);
}

#[test]
fn silverbrook_dk_starter_and_gymer() {
    let (reg, store) = quest_reg_and_store();
    let player = player_snap(402, false);
    let gymer = vehicle_snap(29_928, 40);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let (nx, ny, nz) = quest::compute_near_position(10.0, 20.0, 5.0, 0.0, 10.0, PI);
    assert!((nx - 0.0).abs() < 1e-4 && (ny - 20.0).abs() < 1e-4 && (nz - 5.0).abs() < 1e-4);
    let mut worgen = sctx(48_681, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::DestinationTargetSelect, &mut worgen);
    assert!(worgen.hit_dest.is_some());

    let mut silver = sctx(48_682, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHit, &mut silver);
    assert_cast(&silver.actions[0], 48_681, TRIGGERED_FULL_MASK_LIKE_CPP);

    let forge = creature_snap(28_525, 41);
    let mut siphon = sctx(51_858, player.clone(), Some(forge), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut siphon);
    assert_cast(&siphon.actions[0], 51_974, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut recall_st = SpellCastScriptStateLikeCpp::default();
    let mut recall = sctx(52_694, gymer.clone(), None, &mut recall_st);
    recall.original_caster_guid = Some(player.guid);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut recall);
    assert_remove_aura(&recall.actions[0], 51_852);

    let mut emb = AuraScriptCtxLikeCpp::new(51_769, 0, player.guid, player.clone());
    run_aura(&reg, &store, Ah::OnEffectPeriodic, &mut emb);
    assert_cast(&emb.actions[0], 51_770, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut emb_eff = sctx(51_770, player, None, &mut st);
    emb_eff.effect_value = 51_771;
    run_spell(&reg, &store, Sh::EffectHit, &mut emb_eff);
    assert_cast(&emb_eff.actions[0], 51_771, 0);

    let vargul = creature_snap(29_900, 42);
    let mut grab = sctx(55_516, gymer.clone(), Some(vargul.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut grab);
    assert!(matches!(
        grab.actions[0],
        ScriptActionLikeCpp::CastSpell {
            spell_id: 43_671,
            bp: [Some(2), None, None],
            ..
        }
    ));
    assert_cast(&grab.actions[1], 55_424, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut throw_st = st_guid(vargul.guid);
    let mut throw = sctx(55_421, gymer, None, &mut throw_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut throw);
    assert!(matches!(
        throw.actions[0],
        ScriptActionLikeCpp::EjectVehiclePassenger {
            seat_id: Some(1),
            ..
        }
    ));
    assert_cast(&throw.actions[1], 55_569, TRIGGERED_FULL_MASK_LIKE_CPP);
}

#[test]
fn illidan_totems_fumping_boys_reins_mixing_and_taming() {
    let (reg, store) = quest_reg_and_store();
    let player = player_snap(501, false);
    let vehicle = vehicle_snap(29_928, 50);
    let mut st = SpellCastScriptStateLikeCpp::default();

    let mut illi_st = st_guid(player.guid);
    let mut illi = sctx(61_752, vehicle.clone(), None, &mut illi_st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut illi);
    assert_cast(&illi.actions[0], 61_748, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut totems = sctx(66_744, vehicle.clone(), Some(player.clone()), &mut st);
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut totems);
    assert_cast(&totems.actions[0], 66_747, TRIGGERED_FULL_MASK_LIKE_CPP);

    let mut fump = AuraScriptCtxLikeCpp::new(39_238, 0, player.guid, player.clone());
    fump.remove_mode = quest::AURA_REMOVE_BY_EXPIRE;
    run_aura(&reg, &store, Ah::OnEffectRemove, &mut fump);
    assert!(matches!(
        fump.actions.as_slice(),
        [ScriptActionLikeCpp::CastSpell {
            spell_id: 39_240 | 39_241,
            ..
        }]
    ));

    let mut boys_st = SpellCastScriptStateLikeCpp::default();
    let infantry = creature_snap(50_047, 43);
    let mut boys = sctx(93_072, player.clone(), Some(infantry), &mut boys_st);
    run_spell(&reg, &store, Sh::OnCast, &mut boys);
    assert_cast(&boys.actions[0], 93_097, TRIGGERED_FULL_MASK_LIKE_CPP);

    assert_eq!(quest::compute_random_health_target(10_000, 3), 3_000);
    let mut hp_st = SpellCastScriptStateLikeCpp::default();
    let mut hp = sctx(53_034, player.clone(), None, &mut hp_st);
    run_spell(&reg, &store, Sh::OnCast, &mut hp);
    assert!(matches!(hp.state.u64_slots[0], 3_000 | 4_000 | 5_000));

    let mut reins_st = SpellCastScriptStateLikeCpp::default();
    let mut reins = sctx(49_285, vehicle.clone(), Some(player.clone()), &mut reins_st);
    reins.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut reins);
    assert!(matches!(
        reins.actions.as_slice(),
        [ScriptActionLikeCpp::EjectVehiclePassenger { seat_id: None, .. }]
    ));

    let mut best = sctx(62_665, vehicle, Some(player.clone()), &mut st);
    best.effect_value = 62_670;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut best);
    assert_cast(&best.actions[0], 62_670, TRIGGERED_FULL_MASK_LIKE_CPP);

    let lab = creature_snap(24_042, 44);
    let mut mix = sctx(43_972, player.clone(), Some(lab.clone()), &mut st);
    mix.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHit, &mut mix);
    assert_cast(&mix.actions[0], 38_594, 0);

    assert_eq!(quest::select_mixing_vrykul_blood_spell(0), 43_376);
    assert_eq!(quest::select_mixing_vrykul_blood_spell(35), 43_378);
    assert_eq!(quest::select_mixing_vrykul_blood_spell(75), 43_970);
    assert_eq!(quest::select_mixing_vrykul_blood_spell(95), 43_377);
    let mut vrykul = sctx(43_375, player.clone(), None, &mut st);
    vrykul.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut vrykul);
    assert_eq!(vrykul.actions.len(), 1);

    for (sid, eff, talk) in [(43_376, 1u8, 0), (43_378, 2u8, 1)] {
        let mut fail_st = SpellCastScriptStateLikeCpp::default();
        let mut fail = sctx(sid, player.clone(), Some(lab.clone()), &mut fail_st);
        fail.effect_index = eff;
        run_spell(&reg, &store, Sh::EffectHit, &mut fail);
        assert_eq!(fail.state.i32_slots[0], talk);
    }

    let mut tame = AuraScriptCtxLikeCpp::new(19_548, 1, player.guid, creature_snap(1_196, 45));
    tame.remove_mode = quest::AURA_REMOVE_BY_EXPIRE;
    run_aura(&reg, &store, Ah::AfterEffectRemove, &mut tame);
    assert_cast(&tame.actions[0], 19_597, TRIGGERED_FULL_MASK_LIKE_CPP);
}

#[test]
fn taming_table_portal_with_condition_uther_grom_tribute_and_mastiffs() {
    let (reg, store) = quest_reg_and_store();
    let mut player = player_snap(502, false);
    player.race_id = Race::Human as u8;
    let mut st = SpellCastScriptStateLikeCpp::default();

    for (src, dst) in [
        (19_548, 19_597),
        (19_674, 19_677),
        (19_687, 19_676),
        (19_688, 19_678),
        (19_689, 19_679),
        (19_692, 19_680),
        (19_693, 19_684),
        (19_694, 19_681),
        (19_696, 19_682),
        (19_697, 19_683),
        (19_699, 19_685),
        (19_700, 19_686),
        (30_646, 30_647),
        (30_653, 30_648),
        (30_654, 30_652),
        (30_099, 30_100),
        (30_102, 30_103),
        (30_105, 30_104),
    ] {
        assert_eq!(quest::taming_the_beast_final_spell(src), Some(dst));
    }

    let mut portal_st = SpellCastScriptStateLikeCpp {
        i32_slots: [12_700, 0, 0, 0],
        ..SpellCastScriptStateLikeCpp::default()
    };
    let mut p_no = sctx(53_099, player.clone(), Some(player.clone()), &mut portal_st);
    p_no.effect_value = 53_100;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut p_no);
    assert!(p_no.actions.is_empty());

    portal_st.flag_bits = quest::QUEST_STATE_QUEST_ACTIVE_BIT;
    let mut p_ok = sctx(53_099, player.clone(), Some(player.clone()), &mut portal_st);
    p_ok.effect_value = 53_100;
    run_spell(&reg, &store, Sh::EffectHitTarget, &mut p_ok);
    assert_cast(&p_ok.actions[0], 53_100, TRIGGERED_FULL_MASK_LIKE_CPP);

    for (race, expected) in [
        (Race::Troll, 24_101),
        (Race::Tauren, 24_102),
        (Race::Undead, 24_103),
        (Race::Orc, 24_104),
        (Race::BloodElf, 69_530),
        (Race::Human, 24_105),
        (Race::Gnome, 24_106),
        (Race::Dwarf, 24_107),
        (Race::NightElf, 24_108),
        (Race::Draenei, 69_533),
    ] {
        assert_eq!(
            quest::uther_grom_tribute_spell_for_race(race as u8),
            Some(expected)
        );
    }
    let mut tribute = sctx(24_194, player.clone(), None, &mut st);
    run_spell(&reg, &store, Sh::EffectHit, &mut tribute);
    assert_cast(&tribute.actions[0], 24_105, 0);

    let mut mastiffs = sctx(68_682, player, None, &mut st);
    mastiffs.effect_index = 1;
    run_spell(&reg, &store, Sh::EffectHit, &mut mastiffs);
    assert_eq!(mastiffs.actions.len(), 9);
    for action in &mastiffs.actions {
        assert_summon(action, 36_405);
    }
}
