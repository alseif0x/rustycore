// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registration and behavioral unit tests for all `18` Silverpine Forest
//! Shard B (`p255-silverpine-b`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 `EasternKingdoms/zone_silverpine_forest.cpp`.

use std::collections::HashSet;

use wow_constants::unit::{Gender, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as clean, get_world_script_state_like_cpp as get_st,
    seed_world_script_rng_like_cpp as seed_rng,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp as Reg;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp as AtCtx,
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as CCtx,
    WorldScriptUnitSnapLikeCpp as Snap,
};
use crate::world_scripts::zones::{SCRIPT_NAMES_SILVERPINE_B, register_silverpine_b};

fn sp_reg() -> Reg {
    let mut r = Reg::new();
    register_silverpine_b(&mut r);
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

fn fire_c(r: &Reg, n: &str, h: CH, c: &mut CCtx) {
    assert!(r.dispatch_creature_hook(n, h, c), "{n} {h:?}");
}

fn tick_c(r: &Reg, n: &str, me: &Snap, ms: u32) -> Vec<Act> {
    let mut c = CCtx::new(me.clone());
    c.diff_ms = ms;
    fire_c(r, n, CH::UpdateAi, &mut c);
    c.actions
}

fn tick_a(r: &Reg, n: &str, me: &Snap, actor: &Snap, ms: u32) -> Vec<Act> {
    let mut c = CCtx::new(me.clone());
    (c.actor, c.diff_ms) = (Some(actor.clone()), ms);
    fire_c(r, n, CH::UpdateAi, &mut c);
    c.actions
}

fn hit_c(r: &Reg, n: &str, me: &Snap, spell_id: u32) -> Vec<Act> {
    let mut c = CCtx::new(me.clone());
    c.spell_id = spell_id;
    fire_c(r, n, CH::SpellHit, &mut c);
    c.actions
}

fn spells(a: &[Act]) -> Vec<u32> {
    a.iter()
        .filter_map(|x| match x {
            Act::CastSpell { spell_id, .. } => Some(*spell_id),
            _ => None,
        })
        .collect()
}

fn talks(a: &[Act]) -> Vec<(ObjectGuid, u8)> {
    a.iter()
        .filter_map(|x| match x {
            Act::Talk {
                speaker, text_id, ..
            } => Some((*speaker, *text_id)),
            _ => None,
        })
        .collect()
}

fn has_note(a: &[Act], tag: &str, needle: &str) -> bool {
    a.iter().any(
        |x| matches!(x, Act::CustomNote { tag: t, detail } if *t == tag && detail.contains(needle)),
    )
}

fn has_sound(a: &[Act], id: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::PlaySound { sound_id, .. } if *sound_id == id))
}
fn has_react(a: &[Act], rs: u8) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::SetReactState { react_state, .. } if *react_state == rs))
}
fn has_uflag(a: &[Act], flag: UnitFlags, add: bool) -> bool {
    let bits = flag.bits();
    a.iter().any(|x| match x {
        Act::SetUnitFlags { flags, .. } if add => (*flags & bits) == bits,
        Act::RemoveUnitFlags { flags, .. } if !add => (*flags & bits) == bits,
        _ => false,
    })
}
fn has_mv(a: &[Act], pt: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::MovePoint { point_id, .. } if *point_id == pt))
}
fn has_follow(a: &[Act]) -> bool {
    a.iter().any(|x| matches!(x, Act::MoveFollow { .. }))
}
fn has_atk(a: &[Act], v: ObjectGuid) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::StartAttack { victim, .. } if *victim == v))
}
fn has_credit(a: &[Act], e: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::KillCredit { creature_entry, .. } if *creature_entry == e))
}
fn has_disp(a: &[Act], id: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::SetDisplayId { display_id, .. } if *display_id == id))
}
fn has_despawn(a: &[Act], ms: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::DespawnSelf { delay_ms } if *delay_ms == ms))
}
fn has_stand(a: &[Act], st: UnitStandStateType) -> bool {
    let raw = st as u8;
    a.iter()
        .any(|x| matches!(x, Act::SetStandState { stand_state, .. } if *stand_state == raw))
}
fn has_wp(a: &[Act], p: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::StartWaypoint { path_id, .. } if *path_id == p))
}
fn has_emote(a: &[Act], id: u32) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::Emote { emote_id, .. } if *emote_id == id))
}
fn has_tp(a: &[Act], p: ObjectGuid) -> bool {
    a.iter()
        .any(|x| matches!(x, Act::TeleportPlayer { player, .. } if *player == p))
}

