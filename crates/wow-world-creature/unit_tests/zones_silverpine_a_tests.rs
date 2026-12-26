// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `18` non-spell Silverpine
//! Forest Shard A (`p255-silverpine-a`) `WorldScript` ports from `TrinityCore`
//! 3.4.3 `zone_silverpine_forest.cpp`.

use std::collections::HashSet;

use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as clean, get_world_script_state_like_cpp as get_st,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp as Reg;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp as AtCtx,
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
    WorldScriptUnitSnapLikeCpp as Snap,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_SILVERPINE_A, register_silverpine_a};

struct T(Reg);

impl T {
    fn new() -> Self {
        let mut r = Reg::new();
        register_silverpine_a(&mut r);
        Self(r)
    }
    fn run(&self, n: &str, h: CH, s: &Snap, f: impl FnOnce(&mut Ctx)) -> Ctx {
        let mut c = Ctx::new(s.clone());
        f(&mut c);
        assert!(self.0.dispatch_creature_hook(n, h, &mut c), "{n} {h:?}");
        c
    }
    fn call(&self, n: &str, h: CH, s: &Snap) -> Vec<Act> {
        self.run(n, h, s, |_| {}).actions
    }
    fn tick(&self, n: &str, s: &Snap, ms: u32) -> Vec<Act> {
        self.run(n, CH::UpdateAi, s, |c| c.diff_ms = ms).actions
    }
    fn tick_a(&self, n: &str, s: &Snap, a: &Snap, ms: u32) -> Vec<Act> {
        let a = Some(a.clone());
        self.run(n, CH::UpdateAi, s, |c| (c.actor, c.diff_ms) = (a, ms))
            .actions
    }
    fn actor(&self, n: &str, h: CH, s: &Snap, a: &Snap) -> Vec<Act> {
        self.run(n, h, s, |c| c.actor = Some(a.clone())).actions
    }
    fn act(&self, n: &str, s: &Snap, id: i32) -> Vec<Act> {
        self.run(n, CH::DoAction, s, |c| c.action_id = id).actions
    }
    fn guid(&self, n: &str, s: &Snap, id: u32, g: ObjectGuid) {
        self.run(n, CH::SetGuidData, s, |c| {
            (c.data_id, c.data_guid) = (id, g)
        });
    }
    fn sd(&self, n: &str, s: &Snap, id: u32, val: u32) {
        self.run(n, CH::SetData, s, |c| (c.data_id, c.data_value) = (id, val));
    }
    fn pb(&self, n: &str, s: &Snap, a: &Snap, seat: i8, apply: bool) -> Vec<Act> {
        let a = Some(a.clone());
        self.run(n, CH::PassengerBoarded, s, |c| {
            (c.actor, c.seat_id, c.apply) = (a, seat, apply)
        })
        .actions
    }
    fn wp(&self, n: &str, s: &Snap, path: u32, pt: u32) -> Vec<Act> {
        self.run(n, CH::WaypointReached, s, |c| {
            (c.data_id, c.movement_point_id) = (path, pt)
        })
        .actions
    }
    fn qa(&self, n: &str, s: &Snap, p: Option<&Snap>, q: u32) -> Vec<Act> {
        let p = p.cloned();
        self.run(n, CH::QuestAccept, s, |c| (c.actor, c.quest_id) = (p, q))
            .actions
    }
    fn qr(&self, n: &str, s: &Snap, p: &Snap, q: u32) -> Vec<Act> {
        let p = Some(p.clone());
        self.run(n, CH::QuestReward, s, |c| (c.actor, c.quest_id) = (p, q))
            .actions
    }
    fn gs(&self, n: &str, s: &Snap, p: &Snap, action: u32) -> Ctx {
        let p = Some(p.clone());
        self.run(n, CH::GossipSelect, s, |c| {
            (c.actor, c.gossip_action) = (p, action)
        })
    }
    fn go(&self, h: GH, g: ObjectGuid, a: &Snap, q: u32) -> GoCtx {
        let mut c = GoCtx::new(g, g.entry(), Position::ZERO, 0);
        (c.actor, c.quest_id) = (Some(a.clone()), q);
        assert!(
            self.0
                .dispatch_gameobject_hook("go_silverpine_abandoned_outhouse", h, &mut c)
        );
        c
    }
    fn at(&self, entered: bool, unit: &Snap, inside: Vec<Snap>) -> AtCtx {
        let mut c = AtCtx {
            entered,
            unit: Some(unit.clone()),
            inside_units: inside,
            ..AtCtx::default()
        };
        assert!(self.0.dispatch_areatrigger_hook(
            "at_silverpine_forsaken_rear_guard",
            AtH::OnTrigger,
            &mut c
        ));
        c
    }
}

