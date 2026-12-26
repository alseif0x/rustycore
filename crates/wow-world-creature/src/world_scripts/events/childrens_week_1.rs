// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `TrinityCore` 3.4.3 `Events/childrens_week.cpp` world-script ports (part 1):
//! shared constants/helpers, phased orphan-tour `CreatureScript`s (`1..=5`), and
//! the unified registration entry point for all 10 Children's Week scripts in
//! exact `AddSC_event_childrens_week()` registration order.

use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp, cleanup_world_script_state_like_cpp, distance_2d_like_cpp,
    with_world_script_state_mut_like_cpp,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp, AreaTriggerScriptHandlerLikeCpp, CreatureHookKindLikeCpp,
    CreatureScriptCtxLikeCpp, CreatureScriptHandlerLikeCpp, WorldScriptUnitSnapLikeCpp,
};
use crate::{PET_FOLLOW_ANGLE_LIKE_CPP, PET_FOLLOW_DIST_LIKE_CPP};

use super::childrens_week_2::{
    at_bring_your_orphan_to, npc_alexstraza_the_lifebinder, npc_cw_area_trigger,
    npc_grizzlemaw_cw_trigger, npc_the_biggest_tree,
};

/// Exact set of all 10 `Events/childrens_week.cpp` script names in
/// `AddSC_event_childrens_week()` registration order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_CW: &[&str] = &[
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

// ---- Orphan creature entries (`childrens_week.cpp:26-34`) ----
pub(super) const ORPHAN_ORACLE: u32 = 33_533;
pub(super) const ORPHAN_WOLVAR: u32 = 33_532;
pub(super) const ORPHAN_BLOOD_ELF: u32 = 22_817;
pub(super) const ORPHAN_DRAENEI: u32 = 22_818;
pub(super) const ORPHAN_HUMAN: u32 = 14_305;
pub(super) const ORPHAN_ORCISH: u32 = 14_444;

// ---- Broadcast text group IDs (`childrens_week.cpp:36-75`, `647`) ----
const TEXT_ORACLE_ORPHAN_1: u8 = 1;
const TEXT_ORACLE_ORPHAN_2: u8 = 2;
const TEXT_ORACLE_ORPHAN_3: u8 = 3;
const TEXT_ORACLE_ORPHAN_5: u8 = 5;
const TEXT_ORACLE_ORPHAN_6: u8 = 6;
const TEXT_ORACLE_ORPHAN_7: u8 = 7;
const TEXT_ORACLE_ORPHAN_8: u8 = 8;
const TEXT_ORACLE_ORPHAN_9: u8 = 9;
const TEXT_ORACLE_ORPHAN_10: u8 = 10;

const TEXT_WOLVAR_ORPHAN_1: u8 = 1;
const TEXT_WOLVAR_ORPHAN_2: u8 = 2;
const TEXT_WOLVAR_ORPHAN_3: u8 = 3;
const TEXT_WOLVAR_ORPHAN_4: u8 = 4;
const TEXT_WOLVAR_ORPHAN_5: u8 = 5;

const TEXT_WINTERFIN_PLAYMATE_1: u8 = 1;
const TEXT_WINTERFIN_PLAYMATE_2: u8 = 2;
const TEXT_SNOWFALL_GLADE_PLAYMATE_1: u8 = 1;
const TEXT_SNOWFALL_GLADE_PLAYMATE_2: u8 = 2;
const TEXT_SOO_ROO_1: u8 = 1;
const TEXT_ELDER_KEKEK_1: u8 = 1;
const SAY_ACTIVATION: u8 = 0;

// ---- Quest IDs (`childrens_week.cpp:77-106`, `648`) ----
const QUEST_PLAYMATE_WOLVAR: u32 = 13_951;
const QUEST_PLAYMATE_ORACLE: u32 = 13_950;
const QUEST_THE_BRONZE_DRAGONSHRINE_ORACLE: u32 = 13_933;
const QUEST_THE_BRONZE_DRAGONSHRINE_WOLVAR: u32 = 13_934;
const QUEST_MEETING_A_GREAT_ONE: u32 = 13_956;
const QUEST_THE_ACTIVATION_RUNE: u32 = 12_547;

