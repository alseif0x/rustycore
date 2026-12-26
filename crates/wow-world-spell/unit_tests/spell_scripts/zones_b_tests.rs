// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all `44` Zone Shard B `SpellScript` + `AuraScript`
//! registrations (Outland `16`, Borean Tundra `14`, Dragonblight `14`).

use std::collections::HashSet;

use wow_constants::ChatMsg;
use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::zones::{SCRIPT_NAMES_B, register_b};
use crate::spell_scripts::{
    AuraHookKindLikeCpp as Ah, AuraScriptCtxLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellCastScriptStateLikeCpp, SpellHookKindLikeCpp as Sh, SpellScriptCtxLikeCpp,
    SpellScriptRegistryLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_all_aura_states_for_unit_like_cpp, dispatch_aura_hook_with_registry_like_cpp,
    dispatch_spell_hook_with_registry_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};

const STORE_PAIRS: &[(u32, &str)] = &[
    // Outland (16)
    (37_408, "spell_oscillating_field"),
    (39_190, "spell_hellfire_peninsula_send_vengeance"),
    (39_202, "spell_hellfire_peninsula_send_vengeance_to_player"),
    (31_959, "spell_nagrand_fire_bomb_target_summon_trigger"),
    (31_960, "spell_nagrand_fire_bomb_target_summon_effect"),
    (31_961, "spell_nagrand_fire_bomb_damage_missile"),
    (38_920, "spell_detonate_teleporter"),
    (38_790, "spell_unlocking_zuluheds_chains"),
    (38_224, "spell_shadowmoon_illidari_agent_illusion"),
    (38_223, "spell_shadowmoon_quest_credit_crazed_colossus"),
    (40_655, "spell_skyguard_flare"),
    (38_949, "spell_terokkar_free_webbed"),
    (38_950, "spell_terokkar_free_webbed_on_quest"),
    (
        48_917,
        "spell_terokkar_shadowy_disguise_cast_from_questgiver",
    ),
    (32_756, "spell_terokkar_shadowy_disguise"),
    (32_780, "spell_terokkar_cancel_shadowy_disguise"),
    // Northrend: Borean Tundra (14)
    (45_625, "spell_arcane_chains_character_force_cast"),
    (46_620, "spell_red_dragonblood"),
    (46_374, "spell_windsoul_totem_aura"),
    (45_997, "spell_q11719_bloodspore_ruination_45997"),
    (45_668, "spell_q11653_shortening_blaster"),
    (
        45_516,
        "spell_borean_tundra_nerubar_web_random_unit_not_on_quest",
    ),
    (
        45_515,
        "spell_borean_tundra_nerubar_web_random_unit_not_on_quest_dummy",
    ),
    (
        45_535,
        "spell_borean_tundra_nerubar_web_random_unit_on_quest_dummy",
    ),
    (45_522, "spell_borean_tundra_dispel_freed_soldier_debuff"),
    (45_877, "spell_borean_tundra_deliver_kodo"),
    (48_204, "spell_borean_tundra_kodo_delivered"),
    (45_634, "spell_borean_tundra_neural_needle"),
    (48_252, "spell_borean_tundra_prototype_neural_needle"),
    (45_449, "spell_borean_tundra_arcane_prisoner_rescue"),
    // Northrend: Dragonblight (14)
    (47_575, "spell_q12096_q12092_dummy"),
    (47_530, "spell_q12096_q12092_bark"),
    (47_304, "spell_dragonblight_warsong_battle_standard"),
    (49_686, "spell_dragonblight_moti_mirror_image_script_effect"),
    (
        50_020,
        "spell_dragonblight_moti_hourglass_cast_see_invis_on_master",
    ),
    (49_550, "spell_dragonblight_call_out_injured_soldier"),
    (48_603, "spell_dragonblight_high_executor_branding_iron"),
    (48_692, "spell_dragonblight_cancel_banshees_magic_mirror"),
    (
        48_762,
        "spell_dragonblight_scarlet_raven_priest_image_master",
    ),
    (
        48_769,
        "spell_dragonblight_cancel_scarlet_raven_priest_image",
    ),
    (48_347, "spell_dragonblight_bombard_the_ballistae_fx_master"),
    (47_097, "spell_dragonblight_surge_needle_teleporter"),
    (47_703, "spell_dragonblight_fill_blood_unholy_frost_gem"),
    (47_724, "spell_dragonblight_fill_blood_unholy_frost_gem"),
    (50_252, "spell_dragonblight_fill_blood_unholy_frost_gem"),
    (47_447, "spell_dragonblight_corrosive_spit"),
];

