// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `34` Shard-C Northrend Zone `SpellScript` + `AuraScript`
//! registrations (`zone_grizzly_hills.cpp`, `zone_howling_fjord.cpp`,
//! `zone_icecrown.cpp`, `zone_sholazar_basin.cpp`).

use std::collections::HashSet;

use wow_constants::{ChatMsg, Class, SpellCastResult, UnitStandStateType};
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP as TRIG;

use crate::spell_scripts::zones::{SCRIPT_NAMES_C, register_c};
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
        register_c(&mut reg);
        let store = SpellScriptNamesStoreLikeCpp::from_exact_pairs_like_cpp([
            (48_610, "spell_shredder_delivery"),
            (53_094, "spell_infected_worgen_bite"),
            (61_678, "spell_z_check"),
            (49_250, "spell_warhead_detonate"),
            (49_107, "spell_vehicle_warhead_fuse"),
            (49_181, "spell_warhead_fuse"),
            (43_393, "spell_fjord_mindless_abomination_ping_master"),
            (
                42_268,
                "spell_fjord_mindless_abomination_explosion_fx_master",
            ),
            (43_288, "spell_fjord_rivenwood_captives_not_on_quest"),
            (43_287, "spell_fjord_rivenwood_captives_on_quest"),
            (43_365, "spell_fjord_the_cleansing_shrine_cast"),
            (43_351, "spell_fjord_the_cleansing_cleansing_soul"),
            (
                50_217,
                "spell_fjord_the_cleansing_mirror_image_script_effect",
            ),
            (50_238, "spell_fjord_the_cleansing_on_death_cast_on_master"),
            (21_014, "spell_fjord_the_way_to_his_heart_anuniaq_net"),
            (44_455, "spell_fjord_the_way_to_his_heart_reverse_cast"),
            (44_462, "spell_fjord_the_way_to_his_heart_quest_complete"),
            (55_288, "spell_icecrown_the_ocular_on_death"),
            (66_411, "spell_icecrown_summon_tualiq_proxy"),
            (66_512, "spell_icecrown_pound_drum"),
            (66_741, "spell_icecrown_chum_the_water"),
            (25_732, "spell_icecrown_through_the_eye_the_eye_of_the_lk"),
            (
                57_884,
                "spell_icecrown_through_the_eye_kill_credit_to_master",
            ),
            (56_515, "spell_icecrown_summon_freed_crusader"),
            (52_369, "spell_q12688_detonate_1"),
            (52_371, "spell_q12688_detonate_2"),
            (51_957, "spell_q12620_the_lifewarden_wrath"),
            (51_330, "spell_q12589_shoot_rjr"),
            (51_854, "spell_q12611_deathbolt"),
            (52_308, "spell_sholazar_take_sputum_sample"),
            (52_306, "spell_sholazar_sputum_collected"),
            (52_941, "spell_sholazar_song_of_cleansing"),
            (53_062, "spell_sholazar_lightning_strike"),
            (51_071, "spell_sholazar_flight_to_sholazar"),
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
        self.cast_eff(hook, spell_id, 0, 0, caster, target)
    }

    fn cast_eff(
        &self,
        hook: Sh,
        spell_id: u32,
        eff_idx: u8,
        eff_val: i32,
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
    ) -> Vec<ScriptActionLikeCpp> {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx =
            SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), target.cloned(), &mut st);
        (ctx.effect_index, ctx.effect_value) = (eff_idx, eff_val);
        self.run_spell(hook, &mut ctx);
        ctx.actions
    }

    fn check_cast(
        &self,
        spell_id: u32,
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
        slot0: i32,
    ) -> (Option<u8>, Option<u32>) {
        let mut st = SpellCastScriptStateLikeCpp::default();
        st.i32_slots[0] = slot0;
        let mut ctx =
            SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), target.cloned(), &mut st);
        self.run_spell(Sh::CheckCast, &mut ctx);
        (ctx.custom_cast_result, ctx.custom_cast_error)
    }

    fn cast_on_master(
        &self,
        spell_id: u32,
        caster: &UnitScriptSnapshotLikeCpp,
        master: ObjectGuid,
        eff_val: i32,
    ) -> Vec<ScriptActionLikeCpp> {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx = SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), None, &mut st);
        (ctx.original_caster_guid, ctx.effect_value) = (Some(master), eff_val);
        self.run_spell(Sh::EffectHit, &mut ctx);
        ctx.actions
    }

    fn run_aura(&self, hook: Ah, ctx: &mut AuraScriptCtxLikeCpp) {
        dispatch_aura_hook_with_registry_like_cpp(&self.reg, Some(&self.store), hook, ctx);
    }
}

