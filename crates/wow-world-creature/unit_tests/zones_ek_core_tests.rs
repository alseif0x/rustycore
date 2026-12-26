// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `24` Eastern Kingdoms core
//! (`p254-ek-core`) non-spell `WorldScript` ports across `11` `TrinityCore`
//! 3.4.3 files.

use std::collections::HashSet;

use wow_constants::unit::{NPCFlags1, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};
use wow_world_core::session::{
    ConversationScriptEventKindLikeCpp as ConvKind, ConversationScriptEventLikeCpp,
};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as clean, get_world_script_state_like_cpp as get_st,
    seed_world_script_rng_like_cpp as seed_rng,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp as Reg;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp as AtCtx,
    ConversationWorldScriptCtxLikeCpp as ConvCtx, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp as CCtx, PlayerHookKindLikeCpp as PH, PlayerScriptCtxLikeCpp as PCtx,
    WorldScriptUnitSnapLikeCpp as Snap,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_EK_CORE, register_ek_core};

const MATHIAS_S: &str = "npc_master_mathias_shaw_human_heritage_lions_pride_inn_basement";
const VANESSA_S: &str = "npc_vanessa_vancleef_human_heritage_lions_pride_inn_basement";
const BASEMENT_AT: &str = "at_human_heritage_lions_pride_inn_basement_enter";
const CONVO_INF: &str = "conversation_an_unlikely_informant";
const CONVO_EST: &str = "conversation_the_new_classington_estate";

fn ek_reg() -> Reg {
    let mut r = Reg::new();
    register_ek_core(&mut r);
    r
}

fn p_snap(low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    (s.position, s.health, s.max_health) = (pos, 1_000, 1_000);
    s
}

fn c_snap(entry: u32, low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_creature_like_cpp(1, 0, entry, low), 0);
    (s.entry, s.position, s.health, s.max_health) = (entry, pos, 1_000, 1_000);
    s
}

fn go_snap(entry: u32, low: i64, pos: Position) -> Snap {
    let mut s = Snap::minimal_like_cpp(ObjectGuid::create_gameobject_like_cpp(1, 0, entry, low), 0);
    (s.entry, s.position) = (entry, pos);
    s
}

fn fire_c(r: &Reg, n: &str, h: CH, c: &mut CCtx) {
    assert!(r.dispatch_creature_hook(n, h, c), "{n} {h:?}");
}

fn tick_c(r: &Reg, n: &str, me: &Snap, diff_ms: u32) -> Vec<Act> {
    let mut c = CCtx::new(me.clone());
    c.diff_ms = diff_ms;
    fire_c(r, n, CH::UpdateAi, &mut c);
    c.actions
}

fn fire_at(r: &Reg, n: &str, h: AtH, c: &mut AtCtx) {
    assert!(r.dispatch_areatrigger_hook(n, h, c), "{n} {h:?}");
}

fn conv(
    r: &Reg,
    n: &str,
    k: ConvKind,
    g: ObjectGuid,
    id: u32,
    a: Option<ObjectGuid>,
    l: Option<u32>,
) -> Vec<Act> {
    let mut c = ConvCtx::new(ConversationScriptEventLikeCpp {
        kind: k,
        script_name: n.to_owned(),
        conversation_guid: g,
        conversation_id: id,
        map_id: 0,
        instance_id: 0,
        actor_guid: a,
        line_id: l,
    });
    assert!(r.dispatch_conversation(n, &mut c));
    c.actions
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

fn emotes(a: &[Act]) -> Vec<u32> {
    let f = |x: &Act| match x {
        Act::Emote { emote_id, .. } => Some(*emote_id),
        _ => None,
    };
    a.iter().filter_map(f).collect()
}

fn has_sum(a: &[Act], e: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::SummonCreature { entry, .. } if *entry == e))
}

fn has_wp(a: &[Act], p: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::StartWaypoint { path_id, .. } if *path_id == p))
}

fn has_mv(a: &[Act], p: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::MovePoint { point_id, .. } if *point_id == p))
}

fn has_cv(a: &[Act], e: u32) -> bool {
    a.iter().any(|x| matches!(x, Act::StartConversation { conversation_entry, .. } if *conversation_entry == e))
}

fn has_despawn(a: &[Act], ms: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::DespawnSelf { delay_ms } if *delay_ms == ms))
}

