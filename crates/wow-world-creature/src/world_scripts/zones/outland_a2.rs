// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Outland Shard A `WorldScript` ports (part 2) from `TrinityCore`
//! 3.4.3:
//! - `zone_blades_edge_mountains.cpp`: `npc_nether_drake`
//! - `zone_hellfire_peninsula.cpp`: `npc_colonel_jules`, `npc_barada`,
//!   `npc_magister_aledis`

use wow_constants::object::TempSummonType;
use wow_constants::unit::{NPCFlags1, UnitFlags};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    WorldScriptUnitSnapLikeCpp,
};

use super::outland_a1::{
    POINT_MOTION_TYPE, POINT_ORIENTATION_ONLY, cast, do_action, emote, move_point, note, rem_aura,
    resolve_victim, set_npc_flags, start_attack, summon, talk, uflags,
};

// ---- npc_nether_drake (`zone_blades_edge_mountains.cpp:47-229`) ----
const SAY_NIHIL_INTERRUPT: u8 = 4;
const ENTRY_NIHIL: u32 = 21_823;
const NETHER_DRAKE_ENTRIES: [u32; 4] = [21_821, 21_817, 21_820, ENTRY_NIHIL];
const SPELL_T_PHASE_MODULATOR: u32 = 37_573;
const SPELL_ARCANE_BLAST: u32 = 38_881;
const SPELL_MANA_BURN: u32 = 38_884;
const SPELL_INTANGIBLE_PRESENCE: u32 = 36_513;
const DRAKE_FLAG_INIT: u8 = 0;
const DRAKE_FLAG_IS_NIHIL: u8 = 1;
const DRAKE_FLAG_TRANSFORMED: u8 = 2;

// ---- Exorcism of Colonel Jules (`zone_hellfire_peninsula.cpp:31-517`) ----
const SPELL_JULES_GOES_PRONE: u32 = 39_283;
const SPELL_JULES_THREATENS_AURA: u32 = 39_284;
const SPELL_JULES_GOES_UPRIGHT: u32 = 39_294;
const SPELL_JULES_VOMITS_AURA: u32 = 39_295;
const SPELL_BARADAS_COMMAND: u32 = 39_277;
const SPELL_BARADA_FALTERS: u32 = 39_278;
const NPC_DARKNESS_RELEASED: u32 = 22_507;
const NPC_FOUL_PURGE: u32 = 22_506;
const NPC_COLONEL_JULES: u32 = 22_432;
const ACTION_START_EVENT: i32 = 1;
const ACTION_JULES_HOVER: i32 = 2;
const ACTION_JULES_FLIGHT: i32 = 3;
const ACTION_JULES_MOVE_HOME: i32 = 4;
const EVENT_BARADAS_TALK: u32 = 1;
const EVENT_RESET: u32 = 2;
const EVENT_SUMMON_SKULL: u32 = 1;
const EMOTE_ONESHOT_KNEEL: u32 = 16;
const EMOTE_STAND_STATE_NONE: u32 = 470;
const JULES_FLAG_INIT: u8 = 0;
const JULES_FLAG_WPREACHED: u8 = 1;
const JULES_FLAG_SUCCESS: u8 = 2;

const EXORCISM_COORDS: &[f32] = &[
    -707.123, 2751.686, 101.592, 4.577_416, -710.731, 2749.075, 101.592, 1.513_286, -710.332,
    2754.394, 102.948, 3.207_566, -714.261, 2747.754, 103.391, 0.0, -713.113, 2750.194, 103.391,
    0.0, -710.385, 2750.896, 103.391, 0.0, -708.309, 2750.062, 103.391, 0.0, -707.401, 2747.696,
    103.391, 0.0, -708.591, 2745.266, 103.391, 0.0, -710.597, 2744.035, 103.391, 0.0, -713.089,
    2745.302, 103.391, 0.0,
];

/// Packed `(kind << 12) | (arg << 8) | delay_secs` for Barada's 21 steps (`:345-479`).
const BARADA_STEPS: [u16; 21] = [
    0x0003, 0x1005, 0x2207, 0x3112, 0x400B, 0x320D, 0x2305, 0x320D, 0x230C, 0x330C, 0x2305, 0x500A,
    0x3308, 0x240A, 0x330A, 0x250A, 0x340A, 0x260A, 0x320A, 0x260A, 0x600A,
];