const AURA_SCRIPT_NAMES: &[&str] = &[
    "spell_shadowmoon_illidari_agent_illusion",
    "spell_terokkar_shadowy_disguise",
    "spell_red_dragonblood",
    "spell_windsoul_totem_aura",
    "spell_dragonblight_corrosive_spit",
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

    fn cast0(
        &self,
        hook: Sh,
        spell_id: u32,
        caster: &UnitScriptSnapshotLikeCpp,
        target: Option<&UnitScriptSnapshotLikeCpp>,
    ) -> Vec<ScriptActionLikeCpp> {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx =
            SpellScriptCtxLikeCpp::new(spell_id, caster.clone(), target.cloned(), &mut st);
        self.spell(hook, &mut ctx);
        ctx.actions
    }
}

fn player_snap(low: i64) -> UnitScriptSnapshotLikeCpp {
    let mut snap =
        UnitScriptSnapshotLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 530);
    snap.is_player = true;
    snap.is_alive = true;
    snap
}

fn creature_snap(entry: u32, counter: i64) -> UnitScriptSnapshotLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 530, entry, counter);
    let mut snap = UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, 530);
    snap.entry = entry;
    snap.is_creature = true;
    snap.is_alive = true;
    snap
}

fn aura_ctx(
    spell_id: u32,
    effect_index: u8,
    caster: ObjectGuid,
    owner: &UnitScriptSnapshotLikeCpp,
) -> AuraScriptCtxLikeCpp {
    AuraScriptCtxLikeCpp::new(spell_id, effect_index, caster, owner.clone())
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

fn remove_info(action: &ScriptActionLikeCpp) -> (ObjectGuid, u32) {
    match action {
        ScriptActionLikeCpp::RemoveAura {
            target, spell_id, ..
        } => (*target, *spell_id),
        other => panic!("expected RemoveAura, got {other:?}"),
    }
}

#[test]
fn zones_b_registers_all_44_exact_script_names_kinds_and_no_duplicates() {
    let h = Harness::new();
    assert_eq!(SCRIPT_NAMES_B.len(), 44);
    assert_eq!(h.reg.len(), 44);

    let mut seen = HashSet::new();
    for &name in SCRIPT_NAMES_B {
        assert!(seen.insert(name), "duplicate Zone B ScriptName: {name}");
        assert!(h.reg.contains(name), "missing Zone B ScriptName: {name}");
    }
    assert!(!h.reg.contains("spell_shredder_delivery"));
    assert!(!h.reg.contains("spell_wintergrasp_force_building"));

    let aura_names: HashSet<&str> = AURA_SCRIPT_NAMES.iter().copied().collect();
    assert_eq!(aura_names.len(), 5);
    for &name in SCRIPT_NAMES_B {
        let (_, binding) = h.reg.get(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(binding.has_aura(), aura_names.contains(name), "{name}");
        assert_eq!(binding.has_spell(), !aura_names.contains(name), "{name}");
        assert_eq!(binding.args, ScriptArgsLikeCpp::None, "{name}");
    }
}

#[test]
fn outland_blades_edge_hellfire_and_nagrand_scripts() {
    let h = Harness::new();
    let mut p = player_snap(31_001);
    let summon = creature_snap(22_507, 1);

    p.active_aura_stacks.push((37_408, 5));
    let osc = h.cast0(Sh::EffectHitTarget, 37_408, &summon, Some(&p));
    assert_eq!(
        osc,
        vec![ScriptActionLikeCpp::AreaExploredOrEventHappens {
            player: p.guid,
            quest_id: 10_594,
        }]
    );
    let mut osc_not_inc = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..Default::default()
    };
    let mut osc_ctx =
        SpellScriptCtxLikeCpp::new(37_408, summon.clone(), Some(p.clone()), &mut osc_not_inc);
    h.spell(Sh::EffectHitTarget, &mut osc_ctx);
    assert!(osc_ctx.actions.is_empty());
    let p_low = player_snap(31_002);
    assert!(
        h.cast0(Sh::EffectHitTarget, 37_408, &summon, Some(&p_low))
            .is_empty()
    );

    let mut st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(p.guid),
        ..Default::default()
    };
    let mut sv = SpellScriptCtxLikeCpp::new(39_190, p.clone(), Some(summon.clone()), &mut st);
    h.spell(Sh::EffectHitTarget, &mut sv);
    assert_eq!(
        cast_info(&sv.actions[0]),
        (summon.guid, p.guid, 39_202, TRIGGERED_FULL_MASK_LIKE_CPP)
    );
    assert!(
        h.cast0(Sh::EffectHitTarget, 39_190, &p, Some(&summon))
            .is_empty()
    );

    let svp = h.cast0(Sh::EffectHitTarget, 39_202, &summon, Some(&p));
    assert_eq!(
        cast_info(&svp[0]),
        (p.guid, p.guid, 39_206, TRIGGERED_FULL_MASK_LIKE_CPP)
    );

    let mut st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(p.guid),
        ..Default::default()
    };
    let mut fb_trig = SpellScriptCtxLikeCpp::new(31_959, summon.clone(), None, &mut st);
    h.spell(Sh::EffectHit, &mut fb_trig);
    assert_eq!(
        cast_info(&fb_trig.actions[0]),
        (summon.guid, p.guid, 31_960, 0)
    );
    assert!(h.cast0(Sh::EffectHit, 31_959, &p, None).is_empty());

    let fb_eff = h.cast0(Sh::EffectHitTarget, 31_960, &summon, Some(&p));
    assert_eq!(cast_info(&fb_eff[0]), (p.guid, summon.guid, 31_961, 0));

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut fb_mis = SpellScriptCtxLikeCpp::new(31_961, p.clone(), Some(summon.clone()), &mut st);
    fb_mis.effect_index = 2;
    h.spell(Sh::EffectHitTarget, &mut fb_mis);
    assert_eq!(
        cast_info(&fb_mis.actions[0]),
        (summon.guid, summon.guid, 31_963, 0)
    );
    assert_eq!(
        cast_info(&fb_mis.actions[1]),
        (summon.guid, summon.guid, 34_658, 0)
    );
    assert!(
        h.cast0(Sh::EffectHitTarget, 31_961, &p, Some(&summon))
            .is_empty()
    );
}