#[test]
fn silverpine_b_registers_exact_eighteen_names_categories_and_no_duplicates() {
    const EXPECTED: &[&str] = &[
        "npc_silverpine_orc_sea_dog_sick",
        "npc_silverpine_orc_sea_dog_not_sick",
        "npc_silverpine_orc_sea_pup",
        "npc_silverpine_orc_crate",
        "npc_silverpine_forest_ettin",
        "npc_silverpine_mutant_bush_chicken",
        "npc_silverpine_webbed_victim",
        "npc_silverpine_orc_sea_dog",
        "npc_silverpine_skitterweb_matriarch",
        "npc_silverpine_agatha_fenris_isle",
        "npc_silverpine_hillsbrad_refugee",
        "npc_silverpine_forsaken_trooper_fenris_isle",
        "npc_silverpine_worgen_sentry",
        "at_silverpine_no_escape",
        "npc_silverpine_fenris_keep_stalker",
        "npc_silverpine_fenris_keep_camera",
        "npc_silverpine_crowley_bloodfang_fenris_keep",
        "npc_silverpine_generic_actor_fenris_keep",
    ];
    assert_eq!(SCRIPT_NAMES_SILVERPINE_B, EXPECTED);
    let unique: HashSet<&str> = SCRIPT_NAMES_SILVERPINE_B.iter().copied().collect();
    assert_eq!((SCRIPT_NAMES_SILVERPINE_B.len(), unique.len()), (18, 18));

    let r = sp_reg();
    let c = r.counts();
    assert_eq!((c.creatures, c.areatriggers, c.total()), (17, 1, 18));
    assert!(r.has_areatrigger_script("at_silverpine_no_escape"));
    for &n in SCRIPT_NAMES_SILVERPINE_B {
        assert_eq!(
            r.has_creature_script(n),
            n != "at_silverpine_no_escape",
            "{n}"
        );
    }
}

#[test]
fn silverpine_b_orc_sea_dogs_sick_and_not_sick_parity() {
    const SICK: &str = "npc_silverpine_orc_sea_dog_sick";
    const NOT_SICK: &str = "npc_silverpine_orc_sea_dog_not_sick";
    let r = sp_reg();
    seed_rng(101);

    let sick = c_snap(44_913, 91_001, Position::xyz(1.0, 2.0, 3.0));
    let mut sc = CCtx::new(sick.clone());
    fire_c(&r, SICK, CH::JustAppeared, &mut sc);
    assert_eq!(spells(&sc.actions), vec![83_832]);
    assert!(tick_c(&r, SICK, &sick, 4_999).is_empty());
    assert_eq!(spells(&tick_c(&r, SICK, &sick, 16_000)), vec![83_885]);
    assert!(tick_c(&r, SICK, &sick, 24_999).is_empty());
    assert_eq!(spells(&tick_c(&r, SICK, &sick, 26_000)), vec![83_885]);
    fire_c(&r, SICK, CH::CorpseRemoved, &mut CCtx::new(sick.clone()));
    assert!(get_st(sick.guid).is_none());

    let (mut saw_drink, mut saw_sleep, mut saw_roam) = (false, false, false);
    for idx in 0..40_i64 {
        let dog = c_snap(44_913, 91_010 + idx, Position::xyz(5.0, 6.0, 7.0));
        let mut dc = CCtx::new(dog.clone());
        fire_c(&r, NOT_SICK, CH::JustAppeared, &mut dc);
        match spells(&dc.actions).as_slice() {
            [83_829] => {
                assert_eq!(spells(&tick_c(&r, NOT_SICK, &dog, 2_000)), vec![42_871]);
                assert_eq!(spells(&tick_c(&r, NOT_SICK, &dog, 20_000)), vec![42_871]);
                saw_drink = true;
            }
            [84_186] => {
                assert!(tick_c(&r, NOT_SICK, &dog, 30_000).is_empty());
                saw_sleep = true;
            }
            [83_832] => {
                assert!(has_note(
                    &tick_c(&r, NOT_SICK, &dog, 5_000),
                    "move_circle_path",
                    "radius=1.5"
                ));
                saw_roam = true;
            }
            other => panic!("unexpected cosmetic spell: {other:?}"),
        }
        let _ = clean(dog.guid);
    }
    assert!(saw_drink && saw_sleep && saw_roam);
}

