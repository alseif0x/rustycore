// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest Shard A (`p255-silverpine-a`) non-spell `WorldScript`
//! ports from `TrinityCore` 3.4.3 `zone_silverpine_forest.cpp` (part 1 of 4):
//! Horde Hauler, Fallen Human, Lady Sylvanas Windrunner (High Command), and
//! Deathstalker, plus shared helpers, `SCRIPT_NAMES_SILVERPINE_A` (`18`), and
//! `register_silverpine_a`.

use wow_constants::object::TempSummonType;
use wow_constants::unit::{PowerType, UnitFlags, UnitFlags3};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp, cleanup_world_script_state_like_cpp as cleanup_state,
    distance_3d_like_cpp as dist_3d, with_world_script_state_mut_like_cpp as with_state,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    WorldScriptUnitSnapLikeCpp as Snap,
};

/// Exact set of all `18` non-spell Silverpine Forest Shard A `ScriptName`s in
/// exact `TrinityCore` 3.4.3 `AddSC_silverpine_forest()` registration order
/// (`16` `CreatureScript`, `1` `GameObjectScript`, `1` `AreaTriggerScript`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_SILVERPINE_A: &[&str] = &[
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

pub(super) const POINT_ID_FACING: u32 = u32::MAX;
pub(super) const SUM_TIMED: u8 = TempSummonType::TimedDespawn as u8;
pub(super) const REACT_PASSIVE: u8 = 0;
pub(super) const REACT_AGGRESSIVE: u8 = 2;
pub(super) const GOSSIP_SENDER_MAIN: u32 = 1;
pub(super) const GOSSIP_ACTION_INFO_DEF: u32 = 1_000;

// ---- Shared Silverpine Exsanguinate IDs ----
pub(super) const QUEST_WAITING_TO_EXSANGUINATE: u32 = 27_045;
pub(super) const NPC_DEATHSTALKER_RANE_YORICK: u32 = 44_882;
pub(super) const NPC_LORD_DARIUS_CROWLEY: u32 = 44_883;
pub(super) const NPC_PACKLEADER_IVAR_BLOODFANG: u32 = 44_884;
pub(super) const NPC_ARMOIRE_SUMMONED: u32 = 44_893;
pub(super) const SPELL_STEALTH: u32 = 34_189;
pub(super) const SPELL_HIDDEN_IN_ARMOIRE: u32 = 83_788;
pub(super) const SPELL_CANCEL_SUMMON_YORICK: u32 = 83_755;
pub(super) const ACTION_RANE_JUMP_DEATH: i32 = 1;
pub(super) const PATH_BLOODFANG_EXIT: u32 = 3_590_744;
pub(super) const PATH_CROWLEY_EXIT: u32 = 3_590_648;

// ---- Horde Hauler (`zone_silverpine_forest.cpp:43-213`) ----
const NPC_HORDE_ENGINEER_HAULER: u32 = 44_734;
const SPELL_EJECT_PASSENGERS_3_8: u32 = 83_477;
const EVENT_HAULER_START_PATH: u32 = 1;
const EVENT_HAULER_YELL_HIGH: u32 = 2;
const EVENT_HAULER_YELL_SEPULCHER: u32 = 3;
const EVENT_HAULER_YELL_FRONT: u32 = 4;
const PATH_FROM_NORTH_TO_SOUTH: u32 = 3_578_480;
const PATH_TROOPER_1: u32 = 3_578_560;
const PATH_TROOPER_2: u32 = 3_578_568;
const PATH_TROOPER_3: u32 = 3_578_576;
const PATH_TROOPER_4: u32 = 3_578_584;
const PATH_TROOPER_5: u32 = 3_578_592;
const WAYPOINT_ON_FORSAKEN_HIGH: u32 = 11;
const WAYPOINT_ON_SEPULCHER: u32 = 35;
const WAYPOINT_ON_FORSAKEN_FRONT: u32 = 60;
const WAYPOINT_ON_DESPAWN_POINT_SOUTH: u32 = 63;
const SEAT_HAULER_PLAYER: i8 = 2;
const SEAT_HAULER_TROOPER_1: i8 = 3;
const SEAT_HAULER_TROOPER_2: i8 = 4;
const SEAT_HAULER_TROOPER_3: i8 = 5;
const SEAT_HAULER_TROOPER_4: i8 = 6;
const SEAT_HAULER_TROOPER_5: i8 = 7;

