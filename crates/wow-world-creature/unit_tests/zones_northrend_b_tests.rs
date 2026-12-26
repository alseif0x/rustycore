// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `20` non-spell Northrend
//! Shard D (`northrend_b`) World Scripts across `zone_icecrown.cpp` (`5`),
//! `zone_sholazar_basin.cpp` (`3`), `zone_storm_peaks.cpp` (`7`), and
//! `zone_zuldrak.cpp` (`5`).

use std::collections::HashSet;

use wow_constants::unit::{NPCFlags1, UnitFlags};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state,
    get_world_script_state_like_cpp as get_state,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp, WorldScriptUnitSnapLikeCpp,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_NORTHREND_B, register_northrend_b};

fn reg() -> WorldScriptRegistryLikeCpp {
    let mut r = WorldScriptRegistryLikeCpp::new();
    register_northrend_b(&mut r);
    r
}
fn pl_snap(low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let mut s =
        WorldScriptUnitSnapLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 571);
    (s.position, s.health, s.max_health) = (pos, 1_000, 1_000);
    s
}
fn cr_snap(entry: u32, low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let g = ObjectGuid::create_creature_like_cpp(1, 571, entry, low);
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(g, 571);
    (s.entry, s.position, s.health, s.max_health) = (entry, pos, 1_000, 1_000);
    s
}
fn go_snap(entry: u32, low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let g = ObjectGuid::create_gameobject_like_cpp(1, 571, entry, low);
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(g, 571);
    (s.entry, s.position) = (entry, pos);
    s
}
macro_rules! act_collect {
    ($fn:ident -> $ret:ty; $pat:pat => $val:expr) => {
        fn $fn(acts: &[Act]) -> Vec<$ret> {
            acts.iter()
                .filter_map(|a| match a {
                    $pat => Some($val),
                    _ => None,
                })
                .collect()
        }
    };
}

macro_rules! act_pred {
    ($fn:ident($($arg:ident: $ty:ty),*); $pat:pat if $guard:expr) => {
        fn $fn(acts: &[Act], $($arg: $ty),*) -> bool {
            acts.iter().any(|a| matches!(a, $pat if $guard))
        }
    };
}

act_collect!(spells -> u32; Act::CastSpell { spell_id, .. } => *spell_id);
act_collect!(summoned -> u32; Act::SummonCreature { entry, .. } => *entry);
act_collect!(spawned_gos -> u32; Act::SpawnGameObject { entry, .. } => *entry);
act_collect!(talks -> (ObjectGuid, u8); Act::Talk { speaker, text_id, .. } => (*speaker, *text_id));
act_pred!(has_note(tag: &str, needle: &str); Act::CustomNote { tag: t, detail } if *t == tag && detail.contains(needle));
act_pred!(has_faction(id: u32); Act::SetFaction { faction_id, .. } if *faction_id == id);
act_pred!(has_quest(p: ObjectGuid, q: u32); Act::AreaExploredOrEventHappens { player, quest_id } if *player == p && *quest_id == q);
act_pred!(has_fail(p: ObjectGuid, q: u32); Act::FailQuest { player, quest_id } if *player == p && *quest_id == q);
act_pred!(has_credit(entry: u32); Act::KillCredit { creature_entry, .. } if *creature_entry == entry);
act_pred!(has_wp(path: u32); Act::StartWaypoint { path_id, .. } if *path_id == path);
act_pred!(has_evade(g: ObjectGuid); Act::EnterEvadeMode { target } if *target == g);
act_pred!(has_despawn(ms: u32); Act::DespawnSelf { delay_ms } if *delay_ms == ms);
act_pred!(has_emote(id: u32); Act::Emote { emote_id, .. } if *emote_id == id);
act_pred!(has_pt(id: u32); Act::MovePoint { point_id, .. } if *point_id == id);
act_pred!(has_uflag(mask: u32); Act::SetUnitFlags { flags, .. } if *flags == mask);
act_pred!(has_nflag(mask: u32); Act::SetNpcFlags { flags, .. } if *flags == mask);
fn hook(r: &WorldScriptRegistryLikeCpp, name: &str, h: CH, ctx: &mut Ctx) {
    assert!(r.dispatch_creature_hook(name, h, ctx));
}
fn tick(r: &WorldScriptRegistryLikeCpp, name: &str, ctx: &mut Ctx, ms: u32) {
    (ctx.actions, ctx.diff_ms) = (Vec::new(), ms);
    hook(r, name, CH::UpdateAi, ctx);
}

