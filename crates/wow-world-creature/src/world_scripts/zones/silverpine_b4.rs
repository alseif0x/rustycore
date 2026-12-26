// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest (`p255-silverpine-b`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 `EasternKingdoms/zone_silverpine_forest.cpp` (part 4 of 4):
//! Fenris Keep "No Escape" scene (`1` areatrigger + `4` creatures).

use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    AreaTriggerHookKindLikeCpp as AtH, AreaTriggerScriptCtxLikeCpp as AtCtx,
    AreaTriggerScriptHandlerLikeCpp, CreatureHookKindLikeCpp as CH,
    CreatureScriptCtxLikeCpp as Ctx, WorldScriptUnitSnapLikeCpp as Snap,
};

use super::silverpine_b1::{
    NPC_AGATHA_FENRIS, POINT_ID_FACING, POINT_MOTION_TYPE, REACT_PASSIVE,
    SCRIPT_NAMES_SILVERPINE_B, SPELL_GENERAL_TRIGGER_84079, SPELL_GENERAL_TRIGGER_84107, load_pos,
    near_actor, p_cast, p_move, p_note, p_react, p_sound, p_talk, p_uflags, pos_facing,
    reg_creatures, resolve_summoner, store_pos, unit_entry,
};

// ---- No Escape Scene (`:4705-5245`) ----
const QUEST_NO_ESCAPE: u32 = 27_099;
const NPC_FENRIS_KEEP_STALKER: u32 = 45_032;
const SPELL_FORCE_CAST_FENRIS_CAMERA: u32 = 84_113;
const ACTION_TRIGGER_NO_ESCAPE: i32 = 1;
const FLAG_STALKER_TRIGGERED: u8 = 0;

const SPELL_SUMMON_FENRIS_ACTORS: u32 = 84_053;
const SPELL_GENERAL_TRIGGER_84102: u32 = 84_102;
const SPELL_FORCE_SEAT_2: u32 = 84_091;
const SPELL_DESPAWN_ALL_SUMMONS_FENRIS: u32 = 84_066;
const EVENT_MOVE_TO_START_POINT: u32 = 1;
const EVENT_CHANGE_TO_SEAT_2: u32 = 2;
const EVENT_TRIGGER_84102: u32 = 3;
const EVENT_SCENE_FINISH_FENRIS: u32 = 4;
const POINT_CAMERA_FRONTYARD: u32 = 1;
const SEAT_FENRIS_CAMERA: i8 = 0;
const SEAT_FENRIS_CAMERA_FORCE: i8 = 1;

const NPC_CROWLEY_FENRIS: u32 = 44_989;
const NPC_MAGISTRATE_HENRY_MALEB: u32 = 44_996;
const SPELL_ARMORE_CAMERA_FENRIS: u32 = 83_768;
const SPELL_CONVERSATION_TRIGGER_84076: u32 = 84_076;
const EVENT_CROWLEY_ANIMATION_FENRIS: u32 = 1;
const TALK_CROWLEY_NO_ESCAPE_6: u8 = 6;
const CROWLEY_STEP_DELAYS: [u32; 6] = [4_700, 4_700, 4_700, 4_700, 6_100, 9_500];

const NPC_PHIN_ODELIC: u32 = 44_993;
const NPC_BARTOLO_GINSETTI: u32 = 44_994;
const NPC_LOREMASTER_DIBBS: u32 = 44_995;
const NPC_CARETAKER_SMITHERS: u32 = 44_997;
const NPC_SOPHIA_ZWOSKI: u32 = 45_002;
const SPELL_CONVERSATION_TRIGGER_84077: u32 = 84_077;
const SPELL_ARMORE_CAMERA_2: u32 = 84_104;
const SPELL_ARMORE_CAMERA_3: u32 = 84_103;
const SPELL_BLOOD_ODELIC: u32 = 84_094;
const SPELL_BLOOD_BARTOLO: u32 = 84_095;
const SPELL_BLOOD_DIBBS: u32 = 84_096;
const SPELL_BLOOD_HENRY: u32 = 84_097;
const SPELL_BLOOD_SMITHERS: u32 = 84_098;
const SPELL_BLOOD_ZWOSKI: u32 = 84_099;
const EVENT_MAGISTRATE_ANIMATION: u32 = 1;
const EVENT_ACTOR_FENRIS_DRINK: u32 = 4;
const EVENT_ACTOR_FENRIS_MORPH: u32 = 5;
const SOUND_HOWLING: u32 = 17_671;
const EMOTE_STATE_READY_UNARMED: u32 = 27;
const FLAG_ACTOR_IS_WORGEN: u8 = 0;
const FLAG_ACTOR_STALKER_POS: u8 = 1;

