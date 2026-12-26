// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `25` non-spell Northrend
//! Shard C (`northrend_a`) World Scripts across Borean Tundra (`11`),
//! Dalaran (`2`), Dragonblight (`2`), Grizzly Hills (`9`), and
//! Howling Fjord (`1`).

use std::collections::HashSet;

use wow_constants::unit::{NPCFlags1, UnitFlags, UnitFlags3};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as clean, get_world_script_state_like_cpp as get_st,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp as Reg;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
    WorldScriptUnitSnapLikeCpp as Snap,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_NORTHREND_A, register_northrend_a};

macro_rules! has {
    ($a:expr, $p:pat $(if $g:expr)?) => {
        $a.iter().any(|x| matches!(x, $p $(if $g)?))
    };
}
macro_rules! pick {
    ($a:expr, $p:pat => $e:expr) => {
        $a.iter()
            .filter_map(|x| match x {
                $p => Some($e),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
}

fn reg() -> Reg {
    let mut r = Reg::new();
    register_northrend_a(&mut r);
    r
}
fn xyz(x: f32, y: f32, z: f32) -> Position {
    Position::xyz(x, y, z)
}
fn p_snap(low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_player(1, low), 571);
    (s.position, s.health, s.max_health) = (pos, 1_000, 1_000);
    s
}
fn c_snap(e: u32, low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_creature_like_cpp(1, 571, e, low), 571);
    (s.entry, s.position, s.health, s.max_health) = (e, pos, 1_000, 1_000);
    s
}
fn go_snap(e: u32, low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_gameobject_like_cpp(1, 571, e, low), 571);
    (s.entry, s.position) = (e, pos);
    s
}
fn spells(a: &[Act]) -> Vec<u32> {
    pick!(a, Act::CastSpell { spell_id, .. } => *spell_id)
}
fn summoned(a: &[Act]) -> Vec<u32> {
    pick!(a, Act::SummonCreature { entry, .. } => *entry)
}
fn talks(a: &[Act]) -> Vec<(ObjectGuid, u8)> {
    pick!(a, Act::Talk { speaker, text_id, .. } => (*speaker, *text_id))
}
fn emotes(a: &[Act]) -> Vec<u32> {
    pick!(a, Act::Emote { emote_id, .. } => *emote_id)
}
fn has_note(a: &[Act], t: &str, s: &str) -> bool {
    has!(a, Act::CustomNote { tag, detail } if *tag == t && detail.contains(s))
}
fn has_kc(a: &[Act], e: u32) -> bool {
    has!(a, Act::KillCredit { creature_entry, .. } if *creature_entry == e)
}
fn has_mv(a: &[Act], p: u32) -> bool {
    has!(a, Act::MovePoint { point_id, .. } if *point_id == p)
}
fn has_wp(a: &[Act], p: u32) -> bool {
    has!(a, Act::StartWaypoint { path_id, .. } if *path_id == p)
}
fn has_despawn(a: &[Act], d: u32) -> bool {
    has!(a, Act::DespawnSelf { delay_ms } if *delay_ms == d)
}
fn has_fact(a: &[Act], f: u32) -> bool {
    has!(a, Act::SetFaction { faction_id, .. } if *faction_id == f)
}
fn has_stand(a: &[Act], s: u8) -> bool {
    has!(a, Act::SetStandState { stand_state, .. } if *stand_state == s)
}
fn ch(r: &Reg, n: &str, h: CH, c: &mut Ctx) {
    c.actions.clear();
    assert!(r.dispatch_creature_hook(n, h, c), "{n} {h:?}");
}
fn ct(r: &Reg, n: &str, c: &mut Ctx, ms: u32) {
    c.diff_ms = ms;
    ch(r, n, CH::UpdateAi, c);
}
fn c_ticks(r: &Reg, n: &str, c: &mut Ctx, steps: &[u32]) -> Vec<Act> {
    let mut out = Vec::new();
    for &ms in steps {
        ct(r, n, c, ms);
        out.extend(c.actions.clone());
    }
    out
}
fn gh(r: &Reg, n: &str, h: GH, c: &mut GoCtx) {
    c.actions.clear();
    assert!(r.dispatch_gameobject_hook(n, h, c), "{n} {h:?}");
}
fn gt(r: &Reg, n: &str, c: &mut GoCtx, ms: u32) {
    c.diff_ms = ms;
    gh(r, n, GH::UpdateAi, c);
}