#[test]
fn silverpine_b_orc_sea_pup_and_orc_crate_parity() {
    const PUP: &str = "npc_silverpine_orc_sea_pup";
    const CRATE: &str = "npc_silverpine_orc_crate";
    let r = sp_reg();
    let mut pl = p_snap(91_060, Position::ZERO);
    let pup = c_snap(44_914, 91_061, Position::ZERO);
    let cr = c_snap(44_915, 91_062, Position::ZERO);

    let mut pc = CCtx::new(pup.clone());
    fire_c(&r, PUP, CH::JustAppeared, &mut pc);
    assert!(has_react(&pc.actions, 0));
    (pc.actions, pc.actor) = (Vec::new(), Some(cr.clone()));
    fire_c(&r, PUP, CH::IsSummonedBy, &mut pc);
    assert!(pc.actions.is_empty());
    (pc.actor, pc.data_value) = (Some(pl.clone()), 2);
    fire_c(&r, PUP, CH::IsSummonedBy, &mut pc);
    assert!(spells(&pc.actions).is_empty() && tick_c(&r, PUP, &pup, 6_000).is_empty());

    pl.active_quest_ids.push(27_069);
    (pc.actions, pc.actor, pc.data_value) = (Vec::new(), Some(pl.clone()), 2);
    fire_c(&r, PUP, CH::IsSummonedBy, &mut pc);
    assert!(spells(&pc.actions) == vec![83_835, 83_835] && has_follow(&pc.actions));

    let mut pb = CCtx::new(pup.clone());
    (pb.actor, pb.seat_id, pb.apply) = (Some(cr.clone()), 0, true);
    fire_c(&r, PUP, CH::PassengerBoarded, &mut pb);
    assert!(talks(&pb.actions).is_empty());
    assert_eq!(talks(&tick_c(&r, PUP, &pup, 1_000)), vec![(pup.guid, 0)]);
    let _ = tick_c(&r, PUP, &pup, 500);
    (pb.actions, pb.seat_id) = (Vec::new(), 2);
    fire_c(&r, PUP, CH::PassengerBoarded, &mut pb);
    assert_eq!(talks(&pb.actions), vec![(pup.guid, 3)]);
    assert_eq!(talks(&tick_c(&r, PUP, &pup, 3_500)), vec![(pup.guid, 7)]);
    (pb.actions, pb.apply) = (Vec::new(), false);
    fire_c(&r, PUP, CH::PassengerBoarded, &mut pb);
    assert!(matches!(
        pb.actions.as_slice(),
        [Act::DespawnTarget { target, delay_ms: 3_000 }] if *target == cr.guid
    ));

    let trig = hit_c(&r, PUP, &pup, 83_865);
    assert_eq!(
        (talks(&trig), spells(&trig)),
        (vec![(pup.guid, 6)], vec![83_840])
    );
    let _ = hit_c(&r, PUP, &pup, 83_840);
    let del = tick_c(&r, PUP, &pup, 1_250);
    assert!(spells(&del) == vec![68_576] && has_stand(&del, UnitStandStateType::Dead));
    let _ = clean(pup.guid);

    let mut cc = CCtx::new(cr);
    cc.actor = Some(pl);
    fire_c(&r, CRATE, CH::IsSummonedBy, &mut cc);
    assert!(cc.actions.is_empty());
    cc.actor = Some(pup);
    fire_c(&r, CRATE, CH::IsSummonedBy, &mut cc);
    assert!(
        has_uflag(&cc.actions, UnitFlags::UNINTERACTIBLE, true)
            && has_note(&cc.actions, "enter_vehicle", "vehicle=")
    );
}

#[test]
fn silverpine_b_mutant_bush_chicken_parity() {
    const CHICKEN: &str = "npc_silverpine_mutant_bush_chicken";
    let r = sp_reg();
    let mut pl = p_snap(91_070, Position::ZERO);
    let ettin = c_snap(44_367, 91_071, Position::xyz(10.0, 0.0, 0.0));
    let mut chick = c_snap(44_935, 91_072, Position::xyz(2.0, 0.0, 0.0));
    chick.owner_guid = Some(pl.guid);

    let imm = UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC;
    let mut ch = CCtx::new(chick.clone());
    fire_c(&r, CHICKEN, CH::JustAppeared, &mut ch);
    assert!(has_uflag(&ch.actions, imm, true));
    (ch.actions, ch.actor) = (Vec::new(), Some(pl.clone()));
    fire_c(&r, CHICKEN, CH::IsSummonedBy, &mut ch);
    assert!(ch.actions.is_empty());
    pl.active_quest_ids.push(27_088);
    ch.actor = Some(pl.clone());
    fire_c(&r, CHICKEN, CH::IsSummonedBy, &mut ch);
    assert!(has_sound(&ch.actions, 15_936));

    (ch.actions, ch.data_guid, ch.actor) = (Vec::new(), ettin.guid, Some(ettin.clone()));
    fire_c(&r, CHICKEN, CH::SetGuidData, &mut ch);
    assert!(has_mv(&ch.actions, u32::MAX) && has_mv(&tick_c(&r, CHICKEN, &chick, 1_000), 1));
    let mut mi = CCtx::new(chick.clone());
    (mi.movement_type, mi.movement_point_id) = (16, 1);
    fire_c(&r, CHICKEN, CH::MovementInform, &mut mi);
    assert!(mi.actions.is_empty());
    mi.movement_type = 8;
    fire_c(&r, CHICKEN, CH::MovementInform, &mut mi);
    assert!(matches!(
        mi.actions.as_slice(),
        [Act::DoAction { target, action_id: 1 }] if *target == ettin.guid
    ));
    let mut away = pl;
    away.map_id = 1;
    assert!(has_despawn(&tick_a(&r, CHICKEN, &chick, &away, 100), 0));
}