#[test]
fn ek_core_registers_exact_twenty_four_names_and_categories() {
    const EXPECTED: &[&str] = &[
        "npc_valkyr_battle_maiden",
        "player_teleport_to_tanaan",
        "npc_frozen_mountaineer",
        "npc_wounded_coldridge_mountaineer",
        "npc_wounded_milita",
        "npc_milos_gyro",
        "boss_twilight_corrupter",
        "at_twilight_grove",
        "npc_cameron",
        MATHIAS_S,
        VANESSA_S,
        CONVO_INF,
        CONVO_EST,
        BASEMENT_AT,
        "npc_partygoer_pather",
        "npc_partygoer",
        "npc_sharpbeak",
        "npc_thalorien_dawnseeker",
        "npc_big_earl",
        "npc_dumpy_and_keeshan",
        "npc_bridge_worker_alex",
        "npc_redridge_citizen",
        "npc_lady_sylvanas_windrunner",
        "npc_highborne_lamenter",
    ];
    assert_eq!(SCRIPT_NAMES_EK_CORE, EXPECTED);
    let unique: HashSet<&str> = SCRIPT_NAMES_EK_CORE.iter().copied().collect();
    assert_eq!((SCRIPT_NAMES_EK_CORE.len(), unique.len()), (24, 24));
    let r = ek_reg();
    let c = r.counts();
    let got = (c.creatures, c.areatriggers, c.conversations, c.players);
    assert_eq!((got, c.total()), ((19, 2, 2, 1), 24));
    assert!(r.has_player_script("player_teleport_to_tanaan"));
    assert!(r.has_areatrigger_script("at_twilight_grove") && r.has_areatrigger_script(BASEMENT_AT));
    assert!(r.has_conversation_script(CONVO_INF) && r.has_conversation_script(CONVO_EST));
    for &n in SCRIPT_NAMES_EK_CORE {
        let non_c = matches!(n, "player_teleport_to_tanaan" | "at_twilight_grove")
            || n == BASEMENT_AT
            || n == CONVO_INF
            || n == CONVO_EST;
        assert_eq!(r.has_creature_script(n), !non_c, "{n}");
    }
}

#[test]
fn scarlet_enclave_valkyr_and_blasted_lands_tanaan_parity() {
    const V: &str = "npc_valkyr_battle_maiden";
    let r = ek_reg();
    let me = c_snap(28_534, 81_001, Position::xyz(10.0, 20.0, 30.0));
    let pl = p_snap(81_002, Position::xyz(12.0, 22.0, 30.0));
    let mut ctx = CCtx::new(me.clone());
    fire_c(&r, V, CH::Reset, &mut ctx);
    assert!(has_mv(&ctx.actions, 0));
    ctx.actor = Some(pl.clone());
    fire_c(&r, V, CH::IsSummonedBy, &mut ctx);
    assert!(tick_c(&r, V, &me, 400).is_empty());
    assert_eq!(emotes(&tick_c(&r, V, &me, 100)), vec![453]);
    assert!(has_mv(&tick_c(&r, V, &me, 500), 0));
    let p2 = tick_c(&r, V, &me, 4_500);
    assert_eq!(
        (spells(&p2), talks(&p2), emotes(&p2)),
        (vec![51_918], vec![(me.guid, 0)], vec![402])
    );
    assert!(!tick_c(&r, V, &me, 5_000).is_empty());
    assert!(has_despawn(&tick_c(&r, V, &me, 3_000), 0) && get_st(me.guid).is_none());

    let orphan = c_snap(28_534, 81_003, Position::ZERO);
    assert!(spells(&tick_c(&r, V, &orphan, 500)).is_empty());
    assert!(has_despawn(&tick_c(&r, V, &orphan, 3_000), 0));

    let mut pctx = PCtx::new(pl);
    pctx.movie_id = 999;
    assert!(r.dispatch_player_hook("player_teleport_to_tanaan", PH::OnMovieComplete, &mut pctx));
    assert!(pctx.actions.is_empty());
    pctx.movie_id = 185;
    assert!(r.dispatch_player_hook("player_teleport_to_tanaan", PH::OnMovieComplete, &mut pctx));
    assert_eq!(spells(&pctx.actions), vec![167_771]);
}

