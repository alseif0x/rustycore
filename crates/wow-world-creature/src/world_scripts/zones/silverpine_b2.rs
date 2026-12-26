// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Silverpine Forest (`p255-silverpine-b`) non-spell `WorldScript` ports from
//! `TrinityCore` 3.4.3 `EasternKingdoms/zone_silverpine_forest.cpp` (part 2 of 4):
//! North Tide's Beachhead ettin/chicken (`2`) and The Skittering Dark (`3`).

use wow_constants::unit::{PowerType, UnitFlags};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range, world_script_rng_u32_like_cpp as rng_u32,
    world_script_roll_chance_like_cpp as roll_chance,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::silverpine_b1::{
    POINT_ID_FACING, POINT_MOTION_TYPE, REACT_ASSIST, REACT_PASSIVE, SCRIPT_NAMES_SILVERPINE_B,
    load_pos, p_cast, p_follow, p_move, p_note, p_react, p_sound, p_talk, p_uflags, pos_facing,
    reg_creatures, resolve_summoner, resolve_victim, store_pos, unit_entry,
};

// ---- North Tide's Beachhead: Forest Ettin & Mutant Bush Chicken (`:3410-3700`) ----
const QUEST_ITS_ONLY_POISONOUS_IF_YOU_INGEST_IT: u32 = 27_088;
const NPC_FOREST_ETTIN: u32 = 44_367;
const NPC_MUTANT_BUSH_CHICKEN: u32 = 44_935;
const SPELL_HAULING_TIMBER: u32 = 88_361;
const SPELL_BONK: u32 = 80_146;
const SPELL_LOG_SMASH: u32 = 88_421;
const SPELL_RIDE_REVERSE_CAST_ITS_POISONOUS: u32 = 83_904;
const SPELL_ETTIN_MOUTH: u32 = 83_907;
const SPELL_BUSH_EXPLOSION: u32 = 83_903;
const SPELL_RELEASE_BUSH_CHICKEN: u32 = 83_902;
const EVENT_LOG_SMASH: u32 = 1;
const EVENT_BONK: u32 = 2;
const EVENT_GRAB_BUSH_CHICKEN: u32 = 3;
const EVENT_AFTER_GRABBING_BUSH_CHICKEN: u32 = 4;
const EVENT_BUSH_CHICKEN_CHANGE_SITS: u32 = 5;
const EVENT_BUSH_CHICKEN_BLASTS: u32 = 6;
const EVENT_ETTIN_RESET: u32 = 7;
const ACTION_NOTICE_CHICKEN: i32 = 1;
const SEAT_ETTIN_ARM: i8 = 0;
const SEAT_ETTIN_MOUTH: i8 = 1;
const SOUND_CHICKEN_MOUNT_WOUND: u32 = 15_936;
const FLAG_ETTIN_GRABBING: u8 = 0;
const FLAG_ETTIN_PLAYER_QUEST: u8 = 1;
const FLAG_ETTIN_CHICKEN_POS: u8 = 2;
const EVENT_MOVE_TO_FOREST_ETTIN: u32 = 1;
const POINT_NEAR_FOREST_ETTIN: u32 = 1;
const FLAG_CHICKEN_ETTIN_POS: u8 = 0;

// ---- The Skittering Dark (`:3733-4050`) ----
const QUEST_LOST_IN_THE_DARKNESS: u32 = 27_093;
const SPELL_FREE_WEBBED_VICTIM: u32 = 83_927;
const SPELL_FREE_WEBBED_VICTIM_RANDOM: u32 = 83_919;
const NPC_ORC_SEA_DOG: u32 = 44_942;
const SPELL_SINISTER_STRIKE: u32 = 60_195;
const EVENT_WEBBED_ORC_CHECK_PLAYER: u32 = 1;
const EVENT_WEBBED_ORC_TALK: u32 = 2;
const EVENT_SINISTER_STRIKE: u32 = 3;
const TALK_WEBBED_ORC_FREED: u8 = 0;
const SPELL_SKITTERWEB: u32 = 83_827;
const SPELL_SUMMON_SPIDERLINGS: u32 = 87_084;
const SPELL_VENOM_SPLASH: u32 = 79_607;
const EVENT_MATRIARCH_AGGRO: u32 = 1;
const EVENT_RESET_POSITION: u32 = 4;
const EVENT_SUMMON_SPIDERLINGS: u32 = 5;
const EVENT_VENOM_SPLASH: u32 = 6;
const ANIMKIT_RESET: u32 = 0;
const ANIMKIT_MATRIARCH_INTERACT: u32 = 1;
const ANIMKIT_MATRIARCH_LURKING_ON_CEILING: u32 = 865;
const ANIMKIT_MATRIARCH_HANGING_BY_WEB: u32 = 866;
const FLAG_MATRIARCH_CEILING_POS: u8 = 0;