// ---- Magister Aledis (`zone_hellfire_peninsula.cpp:519-632`) ----
const SAY_CHALLENGE: u8 = 0;
const SAY_DEFEATED: u8 = 1;
const EVENT_ALEDIS_TALK: u32 = 1;
const EVENT_ALEDIS_ATTACK: u32 = 2;
const EVENT_ALEDIS_EVADE: u32 = 3;
const EVENT_ALEDIS_FIREBALL: u32 = 4;
const EVENT_ALEDIS_FROSTNOVA: u32 = 5;
const SPELL_FIREBALL: u32 = 20_823;
const SPELL_FROSTNOVA: u32 = 11_831;
const FACTION_MONSTER_2: u32 = 16;

fn target_uses_mana(snap: Option<&WorldScriptUnitSnapLikeCpp>) -> bool {
    !matches!(snap, Some(u) if u.is_player && matches!(u.class_id, 1 | 4 | 6))
}

fn nether_drake_spell_hit(ctx: &mut Ctx) {
    let Some(player) = ctx.actor.as_ref().filter(|a| a.is_player) else {
        return;
    };
    if ctx.spell_id != SPELL_T_PHASE_MODULATOR {
        return;
    }
    let (me, player_guid, snap_entry) = (ctx.creature.guid, player.guid, ctx.creature.entry);
    let cur_entry = with_state(me, |st| {
        if st.has_flag(DRAKE_FLAG_TRANSFORMED) && st.u32_slots[5] != 0 {
            st.u32_slots[5]
        } else {
            snap_entry
        }
    });
    let mut cid = rng_range(0, 2) as usize;
    if NETHER_DRAKE_ENTRIES[cid] == cur_entry {
        cid += 1;
    }
    let next_entry = NETHER_DRAKE_ENTRIES[cid];
    if cur_entry == ENTRY_NIHIL {
        talk(ctx, me, SAY_NIHIL_INTERRUPT);
        uflags(ctx, UnitFlags::NON_ATTACKABLE, false);
        with_state(me, |st| st.set_flag(DRAKE_FLAG_IS_NIHIL, false));
    }
    note(
        ctx,
        "update_entry",
        format!("creature={me} entry={next_entry}"),
    );
    with_state(me, |st| {
        st.u32_slots[5] = next_entry;
        st.set_flag(DRAKE_FLAG_TRANSFORMED, true);
    });
    if next_entry == ENTRY_NIHIL {
        ctx.push_action(Act::EnterEvadeMode { target: me });
        uflags(ctx, UnitFlags::NON_ATTACKABLE, true);
        with_state(me, |st| {
            st.set_flag(DRAKE_FLAG_INIT, true);
            st.set_flag(DRAKE_FLAG_IS_NIHIL, true);
            (st.u32_slots[0], st.u32_slots[1], st.guid_slots[0]) = (3_000, 0, ObjectGuid::EMPTY);
        });
    } else {
        with_state(me, |st| st.guid_slots[0] = player_guid);
        start_attack(ctx, me, player_guid);
    }
}