#[test]
fn silverpine_b_forest_ettin_parity() {
    const ETTIN: &str = "npc_silverpine_forest_ettin";
    let r = sp_reg();
    let mut pl = p_snap(91_073, Position::ZERO);
    pl.active_quest_ids.push(27_088);
    let ettin = c_snap(44_367, 91_074, Position::xyz(10.0, 0.0, 0.0));
    let chick = c_snap(44_935, 91_075, Position::xyz(2.0, 0.0, 0.0));

    let mut ec = CCtx::new(ettin.clone());
    fire_c(&r, ETTIN, CH::JustAppeared, &mut ec);
    assert_eq!(spells(&ec.actions), vec![88_361]);
    (ec.damage, ec.spell_id) = (90_000, 123);
    fire_c(&r, ETTIN, CH::DamageTaken, &mut ec);
    assert_eq!(ec.damage, 90_000);
    ec.spell_id = 83_903;
    fire_c(&r, ETTIN, CH::DamageTaken, &mut ec);
    assert_eq!(ec.damage, 0);

    (ec.apply, ec.seat_id) = (true, 0);
    fire_c(&r, ETTIN, CH::PassengerBoarded, &mut ec);
    assert!(tick_c(&r, ETTIN, &ettin, 2_000).is_empty());

    (ec.actions, ec.actor, ec.spell_id) = (Vec::new(), Some(pl.clone()), 83_902);
    fire_c(&r, ETTIN, CH::SpellHit, &mut ec);
    (ec.data_id, ec.data_guid, ec.actor) = (44_935, chick.guid, Some(chick));
    fire_c(&r, ETTIN, CH::SetGuidData, &mut ec);
    ec.action_id = 1;
    fire_c(&r, ETTIN, CH::DoAction, &mut ec);
    assert!(has_note(&ec.actions, "pause_movement", "target="));
    assert_eq!(spells(&tick_c(&r, ETTIN, &ettin, 1_250)), vec![83_904]);

    let mut pb = CCtx::new(ettin.clone());
    (pb.apply, pb.seat_id) = (true, 0);
    fire_c(&r, ETTIN, CH::PassengerBoarded, &mut pb);
    assert!(has_note(
        &tick_c(&r, ETTIN, &ettin, 2_000),
        "resume_movement",
        "target="
    ));
    let mouth = tick_c(&r, ETTIN, &ettin, 2_000);
    assert!(spells(&mouth) == vec![83_907] && has_sound(&mouth, 15_936));
    pb.seat_id = 1;
    fire_c(&r, ETTIN, CH::PassengerBoarded, &mut pb);
    let blast = tick_c(&r, ETTIN, &ettin, 2_000);
    assert!(spells(&blast) == vec![83_903] && has_atk(&blast, pl.guid));

    let mut eng = CCtx::new(ettin.clone());
    eng.actor = Some(pl);
    fire_c(&r, ETTIN, CH::JustEngagedWith, &mut eng);
    assert_eq!(spells(&tick_c(&r, ETTIN, &ettin, 2_000)), vec![80_146]);
    assert_eq!(spells(&tick_c(&r, ETTIN, &ettin, 6_000)), vec![88_421]);
    let _ = clean(ettin.guid);
}

#[test]
fn silverpine_b_webbed_victim_and_orc_sea_dog_parity() {
    const VICTIM: &str = "npc_silverpine_webbed_victim";
    const DOG: &str = "npc_silverpine_orc_sea_dog";
    let r = sp_reg();
    seed_rng(55);

    let mut pl = p_snap(91_080, Position::ZERO);
    let web = c_snap(44_941, 91_081, Position::ZERO);
    let mut wc = CCtx::new(web);
    fire_c(&r, VICTIM, CH::JustAppeared, &mut wc);
    assert!(has_react(&wc.actions, 0));
    (wc.actions, wc.actor) = (Vec::new(), Some(pl.clone()));
    fire_c(&r, VICTIM, CH::JustDied, &mut wc);
    assert!(wc.actions.is_empty());
    pl.active_quest_ids.push(27_093);
    let (mut saw_orc, mut saw_rand) = (false, false);
    for _ in 0..32 {
        (wc.actions, wc.actor) = (Vec::new(), Some(pl.clone()));
        fire_c(&r, VICTIM, CH::JustDied, &mut wc);
        match spells(&wc.actions).as_slice() {
            [83_927] => saw_orc = true,
            [83_919] => saw_rand = true,
            other => panic!("unexpected webbed victim spell: {other:?}"),
        }
    }
    assert!(saw_orc && saw_rand);

    let mut dog = c_snap(44_942, 91_082, Position::ZERO);
    dog.owner_guid = Some(pl.guid);
    let mut dc = CCtx::new(dog.clone());
    fire_c(&r, DOG, CH::JustAppeared, &mut dc);
    assert!(has_note(&dc.actions, "set_power", "max=100") && has_react(&dc.actions, 3));
    (dc.actions, dc.actor) = (Vec::new(), Some(pl.clone()));
    fire_c(&r, DOG, CH::IsSummonedBy, &mut dc);
    assert!(has_credit(&dc.actions, 44_942) && has_follow(&dc.actions));
    assert_eq!(talks(&tick_c(&r, DOG, &dog, 1_500)), vec![(dog.guid, 0)]);
    let mut de = CCtx::new(dog.clone());
    de.actor = Some(c_snap(1_766, 91_083, Position::ZERO));
    fire_c(&r, DOG, CH::JustEngagedWith, &mut de);
    assert_eq!(spells(&tick_c(&r, DOG, &dog, 4_000)), vec![60_195]);
    fire_c(&r, DOG, CH::Reset, &mut CCtx::new(dog.clone()));
    assert!(tick_c(&r, DOG, &dog, 10_000).is_empty());
    let mut dead_pl = pl;
    dead_pl.is_alive = false;
    assert!(has_despawn(&tick_a(&r, DOG, &dog, &dead_pl, 100), 0));
}