#[allow(clippy::excessive_precision)]
const CAMERA_FINISH_FACING: f32 = 0.082_783_48;

fn no_escape_start_pos() -> Position {
    Position::new(981.782, 670.953, 74.898, 3.1887)
}

fn camera_frontyard_pos() -> Position {
    Position::xyz(980.7, 689.14, 76.9)
}

fn trigger_no_escape_on_stalker(
    stalker: ObjectGuid,
    player: ObjectGuid,
    map_id: u16,
    actions: &mut Vec<Act>,
) {
    let ok = with_state(stalker, |st| {
        if st.has_flag(FLAG_STALKER_TRIGGERED) {
            return false;
        }
        st.set_flag(FLAG_STALKER_TRIGGERED, true);
        true
    });
    if !ok {
        return;
    }
    p_cast(
        actions,
        stalker,
        player,
        SPELL_FORCE_CAST_FENRIS_CAMERA,
        true,
    );
    actions.push(Act::TeleportPlayer {
        player,
        map_id,
        destination: no_escape_start_pos(),
    });
}

/// C++ `npc_silverpine_fenris_keep_stalker` (`zone_silverpine_forest.cpp:4713-4751`).
fn fenris_keep_stalker_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.set_flag(FLAG_STALKER_TRIGGERED, false)),
        CH::SpellHit if ctx.spell_id == SPELL_GENERAL_TRIGGER_84107 => {
            with_state(me, |st| st.set_flag(FLAG_STALKER_TRIGGERED, false));
        }
        CH::DoAction if ctx.action_id == ACTION_TRIGGER_NO_ESCAPE => {
            let pg = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|a| a.guid)
                .or_else(|| ctx.data_guid.is_player().then_some(ctx.data_guid));
            if let Some(player) = pg {
                trigger_no_escape_on_stalker(me, player, ctx.creature.map_id, &mut ctx.actions);
            }
        }
        CH::SetGuidData if ctx.data_guid.is_player() => {
            trigger_no_escape_on_stalker(me, ctx.data_guid, ctx.creature.map_id, &mut ctx.actions);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn nearest_alive<'a>(
    units: impl Iterator<Item = &'a Snap>,
    origin: Position,
    entry: u32,
    max_dist: f32,
) -> Option<&'a Snap> {
    units
        .filter(|u| u.is_creature && u.is_alive && unit_entry(u) == entry)
        .filter_map(|u| {
            let d = dist_3d(origin, u.position);
            (d <= max_dist).then_some((u, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(u, _)| u)
}

/// C++ `at_silverpine_no_escape` (`zone_silverpine_forest.cpp:4759-4783`).
fn at_no_escape(ctx: &mut AtCtx, hook: AtH) {
    ctx.handled = true;
    if hook != AtH::OnTrigger || !ctx.entered {
        return;
    }
    let Some(p) = ctx
        .unit
        .as_ref()
        .filter(|u| u.is_player && u.is_alive && u.has_active_quest(QUEST_NO_ESCAPE))
    else {
        return;
    };
    let (pg, ppos, map_id) = (
        p.guid,
        p.position,
        if ctx.map_id == 0 {
            p.map_id
        } else {
            ctx.map_id
        },
    );
    let Some(agatha) = nearest_alive(ctx.inside_units.iter(), ppos, NPC_AGATHA_FENRIS, 10.0) else {
        return;
    };
    if agatha.owner_guid != Some(pg) {
        return;
    }
    let Some(stalker) = nearest_alive(
        ctx.inside_units.iter().chain(ctx.caster.iter()),
        ppos,
        NPC_FENRIS_KEEP_STALKER,
        50.0,
    ) else {
        return;
    };
    let stalker_guid = stalker.guid;
    trigger_no_escape_on_stalker(stalker_guid, pg, map_id, &mut ctx.actions);
}

fn fenris_camera_update(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let step = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        let due = st.update_events(ctx.diff_ms);
        for &ev in &due {
            if ev == EVENT_CHANGE_TO_SEAT_2 {
                st.schedule_event(EVENT_TRIGGER_84102, 2_000);
            } else if ev == EVENT_SCENE_FINISH_FENRIS {
                st.schedule_event(EVENT_SCENE_FINISH_FENRIS + 1, 4_000);
            }
        }
        Some((summoner, st.guid_slots[1], due))
    });
    let Some((summoner, cached_agatha, due)) = step else {
        return;
    };
    let agatha = near_actor(ctx, 60.0, |a| {
        a.is_creature && unit_entry(a) == NPC_AGATHA_FENRIS
    })
    .map(|a| a.guid)
    .or_else(|| (!cached_agatha.is_empty()).then_some(cached_agatha));
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            EVENT_MOVE_TO_START_POINT => {
                p_move(a, me, POINT_CAMERA_FRONTYARD, camera_frontyard_pos());
            }
            EVENT_CHANGE_TO_SEAT_2 => p_cast(a, me, summoner, SPELL_FORCE_SEAT_2, true),
            EVENT_TRIGGER_84102 => p_cast(a, summoner, summoner, SPELL_GENERAL_TRIGGER_84102, true),
            EVENT_SCENE_FINISH_FENRIS => {
                if let Some(ag) = agatha {
                    p_cast(a, me, ag, SPELL_GENERAL_TRIGGER_84079, true);
                }
                p_move(
                    a,
                    me,
                    POINT_ID_FACING,
                    Position::new(pos.x, pos.y, pos.z, CAMERA_FINISH_FACING),
                );
            }
            x if x == EVENT_SCENE_FINISH_FENRIS + 1 => {
                p_cast(a, me, summoner, SPELL_DESPAWN_ALL_SUMMONS_FENRIS, true);
            }
            _ => {}
        }
    }
}