#[test]
fn northrend_a_registers_exact_twenty_five_names_categories_and_no_duplicates() {
    const EXP: &[&str] = &[
        "npc_beryl_sorcerer",
        "npc_captured_beryl_sorcerer",
        "go_caribou_trap",
        "go_mammoth_trap",
        "npc_valiance_keep_cannoneer",
        "npc_hidden_cultist",
        "npc_thassarian",
        "npc_general_arlos",
        "npc_leryssa",
        "npc_counselor_talbot",
        "npc_bloodmage_laurith",
        "npc_mageguard_dalaran",
        "npc_minigob_manabonk",
        "npc_commander_eligor_dawnbringer",
        "npc_wyrmrest_defender",
        "npc_emily",
        "npc_mrfloppy",
        "npc_outhouse_bunny",
        "npc_tallhorn_stag",
        "npc_amberpine_woodsman",
        "npc_wounded_skirmisher",
        "npc_venture_co_straggler",
        "npc_lake_frog",
        "npc_rocket_propelled_warhead",
        "npc_daegarn",
    ];
    assert_eq!(SCRIPT_NAMES_NORTHREND_A, EXP);
    let uniq: HashSet<&str> = SCRIPT_NAMES_NORTHREND_A.iter().copied().collect();
    assert_eq!((SCRIPT_NAMES_NORTHREND_A.len(), uniq.len()), (25, 25));
    let r = reg();
    let c = r.counts();
    assert_eq!((c.creatures, c.gameobjects, c.total()), (23, 2, 25));
    for &n in EXP {
        assert!(if n.starts_with("go_") {
            r.has_gameobject_script(n)
        } else {
            r.has_creature_script(n)
        });
    }
}

#[test]
fn borean_beryl_sorcerers_positive_and_negative() {
    const S: &str = "npc_beryl_sorcerer";
    const C: &str = "npc_captured_beryl_sorcerer";
    let (r, pos) = (reg(), xyz(3_200.0, 5_300.0, 50.0));
    let (sorc, pl) = (c_snap(25_316, 96_001, pos), p_snap(96_002, pos));
    let mut dead = pl.clone();
    dead.is_alive = false;

    let mut sc = Ctx::new(sorc.clone());
    ch(&r, S, CH::JustAppeared, &mut sc);
    assert!(has!(sc.actions, Act::SetReactState { react_state: 2, .. }));
    sc.actor = Some(dead);
    ch(&r, S, CH::JustEngagedWith, &mut sc);
    assert!(sc.actions.is_empty());
    (sc.actor, sc.spell_id) = (Some(pl.clone()), 99_999);
    ch(&r, S, CH::SpellHit, &mut sc);
    ct(&r, S, &mut sc, 5_000);
    assert!(sc.actions.is_empty());
    ch(&r, S, CH::JustEngagedWith, &mut sc);
    assert!(has!(sc.actions, Act::StartAttack { victim, .. } if *victim == pl.guid));
    sc.spell_id = 45_611;
    ch(&r, S, CH::SpellHit, &mut sc);
    sc.creature.in_combat = true;
    ct(&r, S, &mut sc, 4_000);
    assert_eq!(spells(&sc.actions), vec![9_672, 45_625]);
    assert!(has_kc(&sc.actions, 25_474));
    assert!(has_despawn(&sc.actions, 0) && get_st(sorc.guid).is_none());

    let mut cap = c_snap(25_474, 96_003, pos);
    cap.owner_guid = Some(pl.guid);
    let mut cc = Ctx::new(cap);
    ch(&r, C, CH::JustAppeared, &mut cc);
    assert_eq!(spells(&cc.actions), vec![45_735]);
    assert!(has!(cc.actions, Act::MoveFollow { follow_target, .. } if *follow_target == pl.guid));
    cc.actor = Some(c_snap(25_262, 96_004, xyz(3_210.0, 5_300.0, 50.0)));
    ch(&r, C, CH::MoveInLineOfSight, &mut cc);
    assert!(cc.actions.is_empty());
    cc.actor = Some(c_snap(25_262, 96_004, xyz(3_203.0, 5_300.0, 50.0)));
    ch(&r, C, CH::MoveInLineOfSight, &mut cc);
    assert!(has_note(&cc.actions, "set_follow_complete", "") && has_despawn(&cc.actions, 0));
}

