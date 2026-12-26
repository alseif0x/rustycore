// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `TrinityCore` 3.4.3 `Events/childrens_week.cpp` world-script ports (part 2):
//! `npc_the_biggest_tree`, `at_bring_your_orphan_to`, `npc_grizzlemaw_cw_trigger`,
//! `npc_cw_area_trigger`, and `npc_alexstraza_the_lifebinder`.

use wow_constants::unit::UnitStandStateType;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp, distance_2d_like_cpp, distance_3d_like_cpp,
    with_world_script_state_mut_like_cpp, world_script_rng_range_like_cpp,
};
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp, AreaTriggerScriptCtxLikeCpp, CreatureHookKindLikeCpp,
    CreatureScriptCtxLikeCpp, WorldScriptUnitSnapLikeCpp,
};

use super::childrens_week_1::{
    DISPLAY_INVISIBLE, ORPHAN_BLOOD_ELF, ORPHAN_DRAENEI, ORPHAN_EVENT_LOS_DIST_2D, ORPHAN_HUMAN,
    ORPHAN_ORACLE, ORPHAN_ORCISH, ORPHAN_WOLVAR, POINT_ID_ORIENTATION_ONLY, PhasedOrphanConfig,
    SPELL_ORPHAN_OUT, advance_phased_step, begin_phased_update_step, cache_orphan_from_los,
    dispatch_phased_orphan_script, orphan_approach_point, position_facing,
    push_complete_and_follow, push_orphan_approach_and_talk, push_orphan_face_me, push_talk,
    record_orphan_guid_data, reset_phased_event_state, resolve_creature_orphan_guid,
    unit_snap_entry,
};

// ---- Broadcast text group IDs (`childrens_week.cpp:41-75`) ----
const TEXT_ORACLE_ORPHAN_4: u8 = 4;
const TEXT_ORACLE_ORPHAN_11: u8 = 11;
const TEXT_ORACLE_ORPHAN_12: u8 = 12;
const TEXT_ORACLE_ORPHAN_13: u8 = 13;
const TEXT_ORACLE_ORPHAN_14: u8 = 14;
const TEXT_WOLVAR_ORPHAN_10: u8 = 10;
const TEXT_WOLVAR_ORPHAN_11: u8 = 11;
const TEXT_WOLVAR_ORPHAN_12: u8 = 12;
const TEXT_WOLVAR_ORPHAN_13: u8 = 13;
const TEXT_ALEXSTRASZA_2: u8 = 2;
const TEXT_KRASUS_8: u8 = 8;

// ---- Quest IDs (`childrens_week.cpp:81-105`) ----
const QUEST_THE_BIGGEST_TREE_EVER: u32 = 13_929;
const QUEST_DOWN_AT_THE_DOCKS: u32 = 910;
const QUEST_GATEWAY_TO_THE_FRONTIER: u32 = 911;
const QUEST_BOUGHT_OF_ETERNALS: u32 = 1_479;
const QUEST_SPOOKY_LIGHTHOUSE: u32 = 1_687;
const QUEST_STONEWROUGHT_DAM: u32 = 1_558;
const QUEST_DARK_PORTAL_H: u32 = 10_951;
const QUEST_DARK_PORTAL_A: u32 = 10_952;
const QUEST_LORDAERON_THRONE_ROOM: u32 = 1_800;
const QUEST_AUCHINDOUN_AND_THE_RING: u32 = 10_950;
const QUEST_TIME_TO_VISIT_THE_CAVERNS_H: u32 = 10_963;
const QUEST_TIME_TO_VISIT_THE_CAVERNS_A: u32 = 10_962;
const QUEST_THE_SEAT_OF_THE_NARUU: u32 = 10_956;
const QUEST_CALL_ON_THE_FARSEER: u32 = 10_968;
const QUEST_JHEEL_IS_AT_AERIS_LANDING: u32 = 10_954;
const QUEST_HCHUU_AND_THE_MUSHROOM_PEOPLE: u32 = 10_945;
const QUEST_VISIT_THE_THRONE_OF_ELEMENTS: u32 = 10_953;
const QUEST_NOW_WHEN_I_GROW_UP: u32 = 11_975;
const QUEST_HOME_OF_THE_BEAR_MEN: u32 = 13_930;
const QUEST_THE_DRAGON_QUEEN_ORACLE: u32 = 13_954;
const QUEST_THE_DRAGON_QUEEN_WOLVAR: u32 = 13_955;

