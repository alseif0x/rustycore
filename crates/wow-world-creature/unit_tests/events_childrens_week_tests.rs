// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for all 10 `TrinityCore` 3.4.3 `Events/childrens_week.cpp`
//! world-script ports (`SCRIPT_NAMES_CW` / `register_childrens_week`).

use std::collections::HashSet;

use wow_constants::unit::UnitStandStateType;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp;
use crate::world_scripts::events::{SCRIPT_NAMES_CW, register_childrens_week};
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp, get_world_script_state_like_cpp,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp, AreaTriggerScriptCtxLikeCpp, CreatureHookKindLikeCpp,
    CreatureScriptCtxLikeCpp, WorldScriptUnitSnapLikeCpp,
};
use crate::{PET_FOLLOW_ANGLE_LIKE_CPP, PET_FOLLOW_DIST_LIKE_CPP};

use AreaTriggerHookKindLikeCpp as AtH;
use CreatureHookKindLikeCpp as CH;
use WorldScriptActionLikeCpp as Act;

const SPELL_ORPHAN_OUT: u32 = 58_818;
const SPELL_SNOWBALL: u32 = 21_343;
const DISPLAY_INVISIBLE: u32 = 11_686;

const ORPHAN_ORACLE: u32 = 33_533;
const ORPHAN_WOLVAR: u32 = 33_532;
const ORPHAN_BLOOD_ELF: u32 = 22_817;
const ORPHAN_DRAENEI: u32 = 22_818;
const ORPHAN_HUMAN: u32 = 14_305;
const ORPHAN_ORCISH: u32 = 14_444;

const NPC_KRASUS: u32 = 27_990;
const NPC_SAMURO: u32 = 25_151;

fn cw_registry() -> WorldScriptRegistryLikeCpp {
    let mut reg = WorldScriptRegistryLikeCpp::new();
    register_childrens_week(&mut reg);
    reg
}

fn p_snap(
    low: i64,
    pos: Position,
    horde: bool,
    aura: bool,
    q: &[u32],
) -> WorldScriptUnitSnapLikeCpp {
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(ObjectGuid::create_player(1, low), 0);
    s.position = pos;
    s.is_alive = true;
    s.team_is_horde = horde;
    if aura {
        s.active_aura_spell_ids.push(SPELL_ORPHAN_OUT);
    }
    s.active_quest_ids.extend_from_slice(q);
    s
}

fn c_snap(entry: u32, low: i64, pos: Position) -> WorldScriptUnitSnapLikeCpp {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, low);
    let mut s = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(guid, 0);
    s.entry = entry;
    s.position = pos;
    s.is_alive = true;
    s
}

fn o_guid(entry: u32, low: i64) -> ObjectGuid {
    ObjectGuid::create_creature_like_cpp(1, 0, entry, low)
}

fn fire_c(
    reg: &WorldScriptRegistryLikeCpp,
    name: &str,
    hook: CH,
    ctx: &mut CreatureScriptCtxLikeCpp,
) {
    assert!(
        reg.dispatch_creature_hook(name, hook, ctx),
        "{name} {hook:?}"
    );
}

fn tick_c(
    reg: &WorldScriptRegistryLikeCpp,
    name: &str,
    me: &WorldScriptUnitSnapLikeCpp,
    diff_ms: u32,
) -> Vec<Act> {
    let mut ctx = CreatureScriptCtxLikeCpp::new(me.clone());
    ctx.diff_ms = diff_ms;
    fire_c(reg, name, CH::UpdateAi, &mut ctx);
    ctx.actions
}

fn los_c(
    reg: &WorldScriptRegistryLikeCpp,
    name: &str,
    me: &WorldScriptUnitSnapLikeCpp,
    actor: WorldScriptUnitSnapLikeCpp,
    data_guid: ObjectGuid,
) -> Vec<Act> {
    let mut ctx = CreatureScriptCtxLikeCpp::new(me.clone());
    ctx.actor = Some(actor);
    ctx.data_guid = data_guid;
    fire_c(reg, name, CH::MoveInLineOfSight, &mut ctx);
    ctx.actions
}