#[test]
fn northrend_b_registers_exact_twenty_names_categories_and_no_duplicates() {
    let expected = [
        "npc_argent_valiant",
        "npc_guardian_pavilion",
        "npc_tournament_training_dummy",
        "npc_blessed_banner",
        "npc_frostbrood_skytalon",
        "npc_engineer_helice",
        "npc_jungle_punch_target",
        "npc_haiphoon",
        "npc_brunnhildar_prisoner",
        "npc_freed_protodrake",
        "npc_icefang",
        "npc_hyldsmeet_protodrake",
        "npc_brann_bronzebeard_keystone",
        "npc_wild_wyrm",
        "npc_king_jokkum_vehicle",
        "npc_released_offspring_harkoa",
        "npc_crusade_recruit",
        "npc_alchemist_finklestein",
        "go_finklesteins_cauldron",
        "npc_storm_cloud",
    ];
    assert_eq!(SCRIPT_NAMES_NORTHREND_B.len(), 20);
    assert_eq!(SCRIPT_NAMES_NORTHREND_B, expected.as_slice());
    let unique: HashSet<&str> = SCRIPT_NAMES_NORTHREND_B.iter().copied().collect();
    assert_eq!(unique.len(), 20);

    let r = reg();
    let c = r.counts();
    assert_eq!((c.creatures, c.gameobjects, c.total()), (19, 1, 20));
    assert!(r.has_gameobject_script("go_finklesteins_cauldron"));
    for &name in &expected {
        if name != "go_finklesteins_cauldron" {
            assert!(r.has_creature_script(name), "missing creature {name}");
        }
    }
}

#[test]
fn icecrown_argent_valiant_and_guardian_pavilion() {
    let r = reg();
    let pos = Position::new(8_590.0, 960.0, 547.5, 0.0);
    let mut val = cr_snap(33_448, 95_001, pos);
    let pl = pl_snap(95_002, pos);
    let s = "npc_argent_valiant";
    let mut vc = Ctx::new(val.clone());
    hook(&r, s, CH::JustAppeared, &mut vc);
    assert!(has_faction(&vc.actions, 35) && has_pt(&vc.actions, 0));

    // Wrong motion type ignored; POINT switches to FACTION_MONSTER (14); lethal player hit yields credit.
    (vc.actions, vc.movement_type) = (Vec::new(), 2);
    hook(&r, s, CH::MovementInform, &mut vc);
    assert!(vc.actions.is_empty());
    vc.movement_type = 8;
    hook(&r, s, CH::MovementInform, &mut vc);
    assert!(has_faction(&vc.actions, 14));
    val.in_combat = true;
    (vc.creature, vc.actor) = (val.clone(), Some(pl));
    tick(&r, s, &mut vc, 7_000);
    assert_eq!(spells(&vc.actions), vec![63_010]);
    tick(&r, s, &mut vc, 3_000);
    assert_eq!(spells(&vc.actions), vec![65_147]);
    (vc.actions, vc.damage) = (Vec::new(), 1_000);
    hook(&r, s, CH::DamageTaken, &mut vc);
    assert_eq!(vc.damage, 1_000);
    vc.damage = 1_001;
    hook(&r, s, CH::DamageTaken, &mut vc);
    assert_eq!((vc.damage, spells(&vc.actions)), (0, vec![63_049]));
    assert!(has_faction(&vc.actions, 35) && has_despawn(&vc.actions, 5_000));
    assert!(has_evade(&vc.actions, val.guid));
    let _ = cleanup_state(val.guid);

    // Guardian Pavilion: behind <=5m & hostile casts opposite trespasser; front/aura/wrong area ignored.
    let g_name = "npc_guardian_pavilion";
    let mut guard = cr_snap(33_642, 95_003, Position::new(100.0, 100.0, 0.0, 0.0));
    guard.area_id = 4_676;
    let mut ally = pl_snap(95_004, Position::xyz(97.0, 100.0, 0.0));
    let mut front = pl_snap(95_005, Position::xyz(103.0, 100.0, 0.0));
    let mut gc = Ctx::new(guard);
    gc.actor = Some(front.clone());
    hook(&r, g_name, CH::MoveInLineOfSight, &mut gc);
    assert!(gc.actions.is_empty());
    gc.actor = Some(ally.clone());
    hook(&r, g_name, CH::MoveInLineOfSight, &mut gc);
    assert_eq!(spells(&gc.actions), vec![63_987]);
    ally.active_aura_spell_ids.push(63_987);
    (gc.actions, gc.actor) = (Vec::new(), Some(ally));
    hook(&r, g_name, CH::MoveInLineOfSight, &mut gc);
    assert!(gc.actions.is_empty());
    front.position = Position::xyz(98.0, 100.0, 0.0);
    front.team_is_horde = true;
    (gc.creature.area_id, gc.actor) = (4_677, Some(front));
    hook(&r, g_name, CH::MoveInLineOfSight, &mut gc);
    assert_eq!(spells(&gc.actions), vec![63_986]);
}

