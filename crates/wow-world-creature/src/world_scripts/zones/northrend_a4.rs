// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard C / `northrend_a`, part 4 of 6):
//! - `zone_dalaran.cpp` (`2`): `npc_mageguard_dalaran`, `npc_minigob_manabonk`
//! - `zone_dragonblight.cpp` (`2`): `npc_commander_eligor_dawnbringer`,
//!   `npc_wyrmrest_defender`

use std::f32::consts::{PI, TAU};

use wow_constants::unit::{NPCFlags1, UnitFlags};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range, world_script_rng_u32_like_cpp as rng_u32,
};
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::northrend_a1::{
    POINT_ID_FACING, POINT_MOTION_TYPE, cast, despawn_self, emote, move_point, note,
    remove_unit_flags, set_npc_flags, set_unit_flags, set_walk, talk, unit_entry,
};

// ---- Dalaran: Mageguard & Minigob (`zone_dalaran.cpp:39-254`) ----
const ZONE_DALARAN: u32 = 4_395;
const SPELL_TRESPASSER_A: u32 = 54_028;
const SPELL_TRESPASSER_H: u32 = 54_029;
const MAGEGUARD_EXEMPT_AURAS: [u32; 6] = [70_973, 70_974, 70_971, 70_972, 54_028, 54_029];
const NPC_APPLEBOUGH_A: u32 = 29_547;
const NPC_SWEETBERRY_H: u32 = 29_715;
const NPC_SILVER_COVENANT_GUARDIAN_MAGE: u32 = 29_254;
const NPC_SUNREAVER_GUARDIAN_MAGE: u32 = 29_255;

const SPELL_MANABONKED: u32 = 61_839;
const SPELL_TELEPORT_VISUAL: u32 = 51_347;
const SPELL_IMPROVED_BLINK: u32 = 61_995;
const EV_MINIGOB_SELECT_TARGET: u32 = 1;
const EV_MINIGOB_LAUGH_1: u32 = 2;
const EV_MINIGOB_WANDER: u32 = 3;
const EV_MINIGOB_PAUSE: u32 = 4;
const EV_MINIGOB_CAST: u32 = 5;
const EV_MINIGOB_LAUGH_2: u32 = 6;
const EV_MINIGOB_BLINK: u32 = 7;
const EV_MINIGOB_DESPAWN: u32 = 8;
const MAIL_MINIGOB_ENTRY: u32 = 264;
const MAIL_DELIVER_DELAY_MIN: u32 = 300;
const MAIL_DELIVER_DELAY_MAX: u32 = 900;
const EMOTE_ONESHOT_LAUGH_NO_SHEATHE: u32 = 153;

// ---- Dragonblight: Eligor Dawnbringer (`zone_dragonblight.cpp:38-350`) ----
const SPELL_HEROIC_IMAGE_CHANNEL: u32 = 49_519;
const AUDIENCE_MOBS: [u32; 3] = [27_160, 27_162, 27_164];
const IMAGE_ANCHORS: [u32; 5] = [27_766, 27_768, 27_773, 27_776, 27_779];
const EV_ELIGOR_START_RANDOM: u32 = 1;
const EV_ELIGOR_MOVE_TO_POINT: u32 = 2;
const EV_ELIGOR_TALK_COMPLETE: u32 = 3;
const EV_ELIGOR_GET_TARGETS: u32 = 4;
const EV_ELIGOR_KELTHUZAD_2: u32 = 5;
const EV_ELIGOR_KELTHUZAD_3: u32 = 6;
const EV_ELIGOR_DEATH_KNIGHTS_2: u32 = 7;
const EV_ELIGOR_DEATH_KNIGHTS_3: u32 = 8;
const EV_ELIGOR_DEATH_KNIGHTS_4: u32 = 9;
const EV_ELIGOR_HEIGAN_2: u32 = 10;

#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const POS_TALK_LOCATIONS: [[f32; 4]; 6] = [
    [3805.453, -682.9075, 222.2917, 2.793398],
    [3807.508, -691.0882, 221.9688, 2.094395],
    [3797.228, -690.3555, 222.5019, 1.134464],
    [3804.038, -672.3098, 222.5019, 4.578917],
    [3815.097, -680.2596, 221.9777, 2.86234],
    [3798.05, -680.611, 222.9825, 6.038839],
];