fn px(x: f32) -> Position {
    Position::xyz(x, 0.0, 0.0)
}
fn pl(low: i64, x: f32) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    (s.position, s.health, s.max_health) = (px(x), 1_000, 1_000);
    s
}
fn cr(entry: u32, low: i64, x: f32) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_creature_like_cpp(1, 0, entry, low), 0);
    (s.entry, s.position, s.health, s.max_health) = (entry, px(x), 1_000, 1_000);
    s
}
const fn sg_act(target: ObjectGuid, id: u32, guid: ObjectGuid) -> Act {
    Act::SetGuidData { target, id, guid }
}
const fn da_act(target: ObjectGuid, action_id: i32) -> Act {
    Act::DoAction { target, action_id }
}
const fn ds_act(delay_ms: u32) -> Act {
    Act::DespawnSelf { delay_ms }
}
fn spells(a: &[Act]) -> Vec<u32> {
    let f = |x: &Act| match x {
        Act::CastSpell { spell_id, .. } => Some(*spell_id),
        _ => None,
    };
    a.iter().filter_map(f).collect()
}
fn talks(a: &[Act]) -> Vec<(ObjectGuid, u8)> {
    let f = |x: &Act| match x {
        Act::Talk {
            speaker, text_id, ..
        } => Some((*speaker, *text_id)),
        _ => None,
    };
    a.iter().filter_map(f).collect()
}
fn wps(a: &[Act]) -> Vec<(ObjectGuid, u32)> {
    let f = |x: &Act| match x {
        Act::StartWaypoint {
            target, path_id, ..
        } => Some((*target, *path_id)),
        _ => None,
    };
    a.iter().filter_map(f).collect()
}
fn sums(a: &[Act]) -> Vec<u32> {
    let f = |x: &Act| match x {
        Act::SummonCreature { entry, .. } => Some(*entry),
        _ => None,
    };
    a.iter().filter_map(f).collect()
}
const fn dt_act(target: ObjectGuid, delay_ms: u32) -> Act {
    Act::DespawnTarget { target, delay_ms }
}
const fn rs_act(target: ObjectGuid, react_state: u8) -> Act {
    Act::SetReactState {
        target,
        react_state,
    }
}
fn note(a: &[Act], tag: &str) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::CustomNote { tag: t, .. } if *t == tag))
}

#[test]
fn silverpine_a_registers_exact_eighteen_names_and_categories_without_duplicates() {
    const EXPECTED: &[&str] = &[
        "npc_silverpine_horde_hauler",
        "npc_silverpine_grand_executor_mortuus",
        "npc_silverpine_fallen_human",
        "npc_silverpine_sylvanas_windrunner_high_command",
        "npc_silverpine_deathstalker",
        "npc_silverpine_worgen_renegade",
        "npc_silverpine_forsaken_trooper",
        "npc_silverpine_bat_handler_maggotbreath",
        "npc_silverpine_forsaken_bat",
        "go_silverpine_abandoned_outhouse",
        "npc_silverpine_deathstalker_rane_yorick",
        "npc_silverpine_armoire",
        "npc_silverpine_lord_darius_crowley_exsanguinate",
        "npc_silverpine_packleader_ivar_bloodfang_exsanguinate",
        "at_silverpine_forsaken_rear_guard",
        "npc_silverpine_salty_rocka",
        "npc_silverpine_apothecary_wormcrud",
        "npc_silverpine_admiral_hatchet",
    ];
    assert_eq!(SCRIPT_NAMES_SILVERPINE_A, EXPECTED);
    let uniq: HashSet<&str> = SCRIPT_NAMES_SILVERPINE_A.iter().copied().collect();
    assert_eq!((SCRIPT_NAMES_SILVERPINE_A.len(), uniq.len()), (18, 18));
    let t = T::new();
    let c = t.0.counts();
    assert_eq!(
        (c.creatures, c.gameobjects, c.areatriggers, c.total()),
        (16, 1, 1, 18)
    );
    assert!(t.0.has_gameobject_script("go_silverpine_abandoned_outhouse"));
    assert!(t.0.has_areatrigger_script("at_silverpine_forsaken_rear_guard"));
    for &n in EXPECTED {
        let non_cr = matches!(
            n,
            "go_silverpine_abandoned_outhouse" | "at_silverpine_forsaken_rear_guard"
        );
        assert_eq!(t.0.has_creature_script(n), !non_cr, "{n}");
    }
}