fn player_snap(low: i64) -> UnitScriptSnapshotLikeCpp {
    let mut s = UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 571);
    (s.is_player, s.class_id, s.level, s.health, s.max_health) =
        (true, Class::Warrior as u8, 80, 20_000, 20_000);
    s
}

fn creature_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 571, entry, counter);
    let mut s = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 571);
    (s.entry, s.is_creature, s.level, s.health, s.max_health) = (entry, true, 80, 10_000, 10_000);
    s
}

fn assert_cast(act: &ScriptActionLikeCpp, c: ObjectGuid, t: ObjectGuid, spell: u32, flags: u32) {
    match act {
        ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id,
            triggered_flags,
            ..
        } => assert_eq!(
            (*caster, *target, *spell_id, *triggered_flags),
            (c, t, spell, flags)
        ),
        other => panic!("expected CastSpell({spell}), got {other:?}"),
    }
}

fn single_cast_spell(
    acts: &[ScriptActionLikeCpp],
    c: ObjectGuid,
    t: ObjectGuid,
    flags: u32,
) -> u32 {
    match acts {
        [
            ScriptActionLikeCpp::CastSpell {
                caster,
                target,
                spell_id,
                triggered_flags,
                ..
            },
        ] => {
            assert_eq!((*caster, *target, *triggered_flags), (c, t, flags));
            *spell_id
        }
        other => panic!("expected single CastSpell, got {other:?}"),
    }
}

fn assert_remove(act: &ScriptActionLikeCpp, exp_t: ObjectGuid, exp_spell: u32) {
    match act {
        ScriptActionLikeCpp::RemoveAura {
            target, spell_id, ..
        } => assert_eq!((*target, *spell_id), (exp_t, exp_spell)),
        other => panic!("expected RemoveAura({exp_spell}), got {other:?}"),
    }
}

#[test]
fn zones_c_registers_all_34_exact_script_names_kinds_and_no_duplicates() {
    let h = Harness::new();
    assert_eq!(SCRIPT_NAMES_C.len(), 34);
    assert_eq!(h.reg.len(), 34);

    let mut seen = HashSet::new();
    let (mut spells, mut auras, mut pairs) = (0usize, 0usize, 0usize);
    for &name in SCRIPT_NAMES_C {
        assert!(seen.insert(name), "duplicate Zones-C ScriptName: {name}");
        let (_, b) = h.reg.get(name).unwrap_or_else(|| panic!("missing: {name}"));
        assert_eq!(b.args, ScriptArgsLikeCpp::None);
        spells += usize::from(b.has_spell());
        auras += usize::from(b.has_aura());
        pairs += usize::from(b.has_spell() && b.has_aura());
    }
    assert_eq!((spells, auras, pairs), (29, 5, 0));
}