// ---- AreaTrigger IDs and trigger NPC entries (`childrens_week.cpp:108-127`, `1050`) ----
const AT_DOWN_AT_THE_DOCKS: u32 = 3_551;
const AT_GATEWAY_TO_THE_FRONTIER: u32 = 3_549;
const AT_LORDAERON_THRONE_ROOM: u32 = 3_547;
const AT_BOUGHT_OF_ETERNALS: u32 = 3_546;
const AT_SPOOKY_LIGHTHOUSE: u32 = 3_552;
const AT_STONEWROUGHT_DAM: u32 = 3_548;
const AT_DARK_PORTAL: u32 = 4_356;

const NPC_CAVERNS_OF_TIME_CW_TRIGGER: u32 = 22_872;
const NPC_EXODAR_01_CW_TRIGGER: u32 = 22_851;
const NPC_EXODAR_02_CW_TRIGGER: u32 = 22_905;
const NPC_AERIS_LANDING_CW_TRIGGER: u32 = 22_838;
const NPC_AUCHINDOUN_CW_TRIGGER: u32 = 22_831;
const NPC_SPOREGGAR_CW_TRIGGER: u32 = 22_829;
const NPC_THRONE_OF_ELEMENTS_CW_TRIGGER: u32 = 22_839;
const NPC_SILVERMOON_01_CW_TRIGGER: u32 = 22_866;
const NPC_KRASUS: u32 = 27_990;
const NPC_SAMURO: u32 = 25_151;

// ---- Emotes, ranges, and orientation constants ----
const EMOTE_ONESHOT_WAVE: u32 = 3;
const EMOTE_ONESHOT_ROAR: u32 = 15;
const EMOTE_ONESHOT_FLEX: u32 = 23;
const EMOTE_ONESHOT_SALUTE: u32 = 66;
const EMOTE_ONESHOT_DANCE: u32 = 94;
const SAMURO_EMOTES: [u32; 5] = [
    EMOTE_ONESHOT_WAVE,
    EMOTE_ONESHOT_ROAR,
    EMOTE_ONESHOT_FLEX,
    EMOTE_ONESHOT_SALUTE,
    EMOTE_ONESHOT_DANCE,
];

const CW_AREA_TRIGGER_LOS_DIST_2D: f32 = 20.0;
const BIGGEST_TREE_INITIAL_TIMER_MS: u32 = 1_000;
const SAMURO_SEARCH_RANGE: f32 = 20.0;
const KRASUS_SEARCH_RANGE: f32 = 10.0;
const ALEXSTRASZA_SETDATA_ORIENTATION: f32 = 1.6049;
const FLAG_HOME_ORIENTATION_SAVED: u8 = 0;
const FLAG_KRASUS_POS_SAVED: u8 = 1;

fn step_the_biggest_tree(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    match phase {
        1 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, None);
            advance_phased_step(me_guid, 2_000);
        }
        2 => {
            push_orphan_face_me(ctx, orphan_guid);
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_4);
            advance_phased_step(me_guid, 5_000);
        }
        3 => {
            push_complete_and_follow(
                ctx,
                player_guid,
                orphan_guid,
                QUEST_THE_BIGGEST_TREE_EVER,
                false,
            );
            reset_phased_event_state(me_guid, BIGGEST_TREE_INITIAL_TIMER_MS);
        }
        _ => reset_phased_event_state(me_guid, BIGGEST_TREE_INITIAL_TIMER_MS),
    }
}

/// C++ `npc_the_biggest_tree` (`childrens_week.cpp:361-451`).
pub(super) fn npc_the_biggest_tree(
    ctx: &mut CreatureScriptCtxLikeCpp,
    hook: CreatureHookKindLikeCpp,
) {
    if hook == CreatureHookKindLikeCpp::JustAppeared {
        let me_guid = ctx.creature.guid;
        reset_phased_event_state(me_guid, BIGGEST_TREE_INITIAL_TIMER_MS);
        ctx.push_action(WorldScriptActionLikeCpp::SetDisplayId {
            target: me_guid,
            display_id: DISPLAY_INVISIBLE,
        });
        return;
    }
    dispatch_phased_orphan_script(
        ctx,
        hook,
        PhasedOrphanConfig {
            quest_id: QUEST_THE_BIGGEST_TREE_EVER,
            orphan_entry: ORPHAN_ORACLE,
            initial_timer_ms: BIGGEST_TREE_INITIAL_TIMER_MS,
            step_fn: step_the_biggest_tree,
        },
    );
}

