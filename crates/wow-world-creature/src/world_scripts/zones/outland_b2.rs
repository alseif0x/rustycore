// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Outland Zone World Scripts (Shard D / `outland_b`, part 2):
//! `zone_shadowmoon_valley.cpp` non-Crimson-Watch quests, drakes, escort, and
//! elemental spirits (`6`):
//! - `npc_invis_infernal_caster`
//! - `npc_infernal_attacker`
//! - `npc_mature_netherwing_drake`
//! - `npc_enslaved_netherwing_drake`
//! - `npc_earthmender_wilda`
//! - `npc_enraged_spirit`

use wow_constants::object::TempSummonType as TST;
use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    get_world_script_state_like_cpp as get_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::outland_b1::{
    FACTION_FRIENDLY, POINT_MOTION_TYPE, cache_pos, cast, despawn_self, health_at_or_below_pct,
    health_below_pct, move_point, note, quest_event, random_near_pos, read_pos, set_display,
    set_faction, start_attack, summon, talk, tick_slot_timer, unit_entry,
};

// ---- Invis Infernal Caster & Attacker (`zone_shadowmoon_valley.cpp:54-188`) ----
const EVENT_CAST_SUMMON_INFERNAL: u32 = 1;
const NPC_INFERNAL_ATTACKER: u32 = 21_419;
const MODEL_INVISIBLE: u32 = 20_577;
const MODEL_INFERNAL: u32 = 17_312;
const SPELL_SUMMON_INFERNAL: u32 = 37_277;
const SPELL_SPAWN_AND_PACIFY: u32 = 37_791;
const TYPE_INFERNAL: u32 = 1;
const DATA_DIED: u32 = 1;

// ---- Mature Netherwing Drake (`zone_shadowmoon_valley.cpp:194-330`) ----
const SAY_JUST_EATEN: u8 = 0;
const SPELL_PLACE_CARCASS: u32 = 38_439;
const SPELL_JUST_EATEN: u32 = 38_502;
const SPELL_NETHER_BREATH: u32 = 38_467;
const POINT_CARCASS: u32 = 1;
const GO_CARCASS: u32 = 185_155;
const NPC_EVENT_PINGER: u32 = 22_131;
const EMOTE_ONESHOT_ATTACK_UNARMED: u32 = 35;
const FLAG_DRAKE_CAN_EAT: u8 = 0;
const FLAG_DRAKE_IS_EATING: u8 = 1;
const FLAG_DRAKE_INIT: u8 = 2;
const FLAG_DRAKE_CARCASS_POS: u8 = 3;

// ---- Enslaved Netherwing Drake (`zone_shadowmoon_valley.cpp:336-459`) ----
const SPELL_HIT_FORCE_OF_NELTHARAKU: u32 = 38_762;
const SPELL_FORCE_OF_NELTHARAKU: u32 = 38_775;
const NPC_DRAGONMAW_SUBJUGATOR: u32 = 21_718;
const NPC_ESCAPE_DUMMY: u32 = 22_317;
const QUEST_THE_FORCE_OF_NELTHARAKU: u32 = 10_854;
const POINT_MOVE_UP: u32 = 1;
const FACTION_ORC_DRAGONMAW: u32 = 62;
const FACTION_FLAYER_HUNTER: u32 = 1_840;
const FLAG_ENSLAVED_TAPPED: u8 = 0;
const FLAG_ENSLAVED_ESCAPE_POS: u8 = 1;

// ---- Earthmender Wilda (`zone_shadowmoon_valley.cpp:465-639`) ----
const SPELL_HEALING_WAVE: u32 = 12_491;
const QUEST_ESCAPE_COILSCAR: u32 = 10_451;
const NPC_COILSKAR_ASSASSIN: u32 = 21_044;
const PATH_ESCORT_WILDA: u32 = 168_218;
const FACTION_EARTHEN_RING: u32 = 1_726;