#[test]
fn silverpine_horde_hauler_and_deathstalker_parity() {
    const H: &str = "npc_silverpine_horde_hauler";
    let t = T::new();
    let (hauler, far_eng, eng) = (
        cr(44_731, 96_001, 0.0),
        cr(44_734, 96_002, 25.0),
        cr(44_734, 96_003, 5.0),
    );
    let (player, trooper) = (pl(96_004, 0.0), cr(44_732, 96_005, 0.0));

    t.call(H, CH::JustAppeared, &hauler);
    assert!(t.tick(H, &hauler, 7_999).is_empty());
    assert_eq!(wps(&t.tick(H, &hauler, 1)), vec![(hauler.guid, 3_578_480)]);
    t.actor(H, CH::MoveInLineOfSight, &hauler, &far_eng);
    assert!(t.pb(H, &hauler, &player, 2, true).is_empty());
    t.actor(H, CH::MoveInLineOfSight, &hauler, &eng);
    assert!(t.pb(H, &hauler, &player, 1, true).is_empty());
    assert_eq!(
        talks(&t.pb(H, &hauler, &player, 2, true)),
        vec![(eng.guid, 0)]
    );
    for (seat, path) in [
        (3, 3_578_560),
        (4, 3_578_568),
        (5, 3_578_576),
        (6, 3_578_584),
        (7, 3_578_592),
    ] {
        assert_eq!(
            wps(&t.pb(H, &hauler, &trooper, seat, false)),
            vec![(trooper.guid, path)]
        );
    }
    assert!(
        t.pb(H, &hauler, &trooper, 2, false).is_empty() && t.wp(H, &hauler, 999, 11).is_empty()
    );
    for (wp_id, tid) in [(11, 1u8), (35, 2), (60, 3)] {
        t.wp(H, &hauler, 3_578_480, wp_id);
        let a = t.tick(H, &hauler, 1_000);
        assert_eq!(talks(&a), vec![(eng.guid, tid)]);
        if wp_id == 60 {
            assert!(spells(&a) == vec![83_477] && note(&a, "set_unit_flag3"));
        }
    }
    assert_eq!(t.wp(H, &hauler, 3_578_480, 63), vec![ds_act(1_000)]);
    let _ = clean(hauler.guid);
    let ds = cr(44_789, 96_006, 0.0);
    assert!(note(
        &t.call("npc_silverpine_deathstalker", CH::JustAppeared, &ds),
        "set_power_type"
    ));
}