fn nether_drake_update_ai(ctx: &mut Ctx) {
    let (me, diff, pos, snap_entry) = (
        ctx.creature.guid,
        ctx.diff_ms,
        ctx.creature.position,
        ctx.creature.entry,
    );
    let (is_nihil, nihil_step, cached_victim) = with_state(me, |st| {
        if !st.has_flag(DRAKE_FLAG_INIT) {
            st.set_flag(DRAKE_FLAG_INIT, true);
            (
                st.u32_slots[0],
                st.u32_slots[2],
                st.u32_slots[3],
                st.u32_slots[4],
            ) = (3_000, 7_500, 10_000, 15_000);
            st.u32_slots[5] = snap_entry;
        }
        if !st.has_flag(DRAKE_FLAG_IS_NIHIL) {
            return (false, None, st.guid_slots[0]);
        }
        let step = if st.u32_slots[0] <= diff {
            let phase = st.u32_slots[1];
            if phase <= 4 {
                st.u32_slots[1] = phase + 1;
            }
            st.u32_slots[0] = 5_000;
            Some(phase)
        } else {
            st.u32_slots[0] -= diff;
            None
        };
        (true, step, ObjectGuid::EMPTY)
    });
    if is_nihil {
        match nihil_step {
            Some(p @ 0..=3) => talk(ctx, me, p as u8),
            Some(4) => {
                uflags(ctx, UnitFlags::UNINTERACTIBLE, true);
                move_point(ctx, me, 0, Position::xyz(pos.x + 50.0, pos.y, pos.z + 50.0));
            }
            _ => {}
        }
        return;
    }
    if !ctx.creature.in_combat {
        return;
    }
    let Some(victim) = resolve_victim(ctx, cached_victim) else {
        return;
    };
    let (intang, mana, arcane) = with_state(me, |st| {
        let mut tick = |slot: usize, base: u32, span: u32| {
            if st.u32_slots[slot] <= diff {
                st.u32_slots[slot] = base + rng_range(0, span);
                true
            } else {
                st.u32_slots[slot] -= diff;
                false
            }
        };
        (
            tick(4, 15_000, 14_999),
            tick(3, 8_000, 7_999),
            tick(2, 2_500, 4_999),
        )
    });
    if intang {
        cast(ctx, me, victim, SPELL_INTANGIBLE_PRESENCE, false);
    }
    if mana && target_uses_mana(ctx.actor.as_ref()) {
        cast(ctx, me, victim, SPELL_MANA_BURN, false);
    }
    if arcane {
        cast(ctx, me, victim, SPELL_ARCANE_BLAST, false);
    }
}