/// C++ `npc_silverpine_fenris_keep_camera` (`zone_silverpine_forest.cpp:4856-4957`).
fn fenris_keep_camera_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => {
            let unit_guid = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player || a.is_creature)
                .map(|a| a.guid);
            if let Some(ug) = unit_guid {
                with_state(me, |st| st.guid_slots[0] = ug);
                p_note(
                    &mut ctx.actions,
                    "enter_vehicle",
                    format!("passenger={ug} vehicle={me} seat={SEAT_FENRIS_CAMERA}"),
                );
            }
            let a = &mut ctx.actions;
            p_uflags(
                a,
                me,
                UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC,
                true,
            );
            p_react(a, me, REACT_PASSIVE);
        }
        CH::SpellHit if ctx.spell_id == SPELL_GENERAL_TRIGGER_84107 => {
            with_state(me, |st| st.schedule_event(EVENT_SCENE_FINISH_FENRIS, 2_500));
        }
        CH::PassengerBoarded => {
            if ctx.apply {
                if ctx.seat_id == SEAT_FENRIS_CAMERA {
                    with_state(me, |st| st.schedule_event(EVENT_MOVE_TO_START_POINT, 10));
                    if let Some(p) = ctx.actor.as_ref() {
                        let pg = p.guid;
                        p_cast(&mut ctx.actions, me, pg, SPELL_SUMMON_FENRIS_ACTORS, true);
                    }
                } else if ctx.seat_id == SEAT_FENRIS_CAMERA_FORCE
                    && let Some(p) = ctx.actor.as_ref()
                {
                    let (pg, pp) = (p.guid, p.position);
                    p_move(
                        &mut ctx.actions,
                        pg,
                        POINT_ID_FACING,
                        Position::new(pp.x, pp.y, pp.z, 0.0),
                    );
                }
            } else if ctx.seat_id == SEAT_FENRIS_CAMERA_FORCE {
                with_state(me, |st| st.schedule_event(EVENT_SCENE_FINISH_FENRIS, 1_000));
            }
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE
                && ctx.movement_point_id == POINT_CAMERA_FRONTYARD =>
        {
            with_state(me, |st| st.schedule_event(EVENT_CHANGE_TO_SEAT_2, 500));
        }
        CH::MoveInLineOfSight => {
            if let Some(ag) = near_actor(ctx, 60.0, |a| {
                a.is_creature && unit_entry(a) == NPC_AGATHA_FENRIS
            }) {
                let ag_guid = ag.guid;
                with_state(me, |st| st.guid_slots[1] = ag_guid);
            }
        }
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && (ctx.data_id == NPC_AGATHA_FENRIS
                    || ctx.data_guid.entry() == NPC_AGATHA_FENRIS) =>
        {
            with_state(me, |st| st.guid_slots[1] = ctx.data_guid);
        }
        CH::UpdateAi => fenris_camera_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn crowley_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let is_crowley = unit_entry(&ctx.creature) == NPC_CROWLEY_FENRIS;
    let step = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        let due = st.update_events(ctx.diff_ms);
        if !is_crowley {
            return None;
        }
        for &ev in &due {
            let idx = ev.wrapping_sub(EVENT_CROWLEY_ANIMATION_FENRIS) as usize;
            if let Some(&delay) = CROWLEY_STEP_DELAYS.get(idx) {
                st.schedule_event(ev + 1, delay);
            }
        }
        Some((summoner, st.guid_slots[1], due))
    });
    let Some((summoner, cached_henry, due)) = step else {
        return;
    };
    let henry = near_actor(ctx, 30.0, |a| {
        a.is_creature && unit_entry(a) == NPC_MAGISTRATE_HENRY_MALEB
    })
    .map(|a| a.guid)
    .or_else(|| (!cached_henry.is_empty()).then_some(cached_henry));
    let a = &mut ctx.actions;
    for ev in due {
        if (EVENT_CROWLEY_ANIMATION_FENRIS..=EVENT_CROWLEY_ANIMATION_FENRIS + 5).contains(&ev) {
            let talk_id = (ev - EVENT_CROWLEY_ANIMATION_FENRIS) as u8;
            p_talk(a, me, talk_id, Some(summoner));
        } else if ev == EVENT_CROWLEY_ANIMATION_FENRIS + 6
            && let Some(hg) = henry
        {
            p_cast(a, me, hg, SPELL_CONVERSATION_TRIGGER_84076, true);
        }
    }
}

