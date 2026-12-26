// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `15` non-spell Outland
//! Shard D (`outland_b`) World Scripts across `zone_netherstorm.cpp` (`3`),
//! `zone_shadowmoon_valley.cpp` (`11`), and `zone_terokkar_forest.cpp` (`1`).

use std::collections::HashSet;

use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state,
    get_world_script_state_like_cpp as get_state,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp as Ctx, GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp,
    WorldScriptUnitSnapLikeCpp,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_OUTLAND_B, register_outland_b};

fn reg() -> WorldScriptRegistryLikeCpp {
    let mut r = WorldScriptRegistryLikeCpp::new();
    register_outland_b(&mut r);
    r
}

fn player_snap(low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let mut s =
        WorldScriptUnitSnapLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 530);
    (s.position, s.health, s.max_health) = (pos, 1000, 1000);
    s
}

fn creature_snap(entry: u32, low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 530, entry, low);
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(guid, 530);
    (s.entry, s.position, s.health, s.max_health) = (entry, pos, 1000, 1000);
    s
}

fn go_snap(entry: u32, low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let guid = ObjectGuid::create_gameobject_like_cpp(1, 530, entry, low);
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(guid, 530);
    (s.entry, s.position) = (entry, pos);
    s
}

fn cast_spells(acts: &[Act]) -> Vec<u32> {
    acts.iter()
        .filter_map(|a| match a {
            Act::CastSpell { spell_id, .. } => Some(*spell_id),
            _ => None,
        })
        .collect()
}

fn summoned(acts: &[Act]) -> Vec<u32> {
    acts.iter()
        .filter_map(|a| match a {
            Act::SummonCreature { entry, .. } => Some(*entry),
            _ => None,
        })
        .collect()
}

fn talks(acts: &[Act]) -> Vec<(ObjectGuid, u8)> {
    acts.iter()
        .filter_map(|a| match a {
            Act::Talk {
                speaker, text_id, ..
            } => Some((*speaker, *text_id)),
            _ => None,
        })
        .collect()
}

fn has_quest(acts: &[Act], p: ObjectGuid, q: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::AreaExploredOrEventHappens { player, quest_id } if *player == p && *quest_id == q))
}

fn has_note(acts: &[Act], tag: &str, needle: &str) -> bool {
    acts.iter().any(
        |a| matches!(a, Act::CustomNote { tag: t, detail } if *t == tag && detail.contains(needle)),
    )
}

fn has_faction(acts: &[Act], id: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::SetFaction { faction_id, .. } if *faction_id == id))
}
fn has_stand(acts: &[Act], st: u8) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::SetStandState { stand_state, .. } if *stand_state == st))
}
fn has_display(acts: &[Act], id: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::SetDisplayId { display_id, .. } if *display_id == id))
}
fn has_credit(acts: &[Act], entry: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::KillCredit { creature_entry, .. } if *creature_entry == entry))
}
fn has_attack(acts: &[Act], v: ObjectGuid) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::StartAttack { victim, .. } if *victim == v))
}
fn has_evade(acts: &[Act], g: ObjectGuid) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::EnterEvadeMode { target } if *target == g))
}
fn has_despawn_go(acts: &[Act], g: ObjectGuid) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::DespawnGameObject { go_guid, .. } if *go_guid == g))
}
fn has_despawn_self(acts: &[Act], ms: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::DespawnSelf { delay_ms } if *delay_ms == ms))
}
fn has_emote(acts: &[Act], id: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::Emote { emote_id, .. } if *emote_id == id))
}
fn c_hook(r: &WorldScriptRegistryLikeCpp, name: &str, hook: CH, ctx: &mut Ctx) {
    assert!(r.dispatch_creature_hook(name, hook, ctx));
}
fn c_tick(r: &WorldScriptRegistryLikeCpp, name: &str, ctx: &mut Ctx, ms: u32) {
    (ctx.actions, ctx.diff_ms) = (Vec::new(), ms);
    c_hook(r, name, CH::UpdateAi, ctx);
}
fn go_accept(r: &WorldScriptRegistryLikeCpp, ctx: &mut GameObjectScriptCtxLikeCpp) -> bool {
    ctx.handled = false;
    assert!(r.dispatch_gameobject_hook("go_crystal_prison", GH::OnQuestAccept, ctx));
    ctx.handled
}

fn at_trig(r: &WorldScriptRegistryLikeCpp, ctx: &mut AreaTriggerScriptCtxLikeCpp) -> bool {
    (ctx.actions, ctx.handled) = (Vec::new(), false);
    assert!(r.dispatch_areatrigger_hook("at_commander_dawnforge", AtH::OnTrigger, ctx));
    ctx.handled
}

