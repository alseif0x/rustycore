// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Outland Shard A `WorldScript` ports (part 3) from `TrinityCore`
//! 3.4.3:
//! - `zone_hellfire_peninsula.cpp`: `npc_watch_commander_leonus`,
//!   `npc_infernal_rain_hellfire`, `npc_fear_controller`
//! - `zone_nagrand.cpp`: `npc_maghar_captive`, `npc_kurenai_captive`,
//!   `npc_nagrand_banner`, and `conditition_nagrand_banner` (`ConditionScript`
//!   — exact `TrinityCore` 3.4.3 spelling)

use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitStandStateType;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    get_world_script_state_like_cpp as get_state,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    ConditionScriptCtxLikeCpp as CondCtx, ConditionScriptHandlerLikeCpp,
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
};

use super::outland_a1::{
    cast, emote, move_point, note, resolve_victim, start_attack, summon, talk,
};

// ---- Hellfire Barrage (`zone_hellfire_peninsula.cpp:634-793`) ----
const SAY_COVER: u8 = 0;
const EVENT_BARRAGE_START: u32 = 1;
const EVENT_BARRAGE_CAST: u32 = 2;
const EVENT_BARRAGE_END: u32 = 3;
const GAME_EVENT_HELLFIRE: u16 = 85;
const NPC_INFERNAL_RAIN: u32 = 18_729;
const NPC_FEAR_CONTROLLER: u32 = 19_393;
const SPELL_INFERNAL_RAIN: u32 = 33_814;
const SPELL_FEAR: u32 = 33_815;
const EMOTE_ONESHOT_SHOUT: u32 = 22;

// ---- Captive Escort constants (`zone_nagrand.cpp:43-416`) ----
const SPELL_CHAIN_LIGHTNING: u32 = 16_006;
const SPELL_EARTHBIND_TOTEM: u32 = 15_786;
const SPELL_FROST_SHOCK: u32 = 12_548;
const SPELL_HEALING_WAVE: u32 = 12_491;
const NPC_MURK_RAIDER: u32 = 18_203;
const NPC_MURK_BRUTE: u32 = 18_211;
const NPC_MURK_SCAVENGER: u32 = 18_207;
const NPC_MURK_PUTRIFIER: u32 = 18_202;

#[allow(clippy::excessive_precision)]
const AMBUSH_A: [f32; 3] = [-1568.805_786, 8533.873_047, 1.958];
#[allow(clippy::excessive_precision)]
const AMBUSH_B: [f32; 3] = [-1491.554_321, 8506.483_398, 1.248];

const CAPTIVE_FLAG_INIT: u8 = 0;
const CAPTIVE_FLAG_ESCORTING: u8 = 1;
const CAPTIVE_FLAG_COMPLETE: u8 = 2;
const CAPTIVE_FLAG_AWAIT_PUTRIFIER_REPLY: u8 = 3;

// ---- Plant Banner Quests (`zone_nagrand.cpp:418-713`) ----
const SPELL_PLANT_WARMAUL_OGRE_BANNER: u32 = 32_307;
const SPELL_PLANT_KIL_SORROW_BANNER: u32 = 32_314;
const NPC_KIL_SORROW_SPELLBINDER: u32 = 17_146;
const NPC_KIL_SORROW_CULTIST: u32 = 17_147;
const NPC_KIL_SORROW_DEATHSWORN: u32 = 17_148;
const NPC_GISELDA_THE_CRONE: u32 = 18_391;
const NPC_WARMAUL_REAVER: u32 = 17_138;
const NPC_WARMAUL_SHAMAN: u32 = 18_064;
const NPC_ZORBO_THE_ADVISOR: u32 = 18_413;
const PATH_NAGRAND_BANNER: u32 = 4_816_480;
const EMOTE_ONESHOT_TALK: u32 = 1;
const EMOTE_ONESHOT_APPLAUD: u32 = 21;
const EMOTE_ONESHOT_POINT: u32 = 25;
const EMOTE_STATE_USE_STANDING: u32 = 69;