#[test]
fn icecrown_tournament_dummy_and_frostbrood_skytalon() {
    let (r, s) = (reg(), "npc_tournament_training_dummy");
    let pos = Position::xyz(8_550.0, 950.0, 547.0);
    let mut pl = pl_snap(95_010, pos);
    pl.vehicle_guid = Some(ObjectGuid::create_vehicle_like_cpp(1, 571, 33_796, 95_011));

    // Melee dummy: Thrust credits + counterattacks mount; DamageTaken zeroes & evades at 10s.
    let mut melee = cr_snap(33_229, 95_012, pos);
    let mut mc = Ctx::new(melee.clone());
    hook(&r, s, CH::Reset, &mut mc);
    assert!(has_uflag(&mc.actions, UnitFlags::STUNNED.bits()));
    (mc.actions, mc.actor, mc.spell_id) = (Vec::new(), Some(pl.clone()), 62_544);
    hook(&r, s, CH::SpellHit, &mut mc);
    assert_eq!(spells(&mc.actions), vec![62_672, 62_709]);
    (mc.actions, mc.damage) = (Vec::new(), 500);
    hook(&r, s, CH::DamageTaken, &mut mc);
    melee.in_combat = true;
    mc.creature = melee.clone();
    tick(&r, s, &mut mc, 10_000);
    assert!(mc.damage == 0 && has_evade(&mc.actions, melee.guid));

    // Charge & Ranged dummies: defend recast, negative pre-vulnerable guard, then credit.
    let chg = cr_snap(33_272, 95_013, pos);
    let mut cc = Ctx::new(chg.clone());
    hook(&r, s, CH::Reset, &mut cc);
    tick(&r, s, &mut cc, 5_000);
    assert_eq!(spells(&cc.actions), vec![64_100]);
    (cc.actions, cc.actor, cc.spell_id) = (Vec::new(), Some(pl.clone()), 62_874);
    hook(&r, s, CH::SpellHit, &mut cc);
    assert!(cc.actions.is_empty());
    cc.spell_id = 62_626;
    hook(&r, s, CH::SpellHit, &mut cc);
    cc.spell_id = 62_874;
    hook(&r, s, CH::SpellHit, &mut cc);
    assert_eq!(spells(&cc.actions), vec![62_658]);

    let mut rng_d = cr_snap(33_243, 95_014, pos);
    let mut rc = Ctx::new(rng_d.clone());
    hook(&r, s, CH::Reset, &mut rc);
    for _ in 0..3 {
        tick(&r, s, &mut rc, 5_000);
        assert_eq!(spells(&rc.actions), vec![62_719]);
        rng_d.active_aura_spell_ids = vec![62_719];
        rc.creature = rng_d.clone();
    }
    tick(&r, s, &mut rc, 5_000);
    assert!(rc.actions.is_empty());
    rng_d.active_aura_spell_ids.clear();
    (rc.creature, rc.actor, rc.spell_id) = (rng_d.clone(), Some(pl), 62_626);
    hook(&r, s, CH::SpellHit, &mut rc);
    assert!(rc.actions.is_empty());
    hook(&r, s, CH::SpellHit, &mut rc);
    assert_eq!(spells(&rc.actions), vec![62_673]);

    // Frostbrood Skytalon: summon move -> Grab -> Explosion/Ride -> fly away +40z.
    let sky_s = "npc_frostbrood_skytalon";
    let sky = cr_snap(31_702, 95_015, pos);
    let decoy = cr_snap(31_685, 95_016, Position::xyz(8_560.0, 950.0, 547.0));
    let mut sc = Ctx::new(sky.clone());
    sc.actor = Some(decoy);
    hook(&r, sky_s, CH::IsSummonedBy, &mut sc);
    assert!(has_pt(&sc.actions, 1));
    (sc.actions, sc.movement_type, sc.movement_point_id) = (Vec::new(), 8, 1);
    hook(&r, sky_s, CH::MovementInform, &mut sc);
    assert_eq!(spells(&sc.actions), vec![59_318]);
    (sc.actions, sc.spell_id) = (Vec::new(), 59_335);
    hook(&r, sky_s, CH::SpellHit, &mut sc);
    assert_eq!(spells(&sc.actions), vec![54_690]);
    (sc.actions, sc.spell_id) = (Vec::new(), 59_319);
    hook(&r, sky_s, CH::SpellHit, &mut sc);
    assert_eq!(spells(&sc.actions), vec![59_375]);
    tick(&r, sky_s, &mut sc, 100);
    assert!(sc.actions.iter().any(|a| matches!(
        a, Act::MovePoint { point_id: 2, destination, .. } if (destination.z - 587.0).abs() < 1e-3
    )));
    for g in [melee.guid, chg.guid, rng_d.guid, sky.guid] {
        let _ = cleanup_state(g);
    }
}