#[test]
fn silverpine_mortuus_warchief_cometh_and_fallen_human_parity() {
    const M: &str = "npc_silverpine_grand_executor_mortuus";
    const F: &str = "npc_silverpine_fallen_human";
    let t = T::new();
    let (m, sylv, agatha) = (
        cr(44_615, 96_010, 0.0),
        cr(44_365, 96_011, 10.0),
        cr(44_608, 96_012, 12.0),
    );
    let (p, g, cr_n, el) = (
        cr(44_630, 96_013, 0.0),
        cr(44_629, 96_014, 0.0),
        cr(44_640, 96_015, 0.0),
        cr(44_636, 96_016, 0.0),
    );
    t.qa(M, &m, None, 99_999);
    t.qa(M, &m, None, 26_965);
    assert!(t.tick(M, &m, 500).is_empty());
    t.call(M, CH::Reset, &m);
    t.actor(M, CH::MoveInLineOfSight, &m, &sylv);
    t.actor(M, CH::MoveInLineOfSight, &m, &agatha);
    t.qa(M, &m, None, 26_965);
    t.qa(M, &m, None, 26_965);
    assert!(t.tick(M, &m, 250).is_empty());
    assert_eq!(talks(&t.tick(M, &m, 1_000)), vec![(sylv.guid, 0)]);
    assert_eq!(sums(&t.tick(M, &m, 3_000)), vec![44_630; 3]);
    assert_eq!(spells(&t.actor(M, CH::JustSummoned, &m, &p)), vec![55_761]);
    assert_eq!(talks(&t.tick(M, &m, 1_500)), vec![(sylv.guid, 1)]);
    assert_eq!(sums(&t.tick(M, &m, 2_000)).len(), 18);
    assert_eq!(spells(&t.actor(M, CH::JustSummoned, &m, &g)), vec![12_980]);
    assert_eq!(spells(&t.actor(M, CH::JustSummoned, &m, &el)), vec![12_980]);
    let cr_js = t.actor(M, CH::JustSummoned, &m, &cr_n);
    assert!(note(&cr_js, "remove_npc_flag") && wps(&cr_js) == vec![(cr_n.guid, 3_571_216)]);
    let mut all = Vec::new();
    for _ in 0..40 {
        all.extend(t.tick(M, &m, 16_000));
    }
    assert!(spells(&all).contains(&83_173) && spells(&all).contains(&83_384));
    assert!(wps(&all).contains(&(g.guid, 3_570_320)) && all.contains(&dt_act(g.guid, 0)));
    assert!(talks(&all).contains(&(cr_n.guid, 0)) && talks(&all).contains(&(cr_n.guid, 1)));
    assert!(!get_st(m.guid).expect("reset").has_flag(0));
    let _ = clean(m.guid);

    let mut fh = cr(44_592, 96_017, 1.0);
    fh.position = Position::xyz(1.0, 2.0, 10.0);
    assert!(note(&t.act(F, &fh, 1), "set_ai_anim_kit"));
    let asc = t.tick(F, &fh, 1_000);
    let wk = Act::SetWalk {
        target: fh.guid,
        walk: true,
    };
    let z_ok = |a: &Act| matches!(a, Act::MovePoint { point_id: 1, destination: d, .. } if (d.z - 13.5).abs() < 1e-4);
    assert!(asc.contains(&wk) && asc.iter().any(z_ok));
    assert!(note(&t.act(F, &fh, 2), "move_fall") && spells(&t.tick(F, &fh, 1_000)) == vec![83_149]);
    t.act(F, &fh, 2);
    assert!(spells(&t.tick(F, &fh, 1_000)).is_empty());
    let face_ok = |a: &Act| {
        matches!(
            a,
            Act::MovePoint {
                point_id: u32::MAX,
                ..
            }
        )
    };
    assert!(t.tick(F, &fh, 500).iter().any(face_ok));
    let sal = t.tick(F, &fh, 2_500);
    let em = Act::Emote {
        target: fh.guid,
        emote_id: 66,
    };
    assert!(sal.contains(&em) && sal.contains(&ds_act(80_000)));
    let _ = clean(fh.guid);
}

#[test]
fn silverpine_sylvanas_worgen_and_forsaken_trooper_parity() {
    const S: &str = "npc_silverpine_sylvanas_windrunner_high_command";
    const W: &str = "npc_silverpine_worgen_renegade";
    const TR: &str = "npc_silverpine_forsaken_trooper";
    let t = T::new();
    let mut s = cr(44_365, 96_020, 0.0);
    let (h, o, p) = (
        cr(73_595, 96_021, 0.0),
        cr(99_999, 96_022, 0.0),
        pl(96_023, 0.0),
    );

    assert_eq!(spells(&t.call(S, CH::JustAppeared, &s)), vec![148_164]);
    assert!(t.actor(S, CH::JustSummoned, &s, &o).is_empty());
    assert_eq!(spells(&t.actor(S, CH::JustSummoned, &s, &h)), vec![84_183]);
    s.active_aura_spell_ids.push(83_231);
    assert_eq!(spells(&t.actor(S, CH::JustSummoned, &s, &h)), vec![83_231]);
    assert!(t.qr(S, &s, &p, 12_345).is_empty() && spells(&t.qr(S, &s, &p, 27_099)) == vec![84_011]);

    let mut w = cr(44_793, 96_024, 0.0);
    let rw = t.call(W, CH::Reset, &w);
    assert!(spells(&rw).is_empty() && rw.contains(&rs_act(w.guid, 2)));
    w.owner_guid = Some(p.guid);
    assert_eq!(spells(&t.call(W, CH::Reset, &w)), vec![84_181]);
    t.actor(W, CH::JustEngagedWith, &w, &p);
    assert!(t.tick(W, &w, 3_000).is_empty());
    w.in_combat = true;
    assert_eq!(spells(&t.tick(W, &w, 3_000)), vec![80_365]);
    assert_eq!(spells(&t.tick(W, &w, 18_000)), vec![80_365]);
    let _ = clean(w.guid);

    let mut tr = cr(44_791, 96_025, 0.0);
    let (mut saw_t, mut saw_s) = (false, false);
    for _ in 0..60 {
        if talks(&t.call(TR, CH::Reset, &tr)).is_empty() {
            saw_s = true;
        } else {
            saw_t = true;
        }
    }
    assert!(saw_t && saw_s);
    t.actor(TR, CH::JustEngagedWith, &tr, &p);
    assert!(t.tick(TR, &tr, 8_000).is_empty());
    tr.in_combat = true;
    assert_eq!(spells(&t.tick(TR, &tr, 8_000)), vec![19_983]);
    let _ = clean(tr.guid);
}