#[must_use]
const fn bring_orphan_trigger_quest_and_orphan(
    trigger_id: u32,
    team_is_horde: bool,
) -> Option<(u32, u32)> {
    match trigger_id {
        AT_DOWN_AT_THE_DOCKS => Some((QUEST_DOWN_AT_THE_DOCKS, ORPHAN_ORCISH)),
        AT_GATEWAY_TO_THE_FRONTIER => Some((QUEST_GATEWAY_TO_THE_FRONTIER, ORPHAN_ORCISH)),
        AT_LORDAERON_THRONE_ROOM => Some((QUEST_LORDAERON_THRONE_ROOM, ORPHAN_ORCISH)),
        AT_BOUGHT_OF_ETERNALS => Some((QUEST_BOUGHT_OF_ETERNALS, ORPHAN_HUMAN)),
        AT_SPOOKY_LIGHTHOUSE => Some((QUEST_SPOOKY_LIGHTHOUSE, ORPHAN_HUMAN)),
        AT_STONEWROUGHT_DAM => Some((QUEST_STONEWROUGHT_DAM, ORPHAN_HUMAN)),
        AT_DARK_PORTAL => {
            if team_is_horde {
                Some((QUEST_DARK_PORTAL_H, ORPHAN_BLOOD_ELF))
            } else {
                Some((QUEST_DARK_PORTAL_A, ORPHAN_DRAENEI))
            }
        }
        _ => None,
    }
}

#[must_use]
fn resolve_areatrigger_orphan_guid(
    ctx: &AreaTriggerScriptCtxLikeCpp,
    player: &WorldScriptUnitSnapLikeCpp,
    expected_orphan: u32,
) -> ObjectGuid {
    if let Some(caster) = &ctx.caster
        && !caster.guid.is_empty()
        && unit_snap_entry(caster) == expected_orphan
        && caster.owner_guid.is_none_or(|owner| owner == player.guid)
    {
        return caster.guid;
    }
    for unit in &ctx.inside_units {
        if !unit.guid.is_empty()
            && unit_snap_entry(unit) == expected_orphan
            && unit.owner_guid.is_none_or(|owner| owner == player.guid)
        {
            return unit.guid;
        }
    }
    ObjectGuid::EMPTY
}

/// C++ `at_bring_your_orphan_to` (`childrens_week.cpp:940-990`).
pub(super) fn at_bring_your_orphan_to(
    ctx: &mut AreaTriggerScriptCtxLikeCpp,
    hook: AreaTriggerHookKindLikeCpp,
) {
    if hook != AreaTriggerHookKindLikeCpp::OnTrigger || !ctx.entered {
        ctx.handled = false;
        return;
    }
    let Some(player) = &ctx.unit else {
        ctx.handled = false;
        return;
    };
    if !player.is_player || !player.is_alive || !player.has_aura(SPELL_ORPHAN_OUT) {
        ctx.handled = false;
        return;
    }
    let player_guid = player.guid;
    let credit_quest = bring_orphan_trigger_quest_and_orphan(ctx.trigger_id, player.team_is_horde)
        .and_then(|(quest_id, orphan_entry)| {
            let orphan_guid = resolve_areatrigger_orphan_guid(ctx, player, orphan_entry);
            (!orphan_guid.is_empty() && player.has_active_quest(quest_id)).then_some(quest_id)
        });
    if let Some(quest_id) = credit_quest {
        ctx.push_action(WorldScriptActionLikeCpp::AreaExploredOrEventHappens {
            player: player_guid,
            quest_id,
        });
    }
    ctx.handled = true;
}

