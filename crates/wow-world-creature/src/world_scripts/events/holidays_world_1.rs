// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell holiday/event `WorldScript` ports from `TrinityCore` 3.4.3
//! `src/server/scripts/Events/`:
//! - `darkmoon_faire.cpp` + `fireworks_show.cpp` (in `holidays_world_2.rs`)
//! - `lunar_festival.cpp`: `npc_firework`, `npc_omen`, `npc_giant_spotlight`
//! - `zalazane_fall.cpp`: `npc_tiger_matriarch_credit`, `npc_tiger_matriarch`,
//!   `npc_troll_volunteer`

use std::f32::consts::{FRAC_PI_2, PI};

use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_2d_like_cpp as dist_2d,
    distance_3d_like_cpp as dist_3d, with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range, world_script_rng_u32_like_cpp as rng_u32,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
};

/// Exact set of all `9` non-spell holiday/event `ScriptName`s across
/// `darkmoon_faire.cpp`, `fireworks_show.cpp`, `lunar_festival.cpp`, and
/// `zalazane_fall.cpp` in exact C++ registration order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_HOLIDAYS: &[&str] = &[
    "npc_selina_dourman",
    "at_darkmoon_faire_entrance",
    "go_cheer_speaker",
    "npc_firework",
    "npc_omen",
    "npc_giant_spotlight",
    "npc_tiger_matriarch_credit",
    "npc_tiger_matriarch",
    "npc_troll_volunteer",
];

const POINT_MOTION_TYPE: u32 = 8;
const REACT_PASSIVE: u8 = 0;

// ---- Lunar Festival (`lunar_festival.cpp:28-85, 300-313`) ----
const NPC_OMEN: u32 = 15_467;
const NPC_MINION_OF_OMEN: u32 = 15_466;
const NPC_CLUSTER_ELUNE: u32 = 15_918;
const SPELL_LUNAR_FORTUNE: u32 = 26_522;
const ANIM_GO_LAUNCH_FIREWORK: u32 = 3;
const ZONE_MOONGLADE: u32 = 493;
const GO_FIREWORK_LAUNCHERS: [u32; 3] = [180_771, 180_868, 180_850];
const GO_CLUSTER_LAUNCHERS: [u32; 4] = [180_772, 180_859, 180_869, 180_874];

/// `(rocket_npc, cluster_npc, rocket_spell, rocket_go)` tuples for all 12 Lunar
/// Festival rocket/cluster variants (indices `0..6` are rolled by `NPC_CLUSTER_ELUNE`).
const FIREWORK_TABLE: [(u32, u32, u32, u32); 12] = [
    (15_879, 15_872, 26_344, 180_854), // Blue
    (15_880, 15_874, 26_345, 180_855), // Green
    (15_881, 15_875, 26_346, 180_856), // Purple
    (15_882, 15_873, 26_347, 180_851), // Red
    (15_883, 15_877, 26_349, 180_858), // Yellow
    (15_884, 15_876, 26_348, 180_857), // White
    (15_885, 15_911, 26_351, 180_861), // Big Blue
    (15_886, 15_912, 26_352, 180_862), // Big Green
    (15_887, 15_913, 26_353, 180_863), // Big Purple
    (15_888, 15_914, 26_354, 180_860), // Big Red
    (15_889, 15_916, 26_356, 180_865), // Big Yellow
    (15_890, 15_915, 26_355, 180_864), // Big White
];

const SPELL_OMEN_CLEAVE: u32 = 15_284;
const SPELL_OMEN_STARFALL: u32 = 26_540;
const SPELL_OMEN_SUMMON_SPOTLIGHT: u32 = 26_392;
const SPELL_ELUNE_CANDLE: u32 = 26_374;
const GO_ELUNE_TRAP_1: u32 = 180_876;
const GO_ELUNE_TRAP_2: u32 = 180_877;
const EVENT_CAST_CLEAVE: u32 = 1;
const EVENT_CAST_STARFALL: u32 = 2;
const EVENT_SPOTLIGHT_DESPAWN: u32 = 3;