#[test]
fn outland_netherstorm_and_shadowmoon_scripts() {
    let h = Harness::new();
    let p = player_snap(31_010);
    let pet = creature_snap(22_340, 2);

    for (entry, expected) in [
        (22_348_u32, Some(38_982_u32)),
        (22_351, Some(38_983)),
        (22_350, Some(38_984)),
        (99_999, None),
    ] {
        let tele = creature_snap(entry, 3);
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut ctx = SpellScriptCtxLikeCpp::new(38_920, pet.clone(), Some(tele), &mut st);
        ctx.effect_index = 2;
        ctx.original_caster_guid = Some(p.guid);
        h.spell(Sh::EffectHitTarget, &mut ctx);
        if let Some(exp) = expected {
            assert_eq!(cast_info(&ctx.actions[0]), (p.guid, p.guid, exp, 0));
        } else {
            assert!(ctx.actions.is_empty());
        }
    }
    let tele = creature_snap(22_348, 9);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut plr_caster = SpellScriptCtxLikeCpp::new(38_920, p.clone(), Some(tele), &mut st);
    plr_caster.effect_index = 2;
    plr_caster.original_caster_guid = Some(p.guid);
    h.spell(Sh::EffectHitTarget, &mut plr_caster);
    assert!(plr_caster.actions.is_empty());

    let mut karynaku = creature_snap(22_112, 4);
    karynaku.x = 10.0;
    let kc = h.cast0(Sh::AfterHit, 38_790, &p, Some(&karynaku));
    assert_eq!(
        kc,
        vec![ScriptActionLikeCpp::KillCredit {
            player: p.guid,
            creature_entry: 22_112,
        }]
    );
    karynaku.x = 25.0;
    assert!(
        h.cast0(Sh::AfterHit, 38_790, &p, Some(&karynaku))
            .is_empty()
    );

    let mut ill_m = aura_ctx(38_224, 0, p.guid, &p);
    h.aura(Ah::AfterEffectApply, &mut ill_m);
    assert_eq!(cast_info(&ill_m.actions[0]), (p.guid, p.guid, 38_225, 0));
    let mut ill_f = aura_ctx(38_224, 0, p.guid, &p);
    ill_f.amount = 1;
    h.aura(Ah::AfterEffectApply, &mut ill_f);
    assert_eq!(cast_info(&ill_f.actions[0]), (p.guid, p.guid, 38_227, 0));
    let mut ill_mob = aura_ctx(38_224, 0, p.guid, &pet);
    h.aura(Ah::AfterEffectApply, &mut ill_mob);
    assert!(ill_mob.actions.is_empty());
    let mut ill_rem = aura_ctx(38_224, 0, p.guid, &p);
    h.aura(Ah::AfterEffectRemove, &mut ill_rem);
    assert_eq!(remove_info(&ill_rem.actions[0]), (p.guid, 38_225));
    assert_eq!(remove_info(&ill_rem.actions[1]), (p.guid, 38_227));

    let mut p_col = p.clone();
    p_col.active_aura_spell_ids.push(38_225);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut col = SpellScriptCtxLikeCpp::new(38_223, pet.clone(), Some(p_col), &mut st);
    col.effect_value = 38_225;
    h.spell(Sh::EffectHitTarget, &mut col);
    assert_eq!(cast_info(&col.actions[0]), (p.guid, p.guid, 38_228, 0));
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut col_miss = SpellScriptCtxLikeCpp::new(38_223, pet, Some(p.clone()), &mut st);
    col_miss.effect_value = 38_225;
    h.spell(Sh::EffectHitTarget, &mut col_miss);
    assert!(col_miss.actions.is_empty());
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}