fn frand_range(min: f32, max: f32) -> f32 {
    let frac = (f64::from(rng_u32()) / f64::from(u32::MAX)) as f32;
    min + frac * (max - min)
}

fn forest_ettin_reset(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    with_state(me, |st| {
        st.clear_events();
        st.set_flag(FLAG_ETTIN_GRABBING, false);
        st.set_flag(FLAG_ETTIN_PLAYER_QUEST, false);
        st.set_flag(FLAG_ETTIN_CHICKEN_POS, false);
        st.guid_slots[0] = ObjectGuid::EMPTY;
        st.guid_slots[1] = ObjectGuid::EMPTY;
        st.guid_slots[2] = ObjectGuid::EMPTY;
    });
    p_note(&mut ctx.actions, "resume_movement", format!("target={me}"));
}

fn forest_ettin_notice_chicken(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let info = with_state(me, |st| {
        let cg = st.guid_slots[0];
        if cg.is_empty() {
            return None;
        }
        st.schedule_event(EVENT_GRAB_BUSH_CHICKEN, 1_250);
        Some((cg, load_pos(st, FLAG_ETTIN_CHICKEN_POS)))
    });
    let Some((cg, cached_pos)) = info else {
        return;
    };
    let target_pos = ctx
        .actor
        .as_ref()
        .filter(|a| a.guid == cg)
        .map(|a| a.position)
        .or(cached_pos);
    let a = &mut ctx.actions;
    p_note(a, "pause_movement", format!("target={me}"));
    if let Some(tp) = target_pos {
        p_move(a, me, POINT_ID_FACING, pos_facing(pos, tp));
    } else {
        p_note(a, "set_facing_to_object", format!("unit={me} target={cg}"));
    }
}

fn forest_ettin_exec_event(
    ctx: &mut Ctx,
    ev: u32,
    guids: (ObjectGuid, ObjectGuid, Option<ObjectGuid>),
    player_has_quest: bool,
) {
    let (chicken, player, combat_target) = guids;
    let me = ctx.creature.guid;
    match ev {
        EVENT_BONK => {
            if let Some(v) = combat_target {
                p_cast(&mut ctx.actions, me, v, SPELL_BONK, false);
            }
        }
        EVENT_LOG_SMASH => {
            if let Some(v) = combat_target {
                p_cast(&mut ctx.actions, me, v, SPELL_LOG_SMASH, false);
            }
        }
        EVENT_GRAB_BUSH_CHICKEN if !chicken.is_empty() => {
            p_cast(
                &mut ctx.actions,
                me,
                chicken,
                SPELL_RIDE_REVERSE_CAST_ITS_POISONOUS,
                true,
            );
        }
        EVENT_AFTER_GRABBING_BUSH_CHICKEN => {
            p_note(&mut ctx.actions, "resume_movement", format!("target={me}"));
        }
        EVENT_BUSH_CHICKEN_CHANGE_SITS if !chicken.is_empty() => {
            let a = &mut ctx.actions;
            p_cast(a, chicken, me, SPELL_ETTIN_MOUTH, true);
            if !player.is_empty() && player_has_quest {
                p_sound(a, chicken, SOUND_CHICKEN_MOUNT_WOUND, Some(player));
            }
        }
        EVENT_BUSH_CHICKEN_BLASTS if !chicken.is_empty() => {
            let a = &mut ctx.actions;
            p_cast(a, chicken, me, SPELL_BUSH_EXPLOSION, true);
            if !player.is_empty() {
                a.push(Act::StartAttack {
                    attacker: me,
                    victim: player,
                });
                with_state(me, |st| st.guid_slots[2] = player);
            }
        }
        EVENT_ETTIN_RESET => forest_ettin_reset(ctx),
        _ => {}
    }
}

