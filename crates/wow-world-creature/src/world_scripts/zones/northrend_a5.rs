// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard C / `northrend_a`, part 5 of 6):
//! `zone_grizzly_hills.cpp` part 1 (`5`):
//! - `npc_emily`
//! - `npc_mrfloppy`
//! - `npc_outhouse_bunny`
//! - `npc_tallhorn_stag`
//! - `npc_amberpine_woodsman`

use std::f32::consts::PI;

use wow_constants::object::TempSummonType;
use wow_constants::unit::{UnitFlags, UnitFlags3, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
};
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::northrend_a1::{
    FACTION_FRIENDLY, FACTION_MONSTER, PET_FOLLOW_DIST, cache_pos, cast, despawn_self,
    despawn_target, emote, move_point, note, read_pos, set_faction, set_stand, set_unit_flags,
    set_walk, start_attack, summon, talk, unit_entry,
};

// ---- Quest 12027: Mr. Floppy (`zone_grizzly_hills.cpp:32-234`) ----
const NPC_HUNGRY_WORG: u32 = 26_586;
const NPC_EMILY: u32 = 26_588;
const NPC_MRFLOPPY: u32 = 26_589;
const NPC_RAVENOUS_WORG: u32 = 26_590;
const QUEST_PERILOUS_ADVENTURE: u32 = 12_027;
const SPELL_MRFLOPPY: u32 = 47_184;
const PATH_ESCORT_EMILY: u32 = 212_706;
const EMOTE_ONESHOT_WOUND_CRITICAL: u32 = 34;

// ---- Quest 12227: Outhouse Bunny (`zone_grizzly_hills.cpp:240-304`) ----
const GENDER_MALE: u32 = 0;
const GENDER_FEMALE: u32 = 1;
const SOUND_MALE: u32 = 12_670;
const SOUND_FEMALE: u32 = 12_671;
const SPELL_OUTHOUSE_GROANS: u32 = 48_382;
const SPELL_CAMERA_SHAKE: u32 = 47_533;
const SPELL_DUST_FIELD: u32 = 48_329;

// ---- Tallhorn Stag & Amberpine Woodsman (`zone_grizzly_hills.cpp:308-402`) ----
const OBJECT_HAUNCH: u32 = 188_665;
const NPC_TALLHORN_STAG: u32 = 26_363;
const EV_WOODSMAN_1: u32 = 1;
const EV_WOODSMAN_2: u32 = 2;
const EMOTE_ONESHOT_ATTACK1H: u32 = 36;
const EMOTE_STATE_USE_STANDING: u32 = 69;
const EMOTE_STATE_LOOT: u32 = 428;

fn emily_waypoint_early(
    ctx: &mut Ctx,
    mrfloppy: ObjectGuid,
    rworg: ObjectGuid,
    fpos: Position,
    actor_floppy: Option<(ObjectGuid, Position)>,
) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match ctx.movement_point_id {
        9 => {
            if let Some((fg, fp)) = actor_floppy
                && dist_3d(pos, fp) <= 100.0
            {
                with_state(me, |st| {
                    st.guid_slots[1] = fg;
                    cache_pos(st, fp, 0);
                });
            }
        }
        10 if !mrfloppy.is_empty() => {
            talk(ctx, me, 0, None);
            summon(
                ctx,
                NPC_HUNGRY_WORG,
                Position::new(pos.x + 5.0, pos.y + 2.0, pos.z + 1.0, 3.229),
                120_000,
                TempSummonType::TimedOrDeadDespawn,
            );
        }
        11 if !mrfloppy.is_empty() => ctx.push_action(Act::MoveFollow {
            target: mrfloppy,
            follow_target: me,
            distance: PET_FOLLOW_DIST,
            angle: PI,
        }),
        17 => {
            if !mrfloppy.is_empty() {
                move_point(ctx, mrfloppy, 0, Position::xyz(pos.x, pos.y, pos.z));
            }
            talk(ctx, me, 2, None);
            summon(
                ctx,
                NPC_RAVENOUS_WORG,
                Position::new(pos.x + 10.0, pos.y + 8.0, pos.z + 2.0, 3.229),
                120_000,
                TempSummonType::TimedOrDeadDespawn,
            );
        }
        18 if !mrfloppy.is_empty() => {
            if !rworg.is_empty() {
                move_point(ctx, rworg, 0, Position::xyz(fpos.x, fpos.y, fpos.z));
            }
            cast(ctx, me, mrfloppy, SPELL_MRFLOPPY, false);
            with_state(me, |st| st.set_flag(1, true));
        }
        _ => {}
    }
}