#[test]
fn grizzly_hills_shredder_and_infected_worgen_bite() {
    let h = Harness::new();
    let player = player_snap(35_001);
    let shredder = creature_snap(27_354, 35_001);
    let other_npc = creature_snap(10_001, 35_002);

    let mut st_ok = SpellCastScriptStateLikeCpp::default();
    let mut c_ok = SpellScriptCtxLikeCpp::new(48_610, shredder.clone(), None, &mut st_ok);
    h.run_spell(Sh::EffectHitTarget, &mut c_ok);
    assert_eq!(c_ok.state.guid_slot, Some(shredder.guid));
    assert_eq!(c_ok.state.flag_bits & 1, 1);

    for bad_caster in [&other_npc, &player] {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut c = SpellScriptCtxLikeCpp::new(48_610, bad_caster.clone(), None, &mut st);
        h.run_spell(Sh::EffectHitTarget, &mut c);
        assert_eq!(c.state.flag_bits, 0);
    }

    let mut low = AuraScriptCtxLikeCpp::new(53_094, 1, other_npc.guid, player.clone());
    low.stack_amount = 2;
    h.run_aura(Ah::AfterEffectApply, &mut low);
    assert!(low.actions.is_empty());

    let mut npc_bite = AuraScriptCtxLikeCpp::new(53_094, 1, other_npc.guid, other_npc.clone());
    npc_bite.stack_amount = 3;
    h.run_aura(Ah::AfterEffectApply, &mut npc_bite);
    assert!(npc_bite.actions.is_empty());

    let mut max = AuraScriptCtxLikeCpp::new(53_094, 1, other_npc.guid, player.clone());
    max.stack_amount = 3;
    h.run_aura(Ah::AfterEffectApply, &mut max);
    assert_eq!(max.actions.len(), 2);
    assert_remove(&max.actions[0], player.guid, 53_094);
    assert_cast(&max.actions[1], player.guid, player.guid, 53_095, TRIG);
}

#[test]
fn grizzly_hills_warhead_fuse_detonate_and_z_check() {
    let h = Harness::new();
    let player = player_snap(35_002);
    let other = creature_snap(10_002, 35_003);
    let mut rocket = creature_snap(27_693, 35_004);
    rocket.z = 120.0_f32;

    assert!(
        h.cast(Sh::EffectHitTarget, 49_107, &rocket, None)
            .is_empty()
    );
    let vf = h.cast_eff(Sh::EffectHitTarget, 49_107, 1, 0, &rocket, None);
    assert_eq!(vf.len(), 3);
    assert_cast(&vf[0], rocket.guid, rocket.guid, 61_678, TRIG);
    assert_cast(&vf[1], rocket.guid, rocket.guid, 49_331, TRIG);
    assert_cast(&vf[2], rocket.guid, rocket.guid, 49_181, TRIG);

    let bad_det = h.cast(Sh::EffectHitTarget, 49_250, &rocket, Some(&other));
    assert!(bad_det.is_empty());
    let mut rider = player.clone();
    rider.vehicle_guid = Some(rocket.guid);
    let (bunny_a, bunny_b) = (creature_snap(27_689, 35_005), creature_snap(27_689, 35_006));
    let mut st_det = SpellCastScriptStateLikeCpp::default();
    let mut det =
        SpellScriptCtxLikeCpp::new(49_250, rocket.clone(), Some(rider.clone()), &mut st_det);
    det.target_list = vec![bunny_a.guid, other.guid, bunny_b.guid];
    h.run_spell(Sh::EffectHitTarget, &mut det);
    assert_eq!(det.actions.len(), 5);
    assert!(matches!(
        det.actions[0],
        ScriptActionLikeCpp::EjectVehiclePassenger { vehicle_guid, seat_id: None } if vehicle_guid == rocket.guid
    ));
    assert!(matches!(
        det.actions[1],
        ScriptActionLikeCpp::KnockbackOrJump { target, horizontal_speed, vertical_speed, dest: None }
            if target == player.guid && (horizontal_speed - 3.0).abs() < 0.01 && (vertical_speed - 40.0).abs() < 0.01
    ));
    assert_cast(&det.actions[2], rocket.guid, player.guid, 66_154, TRIG);
    assert_cast(&det.actions[3], bunny_a.guid, bunny_a.guid, 49_290, TRIG);
    assert_cast(&det.actions[4], bunny_b.guid, bunny_b.guid, 49_290, TRIG);

    let mut z_app = AuraScriptCtxLikeCpp::new(61_678, 0, rocket.guid, rocket.clone());
    h.run_aura(Ah::OnEffectApply, &mut z_app);
    let mut z_same = AuraScriptCtxLikeCpp::new(61_678, 0, rocket.guid, rocket.clone());
    h.run_aura(Ah::OnEffectPeriodic, &mut z_same);
    let z_st0 = get_aura_script_state_like_cpp(rocket.guid, 61_678, rocket.guid).expect("z");
    assert!(z_same.prevent_default_action && (z_st0.flag_bits & 2) == 0);

    let mut moved = rocket.clone();
    moved.z = 123.5_f32;
    let mut z_diff = AuraScriptCtxLikeCpp::new(61_678, 0, rocket.guid, moved);
    h.run_aura(Ah::OnEffectPeriodic, &mut z_diff);
    let z_st = get_aura_script_state_like_cpp(rocket.guid, 61_678, rocket.guid).expect("z2");
    assert_eq!(
        (z_st.i32_slots[0], z_st.guid_slots[0], z_st.flag_bits & 2),
        (0, Some(rocket.guid), 2)
    );
    let mut z_rem = AuraScriptCtxLikeCpp::new(61_678, 0, rocket.guid, rocket.clone());
    h.run_aura(Ah::AfterEffectRemove, &mut z_rem);
    assert!(get_aura_script_state_like_cpp(rocket.guid, 61_678, rocket.guid).is_none());

    let mut no_veh = AuraScriptCtxLikeCpp::new(49_181, 0, rocket.guid, player.clone());
    h.run_aura(Ah::OnEffectRemove, &mut no_veh);
    assert!(get_aura_script_state_like_cpp(player.guid, 49_181, rocket.guid).is_none());

    let mut fuse_ok = AuraScriptCtxLikeCpp::new(49_181, 0, rocket.guid, rider);
    h.run_aura(Ah::OnEffectRemove, &mut fuse_ok);
    let f_st = get_aura_script_state_like_cpp(player.guid, 49_181, rocket.guid).expect("fuse");
    assert_eq!(
        (f_st.i32_slots[0], f_st.guid_slots[0], f_st.flag_bits & 1),
        (0, Some(rocket.guid), 1)
    );
    cleanup_all_aura_states_for_unit_like_cpp(player.guid);
    cleanup_all_aura_states_for_unit_like_cpp(rocket.guid);
}