#[test]
fn outland_b_registers_exact_fifteen_names_categories_and_no_duplicates() {
    let expected = [
        "npc_commander_dawnforge",
        "at_commander_dawnforge",
        "npc_phase_hunter",
        "npc_invis_infernal_caster",
        "npc_infernal_attacker",
        "npc_mature_netherwing_drake",
        "npc_enslaved_netherwing_drake",
        "npc_earthmender_wilda",
        "npc_lord_illidan_stormrage",
        "go_crystal_prison",
        "npc_illidari_spawn",
        "npc_torloth_the_magnificent",
        "npc_enraged_spirit",
        "npc_shadowmoon_tuber_node",
        "npc_unkor_the_ruthless",
    ];
    assert_eq!(SCRIPT_NAMES_OUTLAND_B.len(), 15);
    assert_eq!(SCRIPT_NAMES_OUTLAND_B, expected.as_slice());
    let unique: HashSet<&str> = SCRIPT_NAMES_OUTLAND_B.iter().copied().collect();
    assert_eq!(unique.len(), 15);

    let r = reg();
    let c = r.counts();
    assert_eq!(
        (c.creatures, c.gameobjects, c.areatriggers, c.total()),
        (13, 1, 1, 15)
    );
    assert!(r.has_areatrigger_script("at_commander_dawnforge"));
    assert!(r.has_gameobject_script("go_crystal_prison"));
    for &name in &expected {
        if name != "at_commander_dawnforge" && name != "go_crystal_prison" {
            assert!(r.has_creature_script(name), "missing creature {name}");
        }
    }
}

#[test]
fn netherstorm_at_and_commander_dawnforge_guards_and_ten_phases() {
    let r = reg();
    let df_pos = Position::xyz(2320.0, 2795.0, 133.0);
    let df = creature_snap(19_831, 94_001, df_pos);
    let ard = creature_snap(19_830, 94_002, Position::xyz(2322.0, 2795.0, 133.0));
    let path = creature_snap(21_504, 94_003, Position::xyz(2325.85, 2799.53, 133.08));
    let mut pl = player_snap(94_004, Position::xyz(2310.0, 2795.0, 133.0));
    let at_g = ObjectGuid::create_area_trigger_like_cpp(1, 530, 4_422, 94_005);
    let mut at = AreaTriggerScriptCtxLikeCpp::new(at_g, 0, df_pos, 530);
    (at.entered, at.inside_units) = (true, vec![df.clone(), ard.clone()]);

    // Negative AT guards: missing aura, missing quest, entered=false.
    at.unit = Some(pl.clone());
    assert!(!at_trig(&r, &mut at) && at.actions.is_empty());
    pl.active_aura_spell_ids.push(34_603);
    at.unit = Some(pl.clone());
    assert!(!at_trig(&r, &mut at));
    pl.active_quest_ids.push(10_198);
    (at.unit, at.entered) = (Some(pl.clone()), false);
    assert!(!at_trig(&r, &mut at));

    // Positive start & duplicate-event block.
    at.entered = true;
    assert!(at_trig(&r, &mut at) && has_stand(&at.actions, 0));
    assert!(!at_trig(&r, &mut at) && at.actions.is_empty());

    // Exact >= timer boundary + full 10-phase sequence.
    let mut u = Ctx::new(df.clone());
    c_tick(&r, "npc_commander_dawnforge", &mut u, 4_000);
    assert!(u.actions.is_empty());
    c_tick(&r, "npc_commander_dawnforge", &mut u, 1);
    assert_eq!(talks(&u.actions), vec![(df.guid, 0)]);
    c_tick(&r, "npc_commander_dawnforge", &mut u, 16_001);
    assert_eq!(talks(&u.actions), vec![(ard.guid, 0)]);
    c_tick(&r, "npc_commander_dawnforge", &mut u, 16_001);
    assert_eq!(talks(&u.actions), vec![(df.guid, 1)]);
    c_tick(&r, "npc_commander_dawnforge", &mut u, 16_001);
    assert_eq!(summoned(&u.actions), vec![21_504]);

    let mut js = Ctx::new(df.clone());
    js.actor = Some(path);
    c_hook(&r, "npc_commander_dawnforge", CH::JustSummoned, &mut js);
    let mut all = Vec::new();
    for ms in [
        501, 6_001, 8_001, 8_001, 12_001, 16_001, 10_001, 4_001, 3_001,
    ] {
        c_tick(&r, "npc_commander_dawnforge", &mut u, ms);
        all.extend(u.actions.clone());
    }
    assert!(has_stand(&all, 8) && has_note(&all, "set_visible", "visible=false"));
    assert!(has_quest(&all, pl.guid, 10_198) && talks(&all).last() == Some(&(df.guid, 4)));
    let _ = cleanup_state(df.guid);
}

