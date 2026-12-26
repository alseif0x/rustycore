// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `23` non-spell Kalimdor zone
//! `WorldScript` ports (`SCRIPT_NAMES_KALIMDOR` / `register_kalimdor`).

use std::collections::HashSet;

use wow_constants::unit::{UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup, seed_world_script_rng_like_cpp as seed_rng,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp as Reg;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
    WorldScriptUnitSnapLikeCpp as Snap,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_KALIMDOR, register_kalimdor};

fn reg() -> Reg {
    let mut r = Reg::new();
    register_kalimdor(&mut r);
    r
}

fn p_snap(low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_player(1, low), 1);
    (s.position, s.health, s.max_health, s.faction_id) = (pos, 1_000, 1_000, 1);
    s
}

fn c_snap(entry: u32, low: i64, pos: Position) -> Snap {
    let g = ObjectGuid::create_creature_like_cpp(1, 1, entry, low);
    let mut s = Snap::minimal_like_cpp(g, 1);
    (s.entry, s.position, s.health, s.max_health) = (entry, pos, 1_000, 1_000);
    s
}

fn go_guid(entry: u32, low: i64) -> ObjectGuid {
    ObjectGuid::create_gameobject_like_cpp(1, 1, entry, low)
}

fn fire(r: &Reg, n: &str, h: CH, c: &mut Ctx) {
    assert!(r.dispatch_creature_hook(n, h, c), "{n} {h:?}");
}

fn run(r: &Reg, n: &str, h: CH, c: &mut Ctx) {
    c.actions.clear();
    fire(r, n, h, c);
}

fn run_go(r: &Reg, n: &str, h: GH, c: &mut GoCtx) {
    c.actions.clear();
    assert!(r.dispatch_gameobject_hook(n, h, c), "{n} {h:?}");
}

fn tick(r: &Reg, n: &str, ms: u32, c: &mut Ctx) {
    c.diff_ms = ms;
    fire(r, n, CH::UpdateAi, c);
}

fn step(r: &Reg, n: &str, ms: u32, c: &mut Ctx) {
    c.actions.clear();
    tick(r, n, ms, c);
}

fn ticks(r: &Reg, n: &str, ms: &[u32], c: &mut Ctx) {
    for &m in ms {
        tick(r, n, m, c);
    }
}

fn wp(r: &Reg, n: &str, id: u32, c: &mut Ctx) {
    c.movement_point_id = id;
    fire(r, n, CH::WaypointReached, c);
}

fn run_wp(r: &Reg, n: &str, id: u32, c: &mut Ctx) {
    c.actions.clear();
    wp(r, n, id, c);
}

fn clean(gs: &[ObjectGuid]) {
    for &g in gs {
        let _ = cleanup(g);
    }
}