#[test]
fn silverpine_maggotbreath_and_forsaken_bat_parity() {
    const MG: &str = "npc_silverpine_bat_handler_maggotbreath";
    const BAT: &str = "npc_silverpine_forsaken_bat";
    let t = T::new();
    let (mg, bat) = (cr(44_825, 96_030, 0.0), cr(44_821, 96_031, 0.0));
    let (mut p, no_q) = (pl(96_032, 0.0), pl(96_033, 0.0));

    let items = |a: &[Act]| {
        a.iter()
            .filter(|x| matches!(x, Act::AddGossipItem { .. }))
            .count()
    };
    let h0 = t.run(MG, CH::GossipHello, &mg, |c| c.actor = Some(p.clone()));
    assert!(h0.handled && items(&h0.actions) == 1);
    p.active_quest_ids.push(26_998);
    let h1 = t.run(MG, CH::GossipHello, &mg, |c| c.actor = Some(p.clone()));
    assert_eq!(items(&h1.actions), 2);
    let s0 = t.gs(MG, &mg, &p, 1_000).actions;
    assert!(talks(&s0) == vec![(mg.guid, 0)] && spells(&s0) == vec![83_584]);
    assert!(note(&t.gs(MG, &mg, &p, 1_001).actions, "send_taxi_menu"));
    let close = Act::CloseGossipMenu { player: p.guid };
    assert_eq!(t.gs(MG, &mg, &p, 999).actions, vec![close]);

    assert!(note(
        &t.call(BAT, CH::JustAppeared, &bat),
        "vehicle_action_bar"
    ));
    assert!(note(
        &t.actor(BAT, CH::IsSummonedBy, &bat, &p),
        "set_disable_gravity"
    ));
    assert!(t.pb(BAT, &bat, &no_q, 0, true).is_empty());
    let ok_pb = t.pb(BAT, &bat, &p, 0, true);
    let cred = Act::KillCredit {
        player: p.guid,
        creature_entry: 44_825,
    };
    assert!(ok_pb.contains(&cred) && wps(&ok_pb) == vec![(bat.guid, 3_585_680)]);
    let lake = t.wp(BAT, &bat, 3_585_680, 8);
    assert!(wps(&lake) == vec![(bat.guid, 3_585_688)] && talks(&lake) == vec![(bat.guid, 0)]);
    let l_on = t.run(BAT, CH::WaypointReached, &bat, |c| {
        (c.actor, c.data_id, c.movement_point_id) = (Some(p), 3_585_688, 32);
    });
    let l_off = t.run(BAT, CH::WaypointReached, &bat, |c| {
        (c.actor, c.data_id, c.movement_point_id) = (Some(no_q), 3_585_688, 32);
    });
    assert!(wps(&l_on.actions) == vec![(bat.guid, 3_585_688)] && l_off.actions.is_empty());

    t.sd(BAT, &bat, 1_908, 49);
    assert!(spells(&t.tick(BAT, &bat, 500)).is_empty());
    t.sd(BAT, &bat, 1_908, 50);
    assert_eq!(spells(&t.tick(BAT, &bat, 500)), vec![83_594]);
    let home = t
        .run(BAT, CH::SpellHit, &bat, |c| c.spell_id = 83_594)
        .actions;
    assert!(wps(&home) == vec![(bat.guid, 3_585_696)] && talks(&home) == vec![(bat.guid, 1)]);
    let end = t.wp(BAT, &bat, 3_585_696, 7);
    assert!(note(&end, "vehicle_remove_all_passengers") && end.contains(&ds_act(0)));
    let _ = clean(bat.guid);
}