#[test]
fn netherstorm_phase_hunter_materialize_slip_mana_burn_and_drain() {
    let r = reg();
    let pos = Position::xyz(3100.0, 2500.0, 120.0);
    let mut ph = creature_snap(19_595, 94_010, pos);
    let mut ctx = Ctx::new(ph.clone());
    c_hook(&r, "npc_phase_hunter", CH::Reset, &mut ctx);
    assert!(has_note(&ctx.actions, "update_entry", "18879"));

    // First UpdateAi casts Materialize once; slow aura casts Phase Slip.
    (ph.entry, ph.active_aura_spell_ids) = (18_879, vec![122]);
    let mut u = Ctx::new(ph.clone());
    c_tick(&r, "npc_phase_hunter", &mut u, 500);
    assert_eq!(cast_spells(&u.actions), vec![34_804, 36_574]);
    u.creature.active_aura_spell_ids.clear();
    c_tick(&r, "npc_phase_hunter", &mut u, 500);
    assert!(u.actions.is_empty());

    // Negative: Warrior (class 1) skips Mana Burn; Mage (class 8) gets Mana Burn.
    let (mut war, mut mage) = (player_snap(94_011, pos), player_snap(94_012, pos));
    (war.class_id, mage.class_id, mage.active_quest_ids) = (1, 8, vec![10_190]);
    let mut eng = Ctx::new(ph.clone());
    eng.actor = Some(mage.clone());
    c_hook(&r, "npc_phase_hunter", CH::JustEngagedWith, &mut eng);

    (ph.active_aura_spell_ids, ph.in_combat) = (Vec::new(), true);
    let mut cmb = Ctx::new(ph.clone());
    cmb.actor = Some(war);
    c_tick(&r, "npc_phase_hunter", &mut cmb, 8_000);
    assert!(cast_spells(&cmb.actions).is_empty());
    cmb.actor = Some(mage.clone());
    c_tick(&r, "npc_phase_hunter", &mut cmb, 3_500);
    assert_eq!(cast_spells(&cmb.actions), vec![13_321]);

    // Weak emote <25% HP + Drained entry update on aura 34219.
    cmb.creature.health = 200;
    c_tick(&r, "npc_phase_hunter", &mut cmb, 100);
    assert_eq!(talks(&cmb.actions), vec![(ph.guid, 0)]);
    cmb.creature.active_aura_spell_ids.push(34_219);
    c_tick(&r, "npc_phase_hunter", &mut cmb, 100);
    assert!(has_note(&cmb.actions, "update_entry", "19595") && has_attack(&cmb.actions, mage.guid));
    assert!(
        cmb.actions
            .iter()
            .any(|a| matches!(a, Act::SetHpPct { pct, .. } if (*pct - 20.0).abs() < 1e-3))
    );
    let _ = cleanup_state(ph.guid);
}

#[test]
fn terokkar_unkor_ruthless_submit_guards_do_nice_evade_and_pulverize() {
    let r = reg();
    let pos = Position::xyz(-3300.0, 3900.0, 20.0);
    let mut unkor = creature_snap(18_262, 94_020, pos);
    let mut pl = player_snap(94_021, pos);
    pl.active_quest_ids.push(9_889);

    let mut rc = Ctx::new(unkor.clone());
    c_hook(&r, "npc_unkor_the_ruthless", CH::Reset, &mut rc);
    assert!(has_faction(&rc.actions, 45) && has_stand(&rc.actions, 0));

    // Negative: >=30% remaining HP or kills != 10 rejected.
    let mut dt = Ctx::new(unkor.clone());
    (dt.actor, dt.creature.health, dt.damage) = (Some(pl.clone()), 400, 100);
    (dt.data_id, dt.data_value) = (18_260, 10);
    c_hook(&r, "npc_unkor_the_ruthless", CH::DamageTaken, &mut dt);
    assert!(dt.actions.is_empty());
    (dt.damage, dt.data_value) = (150, 9);
    c_hook(&r, "npc_unkor_the_ruthless", CH::DamageTaken, &mut dt);
    assert!(dt.actions.is_empty());

    // Positive: 10 kills + <30% HP credits 9889; UpdateAi runs DoNice then evades at 60s.
    dt.data_value = 10;
    c_hook(&r, "npc_unkor_the_ruthless", CH::DamageTaken, &mut dt);
    assert!(has_quest(&dt.actions, pl.guid, 9_889));

    unkor.active_aura_spell_ids.push(999);
    let mut u = Ctx::new(unkor.clone());
    c_tick(&r, "npc_unkor_the_ruthless", &mut u, 500);
    assert!(talks(&u.actions) == vec![(unkor.guid, 0)] && has_faction(&u.actions, 35));
    assert!(has_stand(&u.actions, 1) && has_note(&u.actions, "remove_all_auras", ""));
    assert!(
        u.actions
            .iter()
            .any(|a| matches!(a, Act::RemoveAura { spell_id: 999, .. }))
    );
    c_tick(&r, "npc_unkor_the_ruthless", &mut u, 59_999);
    assert!(u.actions.is_empty());
    c_tick(&r, "npc_unkor_the_ruthless", &mut u, 1);
    assert!(has_evade(&u.actions, unkor.guid));

    // Combat Pulverize (2676) at 3s then 9s.
    unkor.in_combat = true;
    let mut cmb = Ctx::new(unkor.clone());
    c_tick(&r, "npc_unkor_the_ruthless", &mut cmb, 3_000);
    assert_eq!(cast_spells(&cmb.actions), vec![2_676]);
    c_tick(&r, "npc_unkor_the_ruthless", &mut cmb, 8_999);
    assert!(cmb.actions.is_empty());
    c_tick(&r, "npc_unkor_the_ruthless", &mut cmb, 1);
    assert_eq!(cast_spells(&cmb.actions), vec![2_676]);
    let _ = cleanup_state(unkor.guid);
}

