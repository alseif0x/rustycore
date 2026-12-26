// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest (`p255-silverpine-b`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 `EasternKingdoms/zone_silverpine_forest.cpp` (part 3 of 4):
//! Fenris Isle Agatha, Hillsbrad Refugee, Forsaken Trooper, and Worgen Sentry (`4`).

use std::f32::consts::FRAC_PI_2;

use wow_constants::unit::{Gender, NPCFlags1, UnitFlags};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::silverpine_b1::{
    NPC_AGATHA_FENRIS, POINT_ID_FACING, REACT_ASSIST, REACT_PASSIVE, SCRIPT_NAMES_SILVERPINE_B,
    SPELL_GENERAL_TRIGGER_84079, SPELL_GENERAL_TRIGGER_84107, p_cast, p_follow, p_move, p_note,
    p_react, p_talk, p_uflags, reg_creatures, resolve_summoner, resolve_victim,
    update_events_when_in_combat,
};

// ---- Fenris Isle: Agatha (`:4082-4344`) ----
const SPELL_SUMMON_AGATHA_FENRIS: u32 = 83_982;
const SPELL_DESPAWN_ALL_SUMMONS_AGATHA: u32 = 84_011;
const SPELL_MARK_MASTER_AS_DESUMMONED: u32 = 80_929;
const SPELL_AGATHA_BROADCAST: u32 = 83_978;
const SPELL_DOOMHOWL: u32 = 84_012;
const SPELL_UNHOLY_DARKNESS: u32 = 84_013;
const SPELL_UNHOLY_SMITE: u32 = 84_014;
const SPELL_GENERAL_TRIGGER_84114: u32 = 84_114;
const SPELL_ARMORE_CAMERA_1: u32 = 84_112;
const SPELL_ARMORE_CAMERA_4: u32 = 84_111;
const SPELL_RIDE_REVERSE_CAST_NO_ESCAPE: u32 = 84_109;
const EVENT_AGATHA_CHECK_PLAYER_HEALTH: u32 = 1;
const EVENT_UNHOLY_SMITE: u32 = 2;
const EVENT_DOOMHOWL: u32 = 3;
const EVENT_FLEE_FROM_FENRIS: u32 = 4;
const TALK_AGATHA_BROADCAST: u8 = 0;
const TALK_AGATHA_PRE_EVENT: u8 = 2;
const TALK_AGATHA_POST_EVENT1: u8 = 3;
const TALK_AGATHA_POST_EVENT2: u8 = 4;
const PATH_AGATHA_TO_FORSAKEN: u32 = 3_596_080;
const WAYPOINT_SPEED_UP: u32 = 14;
const WAYPOINT_ARRIVED_TO_FORSAKEN: u32 = 19;
const POINT_AGATHA_BACK_FRONTYARD: u32 = 1;
const FLAG_AGATHA_SCENE_STARTED: u8 = 0;

// ---- Hillsbrad Refugee & Forsaken Trooper (`:4478-4646`) ----
const QUEST_RISE_FORSAKEN: u32 = 27_097;
const SPELL_RISE_FORSAKEN_FENRIS: u32 = 83_993;
const SPELL_TROOPER_MASTERSCRIPT_FENRIS: u32 = 83_997;
const SPELL_NOTIFY_AGATHA_FENRIS: u32 = 83_990;
const SPELL_LORDAERON_MIGHT: u32 = 87_104;
const EVENT_LORDAERON_MIGHT: u32 = 1;
const EVENT_REFUGEE_JUST_RISEN: u32 = 1;
const TALK_REFUGEE_JUST_RISEN: u8 = 0;
const DISPLAY_MALE_01_F: u32 = 33_978;
const DISPLAY_MALE_02_F: u32 = 33_979;
const DISPLAY_MALE_03_F: u32 = 33_980;
const DISPLAY_MALE_04_F: u32 = 33_981;
const DISPLAY_FEMALE_01_F: u32 = 33_982;
const DISPLAY_FEMALE_02_F: u32 = 33_983;
const DISPLAY_FEMALE_03_F: u32 = 33_984;
const DISPLAY_FEMALE_04_F: u32 = 33_985;
const DISPLAY_MALE_01_D_F: u32 = 33_986;
const DISPLAY_MALE_02_D_F: u32 = 33_987;
const DISPLAY_MALE_03_D_F: u32 = 33_988;
const DISPLAY_MALE_04_D_F: u32 = 33_989;
const DISPLAY_FEMALE_01_D_F: u32 = 33_991;
const DISPLAY_FEMALE_02_D_F: u32 = 33_992;
const DISPLAY_FEMALE_03_D_F: u32 = 33_993;
const DISPLAY_FEMALE_04_D_F: u32 = 33_994;