#[test]
fn silverpine_b_skitterweb_matriarch_parity() {
    const MAT: &str = "npc_silverpine_skitterweb_matriarch";
    let r = sp_reg();
    let pl = p_snap(91_084, Position::ZERO);
    let mat = c_snap(44_906, 91_085, Position::xyz(10.0, 20.0, 30.0));

    let mut mc = CCtx::new(mat.clone());
    fire_c(&r, MAT, CH::JustAppeared, &mut mc);
    assert!(spells(&mc.actions) == vec![83_827] && has_note(&mc.actions, "set_ai_anim_kit", "865"));
    (mc.actions, mc.actor) = (Vec::new(), Some(pl.clone()));
    fire_c(&r, MAT, CH::JustEngagedWith, &mut mc);
    assert!(
        mc.actions
            .iter()
            .any(|x| matches!(x, Act::CombatStop { .. }))
            && has_note(&mc.actions, "play_one_shot_anim_kit", "866")
    );
    assert!(has_note(
        &tick_c(&r, MAT, &mat, 3_500),
        "move_fall",
        "target="
    ));
    assert!(has_note(
        &tick_c(&r, MAT, &mat, 1_000),
        "play_one_shot_anim_kit",
        "kit=1"
    ));
    assert!(has_atk(&tick_c(&r, MAT, &mat, 1_500), pl.guid));
    let mut js = CCtx::new(mat.clone());
    js.actor = Some(c_snap(44_909, 91_086, mat.position));
    fire_c(&r, MAT, CH::JustSummoned, &mut js);
    assert!(has_atk(&js.actions, pl.guid));
    assert_eq!(spells(&tick_c(&r, MAT, &mat, 5_000)), vec![87_084]);
    assert_eq!(spells(&tick_c(&r, MAT, &mat, 14_000)), vec![79_607]);
    let mut home = CCtx::new(mat.clone());
    fire_c(&r, MAT, CH::JustReachedHome, &mut home);
    assert!(spells(&home.actions) == vec![83_827] && has_note(&home.actions, "move_jump", "8.0"));
    let rst = tick_c(&r, MAT, &mat, 1_500);
    assert!(has_mv(&rst, u32::MAX) && has_note(&rst, "set_ai_anim_kit", "865"));
    let _ = clean(mat.guid);
}