#[test]
fn outland_terokkar_forest_scripts() {
    let h = Harness::new();
    let p = player_snap(31_015);
    let npc = creature_snap(22_340, 10);

    let mut st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        f32_slots: [42.5, 0.0],
        ..Default::default()
    };
    let mut flare = SpellScriptCtxLikeCpp::new(40_655, p.clone(), None, &mut st);
    flare.hit_dest = Some((10.0, 20.0, 99.0));
    h.spell(Sh::DestinationTargetSelect, &mut flare);
    let (fx, fy, fz) = flare.hit_dest.expect("dest set");
    assert!((fx - 10.0).abs() < 1e-4 && (fy - 20.0).abs() < 1e-4 && (fz - 42.5).abs() < 1e-4);

    let fw = h.cast0(Sh::EffectHit, 38_949, &npc, None);
    assert!([38_953, 38_955, 38_956, 38_957, 38_958].contains(&cast_info(&fw[0]).2));
    let fwq = h.cast0(Sh::EffectHitTarget, 38_950, &npc, Some(&p));
    let (fwq_c, fwq_t, fwq_s, _) = cast_info(&fwq[0]);
    assert!(
        (fwq_c == npc.guid
            && fwq_t == npc.guid
            && [38_953, 38_955, 38_956, 38_957, 38_958].contains(&fwq_s))
            || (fwq_c == p.guid && fwq_t == npc.guid && fwq_s == 38_978)
    );

    let qg = h.cast0(Sh::EffectHitTarget, 48_917, &npc, Some(&p));
    assert_eq!(cast_info(&qg[0]), (p.guid, p.guid, 32_756, 0));

    let mut sd_m = aura_ctx(32_756, 0, p.guid, &p);
    h.aura(Ah::AfterEffectApply, &mut sd_m);
    assert_eq!(cast_info(&sd_m.actions[0]), (p.guid, p.guid, 38_080, 0));
    let mut sd_f = aura_ctx(32_756, 0, p.guid, &p);
    sd_f.amount = 1;
    h.aura(Ah::AfterEffectApply, &mut sd_f);
    assert_eq!(cast_info(&sd_f.actions[0]), (p.guid, p.guid, 38_081, 0));
    let mut sd_rem = aura_ctx(32_756, 0, p.guid, &p);
    h.aura(Ah::AfterEffectRemove, &mut sd_rem);
    assert_eq!(remove_info(&sd_rem.actions[0]), (p.guid, 38_080));
    assert_eq!(remove_info(&sd_rem.actions[1]), (p.guid, 38_081));

    let cancel = h.cast0(Sh::EffectHitTarget, 32_780, &npc, Some(&p));
    assert_eq!(remove_info(&cancel[0]), (p.guid, 32_756));
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}