#[test]
fn shadowmoon_invis_infernal_caster_and_attacker_full_cycle() {
    let r = reg();
    let pos = Position::xyz(-3100.0, 2100.0, 60.0);
    let caster = creature_snap(21_420, 94_030, pos);
    let attacker = creature_snap(21_419, 94_031, pos);

    let mut cc = Ctx::new(caster.clone());
    c_hook(&r, "npc_invis_infernal_caster", CH::Reset, &mut cc);
    assert_eq!(summoned(&cc.actions), vec![21_419]);
    cc.actor = Some(attacker.clone());
    c_hook(&r, "npc_invis_infernal_caster", CH::JustSummoned, &mut cc);

    let mut ac = Ctx::new(attacker.clone());
    c_hook(&r, "npc_infernal_attacker", CH::Reset, &mut ac);
    assert!(has_display(&ac.actions, 20_577));
    (ac.actions, ac.actor) = (Vec::new(), Some(caster.clone()));
    c_hook(&r, "npc_infernal_attacker", CH::IsSummonedBy, &mut ac);
    assert_eq!(cast_spells(&ac.actions), vec![37_791]);

    // Caster strikes invisible attacker; wrong spell ignored; 37277 transforms to 17312.
    c_tick(&r, "npc_invis_infernal_caster", &mut cc, 3_000);
    assert_eq!(cast_spells(&cc.actions), vec![37_277]);
    (ac.actions, ac.spell_id) = (Vec::new(), 99_999);
    c_hook(&r, "npc_infernal_attacker", CH::SpellHit, &mut ac);
    assert!(ac.actions.is_empty());
    ac.spell_id = 37_277;
    c_hook(&r, "npc_infernal_attacker", CH::SpellHit, &mut ac);
    let mask = (UnitFlags::UNINTERACTIBLE | UnitFlags::IMMUNE_TO_PC).bits();
    assert!(
        ac.actions
            .iter()
            .any(|a| matches!(a, Act::RemoveUnitFlags { flags, .. } if *flags == mask))
    );
    assert!(has_display(&ac.actions, 17_312));

    // Negative: transformed attacker does not retrigger 37277; JustDied resummons via SetData.
    c_tick(&r, "npc_invis_infernal_caster", &mut cc, 12_000);
    assert!(cc.actions.is_empty());
    ac.actions.clear();
    c_hook(&r, "npc_infernal_attacker", CH::JustDied, &mut ac);
    assert!(
        matches!(ac.actions.as_slice(), [Act::SetData { target, id: 1, value: 1 }] if *target == caster.guid)
    );
    (cc.actions, cc.data_id, cc.data_value) = (Vec::new(), 1, 1);
    c_hook(&r, "npc_invis_infernal_caster", CH::SetData, &mut cc);
    assert_eq!(summoned(&cc.actions), vec![21_419]);
    let _ = cleanup_state(caster.guid);
    let _ = cleanup_state(attacker.guid);
}