#[test]
fn silverpine_outhouse_and_rane_yorick_parity() {
    const Y: &str = "npc_silverpine_deathstalker_rane_yorick";
    let t = T::new();
    let mut player = pl(96_040, 1.0);
    player.active_aura_spell_ids.push(83_751);
    let outhouse = ObjectGuid::create_gameobject_like_cpp(1, 0, 205_143, 96_041);
    assert!(
        t.go(GH::OnQuestAccept, outhouse, &player, 999)
            .actions
            .is_empty()
    );
    assert_eq!(
        spells(&t.go(GH::OnQuestAccept, outhouse, &player, 27_045).actions),
        vec![83_751]
    );
    let gs = t.go(GH::OnGossipSelect, outhouse, &player, 0);
    assert!(!gs.handled && spells(&gs.actions) == vec![83_751]);

    let (yorick, mut arm, mut blood) = (
        cr(44_882, 96_042, 0.0),
        cr(44_893, 96_043, 5.0),
        cr(44_884, 96_045, 5.0),
    );
    (arm.owner_guid, blood.owner_guid) = (Some(player.guid), Some(player.guid));

    assert!(
        note(&t.call(Y, CH::JustAppeared, &yorick), "set_power_type")
            && t.tick(Y, &yorick, 5_000).is_empty()
    );
    t.actor(Y, CH::IsSummonedBy, &yorick, &player);
    assert_eq!(
        talks(&t.tick_a(Y, &yorick, &player, 1_000)),
        vec![(yorick.guid, 0)]
    );
    assert_eq!(
        wps(&t.tick_a(Y, &yorick, &player, 1_500)),
        vec![(yorick.guid, 3_590_560)]
    );
    t.wp(Y, &yorick, 3_590_560, 15);
    let mut far_p = player.clone();
    far_p.position = px(10.0);
    assert!(
        t.tick_a(Y, &yorick, &far_p, 1_000).is_empty()
            && t.tick_a(Y, &yorick, &player, 1_000).is_empty()
    );
    assert_eq!(
        talks(&t.tick_a(Y, &yorick, &player, 1_000)),
        vec![(yorick.guid, 1)]
    );
    t.actor(Y, CH::MoveInLineOfSight, &yorick, &arm);
    t.actor(Y, CH::MoveInLineOfSight, &yorick, &blood);
    assert_eq!(
        t.tick_a(Y, &yorick, &player, 1_000),
        vec![sg_act(arm.guid, 44_882, yorick.guid)]
    );
    assert_eq!(
        wps(&t.tick_a(Y, &yorick, &player, 2_000)),
        vec![(yorick.guid, 3_590_568)]
    );
    let hid = t.wp(Y, &yorick, 3_590_568, 2);
    let ui = Act::SetUnitFlags {
        target: yorick.guid,
        flags: UnitFlags::UNINTERACTIBLE.bits(),
    };
    assert!(spells(&hid) == vec![34_189] && hid.contains(&ui));
    assert!(note(&t.act(Y, &yorick, 1), "set_disable_gravity"));
    assert_eq!(spells(&t.tick_a(Y, &yorick, &player, 10)), vec![29_266]);
    assert!(note(
        &t.tick_a(Y, &yorick, &player, 2_000),
        "set_disable_gravity"
    ));

    let yorick2 = cr(44_882, 96_046, 0.0);
    t.actor(Y, CH::IsSummonedBy, &yorick2, &player);
    let mut skip_p = player;
    skip_p.active_aura_spell_ids = vec![83_788];
    let skipped = t.tick_a(Y, &yorick2, &skip_p, 100);
    assert!(skipped.contains(&ds_act(0)) && note(&skipped, "pause_and_clear_movement"));
    assert!(
        note(&t.tick(Y, &yorick2, 250), "near_teleport_to")
            && spells(&t.tick(Y, &yorick2, 250)) == vec![34_189]
    );
    let _ = (clean(yorick.guid), clean(yorick2.guid));
}