#[test]
fn dun_morogh_frozen_and_wounded_mountaineer_parity() {
    const F: &str = "npc_frozen_mountaineer";
    const W: &str = "npc_wounded_coldridge_mountaineer";
    let r = ek_reg();
    let fm = c_snap(41_191, 81_010, Position::new(10.0, 0.0, 5.0, 0.0));
    let mut c = CCtx::new(fm.clone());
    fire_c(&r, F, CH::Reset, &mut c);
    assert_eq!(spells(&c.actions), vec![77_906, 77_910]);
    c.actions.clear();
    c.data_value = 99;
    fire_c(&r, F, CH::SetData, &mut c);
    assert!(c.actions.is_empty());
    c.data_value = 1;
    fire_c(&r, F, CH::SetData, &mut c);
    assert_eq!(talks(&c.actions), vec![(fm.guid, 0)]);
    c.actions.clear();
    fire_c(&r, F, CH::SetData, &mut c);
    assert!(c.actions.is_empty());
    let run = tick_c(&r, F, &fm, 3_000);
    assert!(has_mv(&run, 0) && has_despawn(&run, 2_000));
    let _ = clean(fm.guid);

    let wm = c_snap(37_080, 81_011, Position::ZERO);
    let mut wc = CCtx::new(wm.clone());
    fire_c(&r, W, CH::Reset, &mut wc);
    assert_eq!(spells(&wc.actions), vec![76_143]);
    wc.actions.clear();
    wc.actor = Some(c_snap(37_081, 81_012, Position::xyz(20.0, 0.0, 0.0)));
    fire_c(&r, W, CH::MoveInLineOfSight, &mut wc);
    wc.spell_id = 69_855;
    fire_c(&r, W, CH::SpellHit, &mut wc);
    assert!(wc.actions.is_empty());
    wc.actor = Some(p_snap(81_013, Position::xyz(0.0, 5.0, 0.0)));
    fire_c(&r, W, CH::SpellHit, &mut wc);
    let (imm, st) = (
        UnitFlags::IMMUNE_TO_NPC.bits(),
        UnitStandStateType::Stand as u8,
    );
    assert!(
        wc.actions
            .iter()
            .any(|x| matches!(x, Act::SetUnitFlags { flags, .. } if *flags == imm))
    );
    assert!(
        wc.actions
            .iter()
            .any(|x| matches!(x, Act::SetStandState { stand_state, .. } if *stand_state == st))
    );
    assert!(has_mv(&tick_c(&r, W, &wm, 2_000), u32::MAX));
    assert_eq!(talks(&tick_c(&r, W, &wm, 1_000)), vec![(wm.guid, 0)]);
    let safe = tick_c(&r, W, &wm, 5_000);
    assert!(has_mv(&safe, 0) && has_despawn(&safe, 5_000));
    let _ = clean(wm.guid);
}

#[test]
fn coldridge_milita_and_milos_gyro_parity() {
    const M: &str = "npc_wounded_milita";
    const G: &str = "npc_milos_gyro";
    let r = ek_reg();
    let mil = c_snap(44_405, 81_020, Position::ZERO);
    let pl = p_snap(81_021, Position::ZERO);
    let mut mc = CCtx::new(mil.clone());
    fire_c(&r, M, CH::Reset, &mut mc);
    assert!(
        matches!(mc.actions.as_slice(), [Act::SetHpPct { pct, .. }] if (15.0..=55.0).contains(pct))
    );
    mc.actions.clear();
    (mc.actor, mc.spell_id) = (Some(pl.clone()), 999);
    fire_c(&r, M, CH::SpellHit, &mut mc);
    assert!(mc.actions.is_empty());
    mc.spell_id = 2_061;
    fire_c(&r, M, CH::SpellHit, &mut mc);
    assert!(matches!(
        mc.actions.as_slice(),
        [Act::KillCredit {
            creature_entry: 44_175,
            ..
        }]
    ));
    assert!(tick_c(&r, M, &mil, 29_999).is_empty());
    assert!(matches!(
        tick_c(&r, M, &mil, 1).as_slice(),
        [Act::SetHpPct { .. }]
    ));
    let _ = clean(mil.guid);

    let gyro = c_snap(37_198, 81_022, Position::xyz(-6247.3, 299.5, 390.2));
    let milo = c_snap(37_518, 81_023, gyro.position);
    let mut gc = CCtx::new(gyro.clone());
    (gc.actor, gc.apply) = (Some(pl), false);
    fire_c(&r, G, CH::PassengerBoarded, &mut gc);
    assert!(gc.actions.is_empty());
    gc.apply = true;
    fire_c(&r, G, CH::PassengerBoarded, &mut gc);
    assert!(has_sum(&gc.actions, 37_518));
    gc.actions.clear();
    gc.actor = Some(milo.clone());
    fire_c(&r, G, CH::JustSummoned, &mut gc);
    assert_eq!(spells(&gc.actions), vec![46_598]);
    assert!(has_mv(&tick_c(&r, G, &gyro, 1_000), 24));
    for (ms, id) in [
        (5_000, 0),
        (6_000, 1),
        (11_000, 2),
        (11_000, 3),
        (18_000, 4),
        (11_000, 5),
        (14_000, 6),
    ] {
        assert_eq!(talks(&tick_c(&r, G, &gyro, ms)), vec![(milo.guid, id)]);
    }
    let mut mi = CCtx::new(gyro.clone());
    (mi.movement_type, mi.movement_point_id) = (8, 24);
    fire_c(&r, G, CH::MovementInform, &mut mi);
    assert!(tick_c(&r, G, &gyro, 1_000).is_empty());
    mi.movement_type = 16;
    fire_c(&r, G, CH::MovementInform, &mut mi);
    let end = tick_c(&r, G, &gyro, 1_000);
    assert!(
        end.iter()
            .any(|x| matches!(x, Act::DespawnTarget { target, .. } if *target == milo.guid))
    );
    let _ = clean(gyro.guid);
}