#[test]
fn borean_caribou_and_mammoth_traps_behavior() {
    const CT: &str = "go_caribou_trap";
    const MT: &str = "go_mammoth_trap";
    let (r, pos) = (reg(), xyz(3_500.0, 5_100.0, 40.0));
    let (pl, trp) = (p_snap(96_010, pos), c_snap(25_835, 96_011, pos));
    let fur = go_snap(187_983, 96_012, pos);
    let cg = ObjectGuid::create_gameobject_like_cpp(1, 571, 187_982, 96_013);
    let mut gc = GoCtx::new(cg, 187_982, pos, 571);
    gh(&r, CT, GH::DoAction, &mut gc);
    assert!(has!(gc.actions, Act::SetGoState { state: 1, .. }));
    (gc.actor, gc.spell_id) = (Some(trp.clone()), 46_085);
    gh(&r, CT, GH::SpellHit, &mut gc);
    assert!(!gc.handled);
    gc.actor = Some(pl.clone());
    gh(&r, CT, GH::SpellHit, &mut gc);
    assert!(gc.handled);
    gc.handled = false;
    gh(&r, CT, GH::SpellHit, &mut gc);
    assert!(!gc.handled);
    let mut all = Vec::new();
    let c_steps = [
        (1_000, None),
        (1_000, Some(fur)),
        (1_000, Some(trp.clone())),
        (5_000, Some(trp.clone())),
        (2_000, Some(trp)),
        (1_000, None),
        (1_000, None),
        (1_000, None),
    ];
    for (ms, a) in c_steps {
        gc.actor = a;
        gt(&r, CT, &mut gc, ms);
        all.extend(gc.actions.clone());
    }
    assert!(has!(all, Act::SpawnGameObject { entry: 187_983, .. }));
    assert_eq!(summoned(&all), vec![25_835]);
    assert!(emotes(&all).contains(&381) && spells(&all).contains(&46_104));
    assert!(has_kc(&all, 25_835));
    assert!(has!(all, Act::SetGoState { state: 0, .. }) && get_st(cg).is_none());

    let mg = ObjectGuid::create_gameobject_like_cpp(1, 571, 188_022, 96_014);
    let mam = c_snap(25_850, 96_015, pos);
    let mut mc = GoCtx::new(mg, 188_022, pos, 571);
    gh(&r, MT, GH::DoAction, &mut mc);
    mc.actor = Some(mam.clone());
    gt(&r, MT, &mut mc, 1_000);
    (mc.go_state, mc.actor, mc.spell_id) = (1, Some(pl), 46_201);
    gh(&r, MT, GH::SpellHit, &mut mc);
    assert!(!mc.handled);
    mc.go_state = 0;
    gh(&r, MT, GH::SpellHit, &mut mc);
    assert!(mc.handled && has!(mc.actions, Act::SetGoState { state: 1, .. }));
    let mut mall = Vec::new();
    for ms in [1_000, 1_000, 1_000, 2_000, 9_000] {
        gt(&r, MT, &mut mc, ms);
        mall.extend(mc.actions.clone());
    }
    assert!(has_stand(&mall, 0) && has_kc(&mall, 25_850));
    assert!(has!(mall, Act::DespawnTarget { target, .. } if *target == mam.guid));
    mc.actor = None;
    gt(&r, MT, &mut mc, 5_000);
    assert!(mc.actions.is_empty());
    mc.actor = Some(mam);
    gt(&r, MT, &mut mc, 5_000);
    assert!(has!(mc.actions, Act::SetGoState { state: 0, .. }));
    let _ = clean(mg);
}