#[test]
fn icecrown_blessed_banner_full_battle_and_death_failure() {
    let (r, s) = (reg(), "npc_blessed_banner");
    let pos = Position::xyz(6_425.0, 422.0, 509.0);
    let (banner, lk, df) = (
        cr_snap(30_891, 95_020, pos),
        cr_snap(31_013, 95_021, pos),
        cr_snap(31_003, 95_022, pos),
    );
    let mut bc = Ctx::new(banner.clone());
    hook(&r, s, CH::Reset, &mut bc);
    assert!(spells(&bc.actions) == vec![58_113] && talks(&bc.actions) == vec![(banner.guid, 0)]);
    (bc.actions, bc.actor) = (Vec::new(), Some(lk.clone()));
    hook(&r, s, CH::MoveInLineOfSight, &mut bc);
    tick(&r, s, &mut bc, 3_000);
    assert_eq!(summoned(&bc.actions).len(), 7);

    let mut allies = vec![df.clone()];
    for i in 0..3 {
        allies.push(cr_snap(30_919, 95_023 + i, pos));
        allies.push(cr_snap(30_900, 95_026 + i, pos));
    }
    for ally in allies {
        (bc.actions, bc.actor) = (Vec::new(), Some(ally));
        hook(&r, s, CH::JustSummoned, &mut bc);
        assert!(has_pt(&bc.actions, 0));
    }
    tick(&r, s, &mut bc, 15_000);
    assert_eq!(talks(&bc.actions), vec![(df.guid, 0)]);
    tick(&r, s, &mut bc, 5_000);
    assert!(talks(&bc.actions) == vec![(df.guid, 1)]);
    assert!(has_note(&bc.actions, "set_facing", "6.215"));
    tick(&r, s, &mut bc, 5_000);
    tick(&r, s, &mut bc, 5_000);
    assert_eq!(talks(&bc.actions), vec![(lk.guid, 0), (df.guid, 2)]);
    tick(&r, s, &mut bc, 1_000);
    assert_eq!(summoned(&bc.actions).len(), 3);
    let mut saw_mason_data = false;
    for _ in 0..7 {
        tick(&r, s, &mut bc, 20_000);
        saw_mason_data |= bc.actions.iter().any(|a| {
            matches!(
                a,
                Act::SetData {
                    id: 1,
                    value: 1,
                    ..
                }
            )
        });
        assert_eq!(summoned(&bc.actions).len(), 3);
    }
    assert!(saw_mason_data);
    tick(&r, s, &mut bc, 20_000);
    assert!(talks(&bc.actions) == vec![(lk.guid, 3)] && summoned(&bc.actions).contains(&30_989));
    (bc.actions, bc.actor) = (Vec::new(), Some(cr_snap(30_989, 95_030, pos)));
    hook(&r, s, CH::JustSummoned, &mut bc);
    hook(&r, s, CH::SummonedCreatureDies, &mut bc);
    tick(&r, s, &mut bc, 100);
    assert!(spells(&bc.actions) == vec![58_084] && talks(&bc.actions) == vec![(df.guid, 3)]);
    tick(&r, s, &mut bc, 10_000);
    assert!(has_despawn(&bc.actions, 0) && get_state(banner.guid).is_none());

    // Negative: JustDied despawns summons + self without casting victory spell.
    let mut b2 = Ctx::new(cr_snap(30_891, 95_031, pos));
    hook(&r, s, CH::Reset, &mut b2);
    b2.actor = Some(df);
    hook(&r, s, CH::JustSummoned, &mut b2);
    b2.actions.clear();
    hook(&r, s, CH::JustDied, &mut b2);
    assert!(spells(&b2.actions).is_empty() && has_despawn(&b2.actions, 0));
}