#[test]
fn duskwood_twilight_corrupter_and_grove_parity() {
    const B: &str = "boss_twilight_corrupter";
    let r = ek_reg();
    let mut boss = c_snap(15_625, 81_030, Position::ZERO);
    let mut pl = p_snap(81_031, Position::xyz(5.0, 0.0, 0.0));
    let mut eng = CCtx::new(boss.clone());
    eng.actor = Some(pl.clone());
    fire_c(&r, B, CH::JustEngagedWith, &mut eng);
    assert_eq!(talks(&eng.actions), vec![(boss.guid, 1)]);
    assert!(tick_c(&r, B, &boss, 30_000).is_empty());
    boss.in_combat = true;
    assert_eq!(spells(&tick_c(&r, B, &boss, 15_000)), vec![25_805]);
    assert_eq!(spells(&tick_c(&r, B, &boss, 15_000)), vec![25_806]);
    let mut ku = CCtx::new(boss.clone());
    ku.actor = Some(c_snap(99, 81_032, Position::ZERO));
    fire_c(&r, B, CH::KilledUnit, &mut ku);
    assert!(ku.actions.is_empty());
    ku.actor = Some(pl.clone());
    for kill in 1..=3 {
        ku.actions.clear();
        fire_c(&r, B, CH::KilledUnit, &mut ku);
        assert_eq!(
            spells(&ku.actions),
            if kill == 3 { vec![24_312] } else { vec![] }
        );
    }
    let _ = clean(boss.guid);

    let mut at = AtCtx {
        entered: true,
        unit: Some(pl.clone()),
        ..AtCtx::default()
    };
    fire_at(&r, "at_twilight_grove", AtH::OnTrigger, &mut at);
    assert!(!at.handled && at.actions.is_empty());
    pl.active_quest_ids.push(8_735);
    (at.unit, at.inside_units) = (Some(pl), vec![boss]);
    fire_at(&r, "at_twilight_grove", AtH::OnTrigger, &mut at);
    assert!(at.actions.is_empty());
    at.inside_units.clear();
    fire_at(&r, "at_twilight_grove", AtH::OnTrigger, &mut at);
    assert!(!at.handled && has_sum(&at.actions, 15_625) && !talks(&at.actions).is_empty());
}