// ---- Zalazane's Fall (`zalazane_fall.cpp:29-95, 246-249`) ----
const SAY_MATRIARCH_AGGRO: u8 = 0;
const SAY_VOLUNTEER_START: u8 = 0;
const SAY_VOLUNTEER_END: u8 = 1;
const SPELL_SUMMON_MATRIARCH: u32 = 75_187;
const SPELL_NO_SUMMON_AURA: u32 = 75_213;
const SPELL_DETECT_INVIS: u32 = 75_180;
const SPELL_SUMMON_ZENTABRA_TRIGGER: u32 = 75_212;
const SPELL_POUNCE: u32 = 61_184;
const SPELL_FURIOUS_BITE: u32 = 75_164;
const SPELL_SUMMON_ZENTABRA: u32 = 75_181;
const SPELL_SPIRIT_OF_THE_TIGER_RIDER: u32 = 75_166;
const SPELL_EJECT_PASSENGERS: u32 = 50_630;
const SPELL_VOLUNTEER_AURA: u32 = 75_076;
const SPELL_PETACT_AURA: u32 = 74_071;
const SPELL_QUEST_CREDIT: u32 = 75_106;
const SPELL_MOUNTING_CHECK: u32 = 75_420;
const SPELL_TURNIN: u32 = 73_953;
const SPELL_AOE_TURNIN: u32 = 75_107;
const NPC_TIGER_VEHICLE: u32 = 40_305;
const NPC_URUZIN: u32 = 40_253;
const EVENT_CHECK_SUMMON_AURA: u32 = 1;
const EVENT_POUNCE: u32 = 2;
const EVENT_NOSUMMON: u32 = 3;
const POINT_URUZIN: u32 = 4_026_400;

const VOLUNTEER_MOUNT_MODELS: [u32; 4] = [6471, 6473, 6469, 6472];
const TROLL_MODELS: [u32; 40] = [
    11_665, 11_734, 11_750, 12_037, 12_038, 12_042, 12_049, 12_849, 13_529, 14_759, 15_570, 15_701,
    15_702, 1882, 1897, 1976, 2025, 27_286, 2734, 2735, 4084, 4085, 4087, 4089, 4231, 4357, 4358,
    4360, 4361, 4362, 4363, 4370, 4532, 4537, 4540, 4610, 6839, 7037, 9767, 9768,
];

fn cast(ctx: &mut Ctx, caster: ObjectGuid, target: ObjectGuid, spell: u32, triggered: bool) {
    ctx.push_action(Act::cast_spell(caster, target, spell, triggered));
}

fn talk(ctx: &mut Ctx, speaker: ObjectGuid, text_id: u8, target: Option<ObjectGuid>) {
    ctx.push_action(Act::Talk {
        speaker,
        text_id,
        target,
    });
}

fn despawn_self(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
    let _ = cleanup_state(me);
}

fn move_point(ctx: &mut Ctx, point_id: u32, destination: Position) {
    ctx.push_action(Act::MovePoint {
        target: ctx.creature.guid,
        point_id,
        destination,
    });
}

fn start_attack(ctx: &mut Ctx, attacker: ObjectGuid, victim: ObjectGuid) {
    ctx.push_action(Act::StartAttack { attacker, victim });
}

fn init_event(me: ObjectGuid, ev: u32, delay_ms: u32) {
    with_state(me, |st| {
        st.set_flag(0, true);
        st.clear_events();
        st.schedule_event(ev, delay_ms);
    });
}

fn rand_norm() -> f32 {
    (f64::from(rng_u32()) / f64::from(u32::MAX)) as f32
}

fn firework_cluster_go_id(entry: u32) -> u32 {
    if entry == NPC_CLUSTER_ELUNE {
        FIREWORK_TABLE[rng_range(0, 5) as usize].3
    } else {
        FIREWORK_TABLE
            .iter()
            .find(|&&(_, c, _, _)| c == entry)
            .map_or(0, |&(_, _, _, go)| go)
    }
}