#[test]
fn borean_tundra_chains_dragonblood_windsoul_bloodspore_and_blaster() {
    let h = Harness::new();
    let p = player_snap(31_020);
    let mob = creature_snap(25_316, 1);
    let drake = creature_snap(26_127, 2);

    let ac = h.cast0(Sh::EffectHitTarget, 45_625, &mob, Some(&p));
    assert_eq!(cast_info(&ac[0]), (p.guid, mob.guid, 45_626, 0));

    let mut rd_exp = aura_ctx(46_620, 0, p.guid, &drake);
    rd_exp.remove_mode = 5;
    h.aura(Ah::AfterEffectRemove, &mut rd_exp);
    assert_eq!(
        cast_info(&rd_exp.actions[0]),
        (drake.guid, drake.guid, 46_675, TRIGGERED_FULL_MASK_LIKE_CPP)
    );
    assert_eq!(
        cast_info(&rd_exp.actions[1]),
        (p.guid, p.guid, 46_691, TRIGGERED_FULL_MASK_LIKE_CPP)
    );
    let rd_st = get_aura_script_state_like_cpp(drake.guid, 46_620, p.guid).expect("rd state");
    assert_eq!((rd_st.i32_slots[0], rd_st.i32_slots[1]), (35, 180_000));
    let mut rd_def = aura_ctx(46_620, 0, p.guid, &drake);
    rd_def.remove_mode = 1;
    h.aura(Ah::AfterEffectRemove, &mut rd_def);
    assert!(rd_def.actions.is_empty());
    cleanup_all_aura_states_for_unit_like_cpp(drake.guid);

    let mut dead_mob = mob.clone();
    dead_mob.is_alive = false;
    let mut ws = aura_ctx(46_374, 0, p.guid, &dead_mob);
    h.aura(Ah::OnEffectRemove, &mut ws);
    assert_eq!(
        cast_info(&ws.actions[0]),
        (p.guid, ObjectGuid::EMPTY, 46_378, 0)
    );
    let mut ws_alive = aura_ctx(46_374, 0, p.guid, &mob);
    h.aura(Ah::OnEffectRemove, &mut ws_alive);
    assert!(ws_alive.actions.is_empty());

    let laurith = creature_snap(25_381, 3);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut bs = SpellScriptCtxLikeCpp::new(45_997, p.clone(), Some(laurith.clone()), &mut st);
    bs.effect_index = 1;
    h.spell(Sh::EffectHit, &mut bs);
    assert_eq!(bs.state.guid_slot, Some(laurith.guid));
    assert_eq!(bs.state.i32_slots[0], 25_381);
    assert!((bs.state.flag_bits & (1 << 3)) != 0);

    let sb = h.cast0(Sh::EffectHitTarget, 45_668, &p, Some(&mob));
    assert!([45_674, 45_675, 45_678, 45_682, 45_684].contains(&cast_info(&sb[0]).2));
    assert!([45_673, 45_672, 45_677, 45_682, 45_683].contains(&cast_info(&sb[1]).2));
}