fn emily_waypoint_late(
    ctx: &mut Ctx,
    guids: (ObjectGuid, ObjectGuid, ObjectGuid),
    fpos: Position,
    rworg_pos: Position,
    flags: (bool, bool),
) {
    let (me, (player, mrfloppy, rworg), (has_aura, is_dead)) = (ctx.creature.guid, guids, flags);
    match ctx.movement_point_id {
        19 if !mrfloppy.is_empty() && !rworg.is_empty() && has_aura => note(
            ctx,
            "enter_vehicle",
            format!("passenger={mrfloppy} vehicle={rworg}"),
        ),
        20 if !rworg.is_empty() => emote(ctx, rworg, EMOTE_ONESHOT_WOUND_CRITICAL),
        21 if !mrfloppy.is_empty() && !rworg.is_empty() => {
            ctx.push_action(Act::KillUnit { target: mrfloppy });
            note(ctx, "exit_vehicle", format!("passenger={mrfloppy}"));
            set_faction(ctx, rworg, FACTION_MONSTER);
            move_point(
                ctx,
                rworg,
                0,
                Position::xyz(rworg_pos.x + 10.0, rworg_pos.y + 80.0, rworg_pos.z),
            );
            talk(ctx, me, 6, None);
            with_state(me, |st| st.set_flag(2, true));
        }
        22 if !mrfloppy.is_empty() && is_dead => {
            if !rworg.is_empty() {
                despawn_target(ctx, rworg, 0);
            }
            move_point(ctx, me, 0, Position::xyz(fpos.x, fpos.y, fpos.z));
            note(
                ctx,
                "set_death_state",
                format!("target={mrfloppy} state=ALIVE"),
            );
            ctx.push_action(Act::MoveFollow {
                target: mrfloppy,
                follow_target: me,
                distance: PET_FOLLOW_DIST,
                angle: PI,
            });
            talk(ctx, me, 7, None);
            with_state(me, |st| st.set_flag(2, false));
        }
        24 => {
            ctx.push_action(Act::AreaExploredOrEventHappens {
                player,
                quest_id: QUEST_PERILOUS_ADVENTURE,
            });
            talk(ctx, me, 12, Some(player));
            set_walk(ctx, me, false);
        }
        25 => talk(ctx, me, 8, None),
        27 => {
            if !mrfloppy.is_empty() {
                despawn_target(ctx, mrfloppy, 0);
            }
            despawn_self(ctx, 0);
        }
        _ => {}
    }
}

fn emily_waypoint(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let actor_floppy = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_creature && unit_entry(a) == NPC_MRFLOPPY)
        .map(|a| (a.guid, a.position, a.is_alive, a.has_aura(SPELL_MRFLOPPY)));
    let rworg_pos = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_creature && unit_entry(a) == NPC_RAVENOUS_WORG)
        .map_or(pos, |a| a.position);
    let (player, mrfloppy, rworg, cached_fpos, flag_aura, flag_dead) = with_state(me, |st| {
        (
            st.guid_slots[0],
            st.guid_slots[1],
            st.guid_slots[2],
            read_pos(st, 0),
            st.has_flag(1),
            st.has_flag(2),
        )
    });
    if player.is_empty() {
        return;
    }
    let fpos = actor_floppy
        .map(|(_, p, _, _)| p)
        .or(cached_fpos)
        .unwrap_or(pos);
    if ctx.movement_point_id <= 18 {
        emily_waypoint_early(
            ctx,
            mrfloppy,
            rworg,
            fpos,
            actor_floppy.map(|(g, p, _, _)| (g, p)),
        );
    } else {
        let has_aura = actor_floppy.map_or(flag_aura, |(_, _, _, a)| a);
        let is_dead = actor_floppy.map_or(flag_dead, |(_, _, alive, _)| !alive);
        emily_waypoint_late(
            ctx,
            (player, mrfloppy, rworg),
            fpos,
            rworg_pos,
            (has_aura, is_dead),
        );
    }
}