// ---- Worgen Sentry (`:4648-4703`) ----
const SPELL_BATTLE_ROAR: u32 = 6_507;
const SPELL_UNDYING_FRENZY: u32 = 80_515;
const EVENT_UNDYING_FRENZY: u32 = 1;
const TALK_SENTRY_WARNING: u8 = 0;

fn path_id(ctx: &Ctx) -> u32 {
    if ctx.data_id == 0 {
        ctx.movement_type
    } else {
        ctx.data_id
    }
}

fn agatha_back_frontyard_pos() -> Position {
    Position::xyz(982.57, 671.04, 77.298)
}

fn agatha_set_event_no_escape(ctx: &mut Ctx, summoner: ObjectGuid) {
    let me = ctx.creature.guid;
    let started = with_state(me, |st| {
        if st.has_flag(FLAG_AGATHA_SCENE_STARTED) {
            return false;
        }
        st.set_flag(FLAG_AGATHA_SCENE_STARTED, true);
        true
    });
    if !started {
        return;
    }
    let a = &mut ctx.actions;
    p_uflags(
        a,
        me,
        UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC,
        false,
    );
    p_react(a, me, REACT_PASSIVE);
    p_move(
        a,
        me,
        POINT_AGATHA_BACK_FRONTYARD,
        agatha_back_frontyard_pos(),
    );
    p_talk(a, me, TALK_AGATHA_PRE_EVENT, Some(summoner));
}

fn agatha_spell_hit(ctx: &mut Ctx) {
    let (me, sid) = (ctx.creature.guid, ctx.spell_id);
    let state = with_state(me, |st| {
        let s = resolve_summoner(ctx, st.guid_slots[0])?;
        let started = st.has_flag(FLAG_AGATHA_SCENE_STARTED);
        if sid == SPELL_ARMORE_CAMERA_4 {
            st.schedule_event(EVENT_FLEE_FROM_FENRIS + 1, 1_000);
        } else if sid == SPELL_GENERAL_TRIGGER_84079 {
            st.schedule_event(EVENT_FLEE_FROM_FENRIS + 2, 1_000);
        }
        Some((s, started))
    });
    let Some((summoner, started)) = state else {
        return;
    };
    match sid {
        SPELL_AGATHA_BROADCAST if !started => {
            p_talk(&mut ctx.actions, me, TALK_AGATHA_BROADCAST, Some(summoner));
        }
        SPELL_GENERAL_TRIGGER_84114 if !started => agatha_set_event_no_escape(ctx, summoner),
        SPELL_GENERAL_TRIGGER_84107 => {
            p_cast(&mut ctx.actions, me, summoner, SPELL_ARMORE_CAMERA_1, true);
        }
        SPELL_DESPAWN_ALL_SUMMONS_AGATHA => {
            p_cast(
                &mut ctx.actions,
                me,
                me,
                SPELL_MARK_MASTER_AS_DESUMMONED,
                false,
            );
        }
        _ => {}
    }
}