#[test]
fn elwynn_cameron_and_basement_npcs_and_at_parity() {
    const C: &str = "npc_cameron";
    let r = ek_reg();
    let cam = c_snap(805, 81_040, Position::ZERO);
    let mut cc = CCtx::new(cam.clone());
    cc.actor = Some(c_snap(807, 81_041, Position::xyz(5.0, 0.0, 0.0)));
    fire_c(&r, C, CH::MoveInLineOfSight, &mut cc);
    assert!(tick_c(&r, C, &cam, 5_000).is_empty());
    (cc.data_id, cc.data_value) = (76, 1);
    fire_c(&r, C, CH::SetData, &mut cc);
    assert!(has_wp(&tick_c(&r, C, &cam, 2_000), 644_000));
    let mut wp = CCtx::new(cam.clone());
    (wp.data_id, wp.movement_point_id) = (644_016, 22);
    fire_c(&r, C, CH::WaypointReached, &mut wp);
    assert!(has_wp(&tick_c(&r, C, &cam, 2_000), 645_600));
    (wp.data_id, wp.movement_point_id) = (644_024, 35);
    wp.actions.clear();
    fire_c(&r, C, CH::WaypointReached, &mut wp);
    assert!(has_mv(&wp.actions, 0));
    assert!(
        tick_c(&r, C, &cam, 30_000)
            .iter()
            .any(|x| matches!(x, Act::PlaySound { .. }))
    );
    let _ = clean(cam.guid);

    let mut pl = p_snap(81_044, Position::ZERO);
    let mut mc = CCtx::new(c_snap(198_896, 81_042, Position::ZERO));
    (mc.actor, mc.quest_id) = (Some(pl.clone()), 72_426);
    fire_c(&r, MATHIAS_S, CH::QuestAccept, &mut mc);
    assert!(has_cv(&mc.actions, 20_387));
    mc.actions.clear();
    (mc.menu_id, mc.gossip_list_id) = (30_224, 2);
    fire_c(&r, MATHIAS_S, CH::GossipSelect, &mut mc);
    assert!(mc.handled && spells(&mc.actions) == vec![402_962]);
    mc.actions.clear();
    mc.gossip_list_id = 0;
    fire_c(&r, MATHIAS_S, CH::GossipSelect, &mut mc);
    assert!(has_cv(&mc.actions, 20_342));

    let van = c_snap(198_883, 81_043, Position::ZERO);
    let mut vc = CCtx::new(van.clone());
    (vc.actor, vc.quest_id) = (Some(pl.clone()), 72_409);
    fire_c(&r, VANESSA_S, CH::QuestAccept, &mut vc);
    assert!(has_cv(&vc.actions, 20_345));
    (vc.movement_type, vc.movement_point_id) = (8, 1);
    fire_c(&r, VANESSA_S, CH::MovementInform, &mut vc);
    assert_eq!(emotes(&tick_c(&r, VANESSA_S, &van, 1_000)), vec![743]);
    vc.data_id = 15_910_640;
    fire_c(&r, VANESSA_S, CH::WaypointReached, &mut vc);
    assert_eq!(
        spells(&tick_c(&r, VANESSA_S, &van, 0)),
        vec![210_194, 186_810]
    );
    let _ = clean(van.guid);

    let mut at = AtCtx {
        unit: Some(pl.clone()),
        ..AtCtx::default()
    };
    fire_at(&r, BASEMENT_AT, AtH::OnUnitEnter, &mut at);
    assert!(at.actions.is_empty());
    pl.active_quest_ids.push(72_405);
    at.unit = Some(pl);
    fire_at(&r, BASEMENT_AT, AtH::OnUnitEnter, &mut at);
    assert!(has_cv(&at.actions, 20_340));
}

#[test]
fn elwynn_basement_conversations_parity() {
    let r = ek_reg();
    let pl = p_snap(81_050, Position::ZERO).guid;
    let (g1, g2) = (
        ObjectGuid::create_uniq(81_051),
        ObjectGuid::create_uniq(81_052),
    );
    let line = |n, g, id, l| conv(&r, n, ConvKind::LineStarted, g, id, Some(pl), Some(l));

    assert!(conv(&r, CONVO_INF, ConvKind::Create, g1, 20_342, None, None).is_empty());
    let c1 = conv(&r, CONVO_INF, ConvKind::Create, g1, 20_342, Some(pl), None);
    assert!(has_sum(&c1, 198_896) && has_sum(&c1, 198_883));
    assert!(line(CONVO_INF, g1, 20_342, 99_999).is_empty());
    assert_eq!(
        spells(&line(CONVO_INF, g1, 20_342, 53_702)),
        vec![396_357, 396_359]
    );
    assert!(has_mv(&line(CONVO_INF, g1, 20_342, 52_465), 1));
    let cr = line(CONVO_INF, g1, 20_342, 52_466);
    assert!(cr.iter().any(|x| matches!(
        x,
        Act::KillCredit {
            creature_entry: 198_896,
            ..
        }
    )));
    let _ = line(CONVO_INF, g1, 20_342, 0);
    assert!(get_st(g1).is_none());

    assert!(conv(&r, CONVO_EST, ConvKind::Create, g2, 20_387, None, None).is_empty());
    let _ = conv(&r, CONVO_EST, ConvKind::Create, g2, 20_387, Some(pl), None);
    let f1 = line(CONVO_EST, g2, 20_387, 52_593);
    let f2 = line(CONVO_EST, g2, 20_387, 52_593);
    assert_eq!((emotes(&f1), emotes(&f2), f2.len()), (vec![11], vec![], 1));
    assert!(has_wp(&line(CONVO_EST, g2, 20_387, 52_595), 15_910_640));
    let _ = line(CONVO_EST, g2, 20_387, 0);
    assert!(get_st(g2).is_none());
}