const SPELL_ARCANE_MISSILES: u32 = 34_447;
const SPELL_CHAINS_OF_ICE: u32 = 22_744;
const SPELL_COUNTERSPELL: u32 = 31_999;
const SPELL_MIND_SEAR: u32 = 32_000;
const SPELL_BLOODTHIRST: u32 = 31_996;
const SPELL_GISELDA_TRANSFORM_DND: u32 = 33_316;
const SPELL_SCORCHING_TOTEM: u32 = 15_038;
const SPELL_SHAMAN_HEALING_WAVE: u32 = 11_986;

const EV_ARCANE_MISSILES: u32 = 1;
const EV_CHAINS_OF_ICE: u32 = 2;
const EV_MIND_SEAR: u32 = 3;
const EV_SCORCHING_TOTEM: u32 = 4;
const EV_FROST_SHOCK: u32 = 5;

const BANNER_FLAG_BANNERED: u8 = 0;
const BANNER_FLAG_USED_ONCE: u8 = 1;
const BANNER_FLAG_IS_BANNER_AI: u8 = 7;

#[derive(Clone, Copy)]
struct CaptiveConfig {
    quest_id: u32,
    faction_id: u32,
    path_id: u32,
    ambush_wp: u32,
    complete_wp: u32,
    /// `[start, no_escape, more, more_extra, lightning, complete]` text IDs.
    says: [u8; 6],
    say_shock: Option<u8>,
    lightning_denom: u32,
    ambushers_speak: bool,
    ambush_a_entries: [u32; 3],
}

const MAGHAR_CFG: CaptiveConfig = CaptiveConfig {
    quest_id: 9_868,
    faction_id: 232,
    path_id: 145_682,
    ambush_wp: 7,
    complete_wp: 16,
    says: [0, 0, 1, 0, 2, 4],
    say_shock: None,
    lightning_denom: 10,
    ambushers_speak: true,
    ambush_a_entries: [NPC_MURK_RAIDER, NPC_MURK_PUTRIFIER, NPC_MURK_BRUTE],
};

const KURENAI_CFG: CaptiveConfig = CaptiveConfig {
    quest_id: 9_879,
    faction_id: 231,
    path_id: 145_674,
    ambush_wp: 3,
    complete_wp: 7,
    says: [0, 1, 2, 3, 4, 6],
    say_shock: Some(5),
    lightning_denom: 30,
    ambushers_speak: false,
    ambush_a_entries: [NPC_MURK_RAIDER, NPC_MURK_BRUTE, NPC_MURK_SCAVENGER],
};

fn tick_barrage_controller(
    me: ObjectGuid,
    diff_ms: u32,
    repeat_min: u32,
    repeat_max: u32,
) -> usize {
    with_state(me, |st| {
        let mut count = 0usize;
        for ev in st.update_events(diff_ms) {
            match ev {
                EVENT_BARRAGE_CAST => {
                    count += 1;
                    st.schedule_event(EVENT_BARRAGE_CAST, rng_range(repeat_min, repeat_max));
                }
                EVENT_BARRAGE_END => {
                    st.clear_events();
                    break;
                }
                _ => {}
            }
        }
        count
    })
}