fn forest_ettin_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, chicken, player, victim, cached_quest) = with_state(me, |st| {
        let evs = st.update_events(ctx.diff_ms);
        for &ev in &evs {
            match ev {
                EVENT_BONK => st.schedule_event(EVENT_BONK, rng_range(9_000, 11_000)),
                EVENT_LOG_SMASH => st.schedule_event(EVENT_LOG_SMASH, rng_range(15_000, 16_000)),
                EVENT_GRAB_BUSH_CHICKEN if !st.guid_slots[0].is_empty() => {
                    st.set_flag(FLAG_ETTIN_GRABBING, true);
                    st.schedule_event(EVENT_ETTIN_RESET, 25_000);
                }
                EVENT_AFTER_GRABBING_BUSH_CHICKEN => {
                    st.schedule_event(EVENT_BUSH_CHICKEN_CHANGE_SITS, 2_000);
                }
                _ => {}
            }
        }
        (
            evs,
            st.guid_slots[0],
            st.guid_slots[1],
            st.guid_slots[2],
            st.has_flag(FLAG_ETTIN_PLAYER_QUEST),
        )
    });
    let player_has_quest = ctx
        .actor
        .as_ref()
        .filter(|a| a.guid == player)
        .map_or(cached_quest, |p| {
            p.is_player && p.has_active_quest(QUEST_ITS_ONLY_POISONOUS_IF_YOU_INGEST_IT)
        });
    let combat_target = resolve_victim(ctx, victim, (!chicken.is_empty()).then_some(chicken));
    for ev in due {
        forest_ettin_exec_event(ctx, ev, (chicken, player, combat_target), player_has_quest);
    }
}

/// C++ `npc_silverpine_forest_ettin` (`zone_silverpine_forest.cpp:3439-3613`).
fn forest_ettin_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => p_cast(&mut ctx.actions, me, me, SPELL_HAULING_TIMBER, false),
        CH::Reset => forest_ettin_reset(ctx),
        CH::SpellHit if ctx.spell_id == SPELL_RELEASE_BUSH_CHICKEN => {
            if let Some(c) = ctx.actor.as_ref() {
                let (cg, has_q) = (
                    c.guid,
                    c.is_player && c.has_active_quest(QUEST_ITS_ONLY_POISONOUS_IF_YOU_INGEST_IT),
                );
                with_state(me, |st| {
                    st.guid_slots[1] = cg;
                    st.set_flag(FLAG_ETTIN_PLAYER_QUEST, has_q);
                });
            }
        }
        CH::SetGuidData if ctx.data_id == NPC_MUTANT_BUSH_CHICKEN => {
            let g = ctx.data_guid;
            let cpos = ctx
                .actor
                .as_ref()
                .filter(|a| a.guid == g)
                .map(|a| a.position);
            with_state(me, |st| {
                st.guid_slots[0] = g;
                if let Some(p) = cpos {
                    store_pos(st, p, FLAG_ETTIN_CHICKEN_POS);
                }
            });
        }
        CH::PassengerBoarded if ctx.apply => {
            let seat = ctx.seat_id;
            with_state(me, |st| {
                if !st.has_flag(FLAG_ETTIN_GRABBING) {
                    return;
                }
                if seat == SEAT_ETTIN_ARM {
                    st.schedule_event(EVENT_AFTER_GRABBING_BUSH_CHICKEN, 2_000);
                } else if seat == SEAT_ETTIN_MOUTH {
                    st.schedule_event(EVENT_BUSH_CHICKEN_BLASTS, 2_000);
                }
            });
        }
        CH::DoAction if ctx.action_id == ACTION_NOTICE_CHICKEN => forest_ettin_notice_chicken(ctx),
        CH::DamageTaken if ctx.spell_id == SPELL_BUSH_EXPLOSION => ctx.damage = 0,
        CH::JustEngagedWith => {
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.guid_slots[2] = v;
                st.schedule_event(EVENT_BONK, 2_000);
                st.schedule_event(EVENT_LOG_SMASH, 8_000);
            });
        }
        CH::UpdateAi => forest_ettin_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn chicken_target_ettin(ctx: &mut Ctx, ettin_guid: ObjectGuid, ettin_pos: Option<Position>) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    with_state(me, |st| {
        st.guid_slots[1] = ettin_guid;
        if let Some(ep) = ettin_pos {
            store_pos(st, ep, FLAG_CHICKEN_ETTIN_POS);
        }
        st.schedule_event(EVENT_MOVE_TO_FOREST_ETTIN, 1_000);
    });
    if let Some(ep) = ettin_pos {
        p_move(&mut ctx.actions, me, POINT_ID_FACING, pos_facing(pos, ep));
    } else {
        p_note(
            &mut ctx.actions,
            "set_facing_to_object",
            format!("unit={me} target={ettin_guid}"),
        );
    }
}