/// C++ `npc_nether_drake` (`zone_blades_edge_mountains.cpp:69-229`).
pub(super) fn npc_nether_drake(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => with_state(me, |st| {
            st.flag_bits = 1u64 << DRAKE_FLAG_INIT;
            (st.u32_slots[0], st.u32_slots[1]) = (3_000, 0);
            (st.u32_slots[2], st.u32_slots[3], st.u32_slots[4]) = (7_500, 10_000, 15_000);
            st.u32_slots[5] = ctx.creature.entry;
        }),
        CH::JustEngagedWith => {
            if let Some(v) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) {
                with_state(me, |st| st.guid_slots[0] = v);
            }
        }
        CH::MoveInLineOfSight => {
            ctx.handled = with_state(me, |st| st.has_flag(DRAKE_FLAG_IS_NIHIL));
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE && ctx.movement_point_id == 0 =>
        {
            ctx.push_action(Act::DespawnSelf { delay_ms: 1 });
            let _ = cleanup_state(me);
        }
        CH::SpellHit => nether_drake_spell_hit(ctx),
        CH::UpdateAi => nether_drake_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn exorcism_pos(idx: usize) -> Position {
    let b = idx * 4;
    Position::new(
        EXORCISM_COORDS[b],
        EXORCISM_COORDS[b + 1],
        EXORCISM_COORDS[b + 2],
        EXORCISM_COORDS[b + 3],
    )
}

fn jules_do_action(ctx: &mut Ctx, action: i32) {
    let me = ctx.creature.guid;
    match action {
        ACTION_JULES_HOVER => {
            cast(ctx, me, me, SPELL_JULES_GOES_PRONE, true);
            cast(ctx, me, me, SPELL_JULES_THREATENS_AURA, true);
            note(
                ctx,
                "jules_hover",
                format!("creature={me} can_fly=true run_speed=0.2 facing=3.207566"),
            );
            move_point(ctx, me, 2, exorcism_pos(2));
            with_state(me, |st| {
                if !st.has_flag(JULES_FLAG_INIT) {
                    (st.flag_bits, st.u32_slots[0]) = (1u64 << JULES_FLAG_INIT, 3);
                }
                st.set_flag(JULES_FLAG_SUCCESS, false);
                st.schedule_event(EVENT_SUMMON_SKULL, 10_000);
            });
        }
        ACTION_JULES_FLIGHT => {
            rem_aura(ctx, me, SPELL_JULES_GOES_PRONE);
            cast(ctx, me, me, SPELL_JULES_GOES_UPRIGHT, true);
            cast(ctx, me, me, SPELL_JULES_VOMITS_AURA, true);
            let point = with_state(me, |st| {
                if !st.has_flag(JULES_FLAG_INIT) {
                    (st.flag_bits, st.u32_slots[0]) = (1u64 << JULES_FLAG_INIT, 3);
                }
                st.set_flag(JULES_FLAG_WPREACHED, true);
                st.u32_slots[0].clamp(3, 10)
            });
            move_point(ctx, me, point, exorcism_pos(point as usize));
        }
        ACTION_JULES_MOVE_HOME => {
            with_state(me, |st| {
                st.set_flag(JULES_FLAG_WPREACHED, false);
                st.cancel_event(EVENT_SUMMON_SKULL);
            });
            note(ctx, "jules_speed", format!("creature={me} run_speed=1.0"));
            move_point(ctx, me, 11, exorcism_pos(2));
        }
        _ => {}
    }
}

fn jules_update_ai(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let (next_wp, due) = with_state(me, |st| {
        if !st.has_flag(JULES_FLAG_INIT) {
            (st.flag_bits, st.u32_slots[0]) = (1u64 << JULES_FLAG_INIT, 3);
        }
        let wp = st.has_flag(JULES_FLAG_WPREACHED).then(|| {
            let cur = st.u32_slots[0].clamp(3, 10);
            st.u32_slots[0] = cur + 1;
            st.set_flag(JULES_FLAG_WPREACHED, false);
            cur
        });
        let events = st.update_events(ctx.diff_ms);
        for &ev in &events {
            if ev == EVENT_SUMMON_SKULL {
                st.schedule_event(EVENT_SUMMON_SKULL, rng_range(10_000, 15_000));
            }
        }
        (wp, events)
    });
    if let Some(pt) = next_wp {
        move_point(ctx, me, pt, exorcism_pos(pt as usize));
    }
    for ev in due {
        if ev == EVENT_SUMMON_SKULL {
            for _ in 0..rng_range(1, 3) {
                summon(
                    ctx,
                    NPC_DARKNESS_RELEASED,
                    Position::xyz(pos.x, pos.y, pos.z + 1.5),
                    0,
                    TempSummonType::ManualDespawn,
                );
            }
        }
    }
}

/// C++ `npc_colonel_jules` (`zone_hellfire_peninsula.cpp:104-246`).
fn npc_colonel_jules(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => {
            let old = with_state(me, |st| {
                let prev = std::mem::take(&mut st.tracked_guids);
                st.clear_events();
                (st.flag_bits, st.u32_slots[0]) = (1u64 << JULES_FLAG_INIT, 3);
                prev
            });
            for target in old {
                ctx.push_action(Act::DespawnTarget {
                    target,
                    delay_ms: 0,
                });
            }
        }
        CH::DoAction => jules_do_action(ctx, ctx.action_id),
        CH::SetData if ctx.data_id == 1 => {
            with_state(me, |st| {
                st.set_flag(JULES_FLAG_SUCCESS, ctx.data_value != 0);
            });
        }
        CH::JustSummoned => {
            if let Some(s) = ctx.actor.as_ref() {
                let sguid = s.guid;
                with_state(me, |st| _ = st.track_guid_once(sguid));
                note(ctx, "move_random", format!("creature={sguid} radius=10.0"));
            }
        }
        CH::MovementInform if ctx.movement_type == POINT_MOTION_TYPE => {
            let id = ctx.movement_point_id;
            if id < 10 {
                with_state(me, |st| st.set_flag(JULES_FLAG_WPREACHED, true));
            }
            if id == 8 {
                for _ in 0..2 {
                    summon(
                        ctx,
                        NPC_FOUL_PURGE,
                        exorcism_pos(8),
                        30_000,
                        TempSummonType::CorpseTimedDespawn,
                    );
                }
            }
            if id == 10 {
                with_state(me, |st| {
                    st.set_flag(JULES_FLAG_WPREACHED, true);
                    st.u32_slots[0] = 3;
                });
            }
        }
        CH::UpdateAi => jules_update_ai(ctx),
        CH::GossipHello => {
            if let Some(p_guid) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) {
                if with_state(me, |st| st.has_flag(JULES_FLAG_SUCCESS)) {
                    ctx.push_action(Act::KillCredit {
                        player: p_guid,
                        creature_entry: NPC_COLONEL_JULES,
                    });
                }
                ctx.push_action(Act::SendGossipMenu {
                    player: p_guid,
                    text_id: ctx.menu_id,
                    sender: me,
                });
            }
            ctx.handled = true;
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn barada_strip_jules_auras(ctx: &mut Ctx, jules: ObjectGuid) {
    for sp in [
        SPELL_JULES_GOES_PRONE,
        SPELL_JULES_THREATENS_AURA,
        SPELL_JULES_GOES_UPRIGHT,
        SPELL_JULES_VOMITS_AURA,
    ] {
        rem_aura(ctx, jules, sp);
    }
    note(ctx, "remove_all_auras", format!("target={jules}"));
}

fn barada_start_event(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let jules = ctx
        .actor
        .as_ref()
        .filter(|a| {
            a.is_creature
                && a.is_alive
                && a.entry == NPC_COLONEL_JULES
                && dist_3d(pos, a.position) <= 20.0
        })
        .map(|a| a.guid)
        .or_else(|| {
            (!ctx.data_guid.is_empty() && ctx.data_guid.entry() == NPC_COLONEL_JULES)
                .then_some(ctx.data_guid)
        })
        .or_else(|| {
            let cached = with_state(me, |st| st.guid_slots[0]);
            (!cached.is_empty()).then_some(cached)
        });
    if let Some(jules_guid) = jules {
        with_state(me, |st| st.guid_slots[0] = jules_guid);
        talk(ctx, jules_guid, 0);
    }
    move_point(ctx, me, 0, exorcism_pos(1));
    talk(ctx, me, 1);
    uflags(ctx, UnitFlags::PACIFIED, true);
}

fn barada_step_talk(ctx: &mut Ctx, step: u8, jules: ObjectGuid) {
    let (me, pos, has_jules) = (ctx.creature.guid, ctx.creature.position, !jules.is_empty());
    if let Some(&packed) = BARADA_STEPS.get(usize::from(step)) {
        let (kind, arg, delay) = (
            (packed >> 12) as u8,
            ((packed >> 8) & 0xF) as u8,
            u32::from(packed & 0xFF) * 1_000,
        );
        match kind {
            0 => {
                move_point(
                    ctx,
                    me,
                    POINT_ORIENTATION_ONLY,
                    Position::new(pos.x, pos.y, pos.z, 1.513_286),
                );
                emote(ctx, me, EMOTE_ONESHOT_KNEEL);
            }
            1 => cast(ctx, me, me, SPELL_BARADAS_COMMAND, false),
            2 => talk(ctx, me, arg),
            3 if has_jules => talk(ctx, jules, arg),
            4 => {
                cast(ctx, me, me, SPELL_BARADA_FALTERS, false);
                emote(ctx, me, EMOTE_STAND_STATE_NONE);
                if has_jules {
                    do_action(ctx, jules, ACTION_JULES_HOVER);
                }
            }
            5 if has_jules => do_action(ctx, jules, ACTION_JULES_FLIGHT),
            6 if has_jules => {
                do_action(ctx, jules, ACTION_JULES_MOVE_HOME);
                rem_aura(ctx, jules, SPELL_JULES_VOMITS_AURA);
            }
            _ => {}
        }
        with_state(me, |st| {
            st.phase = step.saturating_add(1);
            st.schedule_event(EVENT_BARADAS_TALK, delay);
        });
    } else if step == 21 {
        if has_jules {
            with_state(jules, |st| st.set_flag(JULES_FLAG_SUCCESS, true));
            ctx.push_action(Act::SetData {
                target: jules,
                id: 1,
                value: 1,
            });
            barada_strip_jules_auras(ctx, jules);
        }
        rem_aura(ctx, me, SPELL_BARADAS_COMMAND);
        uflags(ctx, UnitFlags::PACIFIED, false);
        talk(ctx, me, 7);
        ctx.push_action(Act::EnterEvadeMode { target: me });
        with_state(me, |st| st.schedule_event(EVENT_RESET, 120_000));
    }
}

/// C++ `npc_barada` (`zone_hellfire_peninsula.cpp:252-517`).
fn npc_barada(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => {
            with_state(me, |st| {
                st.clear_events();
                (st.phase, st.guid_slots[1]) = (0, ObjectGuid::EMPTY);
            });
            uflags(ctx, UnitFlags::PACIFIED, false);
            set_npc_flags(ctx, NPCFlags1::GOSSIP.bits());
        }
        CH::SetGuidData
            if !ctx.data_guid.is_empty() && ctx.data_guid.entry() == NPC_COLONEL_JULES =>
        {
            with_state(me, |st| st.guid_slots[0] = ctx.data_guid);
        }
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx.actor.as_ref().filter(|a| {
                a.is_creature
                    && a.is_alive
                    && a.entry == NPC_COLONEL_JULES
                    && dist_3d(ctx.creature.position, a.position) <= 20.0
            }) {
                with_state(me, |st| st.guid_slots[0] = a.guid);
            }
        }
        CH::GossipSelect => {
            if ctx.gossip_list_id == 1 {
                if let Some(p) = ctx.actor.as_ref() {
                    ctx.push_action(Act::CloseGossipMenu { player: p.guid });
                }
                talk(ctx, me, 0);
                barada_start_event(ctx);
                set_npc_flags(ctx, 0);
            }
            ctx.handled = false;
        }
        CH::DoAction if ctx.action_id == ACTION_START_EVENT => barada_start_event(ctx),
        CH::MovementInform if ctx.movement_type == POINT_MOTION_TYPE => {
            if ctx.movement_point_id == 0 {
                move_point(ctx, me, 1, exorcism_pos(1));
            }
            if ctx.movement_point_id == 1 {
                with_state(me, |st| st.schedule_event(EVENT_BARADAS_TALK, 2_000));
            }
        }
        CH::JustDied => {
            let jules = with_state(me, |st| st.guid_slots[0]);
            if !jules.is_empty() {
                do_action(ctx, jules, ACTION_JULES_MOVE_HOME);
                barada_strip_jules_auras(ctx, jules);
            }
        }
        CH::UpdateAi => {
            let (due, jules) =
                with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[0]));
            for ev in due {
                match ev {
                    EVENT_BARADAS_TALK => {
                        let step = with_state(me, |st| st.phase);
                        barada_step_talk(ctx, step, jules);
                    }
                    EVENT_RESET if !jules.is_empty() => {
                        with_state(jules, |st| st.set_flag(JULES_FLAG_SUCCESS, false));
                        ctx.push_action(Act::SetData {
                            target: jules,
                            id: 1,
                            value: 0,
                        });
                    }
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn aledis_restore_faction(ctx: &mut Ctx, saved_faction: u32) {
    let me = ctx.creature.guid;
    if saved_faction == 0 {
        note(ctx, "restore_faction", format!("creature={me}"));
    } else {
        ctx.push_action(Act::SetFaction {
            target: me,
            faction_id: saved_faction,
        });
    }
}

fn aledis_update_ai(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, player_guid) = with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[0]));
    let victim = resolve_victim(ctx, player_guid);
    for ev in due {
        match ev {
            EVENT_ALEDIS_TALK => {
                talk(ctx, me, SAY_CHALLENGE);
                with_state(me, |st| st.schedule_event(EVENT_ALEDIS_ATTACK, 2_000));
            }
            EVENT_ALEDIS_ATTACK => {
                uflags(ctx, UnitFlags::IMMUNE_TO_PC, false);
                ctx.push_action(Act::SetFaction {
                    target: me,
                    faction_id: FACTION_MONSTER_2,
                });
                if !player_guid.is_empty() {
                    start_attack(ctx, me, player_guid);
                }
                with_state(me, |st| {
                    st.schedule_event(EVENT_ALEDIS_FIREBALL, 1);
                    st.schedule_event(EVENT_ALEDIS_FROSTNOVA, 5_000);
                });
            }
            EVENT_ALEDIS_FIREBALL => {
                if let Some(target) = victim {
                    cast(ctx, me, target, SPELL_FIREBALL, false);
                }
                with_state(me, |st| st.schedule_event(EVENT_ALEDIS_FIREBALL, 10_000));
            }
            EVENT_ALEDIS_FROSTNOVA => {
                cast(ctx, me, me, SPELL_FROSTNOVA, false);
                with_state(me, |st| st.schedule_event(EVENT_ALEDIS_FROSTNOVA, 20_000));
            }
            EVENT_ALEDIS_EVADE => ctx.push_action(Act::EnterEvadeMode { target: me }),
            _ => {}
        }
    }
}