#[test]
fn eversong_partygoers_and_hinterlands_sharpbeak_parity() {
    let r = ek_reg();
    seed_rng(77);
    let pather = c_snap(59_666, 81_053, Position::ZERO);
    let mut pc = CCtx::new(pather.clone());
    fire_c(&r, "npc_partygoer_pather", CH::JustAppeared, &mut pc);
    assert!((0..4).any(|_| has_wp(
        &tick_c(&r, "npc_partygoer_pather", &pather, 15_000),
        4_755_520
    )));
    for _ in 0..33 {
        fire_c(&r, "npc_partygoer_pather", CH::WaypointReached, &mut pc);
    }
    assert_eq!(get_st(pather.guid).expect("st").u32_slots[0], 4_755_520);
    let _ = clean(pather.guid);

    let pg = c_snap(59_665, 81_054, Position::new(0.0, 0.0, 0.0, 1.25));
    let mut pgc = CCtx::new(pg.clone());
    fire_c(&r, "npc_partygoer", CH::JustAppeared, &mut pgc);
    pgc.actor = Some(go_snap(180_771, 81_055, Position::xyz(5.0, 0.0, 0.0)));
    fire_c(&r, "npc_partygoer", CH::MoveInLineOfSight, &mut pgc);
    assert!((0..150).any(|_| spells(&tick_c(&r, "npc_partygoer", &pg, 20_000)).contains(&26_295)));
    let _ = clean(pg.guid);

    for (entry, pt) in [(43_161, 12), (51_125, 20)] {
        let sb = c_snap(entry, 81_060 + i64::from(entry), Position::ZERO);
        let mut sc = CCtx::new(sb.clone());
        sc.apply = false;
        fire_c(&r, "npc_sharpbeak", CH::PassengerBoarded, &mut sc);
        assert!(sc.actions.is_empty());
        sc.apply = true;
        fire_c(&r, "npc_sharpbeak", CH::PassengerBoarded, &mut sc);
        assert!(has_mv(&sc.actions, pt));
        sc.actions.clear();
        (sc.movement_type, sc.movement_point_id) = (16, pt + 1);
        fire_c(&r, "npc_sharpbeak", CH::MovementInform, &mut sc);
        assert!(sc.actions.is_empty());
        sc.movement_point_id = pt;
        fire_c(&r, "npc_sharpbeak", CH::MovementInform, &mut sc);
        assert_eq!(spells(&sc.actions), vec![50_630]);
        let _ = clean(sb.guid);
    }
}