fn resolve_firework_launcher(ctx: &Ctx, is_cluster: bool) -> Option<(ObjectGuid, f32)> {
    let is_launcher = |e: u32| {
        if is_cluster {
            GO_CLUSTER_LAUNCHERS.contains(&e)
        } else {
            GO_FIREWORK_LAUNCHERS.contains(&e)
        }
    };
    let me_pos = ctx.creature.position;
    if let Some(a) = &ctx.actor
        && is_launcher(a.entry)
    {
        return (dist_3d(me_pos, a.position) <= 0.5).then_some((a.guid, a.position.orientation));
    }
    with_state(ctx.creature.guid, |st| {
        is_launcher(st.u32_slots[0]).then_some((st.guid_slots[0], me_pos.orientation))
    })
}

fn npc_firework_reset(ctx: &mut Ctx) {
    let me = &ctx.creature;
    let (me_guid, me_entry, me_pos, me_zone, me_map) =
        (me.guid, me.entry, me.position, me.zone_id, me.map_id);
    let is_cluster = !FIREWORK_TABLE.iter().any(|&(r, _, _, _)| r == me_entry);
    let Some((launcher_guid, launcher_orient)) = resolve_firework_launcher(ctx, is_cluster) else {
        return;
    };
    let orient = launcher_orient + FRAC_PI_2;
    ctx.push_action(Act::CustomNote {
        tag: "go_custom_anim",
        detail: format!("go={launcher_guid} anim={ANIM_GO_LAUNCH_FIREWORK}"),
    });
    if !is_cluster {
        let spell = FIREWORK_TABLE
            .iter()
            .find(|&&(r, _, _, _)| r == me_entry)
            .map_or(0, |&(_, _, sp, _)| sp);
        if spell != 0 {
            let pos = Position::new(me_pos.x, me_pos.y, me_pos.z, orient);
            ctx.push_action(Act::cast_spell_at(me_guid, pos, spell, true));
        }
        return;
    }
    let omen_pos = Position::new(7558.993, -2839.999, 450.0214, 4.46);
    let in_moonglade = me_zone == ZONE_MOONGLADE || (me_zone == 0 && me_map == 1);
    let omen_present = with_state(me_guid, |st| st.u32_slots[1] != 0);
    if in_moonglade && !omen_present && dist_2d(me_pos, omen_pos) <= 100.0 {
        match rng_range(0, 9) {
            0..=3 => {
                let dx = rand_norm().mul_add(10.0, -5.0);
                let dy = rand_norm().mul_add(10.0, -5.0);
                ctx.push_action(Act::SummonCreature {
                    summoner: me_guid,
                    entry: NPC_MINION_OF_OMEN,
                    position: Position::new(me_pos.x + dx, me_pos.y + dy, me_pos.z, 0.0),
                    despawn_ms: 20_000,
                    summon_type: TempSummonType::CorpseTimedDespawn as u8,
                });
            }
            9 => ctx.push_action(Act::SummonCreature {
                summoner: me_guid,
                entry: NPC_OMEN,
                position: omen_pos,
                despawn_ms: 0,
                summon_type: TempSummonType::ManualDespawn as u8,
            }),
            _ => {}
        }
    }
    if me_entry == NPC_CLUSTER_ELUNE {
        cast(ctx, me_guid, me_guid, SPELL_LUNAR_FORTUNE, false);
    }
    for idx in 0..4u8 {
        let entry = firework_cluster_go_id(me_entry);
        if entry != 0 {
            let dx = if idx % 2 == 0 { 0.7 } else { -0.7 };
            let dy = if idx > 1 { 0.7 } else { -0.7 };
            let position = Position::new(me_pos.x + dx, me_pos.y + dy, me_pos.z + 4.0, orient);
            ctx.push_action(Act::SpawnGameObject {
                summoner: me_guid,
                entry,
                position,
                despawn_secs: 1,
            });
        }
    }
}