#[test]
fn silverpine_b_agatha_fenris_isle_parity() {
    const AGATHA: &str = "npc_silverpine_agatha_fenris_isle";
    let r = sp_reg();
    let mut pl = p_snap(91_090, Position::ZERO);
    pl.active_aura_spell_ids.push(83_982);
    let mut ag = c_snap(44_951, 91_091, Position::ZERO);
    ag.owner_guid = Some(pl.guid);

    let mut ac = CCtx::new(ag.clone());
    fire_c(&r, AGATHA, CH::JustAppeared, &mut ac);
    assert!(has_react(&ac.actions, 3) && has_follow(&ac.actions));
    assert!(tick_a(&r, AGATHA, &ag, &pl, 1_000).is_empty());
    pl.health = 500;
    assert_eq!(spells(&tick_a(&r, AGATHA, &ag, &pl, 1_000)), vec![84_013]);

    let mut eng = CCtx::new(ag.clone());
    eng.actor = Some(c_snap(44_954, 91_092, Position::ZERO));
    fire_c(&r, AGATHA, CH::JustEngagedWith, &mut eng);
    assert_eq!(spells(&tick_c(&r, AGATHA, &ag, 500)), vec![84_014]);
    assert!(spells(&tick_c(&r, AGATHA, &ag, 3_000)).contains(&84_012));
    let mut rs = CCtx::new(ag.clone());
    fire_c(&r, AGATHA, CH::Reset, &mut rs);
    assert!(has_follow(&rs.actions));

    assert_eq!(talks(&hit_c(&r, AGATHA, &ag, 83_978)), vec![(ag.guid, 0)]);
    let no_esc = hit_c(&r, AGATHA, &ag, 84_114);
    assert!(has_react(&no_esc, 0) && has_mv(&no_esc, 1) && talks(&no_esc) == vec![(ag.guid, 2)]);
    assert!(hit_c(&r, AGATHA, &ag, 83_978).is_empty());
    assert_eq!(spells(&hit_c(&r, AGATHA, &ag, 84_107)), vec![84_112]);
    let _ = hit_c(&r, AGATHA, &ag, 84_111);
    let post1 = tick_c(&r, AGATHA, &ag, 1_000);
    assert!(has_mv(&post1, u32::MAX) && talks(&post1) == vec![(ag.guid, 3)]);
    let _ = hit_c(&r, AGATHA, &ag, 84_079);
    let flee = tick_c(&r, AGATHA, &ag, 1_000);
    assert!(
        spells(&flee) == vec![84_109]
            && talks(&flee) == vec![(ag.guid, 4)]
            && has_credit(&flee, 44_951)
            && has_wp(&flee, 3_596_080)
    );
    let mut wp = CCtx::new(ag.clone());
    (wp.data_id, wp.movement_point_id) = (3_596_080, 14);
    fire_c(&r, AGATHA, CH::WaypointReached, &mut wp);
    assert!(has_note(&wp.actions, "set_speed", "15.880999"));
    wp.movement_point_id = 19;
    fire_c(&r, AGATHA, CH::WaypointReached, &mut wp);
    let end = tick_c(&r, AGATHA, &ag, 100);
    assert!(has_note(&end, "exit_vehicle", "passenger=") && has_react(&end, 3));
    assert_eq!(spells(&hit_c(&r, AGATHA, &ag, 84_011)), vec![80_929]);
    pl.active_aura_spell_ids.clear();
    assert!(has_despawn(&tick_a(&r, AGATHA, &ag, &pl, 100), 0));
}

#[test]
fn silverpine_b_refugee_trooper_and_worgen_sentry_parity() {
    const REFUGEE: &str = "npc_silverpine_hillsbrad_refugee";
    const TROOPER: &str = "npc_silverpine_forsaken_trooper_fenris_isle";
    const SENTRY: &str = "npc_silverpine_worgen_sentry";
    let r = sp_reg();

    let mut pl = p_snap(91_100, Position::ZERO);
    let mut refu = c_snap(44_954, 91_101, Position::ZERO);
    let mut rc = CCtx::new(refu.clone());
    rc.actor = Some(pl.clone());
    fire_c(&r, REFUGEE, CH::JustDied, &mut rc);
    assert!(rc.actions.is_empty());
    pl.active_quest_ids.push(27_097);
    rc.actor = Some(pl.clone());
    fire_c(&r, REFUGEE, CH::JustDied, &mut rc);
    assert_eq!(spells(&rc.actions), vec![83_990]);
    let rise = hit_c(&r, REFUGEE, &refu, 83_993);
    assert!(spells(&rise) == vec![83_997] && has_despawn(&rise, 2_000));
    let mut r_eng = CCtx::new(refu.clone());
    fire_c(&r, REFUGEE, CH::JustEngagedWith, &mut r_eng);
    assert!(tick_c(&r, REFUGEE, &refu, 8_000).is_empty());
    refu.in_combat = true;
    assert_eq!(spells(&tick_c(&r, REFUGEE, &refu, 1)), vec![87_104]);
    let _ = clean(refu.guid);

    let mut tr = c_snap(44_958, 91_102, Position::ZERO);
    tr.gender = Gender::Female as u8;
    let mut tc = CCtx::new(tr.clone());
    tc.actor = Some(pl.clone());
    fire_c(&r, TROOPER, CH::IsSummonedBy, &mut tc);
    assert!(tc.actions.is_empty());
    (tc.actor, tc.data_value) = (Some(refu), 33_979);
    fire_c(&r, TROOPER, CH::IsSummonedBy, &mut tc);
    assert!(has_disp(&tc.actions, 33_987) && has_despawn(&tc.actions, 4_000));
    assert_eq!(talks(&tick_c(&r, TROOPER, &tr, 1_000)), vec![(tr.guid, 0)]);
    (tc.actions, tc.data_value) = (Vec::new(), 0);
    fire_c(&r, TROOPER, CH::IsSummonedBy, &mut tc);
    assert!(has_disp(&tc.actions, 33_991));
    let _ = clean(tr.guid);

    let mut ws = c_snap(44_987, 91_103, Position::ZERO);
    let mut wsc = CCtx::new(ws.clone());
    fire_c(&r, SENTRY, CH::JustDied, &mut wsc);
    assert_eq!(talks(&wsc.actions), vec![(ws.guid, 0)]);
    (wsc.actions, wsc.actor) = (Vec::new(), Some(pl));
    fire_c(&r, SENTRY, CH::JustEngagedWith, &mut wsc);
    assert_eq!(spells(&wsc.actions), vec![6_507]);
    assert!(tick_c(&r, SENTRY, &ws, 3_000).is_empty());
    ws.in_combat = true;
    assert_eq!(spells(&tick_c(&r, SENTRY, &ws, 1)), vec![80_515]);
    let _ = clean(ws.guid);
}