#[test]
fn silverpine_armoire_crowley_and_bloodfang_exsanguinate_parity() {
    const A: &str = "npc_silverpine_armoire";
    const C: &str = "npc_silverpine_lord_darius_crowley_exsanguinate";
    const B: &str = "npc_silverpine_packleader_ivar_bloodfang_exsanguinate";
    let t = T::new();
    let (mut player, yorick) = (pl(96_048, 0.0), cr(44_882, 96_049, 0.0));
    let mut arm = cr(44_893, 96_050, 5.0);
    arm.owner_guid = Some(player.guid);
    let (crow, blood, far_blood) = (
        cr(44_883, 96_051, 50.0),
        cr(44_884, 96_052, 5.0),
        cr(44_884, 96_053, 45.0),
    );

    assert_eq!(
        t.call(C, CH::JustAppeared, &crow),
        vec![rs_act(crow.guid, 0)]
    );
    assert_eq!(
        t.actor(C, CH::IsSummonedBy, &crow, &arm),
        vec![sg_act(arm.guid, 44_883, crow.guid)]
    );
    assert!(
        t.wp(C, &crow, 3_590_648, 1).is_empty() && t.wp(C, &crow, 3_590_648, 2) == vec![ds_act(0)]
    );
    assert!(t.actor(B, CH::IsSummonedBy, &far_blood, &arm).is_empty());
    assert_eq!(
        t.actor(B, CH::IsSummonedBy, &blood, &arm),
        vec![sg_act(arm.guid, 44_884, blood.guid)]
    );
    assert_eq!(t.wp(B, &blood, 3_590_744, 3), vec![ds_act(0)]);

    t.pb(A, &arm, &player, 0, true);
    assert!(t.tick(A, &arm, 500).is_empty());
    player.active_quest_ids.push(27_045);
    t.guid(A, &arm, 44_882, yorick.guid);
    t.guid(A, &arm, 44_883, crow.guid);
    t.guid(A, &arm, 44_884, blood.guid);
    t.pb(A, &arm, &player, 0, true);
    let mut scene = Vec::new();
    for _ in 0..45 {
        scene.extend(t.tick(A, &arm, 7_000));
    }
    for sp in [83_762, 83_764, 83_763, 83_781, 80_743, 83_786, 83_755] {
        assert!(spells(&scene).contains(&sp), "missing spell {sp}");
    }
    assert!(scene.contains(&da_act(yorick.guid, 1)) && note(&scene, "exit_vehicle"));
    let dis = t.pb(A, &arm, &player, 0, false);
    assert!(dis.contains(&dt_act(crow.guid, 0)) && dis.contains(&ds_act(1_000)));
    for g in [arm.guid, crow.guid, blood.guid, far_blood.guid] {
        let _ = clean(g);
    }
}

#[test]
fn silverpine_rear_guard_at_and_salty_rocka_parity() {
    const R: &str = "npc_silverpine_salty_rocka";
    let t = T::new();
    let mut player = pl(96_060, 0.0);
    let (hatchet, far_h, wormcrud) = (
        cr(44_916, 96_061, 10.0),
        cr(44_916, 96_062, 60.0),
        cr(44_912, 96_063, 10.0),
    );
    let exit_at = t.at(false, &player, vec![hatchet.clone()]);
    assert!(!exit_at.handled && exit_at.actions.is_empty());
    player.is_alive = false;
    assert!(
        t.at(true, &player, vec![hatchet.clone()])
            .actions
            .is_empty()
    );
    player.is_alive = true;
    assert!(t.at(true, &player, vec![far_h]).actions.is_empty());
    assert_eq!(
        t.at(true, &player, vec![hatchet.clone(), wormcrud.clone()])
            .actions,
        vec![da_act(hatchet.guid, 1)]
    );
    player.rewarded_quest_ids.push(27_093);
    assert_eq!(
        t.at(true, &player, vec![hatchet.clone(), wormcrud.clone()])
            .actions,
        vec![da_act(wormcrud.guid, 2)]
    );
    player.rewarded_quest_ids.push(27_088);
    assert!(
        t.at(true, &player, vec![hatchet, wormcrud])
            .actions
            .is_empty()
    );

    let (rocka, gorgar) = (cr(45_498, 96_064, 0.0), cr(45_497, 96_065, 5.0));
    t.actor(R, CH::JustAppeared, &rocka, &gorgar);
    t.actor(R, CH::MoveInLineOfSight, &rocka, &pl(96_066, 25.0));
    assert!(t.tick(R, &rocka, 1_000).is_empty());
    t.actor(R, CH::MoveInLineOfSight, &rocka, &player);
    assert!(t.tick(R, &rocka, 250).is_empty() && t.tick(R, &rocka, 250).is_empty());
    let (t1, t2, t3) = (
        talks(&t.tick(R, &rocka, 750)),
        talks(&t.tick(R, &rocka, 20_000)),
        talks(&t.tick(R, &rocka, 20_000)),
    );
    assert!(
        t1.len() == 1
            && t1[0].0 == rocka.guid
            && t2.len() == 1
            && t2[0].0 == gorgar.guid
            && t3.len() == 1
            && t3[0].0 == rocka.guid
    );
    t.actor(R, CH::MoveInLineOfSight, &rocka, &player);
    assert!(t.tick(R, &rocka, 2_000).is_empty());
    t.tick(R, &rocka, 180_000);
    assert!(!get_st(rocka.guid).expect("cd").has_flag(0));
    let _ = clean(rocka.guid);
}