#[test]
fn shadowmoon_mature_netherwing_drake_feeding_and_breath() {
    let r = reg();
    let pos = Position::xyz(-4100.0, 700.0, 90.0);
    let mut mat = creature_snap(21_648, 94_040, pos);
    let pl = player_snap(94_041, pos);
    let carcass = go_snap(185_155, 94_042, Position::xyz(-4103.0, 700.0, 90.0));

    // Negative: already has Just Eaten (38502) -> ignores 38439.
    mat.active_aura_spell_ids.push(38_502);
    let mut mc = Ctx::new(mat.clone());
    (mc.actor, mc.spell_id) = (Some(pl.clone()), 38_439);
    c_hook(&r, "npc_mature_netherwing_drake", CH::SpellHit, &mut mc);
    mc.actor = Some(carcass.clone());
    c_tick(&r, "npc_mature_netherwing_drake", &mut mc, 5_000);
    assert!(mc.actions.is_empty());

    // Positive: 38439 -> 5s MovePoint(1) -> MovementInform Emote(35) -> 7s credit + delete.
    let s = "npc_mature_netherwing_drake";
    mat.active_aura_spell_ids.clear();
    let mut mc = Ctx::new(mat.clone());
    (mc.actor, mc.spell_id) = (Some(pl.clone()), 38_439);
    c_hook(&r, s, CH::SpellHit, &mut mc);
    mc.actor = Some(carcass.clone());
    c_tick(&r, s, &mut mc, 5_000);
    assert!(matches!(
        mc.actions.as_slice(),
        [Act::MovePoint { point_id: 1, .. }]
    ));
    (mc.actions, mc.movement_type, mc.movement_point_id) = (Vec::new(), 8, 1);
    c_hook(&r, s, CH::MovementInform, &mut mc);
    assert!(has_emote(&mc.actions, 35));
    c_tick(&r, s, &mut mc, 7_000);
    assert_eq!(cast_spells(&mc.actions), vec![38_502]);
    assert!(talks(&mc.actions) == vec![(mat.guid, 0)] && has_credit(&mc.actions, 22_131));
    assert!(has_despawn_go(&mc.actions, carcass.guid));

    mat.in_combat = true;
    let mut mb = Ctx::new(mat.clone());
    mb.actor = Some(pl);
    c_tick(&r, s, &mut mb, 5_000);
    assert_eq!(cast_spells(&mb.actions), vec![38_467]);
    let _ = cleanup_state(mat.guid);
}

#[test]
fn shadowmoon_enslaved_netherwing_drake_liberation_and_takeoff() {
    let (r, s) = (reg(), "npc_enslaved_netherwing_drake");
    let pos = Position::xyz(-4100.0, 700.0, 90.0);
    let ens = creature_snap(21_722, 94_043, pos);
    let subj = creature_snap(21_718, 94_044, Position::xyz(-4090.0, 700.0, 90.0));
    let esc = creature_snap(22_317, 94_045, Position::xyz(-4100.0, 710.0, 115.0));
    let mut pl = player_snap(94_046, pos);

    let mut ec = Ctx::new(ens.clone());
    c_hook(&r, s, CH::Reset, &mut ec);
    assert!(has_faction(&ec.actions, 62));
    ec.actor = Some(subj.clone());
    c_hook(&r, s, CH::MoveInLineOfSight, &mut ec);
    ec.actor = Some(esc);
    c_hook(&r, s, CH::MoveInLineOfSight, &mut ec);

    // Negative: non-player caster ignored; positive SpellHit(38762) switches faction & attacks.
    (ec.actions, ec.actor, ec.spell_id) = (Vec::new(), Some(subj.clone()), 38_762);
    c_hook(&r, s, CH::SpellHit, &mut ec);
    assert!(ec.actions.is_empty());
    ec.actor = Some(pl.clone());
    c_hook(&r, s, CH::SpellHit, &mut ec);
    assert!(has_faction(&ec.actions, 1_840) && has_attack(&ec.actions, subj.guid));

    // 10s out of combat with quest 10854 casts 38775, takes off to escape dummy, then despawns.
    pl.active_quest_ids.push(10_854);
    ec.actor = Some(pl);
    c_tick(&r, s, &mut ec, 10_000);
    assert_eq!(cast_spells(&ec.actions), vec![38_775]);
    assert!(ec.actions.iter().any(|a| matches!(a, Act::MovePoint { point_id: 1, destination, .. } if (destination.z - 115.0).abs() < 1e-3)));
    (ec.actions, ec.movement_type, ec.movement_point_id) = (Vec::new(), 8, 1);
    c_hook(&r, s, CH::MovementInform, &mut ec);
    assert!(has_despawn_self(&ec.actions, 1) && get_state(ens.guid).is_none());
}