fn emily_just_summoned(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some((sg, entry)) = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_creature)
        .map(|a| (a.guid, unit_entry(a)))
    else {
        return;
    };
    if entry == NPC_RAVENOUS_WORG {
        with_state(me, |st| st.guid_slots[2] = sg);
        set_faction(ctx, sg, FACTION_FRIENDLY);
    }
    let target = with_state(me, |st| {
        (!st.guid_slots[1].is_empty())
            .then_some(st.guid_slots[1])
            .or_else(|| (!ctx.data_guid.is_empty()).then_some(ctx.data_guid))
            .or_else(|| (!st.guid_slots[0].is_empty()).then_some(st.guid_slots[0]))
    });
    if let Some(victim) = target {
        start_attack(ctx, sg, victim);
    }
}

/// C++ `npc_emily` (`zone_grizzly_hills.cpp:61-198`).
pub(super) fn npc_emily(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.guid_slots[1] = ObjectGuid::EMPTY;
            st.guid_slots[2] = ObjectGuid::EMPTY;
            st.flag_bits = 0;
        }),
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx.actor.as_ref().filter(|u| {
                u.is_creature
                    && unit_entry(u) == NPC_MRFLOPPY
                    && dist_3d(ctx.creature.position, u.position) <= 180.0
            }) {
                let (fg, fp) = (a.guid, a.position);
                with_state(me, |st| {
                    st.guid_slots[1] = fg;
                    cache_pos(st, fp, 0);
                });
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            let pos = ctx
                .actor
                .as_ref()
                .filter(|a| a.guid == g)
                .map(|a| a.position);
            with_state(me, |st| {
                if ctx.data_id == 1 || g.is_player() {
                    st.guid_slots[0] = g;
                } else if ctx.data_id == 2 || g.entry() == NPC_MRFLOPPY {
                    st.guid_slots[1] = g;
                    if let Some(p) = pos {
                        cache_pos(st, p, 0);
                    }
                } else if ctx.data_id == 3 || g.entry() == NPC_RAVENOUS_WORG {
                    st.guid_slots[2] = g;
                }
            });
        }
        CH::QuestAccept if ctx.quest_id == QUEST_PERILOUS_ADVENTURE => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            let mrfloppy = with_state(me, |st| {
                st.guid_slots[0] = pg;
                st.guid_slots[1]
            });
            talk(ctx, me, 11, None);
            if !mrfloppy.is_empty() {
                ctx.push_action(Act::MoveFollow {
                    target: mrfloppy,
                    follow_target: me,
                    distance: PET_FOLLOW_DIST,
                    angle: PI,
                });
            }
            ctx.push_action(Act::StartWaypoint {
                target: me,
                path_id: PATH_ESCORT_EMILY,
                repeat: false,
            });
        }
        CH::JustSummoned => emily_just_summoned(ctx),
        CH::JustEngagedWith => talk(ctx, me, 4, None),
        CH::WaypointReached => emily_waypoint(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_mrfloppy` (`zone_grizzly_hills.cpp:201-234`).
pub(super) fn npc_mrfloppy(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {}
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx
                .actor
                .as_ref()
                .filter(|u| u.is_creature && u.is_alive && unit_entry(u) == NPC_EMILY)
            {
                let (d, g) = (dist_3d(ctx.creature.position, a.position), a.guid);
                with_state(me, |st| {
                    if d <= 50.0 {
                        st.guid_slots[0] = g;
                    } else if st.guid_slots[0] == g {
                        st.guid_slots[0] = ObjectGuid::EMPTY;
                    }
                });
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            if ctx.data_id == 1 || g.entry() == NPC_EMILY {
                with_state(me, |st| st.guid_slots[0] = g);
            }
        }
        CH::JustEngagedWith => {
            let Some(attacker_entry) = ctx.actor.as_ref().map(unit_entry) else {
                return;
            };
            let emily = with_state(me, |st| st.guid_slots[0]);
            if emily.is_empty() {
                return;
            }
            let text_id = match attacker_entry {
                NPC_HUNGRY_WORG => 1,
                NPC_RAVENOUS_WORG => 3,
                _ => 4,
            };
            talk(ctx, emily, text_id, None);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_outhouse_bunny` (`zone_grizzly_hills.cpp:251-304`).
pub(super) fn npc_outhouse_bunny(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| (st.u32_slots[0], st.u32_slots[1]) = (0, 0)),
        CH::SetData if ctx.data_id == 1 => {
            let gender = ctx.data_value;
            with_state(me, |st| st.u32_slots[1] = gender);
        }
        CH::SpellHit if ctx.spell_id == SPELL_OUTHOUSE_GROANS => {
            let Some(caster) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player || a.is_creature)
                .map(|a| a.guid)
            else {
                return;
            };
            let (shake, gender) = with_state(me, |st| {
                st.u32_slots[0] = st.u32_slots[0].saturating_add(1);
                let do_shake = if st.u32_slots[0] < 5 {
                    true
                } else {
                    st.u32_slots[0] = 0;
                    false
                };
                (do_shake, st.u32_slots[1])
            });
            if shake {
                cast(ctx, me, caster, SPELL_CAMERA_SHAKE, true);
            }
            cast(ctx, me, me, SPELL_DUST_FIELD, true);
            let sound_id = match gender {
                GENDER_FEMALE => Some(SOUND_FEMALE),
                GENDER_MALE => Some(SOUND_MALE),
                _ => None,
            };
            if let Some(sid) = sound_id {
                ctx.push_action(Act::PlaySound {
                    source: me,
                    sound_id: sid,
                    target_player: None,
                });
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_tallhorn_stag` (`zone_grizzly_hills.cpp:314-348`).
pub(super) fn npc_tallhorn_stag(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.phase = 1;
            st.set_flag(0, true);
        }),
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx
                .actor
                .as_ref()
                .filter(|u| unit_entry(u) == OBJECT_HAUNCH)
            {
                let near = dist_3d(ctx.creature.position, a.position) <= 2.0;
                with_state(me, |st| st.set_flag(1, near));
            }
        }
        CH::SetGuidData if ctx.data_guid.entry() == OBJECT_HAUNCH || ctx.data_id == 1 => {
            with_state(me, |st| st.set_flag(1, !ctx.data_guid.is_empty()));
        }
        CH::UpdateAi => {
            let actor_haunch = ctx.actor.as_ref().is_some_and(|a| {
                unit_entry(a) == OBJECT_HAUNCH && dist_3d(ctx.creature.position, a.position) <= 2.0
            });
            let trigger_dead = with_state(me, |st| {
                if !st.has_flag(0) {
                    st.phase = 1;
                    st.set_flag(0, true);
                }
                if st.phase == 1 {
                    st.phase = 0;
                    actor_haunch || st.has_flag(1)
                } else {
                    false
                }
            });
            if trigger_dead {
                set_stand(ctx, me, UnitStandStateType::Dead);
                set_unit_flags(ctx, me, UnitFlags::IMMUNE_TO_PC.bits());
                note(
                    ctx,
                    "set_unit_flag3",
                    format!("target={me} flags={}", UnitFlags3::FAKE_DEAD.bits()),
                );
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_amberpine_woodsman` (`zone_grizzly_hills.cpp:364-402`).
pub(super) fn npc_amberpine_woodsman(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx
                .actor
                .as_ref()
                .filter(|u| u.is_creature && unit_entry(u) == NPC_TALLHORN_STAG)
            {
                let near = dist_3d(ctx.creature.position, a.position) <= 0.2;
                with_state(me, |st| st.set_flag(0, near));
            }
        }
        CH::SetGuidData if ctx.data_guid.entry() == NPC_TALLHORN_STAG || ctx.data_id == 1 => {
            with_state(me, |st| st.set_flag(0, !ctx.data_guid.is_empty()));
        }
        CH::Reset => {
            let actor_stag = ctx.actor.as_ref().is_some_and(|a| {
                a.is_creature
                    && unit_entry(a) == NPC_TALLHORN_STAG
                    && dist_3d(ctx.creature.position, a.position) <= 0.2
            });
            let near_stag = with_state(me, |st| {
                st.clear_events();
                let found = actor_stag || st.has_flag(0);
                if !found {
                    st.schedule_event(EV_WOODSMAN_1, 0);
                }
                found
            });
            if near_stag {
                emote(ctx, me, EMOTE_STATE_USE_STANDING);
            }
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| st.update_events(ctx.diff_ms));
            for ev in due {
                if ev == EV_WOODSMAN_1 {
                    emote(ctx, me, EMOTE_STATE_LOOT);
                    with_state(me, |st| st.schedule_event(EV_WOODSMAN_2, 3_000));
                } else if ev == EV_WOODSMAN_2 {
                    emote(ctx, me, EMOTE_ONESHOT_ATTACK1H);
                    with_state(me, |st| st.schedule_event(EV_WOODSMAN_1, 4_000));
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
