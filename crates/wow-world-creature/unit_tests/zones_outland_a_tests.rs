// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `16` non-spell Outland
//! Shard A Zone World Scripts (`zone_blades_edge_mountains.cpp`,
//! `zone_hellfire_peninsula.cpp`, and `zone_nagrand.cpp`).

use std::collections::HashSet;

use wow_constants::unit::{NPCFlags1, UnitFlags};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup, get_world_script_state_like_cpp as get_st,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp as Reg;
use crate::world_scripts::types::{
    ConditionScriptCtxLikeCpp as CondCtx, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp as Ctx, GameObjectHookKindLikeCpp as GH,
    GameObjectScriptCtxLikeCpp as GoCtx, WorldScriptUnitSnapLikeCpp as Snap,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_OUTLAND_A, register_outland_a};

struct T(Reg);

impl T {
    fn new() -> Self {
        let mut r = Reg::new();
        register_outland_a(&mut r);
        Self(r)
    }

    fn run(&self, n: &str, h: CH, s: &Snap, f: impl FnOnce(&mut Ctx)) -> Ctx {
        let mut ctx = Ctx::new(s.clone());
        f(&mut ctx);
        assert!(self.0.dispatch_creature_hook(n, h, &mut ctx));
        ctx
    }

    fn call(&self, n: &str, h: CH, s: &Snap) -> Vec<Act> {
        self.run(n, h, s, |_| {}).actions
    }
    fn tick(&self, n: &str, s: &Snap, ms: u32) -> Vec<Act> {
        self.run(n, CH::UpdateAi, s, |c| c.diff_ms = ms).actions
    }
    fn tick_a(&self, n: &str, s: &Snap, a: &Snap, ms: u32) -> Vec<Act> {
        self.run(n, CH::UpdateAi, s, |c| {
            (c.actor, c.diff_ms) = (Some(a.clone()), ms);
        })
        .actions
    }
    fn actor(&self, n: &str, h: CH, s: &Snap, a: &Snap) -> Ctx {
        self.run(n, h, s, |c| c.actor = Some(a.clone()))
    }
    fn hit(&self, n: &str, h: CH, s: &Snap, sp: u32, a: &Snap) -> Vec<Act> {
        self.run(n, h, s, |c| {
            (c.spell_id, c.actor) = (sp, Some(a.clone()));
        })
        .actions
    }
    fn data(&self, n: &str, s: &Snap, id: u32, val: u32) -> Vec<Act> {
        self.run(n, CH::SetData, s, |c| (c.data_id, c.data_value) = (id, val))
            .actions
    }
    fn guid(&self, n: &str, s: &Snap, id: u32, g: ObjectGuid) -> Vec<Act> {
        self.run(n, CH::SetGuidData, s, |c| {
            (c.data_id, c.data_guid) = (id, g);
        })
        .actions
    }
    fn act(&self, n: &str, s: &Snap, id: i32) -> Vec<Act> {
        self.run(n, CH::DoAction, s, |c| c.action_id = id).actions
    }
    fn mi(&self, n: &str, s: &Snap, mt: u32, pt: u32) -> Vec<Act> {
        self.run(n, CH::MovementInform, s, |c| {
            (c.movement_type, c.movement_point_id) = (mt, pt);
        })
        .actions
    }
    fn wp(&self, n: &str, s: &Snap, path: u32, pt: u32) -> Vec<Act> {
        self.run(n, CH::WaypointReached, s, |c| {
            (c.data_id, c.movement_point_id) = (path, pt);
        })
        .actions
    }
    fn dmg(&self, n: &str, s: &Snap, hp: u64, dmg: u32, a: Option<&Snap>) -> Ctx {
        self.run(n, CH::DamageTaken, s, |c| {
            (c.creature.health, c.damage, c.actor) = (hp, dmg, a.cloned());
        })
    }
    fn go(&self, n: &str, h: GH, g: ObjectGuid, p: Position, a: &Snap, sp: u32) -> GoCtx {
        let mut ctx = GoCtx::new(g, g.entry(), p, 530);
        (ctx.actor, ctx.spell_id) = (Some(a.clone()), sp);
        assert!(self.0.dispatch_gameobject_hook(n, h, &mut ctx));
        ctx
    }
    fn cond(&self, src: &Snap, tgt: Option<&Snap>) -> Option<bool> {
        let mut c = CondCtx {
            source: src.clone(),
            target: tgt.cloned(),
            ..Default::default()
        };
        self.0
            .dispatch_condition("conditition_nagrand_banner", &mut c)
    }
}