#[test]
fn howling_fjord_abomination_and_rivenwood_captives() {
    let h = Harness::new();
    let player = player_snap(35_010);
    let abom = creature_snap(24_183, 35_010);
    let cocoon = creature_snap(24_200, 35_011);

    assert!(h.cast(Sh::EffectHitTarget, 43_393, &abom, None).is_empty());
    let ping = h.cast(Sh::EffectHitTarget, 43_393, &abom, Some(&player));
    assert_cast(&ping[0], player.guid, player.guid, 42_168, 0);

    let fx = h.cast(Sh::EffectHit, 42_268, &abom, None);
    assert_eq!(fx.len(), 21);
    for act in &fx[0..11] {
        assert_cast(act, abom.guid, abom.guid, 42_266, 0);
    }
    for act in &fx[11..17] {
        assert_cast(act, abom.guid, abom.guid, 42_267, 0);
    }
    for act in &fx[17..21] {
        assert_cast(act, abom.guid, abom.guid, 42_274, 0);
    }

    let empty = h.cast(Sh::EffectHitTarget, 43_288, &player, None);
    assert!(empty.is_empty());
    let not_on = h.cast(Sh::EffectHitTarget, 43_288, &player, Some(&cocoon));
    let id = single_cast_spell(&not_on, cocoon.guid, player.guid, TRIG);
    assert!((43_275..=43_285).contains(&id));

    let (mut saw_mob, mut saw_scout) = (false, false);
    for _ in 0..120 {
        let on_q = h.cast(Sh::EffectHitTarget, 43_287, &player, Some(&cocoon));
        let sid = single_cast_spell(&on_q, cocoon.guid, player.guid, TRIG);
        if (43_275..=43_285).contains(&sid) {
            saw_mob = true;
        } else if sid == 43_289 {
            saw_scout = true;
        } else {
            panic!("unexpected rivenwood spell {sid}");
        }
        if saw_mob && saw_scout {
            break;
        }
    }
    assert!(saw_mob && saw_scout);
}