/// C++ `npc_grizzlemaw_cw_trigger` (`childrens_week.cpp:1080-1109`).
pub(super) fn npc_grizzlemaw_cw_trigger(
    ctx: &mut CreatureScriptCtxLikeCpp,
    hook: CreatureHookKindLikeCpp,
) {
    let me_guid = ctx.creature.guid;
    match hook {
        CreatureHookKindLikeCpp::JustAppeared => {
            ctx.push_action(WorldScriptActionLikeCpp::SetDisplayId {
                target: me_guid,
                display_id: DISPLAY_INVISIBLE,
            });
        }
        CreatureHookKindLikeCpp::SetGuidData => record_orphan_guid_data(me_guid, ctx.data_guid),
        CreatureHookKindLikeCpp::MoveInLineOfSight => {
            let Some(actor) = &ctx.actor else {
                return;
            };
            cache_orphan_from_los(
                me_guid,
                ctx.creature.position,
                actor,
                ORPHAN_EVENT_LOS_DIST_2D,
            );
            if !actor.is_player
                || distance_2d_like_cpp(actor.position, ctx.creature.position)
                    >= ORPHAN_EVENT_LOS_DIST_2D
                || !actor.has_active_quest(QUEST_HOME_OF_THE_BEAR_MEN)
            {
                return;
            }
            let player_guid = actor.guid;
            let orphan_guid = resolve_creature_orphan_guid(ctx, actor, ORPHAN_WOLVAR);
            if !orphan_guid.is_empty() {
                ctx.push_action(WorldScriptActionLikeCpp::AreaExploredOrEventHappens {
                    player: player_guid,
                    quest_id: QUEST_HOME_OF_THE_BEAR_MEN,
                });
                push_talk(ctx, orphan_guid, TEXT_WOLVAR_ORPHAN_10);
            }
        }
        CreatureHookKindLikeCpp::CorpseRemoved => {
            let _ = cleanup_world_script_state_like_cpp(me_guid);
        }
        _ => {}
    }
}

fn cache_tracked_entry_guid(creature_guid: ObjectGuid, target_guid: ObjectGuid, entry: u32) {
    with_world_script_state_mut_like_cpp(creature_guid, |st| {
        st.tracked_guids.retain(|g| g.entry() != entry);
        st.tracked_guids.push(target_guid);
    });
}

fn remove_tracked_entry_guid(creature_guid: ObjectGuid, entry: u32) {
    with_world_script_state_mut_like_cpp(creature_guid, |st| {
        st.tracked_guids.retain(|g| g.entry() != entry);
    });
}

#[must_use]
fn find_tracked_entry_guid(creature_guid: ObjectGuid, entry: u32) -> ObjectGuid {
    with_world_script_state_mut_like_cpp(creature_guid, |st| {
        st.tracked_guids
            .iter()
            .copied()
            .find(|g| !g.is_empty() && g.entry() == entry)
            .unwrap_or(ObjectGuid::EMPTY)
    })
}

#[must_use]
const fn cw_area_trigger_quest_and_orphan(entry: u32, team_is_horde: bool) -> Option<(u32, u32)> {
    match entry {
        NPC_CAVERNS_OF_TIME_CW_TRIGGER => {
            if team_is_horde {
                Some((QUEST_TIME_TO_VISIT_THE_CAVERNS_H, ORPHAN_BLOOD_ELF))
            } else {
                Some((QUEST_TIME_TO_VISIT_THE_CAVERNS_A, ORPHAN_DRAENEI))
            }
        }
        NPC_EXODAR_01_CW_TRIGGER => Some((QUEST_THE_SEAT_OF_THE_NARUU, ORPHAN_DRAENEI)),
        NPC_EXODAR_02_CW_TRIGGER => Some((QUEST_CALL_ON_THE_FARSEER, ORPHAN_DRAENEI)),
        NPC_AERIS_LANDING_CW_TRIGGER => Some((QUEST_JHEEL_IS_AT_AERIS_LANDING, ORPHAN_DRAENEI)),
        NPC_AUCHINDOUN_CW_TRIGGER => Some((QUEST_AUCHINDOUN_AND_THE_RING, ORPHAN_DRAENEI)),
        NPC_SPOREGGAR_CW_TRIGGER => Some((QUEST_HCHUU_AND_THE_MUSHROOM_PEOPLE, ORPHAN_BLOOD_ELF)),
        NPC_THRONE_OF_ELEMENTS_CW_TRIGGER => {
            Some((QUEST_VISIT_THE_THRONE_OF_ELEMENTS, ORPHAN_BLOOD_ELF))
        }
        _ => None,
    }
}

