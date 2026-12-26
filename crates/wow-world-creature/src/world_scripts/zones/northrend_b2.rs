// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard D / `northrend_b`, part 2):
//! - `zone_sholazar_basin.cpp` (`3`): `npc_engineer_helice`,
//!   `npc_jungle_punch_target`, `npc_haiphoon`.
//! - `zone_zuldrak.cpp` (`5`): `npc_released_offspring_harkoa`,
//!   `npc_crusade_recruit`, `npc_alchemist_finklestein`,
//!   `go_finklesteins_cauldron`, `npc_storm_cloud`.

use std::f32::consts::PI;

use wow_constants::unit::NPCFlags1;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_2d_like_cpp as dist_2d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp,
};

use super::northrend_b1::{
    FACTION_ESCORTEE_N_NEUTRAL_PASSIVE, POINT_MOTION_TYPE, cast, despawn_self, move_point, note,
    quest_event, set_facing, set_faction, talk, unit_entry,
};

// ---- Sholazar Basin: Engineer Helice (`zone_sholazar_basin.cpp:36-114`) ----
const SPELL_DETONATE_1: u32 = 52_369;
const SPELL_DETONATE_2: u32 = 52_371;
const SAY_HELICE_WP_1: u8 = 0;
const SAY_HELICE_WP_2: u8 = 1;
const SAY_HELICE_WP_3: u8 = 2;
const SAY_HELICE_WP_5: u8 = 4;
const SAY_HELICE_WP_6: u8 = 5;
const SAY_HELICE_WP_7: u8 = 6;
const QUEST_DISASTER: u32 = 12_688;
const PATH_ESCORT_HELICE: u32 = 230_298;
const FLAG_HELICE_ESCORTING: u8 = 0;

// ---- Sholazar Basin: Jungle Punch Target (`zone_sholazar_basin.cpp:191-365`) ----
const SPELL_OFFER: u32 = 51_962;
const QUEST_TASTE_TEST: u32 = 12_645;
const SAY_HEMET_HADRIUS_TAMARA_1: u8 = 0;
const SPELL_ORPHAN_OUT: u32 = 58_818;
const QUEST_THE_MIGHTY_HEMET_NESINGWARY: u32 = 13_957;
const ORPHAN_WOLVAR: u32 = 33_532;
const TEXT_NESINGWARY_1: u8 = 5;
const TEXT_WOLVAR_ORPHAN_6: u8 = 6;
const TEXT_WOLVAR_ORPHAN_7: u8 = 7;
const TEXT_WOLVAR_ORPHAN_8: u8 = 8;
const TEXT_WOLVAR_ORPHAN_9: u8 = 9;
const PET_FOLLOW_DIST: f32 = 1.0;
const PET_FOLLOW_ANGLE: f32 = PI;
const FLAG_JP_INIT: u8 = 0;

// ---- Sholazar Basin: Haiphoon (`zone_sholazar_basin.cpp:548-576`) ----
const SPELL_DEVOUR_WIND: u32 = 52_862;
const SPELL_DEVOUR_WATER: u32 = 52_864;
const NPC_HAIPHOON_WATER: u32 = 28_999;
const NPC_HAIPHOON_AIR: u32 = 28_985;

// ---- Zul'Drak: Crusade Recruit (`zone_zuldrak.cpp:60-132`) ----
const SPELL_RECRUIT_QUEST_CREDIT: u32 = 50_633;
const SAY_RECRUIT: u8 = 0;
const EVENT_RECRUIT_1: u32 = 1;
const EVENT_RECRUIT_2: u32 = 2;
const EMOTE_ONESHOT_NONE: u32 = 0;
const EMOTE_STATE_NONE: u32 = 30;
const EMOTE_STATE_USE_STANDING_NO_SHEATHE: u32 = 133;
const EMOTE_STATE_COWER: u32 = 431;
const FLAG_RECRUIT_INIT: u8 = 0;

// ---- Zul'Drak: Alchemist Finklestein & Cauldron (`zone_zuldrak.cpp:138-386`) ----
const SPELL_ALCHEMIST_APPRENTICE_INVISBUFF: u32 = 51_216;
const SPELL_RANDOM_INGREDIENT_EASY_AURA: u32 = 51_015;
const SPELL_RANDOM_INGREDIENT_MEDIUM_AURA: u32 = 51_154;
const SPELL_RANDOM_INGREDIENT_HARD_AURA: u32 = 51_157;
const SPELL_POT_CHECK: u32 = 51_046;
const SAY_EASY_123: u8 = 0;
const SAY_MEDIUM_4: u8 = 1;
const SAY_MEDIUM_5: u8 = 2;
const SAY_HARD_6: u8 = 3;
const EVENT_TURN_TO_POT: u32 = 1;
const EVENT_TURN_BACK: u32 = 2;
const EVENT_EASY_123: u32 = 3;
const EVENT_MEDIUM_4: u32 = 4;
const EVENT_MEDIUM_5: u32 = 5;
const EVENT_HARD_6: u32 = 6;