// ---- Spells, emotes, display IDs, and geometry constants ----
const SPELL_SNOWBALL: u32 = 21_343;
pub(super) const SPELL_ORPHAN_OUT: u32 = 58_818;
pub(super) const DISPLAY_INVISIBLE: u32 = 11_686;

const EMOTE_STATE_DANCE: u32 = 10;
const EMOTE_STATE_NONE: u32 = 30;

pub(super) const ORPHAN_EVENT_LOS_DIST_2D: f32 = 10.0;
const ORPHAN_APPROACH_DIST: f32 = 5.0;
const POINT_ID_APPROACH: u32 = 0;
pub(super) const POINT_ID_ORIENTATION_ONLY: u32 = u32::MAX;

#[derive(Clone, Copy)]
pub(super) struct PhasedOrphanConfig {
    pub(super) quest_id: u32,
    pub(super) orphan_entry: u32,
    pub(super) initial_timer_ms: u32,
    pub(super) step_fn: fn(&mut CreatureScriptCtxLikeCpp, u8, ObjectGuid, ObjectGuid),
}

#[must_use]
const fn is_orphan_entry(entry: u32) -> bool {
    matches!(
        entry,
        ORPHAN_ORACLE
            | ORPHAN_WOLVAR
            | ORPHAN_BLOOD_ELF
            | ORPHAN_DRAENEI
            | ORPHAN_HUMAN
            | ORPHAN_ORCISH
    )
}

#[must_use]
pub(super) fn unit_snap_entry(snap: &WorldScriptUnitSnapLikeCpp) -> u32 {
    if snap.entry == 0 {
        snap.guid.entry()
    } else {
        snap.entry
    }
}

/// C++ `me->GetPositionX() + cos(o) * 5, me->GetPositionY() + sin(o) * 5, z`.
#[must_use]
pub(super) fn orphan_approach_point(me_pos: Position) -> Position {
    Position::new(
        me_pos.x + me_pos.orientation.cos() * ORPHAN_APPROACH_DIST,
        me_pos.y + me_pos.orientation.sin() * ORPHAN_APPROACH_DIST,
        me_pos.z,
        me_pos.orientation,
    )
}

/// In-place position with orientation facing `toward` (`SetFacingToObject`).
#[must_use]
pub(super) fn position_facing(from: Position, toward: Position) -> Position {
    Position::new(from.x, from.y, from.z, from.angle_to(&toward))
}

pub(super) fn push_talk(ctx: &mut CreatureScriptCtxLikeCpp, speaker: ObjectGuid, text_id: u8) {
    ctx.push_action(WorldScriptActionLikeCpp::Talk {
        speaker,
        text_id,
        target: None,
    });
}

fn reset_phased_slots(st: &mut WorldScriptEntityStateLikeCpp, initial_timer: u32) {
    st.phase = 0;
    st.u32_slots[0] = initial_timer;
    st.guid_slots[0] = ObjectGuid::EMPTY;
    st.guid_slots[1] = ObjectGuid::EMPTY;
}

pub(super) fn reset_phased_event_state(creature_guid: ObjectGuid, initial_timer: u32) {
    with_world_script_state_mut_like_cpp(creature_guid, |st| {
        reset_phased_slots(st, initial_timer);
    });
}

pub(super) fn record_orphan_guid_data(creature_guid: ObjectGuid, data_guid: ObjectGuid) {
    if !data_guid.is_empty()
        && data_guid.is_any_type_creature()
        && is_orphan_entry(data_guid.entry())
    {
        with_world_script_state_mut_like_cpp(creature_guid, |st| {
            st.guid_slots[2] = data_guid;
            st.guid_slots[3] = ObjectGuid::EMPTY;
        });
    }
}