#[test]
fn shadowmoon_earthmender_wilda_escort_waypoints_and_heal() {
    let r = reg();
    let pos = Position::xyz(-3500.0, 2900.0, 15.0);
    let mut wilda = creature_snap(21_027, 94_050, pos);
    let pl = player_snap(94_051, pos);

    // Negative: wrong quest and pre-escort waypoint ignored.
    let mut wc = Ctx::new(wilda.clone());
    (wc.actor, wc.quest_id, wc.movement_point_id) = (Some(pl.clone()), 99_999, 50);
    c_hook(&r, "npc_earthmender_wilda", CH::QuestAccept, &mut wc);
    c_hook(&r, "npc_earthmender_wilda", CH::WaypointReached, &mut wc);
    assert!(wc.actions.is_empty());

    // Positive escort start, waypoints 13 & 50, assassin aggro, and <=30% heal cooldown.
    wc.quest_id = 10_451;
    c_hook(&r, "npc_earthmender_wilda", CH::QuestAccept, &mut wc);
    assert!(talks(&wc.actions) == vec![(wilda.guid, 0)] && has_faction(&wc.actions, 1_726));
    assert!(wc.actions.iter().any(|a| matches!(
        a,
        Act::StartWaypoint {
            path_id: 168_218,
            ..
        }
    )));
    (wc.actions, wc.movement_point_id) = (Vec::new(), 13);
    c_hook(&r, "npc_earthmender_wilda", CH::WaypointReached, &mut wc);
    assert!(talks(&wc.actions) == vec![(wilda.guid, 2)] && summoned(&wc.actions) == vec![21_044]);
    let assassin = creature_snap(21_044, 94_052, pos);
    (wc.actions, wc.actor) = (Vec::new(), Some(assassin));
    c_hook(&r, "npc_earthmender_wilda", CH::JustSummoned, &mut wc);
    assert!(has_attack(&wc.actions, wilda.guid));
    (wc.actions, wc.movement_point_id) = (Vec::new(), 50);
    c_hook(&r, "npc_earthmender_wilda", CH::WaypointReached, &mut wc);
    assert!(has_quest(&wc.actions, pl.guid, 10_451));

    wilda.in_combat = true;
    let mut hc = Ctx::new(wilda.clone());
    hc.creature.health = 301;
    c_tick(&r, "npc_earthmender_wilda", &mut hc, 100);
    assert!(hc.actions.is_empty());
    hc.creature.health = 300;
    c_tick(&r, "npc_earthmender_wilda", &mut hc, 100);
    assert_eq!(cast_spells(&hc.actions), vec![12_491]);
    c_tick(&r, "npc_earthmender_wilda", &mut hc, 14_999);
    assert!(hc.actions.is_empty());
    c_tick(&r, "npc_earthmender_wilda", &mut hc, 1);
    assert_eq!(cast_spells(&hc.actions), vec![12_491]);
    let _ = cleanup_state(wilda.guid);
}

#[test]
fn shadowmoon_crimson_watch_prison_and_illidan_four_waves() {
    let r = reg();
    let arena = Position::xyz(-4615.0, 1365.0, 140.0);
    let ill = creature_snap(22_083, 94_060, arena);
    let mut pl = player_snap(94_061, arena);
    let go_g = ObjectGuid::create_gameobject_like_cpp(1, 530, 185_126, 94_062);

    let mut ic = Ctx::new(ill.clone());
    c_hook(&r, "npc_lord_illidan_stormrage", CH::Reset, &mut ic);
    assert!(has_note(&ic.actions, "set_visible", "visible=false"));

    // Negative go_crystal_prison (wrong quest / >50y), then positive start + duplicate block.
    let mut gc = GameObjectScriptCtxLikeCpp::new(go_g, 185_126, arena, 530);
    (gc.actor, gc.quest_id) = (Some(pl.clone()), 99_999);
    assert!(!go_accept(&r, &mut gc));
    let mut far = pl.clone();
    far.position = Position::xyz(-4500.0, 1365.0, 140.0);
    (gc.actor, gc.quest_id) = (Some(far), 10_781);
    assert!(!go_accept(&r, &mut gc));
    gc.actor = Some(pl.clone());
    assert!(go_accept(&r, &mut gc) && !go_accept(&r, &mut gc));

    // Drive Waves 0..3 (9 Soldiers -> 2 Mind Breakers -> 4 Highlords -> 1 Torloth).
    ic.actor = Some(pl.clone());
    let (mut next_low, mut fel, mut dread) = (94_070i64, 0usize, 0usize);
    for (entry, count) in [(22_075u32, 9usize), (22_074, 2), (19_797, 4), (22_076, 1)] {
        c_tick(&r, "npc_lord_illidan_stormrage", &mut ic, 10_000);
        assert_eq!(summoned(&ic.actions), vec![entry; count]);
        if entry != 22_076 {
            for _ in 0..count {
                let s = creature_snap(entry, next_low, arena);
                next_low += 1;
                let mut js = Ctx::new(ill.clone());
                js.actor = Some(s.clone());
                c_hook(&r, "npc_lord_illidan_stormrage", CH::JustSummoned, &mut js);
                fel += usize::from(has_display(&js.actions, 18_654));
                dread += usize::from(has_display(&js.actions, 19_991));
                let mut d = Ctx::new(s);
                c_hook(&r, "npc_illidari_spawn", CH::JustDied, &mut d);
                assert!(has_despawn_self(&d.actions, 0));
            }
        }
    }
    assert_eq!((fel, dread), (2, 3));

    // >65y radius fails quest 10781 and evades Illidan.
    pl.position = Position::xyz(-4540.0, 1365.0, 140.0);
    ic.actor = Some(pl);
    c_tick(&r, "npc_lord_illidan_stormrage", &mut ic, 100);
    assert!(ic.actions.iter().any(|a| matches!(
        a,
        Act::FailQuest {
            quest_id: 10_781,
            ..
        }
    )));
    assert!(has_evade(&ic.actions, ill.guid));
    let mut rm = Ctx::new(ill);
    c_hook(&r, "npc_lord_illidan_stormrage", CH::CorpseRemoved, &mut rm);
}