#[test]
fn sholazar_helice_jungle_punch_and_haiphoon() {
    let r = reg();
    let pos = Position::xyz(5_500.0, 5_000.0, -70.0);
    let mut pl = pl_snap(95_040, pos);

    // Engineer Helice: negative guards, full escort, and death-fail.
    let (h_s, hel) = ("npc_engineer_helice", cr_snap(28_787, 95_041, pos));
    let mut hc = Ctx::new(hel.clone());
    (hc.actor, hc.quest_id, hc.movement_point_id) = (Some(pl.clone()), 99_999, 1);
    for h in [CH::QuestAccept, CH::WaypointReached, CH::JustDied] {
        hook(&r, h_s, h, &mut hc);
    }
    assert!(hc.actions.is_empty());
    hc.quest_id = 12_688;
    hook(&r, h_s, CH::QuestAccept, &mut hc);
    assert!(has_faction(&hc.actions, 113) && has_wp(&hc.actions, 230_298));
    for (wp, sp) in [(1u32, 52_369u32), (8, 52_371)] {
        (hc.actions, hc.movement_point_id) = (Vec::new(), wp);
        hook(&r, h_s, CH::WaypointReached, &mut hc);
        assert_eq!(spells(&hc.actions), vec![sp]);
    }
    (hc.actions, hc.movement_point_id) = (Vec::new(), 13);
    hook(&r, h_s, CH::WaypointReached, &mut hc);
    assert!(has_quest(&hc.actions, pl.guid, 12_688) && talks(&hc.actions) == vec![(hel.guid, 6)]);
    hc.actions.clear();
    hook(&r, h_s, CH::QuestAccept, &mut hc);
    hc.actions.clear();
    hook(&r, h_s, CH::JustDied, &mut hc);
    assert!(has_fail(&hc.actions, pl.guid, 12_688));

    // Jungle Punch Target: Taste Test strict `<` timer + duplicate block + CW 6-phase event.
    let (j_s, hemet) = ("npc_jungle_punch_target", cr_snap(27_986, 95_042, pos));
    let orphan = cr_snap(33_532, 95_043, pos);
    let mut jc = Ctx::new(hemet.clone());
    hook(&r, j_s, CH::Reset, &mut jc);
    (jc.actor, jc.spell_id) = (Some(pl.clone()), 51_962);
    hook(&r, j_s, CH::SpellHit, &mut jc);
    assert!(jc.actions.is_empty());
    pl.active_quest_ids = vec![12_645, 13_957];
    jc.actor = Some(pl.clone());
    hook(&r, j_s, CH::SpellHit, &mut jc);
    assert!(has_credit(&jc.actions, 27_986));
    jc.actions.clear();
    hook(&r, j_s, CH::SpellHit, &mut jc);
    assert!(jc.actions.is_empty());
    tick(&r, j_s, &mut jc, 3_500);
    assert!(jc.actions.is_empty());
    tick(&r, j_s, &mut jc, 1);
    assert_eq!(talks(&jc.actions), vec![(hemet.guid, 0)]);

    pl.active_aura_spell_ids.push(58_818);
    let wrong_orphan = ObjectGuid::create_creature_like_cpp(1, 571, 33_533, 95_044);
    (jc.actor, jc.data_guid) = (Some(pl.clone()), wrong_orphan);
    hook(&r, j_s, CH::MoveInLineOfSight, &mut jc);
    tick(&r, j_s, &mut jc, 100);
    assert!(jc.actions.is_empty());
    jc.data_guid = orphan.guid;
    hook(&r, j_s, CH::MoveInLineOfSight, &mut jc);
    let mut cw = Vec::new();
    for ms in [0, 5_000, 5_000, 5_000, 5_000, 5_000] {
        tick(&r, j_s, &mut jc, ms);
        cw.extend(jc.actions.clone());
    }
    assert!(has_quest(&cw, pl.guid, 13_957));
    assert!(
        cw.iter()
            .any(|a| matches!(a, Act::MoveFollow { target, .. } if *target == orphan.guid))
    );

    // Haiphoon: self-target & unowned ignored; player-owned swaps air/water entries.
    let mut haip = cr_snap(28_999, 95_045, pos);
    let foe = cr_snap(28_980, 95_046, pos);
    let mut hp = Ctx::new(haip.clone());
    (hp.actor, hp.spell_id) = (Some(haip.clone()), 52_862);
    hook(&r, "npc_haiphoon", CH::SpellHitTarget, &mut hp);
    hp.actor = Some(foe);
    hook(&r, "npc_haiphoon", CH::SpellHitTarget, &mut hp);
    assert!(hp.actions.is_empty());
    haip.owner_guid = Some(pl.guid);
    hp.creature = haip.clone();
    hook(&r, "npc_haiphoon", CH::SpellHitTarget, &mut hp);
    assert!(has_note(&hp.actions, "update_entry", "28985"));
    (hp.actions, hp.spell_id) = (Vec::new(), 52_864);
    hook(&r, "npc_haiphoon", CH::SpellHitTarget, &mut hp);
    assert!(has_note(&hp.actions, "update_entry", "28999"));
    for g in [hel.guid, hemet.guid, haip.guid] {
        let _ = cleanup_state(g);
    }
}

