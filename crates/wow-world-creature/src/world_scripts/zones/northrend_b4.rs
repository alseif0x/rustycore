// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard D / `northrend_b`, part 4):
//! - `zone_storm_peaks.cpp` (part 2, `3`): `npc_brann_bronzebeard_keystone`,
//!   `npc_wild_wyrm`, `npc_king_jokkum_vehicle`.

use wow_constants::object::TempSummonType;
use wow_constants::unit::{NPCFlags1, UnitFlags};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state,
    with_world_script_state_mut_like_cpp as with_state,
};
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::northrend_b1::{
    EFFECT_MOTION_TYPE, POINT_MOTION_TYPE, WAYPOINT_MOTION_TYPE, cast, despawn_self,
    health_below_pct, move_point, note, pos4, set_facing, summon, talk, unit_entry,
};

// ---- Storm Peaks: Brann Bronzebeard Keystone (`zone_storm_peaks.cpp:259-430`) ----
const NPC_BRANN_BRONZEBEARD: u32 = 31_810;
const NPC_A_DISTANT_VOICE: u32 = 31_814;
const OBJECT_TOL_SIGNAL_1: u32 = 193_590;
const OBJECT_TOL_SIGNAL_5: u32 = 193_594;
const SPELL_RESURRECTION: u32 = 58_854;
const SAY_BRANN_1: u8 = 0;
const SAY_BRANN_2: u8 = 1;
const SAY_BRANN_3: u8 = 2;
const SAY_VOICE_1: u8 = 0;
const EMOTE_ONESHOT_NONE: u32 = 0;
const EMOTE_STATE_WORK_MINING: u32 = 233;
const EVENT_BRANN_1: u32 = 3;
const EVENT_BRANN_2: u32 = 4;
const EVENT_BRANN_3: u32 = 5;
const EVENT_BRANN_4: u32 = 6;
const EVENT_BRANN_5: u32 = 7;
const EVENT_BRANN_8: u32 = 10;
const EVENT_BRANN_9: u32 = 11;
const EVENT_BRANN_10: u32 = 12;
const EVENT_BRANN_11: u32 = 13;
const EVENT_BRANN_12: u32 = 14;
const EVENT_BRANN_13: u32 = 15;

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const BRANN_VOICE_SPAWN: (f32, f32, f32, f32) = (7863.43, -1396.585, 1538.076, 2.949606);

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
const BRANN_TOL_SIGNALS: [(u32, (f32, f32, f32, f32)); 5] = [
    (193_590, (7860.273, -1383.622, 1538.302, -1.658062)),
    (193_591, (7875.67, -1387.266, 1538.323, -2.373644)),
    (193_592, (7879.212, -1401.175, 1538.279, 2.967041)),
    (193_593, (7868.944, -1411.18, 1538.213, 2.111848)),
    (193_594, (7855.11, -1406.839, 1538.42, 1.151916)),
];