/// C++ `npc_silverpine_crowley_bloodfang_fenris_keep` (`zone_silverpine_forest.cpp:4979-5082`).
fn crowley_bloodfang_fenris_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            let a = &mut ctx.actions;
            p_uflags(
                a,
                me,
                UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC,
                true,
            );
            p_react(a, me, REACT_PASSIVE);
        }
        CH::IsSummonedBy => {
            if let Some(s) = ctx.actor.as_ref() {
                let sg = s.guid;
                with_state(me, |st| st.guid_slots[0] = sg);
            }
        }
        CH::MoveInLineOfSight => {
            if let Some(h) = near_actor(ctx, 30.0, |a| {
                a.is_creature && unit_entry(a) == NPC_MAGISTRATE_HENRY_MALEB
            }) {
                let hg = h.guid;
                with_state(me, |st| st.guid_slots[1] = hg);
            }
        }
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && (ctx.data_id == NPC_MAGISTRATE_HENRY_MALEB
                    || ctx.data_guid.entry() == NPC_MAGISTRATE_HENRY_MALEB) =>
        {
            with_state(me, |st| st.guid_slots[1] = ctx.data_guid);
        }
        CH::SpellHit
            if unit_entry(&ctx.creature) == NPC_CROWLEY_FENRIS
                && ctx.spell_id == SPELL_GENERAL_TRIGGER_84102 =>
        {
            let summoner = with_state(me, |st| {
                let s = resolve_summoner(ctx, st.guid_slots[0])?;
                st.schedule_event(EVENT_CROWLEY_ANIMATION_FENRIS, 2_500);
                Some(s)
            });
            if let Some(s) = summoner {
                let a = &mut ctx.actions;
                p_cast(a, me, s, SPELL_ARMORE_CAMERA_FENRIS, true);
                p_talk(a, me, TALK_CROWLEY_NO_ESCAPE_6, Some(s));
            }
        }
        CH::UpdateAi => crowley_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn generic_actor_blood_spell(entry: u32) -> (u32, bool) {
    match entry {
        NPC_PHIN_ODELIC => (SPELL_BLOOD_ODELIC, false),
        NPC_BARTOLO_GINSETTI => (SPELL_BLOOD_BARTOLO, false),
        NPC_LOREMASTER_DIBBS => (SPELL_BLOOD_DIBBS, false),
        NPC_MAGISTRATE_HENRY_MALEB => (SPELL_BLOOD_HENRY, false),
        NPC_CARETAKER_SMITHERS => (SPELL_BLOOD_SMITHERS, false),
        NPC_SOPHIA_ZWOSKI => (SPELL_BLOOD_ZWOSKI, true),
        _ => (0, false),
    }
}