fn spells(acts: &[Act]) -> Vec<u32> {
    acts.iter()
        .filter_map(|a| match a {
            Act::CastSpell { spell_id, .. } => Some(*spell_id),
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

fn summons(acts: &[Act]) -> Vec<u32> {
    acts.iter()
        .filter_map(|a| match a {
            Act::SummonCreature { entry, .. } => Some(*entry),
            _ => None,
        })
        .collect()
}

fn has_wp(acts: &[Act], p: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::StartWaypoint { path_id, .. } if *path_id == p))
}

fn has_credit(acts: &[Act], player: ObjectGuid, quest_id: u32) -> bool {
    acts.contains(&Act::AreaExploredOrEventHappens { player, quest_id })
}

fn has_kill(acts: &[Act], player: ObjectGuid, creature_entry: u32) -> bool {
    acts.contains(&Act::KillCredit {
        player,
        creature_entry,
    })
}

fn has_act(acts: &[Act], target: ObjectGuid, action_id: i32) -> bool {
    acts.contains(&Act::DoAction { target, action_id })
}

fn has_fail(acts: &[Act], q: u32) -> bool {
    acts.iter()
        .any(|a| matches!(a, Act::FailQuest { quest_id, .. } if *quest_id == q))
}

fn gossips(acts: &[Act]) -> usize {
    acts.iter()
        .filter(|a| matches!(a, Act::AddGossipItem { .. }))
        .count()
}

#[test]
fn kalimdor_registers_exact_23_scripts_categories_and_no_duplicates() {
    const EXPECTED: &[&str] = &[
        "npc_ruul_snowhoof",
        "npc_muglash",
        "go_naga_brazier",
        "npc_draenei_survivor",
        "npc_engineer_spark_overgrind",
        "npc_injured_draenei",
        "npc_magwin",
        "npc_sironas",
        "npc_demolitionist_legoso",
        "npc_aged_dying_ancient_kodo",
        "npc_lazy_peon",
        "npc_mithaka",
        "npc_whisperwind_lasher",
        "npc_eagle_spirit",
        "go_crystalline_tear",
        "npc_anachronos_quest_trigger",
        "npc_anachronos_the_ancient",
        "npc_qiraj_war_spawn",
        "go_wind_stone",
        "npc_wizzlecrank_shredder",
        "npc_cairne_bloodhoof",
        "npc_ranshalla",
        "go_elune_fire",
    ];
    assert_eq!(SCRIPT_NAMES_KALIMDOR, EXPECTED);
    let uniq: HashSet<&str> = SCRIPT_NAMES_KALIMDOR.iter().copied().collect();
    assert_eq!(uniq.len(), 23);
    let r = reg();
    let cnt = r.counts();
    assert_eq!((cnt.creatures, cnt.gameobjects, cnt.total()), (19, 4, 23));
    let gos = [
        "go_naga_brazier",
        "go_crystalline_tear",
        "go_wind_stone",
        "go_elune_fire",
    ];
    for &n in SCRIPT_NAMES_KALIMDOR {
        if gos.contains(&n) {
            assert!(r.has_gameobject_script(n), "missing GO {n}");
        } else {
            assert!(r.has_creature_script(n), "missing creature {n}");
        }
    }
    assert!(!r.has_creature_script("npc_kalimdor_nonexistent"));
}

#[test]
fn ashenvale_ruul_snowhoof() {
    let (r, n) = (reg(), "npc_ruul_snowhoof");
    let mut ruul = c_snap(12_818, 81_001, Position::xyz(3450.0, -585.0, 175.0));
    ruul.faction_id = 80;
    let (p, cage) = (p_snap(81_002, ruul.position), go_guid(178_147, 81_003));
    let mut c = Ctx::new(ruul.clone());
    (c.actor, c.quest_id) = (Some(p.clone()), 9_999);
    fire(&r, n, CH::QuestAccept, &mut c);
    wp(&r, n, 13, &mut c);
    assert!(c.actions.is_empty());

    c.data_guid = cage;
    run(&r, n, CH::Reset, &mut c);
    assert_eq!(
        c.actions,
        [Act::SetGoState {
            go_guid: cage,
            state: 1
        }]
    );
    c.quest_id = 6_482;
    run(&r, n, CH::QuestAccept, &mut c);
    assert!(has_wp(&c.actions, 102_546));
    for (pt, want) in [
        (0, vec![]),
        (13, vec![3_922, 3_921, 3_926]),
        (19, vec![3_922, 3_921, 3_926]),
        (27, vec![]),
    ] {
        run_wp(&r, n, pt, &mut c);
        assert_eq!(summons(&c.actions), want);
        if pt == 27 {
            assert!(has_credit(&c.actions, p.guid, 6_482));
        }
    }
    run(&r, n, CH::JustReachedHome, &mut c);
    assert_eq!(spells(&c.actions), vec![20_514]);
    let _ = cleanup(ruul.guid);
}

#[test]
fn ashenvale_muglash_and_naga_brazier() {
    let (r, mn, bn) = (reg(), "npc_muglash", "go_naga_brazier");
    let mug = c_snap(12_717, 81_010, Position::xyz(3600.0, 1130.0, 2.0));
    let (p, br) = (p_snap(81_012, mug.position), go_guid(178_247, 81_011));
    let mut g = GoCtx::new(br, 178_247, mug.position, 1);
    run_go(&r, bn, GH::OnGossipHello, &mut g);
    assert!(g.handled && g.actions.is_empty());

    let mut m = Ctx::new(mug.clone());
    (m.actor, m.quest_id) = (Some(p.clone()), 6_641);
    run(&r, mn, CH::QuestAccept, &mut m);
    assert!(has_wp(&m.actions, 101_738) && talks(&m.actions) == vec![(mug.guid, 0)]);
    m.data_guid = br;
    run_wp(&r, mn, 24, &mut m);
    run_go(&r, bn, GH::OnGossipHello, &mut g);
    assert!(!g.handled && talks(&g.actions) == [(mug.guid, 3)] && has_act(&g.actions, mug.guid, 1));
    for want in [
        vec![3_713, 3_717, 3_712],
        vec![3_944, 3_711, 3_715],
        vec![12_940],
        vec![],
    ] {
        step(&r, mn, 10_001, &mut m);
        assert_eq!(summons(&m.actions), want);
    }
    assert_eq!(talks(&m.actions), [(mug.guid, 6)]);
    run_wp(&r, mn, 25, &mut m);
    assert!(has_credit(&m.actions, p.guid, 6_641));
    run(&r, mn, CH::JustDied, &mut m);
    assert!(has_fail(&m.actions, 6_641));
    clean(&[mug.guid, br]);
}

#[test]
fn azuremyst_survivor_and_injured_draenei() {
    let (r, sn) = (reg(), "npc_draenei_survivor");
    let mut surv = c_snap(16_483, 81_020, Position::xyz(-4100.0, -13_740.0, 5.0));
    surv.faction_id = 35;
    let p = p_snap(81_021, Position::xyz(-4105.0, -13_740.0, 5.0));
    let mut c = Ctx::new(surv.clone());
    run(&r, sn, CH::Reset, &mut c);
    assert_eq!(spells(&c.actions), vec![35_046]);

    c.actions.clear();
    let mut bad = p_snap(81_022, p.position);
    bad.faction_id = 14;
    (c.creature.faction_id, c.actor) = (1, Some(bad));
    fire(&r, sn, CH::MoveInLineOfSight, &mut c);
    c.creature.faction_id = 35;
    c.actor = Some(p_snap(81_023, Position::xyz(-4200.0, -13_740.0, 5.0)));
    fire(&r, sn, CH::MoveInLineOfSight, &mut c);
    (c.actor, c.spell_id) = (Some(p.clone()), 1_234);
    fire(&r, sn, CH::SpellHit, &mut c);
    assert!(c.actions.is_empty());

    fire(&r, sn, CH::MoveInLineOfSight, &mut c);
    assert_eq!(talks(&c.actions), vec![(surv.guid, 1)]);
    c.spell_id = 59_542;
    run(&r, sn, CH::SpellHit, &mut c);
    assert!(has_kill(&c.actions, p.guid, 16_483) && spells(&c.actions) == vec![28_630]);
    step(&r, sn, 4_000, &mut c);
    assert_eq!(talks(&c.actions), [(surv.guid, 0)]);
    step(&r, sn, 10_000, &mut c);
    assert!(c.actions.contains(&Act::DespawnSelf { delay_ms: 4_000 }));

    let mut ic = Ctx::new(c_snap(16_971, 81_024, Position::ZERO));
    run(&r, "npc_injured_draenei", CH::Reset, &mut ic);
    assert!(ic.actions.contains(&Act::SetHpPct {
        target: ic.creature.guid,
        pct: 15.0,
    }));
    assert!(!r.dispatch_creature_hook("npc_injured_draenei", CH::UpdateAi, &mut ic));
    clean(&[surv.guid]);
}

#[test]
fn azuremyst_spark_overgrind_and_magwin() {
    let (r, en, mn) = (reg(), "npc_engineer_spark_overgrind", "npc_magwin");
    let p = p_snap(81_025, Position::ZERO);
    let mut sp_tree = c_snap(17_243, 81_026, Position::ZERO);
    sp_tree.area_id = 3_579;
    let mut tc = Ctx::new(sp_tree.clone());
    tick(&r, en, 200_000, &mut tc);
    assert!(tc.actions.is_empty());

    let mut sp = c_snap(17_243, 81_027, Position::ZERO);
    sp.faction_id = 35;
    let mut c = Ctx::new(sp.clone());
    run(&r, en, CH::Reset, &mut c);
    step(&r, en, 160_000, &mut c);
    assert_eq!(talks(&c.actions), [(sp.guid, 0), (sp.guid, 1)]);
    c.actor = Some(p.clone());
    run(&r, en, CH::GossipSelect, &mut c);
    assert!(
        !c.handled
            && c.actions.contains(&Act::SetFaction {
                target: sp.guid,
                faction_id: 14
            })
    );
    c.creature.in_combat = true;
    step(&r, en, 8_000, &mut c);
    assert_eq!(spells(&c.actions), [7_978]);

    let mag = c_snap(17_312, 81_028, Position::ZERO);
    let cow = c_snap(17_311, 81_029, Position::xyz(5.0, 0.0, 0.0));
    let mut mg = Ctx::new(mag.clone());
    (mg.actor, mg.quest_id) = (Some(p.clone()), 1_111);
    run(&r, mn, CH::QuestAccept, &mut mg);
    assert!(mg.actions.is_empty());
    mg.quest_id = 9_528;
    run(&r, mn, CH::QuestAccept, &mut mg);
    ticks(&r, mn, &[2_000, 1_000, 2_000], &mut mg);
    assert!(has_wp(&mg.actions, 138_498));
    mg.data_guid = cow.guid;
    run_wp(&r, mn, 28, &mut mg);
    assert!(has_credit(&mg.actions, p.guid, 9_528));
    mg.actions.clear();
    ticks(&r, mn, &[2_000, 2_000], &mut mg);
    assert!(talks(&mg.actions).contains(&(cow.guid, 0)));
    clean(&[sp_tree.guid, sp.guid, mag.guid]);
}

#[test]
fn bloodmyst_sironas_and_demolitionist_legoso() {
    let (r, sn, ln) = (reg(), "npc_sironas", "npc_demolitionist_legoso");
    let pos = Position::xyz(-1915.0, -10_580.0, 178.0);
    let (sir, coil) = (c_snap(17_678, 81_060, pos), c_snap(17_979, 81_061, pos));
    let (leg, p) = (c_snap(17_982, 81_062, pos), p_snap(81_063, pos));
    let mut s = Ctx::new(sir.clone());
    fire(&r, sn, CH::Reset, &mut s);
    for g in [coil.guid, leg.guid] {
        s.data_guid = g;
        fire(&r, sn, CH::SetGuidData, &mut s);
    }
    s.action_id = 1;
    run(&r, sn, CH::DoAction, &mut s);
    assert_eq!(spells(&s.actions), [31_612, 31_611]);
    s.action_id = 2;
    run(&r, sn, CH::DoAction, &mut s);
    assert!(
        s.actions
            .contains(&Act::remove_aura(sir.guid, 31_612, None))
    );
    (s.actor, s.creature.in_combat) = (Some(p.clone()), true);
    run(&r, sn, CH::JustEngagedWith, &mut s);
    tick(&r, sn, 15_000, &mut s);
    assert_eq!(spells(&s.actions), [10_966, 12_742, 8_282]);
    s.actor = Some(c_snap(99_999, 81_064, pos));
    run(&r, sn, CH::JustDied, &mut s);
    assert!(!has_act(&s.actions, leg.guid, 1));

    let mut l = Ctx::new(leg.clone());
    fire(&r, ln, CH::Reset, &mut l);
    l.data_guid = sir.guid;
    fire(&r, ln, CH::SetGuidData, &mut l);
    (l.actor, l.quest_id) = (Some(p.clone()), 9_759);
    run(&r, ln, CH::QuestAccept, &mut l);
    assert!(has_wp(&l.actions, 143_858));
    (l.creature.in_combat, l.creature.health) = (true, 500);
    step(&r, ln, 5_000, &mut l);
    assert!(spells(&l.actions).contains(&8_004));
    l.creature.in_combat = false;
    run_wp(&r, ln, 21, &mut l);
    ticks(&r, ln, &[8_000, 2_000, 10_000, 500, 17_500], &mut l);
    let bombs = l
        .actions
        .iter()
        .filter(|a| matches!(a, Act::SpawnGameObject { entry: 182_088, .. }));
    assert_eq!(bombs.count(), 5);
    s.actor = Some(p.clone());
    run(&r, sn, CH::JustDied, &mut s);
    assert!(has_act(&s.actions, leg.guid, 1));
    l.action_id = 1;
    run(&r, ln, CH::DoAction, &mut l);
    ticks(&r, ln, &[5_000, 2_000, 2_000, 5_000], &mut l);
    assert!(has_credit(&l.actions, p.guid, 9_759));
    clean(&[sir.guid, leg.guid]);
}

#[test]
fn desolace_kodo_and_durotar_peon_mithaka() {
    let r = reg();
    let (kn, pn, mn) = (
        "npc_aged_dying_ancient_kodo",
        "npc_lazy_peon",
        "npc_mithaka",
    );
    let kodo = c_snap(4_700, 81_040, Position::ZERO);
    let mut p = p_snap(81_041, Position::xyz(2.0, 0.0, 0.0));
    let mut k = Ctx::new(kodo.clone());
    (k.actor, k.spell_id) = (Some(p.clone()), 18_153);
    run(&r, kn, CH::SpellHit, &mut k);
    assert_eq!(spells(&k.actions), [18_172, 18_377]);
    p.active_aura_spell_ids.push(18_172);
    k.actor = Some(p.clone());
    run(&r, kn, CH::SpellHit, &mut k);
    k.actor = Some(c_snap(11_596, 81_049, Position::xyz(50.0, 0.0, 0.0)));
    fire(&r, kn, CH::MoveInLineOfSight, &mut k);
    assert!(k.actions.is_empty());
    let smeed = c_snap(11_596, 81_042, Position::xyz(5.0, 0.0, 0.0));
    k.actor = Some(smeed.clone());
    run(&r, kn, CH::MoveInLineOfSight, &mut k);
    assert_eq!(talks(&k.actions), [(smeed.guid, 0)]);
    k.creature.active_aura_spell_ids.push(18_377);
    k.actor = Some(p.clone());
    run(&r, kn, CH::GossipHello, &mut k);
    assert!(has_kill(&k.actions, p.guid, 11_627));

    let peon = c_snap(10_556, 81_043, Position::ZERO);
    let mut l = Ctx::new(peon.clone());
    (l.actor, l.spell_id) = (Some(p.clone()), 19_938);
    run(&r, pn, CH::SpellHit, &mut l);
    assert!(l.actions.is_empty());
    p.active_quest_ids.push(37_446);
    l.actor = Some(c_snap(175_784, 81_044, Position::xyz(5.0, 0.0, 0.0)));
    fire(&r, pn, CH::MoveInLineOfSight, &mut l);
    l.actor = Some(p.clone());
    run(&r, pn, CH::SpellHit, &mut l);
    assert!(has_kill(&l.actions, p.guid, 10_556));
    l.movement_point_id = 1;
    run(&r, pn, CH::MovementInform, &mut l);
    tick(&r, pn, 100, &mut l);
    assert!(l.actions.contains(&Act::Emote {
        target: peon.guid,
        emote_id: 466
    }));
    assert_eq!(spells(&l.actions), [17_743]);

    let mith = c_snap(50_000, 81_045, Position::ZERO);
    let mut m = Ctx::new(mith.clone());
    m.actor = Some(p);
    run(&r, mn, CH::GossipHello, &mut m);
    assert_eq!(gossips(&m.actions), 1);
    m.data_value = 1;
    run(&r, mn, CH::SetData, &mut m);
    run(&r, mn, CH::GossipHello, &mut m);
    assert_eq!(gossips(&m.actions), 0);
    clean(&[kodo.guid, peon.guid, mith.guid]);
}

#[test]
fn felwood_mulgore_and_thunder_bluff() {
    let r = reg();
    let (wn, en, cn) = (
        "npc_whisperwind_lasher",
        "npc_eagle_spirit",
        "npc_cairne_bloodhoof",
    );
    let mut p = p_snap(81_050, Position::ZERO);
    let lash = c_snap(47_747, 81_051, Position::ZERO);
    let mut w = Ctx::new(lash.clone());
    (w.actor, w.apply) = (Some(p.clone()), false);
    run(&r, wn, CH::SpellHit, &mut w);
    assert!(w.actions.is_empty());
    seed_rng(7);
    w.apply = true;
    run(&r, wn, CH::SpellHit, &mut w);
    assert!(has_kill(&w.actions, p.guid, 47_747) && spells(&w.actions).contains(&37_752));
    w.creature.in_combat = true;
    step(&r, wn, 20_000, &mut w);
    assert!(w.actions.is_empty());
    w.creature.in_combat = false;
    step(&r, wn, 5_000, &mut w);
    assert_eq!(w.actions, [Act::DespawnSelf { delay_ms: 0 }]);

    let mut e = Ctx::new(c_snap(36_799, 81_052, Position::ZERO));
    e.apply = false;
    run(&r, en, CH::PassengerBoarded, &mut e);
    assert!(e.actions.is_empty());
    e.apply = true;
    run(&r, en, CH::PassengerBoarded, &mut e);
    assert_eq!(spells(&e.actions), [69_324]);
    (e.movement_type, e.movement_point_id) = (16, 7);
    run(&r, en, CH::MovementInform, &mut e);
    assert_eq!(spells(&e.actions), [50_630]);

    let cairne = c_snap(3_057, 81_053, Position::ZERO);
    let mut c = Ctx::new(cairne.clone());
    c.actor = Some(p.clone());
    run(&r, cn, CH::GossipHello, &mut c);
    assert_eq!(gossips(&c.actions), 0);
    p.active_quest_ids.push(925);
    c.actor = Some(p);
    run(&r, cn, CH::GossipHello, &mut c);
    assert_eq!(gossips(&c.actions), 1);
    c.gossip_action = 3;
    run(&r, cn, CH::GossipSelect, &mut c);
    assert_eq!(spells(&c.actions), [23_123]);
    run(&r, cn, CH::JustEngagedWith, &mut c);
    assert_eq!(
        c.actions,
        [Act::PlaySound {
            source: cairne.guid,
            sound_id: 5_884,
            target_player: None
        }]
    );
    c.creature.in_combat = true;
    step(&r, cn, 30_000, &mut c);
    assert_eq!(spells(&c.actions), [16_636, 22_916, 23_931, 16_856, 16_044]);
    clean(&[lash.guid, cairne.guid]);
}

#[test]
fn barrens_wizzlecrank_and_winterspring_ranshalla_elune_fire() {
    let r = reg();
    let (wn, rn, fnm) = ("npc_wizzlecrank_shredder", "npc_ranshalla", "go_elune_fire");
    let wizz = c_snap(3_439, 81_070, Position::xyz(1130.0, -3030.0, 92.0));
    let p = p_snap(81_071, wizz.position);
    let mut w = Ctx::new(wizz.clone());
    run(&r, wn, CH::Reset, &mut w);
    assert_eq!(
        w.actions,
        [Act::SetReactState {
            target: wizz.guid,
            react_state: 1
        }]
    );
    (w.actor, w.quest_id) = (Some(p.clone()), 999);
    run(&r, wn, CH::QuestAccept, &mut w);
    assert!(w.actions.is_empty());
    w.quest_id = 863;
    run(&r, wn, CH::QuestAccept, &mut w);
    wp(&r, wn, 17, &mut w);
    assert_eq!(summons(&w.actions), [3_282, 3_282]);
    run_wp(&r, wn, 24, &mut w);
    ticks(&r, wn, &[1_000, 5_000, 5_000, 5_000], &mut w);
    assert!(has_credit(&w.actions, p.guid, 863) && summons(&w.actions) == [3_451]);
    w.actor = Some(c_snap(3_451, 81_072, wizz.position));
    run(&r, wn, CH::JustSummoned, &mut w);
    assert_eq!(
        w.actions,
        [Act::SetStandState {
            target: wizz.guid,
            stand_state: UnitStandStateType::Dead as u8
        }]
    );

    let ran = c_snap(10_300, 81_073, Position::xyz(5510.0, -4910.0, 847.0));
    let (fire_id, altar_id) = (go_guid(177_417, 81_074), go_guid(177_404, 81_075));
    let mut rc = Ctx::new(ran.clone());
    (rc.actor, rc.quest_id) = (Some(p.clone()), 4_901);
    run(&r, rn, CH::QuestAccept, &mut rc);
    assert!(has_wp(&rc.actions, 82_402));
    rc.data_guid = fire_id;
    run_wp(&r, rn, 10, &mut rc);
    assert_eq!(spells(&rc.actions), [18_953]);
    let mut fc = GoCtx::new(fire_id, 177_417, ran.position, 1);
    run_go(&r, fnm, GH::OnGossipHello, &mut fc);
    assert!(has_act(&fc.actions, ran.guid, 1));
    let mut unl = GoCtx::new(go_guid(177_417, 81_076), 177_417, ran.position, 1);
    run_go(&r, fnm, GH::OnGossipHello, &mut unl);
    assert!(!has_act(&unl.actions, ran.guid, 1));
    rc.data_guid = altar_id;
    run(&r, rn, CH::SetGuidData, &mut rc);
    wp(&r, rn, 42, &mut rc);
    assert_eq!(summons(&rc.actions), vec![12_116, 12_116]);
    for low in [81_077, 81_078] {
        rc.actor = Some(c_snap(12_116, low, ran.position));
        fire(&r, rn, CH::JustSummoned, &mut rc);
    }
    (rc.movement_type, rc.movement_point_id) = (8, 1);
    run(&r, rn, CH::MovementInform, &mut rc);
    for _ in 0..30 {
        tick(&r, rn, 12_000, &mut rc);
    }
    assert!(has_credit(&rc.actions, p.guid, 4_901));
    clean(&[wizz.guid, ran.guid, fire_id, altar_id]);
}

#[test]
fn silithus_eternal_board_sequence() {
    let r = reg();
    let (trn, an) = ("npc_anachronos_quest_trigger", "npc_anachronos_the_ancient");
    let tear = go_guid(180_633, 81_080);
    let trig = c_snap(15_454, 81_081, Position::xyz(-8030.0, 1535.0, 2.61));
    let mut p = p_snap(81_082, trig.position);
    p.active_quest_ids.push(8_519);

    let mut tgo = GoCtx::new(tear, 180_633, trig.position, 1);
    (tgo.actor, tgo.quest_id) = (Some(p.clone()), 8_519);
    run_go(&r, "go_crystalline_tear", GH::OnQuestAccept, &mut tgo);
    assert!(tgo.actions.is_empty());

    let mut tc = Ctx::new(trig.clone());
    fire(&r, trn, CH::Reset, &mut tc);
    (tc.data_id, tc.data_guid) = (0, tear);
    fire(&r, trn, CH::SetGuidData, &mut tc);
    run_go(&r, "go_crystalline_tear", GH::OnQuestAccept, &mut tgo);
    assert_eq!(
        summons(&tgo.actions),
        [15_378, 15_379, 15_380, 15_382, 15_381]
    );
    let mer = c_snap(15_378, 81_090, trig.position);
    tc.actor = Some(mer.clone());
    run(&r, trn, CH::JustSummoned, &mut tc);
    assert!(tc.actions.contains(&Act::SetDisplayId {
        target: mer.guid,
        display_id: 15_420
    }));
    step(&r, trn, 2_000, &mut tc);
    assert!(summons(&tc.actions).len() >= 31);
    let mut far = p.clone();
    far.position = Position::xyz(-7900.0, 1535.0, 2.61);
    tc.actor = Some(far);
    step(&r, trn, 100, &mut tc);
    assert!(has_fail(&tc.actions, 8_519));

    let ana = c_snap(15_381, 81_083, trig.position);
    let mut ac = Ctx::new(ana.clone());
    run(&r, an, CH::Reset, &mut ac);
    assert!(ac.actions.contains(&Act::SetUnitFlags {
        target: ana.guid,
        flags: UnitFlags::NON_ATTACKABLE.bits(),
    }));
    step(&r, an, 2_000, &mut ac);
    assert!(talks(&ac.actions).is_empty());
    for (id, g) in [
        (0, p.guid),
        (1, trig.guid),
        (0, c_snap(15_382, 81_084, trig.position).guid),
        (0, c_snap(15_380, 81_085, trig.position).guid),
        (0, c_snap(15_379, 81_086, trig.position).guid),
        (0, c_snap(15_378, 81_087, trig.position).guid),
    ] {
        (ac.data_id, ac.data_guid) = (id, g);
        fire(&r, an, CH::SetGuidData, &mut ac);
    }
    ac.actions.clear();
    for _ in 0..67 {
        tick(&r, an, 15_000, &mut ac);
    }
    assert!(
        has_credit(&ac.actions, p.guid, 8_519)
            && spells(&ac.actions).contains(&25_105)
            && spells(&ac.actions).contains(&33_806)
            && has_act(&ac.actions, trig.guid, 3)
    );
    clean(&[tear, trig.guid, ana.guid]);
}

#[test]
fn silithus_war_spawn_and_wind_stone() {
    let (r, qn, wn) = (reg(), "npc_qiraj_war_spawn", "go_wind_stone");
    let pos = Position::xyz(-7500.0, 1500.0, 5.0);
    let trig = c_snap(15_454, 81_094, pos).guid;
    let wasp = c_snap(15_414, 81_088, pos);
    let mut wc = Ctx::new(wasp.clone());
    (wc.data_id, wc.data_guid) = (0, trig);
    fire(&r, qn, CH::SetGuidData, &mut wc);
    step(&r, qn, 38_500, &mut wc);
    assert!(spells(&wc.actions).contains(&28_528) && spells(&wc.actions).contains(&33_652));
    (wc.data_id, wc.data_value) = (1, 1);
    run(&r, qn, CH::SetData, &mut wc);
    step(&r, qn, 100, &mut wc);
    assert!(!spells(&wc.actions).contains(&33_652));
    run(&r, qn, CH::JustDied, &mut wc);
    assert!(has_act(&wc.actions, trig, 2));

    let mut p = p_snap(81_095, pos);
    let ws = go_guid(180_456, 81_096);
    let mut c = GoCtx::new(ws, 180_456, pos, 1);
    c.actor = Some(p.clone());
    run_go(&r, wn, GH::OnGossipHello, &mut c);
    assert!(spells(&c.actions) == vec![24_803] && gossips(&c.actions) == 0);

    p.active_aura_spell_ids.push(24_746);
    p.item_counts.push((20_416, 1));
    c.actor = Some(p.clone());
    run_go(&r, wn, GH::OnGossipHello, &mut c);
    assert_eq!(gossips(&c.actions), 2);
    c.gossip_action = 1_002;
    run_go(&r, wn, GH::OnGossipSelect, &mut c);
    assert!(summons(&c.actions) == vec![15_209] && spells(&c.actions) == vec![24_747]);

    run_go(&r, wn, GH::OnGossipSelect, &mut c);
    assert!(summons(&c.actions).is_empty());
    c.action_id = 0;
    run_go(&r, wn, GH::DoAction, &mut c);
    run_go(&r, wn, GH::OnGossipSelect, &mut c);
    assert!(summons(&c.actions).is_empty());
    c.action_id = 1;
    run_go(&r, wn, GH::DoAction, &mut c);
    run_go(&r, wn, GH::OnGossipSelect, &mut c);
    assert_eq!(summons(&c.actions), vec![15_209]);

    let gws = go_guid(180_466, 81_097);
    p.active_aura_spell_ids.extend_from_slice(&[24_748, 24_782]);
    p.item_counts.push((20_447, 1));
    let mut gc = GoCtx::new(gws, 180_466, pos, 1);
    (gc.actor, gc.gossip_action) = (Some(p), 1_012);
    run_go(&r, wn, GH::OnGossipSelect, &mut gc);
    assert!(summons(&gc.actions) == vec![15_203] && spells(&gc.actions) == vec![24_787]);
    clean(&[wasp.guid, ws, gws]);
}