pub(super) fn cache_orphan_from_los(
    creature_guid: ObjectGuid,
    me_pos: Position,
    actor: &WorldScriptUnitSnapLikeCpp,
    max_dist_2d: f32,
) {
    let entry = unit_snap_entry(actor);
    if !actor.is_creature || !is_orphan_entry(entry) {
        return;
    }
    if distance_2d_like_cpp(me_pos, actor.position) < max_dist_2d {
        with_world_script_state_mut_like_cpp(creature_guid, |st| {
            st.guid_slots[2] = actor.guid;
            st.guid_slots[3] = actor.owner_guid.unwrap_or(ObjectGuid::EMPTY);
        });
    }
}

/// C++ `getOrphanGUID(Player* player, uint32 orphan)` (`childrens_week.cpp:137-144`).
///
/// Requires `SPELL_ORPHAN_OUT` (`58818`) on `player` and matches the orphan
/// entry from either explicit `ctx.data_guid` or the creature's cached `LoS`
/// orphan record for `player`.
#[must_use]
pub(super) fn resolve_creature_orphan_guid(
    ctx: &CreatureScriptCtxLikeCpp,
    player: &WorldScriptUnitSnapLikeCpp,
    expected_orphan: u32,
) -> ObjectGuid {
    if !player.has_aura(SPELL_ORPHAN_OUT) {
        return ObjectGuid::EMPTY;
    }
    if !ctx.data_guid.is_empty() {
        return if ctx.data_guid.is_any_type_creature() && ctx.data_guid.entry() == expected_orphan {
            ctx.data_guid
        } else {
            ObjectGuid::EMPTY
        };
    }
    with_world_script_state_mut_like_cpp(ctx.creature.guid, |st| {
        let cached_orphan = st.guid_slots[2];
        let cached_owner = st.guid_slots[3];
        if !cached_orphan.is_empty()
            && cached_orphan.is_any_type_creature()
            && cached_orphan.entry() == expected_orphan
            && (cached_owner.is_empty() || cached_owner == player.guid)
        {
            cached_orphan
        } else {
            ObjectGuid::EMPTY
        }
    })
}

fn try_start_phased_orphan_event(ctx: &CreatureScriptCtxLikeCpp, cfg: PhasedOrphanConfig) {
    let Some(actor) = &ctx.actor else {
        return;
    };
    cache_orphan_from_los(
        ctx.creature.guid,
        ctx.creature.position,
        actor,
        ORPHAN_EVENT_LOS_DIST_2D,
    );
    if !actor.is_player
        || distance_2d_like_cpp(actor.position, ctx.creature.position) >= ORPHAN_EVENT_LOS_DIST_2D
        || !actor.has_active_quest(cfg.quest_id)
    {
        return;
    }
    let already_active =
        with_world_script_state_mut_like_cpp(ctx.creature.guid, |st| st.phase != 0);
    if already_active {
        return;
    }
    let orphan_guid = resolve_creature_orphan_guid(ctx, actor, cfg.orphan_entry);
    if orphan_guid.is_empty() {
        return;
    }
    with_world_script_state_mut_like_cpp(ctx.creature.guid, |st| {
        if st.phase == 0 {
            st.guid_slots[0] = actor.guid;
            st.guid_slots[1] = orphan_guid;
            st.u32_slots[0] = cfg.initial_timer_ms;
            st.phase = 1;
        }
    });
}