// ---- Dragonblight: Wyrmrest Defender (`zone_dragonblight.cpp:437-542`) ----
const WYRMREST_MENU_ID: u32 = 9_568;
const WYRMREST_GOSSIP_OPTION_ID: u32 = 0;
const SPELL_CHARACTER_SCRIPT: u32 = 49_213;
const SPELL_DEFENDER_LOW_HEALTH_EMOTE: u32 = 52_421;
const SPELL_RENEW: u32 = 49_263;
const SPELL_WYRMREST_DEFENDER_MOUNT: u32 = 49_256;
const WHISPER_MOUNTED: u8 = 0;
const BOSS_EMOTE_ON_LOW_HEALTH: u8 = 2;

fn is_in_back_in_map(me_pos: Position, who_pos: Position, max_dist: f32) -> bool {
    dist_3d(me_pos, who_pos) <= max_dist && !me_pos.has_in_arc(&who_pos, PI)
}

/// C++ `npc_mageguard_dalaran` (`zone_dalaran.cpp:58-117`).
pub(super) fn npc_mageguard_dalaran(ctx: &mut Ctx, hook: CH) {
    let (me, me_pos, my_entry) = (
        ctx.creature.guid,
        ctx.creature.position,
        unit_entry(&ctx.creature),
    );
    match hook {
        CH::Reset | CH::JustEngagedWith => {}
        CH::SetData => with_state(me, |st| match ctx.data_id {
            1 => st.set_flag(0, ctx.data_value != 0),
            2 => st.set_flag(1, ctx.data_value != 0),
            _ => {}
        }),
        CH::SetGuidData if !ctx.data_guid.is_empty() => match ctx.data_guid.entry() {
            NPC_APPLEBOUGH_A => with_state(me, |st| st.set_flag(0, true)),
            NPC_SWEETBERRY_H => with_state(me, |st| st.set_flag(1, true)),
            _ => {}
        },
        CH::MoveInLineOfSight => {
            let Some(who) = ctx.actor.as_ref() else {
                return;
            };
            let (who_guid, who_entry, who_pos, who_zone) =
                (who.guid, unit_entry(who), who.position, who.zone_id);
            if who.is_creature && who.is_alive {
                let within_32 = dist_3d(me_pos, who_pos) <= 32.0;
                if who_entry == NPC_APPLEBOUGH_A {
                    with_state(me, |st| st.set_flag(0, within_32));
                    return;
                }
                if who_entry == NPC_SWEETBERRY_H {
                    with_state(me, |st| st.set_flag(1, within_32));
                    return;
                }
            }
            if who_zone != ZONE_DALARAN || dist_3d(me_pos, who_pos) > 65.0 {
                return;
            }
            let controlled_by_player =
                who.is_player || who.owner_guid.is_some_and(|g| g.is_player());
            if !controlled_by_player || MAGEGUARD_EXEMPT_AURAS.iter().any(|&id| who.has_aura(id)) {
                return;
            }
            let is_horde = who.team_is_horde;
            let (outdoor_a, outdoor_h) = with_state(me, |st| (st.has_flag(0), st.has_flag(1)));
            match my_entry {
                NPC_SILVER_COVENANT_GUARDIAN_MAGE if is_horde => {
                    if !outdoor_a || is_in_back_in_map(me_pos, who_pos, 12.0) {
                        cast(ctx, me, who_guid, SPELL_TRESPASSER_A, false);
                    }
                }
                NPC_SUNREAVER_GUARDIAN_MAGE if !is_horde => {
                    if !outdoor_h || is_in_back_in_map(me_pos, who_pos, 12.0) {
                        cast(ctx, me, who_guid, SPELL_TRESPASSER_H, false);
                    }
                }
                _ => {}
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn minigob_select_target(ctx: &mut Ctx) {
    let (me, me_pos) = (ctx.creature.guid, ctx.creature.position);
    let actor_player = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_player && a.zone_id == ZONE_DALARAN && a.vehicle_guid.is_none())
        .map(|a| (a.guid, a.position));
    let (candidates, min_chance) = with_state(me, |st| {
        let mut list = st.tracked_guids.clone();
        if let Some((pg, _)) = actor_player
            && !list.contains(&pg)
        {
            list.push(pg);
        }
        (list, st.u32_slots[0] as usize)
    });
    let effective = candidates.len().max(min_chance);
    if candidates.is_empty() || (rng_range(1, 100) as usize) > effective {
        despawn_self(ctx, 0);
        return;
    }
    let idx = rng_range(0, (candidates.len() - 1) as u32) as usize;
    let chosen = candidates[idx];
    with_state(me, |st| {
        st.guid_slots[0] = chosen;
        st.schedule_event(EV_MINIGOB_LAUGH_1, 2_000);
    });
    note(ctx, "set_visible", format!("target={me} visible=true"));
    cast(ctx, me, me, SPELL_TELEPORT_VISUAL, false);
    let base = actor_player
        .filter(|&(g, _)| g == chosen)
        .map_or(me_pos, |(_, p)| p);
    let dist = 10.0 + (f64::from(rng_u32()) / f64::from(u32::MAX)) as f32 * 20.0;
    let angle = (f64::from(rng_u32()) / f64::from(u32::MAX)) as f32 * TAU;
    move_point(ctx, me, 0, base.point_at_distance(dist, angle));
}

fn minigob_update(ctx: &mut Ctx) {
    let (me, my_entry) = (ctx.creature.guid, unit_entry(&ctx.creature));
    let (due, target_player) =
        with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[0]));
    for ev in due {
        match ev {
            EV_MINIGOB_SELECT_TARGET => minigob_select_target(ctx),
            EV_MINIGOB_LAUGH_1 => {
                emote(ctx, me, EMOTE_ONESHOT_LAUGH_NO_SHEATHE);
                with_state(me, |st| st.schedule_event(EV_MINIGOB_WANDER, 3_000));
            }
            EV_MINIGOB_WANDER => {
                note(ctx, "move_random", format!("target={me} dist=8.0"));
                with_state(me, |st| st.schedule_event(EV_MINIGOB_PAUSE, 60_000));
            }
            EV_MINIGOB_PAUSE => {
                note(ctx, "move_idle", format!("target={me}"));
                with_state(me, |st| st.schedule_event(EV_MINIGOB_CAST, 2_000));
            }
            EV_MINIGOB_CAST => {
                if target_player.is_empty() {
                    despawn_self(ctx, 0);
                    return;
                }
                cast(ctx, me, target_player, SPELL_MANABONKED, false);
                let delay = rng_range(MAIL_DELIVER_DELAY_MIN, MAIL_DELIVER_DELAY_MAX);
                note(
                    ctx,
                    "send_mail",
                    format!(
                        "player={target_player} template={MAIL_MINIGOB_ENTRY} sender_entry={my_entry} delay_secs={delay}"
                    ),
                );
                with_state(me, |st| st.schedule_event(EV_MINIGOB_LAUGH_2, 8_000));
            }
            EV_MINIGOB_LAUGH_2 => {
                emote(ctx, me, EMOTE_ONESHOT_LAUGH_NO_SHEATHE);
                with_state(me, |st| st.schedule_event(EV_MINIGOB_BLINK, 3_000));
            }
            EV_MINIGOB_BLINK => {
                cast(ctx, me, me, SPELL_IMPROVED_BLINK, false);
                with_state(me, |st| st.schedule_event(EV_MINIGOB_DESPAWN, 4_000));
            }
            EV_MINIGOB_DESPAWN => {
                despawn_self(ctx, 0);
                return;
            }
            _ => {}
        }
    }
}

/// C++ `npc_minigob_manabonk` (`zone_dalaran.cpp:141-254`).
pub(super) fn npc_minigob_manabonk(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => note(ctx, "set_active", format!("target={me} active=true")),
        CH::Reset => {
            with_state(me, |st| {
                st.clear_events();
                st.guid_slots[0] = ObjectGuid::EMPTY;
                st.clear_tracked_guids();
                st.schedule_event(EV_MINIGOB_SELECT_TARGET, 1_000);
            });
            note(ctx, "set_visible", format!("target={me} visible=false"));
        }
        CH::MoveInLineOfSight => {
            if let Some(pg) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.zone_id == ZONE_DALARAN && a.vehicle_guid.is_none())
                .map(|a| a.guid)
            {
                with_state(me, |st| {
                    let _ = st.track_guid_once(pg);
                });
            }
        }
        CH::SetData if ctx.data_id == 1 => {
            let val = ctx.data_value;
            with_state(me, |st| st.u32_slots[0] = val);
        }
        CH::SetGuidData => {
            let g = ctx.data_guid;
            if ctx.data_id == 2 {
                with_state(me, |st| st.guid_slots[0] = g);
            } else if g.is_player() {
                with_state(me, |st| {
                    let _ = st.track_guid_once(g);
                });
            }
        }
        CH::UpdateAi => minigob_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn eligor_store_image(st: &mut EntityState, wing: usize, guid: ObjectGuid) {
    if wing < 4 {
        st.guid_slots[wing] = guid;
    } else if wing == 4 {
        let slot = st.u32_slots[0] as usize;
        if slot > 0 && slot <= st.tracked_guids.len() {
            st.tracked_guids[slot - 1] = guid;
        } else {
            st.tracked_guids.push(guid);
            st.u32_slots[0] = st.tracked_guids.len() as u32;
        }
    }
}

fn eligor_read_image(st: &EntityState, wing: usize) -> ObjectGuid {
    if wing < 4 {
        st.guid_slots[wing]
    } else if wing == 4 {
        let slot = st.u32_slots[0] as usize;
        if slot > 0 {
            st.tracked_guids
                .get(slot - 1)
                .copied()
                .unwrap_or(ObjectGuid::EMPTY)
        } else {
            ObjectGuid::EMPTY
        }
    } else {
        ObjectGuid::EMPTY
    }
}

fn eligor_store_audience(st: &mut EntityState, guid: ObjectGuid) {
    let wing4_slot = st.u32_slots[0] as usize;
    let audience_count = st
        .tracked_guids
        .iter()
        .enumerate()
        .filter(|&(idx, _)| idx + 1 != wing4_slot)
        .count();
    if audience_count < 10 && !st.tracked_guids.contains(&guid) {
        st.tracked_guids.push(guid);
    }
}

fn eligor_observe_actor(ctx: &Ctx) {
    let Some(a) = ctx.actor.as_ref().filter(|u| u.is_creature && u.is_alive) else {
        return;
    };
    let (me, d, entry, ag) = (
        ctx.creature.guid,
        dist_3d(ctx.creature.position, a.position),
        unit_entry(a),
        a.guid,
    );
    if AUDIENCE_MOBS.contains(&entry) && d <= 15.0 {
        with_state(me, |st| eligor_store_audience(st, ag));
    } else if let Some(wing) = IMAGE_ANCHORS.iter().position(|&e| e == entry)
        && d <= 20.0
    {
        with_state(me, |st| eligor_store_image(st, wing, ag));
    }
}

fn eligor_change_image(
    ctx: &mut Ctx,
    wing: usize,
    entry: u32,
    model: u32,
    text: u8,
    follow_up: Option<(u32, u32)>,
) {
    let me = ctx.creature.guid;
    let img = with_state(me, |st| eligor_read_image(st, wing));
    if !img.is_empty() {
        talk(ctx, me, text, None);
        note(ctx, "set_entry", format!("target={img} entry={entry}"));
        ctx.push_action(Act::SetDisplayId {
            target: img,
            display_id: model,
        });
        cast(ctx, img, img, SPELL_HEROIC_IMAGE_CHANNEL, false);
        with_state(me, |st| st.schedule_event(EV_ELIGOR_TALK_COMPLETE, 40_000));
    }
    if let Some((ev, delay_ms)) = follow_up {
        with_state(me, |st| st.schedule_event(ev, delay_ms));
    }
}

fn eligor_movement_inform(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let (wing, audience) = with_state(me, |st| {
        let wing4_slot = st.u32_slots[0] as usize;
        let aud: Vec<ObjectGuid> = st
            .tracked_guids
            .iter()
            .enumerate()
            .filter(|&(idx, _)| idx + 1 != wing4_slot)
            .map(|(_, &g)| g)
            .collect();
        (usize::from(st.phase), aud)
    });
    if wing >= POS_TALK_LOCATIONS.len() {
        return;
    }
    move_point(
        ctx,
        me,
        POINT_ID_FACING,
        Position::new(pos.x, pos.y, pos.z, POS_TALK_LOCATIONS[wing][3]),
    );
    for aud in audience {
        note(ctx, "set_facing_to", format!("target={aud} toward={me}"));
    }
    match wing {
        0 => match rng_range(0, 1) {
            0 => eligor_change_image(
                ctx,
                0,
                27_766,
                24_787,
                7,
                Some((EV_ELIGOR_KELTHUZAD_2, 8_000)),
            ),
            _ => eligor_change_image(ctx, 0, 27_767, 24_788, 6, None),
        },
        1 => match rng_range(0, 2) {
            0 => eligor_change_image(ctx, 1, 27_768, 24_799, 10, None),
            1 => eligor_change_image(ctx, 1, 27_769, 24_804, 11, None),
            _ => eligor_change_image(
                ctx,
                1,
                27_770,
                24_802,
                12,
                Some((EV_ELIGOR_DEATH_KNIGHTS_2, 10_000)),
            ),
        },
        2 => match rng_range(0, 3) {
            0 => eligor_change_image(ctx, 2, 27_773, 24_798, 16, None),
            1 => eligor_change_image(ctx, 2, 27_774, 24_792, 17, None),
            2 => eligor_change_image(ctx, 2, 27_775, 24_801, 19, None),
            _ => eligor_change_image(ctx, 2, 27_782, 24_803, 18, None),
        },
        3 => match rng_range(0, 2) {
            0 => eligor_change_image(ctx, 3, 27_776, 24_789, 20, None),
            1 => eligor_change_image(ctx, 3, 27_777, 24_790, 21, None),
            _ => eligor_change_image(ctx, 3, 27_778, 24_796, 22, None),
        },
        4 => match rng_range(0, 2) {
            0 => eligor_change_image(ctx, 4, 27_779, 24_797, 23, None),
            1 => eligor_change_image(
                ctx,
                4,
                27_780,
                24_793,
                24,
                Some((EV_ELIGOR_HEIGAN_2, 8_000)),
            ),
            _ => eligor_change_image(ctx, 4, 27_781, 24_795, 26, None),
        },
        5 => with_state(me, |st| st.schedule_event(EV_ELIGOR_START_RANDOM, 30_000)),
        _ => {}
    }
}

fn eligor_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let due = with_state(me, |st| st.update_events(ctx.diff_ms));
    for ev in due {
        match ev {
            EV_ELIGOR_START_RANDOM => {
                let wing = rng_range(0, 4) as u8;
                with_state(me, |st| {
                    st.phase = wing;
                    st.schedule_event(EV_ELIGOR_MOVE_TO_POINT, 8_000);
                });
                talk(ctx, me, wing, None);
            }
            EV_ELIGOR_MOVE_TO_POINT => {
                let wing = with_state(me, |st| usize::from(st.phase)).min(5);
                let [x, y, z, _] = POS_TALK_LOCATIONS[wing];
                set_walk(ctx, me, true);
                move_point(ctx, me, 1, Position::xyz(x, y, z));
            }
            EV_ELIGOR_TALK_COMPLETE => {
                with_state(me, |st| {
                    st.phase = 5;
                    st.schedule_event(EV_ELIGOR_MOVE_TO_POINT, 5_000);
                });
                talk(ctx, me, 5, None);
            }
            EV_ELIGOR_GET_TARGETS => eligor_observe_actor(ctx),
            EV_ELIGOR_KELTHUZAD_2 => {
                talk(ctx, me, 8, None);
                with_state(me, |st| st.schedule_event(EV_ELIGOR_KELTHUZAD_3, 8_000));
            }
            EV_ELIGOR_KELTHUZAD_3 => talk(ctx, me, 9, None),
            EV_ELIGOR_DEATH_KNIGHTS_2 => {
                talk(ctx, me, 13, None);
                let img = with_state(me, |st| eligor_read_image(st, usize::from(st.phase)));
                if !img.is_empty() {
                    note(ctx, "set_entry", format!("target={img} entry=27771"));
                    ctx.push_action(Act::SetDisplayId {
                        target: img,
                        display_id: 24_794,
                    });
                }
                with_state(me, |st| {
                    st.schedule_event(EV_ELIGOR_DEATH_KNIGHTS_3, 10_000);
                });
            }
            EV_ELIGOR_DEATH_KNIGHTS_3 => {
                talk(ctx, me, 14, None);
                let img = with_state(me, |st| eligor_read_image(st, usize::from(st.phase)));
                if !img.is_empty() {
                    note(ctx, "set_entry", format!("target={img} entry=27772"));
                    ctx.push_action(Act::SetDisplayId {
                        target: img,
                        display_id: 24_800,
                    });
                }
                with_state(me, |st| {
                    st.schedule_event(EV_ELIGOR_DEATH_KNIGHTS_4, 10_000);
                });
            }
            EV_ELIGOR_DEATH_KNIGHTS_4 => talk(ctx, me, 15, None),
            EV_ELIGOR_HEIGAN_2 => talk(ctx, me, 25, None),
            _ => {}
        }
    }
}