// ---- Fallen Human (`zone_silverpine_forest.cpp:923-1054`) ----
const ACTION_RISE_DURING_RAISE: i32 = 1;
const ACTION_DESCEND_AFTER_RAISE: i32 = 2;
const POINT_BEING_RISEN: u32 = 1;
const ANIMKIT_RESET: u32 = 0;
const ANIMKIT_FALLEN_HUMAN: u32 = 721;
const SPELL_FORSAKEN_TROOPER_MS_COMETH: u32 = 83_149;
const EVENT_ASCEND: u32 = 1;
const EVENT_TRANSFORM_INTO_FORSAKEN: u32 = 2;
const EVENT_FACE_TOWARDS_SYLVANAS: u32 = 3;
const EVENT_EMOTE_TO_SYLVANAS: u32 = 4;
const EMOTE_ONESHOT_SALUTE: u32 = 66;

// ---- Sylvanas High Command (`zone_silverpine_forest.cpp:1143-1189`) ----
const QUEST_NO_ESCAPE: u32 = 27_099;
const NPC_FORSAKEN_WARHORSE_SERVERSIDE: u32 = 73_595;
const SPELL_SUMMON_FORSAKEN_WARHORSE: u32 = 148_164;
const SPELL_APPLY_INVIS_ZONE_1: u32 = 83_231;
const SPELL_APPLY_INVIS_ZONE_4: u32 = 84_183;
const SPELL_DESPAWN_ALL_SUMMONS_AGATHA: u32 = 84_011;

pub(super) fn sched(me: ObjectGuid, ev: u32, ms: u32) {
    with_state(me, |st| st.schedule_event(ev, ms));
}

pub(super) fn pos4(c: [f32; 4]) -> Position {
    Position::new(c[0], c[1], c[2], c[3])
}

pub(super) fn pos_facing(from: Position, toward: Position) -> Position {
    Position::new(from.x, from.y, from.z, from.angle_to(&toward))
}

pub(super) fn path_id(ctx: &Ctx) -> u32 {
    if ctx.data_id != 0 {
        ctx.data_id
    } else {
        ctx.movement_type
    }
}

pub(super) fn entry_or(ctx: &Ctx, fallback: u32) -> u32 {
    if ctx.creature.entry != 0 {
        ctx.creature.entry
    } else {
        fallback
    }
}

pub(super) fn p_cast(a: &mut Vec<Act>, c: ObjectGuid, t: ObjectGuid, sp: u32, trig: bool) {
    a.push(Act::cast_spell(c, t, sp, trig));
}

pub(super) fn p_rm_aura(a: &mut Vec<Act>, target: ObjectGuid, spell_id: u32) {
    a.push(Act::remove_aura(target, spell_id, None));
}

pub(super) fn p_talk(
    a: &mut Vec<Act>,
    speaker: ObjectGuid,
    text_id: u8,
    target: Option<ObjectGuid>,
) {
    a.push(Act::Talk {
        speaker,
        text_id,
        target,
    });
}

pub(super) fn p_emote(a: &mut Vec<Act>, target: ObjectGuid, emote_id: u32) {
    a.push(Act::Emote { target, emote_id });
}