fn handle_cw_area_trigger_los(ctx: &mut CreatureScriptCtxLikeCpp) {
    let me_guid = ctx.creature.guid;
    let me_pos = ctx.creature.position;
    let me_entry = unit_snap_entry(&ctx.creature);
    let Some(actor) = &ctx.actor else {
        return;
    };
    if actor.is_creature && unit_snap_entry(actor) == NPC_SAMURO {
        if distance_3d_like_cpp(me_pos, actor.position) <= SAMURO_SEARCH_RANGE {
            cache_tracked_entry_guid(me_guid, actor.guid, NPC_SAMURO);
        } else {
            remove_tracked_entry_guid(me_guid, NPC_SAMURO);
        }
        return;
    }
    cache_orphan_from_los(me_guid, me_pos, actor, CW_AREA_TRIGGER_LOS_DIST_2D);
    if !actor.is_player
        || distance_2d_like_cpp(me_pos, actor.position) >= CW_AREA_TRIGGER_LOS_DIST_2D
        || !actor.has_aura(SPELL_ORPHAN_OUT)
    {
        return;
    }
    let player_guid = actor.guid;
    if me_entry == NPC_SILVERMOON_01_CW_TRIGGER {
        let ready = actor.has_active_quest(QUEST_NOW_WHEN_I_GROW_UP)
            && !resolve_creature_orphan_guid(ctx, actor, ORPHAN_BLOOD_ELF).is_empty();
        if ready {
            ctx.push_action(WorldScriptActionLikeCpp::AreaExploredOrEventHappens {
                player: player_guid,
                quest_id: QUEST_NOW_WHEN_I_GROW_UP,
            });
            let samuro_guid = find_tracked_entry_guid(me_guid, NPC_SAMURO);
            if !samuro_guid.is_empty() {
                let idx =
                    world_script_rng_range_like_cpp(0, (SAMURO_EMOTES.len() - 1) as u32) as usize;
                ctx.push_action(WorldScriptActionLikeCpp::Emote {
                    target: samuro_guid,
                    emote_id: SAMURO_EMOTES[idx],
                });
            }
        }
        return;
    }
    let credit_quest = cw_area_trigger_quest_and_orphan(me_entry, actor.team_is_horde).and_then(
        |(quest_id, orphan_entry)| {
            (!resolve_creature_orphan_guid(ctx, actor, orphan_entry).is_empty()
                && actor.has_active_quest(quest_id))
            .then_some(quest_id)
        },
    );
    if let Some(quest_id) = credit_quest {
        ctx.push_action(WorldScriptActionLikeCpp::AreaExploredOrEventHappens {
            player: player_guid,
            quest_id,
        });
    }
}

/// C++ `npc_cw_area_trigger` (`childrens_week.cpp:995-1075`).
pub(super) fn npc_cw_area_trigger(
    ctx: &mut CreatureScriptCtxLikeCpp,
    hook: CreatureHookKindLikeCpp,
) {
    let me_guid = ctx.creature.guid;
    match hook {
        CreatureHookKindLikeCpp::JustAppeared => {
            ctx.push_action(WorldScriptActionLikeCpp::SetDisplayId {
                target: me_guid,
                display_id: DISPLAY_INVISIBLE,
            });
        }
        CreatureHookKindLikeCpp::SetGuidData => {
            if !ctx.data_guid.is_empty()
                && ctx.data_guid.is_any_type_creature()
                && ctx.data_guid.entry() == NPC_SAMURO
            {
                cache_tracked_entry_guid(me_guid, ctx.data_guid, NPC_SAMURO);
            } else {
                record_orphan_guid_data(me_guid, ctx.data_guid);
            }
        }
        CreatureHookKindLikeCpp::MoveInLineOfSight => handle_cw_area_trigger_los(ctx),
        CreatureHookKindLikeCpp::CorpseRemoved => {
            let _ = cleanup_world_script_state_like_cpp(me_guid);
        }
        _ => {}
    }
}

fn alexstrasza_home_orientation(creature_guid: ObjectGuid, current_o: f32) -> f32 {
    with_world_script_state_mut_like_cpp(creature_guid, |st| {
        if !st.has_flag(FLAG_HOME_ORIENTATION_SAVED) {
            st.f32_slots[0] = current_o;
            st.set_flag(FLAG_HOME_ORIENTATION_SAVED, true);
        }
        st.f32_slots[0]
    })
}

fn alexstrasza_set_data(ctx: &mut CreatureScriptCtxLikeCpp) {
    let me_guid = ctx.creature.guid;
    let pos = ctx.creature.position;
    let home_o = alexstrasza_home_orientation(me_guid, pos.orientation);
    if ctx.data_id != 0 {
        return;
    }
    let next_o = match ctx.data_value {
        1 => ALEXSTRASZA_SETDATA_ORIENTATION,
        2 => home_o,
        _ => return,
    };
    ctx.push_action(WorldScriptActionLikeCpp::MovePoint {
        target: me_guid,
        point_id: POINT_ID_ORIENTATION_ONLY,
        destination: Position::new(pos.x, pos.y, pos.z, next_o),
    });
}