// ---- Storm Peaks: Wild Wyrm (`zone_storm_peaks.cpp:436-724`) ----
const PATH_WILD_WYRM: u32 = (30_275 * 10) << 3;
const SPELL_PLAYER_MOUNT_WYRM: u32 = 56_672;
const SPELL_SPEAR_OF_HODIR: u32 = 56_671;
const SPELL_GRIP: u32 = 56_689;
const SPELL_GRAB_ON: u32 = 60_533;
const SPELL_DODGE_CLAWS: u32 = 56_704;
const SPELL_THRUST_SPEAR: u32 = 56_690;
const SPELL_MIGHTY_SPEAR_THRUST: u32 = 60_586;
const SPELL_CLAW_SWIPE_PERIODIC: u32 = 60_689;
const SPELL_FULL_HEAL_MANA: u32 = 32_432;
const SPELL_LOW_HEALTH_TRIGGER: u32 = 60_596;
const SPELL_EJECT_PASSENGER_1: u32 = 60_603;
const SPELL_PRY_JAWS_OPEN: u32 = 56_706;
const SPELL_FATAL_STRIKE: u32 = 60_587;
const SPELL_JAWS_OF_DEATH_PERIODIC: u32 = 56_692;
const SPELL_FLY_STATE_VISUAL: u32 = 60_865;
const SPELL_WYRM_KILL_CREDIT: u32 = 56_703;
const SPELL_FALLING_DRAGON_FEIGN_DEATH: u32 = 55_795;
const SPELL_EJECT_ALL_PASSENGERS: u32 = 50_630;
const SAY_SWIPE: u8 = 0;
const SAY_DODGED: u8 = 1;
const SAY_PHASE_2: u8 = 2;
const SAY_GRIP_WARN: u8 = 3;
const SAY_STRIKE_MISS: u8 = 4;
const ACTION_CLAW_SWIPE_WARN: i32 = 1;
const ACTION_CLAW_SWIPE_DODGE: i32 = 2;
const ACTION_GRIP_FAILING: i32 = 3;
const ACTION_GRIP_LOST: i32 = 4;
const ACTION_FATAL_STRIKE_MISS: i32 = 5;
const POINT_START_FIGHT: u32 = 1;
const POINT_FALL: u32 = 2;
const SEAT_INITIAL: i8 = 0;
const PHASE_INITIAL: u8 = 0;
const PHASE_MOUTH: u8 = 1;
const PHASE_DEAD: u8 = 2;
const EV_WYRM_START_PATH: u32 = 1;
const EV_WYRM_CHECK_LOW_HP: u32 = 2;
const EV_WYRM_ENTER_DEAD: u32 = 3;

const WYRM_CONTROL_SPELLS: [[u32; 4]; 3] = [
    [
        SPELL_GRAB_ON,
        SPELL_DODGE_CLAWS,
        SPELL_THRUST_SPEAR,
        SPELL_MIGHTY_SPEAR_THRUST,
    ],
    [SPELL_PRY_JAWS_OPEN, 0, SPELL_FATAL_STRIKE, 0],
    [0, 0, 0, 0],
];

// ---- Storm Peaks: King Jokkum Vehicle (`zone_storm_peaks.cpp:730-842`) ----
const PATH_JOKKUM: u32 = 16_577_600;
const SAY_HOLD_ON: u8 = 0;
const SAY_JOKKUM_1: u8 = 1;
const SAY_JOKKUM_2: u8 = 2;
const SPELL_JOKKUM_KILL_CREDIT: u32 = 56_545;
const SPELL_PLAYER_CAST_VERANUS_SUMMON: u32 = 56_650;
const EVENT_KROLMIR_1: u32 = 16;
const EVENT_KROLMIR_2: u32 = 17;
const FLAG_JOKKUM_PATH_END: u8 = 0;