#[test]
fn borean_tundra_webs_kodo_needles_and_prison_break() {
    let h = Harness::new();
    let mut p = player_snap(31_030);
    let target = creature_snap(25_728, 1);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut nw = SpellScriptCtxLikeCpp::new(45_516, target.clone(), Some(p.clone()), &mut st);
    nw.effect_value = 45_515;
    h.spell(Sh::EffectHitTarget, &mut nw);
    assert_eq!(
        cast_info(&nw.actions[0]),
        (p.guid, p.guid, 45_515, TRIGGERED_FULL_MASK_LIKE_CPP)
    );

    let nwd = h.cast0(Sh::EffectHit, 45_515, &p, None);
    assert!([45_526, 45_527, 45_514].contains(&cast_info(&nwd[0]).2));
    p.active_aura_stacks.push((45_523, 3));
    assert!(h.cast0(Sh::EffectHit, 45_515, &p, None).is_empty());

    let nwqd = h.cast0(Sh::EffectHit, 45_535, &p, None);
    assert_eq!(
        cast_info(&nwqd[0]),
        (
            p.guid,
            ObjectGuid::EMPTY,
            45_532,
            TRIGGERED_FULL_MASK_LIKE_CPP
        )
    );

    let mut p_deb = player_snap(31_031);
    p_deb.active_aura_spell_ids.push(45_523);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut disp = SpellScriptCtxLikeCpp::new(45_522, target.clone(), Some(p_deb), &mut st);
    disp.effect_value = 45_523;
    h.spell(Sh::EffectHitTarget, &mut disp);
    assert_eq!(
        disp.actions,
        vec![ScriptActionLikeCpp::ModAuraStack {
            target: ObjectGuid::create_player(1, 31_031),
            spell_id: 45_523,
            caster_filter: None,
            delta: -1,
        }]
    );

    let dk = h.cast0(Sh::EffectHit, 45_877, &p, None);
    assert_eq!(
        cast_info(&dk[0]),
        (p.guid, p.guid, 48_203, TRIGGERED_FULL_MASK_LIKE_CPP)
    );
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut kd = SpellScriptCtxLikeCpp::new(48_204, p.clone(), None, &mut st);
    h.spell(Sh::EffectHit, &mut kd);
    assert!([24_881, 24_882, 26_284, 26_285, 26_286].contains(&kd.state.i32_slots[0]));
    assert_eq!(kd.state.i32_slots[1], i32::from(ChatMsg::Say as u8));

    let mut p_nn = player_snap(31_032);
    p_nn.active_aura_stacks.push((45_634, 5));
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut nn = SpellScriptCtxLikeCpp::new(45_634, p_nn, Some(target.clone()), &mut st);
    h.spell(Sh::AfterHit, &mut nn);
    assert_eq!(
        cast_info(&nn.actions[0]),
        (target.guid, target.guid, 45_702, 0)
    );
    assert_eq!(
        nn.actions[1],
        ScriptActionLikeCpp::KillCredit {
            player: ObjectGuid::create_player(1, 31_032),
            creature_entry: 25_728,
        }
    );
    assert_eq!(nn.state.i32_slots[0], 4);

    let mut p_pnn = player_snap(31_033);
    p_pnn.active_aura_stacks.push((48_252, 10));
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut pnn = SpellScriptCtxLikeCpp::new(48_252, p_pnn, Some(target.clone()), &mut st);
    h.spell(Sh::AfterHit, &mut pnn);
    assert_eq!(
        cast_info(&pnn.actions[0]),
        (target.guid, target.guid, 48_254, 0)
    );
    assert_eq!(pnn.state.i32_slots[0], 17);

    let pr = h.cast0(Sh::EffectHitTarget, 45_449, &p, Some(&target));
    assert!([45_446, 45_448].contains(&cast_info(&pr[0]).2));
}