pub(super) fn p_move(a: &mut Vec<Act>, target: ObjectGuid, point_id: u32, destination: Position) {
    a.push(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}

pub(super) fn p_wp(a: &mut Vec<Act>, target: ObjectGuid, path: u32) {
    a.push(Act::StartWaypoint {
        target,
        path_id: path,
        repeat: false,
    });
}

pub(super) fn p_walk(a: &mut Vec<Act>, target: ObjectGuid, walk: bool) {
    a.push(Act::SetWalk { target, walk });
}

pub(super) fn p_summon(a: &mut Vec<Act>, s: ObjectGuid, e: u32, p: Position, ms: u32, st: u8) {
    a.push(Act::SummonCreature {
        summoner: s,
        entry: e,
        position: p,
        despawn_ms: ms,
        summon_type: st,
    });
}

pub(super) fn p_despawn(a: &mut Vec<Act>, target: ObjectGuid, delay_ms: u32) {
    a.push(Act::DespawnTarget { target, delay_ms });
}

pub(super) fn p_react(a: &mut Vec<Act>, target: ObjectGuid, react_state: u8) {
    a.push(Act::SetReactState {
        target,
        react_state,
    });
}

pub(super) fn p_uflags(a: &mut Vec<Act>, target: ObjectGuid, flags: UnitFlags, add: bool) {
    let bits = flags.bits();
    a.push(if add {
        Act::SetUnitFlags {
            target,
            flags: bits,
        }
    } else {
        Act::RemoveUnitFlags {
            target,
            flags: bits,
        }
    });
}

pub(super) fn p_note(a: &mut Vec<Act>, tag: &'static str, detail: String) {
    a.push(Act::CustomNote { tag, detail });
}

pub(super) fn p_set_facing(a: &mut Vec<Act>, target: ObjectGuid, orient: f32) {
    p_note(a, "set_facing", format!("target={target} orient={orient}"));
}

pub(super) fn p_face_obj(a: &mut Vec<Act>, unit: ObjectGuid, target: ObjectGuid) {
    p_note(
        a,
        "set_facing_to_object",
        format!("unit={unit} target={target}"),
    );
}

pub(super) fn p_anim_kit(a: &mut Vec<Act>, target: ObjectGuid, kit: u32) {
    p_note(
        a,
        "play_oneshot_anim_kit",
        format!("target={target} kit={kit}"),
    );
}

pub(super) fn p_energy_100(a: &mut Vec<Act>, target: ObjectGuid) {
    let pt = PowerType::Energy as i8;
    p_note(
        a,
        "set_power_type",
        format!("target={target} power_type={pt} max=100 current=100"),
    );
}

pub(super) fn near_actor(ctx: &Ctx, max_d: f32, f: impl Fn(&Snap) -> bool) -> Option<&Snap> {
    let p = ctx.creature.position;
    ctx.actor
        .as_ref()
        .filter(|a| f(a) && dist_3d(p, a.position) <= max_d)
}

pub(super) fn upsert_tracked(st: &mut WorldScriptEntityStateLikeCpp, guid: ObjectGuid) {
    if guid.is_empty() {
        return;
    }
    let e = guid.entry();
    if let Some(slot) = st.tracked_guids.iter_mut().find(|g| g.entry() == e) {
        *slot = guid;
    } else {
        st.tracked_guids.push(guid);
    }
}

pub(super) fn find_tracked(st: &WorldScriptEntityStateLikeCpp, entry: u32) -> Option<ObjectGuid> {
    st.tracked_guids
        .iter()
        .copied()
        .find(|g| g.entry() == entry)
}

fn hauler_resolve_engineer(ctx: &Ctx, cached: ObjectGuid) -> Option<ObjectGuid> {
    near_actor(ctx, 15.0, |a| {
        a.is_creature && a.is_alive && a.entry == NPC_HORDE_ENGINEER_HAULER
    })
    .map(|a| a.guid)
    .or_else(|| {
        (ctx.data_guid.entry() == NPC_HORDE_ENGINEER_HAULER && !ctx.data_guid.is_empty())
            .then_some(ctx.data_guid)
    })
    .or_else(|| (!cached.is_empty()).then_some(cached))
}

fn hauler_passenger(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some((pg, is_player)) = ctx.actor.as_ref().map(|a| (a.guid, a.is_player)) else {
        return;
    };
    if ctx.apply && is_player {
        let cached = with_state(me, |st| {
            st.guid_slots[0] = pg;
            st.guid_slots[1]
        });
        if ctx.seat_id == SEAT_HAULER_PLAYER
            && let Some(eng) = hauler_resolve_engineer(ctx, cached)
        {
            p_talk(&mut ctx.actions, eng, 0, Some(pg));
        }
    } else if !ctx.apply && !is_player {
        let path = match ctx.seat_id {
            SEAT_HAULER_TROOPER_1 => PATH_TROOPER_1,
            SEAT_HAULER_TROOPER_2 => PATH_TROOPER_2,
            SEAT_HAULER_TROOPER_3 => PATH_TROOPER_3,
            SEAT_HAULER_TROOPER_4 => PATH_TROOPER_4,
            SEAT_HAULER_TROOPER_5 => PATH_TROOPER_5,
            _ => 0,
        };
        if path != 0 {
            p_wp(&mut ctx.actions, pg, path);
        }
    }
}

fn hauler_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, cached_eng) = with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[1]));
    let eng = hauler_resolve_engineer(ctx, cached_eng);
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            EVENT_HAULER_START_PATH => p_wp(a, me, PATH_FROM_NORTH_TO_SOUTH),
            EVENT_HAULER_YELL_HIGH => {
                if let Some(e) = eng {
                    p_talk(a, e, 1, None);
                }
            }
            EVENT_HAULER_YELL_SEPULCHER => {
                if let Some(e) = eng {
                    p_talk(a, e, 2, None);
                }
            }
            EVENT_HAULER_YELL_FRONT => {
                if let Some(e) = eng {
                    p_talk(a, e, 3, None);
                }
                p_cast(a, me, me, SPELL_EJECT_PASSENGERS_3_8, false);
                let bits = UnitFlags3::UNTARGETABLE_FROM_UI.bits();
                p_note(a, "set_unit_flag3", format!("target={me} flags={bits}"));
            }
            _ => {}
        }
    }
}