#[test]
fn silverpine_b_no_escape_at_stalker_and_camera_parity() {
    const AT: &str = "at_silverpine_no_escape";
    const STALKER: &str = "npc_silverpine_fenris_keep_stalker";
    const CAMERA: &str = "npc_silverpine_fenris_keep_camera";
    let r = sp_reg();

    let mut pl = p_snap(91_110, Position::xyz(980.0, 670.0, 75.0));
    let mut ag = c_snap(44_951, 91_111, Position::xyz(982.0, 670.0, 75.0));
    let stalker = c_snap(45_032, 91_112, Position::xyz(990.0, 670.0, 75.0));

    let mut at = AtCtx {
        entered: true,
        unit: Some(pl.clone()),
        inside_units: vec![ag.clone(), stalker.clone()],
        ..AtCtx::default()
    };
    assert!(r.dispatch_areatrigger_hook(AT, AtH::OnTrigger, &mut at));
    assert!(at.handled && at.actions.is_empty());
    pl.active_quest_ids.push(27_099);
    at.unit = Some(pl.clone());
    assert!(r.dispatch_areatrigger_hook(AT, AtH::OnTrigger, &mut at));
    assert!(at.actions.is_empty());

    ag.owner_guid = Some(pl.guid);
    at.inside_units = vec![ag.clone(), stalker.clone()];
    assert!(r.dispatch_areatrigger_hook(AT, AtH::OnTrigger, &mut at));
    assert!(spells(&at.actions) == vec![84_113] && has_tp(&at.actions, pl.guid));
    at.actions.clear();
    assert!(r.dispatch_areatrigger_hook(AT, AtH::OnTrigger, &mut at) && at.actions.is_empty());
    let _ = hit_c(&r, STALKER, &stalker, 84_107);
    let mut da = CCtx::new(stalker.clone());
    (da.action_id, da.actor) = (1, Some(pl.clone()));
    fire_c(&r, STALKER, CH::DoAction, &mut da);
    assert_eq!(spells(&da.actions), vec![84_113]);
    let _ = clean(stalker.guid);

    let mut cam = c_snap(45_003, 91_113, Position::xyz(980.0, 680.0, 76.0));
    cam.owner_guid = Some(pl.guid);
    let mut cc = CCtx::new(cam.clone());
    cc.actor = Some(pl.clone());
    fire_c(&r, CAMERA, CH::IsSummonedBy, &mut cc);
    assert!(has_note(&cc.actions, "enter_vehicle", "seat=0") && has_react(&cc.actions, 0));
    (cc.actions, cc.apply, cc.seat_id) = (Vec::new(), true, 0);
    fire_c(&r, CAMERA, CH::PassengerBoarded, &mut cc);
    assert!(spells(&cc.actions) == vec![84_053] && has_mv(&tick_c(&r, CAMERA, &cam, 10), 1));
    let mut mi = CCtx::new(cam.clone());
    (mi.movement_type, mi.movement_point_id) = (8, 1);
    fire_c(&r, CAMERA, CH::MovementInform, &mut mi);
    assert_eq!(spells(&tick_c(&r, CAMERA, &cam, 500)), vec![84_091]);
    assert_eq!(spells(&tick_c(&r, CAMERA, &cam, 2_000)), vec![84_102]);
    let mut pb2 = CCtx::new(cam.clone());
    (pb2.actor, pb2.apply, pb2.seat_id) = (Some(pl), true, 1);
    fire_c(&r, CAMERA, CH::PassengerBoarded, &mut pb2);
    assert!(has_mv(&pb2.actions, u32::MAX));
    let mut los = CCtx::new(cam.clone());
    los.actor = Some(ag);
    fire_c(&r, CAMERA, CH::MoveInLineOfSight, &mut los);
    pb2.apply = false;
    fire_c(&r, CAMERA, CH::PassengerBoarded, &mut pb2);
    let fin = tick_c(&r, CAMERA, &cam, 1_000);
    assert!(spells(&fin) == vec![84_079] && has_mv(&fin, u32::MAX));
    assert_eq!(spells(&tick_c(&r, CAMERA, &cam, 4_000)), vec![84_066]);
    let _ = clean(cam.guid);
}