// ---- Enraged Spirits (`zone_shadowmoon_valley.cpp:1275-1487`) ----
const ENTRY_TOTEM_OF_SPIRITS: u32 = 21_071;
const RADIUS_TOTEM_OF_SPIRITS: f32 = 15.0;
const NPC_ENRAGED_EARTH_SPIRIT: u32 = 21_050;
const NPC_ENRAGED_FIRE_SPIRIT: u32 = 21_061;
const NPC_ENRAGED_AIR_SPIRIT: u32 = 21_060;
const NPC_ENRAGED_WATER_SPIRIT: u32 = 21_059;
const SPELL_STORMBOLT: u32 = 38_032;
const SPELL_CHAIN_LIGHTNING: u32 = 16_006;
const SPELL_HURRICANE: u32 = 32_717;
const SPELL_ENRAGE: u32 = 8_599;
const SPELL_FEL_FIREBALL: u32 = 36_247;
const SPELL_FEL_FIRE_AURA: u32 = 36_006;
const SPELL_FIERY_BOULDER: u32 = 38_498;
const SPELL_SUMMON_ENRAGED_EARTH_SHARD: u32 = 38_365;
const SPELL_SOUL_CAPTURED: u32 = 36_115;
/// `(spirit_entry, soul_entry, credit_entry)` from `zone_shadowmoon_valley.cpp:1433-1458`.
const SPIRIT_META: [(u32, u32, u32); 4] = [
    (NPC_ENRAGED_FIRE_SPIRIT, 21_097, 21_094),
    (NPC_ENRAGED_EARTH_SPIRIT, 21_073, 21_092),
    (NPC_ENRAGED_AIR_SPIRIT, 21_116, 21_096),
    (NPC_ENRAGED_WATER_SPIRIT, 21_109, 21_095),
];
const EV_WATER: u32 = 1;
const EV_FIRE: u32 = 2;
const EV_EARTH: u32 = 3;
const EV_AIR_CL: u32 = 4;
const EV_AIR_HURRICANE: u32 = 5;
const FLAG_SPIRIT_TOTEM_POS: u8 = 0;

fn actor_pos(ctx: &Ctx, guid: ObjectGuid) -> Option<Position> {
    ctx.actor
        .as_ref()
        .filter(|a| a.guid == guid)
        .map(|a| a.position)
}

fn set_gravity(ctx: &mut Ctx, target: ObjectGuid, disabled: bool) {
    note(
        ctx,
        "set_disable_gravity",
        format!("target={target} enabled={disabled}"),
    );
}

fn infernal_caster_summon(ctx: &mut Ctx, ground: f32) {
    let p = ctx.creature.position;
    with_state(ctx.creature.guid, |st| st.guid_slots[0] = ObjectGuid::EMPTY);
    let pos = Position::new(p.x, p.y, ground + 0.05, 0.0);
    summon(
        ctx,
        NPC_INFERNAL_ATTACKER,
        pos,
        60_000,
        TST::TimedOrDeadDespawn,
    );
}