#[test]
fn storm_peaks_prisoner_freed_drake_icefang_and_hyldsmeet() {
    let r = reg();
    let pos = Position::xyz(7_000.0, -1_500.0, 900.0);
    let pl = pl_snap(95_050, pos);
    let (d_s, p_s) = ("npc_freed_protodrake", "npc_brunnhildar_prisoner");
    let drake = cr_snap(29_709, 95_051, pos);
    let mut pris = cr_snap(29_639, 95_052, pos);

    // Freed Protodrake: reset polls outside 4437; boarding seats 0..3 fills vehicle.
    let mut dc = Ctx::new(drake.clone());
    hook(&r, d_s, CH::Reset, &mut dc);
    tick(&r, d_s, &mut dc, 5_000);
    assert!(dc.actions.is_empty());
    let (p2, p3) = (cr_snap(29_639, 95_053, pos), cr_snap(29_639, 95_054, pos));
    for (seat, snap) in [(0i8, &pl), (1, &pris), (2, &p2), (3, &p3)] {
        (dc.actor, dc.seat_id, dc.apply) = (Some(snap.clone()), seat, true);
        hook(&r, d_s, CH::PassengerBoarded, &mut dc);
    }

    // Brunnhildar Prisoner: full drake blocked; once a seat opens, Ice Lance frees & mounts.
    let mut pc = Ctx::new(pris.clone());
    hook(&r, p_s, CH::Reset, &mut pc);
    assert_eq!(spells(&pc.actions), vec![54_894]);
    (pc.actions, pc.actor, pc.spell_id) = (Vec::new(), Some(drake.clone()), 55_046);
    hook(&r, p_s, CH::SpellHit, &mut pc);
    assert!(pc.actions.is_empty());
    (dc.actor, dc.seat_id, dc.apply) = (Some(p3), 3, false);
    hook(&r, d_s, CH::PassengerBoarded, &mut dc);
    hook(&r, p_s, CH::SpellHit, &mut pc);
    assert_eq!(spells(&pc.actions), vec![55_048, 55_074, 55_047]);
    pris.vehicle_guid = Some(drake.guid);
    pc.creature = pris.clone();
    tick(&r, p_s, &mut pc, 100);
    assert!(pc.actions.is_empty());
    pc.creature.vehicle_guid = None;
    tick(&r, p_s, &mut pc, 100);
    assert!(has_despawn(&pc.actions, 0));

    // Freed Protodrake enters 4437 -> path -> wp 15 -> 2s credits + exit vehicle.
    dc.creature.area_id = 4_437;
    tick(&r, d_s, &mut dc, 5_000);
    assert!(talks(&dc.actions) == vec![(drake.guid, 0)] && has_wp(&dc.actions, 29_709 << 3));
    (dc.actions, dc.movement_type, dc.movement_point_id) = (Vec::new(), 2, 15);
    hook(&r, d_s, CH::MovementInform, &mut dc);
    tick(&r, d_s, &mut dc, 2_000);
    let expected_drake = [55_144, 55_073, 55_144, 55_073, 55_143];
    assert_eq!(spells(&dc.actions), expected_drake);

    // Icefang & Hyldsmeet Protodrake.
    let ice = cr_snap(29_315, 95_055, pos);
    let mut ic = Ctx::new(ice.clone());
    (ic.actor, ic.apply) = (Some(drake.clone()), true);
    hook(&r, "npc_icefang", CH::PassengerBoarded, &mut ic);
    assert!(ic.actions.is_empty());
    ic.actor = Some(pl);
    hook(&r, "npc_icefang", CH::PassengerBoarded, &mut ic);
    assert!(has_wp(&ic.actions, 236_818));

    let (h_s, hyl, rider) = (
        "npc_hyldsmeet_protodrake",
        cr_snap(29_625, 95_056, pos),
        cr_snap(29_694, 95_057, pos),
    );
    let mut hyc = Ctx::new(hyl.clone());
    hook(&r, h_s, CH::Reset, &mut hyc);
    (hyc.actor, hyc.apply) = (Some(rider), true);
    hook(&r, h_s, CH::PassengerBoarded, &mut hyc);
    tick(&r, h_s, &mut hyc, 300_000);
    assert!(hyc.actions.is_empty());
    hyc.apply = false;
    hook(&r, h_s, CH::PassengerBoarded, &mut hyc);
    tick(&r, h_s, &mut hyc, 299_999);
    assert!(hyc.actions.is_empty());
    tick(&r, h_s, &mut hyc, 1);
    assert!(has_note(&hyc.actions, "install_all_accessories", "evade"));
    for g in [drake.guid, ice.guid, hyl.guid] {
        let _ = cleanup_state(g);
    }
}