#[test]
fn borean_cannoneer_hidden_cultist_and_laurith() {
    const CN: &str = "npc_valiance_keep_cannoneer";
    const HC: &str = "npc_hidden_cultist";
    const BL: &str = "npc_bloodmage_laurith";
    let (r, pos) = (reg(), xyz(2_200.0, 5_200.0, 10.0));
    let can = c_snap(25_294, 96_020, pos);
    let c1 = go_snap(187_560, 96_021, xyz(2_205.0, 5_200.0, 10.0));
    let mut cc = Ctx::new(can.clone());
    ch(&r, CN, CH::Reset, &mut cc);
    cc.actor = Some(go_snap(188_692, 96_022, xyz(2_225.0, 5_200.0, 10.0)));
    ch(&r, CN, CH::MoveInLineOfSight, &mut cc);
    ct(&r, CN, &mut cc, 18_000);
    assert!(emotes(&cc.actions) == vec![16] && !has!(cc.actions, Act::UseGameObject { .. }));
    cc.actor = Some(c1.clone());
    ct(&r, CN, &mut cc, 18_000);
    assert!(has!(cc.actions, Act::UseGameObject { go_guid, .. } if *go_guid == c1.guid));

    let mut pl = p_snap(96_024, pos);
    let mut uc = Ctx::new(c_snap(99_999, 96_023, pos));
    uc.actor = Some(pl.clone());
    ch(&r, HC, CH::GossipHello, &mut uc);
    assert!(!uc.handled);
    let thorpe = c_snap(25_248, 96_025, pos);
    let mut hc = Ctx::new(thorpe.clone());
    (hc.data_id, hc.data_value) = (2, NPCFlags1::VENDOR.bits());
    ch(&r, HC, CH::SetData, &mut hc);
    ch(&r, HC, CH::Reset, &mut hc);
    assert_eq!(spells(&hc.actions), vec![46_077]);
    hc.actor = Some(pl.clone());
    ch(&r, HC, CH::GossipHello, &mut hc);
    assert!(hc.handled && !has!(hc.actions, Act::AddGossipItem { action: 1_001, .. }));
    assert!(has!(hc.actions, Act::AddGossipItem { action: 1, .. }));
    (pl.active_aura_spell_ids, pl.active_quest_ids) = (vec![46_078], vec![11_794]);
    hc.actor = Some(pl.clone());
    ch(&r, HC, CH::GossipHello, &mut hc);
    assert!(has!(hc.actions, Act::AddGossipItem { action: 1_001, .. }));
    hc.gossip_action = 1_001;
    ch(&r, HC, CH::GossipSelect, &mut hc);
    let steps = c_ticks(&r, HC, &mut hc, &[3_000, 5_000, 3_000]);
    assert_eq!(talks(&steps), vec![(thorpe.guid, 0), (thorpe.guid, 3)]);
    assert!(has_fact(&steps, 14));
    assert!(has!(steps, Act::StartAttack { victim, .. } if *victim == pl.guid));

    let lau = c_snap(25_381, 96_036, Position::new(3_000.0, 5_000.0, 40.0, 1.2));
    let mut blc = Ctx::new(lau.clone());
    ch(&r, BL, CH::JustAppeared, &mut blc);
    (blc.data_guid, blc.actor) = (pl.guid, Some(pl));
    ch(&r, BL, CH::SetGuidData, &mut blc);
    assert!(has_mv(&blc.actions, u32::MAX));
    blc.creature.in_combat = true;
    ct(&r, BL, &mut blc, 1_000);
    assert!(blc.actions.is_empty());
    blc.creature.in_combat = false;
    let out = c_ticks(&r, BL, &mut blc, &[1_000, 5_000]);
    assert!(talks(&out) == [(lau.guid, 0)] && has_mv(&out, u32::MAX));
    for g in [can.guid, thorpe.guid, lau.guid] {
        let _ = clean(g);
    }
}

#[test]
fn borean_last_rites_thassarian_arlos_leryssa_and_talbot() {
    const TH: &str = "npc_thassarian";
    const TB: &str = "npc_counselor_talbot";
    let (r, pos) = (reg(), xyz(3_730.0, 3_560.0, 477.0));
    let (pl, thass) = (p_snap(96_030, pos), c_snap(26_170, 96_031, pos));
    let (arthas, mut talbot) = (c_snap(26_203, 96_032, pos), c_snap(25_301, 96_033, pos));
    let (arlos, leryssa) = (c_snap(25_250, 96_034, pos), c_snap(25_251, 96_035, pos));

    let mut tc = Ctx::new(thass.clone());
    (tc.actor, tc.gossip_list_id) = (Some(pl), 1);
    ch(&r, TH, CH::GossipSelect, &mut tc);
    assert!(tc.actions.is_empty());
    tc.gossip_list_id = 0;
    ch(&r, TH, CH::GossipSelect, &mut tc);
    assert!(has_wp(&tc.actions, 8_104_240));
    tc.data_id = 8_104_240;
    ch(&r, TH, CH::WaypointReached, &mut tc);
    ct(&r, TH, &mut tc, 2_000);
    assert_eq!(summoned(&tc.actions), vec![26_203, 25_301]);
    for s in [arthas.clone(), talbot.clone()] {
        tc.actor = Some(s);
        ch(&r, TH, CH::JustSummoned, &mut tc);
    }
    let pre = c_ticks(
        &r,
        TH,
        &mut tc,
        &[1_000, 1_000, 22_000, 7_000, 9_000, 7_000],
    );
    assert!(has_note(&pre, "update_entry", "28189"));
    assert_eq!(summoned(&pre), vec![25_250, 25_251]);
    for s in [arlos.clone(), leryssa.clone()] {
        tc.actor = Some(s);
        ch(&r, TH, CH::JustSummoned, &mut tc);
    }
    let (mut ac, mut lc) = (Ctx::new(arlos), Ctx::new(leryssa));
    (ac.data_id, lc.data_id) = (8_104_264, 8_104_272);
    ch(&r, "npc_general_arlos", CH::WaypointReached, &mut ac);
    ch(&r, "npc_leryssa", CH::WaypointReached, &mut lc);
    assert!(spells(&ac.actions) == vec![46_957] && spells(&lc.actions) == vec![46_957]);
    let f_ms = [
        1_000, 9_000, 6_000, 4_000, 18_000, 10_000, 5_000, 5_000, 5_000, 3_000,
    ];
    let fight = c_ticks(&r, TH, &mut tc, &f_ms);
    assert!(has!(fight, Act::DespawnTarget { target, .. } if *target == arthas.guid));
    assert!(has_fact(&fight, 1_988));

    talbot.in_combat = true;
    let mut tbc = Ctx::new(talbot.clone());
    tbc.actor = Some(thass.clone());
    ch(&r, TB, CH::JustEngagedWith, &mut tbc);
    ct(&r, TB, &mut tbc, 20_000);
    assert!(tbc.actions.is_empty());
    tbc.creature.area_id = 4_128;
    ct(&r, TB, &mut tbc, 20_000);
    assert_eq!(spells(&tbc.actions), vec![51_009, 50_992, 51_016]);
    ch(&r, TB, CH::JustDied, &mut tbc);
    let p_ms = [
        0, 3_000, 3_000, 5_000, 3_000, 2_000, 5_000, 10_000, 12_000, 11_000, 12_000, 35_000,
    ];
    let post = c_ticks(&r, TH, &mut tc, &p_ms);
    assert!(has_despawn(&post, 0) && get_st(thass.guid).is_none());
    let _ = clean(talbot.guid);
}