fn mutant_bush_chicken_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        let left_world = ctx
            .actor
            .as_ref()
            .is_some_and(|a| a.guid == summoner && a.map_id != ctx.creature.map_id);
        if left_world {
            return Some((true, ObjectGuid::EMPTY, None, Vec::new()));
        }
        let due = st.update_events(ctx.diff_ms);
        Some((
            false,
            st.guid_slots[1],
            load_pos(st, FLAG_CHICKEN_ETTIN_POS),
            due,
        ))
    });
    let Some((despawn, ettin_guid, cached_pos, due)) = step else {
        return;
    };
    if despawn {
        ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
        let _ = cleanup_state(me);
        return;
    }
    for ev in due {
        if ev == EVENT_MOVE_TO_FOREST_ETTIN && !ettin_guid.is_empty() {
            let dst = ctx
                .actor
                .as_ref()
                .filter(|a| a.guid == ettin_guid)
                .map(|a| a.position)
                .or(cached_pos)
                .unwrap_or(ctx.creature.position);
            p_move(&mut ctx.actions, me, POINT_NEAR_FOREST_ETTIN, dst);
        }
    }
}

/// C++ `npc_silverpine_mutant_bush_chicken` (`zone_silverpine_forest.cpp:3625-3700`).
fn mutant_bush_chicken_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => p_uflags(
            &mut ctx.actions,
            me,
            UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC,
            true,
        ),
        CH::IsSummonedBy => {
            let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
                return;
            };
            let (pg, has_q) = (
                p.guid,
                p.has_active_quest(QUEST_ITS_ONLY_POISONOUS_IF_YOU_INGEST_IT),
            );
            with_state(me, |st| st.guid_slots[0] = pg);
            if has_q {
                p_sound(&mut ctx.actions, me, SOUND_CHICKEN_MOUNT_WOUND, Some(pg));
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let eg = ctx.data_guid;
            let ep = ctx
                .actor
                .as_ref()
                .filter(|a| a.guid == eg)
                .map(|a| a.position);
            chicken_target_ettin(ctx, eg, ep);
        }
        CH::DoAction if ctx.action_id == ACTION_NOTICE_CHICKEN => {
            if let Some(e) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_creature && unit_entry(a) == NPC_FOREST_ETTIN)
            {
                let (eg, ep) = (e.guid, e.position);
                chicken_target_ettin(ctx, eg, Some(ep));
            }
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE
                && ctx.movement_point_id == POINT_NEAR_FOREST_ETTIN =>
        {
            let eg = with_state(me, |st| st.guid_slots[1]);
            if !eg.is_empty() {
                ctx.push_action(Act::DoAction {
                    target: eg,
                    action_id: ACTION_NOTICE_CHICKEN,
                });
            }
        }
        CH::UpdateAi => mutant_bush_chicken_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_silverpine_webbed_victim` (`zone_silverpine_forest.cpp:3740-3757`).
fn webbed_victim_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => p_react(&mut ctx.actions, me, REACT_PASSIVE),
        CH::JustDied => {
            let Some(p) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.has_active_quest(QUEST_LOST_IN_THE_DARKNESS))
            else {
                return;
            };
            let pg = p.guid;
            let spell = if roll_chance(50) {
                SPELL_FREE_WEBBED_VICTIM
            } else {
                SPELL_FREE_WEBBED_VICTIM_RANDOM
            };
            p_cast(&mut ctx.actions, pg, me, spell, true);
        }
        _ => {}
    }
}

fn orc_sea_dog_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let step = with_state(me, |st| {
        let summoner = resolve_summoner(ctx, st.guid_slots[0])?;
        let gone = ctx.actor.as_ref().is_some_and(|a| {
            a.guid == summoner && (!a.is_alive || a.map_id != ctx.creature.map_id)
        });
        if gone {
            return Some((true, summoner, ObjectGuid::EMPTY, Vec::new()));
        }
        let due = st.update_events(ctx.diff_ms);
        for &ev in &due {
            if ev == EVENT_SINISTER_STRIKE {
                st.schedule_event(EVENT_SINISTER_STRIKE, rng_range(6_000, 8_000));
            }
        }
        Some((false, summoner, st.guid_slots[1], due))
    });
    let Some((despawn, summoner, cached_v, due)) = step else {
        return;
    };
    if despawn {
        ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
        let _ = cleanup_state(me);
        return;
    }
    let victim = resolve_victim(ctx, cached_v, Some(summoner));
    for ev in due {
        if ev == EVENT_WEBBED_ORC_TALK {
            p_talk(&mut ctx.actions, me, TALK_WEBBED_ORC_FREED, Some(summoner));
        } else if ev == EVENT_SINISTER_STRIKE
            && let Some(v) = victim
        {
            p_cast(&mut ctx.actions, me, v, SPELL_SINISTER_STRIKE, false);
        }
    }
}

/// C++ `npc_silverpine_orc_sea_dog` (`zone_silverpine_forest.cpp:3835-3913`).
fn orc_sea_dog_ai(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            let a = &mut ctx.actions;
            p_note(
                a,
                "set_power",
                format!(
                    "target={me} type={} max=100 value=100",
                    PowerType::Energy as i8
                ),
            );
            p_react(a, me, REACT_ASSIST);
        }
        CH::IsSummonedBy => {
            let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
                return;
            };
            let pg = p.guid;
            with_state(me, |st| {
                st.guid_slots[0] = pg;
                st.schedule_event(EVENT_WEBBED_ORC_CHECK_PLAYER, 1_000);
                st.schedule_event(EVENT_WEBBED_ORC_TALK, 1_500);
            });
            let angle = frand_range(1.57, 4.71);
            let a = &mut ctx.actions;
            a.push(Act::KillCredit {
                player: pg,
                creature_entry: NPC_ORC_SEA_DOG,
            });
            p_follow(a, me, pg, 5.0, angle);
        }
        CH::Reset => with_state(me, |st| {
            st.cancel_event(EVENT_SINISTER_STRIKE);
            st.guid_slots[1] = ObjectGuid::EMPTY;
        }),
        CH::JustEngagedWith => {
            let v = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.guid_slots[1] = v;
                st.schedule_event(EVENT_SINISTER_STRIKE, rng_range(2_000, 4_000));
            });
        }
        CH::UpdateAi => orc_sea_dog_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn matriarch_update(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let (due, attacker) = with_state(me, |st| {
        let evs = st.update_events(ctx.diff_ms);
        let atk = st.guid_slots[0];
        for &ev in &evs {
            match ev {
                EVENT_MATRIARCH_AGGRO => st.schedule_event(EVENT_MATRIARCH_AGGRO + 1, 1_000),
                x if x == EVENT_MATRIARCH_AGGRO + 1 => {
                    st.schedule_event(EVENT_MATRIARCH_AGGRO + 2, 1_500);
                }
                x if x == EVENT_MATRIARCH_AGGRO + 2 && !atk.is_empty() => {
                    st.schedule_event(EVENT_SUMMON_SPIDERLINGS, 5_000);
                    st.schedule_event(EVENT_VENOM_SPLASH, rng_range(9_000, 14_000));
                }
                EVENT_VENOM_SPLASH => {
                    st.schedule_event(EVENT_VENOM_SPLASH, rng_range(15_000, 18_000));
                }
                _ => {}
            }
        }
        (evs, atk)
    });
    let victim = resolve_victim(ctx, attacker, None);
    let a = &mut ctx.actions;
    for ev in due {
        match ev {
            EVENT_MATRIARCH_AGGRO => {
                p_note(
                    a,
                    "set_disable_gravity",
                    format!("target={me} disabled=false"),
                );
                p_note(a, "set_hover", format!("target={me} enabled=false"));
                p_note(a, "move_fall", format!("target={me}"));
            }
            x if x == EVENT_MATRIARCH_AGGRO + 1 => {
                p_note(
                    a,
                    "play_one_shot_anim_kit",
                    format!("target={me} kit={ANIMKIT_MATRIARCH_INTERACT}"),
                );
                p_note(a, "cast_stop", format!("target={me}"));
                p_note(
                    a,
                    "set_home_position",
                    format!("{me} {:.3} {:.3} {:.3}", pos.x, pos.y, pos.z),
                );
            }
            x if x == EVENT_MATRIARCH_AGGRO + 2 && !attacker.is_empty() => {
                a.push(Act::StartAttack {
                    attacker: me,
                    victim: attacker,
                });
            }
            EVENT_RESET_POSITION => {
                p_move(
                    a,
                    me,
                    POINT_ID_FACING,
                    Position::new(pos.x, pos.y, pos.z, 0.820_305),
                );
                p_note(
                    a,
                    "set_home_position",
                    format!("{me} {:.3} {:.3} {:.3}", pos.x, pos.y, pos.z),
                );
                p_note(
                    a,
                    "set_ai_anim_kit",
                    format!("target={me} kit={ANIMKIT_MATRIARCH_LURKING_ON_CEILING}"),
                );
            }
            EVENT_SUMMON_SPIDERLINGS => p_cast(a, me, me, SPELL_SUMMON_SPIDERLINGS, false),
            EVENT_VENOM_SPLASH => {
                if let Some(v) = victim {
                    p_cast(a, me, v, SPELL_VENOM_SPLASH, false);
                }
            }
            _ => {}
        }
    }
}

/// C++ `npc_silverpine_skitterweb_matriarch` (`zone_silverpine_forest.cpp:3934-4050`).
fn skitterweb_matriarch_ai(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::JustAppeared => {
            with_state(me, |st| store_pos(st, pos, FLAG_MATRIARCH_CEILING_POS));
            let a = &mut ctx.actions;
            p_note(
                a,
                "set_disable_gravity",
                format!("target={me} disabled=true"),
            );
            p_note(a, "set_hover", format!("target={me} enabled=true"));
            p_note(
                a,
                "set_ai_anim_kit",
                format!("target={me} kit={ANIMKIT_MATRIARCH_LURKING_ON_CEILING}"),
            );
            p_cast(a, me, me, SPELL_SKITTERWEB, true);
        }
        CH::Reset => with_state(me, EntityState::clear_events),
        CH::JustReachedHome => {
            let ceiling = with_state(me, |st| {
                st.schedule_event(EVENT_RESET_POSITION, 1_500);
                load_pos(st, FLAG_MATRIARCH_CEILING_POS)
            })
            .unwrap_or(pos);
            let a = &mut ctx.actions;
            p_note(
                a,
                "set_disable_gravity",
                format!("target={me} disabled=true"),
            );
            p_note(a, "set_hover", format!("target={me} enabled=true"));
            p_cast(a, me, me, SPELL_SKITTERWEB, true);
            p_note(
                a,
                "set_ai_anim_kit",
                format!("target={me} kit={ANIMKIT_MATRIARCH_HANGING_BY_WEB}"),
            );
            p_move(a, me, 0, ceiling);
            p_note(
                a,
                "move_jump",
                format!("target={me} speed_xy=8.0 speed_z=8.0"),
            );
        }
        CH::JustSummoned => {
            let Some(s) = ctx.actor.as_ref() else {
                return;
            };
            let sg = s.guid;
            let victim = with_state(me, |st| st.guid_slots[0]);
            let v = if victim.is_empty() {
                ctx.data_guid
            } else {
                victim
            };
            if !v.is_empty() {
                ctx.push_action(Act::StartAttack {
                    attacker: sg,
                    victim: v,
                });
            }
        }
        CH::JustEngagedWith => {
            let attacker = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.guid_slots[0] = attacker;
                st.schedule_event(EVENT_MATRIARCH_AGGRO, 3_500);
            });
            let a = &mut ctx.actions;
            a.push(Act::CombatStop { target: me });
            p_note(
                a,
                "set_ai_anim_kit",
                format!("target={me} kit={ANIMKIT_RESET}"),
            );
            p_note(
                a,
                "play_one_shot_anim_kit",
                format!("target={me} kit={ANIMKIT_MATRIARCH_HANGING_BY_WEB}"),
            );
        }
        CH::UpdateAi => matriarch_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Beachhead ettin/chicken (`2`) and The Skittering Dark (`3`) scripts.
pub(super) fn register_beachhead_and_skittering(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DamageTaken as Dt, DoAction as Da, IsSummonedBy as Is,
        JustAppeared as Ja, JustDied as Jd, JustEngagedWith as Je, JustReachedHome as Jrh,
        JustSummoned as Js, MovementInform as Mi, PassengerBoarded as Pb, Reset as Rs,
        SetGuidData as Sg, SpellHit as Sh, UpdateAi as Ua,
    };
    let n = SCRIPT_NAMES_SILVERPINE_B;
    reg_creatures(
        reg,
        &[
            (
                n[4],
                &[Ja, Rs, Sh, Sg, Pb, Da, Dt, Je, Ua, Cr],
                forest_ettin_ai,
            ),
            (n[5], &[Ja, Is, Sg, Da, Mi, Ua, Cr], mutant_bush_chicken_ai),
            (n[6], &[Ja, Jd], webbed_victim_ai),
            (n[7], &[Ja, Is, Rs, Je, Ua, Cr], orc_sea_dog_ai),
            (
                n[8],
                &[Ja, Rs, Jrh, Js, Je, Ua, Cr],
                skitterweb_matriarch_ai,
            ),
        ],
    );
}