#[test]
fn silverpine_b_crowley_bloodfang_and_generic_actors_fenris_parity() {
    const CB: &str = "npc_silverpine_crowley_bloodfang_fenris_keep";
    const ACTOR: &str = "npc_silverpine_generic_actor_fenris_keep";
    let r = sp_reg();
    let pl = p_snap(91_120, Position::ZERO);
    let ag = c_snap(44_951, 91_121, Position::xyz(5.0, 0.0, 0.0));
    let stalker = c_snap(45_032, 91_122, Position::xyz(10.0, 0.0, 0.0));

    let mut bf = c_snap(44_990, 91_123, Position::ZERO);
    bf.owner_guid = Some(pl.guid);
    let mut bc = CCtx::new(bf.clone());
    fire_c(&r, CB, CH::JustAppeared, &mut bc);
    assert!(has_react(&bc.actions, 0) && hit_c(&r, CB, &bf, 84_102).is_empty());

    let mut cr = c_snap(44_989, 91_124, Position::ZERO);
    let mut henry = c_snap(44_996, 91_125, Position::xyz(4.0, 0.0, 0.0));
    (cr.owner_guid, henry.owner_guid) = (Some(pl.guid), Some(pl.guid));
    let mut crc = CCtx::new(cr.clone());
    crc.actor = Some(henry.clone());
    fire_c(&r, CB, CH::MoveInLineOfSight, &mut crc);
    let start = hit_c(&r, CB, &cr, 84_102);
    assert_eq!(
        (spells(&start), talks(&start)),
        (vec![83_768], vec![(cr.guid, 6)])
    );
    for (ms, tid) in [
        (2_500, 0),
        (4_700, 1),
        (4_700, 2),
        (4_700, 3),
        (4_700, 4),
        (6_100, 5),
    ] {
        assert_eq!(talks(&tick_c(&r, CB, &cr, ms)), vec![(cr.guid, tid)]);
    }
    assert_eq!(spells(&tick_c(&r, CB, &cr, 9_500)), vec![84_076]);
    let _ = clean(cr.guid);

    let mut hc = CCtx::new(henry.clone());
    hc.actor = Some(stalker);
    fire_c(&r, ACTOR, CH::JustAppeared, &mut hc);
    assert!(has_mv(&hc.actions, u32::MAX) && has_react(&hc.actions, 0));
    (hc.actions, hc.actor) = (Vec::new(), Some(ag));
    fire_c(&r, ACTOR, CH::MoveInLineOfSight, &mut hc);
    assert_eq!(spells(&hit_c(&r, ACTOR, &henry, 84_076)), vec![84_104]);
    let _ = hit_c(&r, ACTOR, &henry, 84_103);
    let t0 = talks(&tick_c(&r, ACTOR, &henry, 1_300));
    let t1 = talks(&tick_c(&r, ACTOR, &henry, 10_800));
    assert_eq!((t0, t1), (vec![(henry.guid, 0)], vec![(henry.guid, 1)]));
    assert_eq!(spells(&tick_c(&r, ACTOR, &henry, 2_000)), vec![84_077]);
    let _ = hit_c(&r, ACTOR, &henry, 84_077);
    assert!(tick_c(&r, ACTOR, &henry, 1_000).is_empty());
    assert_eq!(spells(&tick_c(&r, ACTOR, &henry, 1_500)), vec![84_097]);
    assert!(has_emote(&tick_c(&r, ACTOR, &henry, 1_000), 27));
    assert_eq!(spells(&tick_c(&r, ACTOR, &henry, 2_000)), vec![84_107]);
    let _ = clean(henry.guid);

    let actors = [
        (44_993, 84_094, false),
        (44_994, 84_095, false),
        (44_995, 84_096, false),
        (44_997, 84_098, false),
        (45_002, 84_099, true),
    ];
    for (idx, (entry, blood_spell, howl)) in (0_i64..).zip(actors) {
        let mut act = c_snap(entry, 91_130 + idx, Position::ZERO);
        act.owner_guid = Some(pl.guid);
        let _ = hit_c(&r, ACTOR, &act, 84_077);
        let _ = tick_c(&r, ACTOR, &act, 1_000);
        let morph = tick_c(&r, ACTOR, &act, 1_500);
        assert_eq!(spells(&morph), vec![blood_spell], "entry={entry}");
        assert_eq!(has_sound(&morph, 17_671), howl, "entry={entry}");
        let _ = tick_c(&r, ACTOR, &act, 1_000);
        assert!(tick_c(&r, ACTOR, &act, 2_000).is_empty());
        let _ = clean(act.guid);
    }
}