/// C++ `npc_commander_eligor_dawnbringer` (`zone_dragonblight.cpp:141-350`).
pub(super) fn npc_commander_eligor_dawnbringer(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.reset();
            st.schedule_event(EV_ELIGOR_GET_TARGETS, 5_000);
            st.schedule_event(EV_ELIGOR_START_RANDOM, 20_000);
        }),
        CH::MoveInLineOfSight => eligor_observe_actor(ctx),
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            let entry = g.entry();
            if (1..=5).contains(&ctx.data_id) {
                let wing = (ctx.data_id - 1) as usize;
                with_state(me, |st| eligor_store_image(st, wing, g));
            } else if let Some(wing) = IMAGE_ANCHORS.iter().position(|&e| e == entry) {
                with_state(me, |st| eligor_store_image(st, wing, g));
            } else if ctx.data_id == 10 || AUDIENCE_MOBS.contains(&entry) {
                with_state(me, |st| eligor_store_audience(st, g));
            }
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE && ctx.movement_point_id == 1 =>
        {
            eligor_movement_inform(ctx);
        }
        CH::UpdateAi => eligor_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn wyrmrest_ensure_init(st: &mut EntityState) {
    if !st.has_flag(0) {
        st.set_flag(0, true);
        st.set_flag(1, true);
        st.set_flag(2, false);
        st.u32_slots[0] = 0;
    }
}