#[must_use]
pub(super) fn begin_phased_update_step(
    creature_guid: ObjectGuid,
    diff_ms: u32,
    initial_timer: u32,
) -> Option<(u8, ObjectGuid, ObjectGuid)> {
    with_world_script_state_mut_like_cpp(creature_guid, |st| {
        if st.phase == 0 {
            return None;
        }
        if st.u32_slots[0] > diff_ms {
            st.u32_slots[0] -= diff_ms;
            return None;
        }
        let player_guid = st.guid_slots[0];
        let orphan_guid = st.guid_slots[1];
        if player_guid.is_empty() || orphan_guid.is_empty() {
            reset_phased_slots(st, initial_timer);
            return None;
        }
        Some((st.phase, player_guid, orphan_guid))
    })
}

pub(super) fn advance_phased_step(creature_guid: ObjectGuid, next_timer: u32) {
    with_world_script_state_mut_like_cpp(creature_guid, |st| {
        st.u32_slots[0] = next_timer;
        st.phase = st.phase.saturating_add(1);
    });
}

pub(super) fn push_orphan_approach_and_talk(
    ctx: &mut CreatureScriptCtxLikeCpp,
    orphan_guid: ObjectGuid,
    text_id: Option<u8>,
) {
    ctx.push_action(WorldScriptActionLikeCpp::MovePoint {
        target: orphan_guid,
        point_id: POINT_ID_APPROACH,
        destination: orphan_approach_point(ctx.creature.position),
    });
    if let Some(id) = text_id {
        push_talk(ctx, orphan_guid, id);
    }
}

pub(super) fn push_orphan_face_me(ctx: &mut CreatureScriptCtxLikeCpp, orphan_guid: ObjectGuid) {
    let approach = orphan_approach_point(ctx.creature.position);
    ctx.push_action(WorldScriptActionLikeCpp::MovePoint {
        target: orphan_guid,
        point_id: POINT_ID_ORIENTATION_ONLY,
        destination: position_facing(approach, ctx.creature.position),
    });
}

pub(super) fn push_complete_and_follow(
    ctx: &mut CreatureScriptCtxLikeCpp,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
    quest_id: u32,
    follow_first: bool,
) {
    let credit = WorldScriptActionLikeCpp::AreaExploredOrEventHappens {
        player: player_guid,
        quest_id,
    };
    let follow = WorldScriptActionLikeCpp::MoveFollow {
        target: orphan_guid,
        follow_target: player_guid,
        distance: PET_FOLLOW_DIST_LIKE_CPP,
        angle: PET_FOLLOW_ANGLE_LIKE_CPP,
    };
    if follow_first {
        ctx.push_action(follow);
        ctx.push_action(credit);
    } else {
        ctx.push_action(credit);
        ctx.push_action(follow);
    }
}

pub(super) fn dispatch_phased_orphan_script(
    ctx: &mut CreatureScriptCtxLikeCpp,
    hook: CreatureHookKindLikeCpp,
    cfg: PhasedOrphanConfig,
) {
    let me_guid = ctx.creature.guid;
    match hook {
        CreatureHookKindLikeCpp::Reset => reset_phased_event_state(me_guid, cfg.initial_timer_ms),
        CreatureHookKindLikeCpp::SetGuidData => record_orphan_guid_data(me_guid, ctx.data_guid),
        CreatureHookKindLikeCpp::MoveInLineOfSight => try_start_phased_orphan_event(ctx, cfg),
        CreatureHookKindLikeCpp::UpdateAi => {
            if let Some((phase, player_guid, orphan_guid)) =
                begin_phased_update_step(me_guid, ctx.diff_ms, cfg.initial_timer_ms)
            {
                (cfg.step_fn)(ctx, phase, player_guid, orphan_guid);
            }
        }
        CreatureHookKindLikeCpp::CorpseRemoved => {
            let _ = cleanup_world_script_state_like_cpp(me_guid);
        }
        _ => {}
    }
}