fn talks(actions: &[Act]) -> Vec<(ObjectGuid, u8)> {
    actions
        .iter()
        .filter_map(|a| match a {
            Act::Talk {
                speaker, text_id, ..
            } => Some((*speaker, *text_id)),
            _ => None,
        })
        .collect()
}

fn tick_talks(
    reg: &WorldScriptRegistryLikeCpp,
    name: &str,
    me: &WorldScriptUnitSnapLikeCpp,
    diff_ms: u32,
) -> Vec<(ObjectGuid, u8)> {
    talks(&tick_c(reg, name, me, diff_ms))
}

fn has_follow(actions: &[Act], orphan: ObjectGuid, player: ObjectGuid) -> bool {
    actions.iter().any(|a| {
        matches!(
            a,
            Act::MoveFollow {
                target,
                follow_target,
                distance,
                angle,
            } if *target == orphan
                && *follow_target == player
                && (*distance - PET_FOLLOW_DIST_LIKE_CPP).abs() < 1e-4
                && (*angle - PET_FOLLOW_ANGLE_LIKE_CPP).abs() < 1e-4
        )
    })
}

fn has_explored(actions: &[Act], player: ObjectGuid, quest_id: u32) -> bool {
    actions.iter().any(|a| {
        matches!(
            a,
            Act::AreaExploredOrEventHappens {
                player: p,
                quest_id: q,
            } if *p == player && *q == quest_id
        )
    })
}

#[test]
fn childrens_week_registers_exact_ten_scripts_and_hooks() {
    const EXPECTED: &[&str] = &[
        "npc_elder_kekek",
        "npc_high_oracle_soo_roo",
        "npc_winterfin_playmate",
        "npc_snowfall_glade_playmate",
        "npc_the_etymidian",
        "npc_the_biggest_tree",
        "at_bring_your_orphan_to",
        "npc_grizzlemaw_cw_trigger",
        "npc_cw_area_trigger",
        "npc_alexstraza_the_lifebinder",
    ];
    assert_eq!(SCRIPT_NAMES_CW, EXPECTED);
    assert_eq!(SCRIPT_NAMES_CW.len(), 10);
    let unique: HashSet<&str> = SCRIPT_NAMES_CW.iter().copied().collect();
    assert_eq!(unique.len(), 10);

    let reg = cw_registry();
    let c = reg.counts();
    assert_eq!((c.creatures, c.areatriggers, c.total()), (9, 1, 10));

    for &name in SCRIPT_NAMES_CW {
        if name == "at_bring_your_orphan_to" {
            assert!(reg.has_areatrigger_hook(name, AtH::OnTrigger), "{name}");
        } else {
            assert!(reg.has_creature_hook(name, CH::MoveInLineOfSight), "{name}");
        }
    }
    assert!(reg.has_creature_hook("npc_the_etymidian", CH::QuestReward));
    assert!(reg.has_creature_hook("npc_the_biggest_tree", CH::JustAppeared));
    assert!(reg.has_creature_hook("npc_grizzlemaw_cw_trigger", CH::JustAppeared));
    assert!(reg.has_creature_hook("npc_cw_area_trigger", CH::JustAppeared));
    assert!(reg.has_creature_hook("npc_alexstraza_the_lifebinder", CH::SetData));
}