/// C++ `npc_watch_commander_leonus` (`zone_hellfire_peninsula.cpp:650-698`).
fn npc_watch_commander_leonus(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    let trigger = (hook == CH::SetData
        && ctx.data_id == u32::from(GAME_EVENT_HELLFIRE)
        && ctx.data_value != 0)
        || (hook == CH::DoAction && ctx.action_id == i32::from(GAME_EVENT_HELLFIRE));
    if trigger {
        with_state(me, |st| {
            st.clear_events();
            st.schedule_event(EVENT_BARRAGE_START, 1_000);
        });
        return;
    }
    match hook {
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && ctx.data_id == 0
                && matches!(
                    ctx.data_guid.entry(),
                    NPC_INFERNAL_RAIN | NPC_FEAR_CONTROLLER
                ) =>
        {
            with_state(me, |st| _ = st.track_guid_once(ctx.data_guid));
        }
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx.actor.as_ref().filter(|a| {
                a.is_creature
                    && matches!(a.entry, NPC_INFERNAL_RAIN | NPC_FEAR_CONTROLLER)
                    && dist_3d(ctx.creature.position, a.position) <= 500.0
            }) && ctx.data_value == 0
            {
                with_state(me, |st| _ = st.track_guid_once(a.guid));
            }
        }
        CH::UpdateAi => {
            let (fired, dummies) = with_state(me, |st| {
                let hit = st.update_events(ctx.diff_ms).contains(&EVENT_BARRAGE_START);
                (hit, st.tracked_guids.clone())
            });
            if !fired {
                return;
            }
            talk(ctx, me, SAY_COVER);
            emote(ctx, me, EMOTE_ONESHOT_SHOUT);
            for target in dummies {
                ctx.push_action(Act::SetData {
                    target,
                    id: EVENT_BARRAGE_START,
                    value: 0,
                });
            }
        }
        CH::Reset => with_state(me, |st| st.clear_events()),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_infernal_rain_hellfire` (`zone_hellfire_peninsula.cpp:700-757`).
fn npc_infernal_rain_hellfire(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::SetGuidData
            if !ctx.data_guid.is_empty()
                && ctx.data_guid.entry() == NPC_INFERNAL_RAIN
                && ctx.data_id == 2 =>
        {
            with_state(me, |st| _ = st.track_guid_once(ctx.data_guid));
        }
        CH::SetData if ctx.data_id == EVENT_BARRAGE_START => {
            let extra = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    a.is_creature
                        && a.entry == NPC_INFERNAL_RAIN
                        && dist_3d(ctx.creature.position, a.position) <= 500.0
                })
                .map(|a| a.guid);
            with_state(me, |st| {
                if let Some(g) = extra {
                    st.track_guid_once(g);
                }
                st.schedule_event(EVENT_BARRAGE_CAST, rng_range(0, 1_000));
                st.schedule_event(EVENT_BARRAGE_END, 60_000);
            });
        }
        CH::UpdateAi => {
            let casts = tick_barrage_controller(me, ctx.diff_ms, 1_000, 2_000);
            let targets = with_state(me, |st| st.tracked_guids.clone());
            if !targets.is_empty() {
                for _ in 0..casts {
                    let idx = rng_range(0, (targets.len() - 1) as u32) as usize;
                    cast(ctx, me, targets[idx], SPELL_INFERNAL_RAIN, false);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_fear_controller` (`zone_hellfire_peninsula.cpp:759-793`).
fn npc_fear_controller(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::SetData if ctx.data_id == EVENT_BARRAGE_START => with_state(me, |st| {
            st.schedule_event(EVENT_BARRAGE_CAST, rng_range(0, 1_000));
            st.schedule_event(EVENT_BARRAGE_END, 60_000);
        }),
        CH::UpdateAi => {
            for _ in 0..tick_barrage_controller(me, ctx.diff_ms, 10_000, 10_000) {
                cast(ctx, me, me, SPELL_FEAR, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn summon_ambusher(ctx: &mut Ctx, entry: u32, x: f32, y: f32, z: f32) {
    summon(
        ctx,
        entry,
        Position::new(x, y, z, 0.0),
        25_000,
        TempSummonType::TimedDespawnOutOfCombat,
    );
}

fn captive_waypoint(ctx: &mut Ctx, cfg: CaptiveConfig) {
    let me = ctx.creature.guid;
    if ctx.movement_point_id == cfg.ambush_wp {
        talk(ctx, me, cfg.says[2]);
        summon_ambusher(
            ctx,
            NPC_MURK_PUTRIFIER,
            AMBUSH_B[0],
            AMBUSH_B[1],
            AMBUSH_B[2],
        );
        if cfg.ambushers_speak {
            with_state(me, |st| {
                st.set_flag(CAPTIVE_FLAG_AWAIT_PUTRIFIER_REPLY, true);
            });
        } else {
            talk(ctx, me, cfg.says[3]);
        }
        for (entry, dx, dy) in [
            (NPC_MURK_PUTRIFIER, -2.5, -2.5),
            (NPC_MURK_SCAVENGER, 2.5, 2.5),
            (NPC_MURK_SCAVENGER, 2.5, -2.5),
        ] {
            summon_ambusher(ctx, entry, AMBUSH_B[0] + dx, AMBUSH_B[1] + dy, AMBUSH_B[2]);
        }
    } else if ctx.movement_point_id == cfg.complete_wp {
        talk(ctx, me, cfg.says[5]);
        let player = with_state(me, |st| {
            st.set_flag(CAPTIVE_FLAG_COMPLETE, true);
            st.set_flag(CAPTIVE_FLAG_ESCORTING, false);
            st.guid_slots[0]
        });
        if !player.is_empty() {
            ctx.push_action(Act::AreaExploredOrEventHappens {
                player,
                quest_id: cfg.quest_id,
            });
        }
    }
}

fn captive_just_summoned(ctx: &mut Ctx, cfg: CaptiveConfig) {
    let Some(summoned) = ctx.actor.as_ref() else {
        return;
    };
    let (me, sguid, sentry, pos) = (
        ctx.creature.guid,
        summoned.guid,
        summoned.entry,
        ctx.creature.position,
    );
    if sentry == NPC_MURK_BRUTE {
        let speaker = if cfg.ambushers_speak { sguid } else { me };
        talk(ctx, speaker, cfg.says[1]);
    } else if sentry == NPC_MURK_PUTRIFIER
        && cfg.ambushers_speak
        && with_state(me, |st| {
            let due = st.has_flag(CAPTIVE_FLAG_AWAIT_PUTRIFIER_REPLY);
            st.set_flag(CAPTIVE_FLAG_AWAIT_PUTRIFIER_REPLY, false);
            due
        })
    {
        talk(ctx, sguid, cfg.says[3]);
    }
    if !matches!(
        sentry,
        NPC_MURK_RAIDER | NPC_MURK_BRUTE | NPC_MURK_SCAVENGER | NPC_MURK_PUTRIFIER
    ) {
        return;
    }
    ctx.push_action(Act::SetWalk {
        target: sguid,
        walk: false,
    });
    move_point(ctx, sguid, 0, Position::xyz(pos.x, pos.y, pos.z));
    start_attack(ctx, sguid, me);
}

fn captive_quest_accept(ctx: &mut Ctx, cfg: CaptiveConfig) {
    let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) else {
        return;
    };
    let (me, pguid) = (ctx.creature.guid, p.guid);
    with_state(me, |st| {
        st.set_flag(CAPTIVE_FLAG_ESCORTING, true);
        st.set_flag(CAPTIVE_FLAG_COMPLETE, false);
        st.set_flag(CAPTIVE_FLAG_AWAIT_PUTRIFIER_REPLY, false);
        st.guid_slots[0] = pguid;
    });
    ctx.push_action(Act::SetStandState {
        target: me,
        stand_state: UnitStandStateType::Stand as u8,
    });
    ctx.push_action(Act::SetFaction {
        target: me,
        faction_id: cfg.faction_id,
    });
    ctx.push_action(Act::StartWaypoint {
        target: me,
        path_id: cfg.path_id,
        repeat: false,
    });
    talk(ctx, me, cfg.says[0]);
    for (entry, dx, dy) in [
        (cfg.ambush_a_entries[0], 2.5, -2.5),
        (cfg.ambush_a_entries[1], -2.5, 2.5),
        (cfg.ambush_a_entries[2], 0.0, 0.0),
    ] {
        summon_ambusher(ctx, entry, AMBUSH_A[0] + dx, AMBUSH_A[1] + dy, AMBUSH_A[2]);
    }
}

fn captive_update_ai(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let (me, diff) = (ctx.creature.guid, ctx.diff_ms);
    let cached = with_state(me, |st| st.guid_slots[1]);
    let Some(victim) = resolve_victim(ctx, cached) else {
        return;
    };
    let low_hp = ctx.creature.max_health > 0
        && ctx.creature.health.saturating_mul(100) < ctx.creature.max_health.saturating_mul(30);
    let (cast_cl, cast_heal, cast_fs) = with_state(me, |st| {
        if !st.has_flag(CAPTIVE_FLAG_INIT) {
            st.set_flag(CAPTIVE_FLAG_INIT, true);
            (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (1_000, 0, 6_000);
        }
        let mut tick = |slot: usize, lo: u32, hi: u32| {
            if st.u32_slots[slot] <= diff {
                st.u32_slots[slot] = rng_range(lo, hi);
                true
            } else {
                st.u32_slots[slot] -= diff;
                false
            }
        };
        let cl = tick(0, 7_000, 14_000);
        let heal = low_hp && tick(1, 5_000, 5_000);
        let fs = tick(2, 7_500, 15_000);
        (cl, heal, fs)
    });
    if cast_cl {
        cast(ctx, me, victim, SPELL_CHAIN_LIGHTNING, false);
    }
    if cast_heal {
        cast(ctx, me, me, SPELL_HEALING_WAVE, false);
    }
    if cast_fs {
        cast(ctx, me, victim, SPELL_FROST_SHOCK, false);
    }
}

fn captive_dispatch(ctx: &mut Ctx, hook: CH, cfg: CaptiveConfig) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => with_state(me, |st| {
            st.set_flag(CAPTIVE_FLAG_INIT, true);
            (st.u32_slots[0], st.u32_slots[1], st.u32_slots[2]) = (1_000, 0, 6_000);
        }),
        CH::JustEngagedWith => {
            if let Some(v) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) {
                with_state(me, |st| st.guid_slots[1] = v);
            }
            cast(ctx, me, me, SPELL_EARTHBIND_TOTEM, false);
        }
        CH::JustDied => {
            let (escorting, complete, player) = with_state(me, |st| {
                let (esc, comp) = (
                    st.has_flag(CAPTIVE_FLAG_ESCORTING),
                    st.has_flag(CAPTIVE_FLAG_COMPLETE),
                );
                st.set_flag(CAPTIVE_FLAG_ESCORTING, false);
                (esc, comp, st.guid_slots[0])
            });
            if escorting && !complete && !player.is_empty() {
                ctx.push_action(Act::FailQuest {
                    player,
                    quest_id: cfg.quest_id,
                });
            }
        }
        CH::WaypointReached => captive_waypoint(ctx, cfg),
        CH::JustSummoned => captive_just_summoned(ctx, cfg),
        CH::SpellHitTarget => {
            if ctx.spell_id == SPELL_CHAIN_LIGHTNING && rng_range(0, cfg.lightning_denom - 1) == 0 {
                talk(ctx, me, cfg.says[4]);
            }
            if ctx.spell_id == SPELL_FROST_SHOCK
                && let Some(say_shock) = cfg.say_shock
                && rng_range(0, 29) == 0
            {
                talk(ctx, me, say_shock);
            }
        }
        CH::UpdateAi => captive_update_ai(ctx),
        CH::QuestAccept if ctx.quest_id == cfg.quest_id => captive_quest_accept(ctx, cfg),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn npc_maghar_captive(ctx: &mut Ctx, hook: CH) {
    captive_dispatch(ctx, hook, MAGHAR_CFG);
}

fn npc_kurenai_captive(ctx: &mut Ctx, hook: CH) {
    captive_dispatch(ctx, hook, KURENAI_CFG);
}

fn health_below_pct_damaged(hp: u64, max_hp: u64, dmg: u64, pct: u64) -> bool {
    hp > dmg && max_hp > 0 && (hp - dmg).saturating_mul(100) < max_hp.saturating_mul(pct)
}

fn banner_just_engaged(ctx: &mut Ctx) {
    let (me, entry) = (ctx.creature.guid, ctx.creature.entry);
    let victim = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
    with_state(me, |st| {
        st.set_flag(BANNER_FLAG_IS_BANNER_AI, true);
        st.set_flag(BANNER_FLAG_USED_ONCE, false);
        st.guid_slots[0] = victim;
        st.clear_events();
        match entry {
            NPC_KIL_SORROW_SPELLBINDER => {
                st.u32_slots[0] = 20_000;
                st.schedule_event(EV_ARCANE_MISSILES, 0);
                st.schedule_event(EV_CHAINS_OF_ICE, rng_range(3_000, 6_000));
            }
            NPC_KIL_SORROW_CULTIST => st.schedule_event(EV_MIND_SEAR, 4_500),
            NPC_WARMAUL_SHAMAN => {
                st.schedule_event(EV_SCORCHING_TOTEM, 2_000);
                st.schedule_event(EV_FROST_SHOCK, 6_000);
            }
            _ => {}
        }
    });
}

fn banner_update_ai(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let (me, entry, diff) = (ctx.creature.guid, ctx.creature.entry, ctx.diff_ms);
    let cached = with_state(me, |st| st.guid_slots[0]);
    let Some(victim) = resolve_victim(ctx, cached) else {
        return;
    };
    let victim_casting = ctx.apply || ctx.spell_id != 0;
    let (counterspell, due) = with_state(me, |st| {
        let mut cs = false;
        if entry == NPC_KIL_SORROW_SPELLBINDER {
            st.u32_slots[0] = st.u32_slots[0].saturating_add(diff);
            if victim_casting && st.u32_slots[0] > 25_000 {
                st.u32_slots[0] = 0;
                cs = true;
            }
        }
        let fired = st.update_events(diff);
        for &ev in &fired {
            match ev {
                EV_ARCANE_MISSILES => st.schedule_event(ev, rng_range(2_400, 3_800)),
                EV_CHAINS_OF_ICE => st.schedule_event(ev, rng_range(20_000, 25_000)),
                EV_MIND_SEAR => st.schedule_event(ev, rng_range(7_000, 11_000)),
                EV_FROST_SHOCK => st.schedule_event(ev, 12_000),
                _ => {}
            }
        }
        (cs, fired)
    });
    if counterspell {
        cast(ctx, me, victim, SPELL_COUNTERSPELL, false);
    }
    for ev in due {
        match ev {
            EV_ARCANE_MISSILES => cast(ctx, me, victim, SPELL_ARCANE_MISSILES, false),
            EV_CHAINS_OF_ICE => cast(ctx, me, victim, SPELL_CHAINS_OF_ICE, true),
            EV_MIND_SEAR => cast(ctx, me, victim, SPELL_MIND_SEAR, false),
            EV_SCORCHING_TOTEM => cast(ctx, me, me, SPELL_SCORCHING_TOTEM, false),
            EV_FROST_SHOCK => cast(ctx, me, victim, SPELL_FROST_SHOCK, false),
            _ => {}
        }
    }
}

fn banner_damage_taken(ctx: &mut Ctx) {
    let (me, entry) = (ctx.creature.guid, ctx.creature.entry);
    let threshold = match entry {
        NPC_KIL_SORROW_SPELLBINDER => 15,
        NPC_KIL_SORROW_DEATHSWORN | NPC_WARMAUL_SHAMAN => 50,
        NPC_GISELDA_THE_CRONE => 65,
        _ => return,
    };
    if !health_below_pct_damaged(
        ctx.creature.health,
        ctx.creature.max_health,
        u64::from(ctx.damage),
        threshold,
    ) {
        return;
    }
    let (first, cached) = with_state(me, |st| {
        st.set_flag(BANNER_FLAG_IS_BANNER_AI, true);
        let fresh = !st.has_flag(BANNER_FLAG_USED_ONCE);
        st.set_flag(BANNER_FLAG_USED_ONCE, true);
        (fresh, st.guid_slots[0])
    });
    if !first {
        return;
    }
    match entry {
        NPC_KIL_SORROW_SPELLBINDER => note(ctx, "flee_for_assistance", format!("creature={me}")),
        NPC_KIL_SORROW_DEATHSWORN => {
            if let Some(v) = resolve_victim(ctx, cached) {
                cast(ctx, me, v, SPELL_BLOODTHIRST, false);
            }
        }
        NPC_GISELDA_THE_CRONE => {
            if let Some(v) = resolve_victim(ctx, cached) {
                cast(ctx, me, v, SPELL_GISELDA_TRANSFORM_DND, false);
            }
        }
        NPC_WARMAUL_SHAMAN => cast(ctx, me, me, SPELL_SHAMAN_HEALING_WAVE, false),
        _ => {}
    }
}

/// C++ `npc_nagrand_banner` (`zone_nagrand.cpp:433-696`).
fn npc_nagrand_banner(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => with_state(me, |st| {
            st.set_flag(BANNER_FLAG_IS_BANNER_AI, true);
            st.clear_events();
            if ctx.creature.entry == NPC_KIL_SORROW_SPELLBINDER {
                st.u32_slots[0] = 20_000;
            }
        }),
        CH::JustEngagedWith => banner_just_engaged(ctx),
        CH::SpellHit
            if matches!(
                ctx.spell_id,
                SPELL_PLANT_WARMAUL_OGRE_BANNER | SPELL_PLANT_KIL_SORROW_BANNER
            ) =>
        {
            with_state(me, |st| {
                st.set_flag(BANNER_FLAG_IS_BANNER_AI, true);
                st.set_flag(BANNER_FLAG_BANNERED, true);
            });
        }
        CH::WaypointReached => {
            let path_id = if ctx.data_id == 0 {
                ctx.movement_type
            } else {
                ctx.data_id
            };
            if path_id != PATH_NAGRAND_BANNER {
                return;
            }
            let emote_id = match ctx.movement_point_id {
                11 => EMOTE_ONESHOT_APPLAUD,
                4 | 8 => EMOTE_ONESHOT_TALK,
                10 => EMOTE_ONESHOT_POINT,
                3 | 7 => EMOTE_STATE_USE_STANDING,
                _ => return,
            };
            emote(ctx, me, emote_id);
        }
        CH::UpdateAi => banner_update_ai(ctx),
        CH::DamageTaken => banner_damage_taken(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

const BANNER_ENTRIES: [u32; 7] = [
    NPC_KIL_SORROW_SPELLBINDER,
    NPC_KIL_SORROW_CULTIST,
    NPC_KIL_SORROW_DEATHSWORN,
    NPC_GISELDA_THE_CRONE,
    NPC_WARMAUL_REAVER,
    NPC_WARMAUL_SHAMAN,
    NPC_ZORBO_THE_ADVISOR,
];

/// C++ `condition_nagrand_banner` registered under exact `TrinityCore` 3.4.3
/// `ScriptName` `"conditition_nagrand_banner"` (`zone_nagrand.cpp:698-713`).
fn condition_nagrand_banner(ctx: &mut CondCtx) -> bool {
    let unit = ctx.target.as_ref().unwrap_or(&ctx.source);
    if !unit.is_creature || unit.guid.is_empty() {
        return false;
    }
    let known = BANNER_ENTRIES.contains(&unit.entry);
    if let Some(st) = get_state(unit.guid) {
        return (st.has_flag(BANNER_FLAG_IS_BANNER_AI) || known)
            && !st.has_flag(BANNER_FLAG_BANNERED);
    }
    known
}

pub(super) fn register_hellfire_barrage_and_nagrand(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DamageTaken as Dt, DoAction as Da, JustAppeared as Ja, JustDied as Jd,
        JustEngagedWith as Je, JustSummoned as Js, MoveInLineOfSight as Los, QuestAccept as Qa,
        Reset as Rs, SetData as Sd, SetGuidData as Sg, SpellHit as Sh, SpellHitTarget as Sht,
        UpdateAi as Ua, WaypointReached as Wr,
    };
    let captive: &[CH] = &[Rs, Ja, Je, Jd, Wr, Js, Sht, Ua, Qa, Cr];
    let entries: [(&'static str, &[CH], fn(&mut Ctx, CH)); 6] = [
        (
            "npc_watch_commander_leonus",
            &[Sd, Da, Sg, Los, Ua, Rs, Cr],
            npc_watch_commander_leonus,
        ),
        (
            "npc_infernal_rain_hellfire",
            &[Sg, Sd, Ua, Cr],
            npc_infernal_rain_hellfire,
        ),
        ("npc_fear_controller", &[Sd, Ua, Cr], npc_fear_controller),
        ("npc_maghar_captive", captive, npc_maghar_captive),
        ("npc_kurenai_captive", captive, npc_kurenai_captive),
        (
            "npc_nagrand_banner",
            &[Rs, Ja, Je, Sh, Wr, Ua, Dt, Cr],
            npc_nagrand_banner,
        ),
    ];
    for (n, h, f) in entries {
        reg.register_creature_script(n, CreatureScriptHandlerLikeCpp::new(h, f));
    }
    reg.register_condition_script(
        "conditition_nagrand_banner",
        ConditionScriptHandlerLikeCpp::new(condition_nagrand_banner),
    );
}