#[test]
fn shadowmoon_illidari_spawn_spells_and_torloth_sequence() {
    let r = reg();
    let arena = Position::xyz(-4627.0, 1378.0, 140.0);
    let pl = player_snap(94_100, arena);
    let pet = creature_snap(5_000, 94_101, arena);

    // Mind Breaker: 38985 only on player (non-player retries in 2s); Soldier & Highlord spells.
    let mut mb = creature_snap(22_074, 94_102, arena);
    mb.in_combat = true;
    let mut mc = Ctx::new(mb.clone());
    mc.actor = Some(pet);
    c_tick(&r, "npc_illidari_spawn", &mut mc, 40_000);
    assert_eq!(cast_spells(&mc.actions), vec![22_884, 17_194]);
    mc.actor = Some(pl.clone());
    c_tick(&r, "npc_illidari_spawn", &mut mc, 2_000);
    assert!(cast_spells(&mc.actions).contains(&38_985));

    for (entry, low, exp) in [
        (22_075u32, 94_103i64, vec![35_871u32]),
        (19_797, 94_104, vec![38_010, 16_102]),
    ] {
        let mut mob = creature_snap(entry, low, arena);
        mob.in_combat = true;
        let mut c = Ctx::new(mob.clone());
        c.actor = Some(pl.clone());
        c_tick(&r, "npc_illidari_spawn", &mut c, 20_000);
        assert_eq!(cast_spells(&c.actions), exp);
        let _ = cleanup_state(mob.guid);
    }

    // Torloth animation sequence, combat spells, and pet-kill quest credit.
    let (ill, tor) = (
        creature_snap(22_083, 94_105, arena),
        creature_snap(22_076, 94_106, arena),
    );
    let mut tc = Ctx::new(tor);
    c_hook(&r, "npc_torloth_the_magnificent", CH::Reset, &mut tc);
    assert!(tc.actions.iter().any(|a| matches!(a, Act::SetUnitFlags { flags, .. } if *flags == UnitFlags::NON_ATTACKABLE.bits())));
    c_tick(&r, "npc_torloth_the_magnificent", &mut tc, 4_000);
    assert!(has_stand(&tc.actions, 8));
    assert!(
        tc.actions
            .iter()
            .any(|a| matches!(a, Act::CombatStop { .. }))
    );
    for (id, g) in [(1, ill.guid), (2, pl.guid)] {
        (tc.data_id, tc.data_guid) = (id, g);
        c_hook(&r, "npc_torloth_the_magnificent", CH::SetGuidData, &mut tc);
    }
    tc.actor = Some(pl.clone());
    let mut anim = Vec::new();
    for ms in [2_000, 7_000, 3_000, 2_000, 1_000, 3_000] {
        c_tick(&r, "npc_torloth_the_magnificent", &mut tc, ms);
        anim.extend(tc.actions.clone());
    }
    assert!(has_stand(&anim, 0) && has_emote(&anim, 25));
    assert!(anim.iter().any(|a| matches!(a, Act::RemoveUnitFlags { flags, .. } if *flags == UnitFlags::NON_ATTACKABLE.bits())));
    c_tick(&r, "npc_torloth_the_magnificent", &mut tc, 25_000);
    assert_eq!(cast_spells(&tc.actions), vec![15_284, 39_082, 33_961]);

    let mut killer_pet = creature_snap(5_001, 94_107, arena);
    killer_pet.owner_guid = Some(pl.guid);
    (tc.actions, tc.actor) = (Vec::new(), Some(killer_pet));
    c_hook(&r, "npc_torloth_the_magnificent", CH::JustDied, &mut tc);
    assert!(has_quest(&tc.actions, pl.guid, 10_781) && has_evade(&tc.actions, ill.guid));
    let _ = cleanup_state(mb.guid);
    let _ = cleanup_state(ill.guid);
}