#[test]
fn npc_elder_kekek_full_sequence_and_negative_gates() {
    const S: &str = "npc_elder_kekek";
    let reg = cw_registry();
    let me = c_snap(34_382, 70_001, Position::new(10.0, 20.0, 5.0, 0.0));
    let near = Position::xyz(15.0, 20.0, 5.0);
    let far = Position::xyz(20.0, 20.0, 5.0);
    let wolvar = o_guid(ORPHAN_WOLVAR, 70_002);
    let wrong = o_guid(ORPHAN_ORACLE, 70_003);

    let p_ok = p_snap(70_007, near, false, true, &[13_934]);
    let _ = los_c(
        &reg,
        S,
        &me,
        p_snap(70_004, far, false, true, &[13_934]),
        wolvar,
    );
    let _ = los_c(&reg, S, &me, p_snap(70_005, near, false, true, &[]), wolvar);
    let _ = los_c(
        &reg,
        S,
        &me,
        p_snap(70_006, near, false, false, &[13_934]),
        wolvar,
    );
    let _ = los_c(&reg, S, &me, p_ok.clone(), wrong);
    assert!(tick_c(&reg, S, &me, 500).is_empty());

    let _ = los_c(&reg, S, &me, p_ok.clone(), wolvar);
    let p_two = p_snap(70_008, near, false, true, &[13_934]);
    let _ = los_c(&reg, S, &me, p_two, o_guid(ORPHAN_WOLVAR, 70_009));

    let a1 = tick_c(&reg, S, &me, 50);
    assert!(matches!(
        &a1[0],
        Act::MovePoint { target, point_id: 0, destination }
            if *target == wolvar && (destination.x - 15.0).abs() < 1e-4
    ));
    assert_eq!(talks(&a1), vec![(wolvar, 4)]);
    assert!(tick_c(&reg, S, &me, 2_999).is_empty());

    let a2 = tick_c(&reg, S, &me, 1);
    assert_eq!(a2.len(), 1);
    assert_eq!(talks(&a2), vec![(me.guid, 1)]);
    assert!(tick_c(&reg, S, &me, 5_999).is_empty());

    let a3 = tick_c(&reg, S, &me, 1);
    assert_eq!(talks(&a3), vec![(wolvar, 5)]);
    assert!(has_explored(&a3, p_ok.guid, 13_934) && has_follow(&a3, wolvar, p_ok.guid));
    assert!(tick_c(&reg, S, &me, 5_000).is_empty());

    let mut rm = CreatureScriptCtxLikeCpp::new(me.clone());
    fire_c(&reg, S, CH::CorpseRemoved, &mut rm);
    assert!(get_world_script_state_like_cpp(me.guid).is_none());
}

#[test]
fn npc_high_oracle_soo_roo_sequence_and_orphan_los_cache() {
    const S: &str = "npc_high_oracle_soo_roo";
    let reg = cw_registry();
    let me = c_snap(34_383, 70_011, Position::new(0.0, 0.0, 2.0, 0.0));
    let p = p_snap(70_012, Position::xyz(4.0, 0.0, 2.0), false, true, &[13_933]);
    let mut orphan = c_snap(ORPHAN_ORACLE, 70_013, Position::xyz(3.0, 0.0, 2.0));
    orphan.owner_guid = Some(p.guid);

    let _ = los_c(&reg, S, &me, orphan.clone(), ObjectGuid::EMPTY);
    let _ = los_c(&reg, S, &me, p.clone(), ObjectGuid::EMPTY);

    assert_eq!(tick_talks(&reg, S, &me, 0), vec![(orphan.guid, 5)]);
    let a2 = tick_c(&reg, S, &me, 3_000);
    assert!(
        a2.iter()
            .any(|a| matches!(a, Act::MovePoint { target, .. } if *target == orphan.guid))
    );
    assert_eq!(talks(&a2), vec![(me.guid, 1)]);

    let a3 = tick_c(&reg, S, &me, 6_000);
    assert_eq!(talks(&a3), vec![(orphan.guid, 6)]);
    assert!(has_explored(&a3, p.guid, 13_933) && has_follow(&a3, orphan.guid, p.guid));
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}