/// C++ `npc_firework` (`lunar_festival.cpp:87-294`).
fn npc_firework(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => npc_firework_reset(ctx),
        CH::SetData => with_state(me, |st| match ctx.data_id {
            1 => st.u32_slots[0] = ctx.data_value,
            2 => st.u32_slots[1] = ctx.data_value,
            _ => {}
        }),
        CH::SetGuidData => with_state(me, |st| match ctx.data_id {
            1 => st.guid_slots[0] = ctx.data_guid,
            2 => st.guid_slots[1] = ctx.data_guid,
            _ => {}
        }),
        CH::JustSummoned => {
            if let Some(s) = &ctx.actor
                && s.entry == NPC_MINION_OF_OMEN
            {
                let attacker = s.guid;
                let victim = with_state(me, |st| st.guid_slots[1]);
                if !victim.is_empty() {
                    start_attack(ctx, attacker, victim);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn npc_omen_update_ai(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let me = ctx.creature.guid;
    let actor_guid = ctx.actor.as_ref().map(|a| a.guid);
    let (due, fallback) = with_state(me, |st| {
        let events = st.update_events(ctx.diff_ms);
        for &ev in &events {
            if ev == EVENT_CAST_CLEAVE {
                st.schedule_event(ev, rng_range(8_000, 10_000));
            } else if ev == EVENT_CAST_STARFALL {
                st.schedule_event(ev, rng_range(14_000, 16_000));
            }
        }
        (events, st.guid_slots[0])
    });
    let Some(target) = actor_guid
        .filter(|g| !g.is_empty())
        .or_else(|| (!fallback.is_empty()).then_some(fallback))
    else {
        return;
    };
    for ev in due {
        let spell = match ev {
            EVENT_CAST_CLEAVE => SPELL_OMEN_CLEAVE,
            EVENT_CAST_STARFALL => SPELL_OMEN_STARFALL,
            _ => continue,
        };
        cast(ctx, me, target, spell, false);
    }
}

fn npc_omen_movement_inform(ctx: &mut Ctx) {
    if ctx.movement_type != POINT_MOTION_TYPE || ctx.movement_point_id != 1 {
        return;
    }
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    ctx.push_action(Act::CustomNote {
        tag: "set_home_position",
        detail: format!("{me} {:.3} {:.3} {:.3}", pos.x, pos.y, pos.z),
    });
    ctx.push_action(Act::RemoveUnitFlags {
        target: me,
        flags: UnitFlags::IMMUNE_TO_PC.bits(),
    });
    if let Some(p) = &ctx.actor
        && p.is_player
        && p.is_alive
        && dist_3d(pos, p.position) <= 40.0
    {
        let victim = p.guid;
        start_attack(ctx, me, victim);
    }
}

/// C++ `npc_omen` (`lunar_festival.cpp:315-382`).
fn npc_omen(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            ctx.push_action(Act::SetUnitFlags {
                target: me,
                flags: UnitFlags::IMMUNE_TO_PC.bits(),
            });
            move_point(ctx, 1, Position::xyz(7549.977, -2855.137, 456.9678));
        }
        CH::MovementInform => npc_omen_movement_inform(ctx),
        CH::JustEngagedWith => {
            let victim = ctx.actor.as_ref().map_or(ObjectGuid::EMPTY, |a| a.guid);
            with_state(me, |st| {
                st.clear_events();
                st.guid_slots[0] = victim;
                st.schedule_event(EVENT_CAST_CLEAVE, rng_range(3_000, 5_000));
                st.schedule_event(EVENT_CAST_STARFALL, rng_range(8_000, 10_000));
            });
        }
        CH::JustDied => {
            cast(ctx, me, me, SPELL_OMEN_SUMMON_SPOTLIGHT, false);
            with_state(me, |st| st.clear_events());
        }
        CH::SpellHit if ctx.spell_id == SPELL_ELUNE_CANDLE => {
            if ctx.creature.has_aura(SPELL_OMEN_STARFALL) {
                ctx.push_action(Act::remove_aura(me, SPELL_OMEN_STARFALL, None));
            }
            with_state(me, |st| {
                st.reschedule_event(EVENT_CAST_STARFALL, rng_range(14_000, 16_000));
            });
        }
        CH::UpdateAi => npc_omen_update_ai(ctx),
        CH::Reset => with_state(me, |st| {
            st.clear_events();
            st.guid_slots[0] = ObjectGuid::EMPTY;
        }),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_giant_spotlight` (`lunar_festival.cpp:384-414`).
fn npc_giant_spotlight(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset | CH::JustAppeared => init_event(me, EVENT_SPOTLIGHT_DESPAWN, 300_000),
        CH::SetGuidData => with_state(me, |st| match ctx.data_id {
            1 | GO_ELUNE_TRAP_1 => st.guid_slots[0] = ctx.data_guid,
            2 | GO_ELUNE_TRAP_2 => st.guid_slots[1] = ctx.data_guid,
            3 | NPC_OMEN => st.guid_slots[2] = ctx.data_guid,
            _ => {}
        }),
        CH::UpdateAi => {
            let (due, slots) = with_state(me, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.schedule_event(EVENT_SPOTLIGHT_DESPAWN, 300_000);
                }
                let fired = st.update_events(ctx.diff_ms);
                (fired.contains(&EVENT_SPOTLIGHT_DESPAWN), st.guid_slots)
            });
            if !due {
                return;
            }
            for go_guid in [slots[0], slots[1]].into_iter().filter(|g| !g.is_empty()) {
                ctx.push_action(Act::DespawnGameObject {
                    go_guid,
                    delay_secs: 0,
                });
            }
            let pos = ctx.creature.position;
            let omen_guid = (!slots[2].is_empty()).then_some(slots[2]).or_else(|| {
                ctx.actor
                    .as_ref()
                    .filter(|a| {
                        a.entry == NPC_OMEN && !a.is_alive && dist_3d(pos, a.position) <= 5.0
                    })
                    .map(|a| a.guid)
            });
            if let Some(target) = omen_guid {
                ctx.push_action(Act::DespawnTarget {
                    target,
                    delay_ms: 0,
                });
            }
            despawn_self(ctx);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_tiger_matriarch_credit` (`zalazane_fall.cpp:97-138`).
fn npc_tiger_matriarch_credit(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => init_event(me, EVENT_CHECK_SUMMON_AURA, 2_000),
        CH::UpdateAi => {
            let due = with_state(me, |st| {
                if !st.has_flag(0) {
                    st.set_flag(0, true);
                    st.schedule_event(EVENT_CHECK_SUMMON_AURA, 2_000);
                }
                let hit = st
                    .update_events(ctx.diff_ms)
                    .contains(&EVENT_CHECK_SUMMON_AURA);
                if hit {
                    st.schedule_event(EVENT_CHECK_SUMMON_AURA, 5_000);
                }
                hit
            });
            let pos = ctx.creature.position;
            let Some(a) = due
                .then_some(ctx.actor.as_ref())
                .flatten()
                .filter(|a| dist_3d(pos, a.position) <= 15.0)
            else {
                return;
            };
            let summoner = if a.is_player {
                a.vehicle_guid
                    .is_some_and(|v| !v.is_empty() && v.entry() == NPC_TIGER_VEHICLE)
                    .then_some(a.guid)
            } else if a.is_creature && a.entry == NPC_TIGER_VEHICLE {
                a.owner_guid.filter(|g| !g.is_empty())
            } else {
                None
            };
            let Some(summoner) = summoner.filter(|_| {
                !a.has_aura(SPELL_NO_SUMMON_AURA)
                    && !a.has_aura(SPELL_SUMMON_ZENTABRA_TRIGGER)
                    && !a.in_combat
            }) else {
                return;
            };
            cast(ctx, me, summoner, SPELL_NO_SUMMON_AURA, true);
            cast(ctx, me, summoner, SPELL_DETECT_INVIS, true);
            cast(ctx, summoner, summoner, SPELL_SUMMON_MATRIARCH, true);
            talk(ctx, me, SAY_MATRIARCH_AGGRO, Some(summoner));
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn push_matriarch_aura_cleanup(ctx: &mut Ctx, veh_summoner: ObjectGuid) {
    for spell_id in [
        SPELL_NO_SUMMON_AURA,
        SPELL_DETECT_INVIS,
        SPELL_SPIRIT_OF_THE_TIGER_RIDER,
        SPELL_SUMMON_ZENTABRA_TRIGGER,
    ] {
        ctx.push_action(Act::remove_aura(veh_summoner, spell_id, None));
    }
}

fn npc_tiger_matriarch_update_ai(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let me = ctx.creature.guid;
    let (tiger, cached, due) = with_state(me, |st| {
        let tiger = st.guid_slots[0];
        if tiger.is_empty() {
            return (ObjectGuid::EMPTY, ObjectGuid::EMPTY, Vec::new());
        }
        let fired = st.update_events(ctx.diff_ms);
        for &ev in &fired {
            if ev == EVENT_POUNCE {
                st.schedule_event(ev, 30_000);
            } else if ev == EVENT_NOSUMMON {
                st.schedule_event(ev, 50_000);
            }
        }
        (tiger, st.guid_slots[1], fired)
    });
    if tiger.is_empty() {
        return;
    }
    let victim = ctx.actor.as_ref().map_or(tiger, |a| a.guid);
    let summoner = ctx
        .actor
        .as_ref()
        .and_then(|a| {
            if a.guid == tiger {
                a.owner_guid.filter(|g| !g.is_empty())
            } else if a.is_player {
                Some(a.guid)
            } else {
                None
            }
        })
        .or_else(|| (!cached.is_empty()).then_some(cached));
    for ev in due {
        if ev == EVENT_POUNCE {
            cast(ctx, me, victim, SPELL_POUNCE, false);
        } else if ev == EVENT_NOSUMMON
            && let Some(target) = summoner
        {
            cast(ctx, me, target, SPELL_NO_SUMMON_AURA, true);
        }
    }
}

fn npc_tiger_matriarch_damage_taken(ctx: &mut Ctx) {
    let Some((atk_guid, owner)) = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_creature)
        .and_then(|a| a.owner_guid.filter(|g| !g.is_empty()).map(|o| (a.guid, o)))
    else {
        return;
    };
    let (hp, max_hp) = (ctx.creature.health, ctx.creature.max_health);
    if max_hp == 0 || hp.saturating_mul(100) >= max_hp.saturating_mul(20) {
        return;
    }
    let target = ctx.creature.guid;
    ctx.damage = 0;
    let flags = UnitFlags::NON_ATTACKABLE.bits();
    ctx.push_action(Act::SetUnitFlags { target, flags });
    cast(ctx, owner, owner, SPELL_SUMMON_ZENTABRA_TRIGGER, true);
    cast(ctx, owner, owner, SPELL_SUMMON_ZENTABRA, true);
    cast(ctx, atk_guid, atk_guid, SPELL_EJECT_PASSENGERS, true);
    push_matriarch_aura_cleanup(ctx, owner);
    despawn_self(ctx);
}

/// C++ `npc_tiger_matriarch` (`zalazane_fall.cpp:140-242`).
fn npc_tiger_matriarch(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustEngagedWith => with_state(me, |st| {
            st.clear_events();
            st.schedule_event(EVENT_POUNCE, 100);
            st.schedule_event(EVENT_NOSUMMON, 50_000);
        }),
        CH::IsSummonedBy => {
            let Some((summoner, tiger)) =
                ctx.actor.as_ref().filter(|a| a.is_player).and_then(|s| {
                    s.vehicle_guid
                        .filter(|g| !g.is_empty())
                        .map(|t| (s.guid, t))
                })
            else {
                return;
            };
            with_state(me, |st| {
                (st.guid_slots[0], st.guid_slots[1]) = (tiger, summoner);
            });
            start_attack(ctx, me, tiger);
            cast(ctx, me, me, SPELL_FURIOUS_BITE, false);
        }
        CH::KilledUnit => {
            let Some(owner) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_creature)
                .and_then(|v| v.owner_guid.filter(|g| !g.is_empty()))
            else {
                return;
            };
            push_matriarch_aura_cleanup(ctx, owner);
            despawn_self(ctx);
        }
        CH::DamageTaken => npc_tiger_matriarch_damage_taken(ctx),
        CH::UpdateAi => npc_tiger_matriarch_update_ai(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn troll_volunteer_reset(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    with_state(me, |st| st.set_flag(0, false));
    cast(ctx, me, me, SPELL_VOLUNTEER_AURA, true);
    cast(ctx, me, me, SPELL_MOUNTING_CHECK, true);
    cast(ctx, me, me, SPELL_PETACT_AURA, false);
    ctx.push_action(Act::SetReactState {
        target: me,
        react_state: REACT_PASSIVE,
    });
    talk(ctx, me, SAY_VOLUNTEER_START, None);
}

fn troll_volunteer_spell_hit(ctx: &mut Ctx) {
    let Some(caster) = ctx
        .actor
        .as_ref()
        .filter(|c| c.entry == NPC_URUZIN && ctx.spell_id == SPELL_AOE_TURNIN)
    else {
        return;
    };
    let me = ctx.creature.guid;
    let first = with_state(me, |st| {
        let was = st.has_flag(0);
        st.set_flag(0, true);
        !was
    });
    if !first {
        return;
    }
    let pos = caster.position;
    cast(ctx, me, me, SPELL_TURNIN, false);
    cast(ctx, me, me, SPELL_QUEST_CREDIT, false);
    ctx.push_action(Act::remove_aura(me, SPELL_MOUNTING_CHECK, None));
    ctx.push_action(Act::Dismount { target: me });
    talk(ctx, me, SAY_VOLUNTEER_END, None);
    move_point(ctx, POINT_URUZIN, Position::xyz(pos.x, pos.y, pos.z));
}

/// C++ `npc_troll_volunteer` (`zalazane_fall.cpp:251-332`).
fn npc_troll_volunteer(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared if ctx.creature.is_alive => {
            let owner = ctx
                .creature
                .owner_guid
                .filter(|g| !g.is_empty())
                .or_else(|| ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()));
            let Some(owner) = owner else {
                return;
            };
            troll_volunteer_reset(ctx);
            let mount = VOLUNTEER_MOUNT_MODELS[rng_range(0, 3) as usize];
            with_state(me, |st| st.u32_slots[0] = mount);
            let display_id = TROLL_MODELS[rng_range(0, 39) as usize];
            ctx.push_action(Act::SetDisplayId {
                target: me,
                display_id,
            });
            if owner.is_player() {
                let angle = (rand_norm() + 1.0) * PI / 3.0 * 4.0;
                ctx.push_action(Act::MoveFollow {
                    target: me,
                    follow_target: owner,
                    distance: 5.0,
                    angle,
                });
            }
        }
        CH::Reset => troll_volunteer_reset(ctx),
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE && ctx.movement_point_id == POINT_URUZIN =>
        {
            despawn_self(ctx);
        }
        CH::SpellHit => troll_volunteer_spell_hit(ctx),
        CH::DoAction if ctx.action_id == 1 => {
            let display_id = with_state(me, |st| st.u32_slots[0]);
            if display_id != 0 {
                ctx.push_action(Act::Mount {
                    target: me,
                    display_id,
                });
            }
        }
        CH::DoAction if ctx.action_id == 2 => ctx.push_action(Act::Dismount { target: me }),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register all `9` holiday/event world scripts across `darkmoon_faire.cpp`,
/// `fireworks_show.cpp`, `lunar_festival.cpp`, and `zalazane_fall.cpp` in exact
/// C++ registration order.
pub(crate) fn register_holidays_world(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DamageTaken as Dt, DoAction as Da, IsSummonedBy as Is,
        JustAppeared as Ja, JustDied as Jd, JustEngagedWith as Je, JustSummoned as Js,
        KilledUnit as Ku, MovementInform as Mi, Reset as Rs, SetData as Sd, SetGuidData as Sg,
        SpellHit as Sh, UpdateAi as Ua,
    };
    super::holidays_world_2::register_darkmoon_and_fireworks(reg);
    let mut add = |n: &'static str, h: &[CH], f: fn(&mut Ctx, CH)| {
        reg.register_creature_script(n, CreatureScriptHandlerLikeCpp::new(h, f));
    };
    add("npc_firework", &[Rs, Sd, Sg, Js, Cr], npc_firework);
    add("npc_omen", &[Ja, Rs, Mi, Je, Jd, Sh, Ua, Cr], npc_omen);
    add(
        "npc_giant_spotlight",
        &[Rs, Ja, Sg, Ua, Cr],
        npc_giant_spotlight,
    );
    add(
        "npc_tiger_matriarch_credit",
        &[Ja, Rs, Ua, Cr],
        npc_tiger_matriarch_credit,
    );
    add(
        "npc_tiger_matriarch",
        &[Je, Is, Ku, Dt, Ua, Cr],
        npc_tiger_matriarch,
    );
    add(
        "npc_troll_volunteer",
        &[Ja, Rs, Mi, Sh, Da, Cr],
        npc_troll_volunteer,
    );
}