fn brann_spawn_signal(ctx: &mut Ctx, idx: usize) {
    let (entry, coords) = BRANN_TOL_SIGNALS[idx];
    ctx.push_action(Act::SpawnGameObject {
        summoner: ctx.creature.guid,
        entry,
        position: pos4(coords),
        despawn_secs: 0,
    });
}

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
fn brann_handle_intro(ctx: &mut Ctx, ev: u32, player: ObjectGuid, voice: ObjectGuid) {
    let me = ctx.creature.guid;
    match ev {
        EVENT_BRANN_1 => {
            if !player.is_empty() {
                talk(ctx, me, SAY_BRANN_1, Some(player));
            }
            ctx.push_action(Act::SetNpcFlags {
                target: me,
                flags: 0,
            });
            let removed = (NPCFlags1::GOSSIP | NPCFlags1::QUEST_GIVER).bits();
            note(
                ctx,
                "remove_npc_flags",
                format!("target={me} flags={removed}"),
            );
            summon(
                ctx,
                NPC_A_DISTANT_VOICE,
                pos4(BRANN_VOICE_SPAWN),
                49_000,
                TempSummonType::TimedOrDeadDespawn,
            );
            with_state(me, |st| st.schedule_event(EVENT_BRANN_2, 4_000));
        }
        EVENT_BRANN_2 => {
            ctx.push_action(Act::SetWalk {
                target: me,
                walk: true,
            });
            move_point(ctx, me, 0, Position::xyz(7861.488, -1396.376, 1534.059));
            with_state(me, |st| st.schedule_event(EVENT_BRANN_3, 6_000));
        }
        EVENT_BRANN_3 => {
            ctx.push_action(Act::Emote {
                target: me,
                emote_id: EMOTE_STATE_WORK_MINING,
            });
            with_state(me, |st| st.schedule_event(EVENT_BRANN_4, 6_000));
        }
        EVENT_BRANN_4 => {
            ctx.push_action(Act::Emote {
                target: me,
                emote_id: EMOTE_ONESHOT_NONE,
            });
            if !voice.is_empty() {
                cast(ctx, voice, voice, SPELL_RESURRECTION, false);
                if !player.is_empty() {
                    talk(ctx, voice, SAY_VOICE_1, Some(player));
                }
            }
            brann_spawn_signal(ctx, 0);
            with_state(me, |st| st.schedule_event(EVENT_BRANN_5, 6_000));
        }
        EVENT_BRANN_5..=EVENT_BRANN_8 => {
            let idx = (ev - EVENT_BRANN_4) as usize;
            if !player.is_empty() && !voice.is_empty() {
                talk(ctx, voice, idx as u8, Some(player));
            }
            brann_spawn_signal(ctx, idx);
            with_state(me, |st| st.schedule_event(ev + 1, 6_000));
        }
        _ => {}
    }
}

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
fn brann_handle_finale(ctx: &mut Ctx, ev: u32, player: ObjectGuid, voice: ObjectGuid) {
    let me = ctx.creature.guid;
    match ev {
        EVENT_BRANN_9 => {
            if !voice.is_empty() {
                cast(ctx, voice, voice, SPELL_RESURRECTION, false);
            }
            with_state(me, |st| st.schedule_event(EVENT_BRANN_10, 6_000));
        }
        EVENT_BRANN_10 => {
            if !player.is_empty() {
                talk(ctx, me, SAY_BRANN_2, Some(player));
                let entry = unit_entry(&ctx.creature);
                let credit = if entry == 0 {
                    NPC_BRANN_BRONZEBEARD
                } else {
                    entry
                };
                ctx.push_action(Act::KillCredit {
                    player,
                    creature_entry: credit,
                });
            }
            with_state(me, |st| st.schedule_event(EVENT_BRANN_11, 6_000));
        }
        EVENT_BRANN_11 => {
            set_facing(ctx, me, 2.932153);
            if !player.is_empty() {
                talk(ctx, me, SAY_BRANN_3, Some(player));
            }
            let gos = with_state(me, |st| std::mem::take(&mut st.tracked_guids));
            for go_guid in gos {
                ctx.push_action(Act::DespawnGameObject {
                    go_guid,
                    delay_secs: 0,
                });
            }
            with_state(me, |st| st.schedule_event(EVENT_BRANN_12, 6_000));
        }
        EVENT_BRANN_12 => {
            note(ctx, "motion_clear", format!("target={me}"));
            ctx.push_action(Act::SetWalk {
                target: me,
                walk: false,
            });
            move_point(ctx, me, 0, Position::xyz(7799.908, -1413.561, 1534.829));
            with_state(me, |st| st.schedule_event(EVENT_BRANN_13, 10_000));
        }
        EVENT_BRANN_13 => {
            ctx.push_action(Act::KillUnit { target: me });
            despawn_self(ctx, 0);
        }
        _ => {}
    }
}