#[test]
fn howling_fjord_cleansing_and_way_to_his_heart() {
    let h = Harness::new();
    let mut player = player_snap(35_020);
    let summon = creature_snap(27_897, 35_020);
    let fizzle = Some(SpellCastResult::Fizzle as u8);

    assert_eq!(h.check_cast(43_365, &summon, Some(&summon), 0).0, None);
    assert_eq!(h.check_cast(43_365, &summon, Some(&player), 0).0, fizzle);
    assert_eq!(h.check_cast(43_365, &summon, Some(&player), 11_322).0, None);
    player.active_aura_spell_ids.push(61_720);
    assert_eq!(
        h.check_cast(43_365, &summon, Some(&player), 11_317).0,
        fizzle
    );

    let hit = h.cast(Sh::EffectHitTarget, 43_365, &summon, Some(&player));
    assert_cast(&hit[0], player.guid, player.guid, 43_351, TRIG);

    let mut soul_app = AuraScriptCtxLikeCpp::new(43_351, 0, player.guid, player.clone());
    h.run_aura(Ah::AfterEffectApply, &mut soul_app);
    assert_eq!(soul_app.amount, i32::from(UnitStandStateType::Sit as u8));
    let mut soul_rem = AuraScriptCtxLikeCpp::new(43_351, 0, player.guid, player.clone());
    h.run_aura(Ah::AfterEffectRemove, &mut soul_rem);
    assert_eq!(soul_rem.amount, i32::from(UnitStandStateType::Stand as u8));
    assert_cast(&soul_rem.actions[0], player.guid, player.guid, 50_167, TRIG);
    assert_cast(&soul_rem.actions[1], player.guid, player.guid, 61_720, TRIG);
    cleanup_all_aura_states_for_unit_like_cpp(player.guid);

    let mirror = h.cast(Sh::EffectHitTarget, 50_217, &summon, Some(&player));
    assert_cast(&mirror[0], player.guid, player.guid, 50_218, 0);

    assert!(
        h.cast_on_master(50_238, &player, player.guid, 50_239)
            .is_empty()
    );
    let death = h.cast_on_master(50_238, &summon, player.guid, 50_239);
    assert_cast(&death[0], player.guid, player.guid, 50_239, 0);

    let (mut saw_fish, mut saw_shark) = (false, false);
    for _ in 0..120 {
        let net = h.cast(Sh::EffectHit, 21_014, &player, None);
        match single_cast_spell(&net, player.guid, player.guid, TRIG) {
            12_602 => saw_fish = true,
            20_713 => saw_shark = true,
            other => panic!("unexpected net spell {other}"),
        }
        if saw_fish && saw_shark {
            break;
        }
    }
    assert!(saw_fish && saw_shark);

    let rev0 = h.cast_eff(Sh::EffectHitTarget, 44_455, 0, 0, &player, Some(&summon));
    assert!(rev0.is_empty());
    let rev = h.cast_eff(
        Sh::EffectHitTarget,
        44_455,
        0,
        44_456,
        &player,
        Some(&summon),
    );
    assert_cast(&rev[0], summon.guid, player.guid, 44_456, TRIG);

    assert!(
        h.cast_on_master(44_462, &player, player.guid, 44_463)
            .is_empty()
    );
    let qc = h.cast_on_master(44_462, &summon, player.guid, 44_463);
    assert_cast(&qc[0], player.guid, player.guid, 44_463, TRIG);
}