#[test]
fn silverpine_wormcrud_and_admiral_hatchet_parity() {
    const W: &str = "npc_silverpine_apothecary_wormcrud";
    const H: &str = "npc_silverpine_admiral_hatchet";
    let t = T::new();
    let (mut player, wormcrud) = (pl(96_070, 0.0), cr(44_912, 96_071, 10.0));
    let orcs = [
        cr(44_913, 96_072, 11.0),
        cr(44_913, 96_073, 12.0),
        cr(44_913, 96_074, 13.0),
    ];
    t.actor(W, CH::MoveInLineOfSight, &wormcrud, &orcs[0]);
    t.actor(W, CH::MoveInLineOfSight, &wormcrud, &orcs[1]);
    t.act(W, &wormcrud, 2);
    assert!(talks(&t.tick(W, &wormcrud, 15_000)).is_empty());
    t.call(W, CH::Reset, &wormcrud);
    t.actor(W, CH::MoveInLineOfSight, &wormcrud, &orcs[2]);
    t.act(W, &wormcrud, 2);
    t.act(W, &wormcrud, 2);
    assert_eq!(
        talks(&t.tick(W, &wormcrud, 15_000)),
        vec![(orcs[0].guid, 0)]
    );
    assert_eq!(
        talks(&t.tick(W, &wormcrud, 12_000)),
        vec![(orcs[1].guid, 1)]
    );
    assert_eq!(
        talks(&t.tick(W, &wormcrud, 12_000)),
        vec![(orcs[2].guid, 2)]
    );
    assert_eq!(
        talks(&t.tick(W, &wormcrud, 12_000)),
        vec![(wormcrud.guid, 0)]
    );
    t.tick(W, &wormcrud, 200_000);
    assert!(!get_st(wormcrud.guid).expect("w_cd").has_flag(0));

    let (hatchet, torok) = (cr(44_916, 96_075, 10.0), cr(44_917, 96_076, 12.0));
    t.actor(H, CH::JustAppeared, &hatchet, &torok);
    assert!(t.qa(H, &hatchet, Some(&player), 999).is_empty());
    assert_eq!(
        spells(&t.qa(H, &hatchet, Some(&player), 27_069)),
        vec![83_839]
    );
    assert_eq!(
        (
            spells(&t.qr(H, &hatchet, &player, 27_069)),
            spells(&t.qr(H, &hatchet, &player, 27_093))
        ),
        (vec![83_865], vec![83_935])
    );
    let gs0 = t.gs(H, &hatchet, &player, 0);
    assert!(!gs0.handled && spells(&gs0.actions).is_empty());
    player.active_quest_ids.push(27_069);
    let gs1 = t.gs(H, &hatchet, &player, 0);
    assert!(!gs1.handled && spells(&gs1.actions) == vec![83_839]);
    t.act(H, &hatchet, 1);
    assert_eq!(talks(&t.tick(H, &hatchet, 1_000)), vec![(hatchet.guid, 0)]);
    assert_eq!(talks(&t.tick(H, &hatchet, 8_000)), vec![(torok.guid, 0)]);
    assert_eq!(talks(&t.tick(H, &hatchet, 6_000)), vec![(hatchet.guid, 1)]);
    let fin = t.tick(H, &hatchet, 6_000);
    assert!(talks(&fin) == vec![(torok.guid, 1)] && note(&fin, "play_oneshot_anim_kit"));
    t.tick(H, &hatchet, 230_000);
    assert!(!get_st(hatchet.guid).expect("h_cd").has_flag(0));
    let _ = (clean(wormcrud.guid), clean(hatchet.guid));
}