/// C++ `npc_silverpine_horde_hauler` (`zone_silverpine_forest.cpp:85-213`).
fn horde_hauler_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => sched(me, EVENT_HAULER_START_PATH, 8_000),
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.guid_slots[0] = ObjectGuid::EMPTY;
        }),
        CH::MoveInLineOfSight => {
            if let Some(g) = near_actor(ctx, 15.0, |a| {
                a.is_creature && a.is_alive && a.entry == NPC_HORDE_ENGINEER_HAULER
            })
            .map(|a| a.guid)
            {
                with_state(me, |st| st.guid_slots[1] = g);
            }
        }
        CH::SetGuidData
            if ctx.data_id == NPC_HORDE_ENGINEER_HAULER
                || ctx.data_guid.entry() == NPC_HORDE_ENGINEER_HAULER =>
        {
            with_state(me, |st| st.guid_slots[1] = ctx.data_guid);
        }
        CH::PassengerBoarded => hauler_passenger(ctx),
        CH::WaypointReached if path_id(ctx) == PATH_FROM_NORTH_TO_SOUTH => {
            match ctx.movement_point_id {
                WAYPOINT_ON_FORSAKEN_HIGH => sched(me, EVENT_HAULER_YELL_HIGH, 1_000),
                WAYPOINT_ON_SEPULCHER => sched(me, EVENT_HAULER_YELL_SEPULCHER, 1_000),
                WAYPOINT_ON_FORSAKEN_FRONT => sched(me, EVENT_HAULER_YELL_FRONT, 1_000),
                WAYPOINT_ON_DESPAWN_POINT_SOUTH => {
                    ctx.push_action(Act::DespawnSelf { delay_ms: 1_000 })
                }
                _ => {}
            }
        }
        CH::UpdateAi => hauler_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_fallen_human` (`zone_silverpine_forest.cpp:978-1054`).
#[allow(clippy::unreadable_literal)]
fn fallen_human_ai(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::Reset => with_state(me, |st| {
            st.set_flag(0, false);
            st.clear_events();
        }),
        CH::DoAction => {
            let a = &mut ctx.actions;
            match ctx.action_id {
                ACTION_RISE_DURING_RAISE => {
                    p_note(
                        a,
                        "set_ai_anim_kit",
                        format!("target={me} kit={ANIMKIT_FALLEN_HUMAN}"),
                    );
                    sched(me, EVENT_ASCEND, 1_000);
                }
                ACTION_DESCEND_AFTER_RAISE => {
                    p_walk(a, me, false);
                    p_note(
                        a,
                        "set_ai_anim_kit",
                        format!("target={me} kit={ANIMKIT_RESET}"),
                    );
                    p_note(a, "move_fall", format!("target={me}"));
                    sched(me, EVENT_TRANSFORM_INTO_FORSAKEN, 1_000);
                }
                _ => {}
            }
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| st.update_events(ctx.diff_ms));
            for ev in due {
                match ev {
                    EVENT_ASCEND => {
                        let a = &mut ctx.actions;
                        p_walk(a, me, true);
                        let dst = Position::xyz(pos.x, pos.y, pos.z + 3.5);
                        p_move(a, me, POINT_BEING_RISEN, dst);
                    }
                    EVENT_TRANSFORM_INTO_FORSAKEN => {
                        let already = with_state(me, |st| {
                            let done = st.has_flag(0);
                            if !done {
                                st.set_flag(0, true);
                                st.schedule_event(EVENT_FACE_TOWARDS_SYLVANAS, 1_500);
                            }
                            done
                        });
                        if already {
                            return;
                        }
                        p_cast(
                            &mut ctx.actions,
                            me,
                            me,
                            SPELL_FORSAKEN_TROOPER_MS_COMETH,
                            false,
                        );
                    }
                    EVENT_FACE_TOWARDS_SYLVANAS => {
                        let dst = Position::new(pos.x, pos.y, pos.z, 0.706837);
                        p_move(&mut ctx.actions, me, POINT_ID_FACING, dst);
                        sched(me, EVENT_EMOTE_TO_SYLVANAS, 2_500);
                    }
                    EVENT_EMOTE_TO_SYLVANAS => {
                        let a = &mut ctx.actions;
                        p_emote(a, me, EMOTE_ONESHOT_SALUTE);
                        a.push(Act::DespawnSelf { delay_ms: 80_000 });
                    }
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_sylvanas_windrunner_high_command`
/// (`zone_silverpine_forest.cpp:1156-1189`).
fn sylvanas_high_command_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            p_cast(
                &mut ctx.actions,
                me,
                me,
                SPELL_SUMMON_FORSAKEN_WARHORSE,
                false,
            );
        }
        CH::JustSummoned => {
            let Some(sg) = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    let e = if a.entry != 0 {
                        a.entry
                    } else {
                        a.guid.entry()
                    };
                    e == NPC_FORSAKEN_WARHORSE_SERVERSIDE
                })
                .map(|a| a.guid)
            else {
                return;
            };
            let spell = if ctx.creature.has_aura(SPELL_APPLY_INVIS_ZONE_1) {
                SPELL_APPLY_INVIS_ZONE_1
            } else {
                SPELL_APPLY_INVIS_ZONE_4
            };
            p_cast(&mut ctx.actions, sg, sg, spell, true);
        }
        CH::QuestReward if ctx.quest_id == QUEST_NO_ESCAPE => {
            if let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) {
                p_cast(
                    &mut ctx.actions,
                    pg,
                    pg,
                    SPELL_DESPAWN_ALL_SUMMONS_AGATHA,
                    true,
                );
            }
        }
        _ => {}
    }
}