fn step_elder_kekek(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    match phase {
        1 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, Some(TEXT_WOLVAR_ORPHAN_4));
            advance_phased_step(me_guid, 3_000);
        }
        2 => {
            push_talk(ctx, me_guid, TEXT_ELDER_KEKEK_1);
            advance_phased_step(me_guid, 6_000);
        }
        3 => {
            push_talk(ctx, orphan_guid, TEXT_WOLVAR_ORPHAN_5);
            push_complete_and_follow(
                ctx,
                player_guid,
                orphan_guid,
                QUEST_THE_BRONZE_DRAGONSHRINE_WOLVAR,
                false,
            );
            reset_phased_event_state(me_guid, 0);
        }
        _ => reset_phased_event_state(me_guid, 0),
    }
}

/// C++ `npc_elder_kekek` (`childrens_week.cpp:553-643`).
fn npc_elder_kekek(ctx: &mut CreatureScriptCtxLikeCpp, hook: CreatureHookKindLikeCpp) {
    dispatch_phased_orphan_script(
        ctx,
        hook,
        PhasedOrphanConfig {
            quest_id: QUEST_THE_BRONZE_DRAGONSHRINE_WOLVAR,
            orphan_entry: ORPHAN_WOLVAR,
            initial_timer_ms: 0,
            step_fn: step_elder_kekek,
        },
    );
}

fn step_high_oracle_soo_roo(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    match phase {
        1 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, Some(TEXT_ORACLE_ORPHAN_5));
            advance_phased_step(me_guid, 3_000);
        }
        2 => {
            push_orphan_face_me(ctx, orphan_guid);
            push_talk(ctx, me_guid, TEXT_SOO_ROO_1);
            advance_phased_step(me_guid, 6_000);
        }
        3 => {
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_6);
            push_complete_and_follow(
                ctx,
                player_guid,
                orphan_guid,
                QUEST_THE_BRONZE_DRAGONSHRINE_ORACLE,
                false,
            );
            reset_phased_event_state(me_guid, 0);
        }
        _ => reset_phased_event_state(me_guid, 0),
    }
}

/// C++ `npc_high_oracle_soo_roo` (`childrens_week.cpp:456-548`).
fn npc_high_oracle_soo_roo(ctx: &mut CreatureScriptCtxLikeCpp, hook: CreatureHookKindLikeCpp) {
    dispatch_phased_orphan_script(
        ctx,
        hook,
        PhasedOrphanConfig {
            quest_id: QUEST_THE_BRONZE_DRAGONSHRINE_ORACLE,
            orphan_entry: ORPHAN_ORACLE,
            initial_timer_ms: 0,
            step_fn: step_high_oracle_soo_roo,
        },
    );
}

fn step_winterfin_playmate(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    match phase {
        1 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, Some(TEXT_ORACLE_ORPHAN_1));
            advance_phased_step(me_guid, 3_000);
        }
        2 => {
            push_orphan_face_me(ctx, orphan_guid);
            push_talk(ctx, me_guid, TEXT_WINTERFIN_PLAYMATE_1);
            ctx.push_action(WorldScriptActionLikeCpp::Emote {
                target: me_guid,
                emote_id: EMOTE_STATE_DANCE,
            });
            advance_phased_step(me_guid, 3_000);
        }
        3 => {
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_2);
            advance_phased_step(me_guid, 3_000);
        }
        4 => {
            push_talk(ctx, me_guid, TEXT_WINTERFIN_PLAYMATE_2);
            advance_phased_step(me_guid, 5_000);
        }
        5 => {
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_3);
            ctx.push_action(WorldScriptActionLikeCpp::Emote {
                target: me_guid,
                emote_id: EMOTE_STATE_NONE,
            });
            push_complete_and_follow(ctx, player_guid, orphan_guid, QUEST_PLAYMATE_ORACLE, false);
            reset_phased_event_state(me_guid, 0);
        }
        _ => reset_phased_event_state(me_guid, 0),
    }
}