#[test]
fn isle_of_queldanas_thalorien_parity() {
    const T: &str = "npc_thalorien_dawnseeker";
    let r = ek_reg();
    let rem = c_snap(37_552, 81_070, Position::ZERO);
    let (pl, th) = (
        p_snap(81_071, Position::ZERO),
        c_snap(37_205, 81_072, Position::ZERO),
    );
    let (mor, zom) = (
        c_snap(37_542, 81_073, Position::ZERO),
        c_snap(37_538, 81_074, Position::ZERO),
    );
    let mut tc = CCtx::new(rem.clone());
    (tc.actor, tc.menu_id) = (Some(pl), 999);
    fire_c(&r, T, CH::GossipSelect, &mut tc);
    assert!(tc.actions.is_empty());
    tc.menu_id = 10_908;
    fire_c(&r, T, CH::GossipSelect, &mut tc);
    assert!(has_sum(&tc.actions, 37_205));
    for s in [th.clone(), mor.clone(), zom.clone()] {
        tc.actions.clear();
        let is_mor = s.entry == 37_542;
        tc.actor = Some(s);
        fire_c(&r, T, CH::JustSummoned, &mut tc);
        if is_mor {
            assert_eq!(spells(&tc.actions), vec![50_689]);
        }
    }
    assert_eq!(talks(&tick_c(&r, T, &rem, 3_000)), vec![(th.guid, 0)]);
    for ms in [
        5_000, 6_000, 7_000, 4_000, 3_000, 2_000, 4_000, 6_000, 3_000, 6_000, 7_000, 3_000,
    ] {
        let _ = tick_c(&r, T, &rem, ms);
    }
    tc.actor = Some(zom);
    fire_c(&r, T, CH::SummonedCreatureDespawn, &mut tc);
    assert_eq!(talks(&tick_c(&r, T, &rem, 1_000)), vec![(mor.guid, 2)]);
    let _ = tick_c(&r, T, &rem, 3_000);
    tc.actor = Some(mor);
    fire_c(&r, T, CH::SummonedCreatureDespawn, &mut tc);
    assert_eq!(spells(&tick_c(&r, T, &rem, 2_000)), vec![70_265]);
    assert_eq!(talks(&tick_c(&r, T, &rem, 5_000)), vec![(th.guid, 7)]);
    assert_eq!(spells(&tick_c(&r, T, &rem, 7_000)), vec![27_123]);
    assert_eq!(talks(&tick_c(&r, T, &rem, 5_000)), vec![(th.guid, 9)]);
    let g = NPCFlags1::GOSSIP.bits();
    assert!(
        tick_c(&r, T, &rem, 6_000)
            .iter()
            .any(|x| matches!(x, Act::SetNpcFlags { flags, .. } if *flags == g))
    );
    let _ = clean(rem.guid);
}

#[test]
fn redridge_mountains_all_four_scripts_parity() {
    const K: &str = "npc_dumpy_and_keeshan";
    const A: &str = "npc_bridge_worker_alex";
    const C: &str = "npc_redridge_citizen";
    let r = ek_reg();
    let pl = p_snap(81_080, Position::ZERO);
    let mut earl = c_snap(43_248, 81_081, Position::xyz(2.0, 0.0, 0.0));
    let mut kee = c_snap(43_184, 81_082, Position::ZERO);
    let mut dt = CCtx::new(earl.clone());
    (dt.damage, dt.actor) = (300, Some(pl));
    fire_c(&r, "npc_big_earl", CH::DamageTaken, &mut dt);
    assert_eq!(dt.damage, 300);
    dt.actor = Some(kee.clone());
    fire_c(&r, "npc_big_earl", CH::DamageTaken, &mut dt);
    assert_eq!(dt.damage, 0);

    let mut kc = CCtx::new(kee.clone());
    fire_c(&r, K, CH::Reset, &mut kc);
    (kc.diff_ms, kc.actor) = (1_000, Some(earl.clone()));
    fire_c(&r, K, CH::UpdateAi, &mut kc);
    assert!(kc.actions.is_empty());
    earl.active_aura_spell_ids.push(80_815);
    kee.active_aura_spell_ids.push(80_815);
    let mut kc2 = CCtx::new(kee.clone());
    (kc2.diff_ms, kc2.actor) = (1_000, Some(earl));
    fire_c(&r, K, CH::UpdateAi, &mut kc2);
    assert!(matches!(kc2.actions.as_slice(), [Act::StartAttack { .. }]));
    let _ = clean(kee.guid);

    seed_rng(42);
    let mut alex = c_snap(653, 81_083, Position::ZERO);
    let oslow = c_snap(341, 81_084, Position::xyz(3.0, 0.0, 0.0));
    let mut ac = CCtx::new(alex.clone());
    fire_c(&r, A, CH::Reset, &mut ac);
    ac.actor = Some(oslow.clone());
    fire_c(&r, A, CH::MoveInLineOfSight, &mut ac);
    alex.in_combat = true;
    assert!(tick_c(&r, A, &alex, 55_000).is_empty());
    alex.in_combat = false;
    let t = talks(&tick_c(&r, A, &alex, 1));
    assert!(t.contains(&(oslow.guid, 0)) && t.iter().any(|&(s, _)| s == alex.guid));
    let _ = clean(alex.guid);

    let mut cit = c_snap(43_222, 81_086, Position::ZERO);
    let mut cc = CCtx::new(cit.clone());
    fire_c(&r, C, CH::Reset, &mut cc);
    assert!(tick_c(&r, C, &cit, 30_000).is_empty());
    cit.active_aura_spell_ids = vec![80_815];
    fire_c(&r, C, CH::Reset, &mut cc);
    let _ = tick_c(&r, C, &cit, 2_000);
    assert_eq!(emotes(&tick_c(&r, C, &cit, 20_000)).len(), 1);
    cit.active_aura_spell_ids = vec![82_099];
    fire_c(&r, C, CH::Reset, &mut cc);
    let _ = tick_c(&r, C, &cit, 2_000);
    assert!((0..1_000).any(|_| has_mv(&tick_c(&r, C, &cit, 60_000), 8)));
    let _ = clean(cit.guid);
}