/// C++ `npc_silverpine_deathstalker` (`zone_silverpine_forest.cpp:1192-1203`).
fn deathstalker_ai(ctx: &mut Ctx, hook: CH) {
    if hook == CH::JustAppeared {
        let me = ctx.creature.guid;
        p_energy_100(&mut ctx.actions, me);
    }
}

/// Register all `18` Silverpine Forest Shard A non-spell world scripts into `reg`.
pub(crate) fn register_silverpine_a(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, JustAppeared as Ja, JustSummoned as Js,
        MoveInLineOfSight as Los, PassengerBoarded as Pb, QuestReward as Qr, Reset as Rs,
        SetGuidData as Sg, UpdateAi as Ua, WaypointReached as Wr,
    };
    reg.register_creature_script(
        "npc_silverpine_horde_hauler",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Rs, Los, Sg, Pb, Wr, Ua, Cr], horde_hauler_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_fallen_human",
        CreatureScriptHandlerLikeCpp::new(&[Rs, Da, Ua, Cr], fallen_human_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_sylvanas_windrunner_high_command",
        CreatureScriptHandlerLikeCpp::new(&[Ja, Js, Qr], sylvanas_high_command_ai),
    );
    reg.register_creature_script(
        "npc_silverpine_deathstalker",
        CreatureScriptHandlerLikeCpp::new(&[Ja], deathstalker_ai),
    );
    super::silverpine_a2::register_silverpine_a2(reg);
    super::silverpine_a3::register_silverpine_a3(reg);
    super::silverpine_a4::register_silverpine_a4(reg);
}