/// C++ `npc_magister_aledis` (`zone_hellfire_peninsula.cpp:532-632`).
fn npc_magister_aledis(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => {
            let fac = ctx.creature.faction_id;
            let saved = with_state(me, |st| {
                if st.u32_slots[0] == 0 && fac != 0 && fac != FACTION_MONSTER_2 {
                    st.u32_slots[0] = fac;
                }
                st.u32_slots[0]
            });
            aledis_restore_faction(ctx, saved);
            set_npc_flags(ctx, NPCFlags1::GOSSIP.bits());
            uflags(ctx, UnitFlags::IMMUNE_TO_PC, true);
        }
        CH::GossipSelect => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let (pguid, ppos, pos) = (p.guid, p.position, ctx.creature.position);
                ctx.push_action(Act::CloseGossipMenu { player: pguid });
                ctx.push_action(Act::Dismount { target: me });
                move_point(
                    ctx,
                    me,
                    POINT_ORIENTATION_ONLY,
                    Position::new(pos.x, pos.y, pos.z, pos.angle_to(&ppos)),
                );
                set_npc_flags(ctx, 0);
                with_state(me, |st| {
                    st.guid_slots[0] = pguid;
                    st.schedule_event(EVENT_ALEDIS_TALK, 2_000);
                });
            }
            ctx.handled = true;
        }
        CH::DamageTaken => {
            let (hp, max_hp, dmg) = (
                ctx.creature.health,
                ctx.creature.max_health,
                u64::from(ctx.damage),
            );
            if !(dmg > hp
                || (max_hp > 0 && hp.saturating_sub(dmg).saturating_mul(100) < max_hp * 20))
            {
                return;
            }
            ctx.damage = 0;
            let saved = with_state(me, |st| {
                st.clear_events();
                st.schedule_event(EVENT_ALEDIS_EVADE, 60_000);
                st.u32_slots[0]
            });
            aledis_restore_faction(ctx, saved);
            note(ctx, "remove_all_auras", format!("target={me}"));
            ctx.push_action(Act::CombatStop { target: me });
            set_npc_flags(ctx, NPCFlags1::QUEST_GIVER.bits());
            uflags(ctx, UnitFlags::IMMUNE_TO_PC, true);
            talk(ctx, me, SAY_DEFEATED);
        }
        CH::UpdateAi => aledis_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

pub(super) fn register_hellfire_exorcism_and_aledis(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DamageTaken as Dt, DoAction as Da, GossipHello as Gh,
        GossipSelect as Gs, JustAppeared as Ja, JustDied as Jd, JustSummoned as Js,
        MoveInLineOfSight as Los, MovementInform as Mi, Reset as Rs, SetData as Sd,
        SetGuidData as Sg, UpdateAi as Ua,
    };
    let entries: [(&'static str, &[CH], fn(&mut Ctx, CH)); 3] = [
        (
            "npc_colonel_jules",
            &[Rs, Ja, Da, Sd, Js, Mi, Ua, Gh, Cr],
            npc_colonel_jules,
        ),
        (
            "npc_barada",
            &[Rs, Ja, Sg, Los, Gs, Da, Mi, Jd, Ua, Cr],
            npc_barada,
        ),
        (
            "npc_magister_aledis",
            &[Rs, Ja, Gs, Dt, Ua, Cr],
            npc_magister_aledis,
        ),
    ];
    for (n, h, f) in entries {
        reg.register_creature_script(n, CreatureScriptHandlerLikeCpp::new(h, f));
    }
}