#[test]
fn dragonblight_ancients_standard_moti_chain_gun_and_branding_iron() {
    let h = Harness::new();
    let p = player_snap(31_040);
    let walker = creature_snap(26_421, 1);
    let lothalor = creature_snap(26_321, 2);

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut anc = SpellScriptCtxLikeCpp::new(47_575, p.clone(), Some(walker.clone()), &mut st);
    h.spell(Sh::EffectHitTarget, &mut anc);
    assert_eq!(anc.state.guid_slot, Some(walker.guid));
    assert!(
        (anc.state.i32_slots[0] == 0
            && cast_info(&anc.actions[0]) == (walker.guid, p.guid, 47_550, 0))
            || (anc.state.i32_slots[0] == 1 && anc.state.i32_slots[2] == 14)
    );

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut bark = SpellScriptCtxLikeCpp::new(47_530, p.clone(), Some(lothalor.clone()), &mut st);
    h.spell(Sh::EffectHitTarget, &mut bark);
    assert_eq!(remove_info(&bark.actions[0]), (lothalor.guid, 47_044));
    assert_eq!(bark.state.i32_slots[1], 4_000);
    assert!(
        h.cast0(Sh::EffectHitTarget, 47_530, &p, Some(&walker))
            .is_empty()
    );

    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut std_ctx = SpellScriptCtxLikeCpp::new(47_304, p.clone(), None, &mut st);
    std_ctx.effect_index = 1;
    h.spell(Sh::EffectHit, &mut std_ctx);
    assert!((25_888..=25_894).contains(&std_ctx.state.i32_slots[0]));

    let moti_mi = h.cast0(Sh::EffectHitTarget, 49_686, &walker, Some(&p));
    assert_eq!(cast_info(&moti_mi[0]), (p.guid, p.guid, 49_889, 0));

    let mut st = SpellCastScriptStateLikeCpp {
        guid_slot: Some(p.guid),
        ..Default::default()
    };
    let mut hg = SpellScriptCtxLikeCpp::new(50_020, walker.clone(), None, &mut st);
    hg.effect_value = 50_021;
    h.spell(Sh::EffectHit, &mut hg);
    assert_eq!(cast_info(&hg.actions[0]), (p.guid, p.guid, 50_021, 0));
    assert!(h.cast0(Sh::EffectHit, 50_020, &p, None).is_empty());

    let soldier = creature_snap(27_802, 3);
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut cg = SpellScriptCtxLikeCpp::new(49_550, walker.clone(), Some(soldier.clone()), &mut st);
    h.spell(Sh::EffectHit, &mut cg);
    assert!([27_083, 27_084].contains(&cg.state.i32_slots[0]));
    assert_eq!(cg.state.guid_slot, Some(soldier.guid));

    let mut p_bi = player_snap(31_041);
    p_bi.active_aura_stacks.push((48_603, 5));
    let mut st = SpellCastScriptStateLikeCpp::default();
    let mut bi = SpellScriptCtxLikeCpp::new(48_603, p_bi.clone(), Some(walker.clone()), &mut st);
    h.spell(Sh::AfterHit, &mut bi);
    assert_eq!(
        cast_info(&bi.actions[0]),
        (walker.guid, walker.guid, 48_614, 0)
    );
    assert_eq!(
        cast_info(&bi.actions[1]),
        (walker.guid, p_bi.guid, 48_607, 0)
    );
    assert_eq!(bi.state.i32_slots[0], 5);
}