#[test]
fn npc_winterfin_playmate_five_phases_dance_emotes_and_negatives() {
    const S: &str = "npc_winterfin_playmate";
    let reg = cw_registry();
    let me = c_snap(34_440, 70_021, Position::new(5.0, 5.0, 0.0, 0.0));
    let p = p_snap(70_022, Position::xyz(6.0, 5.0, 0.0), false, true, &[13_950]);
    let og = o_guid(ORPHAN_ORACLE, 70_023);

    let wrong = p_snap(70_024, Position::xyz(6.0, 5.0, 0.0), false, true, &[13_951]);
    let _ = los_c(&reg, S, &me, wrong, og);
    assert!(tick_c(&reg, S, &me, 100).is_empty());

    let _ = los_c(&reg, S, &me, p.clone(), og);
    assert_eq!(tick_talks(&reg, S, &me, 10), vec![(og, 1)]);

    let a2 = tick_c(&reg, S, &me, 3_000);
    assert_eq!(talks(&a2), vec![(me.guid, 1)]);
    assert!(
        a2.iter()
            .any(|a| matches!(a, Act::Emote { target, emote_id: 10 } if *target == me.guid))
    );

    assert_eq!(tick_talks(&reg, S, &me, 3_000), vec![(og, 2)]);
    assert_eq!(tick_talks(&reg, S, &me, 3_000), vec![(me.guid, 2)]);
    assert!(tick_c(&reg, S, &me, 4_999).is_empty());

    let a5 = tick_c(&reg, S, &me, 1);
    assert_eq!(talks(&a5), vec![(og, 3)]);
    assert!(
        a5.iter()
            .any(|a| matches!(a, Act::Emote { target, emote_id: 30 } if *target == me.guid))
    );
    assert!(has_explored(&a5, p.guid, 13_950) && has_follow(&a5, og, p.guid));
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}

#[test]
fn npc_snowfall_glade_playmate_five_phases_snowballs_and_negatives() {
    const S: &str = "npc_snowfall_glade_playmate";
    let reg = cw_registry();
    let me = c_snap(34_444, 70_031, Position::new(1.0, 2.0, 0.0, 0.0));
    let p = p_snap(70_032, Position::xyz(2.0, 2.0, 0.0), true, true, &[13_951]);
    let wg = o_guid(ORPHAN_WOLVAR, 70_033);

    let _ = los_c(&reg, S, &me, p.clone(), o_guid(ORPHAN_ORACLE, 70_034));
    assert!(tick_c(&reg, S, &me, 100).is_empty());

    let _ = los_c(&reg, S, &me, p.clone(), wg);
    assert_eq!(tick_talks(&reg, S, &me, 10), vec![(wg, 1)]);

    let a2 = tick_c(&reg, S, &me, 5_000);
    assert_eq!(talks(&a2), vec![(me.guid, 1)]);
    assert!(a2.iter().any(|a| matches!(
        a,
        Act::CastSpell { caster, target, spell_id, triggered: false, .. }
            if *caster == me.guid && *target == wg && *spell_id == SPELL_SNOWBALL
    )));

    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(me.guid, 2)]);

    let a4 = tick_c(&reg, S, &me, 5_000);
    assert_eq!(talks(&a4), vec![(wg, 2)]);
    assert!(a4.iter().any(|a| matches!(
        a,
        Act::CastSpell { caster, target, spell_id, triggered: false, .. }
            if *caster == wg && *target == me.guid && *spell_id == SPELL_SNOWBALL
    )));

    let a5 = tick_c(&reg, S, &me, 5_000);
    assert_eq!(talks(&a5), vec![(wg, 3)]);
    assert!(has_explored(&a5, p.guid, 13_951) && has_follow(&a5, wg, p.guid));
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}

#[test]
fn npc_the_etymidian_quest_reward_and_orphan_sequence() {
    const S: &str = "npc_the_etymidian";
    let reg = cw_registry();
    let me = c_snap(28_092, 70_041, Position::new(20.0, 10.0, 0.0, 0.0));
    let p = p_snap(
        70_042,
        Position::xyz(25.0, 10.0, 0.0),
        false,
        true,
        &[13_956],
    );
    let og = o_guid(ORPHAN_ORACLE, 70_043);

    let mut bad_qr = CreatureScriptCtxLikeCpp::new(me.clone());
    bad_qr.quest_id = 13_956;
    fire_c(&reg, S, CH::QuestReward, &mut bad_qr);
    assert!(bad_qr.actions.is_empty());

    let mut ok_qr = CreatureScriptCtxLikeCpp::new(me.clone());
    ok_qr.quest_id = 12_547;
    fire_c(&reg, S, CH::QuestReward, &mut ok_qr);
    assert_eq!(talks(&ok_qr.actions), vec![(me.guid, 0)]);

    let _ = los_c(&reg, S, &me, p.clone(), og);
    assert_eq!(tick_talks(&reg, S, &me, 10), vec![(og, 7)]);
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(og, 8)]);
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(og, 9)]);
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(og, 10)]);

    let a5 = tick_c(&reg, S, &me, 5_000);
    assert!(matches!(
        a5.as_slice(),
        [
            Act::MoveFollow { .. },
            Act::AreaExploredOrEventHappens {
                quest_id: 13_956,
                ..
            }
        ]
    ));
    assert!(has_follow(&a5, og, p.guid));
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}