#[test]
fn dalaran_mageguard_and_minigob_manabonk() {
    const MG: &str = "npc_mageguard_dalaran";
    const MB: &str = "npc_minigob_manabonk";
    let (r, gp) = (reg(), Position::new(5_800.0, 600.0, 650.0, 0.0));
    let (ga, gh_u) = (c_snap(29_254, 96_040, gp), c_snap(29_255, 96_041, gp));
    let mut h = p_snap(96_042, xyz(5_805.0, 600.0, 650.0));
    h.team_is_horde = true;

    let mut gc = Ctx::new(ga.clone());
    gc.actor = Some(h.clone());
    ch(&r, MG, CH::MoveInLineOfSight, &mut gc);
    assert!(gc.actions.is_empty());
    (h.zone_id, h.active_aura_spell_ids) = (4_395, vec![70_973]);
    gc.actor = Some(h.clone());
    ch(&r, MG, CH::MoveInLineOfSight, &mut gc);
    assert!(gc.actions.is_empty());
    h.active_aura_spell_ids.clear();
    gc.actor = Some(h.clone());
    ch(&r, MG, CH::MoveInLineOfSight, &mut gc);
    assert_eq!(spells(&gc.actions), vec![54_028]);
    gc.actor = Some(c_snap(29_547, 96_043, xyz(5_810.0, 600.0, 650.0)));
    ch(&r, MG, CH::MoveInLineOfSight, &mut gc);
    gc.actor = Some(h.clone());
    ch(&r, MG, CH::MoveInLineOfSight, &mut gc);
    assert!(gc.actions.is_empty());
    h.position = xyz(5_792.0, 600.0, 650.0);
    gc.actor = Some(h);
    ch(&r, MG, CH::MoveInLineOfSight, &mut gc);
    assert_eq!(spells(&gc.actions), vec![54_028]);

    let mut a = p_snap(96_044, xyz(5_805.0, 600.0, 650.0));
    a.zone_id = 4_395;
    let mut hc = Ctx::new(gh_u.clone());
    hc.actor = Some(a.clone());
    ch(&r, MG, CH::MoveInLineOfSight, &mut hc);
    assert_eq!(spells(&hc.actions), vec![54_029]);

    let mut mc = Ctx::new(c_snap(32_838, 96_045, gp));
    ch(&r, MB, CH::Reset, &mut mc);
    ct(&r, MB, &mut mc, 1_000);
    assert!(has_despawn(&mc.actions, 0));
    ch(&r, MB, CH::Reset, &mut mc);
    (mc.data_id, mc.data_value, mc.actor) = (1, 100, Some(a));
    ch(&r, MB, CH::SetData, &mut mc);
    let mb_ms = [1_000, 2_000, 3_000, 60_000, 2_000, 8_000, 3_000, 4_000];
    let all = c_ticks(&r, MB, &mut mc, &mb_ms);
    assert_eq!(spells(&all), [51_347, 61_839, 61_995]);
    assert!(has_note(&all, "send_mail", "template=264") && has_despawn(&all, 0));
    let _ = clean(ga.guid);
    let _ = clean(gh_u.guid);
}