/// C++ `npc_invis_infernal_caster` (`zone_shadowmoon_valley.cpp:67-133`).
pub(super) fn invis_infernal(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            let ground = ctx.creature.position.z;
            with_state(me, |st| {
                st.f32_slots[0] = ground;
                st.clear_events();
                st.schedule_event(EVENT_CAST_SUMMON_INFERNAL, rng_range(1_000, 3_000));
            });
            infernal_caster_summon(ctx, ground);
        }
        CH::JustSummoned => {
            if let Some(s) = ctx
                .actor
                .as_ref()
                .filter(|a| unit_entry(a) == NPC_INFERNAL_ATTACKER)
            {
                let guid = s.guid;
                with_state(me, |st| st.guid_slots[0] = guid);
            }
        }
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && (ctx.data_id == 1 || ctx.data_guid.entry() == NPC_INFERNAL_ATTACKER) =>
        {
            let g = ctx.data_guid;
            with_state(me, |st| st.guid_slots[0] = g);
        }
        CH::SetData if ctx.data_id == TYPE_INFERNAL && ctx.data_value == DATA_DIED => {
            let ground = with_state(me, |st| st.f32_slots[0]);
            infernal_caster_summon(ctx, ground);
        }
        CH::UpdateAi => {
            let (fired, inf) = with_state(me, |st| {
                let due = st
                    .update_events(ctx.diff_ms)
                    .contains(&EVENT_CAST_SUMMON_INFERNAL);
                if due {
                    st.schedule_event(EVENT_CAST_SUMMON_INFERNAL, 12_000);
                }
                (due, st.guid_slots[0])
            });
            if fired
                && !inf.is_empty()
                && get_state(inf)
                    .is_none_or(|st| st.u32_slots[0] == 0 || st.u32_slots[0] == MODEL_INVISIBLE)
            {
                cast(ctx, me, inf, SPELL_SUMMON_INFERNAL, true);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_infernal_attacker` (`zone_shadowmoon_valley.cpp:139-188`).
pub(super) fn infernal_attacker(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            with_state(me, |st| st.u32_slots[0] = MODEL_INVISIBLE);
            set_display(ctx, me, MODEL_INVISIBLE);
            note(ctx, "move_random", format!("target={me} radius=5.0"));
        }
        CH::IsSummonedBy => {
            if let Some(s) = ctx.actor.as_ref().filter(|a| a.is_creature) {
                let caster = s.guid;
                with_state(me, |st| st.guid_slots[0] = caster);
            }
            cast(ctx, me, me, SPELL_SPAWN_AND_PACIFY, false);
        }
        CH::JustDied => {
            let target = with_state(me, |st| st.guid_slots[0]);
            if !target.is_empty() {
                ctx.push_action(Act::SetData {
                    target,
                    id: TYPE_INFERNAL,
                    value: DATA_DIED,
                });
            }
        }
        CH::SpellHit if ctx.spell_id == SPELL_SUMMON_INFERNAL => {
            with_state(me, |st| st.u32_slots[0] = MODEL_INFERNAL);
            let flags = (UnitFlags::UNINTERACTIBLE | UnitFlags::IMMUNE_TO_PC).bits();
            ctx.push_action(Act::RemoveUnitFlags { target: me, flags });
            ctx.push_action(Act::remove_aura(me, SPELL_SPAWN_AND_PACIFY, None));
            set_display(ctx, me, MODEL_INFERNAL);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn mature_drake_reset(me: ObjectGuid) {
    with_state(me, |st| {
        (st.guid_slots[0], st.guid_slots[1]) = (ObjectGuid::EMPTY, ObjectGuid::EMPTY);
        st.flag_bits = 1u64 << u32::from(FLAG_DRAKE_INIT);
        (st.u32_slots[0], st.u32_slots[1]) = (5_000, 5_000);
    });
}

fn mature_drake_eat_tick(
    ctx: &mut Ctx,
    flags: (bool, bool),
    guids: (ObjectGuid, ObjectGuid),
    carcass_pos: Option<Position>,
) {
    let ((can_eat, is_eating), (player, carcass), me) = (flags, guids, ctx.creature.guid);
    if can_eat && !is_eating {
        let dest = if let Some(a) = ctx.actor.as_ref().filter(|a| unit_entry(a) == GO_CARCASS) {
            let (g, p) = (a.guid, a.position);
            with_state(me, |st| {
                st.guid_slots[1] = g;
                cache_pos(st, p, FLAG_DRAKE_CARCASS_POS);
            });
            Some(p)
        } else {
            carcass_pos
        };
        if let Some(p) = dest {
            move_point(ctx, me, POINT_CARCASS, Position::xyz(p.x, p.y, p.z));
        }
        with_state(me, |st| st.set_flag(FLAG_DRAKE_CAN_EAT, false));
    } else if is_eating {
        cast(ctx, me, me, SPELL_JUST_EATEN, false);
        talk(ctx, me, SAY_JUST_EATEN, None);
        if !player.is_empty() {
            ctx.push_action(Act::KillCredit {
                player,
                creature_entry: NPC_EVENT_PINGER,
            });
            let go = ctx
                .actor
                .as_ref()
                .filter(|a| unit_entry(a) == GO_CARCASS && !a.guid.is_empty())
                .map(|a| a.guid)
                .or_else(|| (!carcass.is_empty()).then_some(carcass));
            if let Some(go_guid) = go {
                ctx.push_action(Act::DespawnGameObject {
                    go_guid,
                    delay_secs: 0,
                });
            }
        }
        mature_drake_reset(me);
    }
}

fn mature_drake_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let eat = with_state(me, |st| {
        if !st.has_flag(FLAG_DRAKE_INIT) {
            (st.u32_slots[0], st.u32_slots[1]) = (5_000, 5_000);
            st.set_flag(FLAG_DRAKE_INIT, true);
        }
        let (ce, ie) = (
            st.has_flag(FLAG_DRAKE_CAN_EAT),
            st.has_flag(FLAG_DRAKE_IS_EATING),
        );
        if ce || ie {
            let due = st.u32_slots[0] <= ctx.diff_ms;
            if !due {
                st.u32_slots[0] -= ctx.diff_ms;
            }
            let pos = read_pos(st, FLAG_DRAKE_CARCASS_POS);
            return Some((due, ce, ie, st.guid_slots[0], st.guid_slots[1], pos));
        }
        None
    });
    if let Some((due, ce, ie, player, carcass, pos)) = eat {
        if due {
            mature_drake_eat_tick(ctx, (ce, ie), (player, carcass), pos);
        }
        return;
    }
    if ctx.creature.in_combat
        && tick_slot_timer(me, 1, ctx.diff_ms, 5_000)
        && let Some(v) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty())
    {
        cast(ctx, me, v, SPELL_NETHER_BREATH, false);
    }
}

/// C++ `npc_mature_netherwing_drake` (`zone_shadowmoon_valley.cpp:209-330`).
pub(super) fn mature_drake(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => mature_drake_reset(me),
        CH::SpellHit
            if ctx.spell_id == SPELL_PLACE_CARCASS && !ctx.creature.has_aura(SPELL_JUST_EATEN) =>
        {
            if let Some(c) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let pg = c.guid;
                with_state(me, |st| {
                    if st.has_flag(FLAG_DRAKE_CAN_EAT) || st.has_flag(FLAG_DRAKE_IS_EATING) {
                        return;
                    }
                    if !st.has_flag(FLAG_DRAKE_INIT) {
                        (st.u32_slots[0], st.u32_slots[1]) = (5_000, 5_000);
                        st.set_flag(FLAG_DRAKE_INIT, true);
                    }
                    st.guid_slots[0] = pg;
                    st.set_flag(FLAG_DRAKE_CAN_EAT, true);
                });
            }
        }
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && (ctx.data_id == 1 || ctx.data_guid.entry() == GO_CARCASS) =>
        {
            let (g, pos) = (ctx.data_guid, actor_pos(ctx, ctx.data_guid));
            with_state(me, |st| {
                st.guid_slots[1] = g;
                if let Some(p) = pos {
                    cache_pos(st, p, FLAG_DRAKE_CARCASS_POS);
                }
            });
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE && ctx.movement_point_id == POINT_CARCASS =>
        {
            with_state(me, |st| {
                st.set_flag(FLAG_DRAKE_IS_EATING, true);
                st.u32_slots[0] = 7_000;
            });
            ctx.push_action(Act::Emote {
                target: me,
                emote_id: EMOTE_ONESHOT_ATTACK_UNARMED,
            });
        }
        CH::UpdateAi => mature_drake_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn enslaved_drake_update(ctx: &mut Ctx) {
    if ctx.creature.in_combat {
        return;
    }
    let me = ctx.creature.guid;
    let ready = with_state(me, |st| {
        if !st.has_flag(FLAG_ENSLAVED_TAPPED) {
            return None;
        }
        if st.u32_slots[0] <= ctx.diff_ms {
            st.set_flag(FLAG_ENSLAVED_TAPPED, false);
            Some((st.guid_slots[0], read_pos(st, FLAG_ENSLAVED_ESCAPE_POS)))
        } else {
            st.u32_slots[0] -= ctx.diff_ms;
            None
        }
    });
    let Some((p_guid, esc_pos)) = ready else {
        return;
    };
    let Some(pg) = ctx
        .actor
        .as_ref()
        .filter(|a| {
            a.is_player
                && !p_guid.is_empty()
                && a.guid == p_guid
                && a.has_active_quest(QUEST_THE_FORCE_OF_NELTHARAKU)
        })
        .map(|a| a.guid)
    else {
        return;
    };
    cast(ctx, me, pg, SPELL_FORCE_OF_NELTHARAKU, true);
    let dest = esc_pos.unwrap_or_else(|| {
        let mut p = random_near_pos(ctx.creature.position, 20.0);
        p.z += 25.0;
        p
    });
    note(ctx, "set_can_fly", format!("target={me} enabled=true"));
    set_gravity(ctx, me, true);
    move_point(ctx, me, POINT_MOVE_UP, dest);
}

/// C++ `npc_enslaved_netherwing_drake` (`zone_shadowmoon_valley.cpp:353-459`).
pub(super) fn enslaved_drake(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            if !with_state(me, |st| st.has_flag(FLAG_ENSLAVED_TAPPED)) {
                set_faction(ctx, me, FACTION_ORC_DRAGONMAW);
            }
            set_gravity(ctx, me, false);
        }
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx.actor.as_ref().filter(|u| u.is_creature && u.is_alive) {
                let (e, d) = (unit_entry(a), dist_3d(ctx.creature.position, a.position));
                if e == NPC_DRAGONMAW_SUBJUGATOR && d <= 50.0 {
                    let g = a.guid;
                    with_state(me, |st| st.guid_slots[1] = g);
                } else if e == NPC_ESCAPE_DUMMY && d <= 30.0 {
                    let (g, p) = (a.guid, a.position);
                    with_state(me, |st| {
                        st.guid_slots[2] = g;
                        cache_pos(st, p, FLAG_ENSLAVED_ESCAPE_POS);
                    });
                }
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            if ctx.data_id == 1 || g.entry() == NPC_DRAGONMAW_SUBJUGATOR {
                with_state(me, |st| st.guid_slots[1] = g);
            } else if ctx.data_id == 2 || g.entry() == NPC_ESCAPE_DUMMY {
                let pos = actor_pos(ctx, g);
                with_state(me, |st| {
                    st.guid_slots[2] = g;
                    if let Some(p) = pos {
                        cache_pos(st, p, FLAG_ENSLAVED_ESCAPE_POS);
                    }
                });
            }
        }
        CH::SpellHit if ctx.spell_id == SPELL_HIT_FORCE_OF_NELTHARAKU => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            let Some(cached) = with_state(me, |st| {
                if st.has_flag(FLAG_ENSLAVED_TAPPED) {
                    return None;
                }
                st.set_flag(FLAG_ENSLAVED_TAPPED, true);
                (st.guid_slots[0], st.u32_slots[0]) = (pg, 10_000);
                Some(st.guid_slots[1])
            }) else {
                return;
            };
            set_faction(ctx, me, FACTION_FLAYER_HUNTER);
            let victim = (!ctx.data_guid.is_empty()
                && ctx.data_guid.entry() == NPC_DRAGONMAW_SUBJUGATOR)
                .then_some(ctx.data_guid)
                .or_else(|| (!cached.is_empty()).then_some(cached));
            if let Some(subjugator) = victim {
                start_attack(ctx, me, subjugator);
            }
            note(ctx, "clear_threat", format!("target={me} victim={pg}"));
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE && ctx.movement_point_id == POINT_MOVE_UP =>
        {
            despawn_self(ctx, 1);
        }
        CH::UpdateAi => enslaved_drake_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn wilda_spawn_assassin(ctx: &mut Ctx) {
    let pos = random_near_pos(ctx.creature.position, 15.0);
    summon(
        ctx,
        NPC_COILSKAR_ASSASSIN,
        pos,
        5_000,
        TST::TimedDespawnOutOfCombat,
    );
}

/// C++ `npc_earthmender_wilda` (`zone_shadowmoon_valley.cpp:486-639`).
pub(super) fn wilda(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.u32_slots[0] = 0),
        CH::QuestAccept if ctx.quest_id == QUEST_ESCAPE_COILSCAR => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            with_state(me, |st| st.guid_slots[0] = pg);
            talk(ctx, me, 0, Some(pg));
            set_faction(ctx, me, FACTION_EARTHEN_RING);
            ctx.push_action(Act::SetWalk {
                target: me,
                walk: true,
            });
            ctx.push_action(Act::StartWaypoint {
                target: me,
                path_id: PATH_ESCORT_WILDA,
                repeat: false,
            });
        }
        CH::WaypointReached => {
            let player = with_state(me, |st| st.guid_slots[0]);
            if player.is_empty() {
                return;
            }
            match ctx.movement_point_id {
                13 => {
                    talk(ctx, me, 2, Some(player));
                    wilda_spawn_assassin(ctx);
                }
                14 | 20 | 27 | 34 | 38 | 44 => wilda_spawn_assassin(ctx),
                15 => talk(ctx, me, 4, Some(player)),
                19 | 26 | 33 | 37 | 43 => talk(ctx, me, 3, None),
                39 => talk(ctx, me, 5, Some(player)),
                50 => {
                    talk(ctx, me, 6, Some(player));
                    quest_event(ctx, player, QUEST_ESCAPE_COILSCAR);
                }
                _ => {}
            }
        }
        CH::JustSummoned => {
            if let Some(sg) = ctx
                .actor
                .as_ref()
                .filter(|a| unit_entry(a) == NPC_COILSKAR_ASSASSIN)
                .map(|a| a.guid)
            {
                start_attack(ctx, sg, me);
            }
        }
        CH::JustEngagedWith => {
            if rng_range(0, 4) == 0
                && ctx.actor.as_ref().is_some_and(|w| !w.is_player)
                && rng_range(0, 1) != 0
            {
                talk(ctx, me, 1, None);
            }
        }
        CH::UpdateAi
            if ctx.creature.in_combat
                && health_at_or_below_pct(ctx.creature.health, ctx.creature.max_health, 30)
                && tick_slot_timer(me, 0, ctx.diff_ms, 15_000) =>
        {
            cast(ctx, me, me, SPELL_HEALING_WAVE, false);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn spirit_update_ai(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let me = ctx.creature.guid;
    let due = with_state(me, |st| {
        let events = st.update_events(ctx.diff_ms);
        for &ev in &events {
            match ev {
                EV_WATER => st.schedule_event(ev, rng_range(17_000, 23_000)),
                EV_FIRE => st.schedule_event(ev, rng_range(6_000, 12_000)),
                EV_EARTH => st.schedule_event(ev, rng_range(6_000, 9_000)),
                EV_AIR_CL => st.schedule_event(EV_AIR_HURRICANE, rng_range(3_000, 5_000)),
                EV_AIR_HURRICANE => st.schedule_event(EV_AIR_CL, rng_range(15_000, 20_000)),
                _ => {}
            }
        }
        events
    });
    if let Some(v) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) {
        for ev in due {
            let sp = match ev {
                EV_WATER => SPELL_STORMBOLT,
                EV_FIRE => SPELL_FEL_FIREBALL,
                EV_EARTH => SPELL_FIERY_BOULDER,
                EV_AIR_CL => SPELL_CHAIN_LIGHTNING,
                EV_AIR_HURRICANE => SPELL_HURRICANE,
                _ => continue,
            };
            cast(ctx, me, v, sp, false);
        }
    }
    if matches!(
        unit_entry(&ctx.creature),
        NPC_ENRAGED_FIRE_SPIRIT | NPC_ENRAGED_AIR_SPIRIT
    ) && health_below_pct(ctx.creature.health, ctx.creature.max_health, 35)
        && !ctx.creature.has_aura(SPELL_ENRAGE)
    {
        cast(ctx, me, me, SPELL_ENRAGE, false);
    }
}

fn spirit_store_totem(me: ObjectGuid, tg: ObjectGuid, og: ObjectGuid, tp: Position) {
    with_state(me, |st| {
        (st.guid_slots[0], st.guid_slots[1]) = (tg, og);
        cache_pos(st, tp, FLAG_SPIRIT_TOTEM_POS);
    });
}

fn spirit_just_died(ctx: &mut Ctx) {
    let (me, pos, entry) = (
        ctx.creature.guid,
        ctx.creature.position,
        unit_entry(&ctx.creature),
    );
    if entry == NPC_ENRAGED_EARTH_SPIRIT {
        cast(ctx, me, me, SPELL_SUMMON_ENRAGED_EARTH_SHARD, false);
    }
    with_state(me, |st| st.clear_events());
    let Some(&(_, soul, credit)) = SPIRIT_META.iter().find(|&&(sp, _, _)| sp == entry) else {
        return;
    };
    let spawn_pos = Position::new(pos.x, pos.y, pos.z + 1.0, 0.0);
    summon(ctx, soul, spawn_pos, 5_000, TST::TimedOrDeadDespawn);
    let from_actor = ctx.actor.as_ref().filter(|a| {
        a.is_creature
            && unit_entry(a) == ENTRY_TOTEM_OF_SPIRITS
            && dist_3d(pos, a.position) <= RADIUS_TOTEM_OF_SPIRITS
    });
    let (totem, owner) = if let Some(a) = from_actor {
        let og = a.owner_guid.unwrap_or(ObjectGuid::EMPTY);
        spirit_store_totem(me, a.guid, og, a.position);
        (a.guid, og)
    } else {
        with_state(me, |st| (st.guid_slots[0], st.guid_slots[1]))
    };
    if !totem.is_empty() {
        if owner.is_player() {
            ctx.push_action(Act::KillCredit {
                player: owner,
                creature_entry: credit,
            });
        }
        cast(ctx, me, totem, SPELL_SOUL_CAPTURED, false);
    }
}

fn spirit_just_engaged(ctx: &mut Ctx) {
    let (me, entry) = (ctx.creature.guid, unit_entry(&ctx.creature));
    with_state(me, |st| st.clear_events());
    if matches!(entry, NPC_ENRAGED_FIRE_SPIRIT | NPC_ENRAGED_EARTH_SPIRIT)
        && !ctx.creature.has_aura(SPELL_FEL_FIRE_AURA)
    {
        cast(ctx, me, me, SPELL_FEL_FIRE_AURA, false);
    }
    let sched = match entry {
        NPC_ENRAGED_WATER_SPIRIT => Some((EV_WATER, rng_range(0, 1_000))),
        NPC_ENRAGED_FIRE_SPIRIT => Some((EV_FIRE, rng_range(2_000, 10_000))),
        NPC_ENRAGED_EARTH_SPIRIT => Some((EV_EARTH, rng_range(3_000, 4_000))),
        NPC_ENRAGED_AIR_SPIRIT => Some((EV_AIR_CL, 10_000)),
        _ => None,
    };
    if let Some((ev, delay)) = sched {
        with_state(me, |st| st.schedule_event(ev, delay));
    }
}

/// C++ `npc_enraged_spirit` (`zone_shadowmoon_valley.cpp:1339-1487`).
pub(super) fn enraged_spirit(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.clear_events()),
        CH::JustEngagedWith => spirit_just_engaged(ctx),
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx
                .actor
                .as_ref()
                .filter(|u| u.is_creature && unit_entry(u) == ENTRY_TOTEM_OF_SPIRITS)
            {
                let d = dist_3d(ctx.creature.position, a.position);
                let og = a.owner_guid.unwrap_or(ObjectGuid::EMPTY);
                if d <= RADIUS_TOTEM_OF_SPIRITS {
                    spirit_store_totem(me, a.guid, og, a.position);
                } else {
                    let tg = a.guid;
                    with_state(me, |st| {
                        if st.guid_slots[0] == tg {
                            st.guid_slots[0] = ObjectGuid::EMPTY;
                            st.set_flag(FLAG_SPIRIT_TOTEM_POS, false);
                        }
                    });
                }
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            if ctx.data_id == 1 || g.entry() == ENTRY_TOTEM_OF_SPIRITS {
                if let Some(a) = ctx.actor.as_ref().filter(|a| a.guid == g) {
                    let og = a.owner_guid.unwrap_or(ObjectGuid::EMPTY);
                    spirit_store_totem(me, g, og, a.position);
                } else {
                    with_state(me, |st| st.guid_slots[0] = g);
                }
            } else if ctx.data_id == 2 {
                with_state(me, |st| st.guid_slots[1] = g);
            }
        }
        CH::UpdateAi => spirit_update_ai(ctx),
        CH::JustDied => spirit_just_died(ctx),
        CH::JustSummoned => {
            if let Some((s_guid, s_z)) = ctx
                .actor
                .as_ref()
                .filter(|s| SPIRIT_META.iter().any(|&(_, se, _)| se == unit_entry(s)))
                .map(|s| (s.guid, s.position.z))
            {
                let pos = with_state(me, |st| {
                    (!st.guid_slots[0].is_empty())
                        .then(|| read_pos(st, FLAG_SPIRIT_TOTEM_POS))
                        .flatten()
                });
                if let Some(tp) = pos {
                    set_faction(ctx, s_guid, FACTION_FRIENDLY);
                    move_point(ctx, s_guid, 0, Position::xyz(tp.x, tp.y, s_z));
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
