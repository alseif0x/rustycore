// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest (`p255-silverpine-b`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 `EasternKingdoms/zone_silverpine_forest.cpp` (part 1 of 4):
//! Forsaken Rear Guard sea dogs (`2`) and North Tide's Beachhead pup/crate (`2`),
//! plus shared helpers, `SCRIPT_NAMES_SILVERPINE_B` (`18`), and
//! `register_silverpine_b`.

use std::f32::consts::FRAC_PI_2;

use wow_constants::unit::{NPCFlags1, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    WorldScriptUnitSnapLikeCpp as Snap,
};

/// Exact set of all `18` Shard B non-spell `ScriptName`s in
/// `EasternKingdoms/zone_silverpine_forest.cpp` in `AddSC_silverpine_forest`
/// registration order (`17` creatures + `1` areatrigger).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_SILVERPINE_B: &[&str] = &[
    "npc_silverpine_orc_sea_dog_sick",
    "npc_silverpine_orc_sea_dog_not_sick",
    "npc_silverpine_orc_sea_pup",
    "npc_silverpine_orc_crate",
    "npc_silverpine_forest_ettin",
    "npc_silverpine_mutant_bush_chicken",
    "npc_silverpine_webbed_victim",
    "npc_silverpine_orc_sea_dog",
    "npc_silverpine_skitterweb_matriarch",
    "npc_silverpine_agatha_fenris_isle",
    "npc_silverpine_hillsbrad_refugee",
    "npc_silverpine_forsaken_trooper_fenris_isle",
    "npc_silverpine_worgen_sentry",
    "at_silverpine_no_escape",
    "npc_silverpine_fenris_keep_stalker",
    "npc_silverpine_fenris_keep_camera",
    "npc_silverpine_crowley_bloodfang_fenris_keep",
    "npc_silverpine_generic_actor_fenris_keep",
];

pub(super) const POINT_MOTION_TYPE: u32 = 8;
pub(super) const POINT_ID_FACING: u32 = u32::MAX;
pub(super) const REACT_PASSIVE: u8 = 0;
pub(super) const REACT_ASSIST: u8 = 3;

pub(super) const NPC_AGATHA_FENRIS: u32 = 44_951;
pub(super) const SPELL_GENERAL_TRIGGER_84107: u32 = 84_107;
pub(super) const SPELL_GENERAL_TRIGGER_84079: u32 = 84_079;

// ---- Forsaken Rear Guard: Orc Sea Dogs (`:3079-3179`) ----
const SPELL_DRINK_TANKARD: u32 = 42_871;
const SPELL_COSMETIC_SLEEP: u32 = 84_186;
const SPELL_COSMETIC_FEELING_SICK: u32 = 83_832;
const SPELL_COSMETIC_NOT_FEELING_SICK: u32 = 83_829;
const SPELL_SICK: u32 = 83_885;
const EVENT_SEA_DOG_DRINK: u32 = 1;
const EVENT_SEA_DOG_ROAM: u32 = 2;
const EVENT_SEA_DOG_VOMIT: u32 = 3;

// ---- North Tide's Beachhead: Orc Sea Pup & Orc Crate (`:3202-3379`) ----
const QUEST_STEEL_THUNDER: u32 = 27_069;
const NPC_ORC_SEA_PUP: u32 = 44_914;
const NPC_ORC_CRATE: u32 = 44_915;
const SPELL_SEA_PUP_TRIGGER: u32 = 83_865;
const SPELL_SUMMON_ORC_CRATE: u32 = 83_835;
const SPELL_EJECT_ALL_PASSENGERS: u32 = 68_576;
const SPELL_DESPAWN_ALL_SUMMONS_STEEL_THUNDER: u32 = 83_840;
const EVENT_ORC_PUP_JUST_SUMMONED: u32 = 1;
const EVENT_ORC_PUP_REMOVE_PROTECTION: u32 = 2;
const EVENT_ORC_PUP_TALK: u32 = 3;
const EVENT_ORC_PUP_DELIVER_CRATES: u32 = 4;
const TALK_ORC_PUP_SUMMONED: u8 = 0;
const TALK_ORC_PUP_DELIVER_CRATES: u8 = 6;
const TALK_ORC_PUP_WORN_OFF: u8 = 7;
const FLAG_PUP_PROTECTION_REMOVED: u8 = 0;

pub(super) fn unit_entry(snap: &Snap) -> u32 {
    if snap.entry == 0 {
        snap.guid.entry()
    } else {
        snap.entry
    }
}