#[test]
fn dragonblight_eligor_wyrmrest_and_howling_fjord_daegarn() {
    const EL: &str = "npc_commander_eligor_dawnbringer";
    const WD: &str = "npc_wyrmrest_defender";
    const DG: &str = "npc_daegarn";
    let (r, pos) = (reg(), xyz(3_798.0, -680.0, 223.0));
    let el = c_snap(27_778, 96_050, pos);
    let mut ec = Ctx::new(el.clone());
    ch(&r, EL, CH::Reset, &mut ec);
    let anchors = [27_766u32, 27_768, 27_773, 27_776, 27_779];
    for (i, e) in anchors.into_iter().enumerate() {
        let n = i as u32;
        (ec.data_id, ec.data_guid) = (n + 1, c_snap(e, 96_051 + i64::from(n), pos).guid);
        ch(&r, EL, CH::SetGuidData, &mut ec);
    }
    let aud = c_snap(27_160, 96_056, pos);
    (ec.data_id, ec.data_guid) = (10, aud.guid);
    ch(&r, EL, CH::SetGuidData, &mut ec);
    (ec.movement_type, ec.movement_point_id) = (2, 1);
    ch(&r, EL, CH::MovementInform, &mut ec);
    assert!(ec.actions.is_empty());
    let mv = c_ticks(&r, EL, &mut ec, &[20_000, 8_000]);
    assert!(has_mv(&mv, 1));
    ec.movement_type = 8;
    ch(&r, EL, CH::MovementInform, &mut ec);
    assert!(has_note(
        &ec.actions,
        "set_facing_to",
        &aud.guid.to_string()
    ));
    assert_eq!(spells(&ec.actions), [49_519]);
    ct(&r, EL, &mut ec, 40_000);
    assert!(talks(&ec.actions).contains(&(el.guid, 5)));

    let pl = p_snap(96_057, pos);
    let mut def = c_snap(27_629, 96_058, pos);
    def.owner_guid = Some(pl.guid);
    let mut dc = Ctx::new(def.clone());
    (dc.actor, dc.menu_id, dc.gossip_list_id) = (Some(pl.clone()), 1, 0);
    ch(&r, WD, CH::GossipSelect, &mut dc);
    assert!(dc.handled && dc.actions.is_empty());
    dc.menu_id = 9_568;
    ch(&r, WD, CH::GossipSelect, &mut dc);
    assert_eq!(spells(&dc.actions), vec![49_213]);
    ch(&r, WD, CH::OnCharmed, &mut dc);
    assert!(has!(dc.actions, Act::SetNpcFlags { flags: 0, .. }));
    dc.spell_id = 49_256;
    ch(&r, WD, CH::SpellHit, &mut dc);
    let pc = UnitFlags::PLAYER_CONTROLLED.bits();
    assert!(has!(dc.actions, Act::SetUnitFlags { flags, .. } if *flags == pc));
    dc.creature.health = 300;
    ct(&r, WD, &mut dc, 100);
    assert_eq!(spells(&dc.actions), vec![52_421]);
    dc.spell_id = 49_263;
    ch(&r, WD, CH::SpellHit, &mut dc);
    assert_eq!(
        spells(&c_ticks(&r, WD, &mut dc, &[20_000, 100])),
        vec![52_421]
    );

    let dae = c_snap(24_151, 96_076, pos);
    let mut hc = Ctx::new(dae.clone());
    ch(&r, DG, CH::Reset, &mut hc);
    ct(&r, DG, &mut hc, 40_000);
    assert_eq!(talks(&hc.actions), vec![(dae.guid, 0)]);
    (hc.actor, hc.quest_id) = (Some(pl.clone()), 11_300);
    ch(&r, DG, CH::QuestAccept, &mut hc);
    assert_eq!(summoned(&hc.actions), vec![24_213]);
    let ring = [
        (24_213u32, Some(24_215u32)),
        (24_215, Some(24_214)),
        (24_214, Some(23_931)),
        (23_931, None),
    ];
    for (d, nx) in ring {
        hc.actor = Some(c_snap(d, 96_077, pos));
        ch(&r, DG, CH::JustSummoned, &mut hc);
        assert!(has_mv(&hc.actions, 0));
        ch(&r, DG, CH::SummonedCreatureDies, &mut hc);
        assert_eq!(summoned(&hc.actions), nx.into_iter().collect::<Vec<_>>());
    }
    (hc.actor, hc.quest_id) = (Some(pl), 11_300);
    ch(&r, DG, CH::QuestAccept, &mut hc);
    let g1 = c_snap(24_213, 96_078, pos);
    hc.actor = Some(g1.clone());
    ch(&r, DG, CH::JustSummoned, &mut hc);
    hc.actor = None;
    ct(&r, DG, &mut hc, 20_000);
    assert!(has!(hc.actions, Act::DespawnTarget { target, .. } if *target == g1.guid));
    for g in [el.guid, def.guid, dae.guid] {
        let _ = clean(g);
    }
}