fn agatha_exec_event(
    ctx: &mut Ctx,
    ev: u32,
    summoner: ObjectGuid,
    victim: Option<ObjectGuid>,
    need_heal: bool,
) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let a = &mut ctx.actions;
    match ev {
        EVENT_AGATHA_CHECK_PLAYER_HEALTH if need_heal => {
            p_cast(a, me, summoner, SPELL_UNHOLY_DARKNESS, false);
        }
        EVENT_DOOMHOWL => {
            if let Some(v) = victim {
                p_cast(a, me, v, SPELL_DOOMHOWL, false);
            }
        }
        EVENT_UNHOLY_SMITE => {
            if let Some(v) = victim {
                p_cast(a, me, v, SPELL_UNHOLY_SMITE, false);
            }
        }
        x if x == EVENT_FLEE_FROM_FENRIS + 1 => {
            p_move(
                a,
                me,
                POINT_ID_FACING,
                Position::new(pos.x, pos.y, pos.z, 3.159_046),
            );
            p_talk(a, me, TALK_AGATHA_POST_EVENT1, Some(summoner));
        }
        x if x == EVENT_FLEE_FROM_FENRIS + 2 => {
            p_cast(a, me, summoner, SPELL_RIDE_REVERSE_CAST_NO_ESCAPE, true);
            p_talk(a, me, TALK_AGATHA_POST_EVENT2, Some(summoner));
            if summoner.is_player() {
                a.push(Act::KillCredit {
                    player: summoner,
                    creature_entry: NPC_AGATHA_FENRIS,
                });
            }
            p_note(
                a,
                "set_disable_gravity",
                format!("target={me} disabled=true"),
            );
            p_note(a, "set_can_fly", format!("target={me} enabled=true"));
            p_note(
                a,
                "set_speed",
                format!("target={me} move_type=run rate=7.7937083"),
            );
            a.push(Act::StartWaypoint {
                target: me,
                path_id: PATH_AGATHA_TO_FORSAKEN,
                repeat: false,
            });
        }
        x if x == EVENT_FLEE_FROM_FENRIS + 3 => {
            p_note(a, "exit_vehicle", format!("passenger={summoner}"));
            p_note(
                a,
                "set_speed",
                format!("target={me} move_type=run rate=1.14286"),
            );
            p_follow(a, me, summoner, 3.0, FRAC_PI_2);
            p_uflags(
                a,
                me,
                UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC,
                false,
            );
            p_react(a, me, REACT_ASSIST);
        }
        _ => {}
    }
}

fn agatha_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        let invalid = ctx.actor.as_ref().is_some_and(|a| {
            a.guid == summoner
                && (!a.is_alive
                    || a.map_id != ctx.creature.map_id
                    || !a.has_aura(SPELL_SUMMON_AGATHA_FENRIS))
        });
        if invalid {
            return Some((true, summoner, ObjectGuid::EMPTY, Vec::new()));
        }
        let due = st.update_events(ctx.diff_ms);
        for &ev in &due {
            match ev {
                EVENT_AGATHA_CHECK_PLAYER_HEALTH => {
                    st.schedule_event(EVENT_AGATHA_CHECK_PLAYER_HEALTH, 1_000);
                }
                EVENT_DOOMHOWL => st.schedule_event(EVENT_DOOMHOWL, rng_range(14_000, 18_000)),
                EVENT_UNHOLY_SMITE => {
                    st.schedule_event(EVENT_UNHOLY_SMITE, rng_range(4_000, 6_000));
                }
                x if x == EVENT_FLEE_FROM_FENRIS + 3 => {
                    st.set_flag(FLAG_AGATHA_SCENE_STARTED, false);
                }
                _ => {}
            }
        }
        Some((false, summoner, st.guid_slots[1], due))
    });
    let Some((despawn, summoner, cached_v, due)) = step else {
        return;
    };
    if despawn {
        ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
        let _ = cleanup_state(me);
        return;
    }
    let need_heal = ctx
        .actor
        .as_ref()
        .is_some_and(|a| a.guid == summoner && a.max_health > 0 && a.health_pct() < 75.0);
    let victim = resolve_victim(ctx, cached_v, Some(summoner));
    for ev in due {
        agatha_exec_event(ctx, ev, summoner, victim, need_heal);
    }
}