pub(super) fn resolve_summoner(ctx: &Ctx, cached: ObjectGuid) -> Option<ObjectGuid> {
    (!cached.is_empty())
        .then_some(cached)
        .or_else(|| ctx.creature.owner_guid.filter(|g| !g.is_empty()))
}

pub(super) fn resolve_victim(
    ctx: &Ctx,
    cached: ObjectGuid,
    exclude: Option<ObjectGuid>,
) -> Option<ObjectGuid> {
    ctx.actor
        .as_ref()
        .map(|a| a.guid)
        .filter(|g| !g.is_empty() && exclude != Some(*g))
        .or_else(|| (!cached.is_empty()).then_some(cached))
}

pub(super) fn near_actor(ctx: &Ctx, max_dist: f32, pred: impl Fn(&Snap) -> bool) -> Option<&Snap> {
    let origin = ctx.creature.position;
    ctx.actor
        .as_ref()
        .filter(|a| pred(a) && dist_3d(origin, a.position) <= max_dist)
}

pub(super) fn pos_facing(from: Position, toward: Position) -> Position {
    Position::new(from.x, from.y, from.z, from.angle_to(&toward))
}

pub(super) fn store_pos(st: &mut EntityState, pos: Position, flag: u8) {
    st.f32_slots = [pos.x, pos.y, pos.z, pos.orientation];
    st.set_flag(flag, true);
}

pub(super) fn load_pos(st: &EntityState, flag: u8) -> Option<Position> {
    let f = st.f32_slots;
    st.has_flag(flag)
        .then(|| Position::new(f[0], f[1], f[2], f[3]))
}

pub(super) fn update_events_when_in_combat(
    st: &mut EntityState,
    diff_ms: u32,
    in_combat: bool,
) -> Vec<u32> {
    if in_combat {
        return st.update_events(diff_ms);
    }
    for (_, rem) in &mut st.events {
        *rem = rem.saturating_sub(diff_ms);
    }
    Vec::new()
}

pub(super) fn p_cast(
    a: &mut Vec<Act>,
    caster: ObjectGuid,
    target: ObjectGuid,
    sp: u32,
    trig: bool,
) {
    a.push(Act::cast_spell(caster, target, sp, trig));
}

pub(super) fn p_talk(
    a: &mut Vec<Act>,
    speaker: ObjectGuid,
    text_id: u8,
    target: Option<ObjectGuid>,
) {
    a.push(Act::Talk {
        speaker,
        text_id,
        target,
    });
}

