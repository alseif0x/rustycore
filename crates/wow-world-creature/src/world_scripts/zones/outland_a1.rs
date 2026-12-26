// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Outland Zone World Script ports (Shard A) from `TrinityCore` 3.4.3
//! across `zone_blades_edge_mountains.cpp`, `zone_hellfire_peninsula.cpp`
//! (`outland_a2.rs`), and `zone_nagrand.cpp` (`outland_a3.rs`).

use std::sync::{LazyLock, Mutex};

use wow_constants::object::TempSummonType as Tst;
use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_2d_like_cpp as dist_2d,
    distance_3d_like_cpp as dist_3d, with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptCtxLikeCpp as GoCtx,
    GameObjectScriptHandlerLikeCpp,
};

/// Exact set of all `16` non-spell `ScriptName`s across
/// `zone_blades_edge_mountains.cpp`, `zone_hellfire_peninsula.cpp`, and
/// `zone_nagrand.cpp` in exact `TrinityCore` 3.4.3 registration order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_OUTLAND_A: &[&str] = &[
    "npc_nether_drake",
    "go_legion_obelisk",
    "npc_simon_bunny",
    "go_simon_cluster",
    "go_apexis_relic",
    "npc_oscillating_frequency_scanner_master_bunny",
    "npc_colonel_jules",
    "npc_barada",
    "npc_magister_aledis",
    "npc_watch_commander_leonus",
    "npc_infernal_rain_hellfire",
    "npc_fear_controller",
    "npc_maghar_captive",
    "npc_kurenai_captive",
    "npc_nagrand_banner",
    "conditition_nagrand_banner",
];

pub(super) const POINT_MOTION_TYPE: u32 = 8;
pub(super) const POINT_ORIENTATION_ONLY: u32 = u32::MAX;