// ---- Zul'Drak: Storm Cloud (`zone_zuldrak.cpp:630-671`) ----
const SPELL_HEALING_WINDS: u32 = 55_549;
const SPELL_STORM_VISUAL: u32 = 55_708;
const SPELL_GYMERS_GRAB: u32 = 55_516;
const SPELL_RIDE_VEHICLE: u32 = 43_671;

/// C++ `npc_engineer_helice` (`zone_sholazar_basin.cpp:58-114`).
pub(super) fn engineer_helice(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::QuestAccept if ctx.quest_id == QUEST_DISASTER => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            with_state(me, |st| {
                st.guid_slots[0] = pg;
                st.set_flag(FLAG_HELICE_ESCORTING, true);
            });
            set_faction(ctx, me, FACTION_ESCORTEE_N_NEUTRAL_PASSIVE);
            ctx.push_action(Act::SetWalk {
                target: me,
                walk: true,
            });
            ctx.push_action(Act::StartWaypoint {
                target: me,
                path_id: PATH_ESCORT_HELICE,
                repeat: false,
            });
            talk(ctx, me, SAY_HELICE_WP_1, None);
        }
        CH::WaypointReached => {
            let (escorting, player) = with_state(me, |st| {
                (st.has_flag(FLAG_HELICE_ESCORTING), st.guid_slots[0])
            });
            if !escorting {
                return;
            }
            match ctx.movement_point_id {
                0 => talk(ctx, me, SAY_HELICE_WP_2, None),
                1 => {
                    talk(ctx, me, SAY_HELICE_WP_3, None);
                    cast(ctx, me, me, SPELL_DETONATE_1, false);
                }
                7 => talk(ctx, me, SAY_HELICE_WP_5, None),
                8 => cast(ctx, me, me, SPELL_DETONATE_2, false),
                9 => talk(ctx, me, SAY_HELICE_WP_6, None),
                13 => {
                    if !player.is_empty() {
                        quest_event(ctx, player, QUEST_DISASTER);
                        talk(ctx, me, SAY_HELICE_WP_7, None);
                    }
                    with_state(me, |st| {
                        st.set_flag(FLAG_HELICE_ESCORTING, false);
                        st.guid_slots[0] = ObjectGuid::EMPTY;
                    });
                }
                _ => {}
            }
        }
        CH::JustDied => {
            let (escorting, player) = with_state(me, |st| {
                let res = (st.has_flag(FLAG_HELICE_ESCORTING), st.guid_slots[0]);
                st.set_flag(FLAG_HELICE_ESCORTING, false);
                st.guid_slots[0] = ObjectGuid::EMPTY;
                res
            });
            if escorting && !player.is_empty() {
                ctx.push_action(Act::FailQuest {
                    player,
                    quest_id: QUEST_DISASTER,
                });
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn jungle_punch_reset(me: ObjectGuid) {
    with_state(me, |st| {
        (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (3_500, 0, 0);
        st.phase = 0;
        (st.guid_slots[0], st.guid_slots[1]) = (ObjectGuid::EMPTY, ObjectGuid::EMPTY);
        st.set_flag(FLAG_JP_INIT, true);
        st.clear_tracked_guids();
    });
}

fn jungle_punch_cw_tick(ctx: &mut Ctx) {
    let (me, diff) = (ctx.creature.guid, ctx.diff_ms);
    let ready = with_state(me, |st| {
        if st.phase == 0 {
            return None;
        }
        if st.u32_slots[2] <= diff {
            Some((st.phase, st.guid_slots[0], st.guid_slots[1]))
        } else {
            st.u32_slots[2] -= diff;
            None
        }
    });
    let Some((phase, player, orphan)) = ready else {
        return;
    };
    if player.is_empty() || orphan.is_empty() {
        jungle_punch_reset(me);
        return;
    }
    match phase {
        1 => {
            let cur = ctx.creature.position;
            let dest = Position::xyz(
                cur.x + cur.orientation.cos() * 5.0,
                cur.y + cur.orientation.sin() * 5.0,
                cur.z,
            );
            move_point(ctx, orphan, 0, dest);
            talk(ctx, orphan, TEXT_WOLVAR_ORPHAN_6, None);
            with_state(me, |st| {
                st.u32_slots[2] = 5_000;
                st.phase = 2;
            });
        }
        2 => {
            note(
                ctx,
                "set_facing_to_object",
                format!("unit={orphan} target={me}"),
            );
            talk(ctx, orphan, TEXT_WOLVAR_ORPHAN_7, None);
            with_state(me, |st| {
                st.u32_slots[2] = 5_000;
                st.phase = 3;
            });
        }
        3 => {
            talk(ctx, me, TEXT_NESINGWARY_1, None);
            with_state(me, |st| {
                st.u32_slots[2] = 5_000;
                st.phase = 4;
            });
        }
        4 => {
            talk(ctx, orphan, TEXT_WOLVAR_ORPHAN_8, None);
            with_state(me, |st| {
                st.u32_slots[2] = 5_000;
                st.phase = 5;
            });
        }
        5 => {
            talk(ctx, orphan, TEXT_WOLVAR_ORPHAN_9, None);
            with_state(me, |st| {
                st.u32_slots[2] = 5_000;
                st.phase = 6;
            });
        }
        6 => {
            ctx.push_action(Act::MoveFollow {
                target: orphan,
                follow_target: player,
                distance: PET_FOLLOW_DIST,
                angle: PET_FOLLOW_ANGLE,
            });
            quest_event(ctx, player, QUEST_THE_MIGHTY_HEMET_NESINGWARY);
            jungle_punch_reset(me);
        }
        _ => with_state(me, |st| st.phase = 0),
    }
}

fn jungle_punch_los(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some(who) = ctx.actor.as_ref() else {
        return;
    };
    if who.is_creature && unit_entry(who) == ORPHAN_WOLVAR {
        let orphan = who.guid;
        with_state(me, |st| st.guid_slots[2] = orphan);
        return;
    }
    if !who.is_player
        || dist_2d(ctx.creature.position, who.position) >= 10.0
        || !who.has_active_quest(QUEST_THE_MIGHTY_HEMET_NESINGWARY)
    {
        return;
    }
    let (pg, has_orphan_out, hint) = (who.guid, who.has_aura(SPELL_ORPHAN_OUT), ctx.data_guid);
    with_state(me, |st| {
        if st.phase != 0 {
            return;
        }
        st.guid_slots[0] = pg;
        if !has_orphan_out {
            return;
        }
        let orphan = if hint.is_empty() {
            (!st.guid_slots[2].is_empty()).then_some(st.guid_slots[2])
        } else {
            (hint.entry() == ORPHAN_WOLVAR).then_some(hint)
        };
        if let Some(og) = orphan {
            st.guid_slots[1] = og;
            st.phase = 1;
            st.u32_slots[2] = 0;
        }
    });
}

/// C++ `npc_jungle_punch_target` (`zone_sholazar_basin.cpp:220-365`).
pub(super) fn jungle_punch_target(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => jungle_punch_reset(me),
        CH::MoveInLineOfSight => jungle_punch_los(ctx),
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && (ctx.data_id == 1 || ctx.data_guid.entry() == ORPHAN_WOLVAR) =>
        {
            let og = ctx.data_guid;
            with_state(me, |st| st.guid_slots[2] = og);
        }
        CH::SpellHit if ctx.spell_id == SPELL_OFFER => {
            if ctx.data_id == 1 && ctx.data_value != 0 {
                return;
            }
            let Some(pg) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.has_active_quest(QUEST_TASTE_TEST))
                .map(|a| a.guid)
            else {
                return;
            };
            let credited = with_state(me, |st| {
                if !st.has_flag(FLAG_JP_INIT) {
                    st.u32_slots[0] = 3_500;
                    st.set_flag(FLAG_JP_INIT, true);
                }
                if !st.track_guid_once(pg) {
                    return false;
                }
                st.u32_slots[1] = 1;
                true
            });
            if credited {
                ctx.push_action(Act::KillCredit {
                    player: pg,
                    creature_entry: unit_entry(&ctx.creature),
                });
            }
        }
        CH::UpdateAi => {
            jungle_punch_cw_tick(ctx);
            let diff = ctx.diff_ms;
            let text_to_say = with_state(me, |st| {
                let step = st.u32_slots[1];
                if step == 0 {
                    return None;
                }
                if st.u32_slots[0] < diff {
                    let text_id = SAY_HEMET_HADRIUS_TAMARA_1.saturating_add((step - 1) as u8);
                    st.u32_slots[0] = 3_000;
                    st.u32_slots[1] = if step + 1 > 3 { 0 } else { step + 1 };
                    Some(text_id)
                } else {
                    st.u32_slots[0] -= diff;
                    None
                }
            });
            if let Some(text_id) = text_to_say {
                talk(ctx, me, text_id, None);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_haiphoon` (`zone_sholazar_basin.cpp:558-576`).
pub(super) fn haiphoon(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::PassengerBoarded => {
            let boarded = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid);
            if ctx.apply {
                if let Some(pg) = boarded {
                    with_state(me, |st| st.guid_slots[0] = pg);
                }
            } else {
                with_state(me, |st| st.guid_slots[0] = ObjectGuid::EMPTY);
            }
        }
        CH::SpellHitTarget => {
            let Some(target_guid) = ctx.actor.as_ref().map(|a| a.guid) else {
                return;
            };
            if target_guid.is_empty() || target_guid == me {
                return;
            }
            let has_player_owner = ctx.creature.owner_guid.is_some_and(|g| g.is_player())
                || with_state(me, |st| st.guid_slots[0].is_player());
            if !has_player_owner {
                return;
            }
            match ctx.spell_id {
                SPELL_DEVOUR_WIND => {
                    note(
                        ctx,
                        "update_entry",
                        format!("target={me} entry={NPC_HAIPHOON_AIR}"),
                    );
                }
                SPELL_DEVOUR_WATER => {
                    note(
                        ctx,
                        "update_entry",
                        format!("target={me} entry={NPC_HAIPHOON_WATER}"),
                    );
                }
                _ => {}
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_released_offspring_harkoa` (`zone_zuldrak.cpp:37-54`).
pub(super) fn released_offspring_harkoa(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            let dest = ctx.creature.position.point_at_distance(25.0, 0.0);
            move_point(ctx, me, 0, dest);
        }
        CH::MovementInform if ctx.movement_type == POINT_MOTION_TYPE => despawn_self(ctx, 0),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_crusade_recruit` (`zone_zuldrak.cpp:73-132`).
pub(super) fn crusade_recruit(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            let heading = ctx.creature.position.orientation;
            with_state(me, |st| {
                st.clear_events();
                st.f32_slots[0] = heading;
                st.set_flag(FLAG_RECRUIT_INIT, true);
            });
            ctx.push_action(Act::SetNpcFlags {
                target: me,
                flags: NPCFlags1::GOSSIP.bits(),
            });
            ctx.push_action(Act::Emote {
                target: me,
                emote_id: EMOTE_STATE_COWER,
            });
        }
        CH::GossipSelect => {
            ctx.handled = false;
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            let heading = ctx.creature.position.orientation;
            with_state(me, |st| {
                if !st.has_flag(FLAG_RECRUIT_INIT) {
                    st.f32_slots[0] = heading;
                    st.set_flag(FLAG_RECRUIT_INIT, true);
                }
                st.schedule_event(EVENT_RECRUIT_1, 100);
            });
            ctx.push_action(Act::CloseGossipMenu { player: pg });
            cast(ctx, me, pg, SPELL_RECRUIT_QUEST_CREDIT, true);
            note(
                ctx,
                "set_facing_to_object",
                format!("unit={me} target={pg}"),
            );
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| st.update_events(ctx.diff_ms));
            for ev in due {
                match ev {
                    EVENT_RECRUIT_1 => {
                        ctx.push_action(Act::SetNpcFlags {
                            target: me,
                            flags: 0,
                        });
                        note(
                            ctx,
                            "remove_npc_flags",
                            format!("target={me} flags={}", NPCFlags1::GOSSIP.bits()),
                        );
                        ctx.push_action(Act::Emote {
                            target: me,
                            emote_id: EMOTE_ONESHOT_NONE,
                        });
                        talk(ctx, me, SAY_RECRUIT, None);
                        with_state(me, |st| st.schedule_event(EVENT_RECRUIT_2, 3_000));
                    }
                    EVENT_RECRUIT_2 => {
                        let heading = with_state(me, |st| st.f32_slots[0]);
                        let cur = ctx.creature.position;
                        let dest = Position::xyz(
                            cur.x + heading.cos() * 10.0,
                            cur.y + heading.sin() * 10.0,
                            cur.z,
                        );
                        ctx.push_action(Act::SetWalk {
                            target: me,
                            walk: true,
                        });
                        move_point(ctx, me, 0, dest);
                        ctx.push_action(Act::DespawnSelf { delay_ms: 5_000 });
                    }
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
fn finklestein_update_ai(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, player) = with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[0]));
    for ev in due {
        match ev {
            EVENT_TURN_TO_POT => {
                set_facing(ctx, me, 6.230825);
                ctx.push_action(Act::Emote {
                    target: me,
                    emote_id: EMOTE_STATE_USE_STANDING_NO_SHEATHE,
                });
                with_state(me, |st| st.schedule_event(EVENT_TURN_BACK, 11_000));
            }
            EVENT_TURN_BACK => {
                set_facing(ctx, me, 4.886922);
                ctx.push_action(Act::Emote {
                    target: me,
                    emote_id: EMOTE_STATE_NONE,
                });
                let next = rng_range(25_000, 41_000);
                with_state(me, |st| st.schedule_event(EVENT_TURN_TO_POT, next));
            }
            EVENT_EASY_123 | EVENT_MEDIUM_4 | EVENT_MEDIUM_5 | EVENT_HARD_6 => {
                if player.is_empty() {
                    continue;
                }
                let (text_id, spell_id) = match ev {
                    EVENT_EASY_123 => (SAY_EASY_123, SPELL_RANDOM_INGREDIENT_EASY_AURA),
                    EVENT_MEDIUM_4 => (SAY_MEDIUM_4, SPELL_RANDOM_INGREDIENT_MEDIUM_AURA),
                    EVENT_MEDIUM_5 => (SAY_MEDIUM_5, SPELL_RANDOM_INGREDIENT_MEDIUM_AURA),
                    _ => (SAY_HARD_6, SPELL_RANDOM_INGREDIENT_HARD_AURA),
                };
                talk(ctx, me, text_id, Some(player));
                cast(ctx, me, player, spell_id, false);
                with_state(me, |st| st.u32_slots[0] = st.u32_slots[0].saturating_add(1));
            }
            _ => {}
        }
    }
}

/// C++ `npc_alchemist_finklestein` (`zone_zuldrak.cpp:268-375`).
pub(super) fn alchemist_finklestein(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            let delay = rng_range(15_000, 26_000);
            with_state(me, |st| {
                st.guid_slots[0] = ObjectGuid::EMPTY;
                st.u32_slots[0] = 0;
                st.clear_events();
                st.schedule_event(EVENT_TURN_TO_POT, delay);
            });
        }
        CH::SetData if ctx.data_id == 1 && ctx.data_value == 1 => {
            with_state(me, |st| {
                let next_ev = match st.u32_slots[0] {
                    2 | 3 => Some(EVENT_EASY_123),
                    4 => Some(EVENT_MEDIUM_4),
                    5 => Some(EVENT_MEDIUM_5),
                    6 => Some(EVENT_HARD_6),
                    _ => None,
                };
                if let Some(ev) = next_ev {
                    st.schedule_event(ev, 100);
                }
            });
        }
        CH::GossipSelect => {
            ctx.handled = false;
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            ctx.push_action(Act::CloseGossipMenu { player: pg });
            cast(ctx, me, pg, SPELL_ALCHEMIST_APPRENTICE_INVISBUFF, false);
            with_state(me, |st| {
                st.guid_slots[0] = pg;
                st.u32_slots[0] = 1;
                st.schedule_event(EVENT_EASY_123, 100);
            });
        }
        CH::UpdateAi => finklestein_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `go_finklesteins_cauldron` (`zone_zuldrak.cpp:377-386`).
pub(super) fn finklesteins_cauldron(ctx: &mut GameObjectScriptCtxLikeCpp, hook: GH) {
    if hook != GH::OnGossipHello {
        return;
    }
    let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
        return;
    };
    ctx.push_action(Act::cast_spell(pg, pg, SPELL_POT_CHECK, false));
    ctx.handled = true;
}

/// C++ `npc_storm_cloud` (`zone_zuldrak.cpp:639-671`).
pub(super) fn storm_cloud(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => cast(ctx, me, me, SPELL_STORM_VISUAL, true),
        CH::SpellHit if ctx.spell_id == SPELL_GYMERS_GRAB => {
            if ctx.data_id == 1 && ctx.data_value == 0 {
                return;
            }
            let Some(cg) = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    !a.guid.is_empty()
                        && (a.is_creature
                            || a.guid.is_creature_or_vehicle()
                            || a.vehicle_guid.is_some())
                })
                .map(|a| a.guid)
            else {
                return;
            };
            cast(ctx, me, cg, SPELL_RIDE_VEHICLE, true);
            cast(ctx, me, cg, SPELL_HEALING_WINDS, true);
        }
        _ => {}
    }
}