#[test]
fn npc_the_biggest_tree_invisible_initial_1000ms_delay_and_sequence() {
    const S: &str = "npc_the_biggest_tree";
    let reg = cw_registry();
    let me = c_snap(34_384, 70_051, Position::new(0.0, 0.0, 0.0, 0.0));
    let p = p_snap(70_052, Position::xyz(5.0, 0.0, 0.0), false, true, &[13_929]);
    let og = o_guid(ORPHAN_ORACLE, 70_053);

    let mut spawn_ctx = CreatureScriptCtxLikeCpp::new(me.clone());
    fire_c(&reg, S, CH::JustAppeared, &mut spawn_ctx);
    assert!(matches!(
        spawn_ctx.actions.as_slice(),
        [Act::SetDisplayId { target, display_id: DISPLAY_INVISIBLE }] if *target == me.guid
    ));

    let _ = los_c(&reg, S, &me, p.clone(), og);
    assert!(tick_c(&reg, S, &me, 500).is_empty());

    let a1 = tick_c(&reg, S, &me, 500);
    assert_eq!(a1.len(), 1);
    assert!(matches!(&a1[0], Act::MovePoint { target, point_id: 0, .. } if *target == og));
    assert!(tick_c(&reg, S, &me, 1_999).is_empty());
    assert_eq!(tick_talks(&reg, S, &me, 1), vec![(og, 4)]);

    let a3 = tick_c(&reg, S, &me, 5_000);
    assert!(has_explored(&a3, p.guid, 13_929) && has_follow(&a3, og, p.guid));
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}