pub(super) fn cast(ctx: &mut Ctx, caster: ObjectGuid, target: ObjectGuid, spell: u32, trig: bool) {
    ctx.push_action(Act::cast_spell(caster, target, spell, trig));
}
pub(super) fn talk(ctx: &mut Ctx, speaker: ObjectGuid, text_id: u8) {
    ctx.push_action(Act::Talk {
        speaker,
        text_id,
        target: None,
    });
}
pub(super) fn move_point(ctx: &mut Ctx, target: ObjectGuid, point_id: u32, destination: Position) {
    ctx.push_action(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}
pub(super) fn summon(ctx: &mut Ctx, entry: u32, position: Position, despawn_ms: u32, kind: Tst) {
    ctx.push_action(Act::SummonCreature {
        summoner: ctx.creature.guid,
        entry,
        position,
        despawn_ms,
        summon_type: kind as u8,
    });
}
pub(super) fn uflags(ctx: &mut Ctx, flags: UnitFlags, add: bool) {
    let (target, flags) = (ctx.creature.guid, flags.bits());
    ctx.push_action(if add {
        Act::SetUnitFlags { target, flags }
    } else {
        Act::RemoveUnitFlags { target, flags }
    });
}
pub(super) fn do_action(ctx: &mut Ctx, target: ObjectGuid, action_id: i32) {
    ctx.push_action(Act::DoAction { target, action_id });
}
pub(super) fn set_npc_flags(ctx: &mut Ctx, flags: u32) {
    ctx.push_action(Act::SetNpcFlags {
        target: ctx.creature.guid,
        flags,
    });
}
pub(super) fn emote(ctx: &mut Ctx, target: ObjectGuid, emote_id: u32) {
    ctx.push_action(Act::Emote { target, emote_id });
}
pub(super) fn start_attack(ctx: &mut Ctx, attacker: ObjectGuid, victim: ObjectGuid) {
    ctx.push_action(Act::StartAttack { attacker, victim });
}
pub(super) fn rem_aura(ctx: &mut Ctx, target: ObjectGuid, spell: u32) {
    ctx.push_action(Act::remove_aura(target, spell, None));
}
pub(super) fn note(ctx: &mut Ctx, tag: &'static str, detail: String) {
    ctx.push_action(Act::CustomNote { tag, detail });
}
pub(super) fn resolve_victim(ctx: &Ctx, cached: ObjectGuid) -> Option<ObjectGuid> {
    ctx.actor
        .as_ref()
        .map(|a| a.guid)
        .filter(|g| !g.is_empty())
        .or_else(|| (!cached.is_empty()).then_some(cached))
}
fn play_sound(ctx: &mut Ctx, sound_id: u32) {
    ctx.push_action(Act::PlaySound {
        source: ctx.creature.guid,
        sound_id,
        target_player: None,
    });
}

// ---- go_legion_obelisk (`zone_blades_edge_mountains.cpp:234-301`) ----
const OBELISK_ENTRIES: [u32; 5] = [185_193, 185_195, 185_196, 185_197, 185_198];
const NPC_DOOMCRYER: u32 = 19_963;
const QUEST_YOURE_FIRED: u32 = 10_821;
const OBELISK_ALL_MASK: u32 = 0b1_1111;

// ---- Simon Game (`zone_blades_edge_mountains.cpp:303-912`) ----
const NPC_SIMON_BUNNY: u32 = 22_923;
const NPC_APEXIS_GUARDIAN: u32 = 22_275;
const GO_APEXIS_RELIC: u32 = 185_890;
const GO_APEXIS_MONUMENT: u32 = 185_944;
const SIMON_CLUSTER_DISPLAYS: [(u32, u32); 4] =
    [(7369, 7364), (7373, 7366), (7371, 7365), (7375, 7367)];
const SIMON_PRE_GAME_SPELLS: [u32; 4] = [40_176, 40_178, 40_177, 40_179];
const SIMON_VISUAL_SPELLS: [u32; 4] = [40_244, 40_246, 40_245, 40_247];
const SIMON_SOUNDS: [u32; 4] = [11_588, 11_590, 11_589, 11_591];
const SOUND_DISABLE_NODE: u32 = 11_758;
const SPELL_AUDIBLE_GAME_TICK: u32 = 40_391;
const SPELL_VISUAL_START_PLAYER_LEVEL: u32 = 40_436;
const SPELL_VISUAL_START_AI_LEVEL: u32 = 40_387;
const SPELL_BAD_PRESS_TRIGGER: u32 = 41_241;
const SPELL_BAD_PRESS_DAMAGE: u32 = 40_065;
const SPELL_REWARD_BUFF_1: u32 = 40_310;
const SPELL_REWARD_BUFF_2: u32 = 40_311;
const SPELL_REWARD_BUFF_3: u32 = 40_312;

const EVENT_SIMON_SETUP_PRE_GAME: u32 = 1;
const EVENT_SIMON_PLAY_SEQUENCE: u32 = 2;
const EVENT_SIMON_RESET_CLUSTERS: u32 = 3;
const EVENT_SIMON_PERIODIC_PLAYER_CHECK: u32 = 4;
const EVENT_SIMON_TOO_LONG_TIME: u32 = 5;
const EVENT_SIMON_GAME_TICK: u32 = 6;
const EVENT_SIMON_ROUND_FINISHED: u32 = 7;
const ACTION_SIMON_CORRECT_FULL_SEQUENCE: i32 = 8;
const ACTION_SIMON_WRONG_SEQUENCE: i32 = 9;
const ACTION_SIMON_ROUND_FINISHED: i32 = 10;

const SIMON_MAX_COLORS: u8 = 4;
const SIMON_BOOL_LARGE: u8 = 0;
const SIMON_BOOL_LISTENING: u8 = 1;
const SIMON_BOOL_INVALID_PRESS: u8 = 2;
const SIMON_BOOL_NODE_RESET: u8 = 3;

const GOSSIP_TEXT_APEXIS_RELIC: u32 = 10_948;
const ITEM_APEXIS_SHARD: u32 = 32_569;
const SPELL_TAKE_REAGENTS_SOLO: u32 = 41_145;
const SPELL_TAKE_REAGENTS_GROUP: u32 = 41_146;

// ---- npc_oscillating_frequency_scanner_master_bunny (`:918-981`) ----
const NPC_SCANNER_TOP_BUNNY: u32 = 21_759;
const GO_OSCILLATING_FREQUENCY_SCANNER: u32 = 184_926;
const SPELL_OSCILLATION_FIELD: u32 = 37_408;

/// Active `npc_simon_bunny` locator used by `go_simon_cluster`
/// (`FindNearestCreature(NPC_SIMON_BUNNY, 12.0f, true)`). Never nested with any
/// other lock.
static ACTIVE_SIMON_BUNNIES: LazyLock<Mutex<Vec<(u16, ObjectGuid, Position)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn set_active_simon_bunny(guid: ObjectGuid, entry: Option<(u16, Position)>) {
    if let Ok(mut list) = ACTIVE_SIMON_BUNNIES.lock() {
        list.retain(|&(_, g, _)| g != guid);
        if let Some((map_id, pos)) = entry {
            list.push((map_id, guid, pos));
        }
    }
}

fn find_nearest_simon_bunny(map_id: u16, pos: Position, range: f32) -> Option<ObjectGuid> {
    let list = ACTIVE_SIMON_BUNNIES.lock().ok()?;
    list.iter()
        .filter(|&&(m, _, _)| m == map_id)
        .filter_map(|&(_, g, p)| {
            let d = dist_3d(pos, p);
            (d <= range).then_some((g, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(g, _)| g)
}

/// C++ `go_legion_obelisk` (`zone_blades_edge_mountains.cpp:249-301`).
fn go_legion_obelisk(ctx: &mut GoCtx, hook: GH) {
    if hook != GH::OnGossipHello {
        return;
    }
    ctx.handled = true;
    let ok = ctx
        .actor
        .as_ref()
        .is_some_and(|a| a.is_player && a.has_active_quest(QUEST_YOURE_FIRED));
    let Some(idx) = ok
        .then(|| OBELISK_ENTRIES.iter().position(|&e| e == ctx.go_entry))
        .flatten()
    else {
        return;
    };
    let key = ObjectGuid::create_gameobject_like_cpp(
        ctx.go_guid.realm_id(),
        ctx.map_id,
        OBELISK_ENTRIES[0],
        0,
    );
    let ready = with_state(key, |st| {
        st.u32_slots[0] |= 1u32 << (idx as u32);
        let all = (st.u32_slots[0] & OBELISK_ALL_MASK) == OBELISK_ALL_MASK;
        if all {
            st.u32_slots[0] = 0;
        }
        all
    });
    if ready {
        ctx.push_action(Act::SummonCreature {
            summoner: ctx.go_guid,
            entry: NPC_DOOMCRYER,
            position: Position::new(2943.40, 4778.20, 284.49, 0.94),
            despawn_ms: 120_000,
            summon_type: Tst::TimedDespawnOutOfCombat as u8,
        });
    }
}

fn simon_play_color(ctx: &mut Ctx, color: u8) {
    let idx = usize::from(color);
    if idx < 4 {
        let me = ctx.creature.guid;
        cast(ctx, me, me, SIMON_VISUAL_SPELLS[idx], false);
        play_sound(ctx, SIMON_SOUNDS[idx]);
    }
}

fn simon_reset_node(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let large = with_state(me, |st| {
        st.set_bool_flag(SIMON_BOOL_LISTENING, false);
        st.set_bool_flag(SIMON_BOOL_NODE_RESET, true);
        st.clear_events();
        st.has_bool_flag(SIMON_BOOL_LARGE)
    });
    set_active_simon_bunny(me, None);
    play_sound(ctx, SOUND_DISABLE_NODE);
    note(
        ctx,
        "simon_reset_node",
        format!("creature={me} large={large}"),
    );
    ctx.push_action(Act::DespawnSelf { delay_ms: 1_000 });
}

fn simon_give_punishment(ctx: &mut Ctx) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    let (large, pguid, z_corr, fails) = with_state(me, |st| {
        let large = st.has_bool_flag(SIMON_BOOL_LARGE);
        if !large {
            st.i32_slots[2] = st.i32_slots[2].saturating_add(1);
        }
        (large, st.guid_slots[0], st.f32_slots[0], st.i32_slots[2])
    });
    if large {
        if !pguid.is_empty() {
            let p = Position::xyz(pos.x, pos.y, pos.z - z_corr);
            summon(
                ctx,
                NPC_APEXIS_GUARDIAN,
                p,
                20_000,
                Tst::TimedDespawnOutOfCombat,
            );
        }
        simon_reset_node(ctx);
    } else {
        if !pguid.is_empty() {
            cast(ctx, me, pguid, SPELL_BAD_PRESS_TRIGGER, true);
        }
        if fails >= 4 {
            simon_reset_node(ctx);
        }
    }
}

fn simon_do_action(ctx: &mut Ctx, action: i32) {
    let me = ctx.creature.guid;
    match action {
        ACTION_SIMON_CORRECT_FULL_SEQUENCE => {
            with_state(me, |st| st.i32_slots[1] = st.i32_slots[1].saturating_add(1));
            simon_do_action(ctx, ACTION_SIMON_ROUND_FINISHED);
        }
        ACTION_SIMON_WRONG_SEQUENCE => {
            simon_give_punishment(ctx);
            simon_do_action(ctx, ACTION_SIMON_ROUND_FINISHED);
        }
        ACTION_SIMON_ROUND_FINISHED => {
            let (level, large, player_guid, already_reset) = with_state(me, |st| {
                st.set_bool_flag(SIMON_BOOL_LISTENING, false);
                (
                    st.i32_slots[1],
                    st.has_bool_flag(SIMON_BOOL_LARGE),
                    st.guid_slots[0],
                    st.has_bool_flag(SIMON_BOOL_NODE_RESET),
                )
            });
            cast(ctx, me, me, SPELL_VISUAL_START_AI_LEVEL, false);
            let rew_spell = match level {
                6 if large => {
                    simon_give_punishment(ctx);
                    0
                }
                6 => SPELL_REWARD_BUFF_1,
                8 => SPELL_REWARD_BUFF_2,
                10 => SPELL_REWARD_BUFF_3,
                _ => 0,
            };
            if rew_spell != 0 && !player_guid.is_empty() {
                cast(ctx, me, player_guid, rew_spell, true);
            }
            if level == 10 {
                simon_reset_node(ctx);
            } else if !already_reset && !(level == 6 && large) {
                with_state(me, |st| {
                    st.schedule_event(EVENT_SIMON_SETUP_PRE_GAME, 1_000);
                });
            }
        }
        _ => {}
    }
}

fn simon_setup_pre_game(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let large = with_state(me, |st| {
        let len = st.i32_slots[1].clamp(0, 10) as u32 + 1;
        let mut packed = 0u32;
        for idx in 0..len {
            packed |= (rng_range(0, 3) & 3) << (idx * 2);
        }
        (st.u32_slots[4], st.u32_slots[5], st.i32_slots[0]) = (packed, 0, i32::from(len as u8));
        st.cancel_event(EVENT_SIMON_GAME_TICK);
        st.schedule_event(EVENT_SIMON_PLAY_SEQUENCE, 1_000);
        st.has_bool_flag(SIMON_BOOL_LARGE)
    });
    if !large {
        for sp in SIMON_PRE_GAME_SPELLS {
            cast(ctx, me, me, sp, true);
        }
    }
}

fn simon_play_sequence_tick(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let next_color = with_state(me, |st| {
        let (len, idx) = (st.i32_slots[0].max(0) as u32, st.u32_slots[5]);
        if idx < len {
            st.u32_slots[5] = idx + 1;
            st.schedule_event(EVENT_SIMON_PLAY_SEQUENCE, 1_500);
            Some(((st.u32_slots[4] >> (idx * 2)) & 3) as u8)
        } else {
            st.set_bool_flag(SIMON_BOOL_LISTENING, true);
            st.set_bool_flag(SIMON_BOOL_INVALID_PRESS, false);
            (st.u32_slots[6], st.u32_slots[7], st.i32_slots[3]) = (0, 0, 0);
            st.schedule_event(EVENT_SIMON_GAME_TICK, 3_000);
            None
        }
    });
    if let Some(color) = next_color {
        simon_play_color(ctx, color);
    } else {
        cast(ctx, me, me, SPELL_VISUAL_START_PLAYER_LEVEL, false);
        note(
            ctx,
            "simon_prepare_clusters",
            format!("creature={me} clusters_only=false"),
        );
    }
}

fn simon_check_player(ctx: &mut Ctx) -> bool {
    let (player_guid, search_dist) =
        with_state(ctx.creature.guid, |st| (st.guid_slots[0], st.f32_slots[1]));
    if player_guid.is_empty() {
        return false;
    }
    let Some(actor) = ctx.actor.as_ref() else {
        return true;
    };
    if !actor.is_player || actor.guid != player_guid || !actor.is_alive {
        return false;
    }
    if dist_2d(actor.position, ctx.creature.position) >= 2.0 * search_dist {
        simon_give_punishment(ctx);
        return false;
    }
    true
}

fn simon_update_ai(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    for ev in with_state(me, |st| st.update_events(ctx.diff_ms)) {
        if with_state(me, |st| st.has_bool_flag(SIMON_BOOL_NODE_RESET)) {
            break;
        }
        match ev {
            EVENT_SIMON_PERIODIC_PLAYER_CHECK if simon_check_player(ctx) => {
                with_state(me, |st| st.schedule_event(ev, 2_000));
            }
            EVENT_SIMON_PERIODIC_PLAYER_CHECK => simon_reset_node(ctx),
            EVENT_SIMON_SETUP_PRE_GAME => simon_setup_pre_game(ctx),
            EVENT_SIMON_PLAY_SEQUENCE => simon_play_sequence_tick(ctx),
            EVENT_SIMON_GAME_TICK => {
                cast(ctx, me, me, SPELL_AUDIBLE_GAME_TICK, false);
                with_state(me, |st| {
                    let (id, ms) = if st.i32_slots[3] > st.i32_slots[1] {
                        (EVENT_SIMON_TOO_LONG_TIME, 500)
                    } else {
                        (EVENT_SIMON_GAME_TICK, 3_000)
                    };
                    st.schedule_event(id, ms);
                    st.i32_slots[3] = st.i32_slots[3].saturating_add(1);
                });
            }
            EVENT_SIMON_RESET_CLUSTERS => {
                note(
                    ctx,
                    "simon_prepare_clusters",
                    format!("creature={me} clusters_only=true"),
                );
            }
            EVENT_SIMON_TOO_LONG_TIME => simon_do_action(ctx, ACTION_SIMON_WRONG_SEQUENCE),
            EVENT_SIMON_ROUND_FINISHED => simon_do_action(ctx, ACTION_SIMON_ROUND_FINISHED),
            _ => {}
        }
    }
}

fn simon_set_data(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    if let Some(slot) = SIMON_CLUSTER_DISPLAYS
        .iter()
        .position(|&(s, l)| ctx.data_value == s || ctx.data_value == l)
    {
        with_state(me, |st| st.u32_slots[slot] = ctx.data_id);
        return;
    }
    let result = with_state(me, |st| {
        if !st.has_bool_flag(SIMON_BOOL_LISTENING) {
            return None;
        }
        let pressed = (0..4usize)
            .find(|&c| ctx.data_id != 0 && ctx.data_id == st.u32_slots[c])
            .map_or(SIMON_MAX_COLORS, |c| c as u8);
        let p_len = st.u32_slots[7];
        if pressed < SIMON_MAX_COLORS && p_len < 16 {
            st.u32_slots[6] |= u32::from(pressed) << (p_len * 2);
        } else {
            st.set_bool_flag(SIMON_BOOL_INVALID_PRESS, true);
        }
        st.u32_slots[7] = p_len + 1;
        st.schedule_event(EVENT_SIMON_RESET_CLUSTERS, 500);
        let (c_len, p_len) = (st.i32_slots[0].max(0) as u32, st.u32_slots[7]);
        let eq = |i| ((st.u32_slots[6] >> (i * 2)) & 3) == ((st.u32_slots[4] >> (i * 2)) & 3);
        let ok =
            !st.has_bool_flag(SIMON_BOOL_INVALID_PRESS) && (p_len > c_len || (0..p_len).all(eq));
        let next = if ok && p_len == c_len {
            Some(ACTION_SIMON_CORRECT_FULL_SEQUENCE)
        } else if ok {
            None
        } else {
            Some(ACTION_SIMON_WRONG_SEQUENCE)
        };
        Some((pressed, next))
    });
    if let Some((pressed, next)) = result {
        simon_play_color(ctx, pressed);
        if let Some(action) = next {
            simon_do_action(ctx, action);
        }
    }
}

/// C++ `npc_simon_bunny` (`zone_blades_edge_mountains.cpp:374-837`).
#[allow(clippy::cast_precision_loss)]
fn npc_simon_bunny(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::SetGuidData => {
            let large = ctx.data_id != 0;
            let (z_corr, search_dist) = if large { (8.0, 13.0) } else { (2.75, 5.0) };
            with_state(me, |st| {
                st.bool_flags = u32::from(large);
                st.guid_slots[0] = ctx.data_guid;
                st.i32_slots[..4].fill(0);
                st.u32_slots[4..8].fill(0);
                (st.f32_slots[0], st.f32_slots[1]) = (z_corr, search_dist);
                st.clear_events();
                st.schedule_event(EVENT_SIMON_ROUND_FINISHED, 1_000);
                st.schedule_event(EVENT_SIMON_PERIODIC_PLAYER_CHECK, 2_000);
            });
            set_active_simon_bunny(me, Some((ctx.creature.map_id, ctx.creature.position)));
            let (scale, relic) = if large {
                ("2.0", GO_APEXIS_MONUMENT)
            } else {
                ("1.0", GO_APEXIS_RELIC)
            };
            note(
                ctx,
                "simon_init",
                format!("creature={me} can_fly=true scale={scale}"),
            );
            note(
                ctx,
                "simon_lock_relic",
                format!("entry={relic} range={search_dist}"),
            );
        }
        CH::SetData => simon_set_data(ctx),
        CH::DoAction => simon_do_action(ctx, ctx.action_id),
        CH::UpdateAi => simon_update_ai(ctx),
        CH::SpellHitTarget if ctx.spell_id == SPELL_BAD_PRESS_TRIGGER => {
            if let Some(t) = ctx.actor.as_ref() {
                let fails = with_state(me, |st| st.i32_slots[2]);
                let bp = ((fails as f32) * 0.33_f32 * (t.max_health as f32)) as i32;
                ctx.push_action(Act::CastSpell {
                    caster: t.guid,
                    target: t.guid,
                    spell_id: SPELL_BAD_PRESS_DAMAGE,
                    dest: None,
                    triggered: true,
                    bp0: Some(bp),
                    original_caster: None,
                });
            }
        }
        CH::JustSummoned => {
            if let Some(g) = ctx
                .actor
                .as_ref()
                .filter(|a| a.entry == NPC_APEXIS_GUARDIAN)
            {
                let victim = with_state(me, |st| st.guid_slots[0]);
                if !victim.is_empty() {
                    start_attack(ctx, g.guid, victim);
                }
            }
        }
        CH::CorpseRemoved => {
            set_active_simon_bunny(me, None);
            let _ = cleanup_state(me);
        }
        _ => {}
    }
}

/// C++ `go_simon_cluster` (`zone_blades_edge_mountains.cpp:839-863`).
fn go_simon_cluster(ctx: &mut GoCtx, hook: GH) {
    if hook != GH::OnGossipHello {
        return;
    }
    if let Some(target) = find_nearest_simon_bunny(ctx.map_id, ctx.position, 12.0) {
        ctx.push_action(Act::SetData {
            target,
            id: ctx.go_entry,
            value: 0,
        });
    }
    if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player)
        && ctx.spell_id != 0
    {
        ctx.push_action(Act::cast_spell(p.guid, p.guid, ctx.spell_id, true));
    }
    ctx.push_action(Act::UseGameObject {
        go_guid: ctx.go_guid,
        user: ctx.actor.as_ref().map(|a| a.guid),
    });
    ctx.handled = true;
}

/// C++ `go_apexis_relic` (`zone_blades_edge_mountains.cpp:875-912`).
fn go_apexis_relic(ctx: &mut GoCtx, hook: GH) {
    ctx.handled = true;
    let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
        return;
    };
    let pguid = p.guid;
    if hook == GH::OnGossipHello {
        let text_id = if ctx.menu_id == 0 {
            GOSSIP_TEXT_APEXIS_RELIC
        } else {
            ctx.menu_id
        };
        ctx.push_action(Act::SendGossipMenu {
            player: pguid,
            text_id,
            sender: ctx.go_guid,
        });
    } else if hook == GH::OnGossipSelect {
        let large = ctx.go_entry == GO_APEXIS_MONUMENT;
        let has_shards = p.has_item(ITEM_APEXIS_SHARD, if large { 35 } else { 1 });
        ctx.push_action(Act::CloseGossipMenu { player: pguid });
        if !has_shards {
            return;
        }
        let sp = if large {
            SPELL_TAKE_REAGENTS_GROUP
        } else {
            SPELL_TAKE_REAGENTS_SOLO
        };
        ctx.push_action(Act::cast_spell(pguid, pguid, sp, false));
        ctx.push_action(Act::SummonCreature {
            summoner: pguid,
            entry: NPC_SIMON_BUNNY,
            position: Position::xyz(ctx.position.x, ctx.position.y, ctx.position.z),
            despawn_ms: 0,
            summon_type: Tst::ManualDespawn as u8,
        });
        let lf = u32::from(large);
        ctx.push_action(Act::CustomNote {
            tag: "simon_set_guid",
            detail: format!("player={pguid} large={lf}"),
        });
    }
}