fn generic_actor_update(ctx: &mut Ctx) {
    let (me, entry) = (ctx.creature.guid, unit_entry(&ctx.creature));
    let step = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        let due = st.update_events(ctx.diff_ms);
        for &ev in &due {
            match ev {
                EVENT_MAGISTRATE_ANIMATION => {
                    st.schedule_event(EVENT_MAGISTRATE_ANIMATION + 1, 10_800);
                }
                x if x == EVENT_MAGISTRATE_ANIMATION + 1 => {
                    st.schedule_event(EVENT_MAGISTRATE_ANIMATION + 2, 2_000);
                }
                EVENT_ACTOR_FENRIS_DRINK => st.schedule_event(EVENT_ACTOR_FENRIS_MORPH, 1_500),
                EVENT_ACTOR_FENRIS_MORPH => {
                    st.set_flag(FLAG_ACTOR_IS_WORGEN, true);
                    st.schedule_event(EVENT_ACTOR_FENRIS_MORPH + 1, 1_000);
                }
                x if x == EVENT_ACTOR_FENRIS_MORPH + 1 && entry == NPC_MAGISTRATE_HENRY_MALEB => {
                    st.schedule_event(EVENT_ACTOR_FENRIS_MORPH + 2, 2_000);
                }
                _ => {}
            }
        }
        Some((summoner, st.guid_slots[1], due))
    });
    let Some((summoner, cached_agatha, due)) = step else {
        return;
    };
    let agatha = near_actor(ctx, 60.0, |a| {
        a.is_creature && unit_entry(a) == NPC_AGATHA_FENRIS
    })
    .map(|a| a.guid)
    .or_else(|| (!cached_agatha.is_empty()).then_some(cached_agatha));
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            EVENT_MAGISTRATE_ANIMATION => p_talk(a, me, 0, Some(summoner)),
            x if x == EVENT_MAGISTRATE_ANIMATION + 1 => p_talk(a, me, 1, Some(summoner)),
            x if x == EVENT_MAGISTRATE_ANIMATION + 2 => {
                p_cast(a, me, me, SPELL_CONVERSATION_TRIGGER_84077, true);
            }
            EVENT_ACTOR_FENRIS_MORPH => {
                let (spell_id, howl) = generic_actor_blood_spell(entry);
                if howl {
                    p_sound(a, me, SOUND_HOWLING, None);
                }
                if spell_id != 0 {
                    p_cast(a, me, me, spell_id, false);
                }
            }
            x if x == EVENT_ACTOR_FENRIS_MORPH + 1 => a.push(Act::Emote {
                target: me,
                emote_id: EMOTE_STATE_READY_UNARMED,
            }),
            x if x == EVENT_ACTOR_FENRIS_MORPH + 2 => {
                if let Some(ag) = agatha {
                    p_cast(a, me, ag, SPELL_GENERAL_TRIGGER_84107, true);
                }
            }
            _ => {}
        }
    }
}