#[test]
fn icecrown_all_7_scripts() {
    let h = Harness::new();
    let mut player = player_snap(35_030);
    (player.x, player.y, player.z) = (100.0, 200.0, 50.0);
    let npc = creature_snap(29_747, 35_030);

    let oc_bad = h.cast_eff(Sh::EffectHitTarget, 55_288, 0, 55_289, &npc, Some(&npc));
    assert!(oc_bad.is_empty());
    let oc = h.cast_eff(Sh::EffectHitTarget, 55_288, 0, 55_289, &npc, Some(&player));
    assert_cast(&oc[0], player.guid, player.guid, 55_289, 0);

    let mut st_d0 = SpellCastScriptStateLikeCpp::default();
    let mut d0 = SpellScriptCtxLikeCpp::new(66_411, player.clone(), None, &mut st_d0);
    h.run_spell(Sh::DestinationTargetSelect, &mut d0);
    let (dx, dy, dz) = d0.hit_dest.expect("tualiq dest");
    assert!((dx - 100.0).abs() < 0.01 && (dy - 200.0).abs() < 0.01 && (dz - 80.0).abs() < 0.01);
    let mut st_d1 = SpellCastScriptStateLikeCpp::default();
    let mut d1 = SpellScriptCtxLikeCpp::new(66_411, player.clone(), None, &mut st_d1);
    d1.effect_index = 1;
    h.run_spell(Sh::DestinationTargetSelect, &mut d1);
    assert!(d1.hit_dest.is_none());

    let (mut saw_worm, mut saw_mole) = (false, false);
    for _ in 0..80 {
        let drum = h.cast(Sh::OnCast, 66_512, &player, None);
        match single_cast_spell(&drum, player.guid, player.guid, TRIG) {
            66_510 => saw_worm = true,
            66_492 => saw_mole = true,
            other => panic!("unexpected drum spell {other}"),
        }
        if saw_worm && saw_mole {
            break;
        }
    }
    assert!(saw_worm && saw_mole);

    let chum = h.cast(Sh::EffectHit, 66_741, &player, None);
    let chum_id = single_cast_spell(&chum, player.guid, player.guid, 0);
    assert!((66_737..=66_740).contains(&chum_id));

    let mut eye_npc = AuraScriptCtxLikeCpp::new(25_732, 0, npc.guid, npc.clone());
    h.run_aura(Ah::AfterEffectApply, &mut eye_npc);
    assert!(get_aura_script_state_like_cpp(npc.guid, 25_732, npc.guid).is_none());
    let mut eye_app = AuraScriptCtxLikeCpp::new(25_732, 0, player.guid, player.clone());
    h.run_aura(Ah::AfterEffectApply, &mut eye_app);
    let st = get_aura_script_state_like_cpp(player.guid, 25_732, player.guid).expect("whisper");
    assert_eq!(
        (st.i32_slots[0], st.i32_slots[1]),
        (31_493, i32::from(ChatMsg::RaidBossWhisper as i8))
    );
    let mut eye_rem = AuraScriptCtxLikeCpp::new(25_732, 0, player.guid, player.clone());
    h.run_aura(Ah::AfterEffectRemove, &mut eye_rem);
    assert!(get_aura_script_state_like_cpp(player.guid, 25_732, player.guid).is_none());
    assert_cast(&eye_rem.actions[0], player.guid, player.guid, 57_891, TRIG);
    assert_cast(&eye_rem.actions[1], player.guid, player.guid, 57_885, TRIG);

    let kc0 = h.cast(Sh::EffectHitTarget, 57_884, &npc, Some(&player));
    assert!(kc0.is_empty());
    let kc = h.cast_eff(Sh::EffectHitTarget, 57_884, 1, 0, &npc, Some(&player));
    assert_remove(&kc[0], player.guid, 57_889);

    let fc0 = h.cast_eff(Sh::EffectHitTarget, 56_515, 0, 0, &player, Some(&npc));
    assert!(fc0.is_empty());
    let fc = h.cast_eff(Sh::EffectHitTarget, 56_515, 0, 56_516, &player, Some(&npc));
    assert_cast(&fc[0], npc.guid, player.guid, 56_516, TRIG);
}