/// C++ `npc_oscillating_frequency_scanner_master_bunny` (`:926-981`).
fn npc_oscillating_frequency_scanner_master_bunny(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                with_state(me, |st| st.guid_slots[0] = p.guid);
            }
        }
        CH::SetData if ctx.data_id == 1 => with_state(me, |st| st.u32_slots[1] = ctx.data_value),
        CH::Reset | CH::JustAppeared => {
            let pos = ctx.creature.position;
            let nearby = ctx.actor.as_ref().is_some_and(|a| {
                a.is_creature
                    && a.entry == NPC_SCANNER_TOP_BUNNY
                    && dist_3d(pos, a.position) <= 25.0
            });
            if nearby || with_state(me, |st| st.u32_slots[1] != 0) {
                ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
                let _ = cleanup_state(me);
                return;
            }
            let top = Position::new(pos.x, pos.y, pos.z + 0.5, pos.orientation);
            summon(
                ctx,
                NPC_SCANNER_TOP_BUNNY,
                top,
                50_000,
                Tst::TimedOrDeadDespawn,
            );
            ctx.push_action(Act::SpawnGameObject {
                summoner: me,
                entry: GO_OSCILLATING_FREQUENCY_SCANNER,
                position: pos,
                despawn_secs: 50,
            });
            ctx.push_action(Act::DespawnSelf { delay_ms: 50_000 });
            with_state(me, |st| (st.flag_bits, st.u32_slots[0]) = (1, 500));
        }
        CH::UpdateAi => {
            let (fire, pguid) = with_state(me, |st| {
                if !st.has_flag(0) {
                    (st.flag_bits, st.u32_slots[0]) = (1, 500);
                }
                if st.u32_slots[0] <= ctx.diff_ms {
                    st.u32_slots[0] = 3_000;
                    (true, st.guid_slots[0])
                } else {
                    st.u32_slots[0] -= ctx.diff_ms;
                    (false, ObjectGuid::EMPTY)
                }
            });
            let owner = ctx
                .creature
                .owner_guid
                .filter(|g| !g.is_empty() && g.is_player());
            if fire && let Some(target) = (!pguid.is_empty()).then_some(pguid).or(owner) {
                cast(ctx, me, target, SPELL_OSCILLATION_FIELD, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register all `16` non-spell Outland Shard A scripts in exact `TrinityCore` 3.4.3 order.
pub(crate) fn register_outland_a(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, IsSummonedBy as Is, JustAppeared as Ja,
        JustEngagedWith as Je, JustSummoned as Js, MoveInLineOfSight as Los, MovementInform as Mi,
        Reset as Rs, SetData as Sd, SetGuidData as Sg, SpellHit as Sh, SpellHitTarget as Sht,
        UpdateAi as Ua,
    };
    reg.register_creature_script(
        "npc_nether_drake",
        CreatureScriptHandlerLikeCpp::new(
            &[Rs, Ja, Je, Los, Mi, Sh, Ua, Cr],
            super::outland_a2::npc_nether_drake,
        ),
    );
    reg.register_gameobject_script(
        "go_legion_obelisk",
        GameObjectScriptHandlerLikeCpp::new(&[GH::OnGossipHello], go_legion_obelisk),
    );
    reg.register_creature_script(
        "npc_simon_bunny",
        CreatureScriptHandlerLikeCpp::new(&[Sg, Sd, Da, Ua, Sht, Js, Cr], npc_simon_bunny),
    );
    reg.register_gameobject_script(
        "go_simon_cluster",
        GameObjectScriptHandlerLikeCpp::new(&[GH::OnGossipHello], go_simon_cluster),
    );
    reg.register_gameobject_script(
        "go_apexis_relic",
        GameObjectScriptHandlerLikeCpp::new(
            &[GH::OnGossipHello, GH::OnGossipSelect],
            go_apexis_relic,
        ),
    );
    reg.register_creature_script(
        "npc_oscillating_frequency_scanner_master_bunny",
        CreatureScriptHandlerLikeCpp::new(
            &[Is, Sd, Rs, Ja, Ua, Cr],
            npc_oscillating_frequency_scanner_master_bunny,
        ),
    );
    super::outland_a2::register_hellfire_exorcism_and_aledis(reg);
    super::outland_a3::register_hellfire_barrage_and_nagrand(reg);
}