#[test]
fn storm_peaks_brann_and_king_jokkum() {
    let r = reg();
    let pos = Position::xyz(7_860.0, -1_396.0, 1_534.0);
    let pl = pl_snap(95_060, pos);
    let (b_s, brann, voice) = (
        "npc_brann_bronzebeard_keystone",
        cr_snap(31_810, 95_061, pos),
        cr_snap(31_814, 95_062, pos),
    );
    let mut bc = Ctx::new(brann);
    bc.actor = Some(voice.clone());
    hook(&r, b_s, CH::GossipSelect, &mut bc);
    assert!(bc.actions.is_empty());
    bc.actor = Some(pl.clone());
    hook(&r, b_s, CH::GossipSelect, &mut bc);
    assert!(!bc.handled);
    tick(&r, b_s, &mut bc, 100);
    assert_eq!(summoned(&bc.actions), vec![31_814]);
    bc.actor = Some(voice);
    hook(&r, b_s, CH::JustSummoned, &mut bc);
    let mut all_b = Vec::new();
    let steps = [
        4_000, 6_000, 6_000, 6_000, 6_000, 6_000, 6_000, 6_000, 6_000, 6_000, 6_000, 10_000,
    ];
    for (idx, ms) in steps.into_iter().enumerate() {
        tick(&r, b_s, &mut bc, ms);
        if (2..=6).contains(&idx) {
            let sig = go_snap(193_590 + (idx as u32 - 2), 95_063 + idx as i64, pos);
            (bc.data_id, bc.data_guid) = (2, sig.guid);
            hook(&r, b_s, CH::SetGuidData, &mut bc);
        }
        all_b.extend(bc.actions.clone());
    }
    let expected_gos = [193_590, 193_591, 193_592, 193_593, 193_594];
    assert_eq!(spawned_gos(&all_b), expected_gos);
    assert!(has_credit(&all_b, 31_810) && has_despawn(&all_b, 0));

    // King Jokkum Vehicle: board -> wp 19 -> Veranus summon + eject; duplicate wp 19 ignored.
    let (j_s, jok) = ("npc_king_jokkum_vehicle", cr_snap(30_331, 95_071, pos));
    let mut jc = Ctx::new(jok.clone());
    hook(&r, j_s, CH::Reset, &mut jc);
    (jc.actor, jc.apply) = (Some(pl), false);
    hook(&r, j_s, CH::PassengerBoarded, &mut jc);
    assert!(jc.actions.is_empty());
    jc.apply = true;
    hook(&r, j_s, CH::PassengerBoarded, &mut jc);
    assert!(spells(&jc.actions) == vec![56_545] && has_wp(&jc.actions, 16_577_600));
    (jc.actions, jc.movement_type, jc.movement_point_id) = (Vec::new(), 2, 19);
    hook(&r, j_s, CH::MovementInform, &mut jc);
    assert_eq!(spells(&jc.actions), vec![56_650, 50_630]);
    jc.actions.clear();
    hook(&r, j_s, CH::MovementInform, &mut jc);
    assert!(jc.actions.is_empty());
    let _ = cleanup_state(jok.guid);
}

#[test]
fn storm_peaks_wild_wyrm_three_phases_and_guards() {
    let (r, s) = (reg(), "npc_wild_wyrm");
    let pos = Position::xyz(7_860.0, -1_396.0, 1_534.0);
    let mut pl = pl_snap(95_072, pos);
    let mut wyrm = cr_snap(30_275, 95_073, pos);
    let mut wc = Ctx::new(wyrm.clone());

    hook(&r, s, CH::Reset, &mut wc);
    assert!(has_note(&wc.actions, "set_creature_spells", "60533,56704"));
    (wc.actions, wc.actor, wc.spell_id) = (Vec::new(), Some(pl.clone()), 56_671);
    hook(&r, s, CH::SpellHit, &mut wc);
    assert_eq!(spells(&wc.actions), vec![32_432]);
    // Negative: second Spear while player engaged ignored; wrong seat ignored.
    wc.actions.clear();
    hook(&r, s, CH::SpellHit, &mut wc);
    assert!(wc.actions.is_empty());
    (wc.movement_type, wc.movement_point_id) = (8, 1);
    hook(&r, s, CH::MovementInform, &mut wc);
    assert_eq!(spells(&wc.actions), vec![56_672]);
    (wc.actions, wc.seat_id, wc.apply) = (Vec::new(), 1, true);
    hook(&r, s, CH::PassengerBoarded, &mut wc);
    assert!(wc.actions.is_empty());
    wc.seat_id = 0;
    hook(&r, s, CH::PassengerBoarded, &mut wc);
    assert_eq!(spells(&wc.actions), vec![56_689, 60_689]);
    tick(&r, s, &mut wc, 100);
    assert!(has_wp(&wc.actions, (30_275 * 10) << 3));

    // Phase 2 (<25% HP) + Grip Lost action + Lethal DamageTaken -> Dead phase + POINT_FALL kill.
    wyrm.health = 200;
    wc.creature = wyrm.clone();
    tick(&r, s, &mut wc, 500);
    assert!(spells(&wc.actions).contains(&60_596) && spells(&wc.actions).contains(&56_692));
    (wc.actions, wc.action_id) = (Vec::new(), 4);
    hook(&r, s, CH::DoAction, &mut wc);
    assert!(spells(&wc.actions) == vec![60_603] && has_evade(&wc.actions, wyrm.guid));
    (wc.actions, wc.damage) = (Vec::new(), 500);
    hook(&r, s, CH::DamageTaken, &mut wc);
    assert_eq!(wc.damage, 199);
    pl.is_alive = false;
    wc.actor = Some(pl);
    tick(&r, s, &mut wc, 1_000);
    assert!(!has_evade(&wc.actions, wyrm.guid) && spells(&wc.actions) == vec![56_703, 55_795]);
    (wc.actions, wc.movement_type, wc.movement_point_id) = (Vec::new(), 16, 2);
    hook(&r, s, CH::MovementInform, &mut wc);
    assert_eq!(spells(&wc.actions), vec![50_630]);
    assert!(wc.actions.iter().any(|a| matches!(a, Act::KillUnit { .. })));
    let _ = cleanup_state(wyrm.guid);
}