/// C++ `npc_silverpine_generic_actor_fenris_keep` (`zone_silverpine_forest.cpp:5115-5245`).
fn generic_actor_fenris_ai(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::JustAppeared => {
            let stalker_pos = near_actor(ctx, 50.0, |a| {
                a.is_creature && a.is_alive && unit_entry(a) == NPC_FENRIS_KEEP_STALKER
            })
            .map(|a| a.position)
            .or_else(|| with_state(me, |st| load_pos(st, FLAG_ACTOR_STALKER_POS)));
            let a = &mut ctx.actions;
            if let Some(sp) = stalker_pos {
                p_move(a, me, POINT_ID_FACING, pos_facing(pos, sp));
            }
            p_uflags(
                a,
                me,
                UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC,
                true,
            );
            p_react(a, me, REACT_PASSIVE);
        }
        CH::IsSummonedBy => {
            if let Some(s) = ctx.actor.as_ref() {
                let sg = s.guid;
                with_state(me, |st| st.guid_slots[0] = sg);
            }
        }
        CH::MoveInLineOfSight => {
            if let Some(st_actor) = near_actor(ctx, 50.0, |a| {
                a.is_creature && a.is_alive && unit_entry(a) == NPC_FENRIS_KEEP_STALKER
            }) {
                let sp = st_actor.position;
                with_state(me, |st| store_pos(st, sp, FLAG_ACTOR_STALKER_POS));
            } else if let Some(ag) = near_actor(ctx, 60.0, |a| {
                a.is_creature && unit_entry(a) == NPC_AGATHA_FENRIS
            }) {
                let ag_guid = ag.guid;
                with_state(me, |st| st.guid_slots[1] = ag_guid);
            }
        }
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && (ctx.data_id == NPC_AGATHA_FENRIS
                    || ctx.data_guid.entry() == NPC_AGATHA_FENRIS) =>
        {
            with_state(me, |st| st.guid_slots[1] = ctx.data_guid);
        }
        CH::SpellHit => {
            let sid = ctx.spell_id;
            let summoner = with_state(me, |st| {
                let s = resolve_summoner(ctx, st.guid_slots[0])?;
                if sid == SPELL_ARMORE_CAMERA_3 {
                    st.schedule_event(EVENT_MAGISTRATE_ANIMATION, 1_300);
                } else if sid == SPELL_CONVERSATION_TRIGGER_84077 {
                    st.schedule_event(EVENT_ACTOR_FENRIS_DRINK, 1_000);
                }
                Some(s)
            });
            if let Some(s) = summoner
                && sid == SPELL_CONVERSATION_TRIGGER_84076
            {
                p_cast(&mut ctx.actions, me, s, SPELL_ARMORE_CAMERA_2, true);
            }
        }
        CH::UpdateAi => generic_actor_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Fenris Keep No Escape scene (`1` areatrigger + `4` creatures).
pub(super) fn register_fenris_keep_scene(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, IsSummonedBy as Is, JustAppeared as Ja,
        MoveInLineOfSight as Los, MovementInform as Mi, PassengerBoarded as Pb, Reset as Rs,
        SetGuidData as Sg, SpellHit as Sh, UpdateAi as Ua,
    };
    let n = SCRIPT_NAMES_SILVERPINE_B;
    reg_creatures(
        reg,
        &[
            (n[14], &[Rs, Sh, Da, Sg, Cr], fenris_keep_stalker_ai),
            (
                n[15],
                &[Is, Sh, Pb, Mi, Los, Sg, Ua, Cr],
                fenris_keep_camera_ai,
            ),
            (
                n[16],
                &[Ja, Is, Los, Sg, Sh, Ua, Cr],
                crowley_bloodfang_fenris_ai,
            ),
            (
                n[17],
                &[Ja, Is, Los, Sg, Sh, Ua, Cr],
                generic_actor_fenris_ai,
            ),
        ],
    );
    reg.register_areatrigger_script(
        n[13],
        AreaTriggerScriptHandlerLikeCpp::new(&[AtH::OnTrigger], at_no_escape),
    );
}