/// C++ `npc_winterfin_playmate` (`childrens_week.cpp:149-250`).
fn npc_winterfin_playmate(ctx: &mut CreatureScriptCtxLikeCpp, hook: CreatureHookKindLikeCpp) {
    dispatch_phased_orphan_script(
        ctx,
        hook,
        PhasedOrphanConfig {
            quest_id: QUEST_PLAYMATE_ORACLE,
            orphan_entry: ORPHAN_ORACLE,
            initial_timer_ms: 0,
            step_fn: step_winterfin_playmate,
        },
    );
}

fn step_snowfall_glade_playmate(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    match phase {
        1 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, Some(TEXT_WOLVAR_ORPHAN_1));
            advance_phased_step(me_guid, 5_000);
        }
        2 => {
            push_orphan_face_me(ctx, orphan_guid);
            push_talk(ctx, me_guid, TEXT_SNOWFALL_GLADE_PLAYMATE_1);
            ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                me_guid,
                orphan_guid,
                SPELL_SNOWBALL,
                false,
            ));
            advance_phased_step(me_guid, 5_000);
        }
        3 => {
            push_talk(ctx, me_guid, TEXT_SNOWFALL_GLADE_PLAYMATE_2);
            advance_phased_step(me_guid, 5_000);
        }
        4 => {
            push_talk(ctx, orphan_guid, TEXT_WOLVAR_ORPHAN_2);
            ctx.push_action(WorldScriptActionLikeCpp::cast_spell(
                orphan_guid,
                me_guid,
                SPELL_SNOWBALL,
                false,
            ));
            advance_phased_step(me_guid, 5_000);
        }
        5 => {
            push_talk(ctx, orphan_guid, TEXT_WOLVAR_ORPHAN_3);
            push_complete_and_follow(ctx, player_guid, orphan_guid, QUEST_PLAYMATE_WOLVAR, false);
            reset_phased_event_state(me_guid, 0);
        }
        _ => reset_phased_event_state(me_guid, 0),
    }
}

/// C++ `npc_snowfall_glade_playmate` (`childrens_week.cpp:255-356`).
fn npc_snowfall_glade_playmate(ctx: &mut CreatureScriptCtxLikeCpp, hook: CreatureHookKindLikeCpp) {
    dispatch_phased_orphan_script(
        ctx,
        hook,
        PhasedOrphanConfig {
            quest_id: QUEST_PLAYMATE_WOLVAR,
            orphan_entry: ORPHAN_WOLVAR,
            initial_timer_ms: 0,
            step_fn: step_snowfall_glade_playmate,
        },
    );
}

fn step_the_etymidian(
    ctx: &mut CreatureScriptCtxLikeCpp,
    phase: u8,
    player_guid: ObjectGuid,
    orphan_guid: ObjectGuid,
) {
    let me_guid = ctx.creature.guid;
    match phase {
        1 => {
            push_orphan_approach_and_talk(ctx, orphan_guid, Some(TEXT_ORACLE_ORPHAN_7));
            advance_phased_step(me_guid, 5_000);
        }
        2 => {
            push_orphan_face_me(ctx, orphan_guid);
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_8);
            advance_phased_step(me_guid, 5_000);
        }
        3 => {
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_9);
            advance_phased_step(me_guid, 5_000);
        }
        4 => {
            push_talk(ctx, orphan_guid, TEXT_ORACLE_ORPHAN_10);
            advance_phased_step(me_guid, 5_000);
        }
        5 => {
            push_complete_and_follow(
                ctx,
                player_guid,
                orphan_guid,
                QUEST_MEETING_A_GREAT_ONE,
                true,
            );
            reset_phased_event_state(me_guid, 0);
        }
        _ => reset_phased_event_state(me_guid, 0),
    }
}