#[test]
fn grizzly_hills_emily_and_mrfloppy() {
    const EM: &str = "npc_emily";
    const MF: &str = "npc_mrfloppy";
    let (r, pos) = (reg(), xyz(4_000.0, -3_000.0, 200.0));
    let (pl, em) = (p_snap(96_060, pos), c_snap(26_588, 96_061, pos));
    let (mut fl, rw) = (c_snap(26_589, 96_062, pos), c_snap(26_590, 96_063, pos));

    let mut ec = Ctx::new(em.clone());
    (ec.actor, ec.quest_id) = (Some(pl), 99_999);
    ch(&r, EM, CH::QuestAccept, &mut ec);
    assert!(ec.actions.is_empty());
    ec.quest_id = 12_027;
    ch(&r, EM, CH::QuestAccept, &mut ec);
    assert!(talks(&ec.actions) == [(em.guid, 11)] && has_wp(&ec.actions, 212_706));
    (ec.actor, ec.movement_point_id) = (Some(fl.clone()), 9);
    ch(&r, EM, CH::WaypointReached, &mut ec);
    ec.movement_point_id = 10;
    ch(&r, EM, CH::WaypointReached, &mut ec);
    assert_eq!(summoned(&ec.actions), [26_586]);
    ec.movement_point_id = 17;
    ch(&r, EM, CH::WaypointReached, &mut ec);
    assert_eq!(summoned(&ec.actions), [26_590]);
    ec.actor = Some(rw);
    ch(&r, EM, CH::JustSummoned, &mut ec);
    assert!(has_fact(&ec.actions, 35));
    (ec.actor, ec.movement_point_id) = (Some(fl.clone()), 19);
    ch(&r, EM, CH::WaypointReached, &mut ec);
    assert!(ec.actions.is_empty());
    fl.active_aura_spell_ids.push(47_184);
    ec.actor = Some(fl.clone());
    ch(&r, EM, CH::WaypointReached, &mut ec);
    assert!(has_note(&ec.actions, "enter_vehicle", ""));
    for wp in [20, 21, 22, 24, 25, 27] {
        (ec.actor, ec.movement_point_id) = (None, wp);
        ch(&r, EM, CH::WaypointReached, &mut ec);
        if wp == 24 {
            assert!(has!(
                ec.actions,
                Act::AreaExploredOrEventHappens {
                    quest_id: 12_027,
                    ..
                }
            ));
        } else if wp == 27 {
            assert!(has_despawn(&ec.actions, 0));
        }
    }

    let mut fc = Ctx::new(fl.clone());
    fc.actor = Some(em.clone());
    ch(&r, MF, CH::MoveInLineOfSight, &mut fc);
    for (e, t) in [(26_586u32, 1u8), (26_590, 3), (12_345, 4)] {
        fc.actor = Some(c_snap(e, 96_064, pos));
        ch(&r, MF, CH::JustEngagedWith, &mut fc);
        assert_eq!(talks(&fc.actions), [(em.guid, t)]);
    }
    let _ = clean(fl.guid);
}

#[test]
fn grizzly_hills_outhouse_stag_and_woodsman() {
    const OB: &str = "npc_outhouse_bunny";
    const TS: &str = "npc_tallhorn_stag";
    const AW: &str = "npc_amberpine_woodsman";
    let (r, pos) = (reg(), xyz(4_000.0, -3_000.0, 200.0));
    let pl = p_snap(96_069, pos);

    let bun = c_snap(27_326, 96_065, pos);
    let mut bc = Ctx::new(bun.clone());
    (bc.data_id, bc.data_value, bc.actor, bc.spell_id) = (1, 1, Some(pl), 48_382);
    ch(&r, OB, CH::SetData, &mut bc);
    for hit in 1..=5 {
        ch(&r, OB, CH::SpellHit, &mut bc);
        assert!(has!(
            bc.actions,
            Act::PlaySound {
                sound_id: 12_671,
                ..
            }
        ));
        assert_eq!(spells(&bc.actions).contains(&47_533), hit < 5);
    }
    let stag = c_snap(26_363, 96_066, pos);
    let mut stc = Ctx::new(stag.clone());
    stc.actor = Some(go_snap(188_665, 96_067, xyz(4_001.0, -3_000.0, 200.0)));
    ct(&r, TS, &mut stc, 100);
    let fd = UnitFlags3::FAKE_DEAD.bits().to_string();
    assert!(has_stand(&stc.actions, 7) && has_note(&stc.actions, "set_unit_flag3", &fd));
    ct(&r, TS, &mut stc, 100);
    assert!(stc.actions.is_empty());

    let woods = c_snap(26_365, 96_068, pos);
    let mut wc = Ctx::new(woods.clone());
    wc.actor = Some(stag.clone());
    ch(&r, AW, CH::Reset, &mut wc);
    assert_eq!(emotes(&wc.actions), [69]);
    wc.actor = None;
    ch(&r, AW, CH::Reset, &mut wc);
    assert_eq!(emotes(&c_ticks(&r, AW, &mut wc, &[0, 3_000])), [428, 36]);
    for g in [bun.guid, stag.guid, woods.guid] {
        let _ = clean(g);
    }
}