#[test]
fn undercity_sylvanas_and_highborne_lamenter_parity() {
    const S: &str = "npc_lady_sylvanas_windrunner";
    const L: &str = "npc_highborne_lamenter";
    let r = ek_reg();
    let mut sylv = c_snap(10_181, 81_090, Position::xyz(1288.0, 311.0, -57.0));
    let pl = p_snap(81_091, Position::xyz(1288.0, 325.0, -57.0));
    let sun = c_snap(16_287, 81_092, Position::xyz(1290.0, 312.0, -57.0));
    let mut sc = CCtx::new(sylv.clone());
    sc.actor = Some(pl.clone());
    fire_c(&r, S, CH::JustEngagedWith, &mut sc);
    assert!(matches!(
        sc.actions.as_slice(),
        [Act::PlaySound {
            sound_id: 5_886,
            ..
        }]
    ));
    sylv.in_combat = true;
    let mut c30 = CCtx::new(sylv.clone());
    (c30.actor, c30.diff_ms) = (Some(pl.clone()), 30_000);
    fire_c(&r, S, CH::UpdateAi, &mut c30);
    let sp = spells(&c30.actions);
    assert!(
        [20_672, 29_211, 59_713, 59_712]
            .iter()
            .all(|s| sp.contains(s))
    );

    sylv.in_combat = false;
    let mut qr = CCtx::new(sylv.clone());
    (qr.actor, qr.quest_id) = (Some(pl.clone()), 999);
    fire_c(&r, S, CH::QuestReward, &mut qr);
    assert!(qr.actions.is_empty());
    qr.actor = Some(sun.clone());
    fire_c(&r, S, CH::MoveInLineOfSight, &mut qr);
    (qr.actor, qr.quest_id) = (Some(pl), 9_180);
    fire_c(&r, S, CH::QuestReward, &mut qr);
    let lam_count = qr
        .actions
        .iter()
        .filter(|x| matches!(x, Act::SummonCreature { entry: 21_628, .. }))
        .count();
    assert_eq!(lam_count, 4);
    sylv.active_aura_spell_ids.push(36_568);
    assert!(has_sum(&tick_c(&r, S, &sylv, 2_000), 21_641));
    let mut js = CCtx::new(sylv.clone());
    js.actor = Some(c_snap(21_641, 81_093, sylv.position));
    fire_c(&r, S, CH::JustSummoned, &mut js);
    js.actions.clear();
    js.actor = Some(c_snap(21_641, 81_094, sylv.position));
    fire_c(&r, S, CH::JustSummoned, &mut js);
    assert_eq!(spells(&js.actions), vec![37_099]);
    assert!(talks(&tick_c(&r, S, &sylv, 8_000)).contains(&(sun.guid, 0)));
    sylv.active_aura_spell_ids.clear();
    let end = tick_c(&r, S, &sylv, 2_000);
    assert_eq!(
        (talks(&end), emotes(&end)),
        (vec![(sylv.guid, 1), (sylv.guid, 0)], vec![16])
    );
    let _ = clean(sylv.guid);

    let lam = c_snap(21_628, 81_095, Position::new(1285.41, 312.47, -61.0, 0.51));
    assert!(tick_c(&r, L, &lam, 9_999).is_empty());
    assert!(has_mv(&tick_c(&r, L, &lam, 1), 0));
    assert!(tick_c(&r, L, &lam, 7_499).is_empty());
    assert_eq!(spells(&tick_c(&r, L, &lam, 1)), vec![37_090]);
    let _ = clean(lam.guid);
}