#[test]
fn at_bring_your_orphan_to_all_seven_triggers_and_negative_gates() {
    const S: &str = "at_bring_your_orphan_to";
    let reg = cw_registry();
    let cases = [
        (3_551, 910, ORPHAN_ORCISH, true),
        (3_549, 911, ORPHAN_ORCISH, true),
        (3_547, 1_800, ORPHAN_ORCISH, true),
        (3_546, 1_479, ORPHAN_HUMAN, false),
        (3_552, 1_687, ORPHAN_HUMAN, false),
        (3_548, 1_558, ORPHAN_HUMAN, false),
        (4_356, 10_952, ORPHAN_DRAENEI, false),
        (4_356, 10_951, ORPHAN_BLOOD_ELF, true),
    ];

    let mut base = 70_100_i64;
    let mut use_caster = true;
    for &(trigger_id, quest_id, orphan_entry, is_horde) in &cases {
        let p = p_snap(base, Position::ZERO, is_horde, true, &[quest_id]);
        let mut orphan = c_snap(orphan_entry, base + 1, Position::ZERO);
        orphan.owner_guid = Some(p.guid);
        let mut ctx = AreaTriggerScriptCtxLikeCpp {
            trigger_id,
            entered: true,
            unit: Some(p.clone()),
            ..AreaTriggerScriptCtxLikeCpp::default()
        };
        if use_caster {
            ctx.caster = Some(orphan);
        } else {
            ctx.inside_units.push(orphan);
        }
        assert!(reg.dispatch_areatrigger_hook(S, AtH::OnTrigger, &mut ctx));
        assert!(ctx.handled && has_explored(&ctx.actions, p.guid, quest_id));
        base += 2;
        use_caster = !use_caster;
    }

    let mut dead_p = p_snap(70_150, Position::ZERO, false, true, &[1_479]);
    dead_p.is_alive = false;
    let mut c_dead = AreaTriggerScriptCtxLikeCpp {
        trigger_id: 3_546,
        entered: true,
        unit: Some(dead_p),
        ..AreaTriggerScriptCtxLikeCpp::default()
    };
    assert!(reg.dispatch_areatrigger_hook(S, AtH::OnTrigger, &mut c_dead));
    assert!(!c_dead.handled && c_dead.actions.is_empty());

    let p_no_aura = p_snap(70_151, Position::ZERO, false, false, &[1_479]);
    let mut c_no_aura = AreaTriggerScriptCtxLikeCpp {
        trigger_id: 3_546,
        entered: true,
        unit: Some(p_no_aura),
        ..AreaTriggerScriptCtxLikeCpp::default()
    };
    assert!(reg.dispatch_areatrigger_hook(S, AtH::OnTrigger, &mut c_no_aura));
    assert!(!c_no_aura.handled && c_no_aura.actions.is_empty());

    let p_live = p_snap(70_152, Position::ZERO, false, true, &[1_479]);
    let mut c_exit = AreaTriggerScriptCtxLikeCpp {
        trigger_id: 3_546,
        entered: false,
        unit: Some(p_live.clone()),
        caster: Some(c_snap(ORPHAN_HUMAN, 70_153, Position::ZERO)),
        ..AreaTriggerScriptCtxLikeCpp::default()
    };
    assert!(reg.dispatch_areatrigger_hook(S, AtH::OnTrigger, &mut c_exit));
    assert!(!c_exit.handled && c_exit.actions.is_empty());

    let mut c_wrong = AreaTriggerScriptCtxLikeCpp {
        trigger_id: 3_546,
        entered: true,
        unit: Some(p_live),
        caster: Some(c_snap(ORPHAN_ORCISH, 70_154, Position::ZERO)),
        ..AreaTriggerScriptCtxLikeCpp::default()
    };
    assert!(reg.dispatch_areatrigger_hook(S, AtH::OnTrigger, &mut c_wrong));
    assert!(c_wrong.handled && c_wrong.actions.is_empty());
}

#[test]
fn npc_grizzlemaw_cw_trigger_invisible_credit_talk_and_negatives() {
    const S: &str = "npc_grizzlemaw_cw_trigger";
    let reg = cw_registry();
    let me = c_snap(34_381, 70_201, Position::xyz(50.0, 50.0, 0.0));
    let wg = o_guid(ORPHAN_WOLVAR, 70_202);

    let mut spawn_ctx = CreatureScriptCtxLikeCpp::new(me.clone());
    fire_c(&reg, S, CH::JustAppeared, &mut spawn_ctx);
    assert!(matches!(
        spawn_ctx.actions.as_slice(),
        [Act::SetDisplayId {
            display_id: DISPLAY_INVISIBLE,
            ..
        }]
    ));

    let p_far = p_snap(
        70_203,
        Position::xyz(60.0, 50.0, 0.0),
        true,
        true,
        &[13_930],
    );
    let p_no_aura = p_snap(
        70_204,
        Position::xyz(55.0, 50.0, 0.0),
        true,
        false,
        &[13_930],
    );
    assert!(los_c(&reg, S, &me, p_far, wg).is_empty());
    assert!(los_c(&reg, S, &me, p_no_aura, wg).is_empty());

    let p_ok = p_snap(
        70_205,
        Position::xyz(55.0, 50.0, 0.0),
        true,
        true,
        &[13_930],
    );
    let actions = los_c(&reg, S, &me, p_ok.clone(), wg);
    assert!(has_explored(&actions, p_ok.guid, 13_930));
    assert_eq!(talks(&actions), vec![(wg, 10)]);
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}