#[test]
fn sholazar_detonate_and_lifewarden_scripts() {
    let h = Harness::new();
    let player = player_snap(35_040);
    let helice = creature_snap(28_787, 35_040);
    let trigger = creature_snap(28_800, 35_041);

    let mut st_d1 = SpellCastScriptStateLikeCpp::default();
    let mut d1 =
        SpellScriptCtxLikeCpp::new(52_369, helice.clone(), Some(trigger.clone()), &mut st_d1);
    h.run_spell(Sh::EffectHitTarget, &mut d1);
    h.run_spell(Sh::AfterHit, &mut d1);
    assert_cast(&d1.actions[0], trigger.guid, trigger.guid, 46_419, 0);
    assert_eq!(
        (
            d1.state.i32_slots[0],
            d1.state.i32_slots[1],
            d1.state.i32_slots[2]
        ),
        (67, 20_000, 3)
    );
    assert_eq!(d1.state.flag_bits & 0b11, 0b11);

    let mut st_d2 = SpellCastScriptStateLikeCpp::default();
    let mut d2 = SpellScriptCtxLikeCpp::new(52_371, helice, Some(trigger.clone()), &mut st_d2);
    h.run_spell(Sh::EffectHitTarget, &mut d2);
    assert_cast(&d2.actions[0], trigger.guid, trigger.guid, 46_419, 0);
    assert_eq!(d2.state.i32_slots[0], 68);

    let mut far = creature_snap(28_563, 35_042);
    far.x = 120.0;
    let mut st_far = SpellCastScriptStateLikeCpp::default();
    let mut lw_far = SpellScriptCtxLikeCpp::new(51_957, player.clone(), Some(far), &mut st_far);
    h.run_spell(Sh::EffectHit, &mut lw_far);
    assert!(lw_far.prevent_default_effect && lw_far.actions.is_empty());

    let presence = creature_snap(28_563, 35_043);
    let servant = creature_snap(28_320, 35_044);
    let saboteur = creature_snap(28_538, 35_045);
    let mut st_lw = SpellCastScriptStateLikeCpp::default();
    let mut lw = SpellScriptCtxLikeCpp::new(51_957, player, Some(presence.clone()), &mut st_lw);
    lw.target_list = vec![servant.guid, saboteur.guid];
    h.run_spell(Sh::EffectHit, &mut lw);
    assert!(lw.prevent_default_effect && lw.actions.len() == 6);
    assert_cast(&lw.actions[0], presence.guid, presence.guid, 51_318, TRIG);
    assert_cast(&lw.actions[1], servant.guid, servant.guid, 51_335, TRIG);
    assert_cast(&lw.actions[2], servant.guid, servant.guid, 48_195, 0);
    assert_cast(&lw.actions[3], servant.guid, servant.guid, 52_948, 0);
    assert!(matches!(
        lw.actions[4],
        ScriptActionLikeCpp::AddThreat { creature, target, .. } if creature == servant.guid && target == saboteur.guid
    ));
    assert_cast(&lw.actions[5], presence.guid, saboteur.guid, 51_395, 0);
}

#[test]
fn sholazar_shoot_rjr_check_cast_outcomes_and_fallthrough() {
    let h = Harness::new();
    let player = player_snap(35_046);
    let other = creature_snap(28_801, 35_046);
    let wilhelm = creature_snap(28_054, 35_047);
    let apple = creature_snap(28_053, 35_048);
    let drostan = creature_snap(28_328, 35_049);
    let crunchy = creature_snap(28_346, 35_050);
    let bird = creature_snap(28_093, 35_051);

    assert_eq!(
        h.check_cast(51_330, &player, Some(&other), 0),
        (Some(SpellCastResult::CustomError as u8), Some(27))
    );
    assert_eq!(
        h.check_cast(51_330, &player, Some(&wilhelm), 0),
        (None, None)
    );
    let no_npcs = h.cast(Sh::EffectHitTarget, 51_330, &player, Some(&wilhelm));
    assert!(no_npcs.is_empty());

    let (mut saw_miss, mut saw_hit, mut saw_bird) = (false, false, false);
    for _ in 0..240 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx =
            SpellScriptCtxLikeCpp::new(51_330, player.clone(), Some(wilhelm.clone()), &mut st);
        ctx.target_list = vec![apple.guid, drostan.guid, crunchy.guid, bird.guid];
        h.run_spell(Sh::EffectHitTarget, &mut ctx);
        match ctx.state.i32_slots[0] {
            0 => {
                assert_cast(&ctx.actions[0], player.guid, wilhelm.guid, 51_332, 0);
                saw_miss = true;
            }
            1 => {
                assert_cast(&ctx.actions[0], player.guid, apple.guid, 51_331, 0);
                assert_cast(&ctx.actions[1], apple.guid, apple.guid, 51_371, 0);
                assert!(matches!(
                    ctx.actions[2],
                    ScriptActionLikeCpp::KillCredit { player: p, creature_entry: 28_053 } if p == player.guid
                ));
                saw_hit = true;
            }
            2 => {
                assert_cast(&ctx.actions[0], player.guid, bird.guid, 51_366, 0);
                assert_cast(&ctx.actions[1], bird.guid, bird.guid, 51_369, 0);
                assert!(matches!(
                    ctx.actions[2],
                    ScriptActionLikeCpp::ModifyHealth { target, delta } if target == bird.guid && delta < 0
                ));
                saw_bird = true;
            }
            other_ev => panic!("unexpected RJR event {other_ev}"),
        }
        if saw_miss && saw_hit && saw_bird {
            break;
        }
    }
    assert!(saw_miss && saw_hit && saw_bird);

    for _ in 0..60 {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx =
            SpellScriptCtxLikeCpp::new(51_330, player.clone(), Some(wilhelm.clone()), &mut st);
        ctx.target_list = vec![apple.guid, drostan.guid];
        h.run_spell(Sh::EffectHitTarget, &mut ctx);
        assert!(matches!(ctx.state.i32_slots[0], 0 | 1));
    }
}