/// C++ `npc_the_etymidian` (`childrens_week.cpp:655-766`).
fn npc_the_etymidian(ctx: &mut CreatureScriptCtxLikeCpp, hook: CreatureHookKindLikeCpp) {
    if hook == CreatureHookKindLikeCpp::QuestReward {
        if ctx.quest_id == QUEST_THE_ACTIVATION_RUNE {
            push_talk(ctx, ctx.creature.guid, SAY_ACTIVATION);
        }
        return;
    }
    dispatch_phased_orphan_script(
        ctx,
        hook,
        PhasedOrphanConfig {
            quest_id: QUEST_MEETING_A_GREAT_ONE,
            orphan_entry: ORPHAN_ORACLE,
            initial_timer_ms: 0,
            step_fn: step_the_etymidian,
        },
    );
}

/// Register all 10 `Events/childrens_week.cpp` world scripts in exact C++
/// `AddSC_event_childrens_week()` registration order.
pub(crate) fn register_childrens_week(reg: &mut WorldScriptRegistryLikeCpp) {
    use AreaTriggerHookKindLikeCpp as AtH;
    use CreatureHookKindLikeCpp as CH;

    const PHASED_HOOKS: &[CH] = &[
        CH::Reset,
        CH::MoveInLineOfSight,
        CH::UpdateAi,
        CH::SetGuidData,
        CH::CorpseRemoved,
    ];
    const TRIGGER_HOOKS: &[CH] = &[
        CH::JustAppeared,
        CH::MoveInLineOfSight,
        CH::SetGuidData,
        CH::CorpseRemoved,
    ];

    reg.register_creature_script(
        "npc_elder_kekek",
        CreatureScriptHandlerLikeCpp::new(PHASED_HOOKS, npc_elder_kekek),
    );
    reg.register_creature_script(
        "npc_high_oracle_soo_roo",
        CreatureScriptHandlerLikeCpp::new(PHASED_HOOKS, npc_high_oracle_soo_roo),
    );
    reg.register_creature_script(
        "npc_winterfin_playmate",
        CreatureScriptHandlerLikeCpp::new(PHASED_HOOKS, npc_winterfin_playmate),
    );
    reg.register_creature_script(
        "npc_snowfall_glade_playmate",
        CreatureScriptHandlerLikeCpp::new(PHASED_HOOKS, npc_snowfall_glade_playmate),
    );
    reg.register_creature_script(
        "npc_the_etymidian",
        CreatureScriptHandlerLikeCpp::new(
            &[
                CH::Reset,
                CH::QuestReward,
                CH::MoveInLineOfSight,
                CH::UpdateAi,
                CH::SetGuidData,
                CH::CorpseRemoved,
            ],
            npc_the_etymidian,
        ),
    );
    reg.register_creature_script(
        "npc_the_biggest_tree",
        CreatureScriptHandlerLikeCpp::new(
            &[
                CH::JustAppeared,
                CH::Reset,
                CH::MoveInLineOfSight,
                CH::UpdateAi,
                CH::SetGuidData,
                CH::CorpseRemoved,
            ],
            npc_the_biggest_tree,
        ),
    );
    reg.register_areatrigger_script(
        "at_bring_your_orphan_to",
        AreaTriggerScriptHandlerLikeCpp::new(&[AtH::OnTrigger], at_bring_your_orphan_to),
    );
    reg.register_creature_script(
        "npc_grizzlemaw_cw_trigger",
        CreatureScriptHandlerLikeCpp::new(TRIGGER_HOOKS, npc_grizzlemaw_cw_trigger),
    );
    reg.register_creature_script(
        "npc_cw_area_trigger",
        CreatureScriptHandlerLikeCpp::new(TRIGGER_HOOKS, npc_cw_area_trigger),
    );
    reg.register_creature_script(
        "npc_alexstraza_the_lifebinder",
        CreatureScriptHandlerLikeCpp::new(
            &[
                CH::JustAppeared,
                CH::Reset,
                CH::SetData,
                CH::SetGuidData,
                CH::MoveInLineOfSight,
                CH::UpdateAi,
                CH::CorpseRemoved,
            ],
            npc_alexstraza_the_lifebinder,
        ),
    );
}