/// C++ `npc_brann_bronzebeard_keystone` (`zone_storm_peaks.cpp:293-430`).
pub(super) fn brann_keystone(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            (st.guid_slots[0], st.guid_slots[1]) = (ObjectGuid::EMPTY, ObjectGuid::EMPTY);
            st.clear_tracked_guids();
        }),
        CH::GossipSelect => {
            ctx.handled = false;
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            ctx.push_action(Act::CloseGossipMenu { player: pg });
            with_state(me, |st| {
                st.guid_slots[0] = pg;
                st.schedule_event(EVENT_BRANN_1, 100);
            });
        }
        CH::JustSummoned => {
            if let Some((sg, se)) = ctx.actor.as_ref().map(|a| (a.guid, unit_entry(a))) {
                with_state(me, |st| {
                    if se == NPC_A_DISTANT_VOICE {
                        st.guid_slots[1] = sg;
                    } else if (OBJECT_TOL_SIGNAL_1..=OBJECT_TOL_SIGNAL_5).contains(&se) {
                        st.track_guid_once(sg);
                    }
                });
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            let entry = g.entry();
            with_state(me, |st| {
                if ctx.data_id == 1 || entry == NPC_A_DISTANT_VOICE {
                    st.guid_slots[1] = g;
                } else if ctx.data_id == 2
                    || (OBJECT_TOL_SIGNAL_1..=OBJECT_TOL_SIGNAL_5).contains(&entry)
                {
                    st.track_guid_once(g);
                }
            });
        }
        CH::UpdateAi => {
            let (due, player, voice) = with_state(me, |st| {
                (
                    st.update_events(ctx.diff_ms),
                    st.guid_slots[0],
                    st.guid_slots[1],
                )
            });
            for ev in due {
                if ev <= EVENT_BRANN_8 {
                    brann_handle_intro(ctx, ev, player, voice);
                } else {
                    brann_handle_finale(ctx, ev, player, voice);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn wyrm_emit_phase_spells(ctx: &mut Ctx, me: ObjectGuid, phase: u8) {
    let spells = WYRM_CONTROL_SPELLS[usize::from(phase.min(PHASE_DEAD))];
    note(
        ctx,
        "set_creature_spells",
        format!(
            "target={me} spells={},{},{},{}",
            spells[0], spells[1], spells[2], spells[3]
        ),
    );
}

fn wyrm_enter_phase_2(ctx: &mut Ctx, me: ObjectGuid, player: ObjectGuid) {
    wyrm_emit_phase_spells(ctx, me, PHASE_MOUTH);
    cast(ctx, me, me, SPELL_LOW_HEALTH_TRIGGER, true);
    ctx.push_action(Act::remove_aura(me, SPELL_CLAW_SWIPE_PERIODIC, None));
    ctx.push_action(Act::remove_aura(me, SPELL_GRIP, None));
    talk(ctx, me, SAY_PHASE_2, Some(player));
    cast(ctx, me, me, SPELL_EJECT_PASSENGER_1, true);
    cast(ctx, me, me, SPELL_JAWS_OF_DEATH_PERIODIC, false);
    cast(ctx, me, me, SPELL_FLY_STATE_VISUAL, false);
}

fn wyrm_enter_dead(ctx: &mut Ctx, me: ObjectGuid, player: ObjectGuid) {
    wyrm_emit_phase_spells(ctx, me, PHASE_DEAD);
    note(ctx, "vehicle_spell_initialize", format!("player={player}"));
    cast(ctx, me, me, SPELL_WYRM_KILL_CREDIT, false);
    cast(ctx, me, me, SPELL_FALLING_DRAGON_FEIGN_DEATH, false);
    ctx.push_action(Act::remove_aura(me, SPELL_JAWS_OF_DEATH_PERIODIC, None));
    ctx.push_action(Act::remove_aura(me, SPELL_PRY_JAWS_OPEN, None));
    ctx.push_action(Act::SetNpcFlags {
        target: me,
        flags: 0,
    });
    note(
        ctx,
        "move_fall",
        format!("target={me} point_id={POINT_FALL}"),
    );
}

fn wyrm_update_ai(ctx: &mut Ctx) {
    let (me, diff) = (ctx.creature.guid, ctx.diff_ms);
    let (player, phase, check_due, due) = with_state(me, |st| {
        let p = st.guid_slots[0];
        if p.is_empty() {
            return (p, st.phase, false, Vec::new());
        }
        let check = if st.u32_slots[0] <= diff {
            st.u32_slots[0] = 1_000;
            true
        } else {
            st.u32_slots[0] -= diff;
            false
        };
        (p, st.phase, check, st.update_events(diff))
    });
    if player.is_empty() {
        return;
    }
    if check_due {
        let missing = ctx.data_id == 1 && ctx.data_value == 0;
        let dead = ctx
            .actor
            .as_ref()
            .is_some_and(|a| a.guid == player && !a.is_alive);
        if missing || (phase != PHASE_DEAD && dead) {
            ctx.push_action(Act::EnterEvadeMode { target: me });
        }
    }
    for ev in due {
        match ev {
            EV_WYRM_START_PATH => ctx.push_action(Act::StartWaypoint {
                target: me,
                path_id: PATH_WILD_WYRM,
                repeat: true,
            }),
            EV_WYRM_CHECK_LOW_HP => {
                let cur_phase = with_state(me, |st| st.phase);
                if cur_phase == PHASE_INITIAL {
                    if health_below_pct(ctx.creature.health, ctx.creature.max_health, 25) {
                        with_state(me, |st| st.phase = PHASE_MOUTH);
                        wyrm_enter_phase_2(ctx, me, player);
                    } else {
                        with_state(me, |st| st.schedule_event(EV_WYRM_CHECK_LOW_HP, 500));
                    }
                }
            }
            EV_WYRM_ENTER_DEAD => wyrm_enter_dead(ctx, me, player),
            _ => {}
        }
    }
}

fn wyrm_do_action(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let player = with_state(me, |st| st.guid_slots[0]);
    if player.is_empty() {
        return;
    }
    match ctx.action_id {
        ACTION_CLAW_SWIPE_WARN => talk(ctx, me, SAY_SWIPE, Some(player)),
        ACTION_CLAW_SWIPE_DODGE => talk(ctx, me, SAY_DODGED, Some(player)),
        ACTION_GRIP_FAILING => talk(ctx, me, SAY_GRIP_WARN, Some(player)),
        ACTION_GRIP_LOST => {
            cast(ctx, me, me, SPELL_EJECT_PASSENGER_1, true);
            ctx.push_action(Act::EnterEvadeMode { target: me });
        }
        ACTION_FATAL_STRIKE_MISS => talk(ctx, me, SAY_STRIKE_MISS, Some(player)),
        _ => {}
    }
}

fn wyrm_spell_hit(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some((cg, cpos)) = ctx
        .actor
        .as_ref()
        .filter(|a| !a.guid.is_empty())
        .map(|a| (a.guid, a.position))
    else {
        return;
    };
    let accepted = with_state(me, |st| {
        if !st.guid_slots[0].is_empty() {
            return false;
        }
        st.guid_slots[0] = cg;
        st.u32_slots[0] = 1_000;
        true
    });
    if !accepted {
        return;
    }
    cast(ctx, me, me, SPELL_FULL_HEAL_MANA, true);
    ctx.push_action(Act::SetUnitFlags {
        target: me,
        flags: UnitFlags::IMMUNE_TO_PC.bits(),
    });
    note(ctx, "set_can_melee", format!("target={me} enabled=false"));
    move_point(ctx, me, POINT_START_FIGHT, cpos);
}

fn wyrm_passenger_boarded(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some(pg) = ctx.actor.as_ref().map(|a| a.guid) else {
        return;
    };
    let matches_player = with_state(me, |st| {
        if st.guid_slots[0].is_empty() || st.guid_slots[0] != pg {
            return false;
        }
        st.schedule_event(EV_WYRM_START_PATH, 0);
        st.schedule_event(EV_WYRM_CHECK_LOW_HP, 500);
        true
    });
    if !matches_player {
        return;
    }
    ctx.push_action(Act::CastSpell {
        caster: me,
        target: me,
        spell_id: SPELL_GRIP,
        dest: None,
        triggered: false,
        bp0: Some(50),
        original_caster: None,
    });
    cast(ctx, me, me, SPELL_CLAW_SWIPE_PERIODIC, false);
}

/// C++ `npc_wild_wyrm` (`zone_storm_peaks.cpp:499-724`).
pub(super) fn wild_wyrm(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| {
                st.phase = PHASE_INITIAL;
                st.u32_slots[0] = 1_000;
                st.guid_slots[0] = ObjectGuid::EMPTY;
                st.clear_events();
            });
            wyrm_emit_phase_spells(ctx, me, PHASE_INITIAL);
            ctx.push_action(Act::RemoveUnitFlags {
                target: me,
                flags: UnitFlags::IMMUNE_TO_PC.bits(),
            });
            note(ctx, "set_can_melee", format!("target={me} enabled=true"));
        }
        CH::DoAction => wyrm_do_action(ctx),
        CH::SpellHit if ctx.spell_id == SPELL_SPEAR_OF_HODIR => wyrm_spell_hit(ctx),
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE
                || ctx.movement_type == EFFECT_MOTION_TYPE =>
        {
            match ctx.movement_point_id {
                POINT_START_FIGHT => {
                    let player = with_state(me, |st| st.guid_slots[0]);
                    if !player.is_empty() {
                        cast(ctx, me, player, SPELL_PLAYER_MOUNT_WYRM, false);
                        note(ctx, "motion_clear", format!("target={me}"));
                    }
                }
                POINT_FALL => {
                    cast(ctx, me, me, SPELL_EJECT_ALL_PASSENGERS, false);
                    ctx.push_action(Act::KillUnit { target: me });
                }
                _ => {}
            }
        }
        CH::DamageTaken if u64::from(ctx.damage) >= ctx.creature.health => {
            ctx.damage = ctx
                .creature
                .health
                .saturating_sub(1)
                .min(u64::from(u32::MAX)) as u32;
            with_state(me, |st| {
                if st.phase != PHASE_DEAD {
                    st.phase = PHASE_DEAD;
                    st.clear_events();
                    st.schedule_event(EV_WYRM_ENTER_DEAD, 0);
                }
            });
        }
        CH::PassengerBoarded if ctx.apply && ctx.seat_id == SEAT_INITIAL => {
            wyrm_passenger_boarded(ctx);
        }
        CH::UpdateAi => wyrm_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_king_jokkum_vehicle` (`zone_storm_peaks.cpp:764-842`).
#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
pub(super) fn king_jokkum_vehicle(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.guid_slots[0] = ObjectGuid::EMPTY;
            st.set_flag(FLAG_JOKKUM_PATH_END, false);
            st.clear_events();
        }),
        CH::OnCharmed => ctx.handled = true,
        CH::PassengerBoarded if ctx.apply => {
            let Some(wg) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) else {
                return;
            };
            with_state(me, |st| st.guid_slots[0] = wg);
            talk(ctx, me, SAY_HOLD_ON, Some(wg));
            cast(ctx, me, wg, SPELL_JOKKUM_KILL_CREDIT, true);
            ctx.push_action(Act::SetUnitFlags {
                target: me,
                flags: UnitFlags::IMMUNE_TO_NPC.bits(),
            });
            ctx.push_action(Act::StartWaypoint {
                target: me,
                path_id: PATH_JOKKUM,
                repeat: false,
            });
        }
        CH::MovementInform if ctx.movement_type == WAYPOINT_MOTION_TYPE => {
            let (path_end, player) = with_state(me, |st| {
                (st.has_flag(FLAG_JOKKUM_PATH_END), st.guid_slots[0])
            });
            if !path_end && ctx.movement_point_id == 19 {
                with_state(me, |st| st.set_flag(FLAG_JOKKUM_PATH_END, true));
                set_facing(ctx, me, 0.418879);
                talk(ctx, me, SAY_JOKKUM_1, None);
                if !player.is_empty() {
                    cast(ctx, me, player, SPELL_PLAYER_CAST_VERANUS_SUMMON, false);
                }
                cast(ctx, me, me, SPELL_EJECT_ALL_PASSENGERS, false);
            }
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| {
                if !st.has_flag(FLAG_JOKKUM_PATH_END) {
                    return Vec::new();
                }
                st.update_events(ctx.diff_ms)
            });
            for ev in due {
                if ev == EVENT_KROLMIR_1 {
                    talk(ctx, me, SAY_JOKKUM_2, None);
                    with_state(me, |st| st.schedule_event(EVENT_KROLMIR_2, 4_000));
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