#[test]
fn npc_cw_area_trigger_all_eight_entries_samuro_rng_and_negatives() {
    const S: &str = "npc_cw_area_trigger";
    let reg = cw_registry();
    let cases = [
        (22_872, 10_962, ORPHAN_DRAENEI, false),
        (22_872, 10_963, ORPHAN_BLOOD_ELF, true),
        (22_851, 10_956, ORPHAN_DRAENEI, false),
        (22_905, 10_968, ORPHAN_DRAENEI, false),
        (22_838, 10_954, ORPHAN_DRAENEI, false),
        (22_831, 10_950, ORPHAN_DRAENEI, false),
        (22_829, 10_945, ORPHAN_BLOOD_ELF, true),
        (22_839, 10_953, ORPHAN_BLOOD_ELF, true),
    ];

    let mut base = 70_300_i64;
    for &(entry, quest_id, orphan_entry, is_horde) in &cases {
        let me = c_snap(entry, base, Position::ZERO);
        let p = p_snap(
            base + 1,
            Position::xyz(19.0, 0.0, 0.0),
            is_horde,
            true,
            &[quest_id],
        );
        let og = o_guid(orphan_entry, base + 2);
        assert!(has_explored(
            &los_c(&reg, S, &me, p.clone(), og),
            p.guid,
            quest_id
        ));

        let p_far = p_snap(
            base + 1,
            Position::xyz(20.0, 0.0, 0.0),
            is_horde,
            true,
            &[quest_id],
        );
        assert!(los_c(&reg, S, &me, p_far, og).is_empty());
        let _ = cleanup_world_script_state_like_cpp(me.guid);
        base += 3;
    }

    let sm = c_snap(22_866, 70_390, Position::xyz(100.0, 100.0, 0.0));
    let mut spawn_ctx = CreatureScriptCtxLikeCpp::new(sm.clone());
    fire_c(&reg, S, CH::JustAppeared, &mut spawn_ctx);
    assert!(matches!(
        spawn_ctx.actions.as_slice(),
        [Act::SetDisplayId {
            display_id: DISPLAY_INVISIBLE,
            ..
        }]
    ));

    let p_sm = p_snap(
        70_391,
        Position::xyz(110.0, 100.0, 0.0),
        true,
        true,
        &[11_975],
    );
    let be = o_guid(ORPHAN_BLOOD_ELF, 70_392);
    let no_samuro = los_c(&reg, S, &sm, p_sm.clone(), be);
    assert_eq!(no_samuro.len(), 1);
    assert!(has_explored(&no_samuro, p_sm.guid, 11_975));

    let samuro = c_snap(NPC_SAMURO, 70_393, Position::xyz(115.0, 100.0, 0.0));
    let _ = los_c(&reg, S, &sm, samuro.clone(), ObjectGuid::EMPTY);
    let valid_emotes = [3u32, 15, 23, 66, 94];
    for _ in 0..8 {
        let out = los_c(&reg, S, &sm, p_sm.clone(), be);
        assert!(has_explored(&out, p_sm.guid, 11_975));
        assert!(out.iter().any(|a| matches!(
            a,
            Act::Emote { target, emote_id } if *target == samuro.guid && valid_emotes.contains(emote_id)
        )));
    }
    let _ = cleanup_world_script_state_like_cpp(sm.guid);
}