/// C++ `npc_wyrmrest_defender` (`zone_dragonblight.cpp:455-542`).
pub(super) fn npc_wyrmrest_defender(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.reset();
            wyrmrest_ensure_init(st);
        }),
        CH::UpdateAi => {
            let low_hp = ctx.creature.max_health > 0 && ctx.creature.health_pct() <= 30.0;
            let emit_low_hp = with_state(me, |st| {
                wyrmrest_ensure_init(st);
                let warn = if st.has_flag(1) && low_hp {
                    st.set_flag(1, false);
                    true
                } else {
                    false
                };
                if st.has_flag(2) {
                    if st.u32_slots[0] <= ctx.diff_ms {
                        st.set_flag(2, false);
                        st.set_flag(1, true);
                        st.u32_slots[0] = 0;
                    } else {
                        st.u32_slots[0] -= ctx.diff_ms;
                    }
                }
                warn
            });
            if emit_low_hp {
                cast(ctx, me, me, SPELL_DEFENDER_LOW_HEALTH_EMOTE, false);
            }
        }
        CH::SpellHit => {
            let controller = ctx
                .creature
                .owner_guid
                .or_else(|| ctx.actor.as_ref().map(|a| a.guid));
            match ctx.spell_id {
                SPELL_WYRMREST_DEFENDER_MOUNT => {
                    talk(ctx, me, WHISPER_MOUNTED, controller);
                    let immune = (UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC).bits();
                    remove_unit_flags(ctx, me, immune);
                    set_unit_flags(ctx, me, UnitFlags::PLAYER_CONTROLLED.bits());
                }
                SPELL_DEFENDER_LOW_HEALTH_EMOTE => {
                    talk(ctx, me, BOSS_EMOTE_ON_LOW_HEALTH, controller);
                }
                SPELL_RENEW => with_state(me, |st| {
                    wyrmrest_ensure_init(st);
                    if !st.has_flag(1) && st.u32_slots[0] <= 100 {
                        st.u32_slots[0] = 20_000;
                    }
                    st.set_flag(2, true);
                }),
                _ => {}
            }
        }
        CH::GossipSelect => {
            if ctx.menu_id == WYRMREST_MENU_ID
                && ctx.gossip_list_id == WYRMREST_GOSSIP_OPTION_ID
                && let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid)
            {
                cast(ctx, pg, pg, SPELL_CHARACTER_SCRIPT, true);
                ctx.push_action(Act::CloseGossipMenu { player: pg });
            }
            ctx.handled = true;
        }
        CH::OnCharmed => set_npc_flags(ctx, me, NPCFlags1::NONE.bits()),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