fn alexstrasza_move_in_los(ctx: &CreatureScriptCtxLikeCpp) {
    let me_guid = ctx.creature.guid;
    let me_pos = ctx.creature.position;
    let _ = alexstrasza_home_orientation(me_guid, me_pos.orientation);
    let Some(actor) = &ctx.actor else {
        return;
    };
    if actor.is_creature && unit_snap_entry(actor) == NPC_KRASUS {
        if distance_3d_like_cpp(me_pos, actor.position) <= KRASUS_SEARCH_RANGE {
            cache_tracked_entry_guid(me_guid, actor.guid, NPC_KRASUS);
            with_world_script_state_mut_like_cpp(me_guid, |st| {
                st.f32_slots[1] = actor.position.x;
                st.f32_slots[2] = actor.position.y;
                st.f32_slots[3] = actor.position.z;
                st.set_flag(FLAG_KRASUS_POS_SAVED, true);
            });
        } else {
            remove_tracked_entry_guid(me_guid, NPC_KRASUS);
            with_world_script_state_mut_like_cpp(me_guid, |st| {
                st.set_flag(FLAG_KRASUS_POS_SAVED, false);
            });
        }
        return;
    }
    cache_orphan_from_los(me_guid, me_pos, actor, ORPHAN_EVENT_LOS_DIST_2D);
    if !actor.is_player || distance_2d_like_cpp(actor.position, me_pos) >= ORPHAN_EVENT_LOS_DIST_2D
    {
        return;
    }
    let already_active = with_world_script_state_mut_like_cpp(me_guid, |st| st.phase != 0);
    if already_active {
        return;
    }
    let (orphan_entry, start_phase) = if actor.has_active_quest(QUEST_THE_DRAGON_QUEEN_ORACLE) {
        (ORPHAN_ORACLE, 1u8)
    } else if actor.has_active_quest(QUEST_THE_DRAGON_QUEEN_WOLVAR) {
        (ORPHAN_WOLVAR, 7u8)
    } else {
        return;
    };
    let orphan_guid = resolve_creature_orphan_guid(ctx, actor, orphan_entry);
    if orphan_guid.is_empty() {
        return;
    }
    with_world_script_state_mut_like_cpp(me_guid, |st| {
        if st.phase == 0 {
            st.guid_slots[0] = actor.guid;
            st.guid_slots[1] = orphan_guid;
            st.u32_slots[0] = 0;
            st.phase = start_phase;
        }
    });
}

fn alexstrasza_oracle_phase(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    let me_pos = ctx.creature.position;
    match phase {
        1 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, Some(TEXT_ORACLE_ORPHAN_11));
            advance_phased_step(me_guid, 5_000);
        }
        2 => {
            push_orphan_face_me(ctx, orphan_guid);
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_12);
            advance_phased_step(me_guid, 5_000);
        }
        3 => {
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_13);
            advance_phased_step(me_guid, 5_000);
        }
        4 => {
            push_talk(ctx, me_guid, TEXT_ALEXSTRASZA_2);
            ctx.push_action(WorldScriptActionLikeCpp::SetStandState {
                target: me_guid,
                stand_state: UnitStandStateType::Kneel as u8,
            });
            let approach = orphan_approach_point(me_pos);
            ctx.push_action(WorldScriptActionLikeCpp::MovePoint {
                target: me_guid,
                point_id: POINT_ID_ORIENTATION_ONLY,
                destination: position_facing(me_pos, approach),
            });
            advance_phased_step(me_guid, 5_000);
        }
        5 => {
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_14);
            advance_phased_step(me_guid, 5_000);
        }
        6 => {
            let home_o = alexstrasza_home_orientation(me_guid, me_pos.orientation);
            ctx.push_action(WorldScriptActionLikeCpp::SetStandState {
                target: me_guid,
                stand_state: UnitStandStateType::Stand as u8,
            });
            ctx.push_action(WorldScriptActionLikeCpp::MovePoint {
                target: me_guid,
                point_id: POINT_ID_ORIENTATION_ONLY,
                destination: Position::new(me_pos.x, me_pos.y, me_pos.z, home_o),
            });
            push_complete_and_follow(
                ctx,
                player_guid,
                orphan_guid,
                QUEST_THE_DRAGON_QUEEN_ORACLE,
                false,
            );
            reset_phased_event_state(me_guid, 0);
        }
        _ => reset_phased_event_state(me_guid, 0),
    }
}