#[test]
fn npc_alexstraza_setdata_and_oracle_sequence() {
    const S: &str = "npc_alexstraza_the_lifebinder";
    let reg = cw_registry();
    let home_o = 2.75_f32;
    let me = c_snap(26_917, 70_401, Position::new(30.0, 40.0, 10.0, home_o));

    let mut init_ctx = CreatureScriptCtxLikeCpp::new(me.clone());
    fire_c(&reg, S, CH::JustAppeared, &mut init_ctx);
    let mut sd1 = CreatureScriptCtxLikeCpp::new(me.clone());
    (sd1.data_id, sd1.data_value) = (0, 1);
    fire_c(&reg, S, CH::SetData, &mut sd1);
    assert!(matches!(
        sd1.actions.as_slice(),
        [Act::MovePoint { target, destination, .. }]
            if *target == me.guid && (destination.orientation - 1.6049).abs() < 1e-4
    ));
    let turned = c_snap(26_917, 70_401, Position::new(30.0, 40.0, 10.0, 1.6049));
    let mut sd2 = CreatureScriptCtxLikeCpp::new(turned);
    (sd2.data_id, sd2.data_value) = (0, 2);
    fire_c(&reg, S, CH::SetData, &mut sd2);
    assert!(matches!(
        sd2.actions.as_slice(),
        [Act::MovePoint { destination, .. }] if (destination.orientation - home_o).abs() < 1e-4
    ));
    let mut sd_bad = CreatureScriptCtxLikeCpp::new(me.clone());
    (sd_bad.data_id, sd_bad.data_value) = (1, 1);
    fire_c(&reg, S, CH::SetData, &mut sd_bad);
    assert!(sd_bad.actions.is_empty());

    let p = p_snap(
        70_402,
        Position::xyz(32.0, 40.0, 10.0),
        false,
        true,
        &[13_954],
    );
    let og = o_guid(ORPHAN_ORACLE, 70_403);
    let _ = los_c(&reg, S, &me, p.clone(), og);
    assert_eq!(tick_talks(&reg, S, &me, 0), vec![(og, 11)]);
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(og, 12)]);
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(og, 13)]);
    let a4 = tick_c(&reg, S, &me, 5_000);
    assert_eq!(talks(&a4), vec![(me.guid, 2)]);
    assert!(a4.iter().any(|a| matches!(
        a,
        Act::SetStandState { target, stand_state }
            if *target == me.guid && *stand_state == UnitStandStateType::Kneel as u8
    )));
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(og, 14)]);
    let a6 = tick_c(&reg, S, &me, 5_000);
    assert!(a6.iter().any(|a| matches!(
        a,
        Act::SetStandState { target, stand_state }
            if *target == me.guid && *stand_state == UnitStandStateType::Stand as u8
    )));
    assert!(has_explored(&a6, p.guid, 13_954) && has_follow(&a6, og, p.guid));
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}

#[test]
fn npc_alexstraza_wolvar_sequence_with_and_without_krasus() {
    const S: &str = "npc_alexstraza_the_lifebinder";
    let reg = cw_registry();
    let me = c_snap(26_917, 70_451, Position::new(30.0, 40.0, 10.0, 1.0));
    let krasus = c_snap(NPC_KRASUS, 70_454, Position::xyz(34.0, 42.0, 10.0));
    let _ = los_c(&reg, S, &me, krasus.clone(), ObjectGuid::EMPTY);

    let p = p_snap(
        70_455,
        Position::xyz(32.0, 40.0, 10.0),
        true,
        true,
        &[13_955],
    );
    let wg = o_guid(ORPHAN_WOLVAR, 70_456);
    let _ = los_c(&reg, S, &me, p.clone(), wg);
    assert_eq!(tick_talks(&reg, S, &me, 0), vec![(wg, 11)]);
    let a8 = tick_c(&reg, S, &me, 5_000);
    assert_eq!(talks(&a8), vec![(krasus.guid, 8)]);
    assert!(
        a8.iter()
            .any(|a| matches!(a, Act::MovePoint { target, .. } if *target == wg))
    );
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(wg, 12)]);
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(me.guid, 2)]);
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(wg, 13)]);
    let a12 = tick_c(&reg, S, &me, 5_000);
    assert!(has_explored(&a12, p.guid, 13_955) && has_follow(&a12, wg, p.guid));

    // Krasus moves out of 10 yd -> phase 8 skips Krasus talk and still advances cleanly.
    let krasus_far = c_snap(NPC_KRASUS, 70_454, Position::xyz(50.0, 40.0, 10.0));
    let _ = los_c(&reg, S, &me, krasus_far, ObjectGuid::EMPTY);
    let _ = los_c(&reg, S, &me, p, wg);
    assert_eq!(tick_talks(&reg, S, &me, 0), vec![(wg, 11)]);
    assert!(tick_c(&reg, S, &me, 5_000).is_empty());
    assert_eq!(tick_talks(&reg, S, &me, 5_000), vec![(wg, 12)]);
    let _ = cleanup_world_script_state_like_cpp(me.guid);
}