fn pl(low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_player(1, low), 530);
    (s.position, s.health, s.max_health) = (pos, 1000, 1000);
    s
}

fn cr(entry: u32, low: i64, pos: Position) -> Snap {
    let g = ObjectGuid::create_creature_like_cpp(1, 530, entry, low);
    let mut s = Snap::minimal_like_cpp(g, 530);
    (s.entry, s.position, s.health, s.max_health) = (entry, pos, 1000, 1000);
    s
}

fn gg(realm: u16, entry: u32, low: i64) -> ObjectGuid {
    ObjectGuid::create_gameobject_like_cpp(realm, 530, entry, low)
}

fn spells(acts: &[Act]) -> Vec<u32> {
    acts.iter()
        .filter_map(|a| match a {
            Act::CastSpell { spell_id, .. } => Some(*spell_id),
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

#[test]
fn outland_a_registers_exact_sixteen_names_and_categories_without_duplicates() {
    let expected = [
        "npc_nether_drake",
        "go_legion_obelisk",
        "npc_simon_bunny",
        "go_simon_cluster",
        "go_apexis_relic",
        "npc_oscillating_frequency_scanner_master_bunny",
        "npc_colonel_jules",
        "npc_barada",
        "npc_magister_aledis",
        "npc_watch_commander_leonus",
        "npc_infernal_rain_hellfire",
        "npc_fear_controller",
        "npc_maghar_captive",
        "npc_kurenai_captive",
        "npc_nagrand_banner",
        "conditition_nagrand_banner",
    ];
    assert_eq!(SCRIPT_NAMES_OUTLAND_A, &expected);
    let uniq: HashSet<&str> = SCRIPT_NAMES_OUTLAND_A.iter().copied().collect();
    assert_eq!(uniq.len(), 16);

    let t = T::new();
    let c = t.0.counts();
    assert_eq!(
        (c.creatures, c.gameobjects, c.conditions, c.total()),
        (12, 3, 1, 16)
    );
    for name in ["go_legion_obelisk", "go_simon_cluster", "go_apexis_relic"] {
        assert!(t.0.has_gameobject_script(name));
    }
    assert!(t.0.has_condition_script("conditition_nagrand_banner"));
    for name in expected {
        if !name.starts_with("go_") && !name.starts_with("conditition_") {
            assert!(t.0.has_creature_script(name), "missing {name}");
        }
    }
}

#[test]
fn blades_edge_nether_drake_phase_modulator_nihil_and_combat_timers() {
    let (t, sn) = (T::new(), "npc_nether_drake");
    let pos = Position::xyz(2900.0, 4700.0, 280.0);
    let (mut drake, mut mage, mut war) =
        (cr(21_821, 94_001, pos), pl(94_002, pos), pl(94_003, pos));
    (mage.class_id, war.class_id) = (8, 1);
    t.call(sn, CH::Reset, &drake);

    assert!(
        t.hit(sn, CH::SpellHit, &drake, 37_573, &cr(1, 94_004, pos))
            .is_empty()
    );
    assert!(t.hit(sn, CH::SpellHit, &drake, 12_345, &mage).is_empty());

    let (evade, na, un) = (
        Act::EnterEvadeMode { target: drake.guid },
        UnitFlags::NON_ATTACKABLE.bits(),
        UnitFlags::UNINTERACTIBLE.bits(),
    );
    let mut hit_nihil = false;
    for _ in 0..80 {
        let a = t.hit(sn, CH::SpellHit, &drake, 37_573, &mage);
        if a.contains(&evade) {
            hit_nihil = true;
            assert!(a.contains(&Act::SetUnitFlags {
                target: drake.guid,
                flags: na
            }));
            break;
        }
    }
    assert!(hit_nihil && t.run(sn, CH::MoveInLineOfSight, &drake, |_| {}).handled);
    let inter = t.hit(sn, CH::SpellHit, &drake, 37_573, &mage);
    assert_eq!(talks(&inter), vec![(drake.guid, 4)]);
    assert!(inter.contains(&Act::RemoveUnitFlags {
        target: drake.guid,
        flags: na
    }));

    for _ in 0..80 {
        if t.hit(sn, CH::SpellHit, &drake, 37_573, &mage)
            .contains(&evade)
        {
            break;
        }
    }
    for (step, dt) in [(0u8, 3_000), (1, 5_000), (2, 5_000), (3, 5_000)] {
        assert_eq!(talks(&t.tick(sn, &drake, dt)), vec![(drake.guid, step)]);
    }
    let fly = t.tick(sn, &drake, 5_000);
    assert!(fly.contains(&Act::SetUnitFlags {
        target: drake.guid,
        flags: un
    }));
    assert!(fly.iter().any(
        |a| matches!(a, Act::MovePoint { point_id: 0, destination: d, .. }
            if (d.x - 2950.0).abs() < 1e-3 && (d.z - 330.0).abs() < 1e-3)
    ));
    assert_eq!(
        t.mi(sn, &drake, 8, 0),
        vec![Act::DespawnSelf { delay_ms: 1 }]
    );

    t.call(sn, CH::Reset, &drake);
    drake.in_combat = true;
    assert_eq!(spells(&t.tick_a(sn, &drake, &war, 10_000)), vec![38_881]);
    t.call(sn, CH::Reset, &drake);
    assert_eq!(
        spells(&t.tick_a(sn, &drake, &mage, 15_000)),
        vec![36_513, 38_884, 38_881]
    );
    let _ = cleanup(drake.guid);
}

#[test]
fn blades_edge_legion_obelisk_and_scanner_master_bunny() {
    let (t, ob) = (T::new(), "go_legion_obelisk");
    let pos = Position::xyz(2940.0, 4770.0, 284.0);
    let sentinel = gg(94, 185_193, 0);
    let _ = cleanup(sentinel);
    let mut p = pl(94_010, pos);
    let obs = [185_193, 185_195, 185_196, 185_197, 185_198];

    for (i, &e) in obs.iter().enumerate() {
        let g = gg(94, e, 94_011 + i as i64);
        let c = t.go(ob, GH::OnGossipHello, g, pos, &p, 0);
        assert!(c.handled && c.actions.is_empty());
    }
    p.active_quest_ids.push(10_821);
    for (i, &e) in obs.iter().enumerate() {
        let g = gg(94, e, 94_020 + i as i64);
        let c = t.go(ob, GH::OnGossipHello, g, pos, &p, 0);
        assert_eq!(
            summons(&c.actions),
            if i == 4 { vec![19_963] } else { vec![] }
        );
    }
    let rep = t.go(ob, GH::OnGossipHello, gg(94, 185_193, 94_029), pos, &p, 0);
    assert!(rep.actions.is_empty());
    let _ = cleanup(sentinel);

    let sn = "npc_oscillating_frequency_scanner_master_bunny";
    let sc = cr(21_758, 94_030, Position::xyz(2500.0, 5000.0, 200.0));
    let near = cr(21_759, 94_031, Position::xyz(2510.0, 5000.0, 200.0));
    assert_eq!(
        t.actor(sn, CH::JustAppeared, &sc, &near).actions,
        vec![Act::DespawnSelf { delay_ms: 0 }]
    );
    let ok = t.call(sn, CH::JustAppeared, &sc);
    assert_eq!(summons(&ok), vec![21_759]);
    assert!(ok.contains(&Act::SpawnGameObject {
        summoner: sc.guid,
        entry: 184_926,
        position: sc.position,
        despawn_secs: 50,
    }));
    assert!(ok.contains(&Act::DespawnSelf { delay_ms: 50_000 }));
    assert!(t.tick(sn, &sc, 500).is_empty());
    t.actor(sn, CH::IsSummonedBy, &sc, &p);
    assert!(t.tick(sn, &sc, 2_999).is_empty());
    assert_eq!(spells(&t.tick(sn, &sc, 1)), vec![37_408]);
    let _ = cleanup(sc.guid);
}

#[test]
fn blades_edge_apexis_relic_and_simon_cluster() {
    let (t, pos) = (T::new(), Position::xyz(2800.0, 5600.0, 290.0));
    let (ar, cl, bn) = ("go_apexis_relic", "go_simon_cluster", "npc_simon_bunny");
    let mut p = pl(94_040, pos);
    let (rg, mg, cg) = (
        gg(1, 185_890, 94_041),
        gg(1, 185_944, 94_042),
        gg(1, 185_900, 94_043),
    );

    assert_eq!(
        t.go(ar, GH::OnGossipHello, rg, pos, &p, 0).actions,
        vec![Act::SendGossipMenu {
            player: p.guid,
            text_id: 10_948,
            sender: rg
        }]
    );
    assert_eq!(
        t.go(ar, GH::OnGossipSelect, rg, pos, &p, 0).actions,
        vec![Act::CloseGossipMenu { player: p.guid }]
    );
    p.item_counts.push((32_569, 1));
    let s1 = t.go(ar, GH::OnGossipSelect, rg, pos, &p, 0).actions;
    assert_eq!((spells(&s1), summons(&s1)), (vec![41_145], vec![22_923]));
    p.item_counts[0].1 = 34;
    assert!(summons(&t.go(ar, GH::OnGossipSelect, mg, pos, &p, 0).actions).is_empty());
    p.item_counts[0].1 = 35;
    let g1 = t.go(ar, GH::OnGossipSelect, mg, pos, &p, 0).actions;
    assert_eq!((spells(&g1), summons(&g1)), (vec![41_146], vec![22_923]));

    let far = t.go(cl, GH::OnGossipHello, cg, pos, &p, 40_244).actions;
    assert!(!far.iter().any(|a| matches!(a, Act::SetData { .. })));

    let bunny = cr(22_923, 94_044, pos);
    t.guid(bn, &bunny, 0, p.guid);
    let near = t.go(cl, GH::OnGossipHello, cg, pos, &p, 40_244).actions;
    assert!(near.contains(&Act::SetData {
        target: bunny.guid,
        id: 185_900,
        value: 0
    }));
    t.call(bn, CH::CorpseRemoved, &bunny);
}

#[test]
fn blades_edge_simon_bunny_rounds_and_punishment() {
    let (t, bn) = (T::new(), "npc_simon_bunny");
    let pos = Position::xyz(2810.0, 5610.0, 290.0);
    let (p, bunny) = (pl(94_046, pos), cr(22_923, 94_047, pos));
    t.guid(bn, &bunny, 0, p.guid);
    for (e, d) in [
        (185_900, 7369),
        (185_901, 7373),
        (185_902, 7371),
        (185_903, 7375),
    ] {
        t.data(bn, &bunny, e, d);
    }
    for dt in [1_000, 1_000, 1_000, 1_500] {
        t.tick_a(bn, &bunny, &p, dt);
    }
    let want = get_st(bunny.guid).expect("simon").u32_slots[4] & 3;
    t.data(bn, &bunny, 185_900 + want, 0);
    assert_eq!(get_st(bunny.guid).expect("st").i32_slots[1], 1);

    assert!(spells(&t.act(bn, &bunny, 9)).contains(&41_241));
    let sht = t.hit(bn, CH::SpellHitTarget, &bunny, 41_241, &p);
    assert!(matches!(
        sht.as_slice(),
        [Act::CastSpell {
            spell_id: 40_065,
            bp0: Some(330),
            triggered: true,
            ..
        }]
    ));
    let mut last = Vec::new();
    for _ in 0..3 {
        last = t.act(bn, &bunny, 9);
    }
    assert!(last.contains(&Act::DespawnSelf { delay_ms: 1_000 }));

    t.guid(bn, &bunny, 1, p.guid);
    assert_eq!(summons(&t.act(bn, &bunny, 9)), vec![22_275]);
    let guard = cr(22_275, 94_048, pos);
    let sa = Act::StartAttack {
        attacker: guard.guid,
        victim: p.guid,
    };
    assert_eq!(
        t.actor(bn, CH::JustSummoned, &bunny, &guard).actions,
        vec![sa]
    );
    t.call(bn, CH::CorpseRemoved, &bunny);
}

#[test]
fn hellfire_colonel_jules_and_barada_exorcism_event() {
    let (t, jn, bn) = (T::new(), "npc_colonel_jules", "npc_barada");
    let pos = Position::xyz(-710.0, 2750.0, 102.0);
    let (jules, barada, p) = (
        cr(22_432, 94_050, pos),
        cr(22_431, 94_051, pos),
        pl(94_052, pos),
    );

    t.call(jn, CH::Reset, &jules);
    let j0 = t.run(jn, CH::GossipHello, &jules, |c| {
        (c.actor, c.menu_id) = (Some(p.clone()), 555);
    });
    let menu = Act::SendGossipMenu {
        player: p.guid,
        text_id: 555,
        sender: jules.guid,
    };
    assert_eq!(j0.actions, vec![menu]);
    let gos = Act::SetNpcFlags {
        target: barada.guid,
        flags: NPCFlags1::GOSSIP.bits(),
    };
    assert!(t.call(bn, CH::Reset, &barada).contains(&gos));
    t.guid(bn, &barada, 0, jules.guid);

    let gs = |opt: u32| {
        t.run(bn, CH::GossipSelect, &barada, |c| {
            (c.actor, c.gossip_list_id) = (Some(p.clone()), opt);
        })
    };
    let (b_neg, b_go) = (gs(0), gs(1));
    assert!(!b_neg.handled && b_neg.actions.is_empty());
    assert!(
        !b_go.handled
            && talks(&b_go.actions) == vec![(barada.guid, 0), (jules.guid, 0), (barada.guid, 1)]
    );
    assert!(matches!(
        t.mi(bn, &barada, 8, 0).as_slice(),
        [Act::MovePoint { point_id: 1, .. }]
    ));
    t.mi(bn, &barada, 8, 1);

    let mut all = Vec::new();
    for _ in 0..22 {
        all.extend(t.tick(bn, &barada, 20_000));
    }
    for action_id in [2, 3, 4] {
        assert!(all.contains(&Act::DoAction {
            target: jules.guid,
            action_id
        }));
    }
    assert!(talks(&all).contains(&(barada.guid, 7)));

    let credit = Act::KillCredit {
        player: p.guid,
        creature_entry: 22_432,
    };
    assert!(
        t.actor(jn, CH::GossipHello, &jules, &p)
            .actions
            .contains(&credit)
    );
    t.tick(bn, &barada, 120_000);
    assert!(
        !t.actor(jn, CH::GossipHello, &jules, &p)
            .actions
            .contains(&credit)
    );

    assert_eq!(spells(&t.act(jn, &jules, 2)), vec![39_283, 39_284]);
    assert!(!summons(&t.tick(jn, &jules, 10_000)).is_empty());
    assert_eq!(summons(&t.mi(jn, &jules, 8, 8)), vec![22_506, 22_506]);
    let home = Act::DoAction {
        target: jules.guid,
        action_id: 4,
    };
    assert!(t.call(bn, CH::JustDied, &barada).contains(&home));
    let _ = (cleanup(jules.guid), cleanup(barada.guid));
}

#[test]
fn hellfire_magister_aledis_duel() {
    let (t, sn) = (T::new(), "npc_magister_aledis");
    let pos = Position::xyz(-200.0, 2200.0, 50.0);
    let mut aledis = cr(20_159, 94_060, pos);
    aledis.faction_id = 1719;
    let p = pl(94_061, Position::xyz(-195.0, 2200.0, 50.0));

    let imm = Act::SetUnitFlags {
        target: aledis.guid,
        flags: UnitFlags::IMMUNE_TO_PC.bits(),
    };
    assert!(t.call(sn, CH::Reset, &aledis).contains(&imm));
    let gs = t.actor(sn, CH::GossipSelect, &aledis, &p);
    assert!(
        gs.handled
            && gs.actions.contains(&Act::Dismount {
                target: aledis.guid
            })
    );
    assert_eq!(talks(&t.tick(sn, &aledis, 2_000)), vec![(aledis.guid, 0)]);
    let fac = Act::SetFaction {
        target: aledis.guid,
        faction_id: 16,
    };
    assert!(t.tick(sn, &aledis, 2_000).contains(&fac));
    assert_eq!(spells(&t.tick(sn, &aledis, 5_000)), vec![20_823, 11_831]);

    let hi = t.dmg(sn, &aledis, 500, 100, None);
    assert!(hi.damage == 100 && hi.actions.is_empty());
    let lo = t.dmg(sn, &aledis, 250, 100, None);
    let qg = Act::SetNpcFlags {
        target: aledis.guid,
        flags: NPCFlags1::QUEST_GIVER.bits(),
    };
    assert_eq!((lo.damage, talks(&lo.actions)), (0, vec![(aledis.guid, 1)]));
    assert!(lo.actions.contains(&qg));
    assert_eq!(
        t.tick(sn, &aledis, 60_000),
        vec![Act::EnterEvadeMode {
            target: aledis.guid
        }]
    );
    let _ = cleanup(aledis.guid);
}

#[test]
fn hellfire_barrage_leonus_infernal_rain_and_fear_controller() {
    let (t, pos) = (T::new(), Position::xyz(-200.0, 2200.0, 50.0));
    let (ln, rn, fnm) = (
        "npc_watch_commander_leonus",
        "npc_infernal_rain_hellfire",
        "npc_fear_controller",
    );
    let (leonus, rain, tgt, fear) = (
        cr(19_394, 94_062, pos),
        cr(18_729, 94_063, pos),
        cr(18_729, 94_064, pos),
        cr(19_393, 94_065, pos),
    );
    t.guid(ln, &leonus, 0, rain.guid);
    t.guid(ln, &leonus, 0, fear.guid);
    t.data(ln, &leonus, 85, 0);
    assert!(t.tick(ln, &leonus, 2_000).is_empty());
    t.data(ln, &leonus, 85, 1);
    let la = t.tick(ln, &leonus, 1_000);
    assert_eq!(talks(&la), vec![(leonus.guid, 0)]);
    assert!(la.contains(&Act::Emote {
        target: leonus.guid,
        emote_id: 22
    }));
    for target in [rain.guid, fear.guid] {
        assert!(la.contains(&Act::SetData {
            target,
            id: 1,
            value: 0
        }));
    }

    t.guid(rn, &rain, 2, tgt.guid);
    t.data(rn, &rain, 1, 0);
    assert_eq!(spells(&t.tick(rn, &rain, 1_000)), vec![33_814]);
    t.tick(rn, &rain, 60_000);
    assert!(t.tick(rn, &rain, 5_000).is_empty());

    t.data(fnm, &fear, 1, 0);
    assert_eq!(spells(&t.tick(fnm, &fear, 1_000)), vec![33_815]);
    assert_eq!(spells(&t.tick(fnm, &fear, 10_000)), vec![33_815]);
    for g in [leonus.guid, rain.guid, fear.guid] {
        let _ = cleanup(g);
    }
}

#[test]
fn nagrand_maghar_and_kurenai_captives_escort_and_combat() {
    let (t, mn, kn) = (T::new(), "npc_maghar_captive", "npc_kurenai_captive");
    let pos = Position::xyz(-1560.0, 8530.0, 2.0);
    let (p, mut mag, kur) = (
        pl(94_070, pos),
        cr(18_210, 94_071, pos),
        cr(18_209, 94_072, pos),
    );
    let qa = |n: &str, s: &Snap, q: u32| {
        t.run(n, CH::QuestAccept, s, |c| {
            (c.actor, c.quest_id) = (Some(p.clone()), q);
        })
        .actions
    };
    assert!(qa(mn, &mag, 99_999).is_empty() && qa(kn, &kur, 99_999).is_empty());
    let (m_qa, k_qa) = (qa(mn, &mag, 9_868), qa(kn, &kur, 9_879));
    assert_eq!(summons(&m_qa), vec![18_203, 18_202, 18_211]);
    assert_eq!(summons(&k_qa), vec![18_203, 18_211, 18_207]);
    let mw = Act::StartWaypoint {
        target: mag.guid,
        path_id: 145_682,
        repeat: false,
    };
    let kw = Act::StartWaypoint {
        target: kur.guid,
        path_id: 145_674,
        repeat: false,
    };
    assert!(m_qa.contains(&mw) && k_qa.contains(&kw));

    let tot = cr(2_630, 94_073, pos);
    assert!(t.actor(mn, CH::JustSummoned, &mag, &tot).actions.is_empty());
    let brute = cr(18_211, 94_074, pos);
    let m_js = t.actor(mn, CH::JustSummoned, &mag, &brute).actions;
    let k_js = t.actor(kn, CH::JustSummoned, &kur, &brute).actions;
    assert_eq!(
        (talks(&m_js), talks(&k_js)),
        (vec![(brute.guid, 0)], vec![(kur.guid, 1)])
    );

    assert_eq!(
        summons(&t.wp(mn, &mag, 0, 7)),
        vec![18_202, 18_202, 18_207, 18_207]
    );
    let fail = Act::FailQuest {
        player: p.guid,
        quest_id: 9_879,
    };
    assert_eq!(t.call(kn, CH::JustDied, &kur), vec![fail]);
    let ok = Act::AreaExploredOrEventHappens {
        player: p.guid,
        quest_id: 9_868,
    };
    assert!(t.wp(mn, &mag, 0, 16).contains(&ok));
    assert!(t.call(mn, CH::JustDied, &mag).is_empty());

    assert_eq!(
        spells(&t.actor(mn, CH::JustEngagedWith, &mag, &brute).actions),
        vec![15_786]
    );
    mag.in_combat = true;
    assert_eq!(
        spells(&t.tick_a(mn, &mag, &brute, 6_000)),
        vec![16_006, 12_548]
    );
    mag.health = 200;
    assert_eq!(spells(&t.tick_a(mn, &mag, &brute, 100)), vec![12_491]);
    let _ = (cleanup(mag.guid), cleanup(kur.guid));
}

#[test]
fn nagrand_banner_condition_waypoints_and_variants() {
    let (t, sn) = (T::new(), "npc_nagrand_banner");
    let pos = Position::xyz(-1800.0, 6800.0, 10.0);
    let (p, mut sb) = (pl(94_080, pos), cr(17_146, 94_081, pos));

    assert_eq!(t.cond(&p, None), Some(false));
    assert_eq!(t.cond(&cr(99_999, 94_082, pos), None), Some(false));
    assert_eq!(t.cond(&p, Some(&sb)), Some(true));
    t.run(sn, CH::SpellHit, &sb, |c| c.spell_id = 32_314);
    assert_eq!(t.cond(&p, Some(&sb)), Some(false));
    t.call(sn, CH::Reset, &sb);
    assert_eq!(t.cond(&p, Some(&sb)), Some(false));
    t.call(sn, CH::CorpseRemoved, &sb);
    assert_eq!(t.cond(&p, Some(&sb)), Some(true));

    assert!(t.wp(sn, &sb, 999, 11).is_empty());
    for (pt, emote_id) in [(3, 69), (4, 1), (7, 69), (8, 1), (10, 25), (11, 21)] {
        assert_eq!(
            t.wp(sn, &sb, 4_816_480, pt),
            vec![Act::Emote {
                target: sb.guid,
                emote_id
            }]
        );
    }

    t.actor(sn, CH::JustEngagedWith, &sb, &p);
    sb.in_combat = true;
    let cast_tick = |ms: u32| {
        spells(
            &t.run(sn, CH::UpdateAi, &sb, |c| {
                (c.apply, c.diff_ms) = (true, ms);
            })
            .actions,
        )
    };
    let (s1, s2) = (cast_tick(4_000), cast_tick(2_000));
    assert!(!s1.contains(&31_999) && s1.contains(&34_447) && s2.contains(&31_999));
    assert!(s1.contains(&22_744) || s2.contains(&22_744));
    assert!(matches!(
        t.dmg(sn, &sb, 200, 100, None).actions.as_slice(),
        [Act::CustomNote {
            tag: "flee_for_assistance",
            ..
        }]
    ));

    let mut cult = cr(17_147, 94_083, pos);
    t.actor(sn, CH::JustEngagedWith, &cult, &p);
    cult.in_combat = true;
    assert_eq!(spells(&t.tick(sn, &cult, 4_500)), vec![32_000]);

    for (entry, low, hp, sp) in [(17_148, 94_084, 550, 31_996), (18_391, 94_085, 700, 33_316)] {
        let m = cr(entry, low, pos);
        assert_eq!(spells(&t.dmg(sn, &m, hp, 100, Some(&p)).actions), vec![sp]);
        assert!(t.dmg(sn, &m, hp, 100, Some(&p)).actions.is_empty());
        let _ = cleanup(m.guid);
    }
    let mut sh_m = cr(18_064, 94_086, pos);
    t.actor(sn, CH::JustEngagedWith, &sh_m, &p);
    sh_m.in_combat = true;
    assert_eq!(spells(&t.tick(sn, &sh_m, 6_000)), vec![15_038, 12_548]);
    assert_eq!(spells(&t.tick(sn, &sh_m, 12_000)), vec![12_548]);
    assert_eq!(
        spells(&t.dmg(sn, &sh_m, 550, 100, None).actions),
        vec![11_986]
    );
    for g in [sb.guid, cult.guid, sh_m.guid] {
        let _ = cleanup(g);
    }
}