fn alexstrasza_wolvar_phase(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    match phase {
        7 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, Some(TEXT_WOLVAR_ORPHAN_11));
            advance_phased_step(me_guid, 5_000);
        }
        8 => {
            let krasus_guid = if !ctx.data_guid.is_empty()
                && ctx.data_guid.is_any_type_creature()
                && ctx.data_guid.entry() == NPC_KRASUS
            {
                ctx.data_guid
            } else {
                find_tracked_entry_guid(me_guid, NPC_KRASUS)
            };
            if !krasus_guid.is_empty() {
                let krasus_pos = with_world_script_state_mut_like_cpp(me_guid, |st| {
                    st.has_flag(FLAG_KRASUS_POS_SAVED)
                        .then(|| Position::xyz(st.f32_slots[1], st.f32_slots[2], st.f32_slots[3]))
                });
                if let Some(pos) = krasus_pos {
                    let approach = orphan_approach_point(ctx.creature.position);
                    ctx.push_action(WorldScriptActionLikeCpp::MovePoint {
                        target: orphan_guid,
                        point_id: POINT_ID_ORIENTATION_ONLY,
                        destination: position_facing(approach, pos),
                    });
                }
                push_talk(ctx, krasus_guid, TEXT_KRASUS_8);
            }
            advance_phased_step(me_guid, 5_000);
        }
        9 => {
            push_talk(ctx, orphan_guid, TEXT_WOLVAR_ORPHAN_12);
            advance_phased_step(me_guid, 5_000);
        }
        10 => {
            push_orphan_face_me(ctx, orphan_guid);
            push_talk(ctx, me_guid, TEXT_ALEXSTRASZA_2);
            advance_phased_step(me_guid, 5_000);
        }
        11 => {
            push_talk(ctx, orphan_guid, TEXT_WOLVAR_ORPHAN_13);
            advance_phased_step(me_guid, 5_000);
        }
        12 => {
            push_complete_and_follow(
                ctx,
                player_guid,
                orphan_guid,
                QUEST_THE_DRAGON_QUEEN_WOLVAR,
                false,
            );
            reset_phased_event_state(me_guid, 0);
        }
        _ => reset_phased_event_state(me_guid, 0),
    }
}

/// C++ `npc_alexstraza_the_lifebinder` (`childrens_week.cpp:771-934`).
pub(super) fn npc_alexstraza_the_lifebinder(
    ctx: &mut CreatureScriptCtxLikeCpp,
    hook: CreatureHookKindLikeCpp,
) {
    let me_guid = ctx.creature.guid;
    match hook {
        CreatureHookKindLikeCpp::JustAppeared | CreatureHookKindLikeCpp::Reset => {
            let _ = alexstrasza_home_orientation(me_guid, ctx.creature.position.orientation);
            reset_phased_event_state(me_guid, 0);
        }
        CreatureHookKindLikeCpp::SetData => alexstrasza_set_data(ctx),
        CreatureHookKindLikeCpp::SetGuidData => {
            if !ctx.data_guid.is_empty()
                && ctx.data_guid.is_any_type_creature()
                && ctx.data_guid.entry() == NPC_KRASUS
            {
                cache_tracked_entry_guid(me_guid, ctx.data_guid, NPC_KRASUS);
            } else {
                record_orphan_guid_data(me_guid, ctx.data_guid);
            }
        }
        CreatureHookKindLikeCpp::MoveInLineOfSight => alexstrasza_move_in_los(ctx),
        CreatureHookKindLikeCpp::UpdateAi => {
            let Some((phase, player_guid, orphan_guid)) =
                begin_phased_update_step(me_guid, ctx.diff_ms, 0)
            else {
                return;
            };
            if phase <= 6 {
                alexstrasza_oracle_phase(ctx, phase, player_guid, orphan_guid);
            } else {
                alexstrasza_wolvar_phase(ctx, phase, player_guid, orphan_guid);
            }
        }
        CreatureHookKindLikeCpp::CorpseRemoved => {
            let _ = cleanup_world_script_state_like_cpp(me_guid);
        }
        _ => {}
    }
}