#[test]
fn grizzly_hills_skirmisher_straggler_lake_frog_and_warhead() {
    const SK: &str = "npc_wounded_skirmisher";
    const ST: &str = "npc_venture_co_straggler";
    const LF: &str = "npc_lake_frog";
    const WH: &str = "npc_rocket_propelled_warhead";
    let (r, pos) = (reg(), xyz(3_500.0, -2_800.0, 120.0));
    let mut pl = p_snap(96_070, pos);

    let mut skc = Ctx::new(c_snap(27_463, 96_071, pos));
    (skc.actor, skc.spell_id) = (Some(pl.clone()), 48_812);
    ch(&r, SK, CH::SpellHit, &mut skc);
    assert!(skc.actions.is_empty());
    pl.active_quest_ids.push(12_288);
    skc.actor = Some(pl.clone());
    ch(&r, SK, CH::SpellHit, &mut skc);
    assert!(spells(&skc.actions) == [48_813] && has_mv(&skc.actions, 1));
    skc.movement_point_id = 1;
    ch(&r, SK, CH::MovementInform, &mut skc);
    assert!(has_despawn(&skc.actions, 5_000));
    (skc.data_id, skc.data_value) = (1, 7);
    ch(&r, SK, CH::SetData, &mut skc);
    ch(&r, SK, CH::SpellHit, &mut skc);
    assert!(has_stand(&skc.actions, 0) && has_despawn(&skc.actions, 5_000));

    let mut strag = c_snap(27_570, 96_072, pos);
    strag.in_combat = true;
    let mut stc = Ctx::new(strag);
    stc.actor = Some(pl.clone());
    ch(&r, ST, CH::JustEngagedWith, &mut stc);
    ct(&r, ST, &mut stc, 6_000);
    assert_eq!(spells(&stc.actions), [43_410]);
    stc.spell_id = 49_075;
    ch(&r, ST, CH::SpellHit, &mut stc);
    let fled = c_ticks(&r, ST, &mut stc, &[3_500, 2_500, 2_500, 2_500]);
    assert!(spells(&fled).contains(&49_093) && has_despawn(&fled, 0));

    pl.item_counts.push((44_986, 1));
    let mut fc = Ctx::new(c_snap(33_224, 96_073, pos));
    (fc.actor, fc.emote_id) = (Some(pl.clone()), 58);
    ch(&r, LF, CH::ReceiveEmote, &mut fc);
    assert_eq!(spells(&fc.actions), [62_581]);
    pl.active_aura_spell_ids.push(62_574);
    fc.actor = Some(pl.clone());
    ch(&r, LF, CH::ReceiveEmote, &mut fc);
    assert_eq!(spells(&fc.actions), [62_536]);
    ct(&r, LF, &mut fc, 2_000);
    assert!(spells(&fc.actions) == [62_550] && has_note(&fc.actions, "set_entry", "33220"));
    ch(&r, LF, CH::GossipSelect, &mut fc);
    assert!(!fc.handled && spells(&fc.actions) == [62_554]);
    let fdone = c_ticks(&r, LF, &mut fc, &[2_000, 3_000, 25_000, 2_000]);
    assert!(has_despawn(&fdone, 4_000));
    let mut nf = Ctx::new(c_snap(33_211, 96_079, pos));
    (nf.actor, nf.emote_id) = (Some(pl.clone()), 58);
    ch(&r, LF, CH::ReceiveEmote, &mut nf);
    assert_eq!(spells(&nf.actions), [62_536, 62_537]);
    assert!(has!(nf.actions, Act::MoveFollow { follow_target, .. } if *follow_target == pl.guid));
    ct(&r, LF, &mut nf, 500);
    assert!(has_despawn(&nf.actions, 1_000));

    let war = c_snap(27_593, 96_074, pos);
    pl.team_is_horde = true;
    let mut wc = Ctx::new(war.clone());
    (wc.actor, wc.apply) = (Some(pl), true);
    ch(&r, WH, CH::PassengerBoarded, &mut wc);
    assert_eq!(spells(&wc.actions), vec![49_107]);
    wc.actor = Some(c_snap(12_345, 96_080, pos));
    ch(&r, WH, CH::SpellHit, &mut wc);
    assert!(wc.actions.is_empty());
    ch(&r, WH, CH::DoAction, &mut wc);
    assert_eq!(spells(&wc.actions), vec![49_250]);
    ch(&r, WH, CH::JustReachedHome, &mut wc);
    wc.actor = Some(c_snap(27_702, 96_075, pos));
    ch(&r, WH, CH::SpellHit, &mut wc);
    assert_eq!(spells(&wc.actions), vec![49_340, 49_250]);
    let _ = clean(war.guid);
}