pub(super) fn p_move(a: &mut Vec<Act>, target: ObjectGuid, point_id: u32, destination: Position) {
    a.push(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}

pub(super) fn p_follow(
    a: &mut Vec<Act>,
    target: ObjectGuid,
    follow_target: ObjectGuid,
    dist: f32,
    angle: f32,
) {
    a.push(Act::MoveFollow {
        target,
        follow_target,
        distance: dist,
        angle,
    });
}

pub(super) fn p_react(a: &mut Vec<Act>, target: ObjectGuid, react_state: u8) {
    a.push(Act::SetReactState {
        target,
        react_state,
    });
}

pub(super) fn p_uflags(a: &mut Vec<Act>, target: ObjectGuid, flags: UnitFlags, add: bool) {
    let bits = flags.bits();
    a.push(if add {
        Act::SetUnitFlags {
            target,
            flags: bits,
        }
    } else {
        Act::RemoveUnitFlags {
            target,
            flags: bits,
        }
    });
}

pub(super) fn p_note(a: &mut Vec<Act>, tag: &'static str, detail: String) {
    a.push(Act::CustomNote { tag, detail });
}

pub(super) fn p_sound(
    a: &mut Vec<Act>,
    source: ObjectGuid,
    sound_id: u32,
    target_player: Option<ObjectGuid>,
) {
    a.push(Act::PlaySound {
        source,
        sound_id,
        target_player,
    });
}

pub(super) fn reg_creatures(
    reg: &mut WorldScriptRegistryLikeCpp,
    list: &[(&'static str, &[CH], fn(&mut Ctx, CH))],
) {
    for &(name, hooks, func) in list {
        reg.register_creature_script(name, CreatureScriptHandlerLikeCpp::new(hooks, func));
    }
}

/// C++ `npc_silverpine_orc_sea_dog_sick` (`zone_silverpine_forest.cpp:3148-3179`).
fn orc_sea_dog_sick_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            p_cast(&mut ctx.actions, me, me, SPELL_COSMETIC_FEELING_SICK, false);
            with_state(me, |st| {
                st.clear_events();
                st.schedule_event(EVENT_SEA_DOG_VOMIT, rng_range(5_000, 20_000));
            });
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| {
                let evs = st.update_events(ctx.diff_ms);
                for &ev in &evs {
                    if ev == EVENT_SEA_DOG_VOMIT {
                        st.schedule_event(EVENT_SEA_DOG_VOMIT, rng_range(25_000, 50_000));
                    }
                }
                evs
            });
            for ev in due {
                if ev == EVENT_SEA_DOG_VOMIT {
                    p_cast(&mut ctx.actions, me, me, SPELL_SICK, false);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_orc_sea_dog_not_sick` (`zone_silverpine_forest.cpp:3098-3146`).
fn orc_sea_dog_not_sick_ai(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::JustAppeared => {
            let roll = rng_range(1, 4);
            with_state(me, |st| {
                st.clear_events();
                match roll {
                    1 | 2 => st.schedule_event(EVENT_SEA_DOG_DRINK, rng_range(1_000, 2_000)),
                    4 => st.schedule_event(EVENT_SEA_DOG_ROAM, rng_range(1_000, 5_000)),
                    _ => {}
                }
            });
            let spell = match roll {
                1 | 2 => SPELL_COSMETIC_NOT_FEELING_SICK,
                3 => SPELL_COSMETIC_SLEEP,
                _ => SPELL_COSMETIC_FEELING_SICK,
            };
            p_cast(&mut ctx.actions, me, me, spell, false);
        }
        CH::UpdateAi => {
            let due = with_state(me, |st| {
                let evs = st.update_events(ctx.diff_ms);
                for &ev in &evs {
                    if ev == EVENT_SEA_DOG_DRINK {
                        st.schedule_event(EVENT_SEA_DOG_DRINK, rng_range(6_000, 20_000));
                    }
                }
                evs
            });
            for ev in due {
                match ev {
                    EVENT_SEA_DOG_DRINK => {
                        p_cast(&mut ctx.actions, me, me, SPELL_DRINK_TANKARD, false);
                    }
                    EVENT_SEA_DOG_ROAM => p_note(
                        &mut ctx.actions,
                        "move_circle_path",
                        format!(
                            "target={me} center=({:.3},{:.3},{:.3}) radius=1.5 clockwise=true steps=4",
                            pos.x, pos.y, pos.z
                        ),
                    ),
                    _ => {}
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn orc_sea_pup_passenger_boarded(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some(p) = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_creature && unit_entry(a) == NPC_ORC_CRATE)
    else {
        return;
    };
    let (crate_guid, seat_id, apply) = (p.guid, ctx.seat_id, ctx.apply);
    let res = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        if apply {
            st.u32_slots[0] = st.u32_slots[0].saturating_add(1);
            Some((summoner, st.has_flag(FLAG_PUP_PROTECTION_REMOVED)))
        } else {
            st.u32_slots[0] = st.u32_slots[0].saturating_sub(1);
            Some((summoner, false))
        }
    });
    let Some((summoner, talk_ok)) = res else {
        return;
    };
    if apply {
        if talk_ok && let Ok(seat_u8) = u8::try_from(seat_id) {
            p_talk(
                &mut ctx.actions,
                me,
                seat_u8.saturating_add(1),
                Some(summoner),
            );
        }
    } else {
        ctx.push_action(Act::DespawnTarget {
            target: crate_guid,
            delay_ms: 3_000,
        });
    }
}

fn orc_sea_pup_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        let due = st.update_events(ctx.diff_ms);
        let in_use = st.u32_slots[0] > 0;
        for &ev in &due {
            if ev == EVENT_ORC_PUP_TALK {
                st.schedule_event(EVENT_ORC_PUP_TALK, rng_range(30_000, 75_000));
            } else if ev == EVENT_ORC_PUP_REMOVE_PROTECTION {
                st.set_flag(FLAG_PUP_PROTECTION_REMOVED, true);
            }
        }
        Some((summoner, in_use, due))
    });
    let Some((summoner, in_use, due)) = step else {
        return;
    };
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            EVENT_ORC_PUP_JUST_SUMMONED => p_talk(a, me, TALK_ORC_PUP_SUMMONED, Some(summoner)),
            EVENT_ORC_PUP_TALK if in_use => p_talk(a, me, TALK_ORC_PUP_WORN_OFF, Some(summoner)),
            EVENT_ORC_PUP_DELIVER_CRATES => {
                p_cast(a, me, me, SPELL_EJECT_ALL_PASSENGERS, false);
                a.push(Act::SetNpcFlags {
                    target: me,
                    flags: NPCFlags1::NONE.bits(),
                });
                a.push(Act::SetStandState {
                    target: me,
                    stand_state: UnitStandStateType::Dead as u8,
                });
            }
            _ => {}
        }
    }
}

/// C++ `npc_silverpine_orc_sea_pup` (`zone_silverpine_forest.cpp:3222-3358`).
fn orc_sea_pup_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => p_react(&mut ctx.actions, me, REACT_PASSIVE),
        CH::IsSummonedBy => {
            let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
                return;
            };
            let (pg, has_quest) = (p.guid, p.has_active_quest(QUEST_STEEL_THUNDER));
            let crate_count = ctx.data_value;
            with_state(me, |st| {
                st.clear_events();
                st.guid_slots[0] = pg;
                st.u32_slots[0] = 0;
                st.set_flag(FLAG_PUP_PROTECTION_REMOVED, false);
                if has_quest {
                    st.schedule_event(EVENT_ORC_PUP_JUST_SUMMONED, 1_000);
                    st.schedule_event(EVENT_ORC_PUP_REMOVE_PROTECTION, 1_500);
                    st.schedule_event(EVENT_ORC_PUP_TALK, 5_000);
                }
            });
            let a = &mut ctx.actions;
            a.push(Act::SetNpcFlags {
                target: me,
                flags: NPCFlags1::NONE.bits(),
            });
            p_follow(a, me, pg, 2.0, FRAC_PI_2);
            if has_quest {
                for _ in 0..crate_count {
                    p_cast(a, me, me, SPELL_SUMMON_ORC_CRATE, false);
                }
            }
        }
        CH::PassengerBoarded => orc_sea_pup_passenger_boarded(ctx),
        CH::SpellHit => {
            let sid = ctx.spell_id;
            let summoner = with_state(me, |st| {
                let s = resolve_summoner(ctx, st.guid_slots[0])?;
                if sid == SPELL_SEA_PUP_TRIGGER {
                    st.cancel_event(EVENT_ORC_PUP_TALK);
                } else if sid == SPELL_DESPAWN_ALL_SUMMONS_STEEL_THUNDER {
                    st.schedule_event(EVENT_ORC_PUP_DELIVER_CRATES, 1_250);
                }
                Some(s)
            });
            if let Some(s) = summoner
                && sid == SPELL_SEA_PUP_TRIGGER
            {
                let a = &mut ctx.actions;
                p_talk(a, me, TALK_ORC_PUP_DELIVER_CRATES, Some(s));
                p_cast(a, s, s, SPELL_DESPAWN_ALL_SUMMONS_STEEL_THUNDER, true);
            }
        }
        CH::UpdateAi => orc_sea_pup_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_orc_crate` (`zone_silverpine_forest.cpp:3366-3379`).
fn orc_crate_ai(ctx: &mut Ctx, hook: CH) {
    if hook != CH::IsSummonedBy {
        return;
    }
    let Some(summoner) = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_creature && unit_entry(a) == NPC_ORC_SEA_PUP)
    else {
        return;
    };
    let (me, pup) = (ctx.creature.guid, summoner.guid);
    let a = &mut ctx.actions;
    p_uflags(a, me, UnitFlags::UNINTERACTIBLE, true);
    p_note(a, "enter_vehicle", format!("passenger={me} vehicle={pup}"));
}

/// Register all `18` Silverpine Forest Shard B non-spell world scripts into `reg`.
pub(crate) fn register_silverpine_b(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, IsSummonedBy as Is, JustAppeared as Ja, PassengerBoarded as Pb,
        SpellHit as Sh, UpdateAi as Ua,
    };
    let n = SCRIPT_NAMES_SILVERPINE_B;
    reg_creatures(
        reg,
        &[
            (n[0], &[Ja, Ua, Cr], orc_sea_dog_sick_ai),
            (n[1], &[Ja, Ua, Cr], orc_sea_dog_not_sick_ai),
            (n[2], &[Ja, Is, Pb, Sh, Ua, Cr], orc_sea_pup_ai),
            (n[3], &[Is], orc_crate_ai),
        ],
    );
    super::silverpine_b2::register_beachhead_and_skittering(reg);
    super::silverpine_b3::register_fenris_isle_creatures(reg);
    super::silverpine_b4::register_fenris_keep_scene(reg);
}