/// C++ `npc_silverpine_agatha_fenris_isle` (`zone_silverpine_forest.cpp:4122-4344`).
fn agatha_fenris_isle_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => {
            if let Some(s) = ctx.actor.as_ref() {
                let sg = s.guid;
                with_state(me, |st| st.guid_slots[0] = sg);
            }
        }
        CH::JustAppeared => {
            let owner = with_state(me, |st| {
                st.schedule_event(EVENT_AGATHA_CHECK_PLAYER_HEALTH, 1_000);
                resolve_summoner(ctx, st.guid_slots[0])
            });
            let a = &mut ctx.actions;
            p_react(a, me, REACT_ASSIST);
            a.push(Act::SetNpcFlags {
                target: me,
                flags: NPCFlags1::NONE.bits(),
            });
            if let Some(og) = owner {
                p_follow(a, me, og, 3.0, FRAC_PI_2);
            }
        }
        CH::SpellHit => agatha_spell_hit(ctx),
        CH::WaypointReached if path_id(ctx) == PATH_AGATHA_TO_FORSAKEN => {
            if ctx.movement_point_id == WAYPOINT_SPEED_UP {
                p_note(
                    &mut ctx.actions,
                    "set_speed",
                    format!("target={me} move_type=run rate=15.880999"),
                );
            } else if ctx.movement_point_id == WAYPOINT_ARRIVED_TO_FORSAKEN {
                with_state(me, |st| st.schedule_event(EVENT_FLEE_FROM_FENRIS + 3, 100));
            }
        }
        CH::Reset => {
            let owner = with_state(me, |st| {
                st.cancel_event(EVENT_UNHOLY_SMITE);
                st.cancel_event(EVENT_DOOMHOWL);
                st.guid_slots[1] = ObjectGuid::EMPTY;
                resolve_summoner(ctx, st.guid_slots[0])
            });
            if let Some(og) = owner {
                p_follow(&mut ctx.actions, me, og, 3.0, FRAC_PI_2);
            }
        }
        CH::JustEngagedWith => {
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.guid_slots[1] = v;
                st.schedule_event(EVENT_UNHOLY_SMITE, 500);
                st.schedule_event(EVENT_DOOMHOWL, rng_range(2_000, 3_000));
            });
        }
        CH::UpdateAi => agatha_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_hillsbrad_refugee` (`zone_silverpine_forest.cpp:4490-4549`).
fn hillsbrad_refugee_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, EntityState::clear_events),
        CH::SpellHit if ctx.spell_id == SPELL_RISE_FORSAKEN_FENRIS => {
            let a = &mut ctx.actions;
            p_cast(a, me, me, SPELL_TROOPER_MASTERSCRIPT_FENRIS, false);
            a.push(Act::DespawnSelf { delay_ms: 2_000 });
        }
        CH::JustDied => {
            if let Some(p) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.has_active_quest(QUEST_RISE_FORSAKEN))
            {
                let pg = p.guid;
                p_cast(&mut ctx.actions, me, pg, SPELL_NOTIFY_AGATHA_FENRIS, true);
            }
        }
        CH::JustEngagedWith => {
            with_state(me, |st| {
                st.schedule_event(EVENT_LORDAERON_MIGHT, rng_range(3_000, 8_000));
            });
        }
        CH::UpdateAi => {
            let in_combat = ctx.creature.in_combat;
            let due = with_state(me, |st| {
                let evs = update_events_when_in_combat(st, ctx.diff_ms, in_combat);
                for &ev in &evs {
                    if ev == EVENT_LORDAERON_MIGHT {
                        st.schedule_event(EVENT_LORDAERON_MIGHT, rng_range(15_000, 18_000));
                    }
                }
                evs
            });
            for ev in due {
                if ev == EVENT_LORDAERON_MIGHT {
                    p_cast(&mut ctx.actions, me, me, SPELL_LORDAERON_MIGHT, false);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_forsaken_trooper_fenris_isle` (`zone_silverpine_forest.cpp:4569-4646`).