#[test]
fn sholazar_deathbolt_sputum_cleansing_lightning_and_flight() {
    let h = Harness::new();
    let mut player = player_snap(35_055);
    let npc = creature_snap(28_400, 35_055);

    let bolt = h.cast(Sh::EffectHitTarget, 51_854, &npc, Some(&player));
    assert_cast(&bolt[0], npc.guid, player.guid, 51_855, TRIG);
    let mut warded = player.clone();
    warded.active_aura_spell_ids.push(51_845);
    let reflect = h.cast(Sh::EffectHitTarget, 51_854, &npc, Some(&warded));
    assert_cast(&reflect[0], warded.guid, npc.guid, 51_856, TRIG);

    let aura_err = Some(SpellCastResult::CasterAurastate as u8);
    assert_eq!(h.check_cast(52_308, &player, None, 0).0, aura_err);
    player.active_aura_spell_ids.push(52_307);
    assert_eq!(h.check_cast(52_308, &player, None, 0).0, None);
    let sp_hit = h.cast_eff(Sh::EffectHit, 52_308, 0, 52_306, &player, None);
    assert_cast(&sp_hit[0], player.guid, player.guid, 52_306, 0);

    assert!(h.cast(Sh::EffectHit, 52_306, &player, None).is_empty());
    let col = h.cast_eff(Sh::EffectHit, 52_306, 1, 0, &player, None);
    assert_remove(&col[0], player.guid, 52_307);

    for (area, expected) in [
        (4_385, Some(52_954)),
        (4_290, Some(52_958)),
        (4_388, Some(52_959)),
        (9_999, None),
    ] {
        let mut singer = player.clone();
        singer.area_id = area;
        let acts = h.cast(Sh::EffectHit, 52_941, &singer, None);
        if let Some(id) = expected {
            assert_cast(&acts[0], singer.guid, singer.guid, id, 0);
        } else {
            assert!(acts.is_empty());
        }
    }

    assert!(h.cast(Sh::EffectHitTarget, 53_062, &npc, None).is_empty());
    let strike = h.cast(Sh::EffectHitTarget, 53_062, &npc, Some(&player));
    assert_cast(&strike[0], player.guid, player.guid, 53_067, 0);

    let mut st_p = SpellCastScriptStateLikeCpp::default();
    let mut fl_p = SpellScriptCtxLikeCpp::new(51_071, player, None, &mut st_p);
    fl_p.effect_value = 28_123;
    h.run_spell(Sh::EffectHit, &mut fl_p);
    assert_eq!(fl_p.state.flag_bits, 0);

    let mut st_c = SpellCastScriptStateLikeCpp::default();
    let mut fl_c = SpellScriptCtxLikeCpp::new(51_071, npc.clone(), None, &mut st_c);
    fl_c.effect_value = 28_123;
    h.run_spell(Sh::EffectHit, &mut fl_c);
    assert_eq!(fl_c.state.guid_slot, Some(npc.guid));
    assert_eq!(fl_c.state.i32_slots[0], 28_123);
    assert_eq!(
        fl_c.state.i32_slots[1],
        i32::from(ChatMsg::MonsterSay as i8)
    );
    assert_ne!(fl_c.state.flag_bits & 1, 0);
}