#[test]
fn zuldrak_harkoa_recruit_finklestein_cauldron_and_storm_cloud() {
    let r = reg();
    let pos = Position::new(5_900.0, -3_200.0, 380.0, 0.0);
    let pl = pl_snap(95_080, pos);

    // Released Offspring of Har'koa: Reset moves 25y; WAYPOINT ignored; POINT despawns.
    let o_s = "npc_released_offspring_harkoa";
    let mut oc = Ctx::new(cr_snap(28_498, 95_081, pos));
    hook(&r, o_s, CH::Reset, &mut oc);
    assert!(oc.actions.iter().any(|a| matches!(
        a, Act::MovePoint { destination, .. } if (destination.x - 5_925.0).abs() < 1e-3
    )));
    (oc.actions, oc.movement_type) = (Vec::new(), 2);
    hook(&r, o_s, CH::MovementInform, &mut oc);
    assert!(oc.actions.is_empty());
    oc.movement_type = 8;
    hook(&r, o_s, CH::MovementInform, &mut oc);
    assert!(has_despawn(&oc.actions, 0));

    // Crusade Recruit: Reset gossip+cower -> GossipSelect credit -> 100ms talk -> 3s walk+despawn.
    let (r_s, rec) = ("npc_crusade_recruit", cr_snap(28_202, 95_082, pos));
    let mut rc = Ctx::new(rec.clone());
    hook(&r, r_s, CH::Reset, &mut rc);
    assert!(has_emote(&rc.actions, 431) && has_nflag(&rc.actions, NPCFlags1::GOSSIP.bits()));
    (rc.actions, rc.actor) = (Vec::new(), Some(pl.clone()));
    hook(&r, r_s, CH::GossipSelect, &mut rc);
    assert!(!rc.handled && spells(&rc.actions) == vec![50_633]);
    tick(&r, r_s, &mut rc, 100);
    assert!(talks(&rc.actions) == vec![(rec.guid, 0)] && has_emote(&rc.actions, 0));
    tick(&r, r_s, &mut rc, 3_000);
    assert!(has_despawn(&rc.actions, 5_000));

    // Alchemist Finklestein + Cauldron GO: 6 tries (Easy x3, Med x2, Hard x1) + Pot Check.
    let (f_s, fink) = ("npc_alchemist_finklestein", cr_snap(28_205, 95_083, pos));
    let mut fc = Ctx::new(fink.clone());
    hook(&r, f_s, CH::Reset, &mut fc);
    (fc.data_id, fc.data_value) = (1, 1);
    hook(&r, f_s, CH::SetData, &mut fc);
    fc.actor = Some(pl.clone());
    hook(&r, f_s, CH::GossipSelect, &mut fc);
    assert_eq!(spells(&fc.actions), vec![51_216]);
    for expected in [51_015, 51_015, 51_015, 51_154, 51_154, 51_157] {
        tick(&r, f_s, &mut fc, 100);
        assert_eq!(spells(&fc.actions), vec![expected]);
        (fc.data_id, fc.data_value) = (1, 1);
        hook(&r, f_s, CH::SetData, &mut fc);
    }
    tick(&r, f_s, &mut fc, 100);
    assert!(spells(&fc.actions).is_empty());

    let go_g = ObjectGuid::create_gameobject_like_cpp(1, 571, 190_635, 95_084);
    let mut gc = GameObjectScriptCtxLikeCpp::new(go_g, 190_635, pos, 571);
    assert!(r.dispatch_gameobject_hook("go_finklesteins_cauldron", GH::OnGossipHello, &mut gc));
    assert!(!gc.handled && gc.actions.is_empty());
    gc.actor = Some(pl.clone());
    assert!(r.dispatch_gameobject_hook("go_finklesteins_cauldron", GH::OnGossipHello, &mut gc));
    assert!(gc.handled && spells(&gc.actions) == vec![51_046]);

    // Storm Cloud: Reset casts 55708; plain player or full vehicle ignored; Gymer grabs -> 43671+55549.
    let (c_s, gymer) = ("npc_storm_cloud", cr_snap(29_928, 95_086, pos));
    let mut sc = Ctx::new(cr_snap(29_939, 95_085, pos));
    hook(&r, c_s, CH::Reset, &mut sc);
    assert_eq!(spells(&sc.actions), vec![55_708]);
    (sc.actions, sc.actor, sc.spell_id) = (Vec::new(), Some(pl), 55_516);
    hook(&r, c_s, CH::SpellHit, &mut sc);
    assert!(sc.actions.is_empty());
    (sc.actor, sc.data_id, sc.data_value) = (Some(gymer), 1, 0);
    hook(&r, c_s, CH::SpellHit, &mut sc);
    assert!(sc.actions.is_empty());
    sc.data_value = 1;
    hook(&r, c_s, CH::SpellHit, &mut sc);
    assert_eq!(spells(&sc.actions), vec![43_671, 55_549]);
    for g in [rec.guid, fink.guid] {
        let _ = cleanup_state(g);
    }
}