fn forsaken_trooper_fenris_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => {
            if !ctx.actor.as_ref().is_some_and(|a| a.is_creature) {
                return;
            }
            let default_disp = if ctx.creature.gender == Gender::Male as u8 {
                DISPLAY_MALE_01_D_F
            } else {
                DISPLAY_FEMALE_01_D_F
            };
            let display_id = match ctx.data_value {
                DISPLAY_MALE_01_F => DISPLAY_MALE_01_D_F,
                DISPLAY_MALE_02_F => DISPLAY_MALE_02_D_F,
                DISPLAY_MALE_03_F => DISPLAY_MALE_03_D_F,
                DISPLAY_MALE_04_F => DISPLAY_MALE_04_D_F,
                DISPLAY_FEMALE_01_F => DISPLAY_FEMALE_01_D_F,
                DISPLAY_FEMALE_02_F => DISPLAY_FEMALE_02_D_F,
                DISPLAY_FEMALE_03_F => DISPLAY_FEMALE_03_D_F,
                DISPLAY_FEMALE_04_F => DISPLAY_FEMALE_04_D_F,
                _ => default_disp,
            };
            with_state(me, |st| st.schedule_event(EVENT_REFUGEE_JUST_RISEN, 1_000));
            let a = &mut ctx.actions;
            p_uflags(
                a,
                me,
                UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC,
                true,
            );
            p_react(a, me, REACT_PASSIVE);
            a.push(Act::SetDisplayId {
                target: me,
                display_id,
            });
            a.push(Act::DespawnSelf { delay_ms: 4_000 });
        }
        CH::Reset => with_state(me, EntityState::clear_events),
        CH::UpdateAi => {
            let due = with_state(me, |st| st.update_events(ctx.diff_ms));
            for ev in due {
                if ev == EVENT_REFUGEE_JUST_RISEN {
                    p_talk(&mut ctx.actions, me, TALK_REFUGEE_JUST_RISEN, None);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_worgen_sentry` (`zone_silverpine_forest.cpp:4659-4703`).
fn worgen_sentry_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.guid_slots[0] = ObjectGuid::EMPTY;
        }),
        CH::JustDied => p_talk(&mut ctx.actions, me, TALK_SENTRY_WARNING, None),
        CH::JustEngagedWith => {
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.guid_slots[0] = v;
                st.schedule_event(EVENT_UNDYING_FRENZY, 3_000);
            });
            p_cast(&mut ctx.actions, me, me, SPELL_BATTLE_ROAR, false);
        }
        CH::UpdateAi => {
            let in_combat = ctx.creature.in_combat;
            let (due, cached_v) = with_state(me, |st| {
                let evs = update_events_when_in_combat(st, ctx.diff_ms, in_combat);
                for &ev in &evs {
                    if ev == EVENT_UNDYING_FRENZY {
                        st.schedule_event(EVENT_UNDYING_FRENZY, rng_range(10_000, 12_000));
                    }
                }
                (evs, st.guid_slots[0])
            });
            let victim = resolve_victim(ctx, cached_v, None);
            for ev in due {
                if ev == EVENT_UNDYING_FRENZY
                    && let Some(v) = victim
                {
                    p_cast(&mut ctx.actions, me, v, SPELL_UNDYING_FRENZY, false);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Agatha, Hillsbrad Refugee, Forsaken Trooper, and Worgen Sentry (`4`).
pub(super) fn register_fenris_isle_creatures(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, IsSummonedBy as Is, JustAppeared as Ja, JustDied as Jd,
        JustEngagedWith as Je, Reset as Rs, SpellHit as Sh, UpdateAi as Ua, WaypointReached as Wr,
    };
    let n = SCRIPT_NAMES_SILVERPINE_B;
    reg_creatures(
        reg,
        &[
            (
                n[9],
                &[Ja, Is, Sh, Wr, Rs, Je, Ua, Cr],
                agatha_fenris_isle_ai,
            ),
            (n[10], &[Rs, Sh, Jd, Je, Ua, Cr], hillsbrad_refugee_ai),
            (n[11], &[Is, Rs, Ua, Cr], forsaken_trooper_fenris_ai),
            (n[12], &[Rs, Jd, Je, Ua, Cr], worgen_sentry_ai),
        ],
    );
}