#[test]
fn shadowmoon_enraged_spirits_and_tuber_node() {
    let r = reg();
    let pos = Position::xyz(-3600.0, 2200.0, 40.0);
    let pl = player_snap(94_120, pos);
    let mut totem = creature_snap(21_071, 94_121, Position::xyz(-3605.0, 2200.0, 40.0));
    totem.owner_guid = Some(pl.guid);

    // Air spirit (16006 -> 32717 + Enrage 8599 <35%).
    let mut air = creature_snap(21_060, 94_122, pos);
    let mut ac = Ctx::new(air.clone());
    c_hook(&r, "npc_enraged_spirit", CH::JustEngagedWith, &mut ac);
    (air.in_combat, air.health) = (true, 300);
    (ac.creature, ac.actor) = (air.clone(), Some(pl.clone()));
    c_tick(&r, "npc_enraged_spirit", &mut ac, 10_000);
    assert_eq!(cast_spells(&ac.actions), vec![16_006, 8_599]);
    ac.creature.active_aura_spell_ids.push(8_599);
    c_tick(&r, "npc_enraged_spirit", &mut ac, 5_000);
    assert_eq!(cast_spells(&ac.actions), vec![32_717]);

    // Earth spirit: 36006 engage, 38498 boulder, JustDied + Totem <=15y credit + soul guidance.
    let mut earth = creature_snap(21_050, 94_123, pos);
    let mut ec = Ctx::new(earth.clone());
    c_hook(&r, "npc_enraged_spirit", CH::JustEngagedWith, &mut ec);
    assert_eq!(cast_spells(&ec.actions), vec![36_006]);
    earth.in_combat = true;
    (ec.creature, ec.actor) = (earth.clone(), Some(pl));
    c_tick(&r, "npc_enraged_spirit", &mut ec, 4_000);
    assert_eq!(cast_spells(&ec.actions), vec![38_498]);
    (ec.actions, ec.actor) = (Vec::new(), Some(totem.clone()));
    c_hook(&r, "npc_enraged_spirit", CH::JustDied, &mut ec);
    assert_eq!(cast_spells(&ec.actions), vec![38_365, 36_115]);
    assert!(summoned(&ec.actions) == vec![21_073] && has_credit(&ec.actions, 21_092));
    let soul = creature_snap(21_073, 94_124, Position::xyz(-3600.0, 2200.0, 41.0));
    (ec.actions, ec.actor) = (Vec::new(), Some(soul));
    c_hook(&r, "npc_enraged_spirit", CH::JustSummoned, &mut ec);
    assert!(has_faction(&ec.actions, 35));

    // Negative: Water spirit with totem >15y gets no credit/36115; still spawns soul 21109.
    let water = creature_snap(21_059, 94_125, pos);
    totem.position = Position::xyz(-3630.0, 2200.0, 40.0);
    let mut wc = Ctx::new(water.clone());
    wc.actor = Some(totem);
    c_hook(&r, "npc_enraged_spirit", CH::JustDied, &mut wc);
    assert!(cast_spells(&wc.actions).is_empty() && summoned(&wc.actions) == vec![21_109]);

    // Shadowmoon tuber node: wrong spell ignored; 36652 moves boar; SetData(1,1) spawns & despawns.
    let node = creature_snap(21_347, 94_126, pos);
    let boar = creature_snap(21_195, 94_127, Position::xyz(-3610.0, 2200.0, 40.0));
    let mound = go_snap(184_701, 94_128, Position::xyz(-3601.0, 2200.0, 40.0));
    let mut nc = Ctx::new(node.clone());
    (nc.spell_id, nc.actor) = (99_999, Some(boar));
    c_hook(&r, "npc_shadowmoon_tuber_node", CH::SpellHit, &mut nc);
    assert!(nc.actions.is_empty());
    nc.spell_id = 36_652;
    c_hook(&r, "npc_shadowmoon_tuber_node", CH::SpellHit, &mut nc);
    assert_eq!(nc.actions.len(), 2);
    assert!(matches!(nc.actions[0], Act::SetWalk { walk: false, .. }));
    assert!(matches!(nc.actions[1], Act::MovePoint { point_id: 1, .. }));
    (nc.actions, nc.data_id, nc.data_value, nc.actor) = (Vec::new(), 1, 1, Some(mound.clone()));
    c_hook(&r, "npc_shadowmoon_tuber_node", CH::SetData, &mut nc);
    assert!(cast_spells(&nc.actions) == vec![36_462] && has_despawn_go(&nc.actions, mound.guid));
    assert!(has_despawn_self(&nc.actions, 0));
    for g in [air.guid, earth.guid, water.guid, node.guid] {
        let _ = cleanup_state(g);
    }
}