#[test]
fn dragonblight_mirrors_ballistae_teleporter_gems_and_corrosive_spit() {
    let h = Harness::new();
    let mut p = player_snap(31_050);

    let cbm = h.cast0(Sh::EffectHit, 48_692, &p, None);
    assert_eq!(remove_info(&cbm[0]), (p.guid, 48_648));

    let srp_m = h.cast0(Sh::AfterHit, 48_762, &p, Some(&p));
    assert_eq!(cast_info(&srp_m[0]), (p.guid, p.guid, 48_763, 0));
    let mut st = SpellCastScriptStateLikeCpp {
        flag_bits: 1,
        ..Default::default()
    };
    let mut srp_f = SpellScriptCtxLikeCpp::new(48_762, p.clone(), Some(p.clone()), &mut st);
    h.spell(Sh::AfterHit, &mut srp_f);
    assert_eq!(cast_info(&srp_f.actions[0]), (p.guid, p.guid, 48_761, 0));

    let csrp = h.cast0(Sh::EffectHit, 48_769, &p, None);
    assert_eq!(remove_info(&csrp[0]), (p.guid, 48_761));
    assert_eq!(remove_info(&csrp[1]), (p.guid, 48_763));

    let ball = h.cast0(Sh::EffectHit, 48_347, &p, None);
    let ball_ids: Vec<u32> = ball.iter().map(|a| cast_info(a).2).collect();
    assert_eq!(
        ball_ids,
        vec![
            48_351, 48_352, 48_353, 48_354, 48_354, 48_354, 48_354, 52_687
        ]
    );

    p.area_id = 4_156;
    assert_eq!(
        cast_info(&h.cast0(Sh::EffectHit, 47_097, &p, None)[0]).2,
        47_324
    );
    p.area_id = 4_157;
    assert_eq!(
        cast_info(&h.cast0(Sh::EffectHit, 47_097, &p, None)[0]).2,
        47_325
    );
    p.area_id = 9_999;
    assert!(h.cast0(Sh::EffectHit, 47_097, &p, None).is_empty());

    for (gem_spell, fill_spell) in [(47_703_u32, 47_704_i32), (47_724, 47_725), (50_252, 50_253)] {
        let mut st = SpellCastScriptStateLikeCpp::default();
        let mut gem = SpellScriptCtxLikeCpp::new(gem_spell, p.clone(), None, &mut st);
        gem.effect_value = fill_spell;
        h.spell(Sh::EffectHit, &mut gem);
        assert_eq!(
            cast_info(&gem.actions[0]),
            (p.guid, p.guid, fill_spell as u32, 0)
        );
    }

    let mut cs_no_prot = aura_ctx(47_447, 1, p.guid, &p);
    h.aura(Ah::OnEffectPeriodic, &mut cs_no_prot);
    assert!(!cs_no_prot.prevent_default_action && cs_no_prot.actions.is_empty());

    p.active_aura_spell_ids.push(47_430);
    let mut cs_apply = aura_ctx(47_447, 1, p.guid, &p);
    h.aura(Ah::AfterEffectApply, &mut cs_apply);
    assert_eq!(remove_info(&cs_apply.actions[0]), (p.guid, 47_447));
    let mut cs_tick = aura_ctx(47_447, 1, p.guid, &p);
    h.aura(Ah::OnEffectPeriodic, &mut cs_tick);
    assert!(cs_tick.prevent_default_action);
    assert_eq!(remove_info(&cs_tick.actions[0]), (p.guid, 47_447));

    with_aura_script_state_mut_like_cpp(p.guid, 47_447, p.guid, |s| {
        s.i32_slots[0] = 99_111;
    });
    let mut cs_custom_miss = aura_ctx(47_447, 1, p.guid, &p);
    h.aura(Ah::AfterEffectApply, &mut cs_custom_miss);
    assert!(cs_custom_miss.actions.is_empty());
    cleanup_all_aura_states_for_unit_like_cpp(p.guid);
}
