// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard D / `northrend_b`, part 1):
//! - Shared helpers and unified registration for all `20` non-spell scripts
//!   across `zone_icecrown.cpp` (`5`), `zone_sholazar_basin.cpp` (`3`),
//!   `zone_storm_peaks.cpp` (`7`), and `zone_zuldrak.cpp` (`5`) in exact
//!   `AddSC_*` registration order.
//! - `zone_icecrown.cpp` (part 1, `4`): `npc_argent_valiant`,
//!   `npc_guardian_pavilion`, `npc_tournament_training_dummy`,
//!   `npc_frostbrood_skytalon`.

use std::f32::consts::PI;

use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state,
    with_world_script_state_mut_like_cpp as with_state,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
    GameObjectHookKindLikeCpp as GH, GameObjectScriptHandlerLikeCpp, WorldScriptUnitSnapLikeCpp,
};

use super::northrend_b2 as b2;
use super::northrend_b3 as b3;
use super::northrend_b4 as b4;

/// Exact set of all `20` non-spell Northrend Shard D `ScriptName`s across
/// `zone_icecrown.cpp` (`5`), `zone_sholazar_basin.cpp` (`3`),
/// `zone_storm_peaks.cpp` (`7`), and `zone_zuldrak.cpp` (`5`) in exact C++
/// `AddSC_*` registration order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_NORTHREND_B: &[&str] = &[
    "npc_argent_valiant",
    "npc_guardian_pavilion",
    "npc_tournament_training_dummy",
    "npc_blessed_banner",
    "npc_frostbrood_skytalon",
    "npc_engineer_helice",
    "npc_jungle_punch_target",
    "npc_haiphoon",
    "npc_brunnhildar_prisoner",
    "npc_freed_protodrake",
    "npc_icefang",
    "npc_hyldsmeet_protodrake",
    "npc_brann_bronzebeard_keystone",
    "npc_wild_wyrm",
    "npc_king_jokkum_vehicle",
    "npc_released_offspring_harkoa",
    "npc_crusade_recruit",
    "npc_alchemist_finklestein",
    "go_finklesteins_cauldron",
    "npc_storm_cloud",
];

pub(super) const WAYPOINT_MOTION_TYPE: u32 = 2;
pub(super) const POINT_MOTION_TYPE: u32 = 8;
pub(super) const EFFECT_MOTION_TYPE: u32 = 16;
pub(super) const FACTION_MONSTER: u32 = 14;
pub(super) const FACTION_FRIENDLY: u32 = 35;
pub(super) const FACTION_ESCORTEE_N_NEUTRAL_PASSIVE: u32 = 113;

// ---- Icecrown: Argent Valiant (`zone_icecrown.cpp:34-102`) ----
const SPELL_VALIANT_CHARGE: u32 = 63_010;
const SPELL_VALIANT_SHIELD_BREAKER: u32 = 65_147;
const SPELL_VALIANT_KILL_CREDIT: u32 = 63_049;
const FLAG_VALIANT_INIT: u8 = 0;

// ---- Icecrown: Guardian Pavilion (`zone_icecrown.cpp:108-142`) ----
const SPELL_TRESPASSER_H: u32 = 63_987;
const AREA_SUNREAVER_PAVILION: u32 = 4_676;
const AREA_SILVER_COVENANT_PAVILION: u32 = 4_677;
const SPELL_TRESPASSER_A: u32 = 63_986;

// ---- Icecrown: Tournament Training Dummy (`zone_icecrown.cpp:147-288`) ----
const NPC_CHARGE_TARGET: u32 = 33_272;
const NPC_MELEE_TARGET: u32 = 33_229;
const NPC_RANGED_TARGET: u32 = 33_243;
const SPELL_CHARGE_CREDIT: u32 = 62_658;
const SPELL_MELEE_CREDIT: u32 = 62_672;
const SPELL_RANGED_CREDIT: u32 = 62_673;
const SPELL_PLAYER_THRUST: u32 = 62_544;
const SPELL_PLAYER_BREAK_SHIELD: u32 = 62_626;
const SPELL_PLAYER_CHARGE: u32 = 62_874;
const SPELL_RANGED_DEFEND: u32 = 62_719;
const SPELL_CHARGE_DEFEND: u32 = 64_100;
const SPELL_COUNTERATTACK: u32 = 62_709;
const EVENT_DUMMY_RECAST_DEFEND: u32 = 1;
const EVENT_DUMMY_RESET: u32 = 2;
const FLAG_DUMMY_VULNERABLE: u8 = 0;
const FLAG_DUMMY_STUNNED: u8 = 1;

// ---- Icecrown: Frostbrood Skytalon (`zone_icecrown.cpp:656-725`) ----
const SPELL_SKYTALON_GRAB: u32 = 59_318;
const SPELL_SKYTALON_PING_BUNNY: u32 = 59_375;
const SPELL_SKYTALON_IMMOLATION: u32 = 54_690;
const SPELL_SKYTALON_EXPLOSION: u32 = 59_335;
const SPELL_SKYTALON_RIDE: u32 = 59_319;
const POINT_GRAB_DECOY: u32 = 1;
const POINT_FLY_AWAY: u32 = 2;
const EVENT_FLY_AWAY: u32 = 1;

pub(super) fn pos4(coords: (f32, f32, f32, f32)) -> Position {
    Position::new(coords.0, coords.1, coords.2, coords.3)
}

pub(super) fn cast(ctx: &mut Ctx, caster: ObjectGuid, target: ObjectGuid, sp: u32, trig: bool) {
    ctx.push_action(Act::cast_spell(caster, target, sp, trig));
}

pub(super) fn talk(ctx: &mut Ctx, speaker: ObjectGuid, text_id: u8, target: Option<ObjectGuid>) {
    ctx.push_action(Act::Talk {
        speaker,
        text_id,
        target,
    });
}

pub(super) fn despawn_self(ctx: &mut Ctx, delay_ms: u32) {
    let me = ctx.creature.guid;
    ctx.push_action(Act::DespawnSelf { delay_ms });
    let _ = cleanup_state(me);
}

pub(super) fn move_point(ctx: &mut Ctx, target: ObjectGuid, point_id: u32, destination: Position) {
    ctx.push_action(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}

pub(super) fn start_attack(ctx: &mut Ctx, attacker: ObjectGuid, victim: ObjectGuid) {
    ctx.push_action(Act::StartAttack { attacker, victim });
}

pub(super) fn set_faction(ctx: &mut Ctx, target: ObjectGuid, faction_id: u32) {
    ctx.push_action(Act::SetFaction { target, faction_id });
}

pub(super) fn note(ctx: &mut Ctx, tag: &'static str, detail: String) {
    ctx.push_action(Act::CustomNote { tag, detail });
}

pub(super) fn set_facing(ctx: &mut Ctx, target: ObjectGuid, orient: f32) {
    note(
        ctx,
        "set_facing",
        format!("target={target} orient={orient}"),
    );
}

pub(super) fn set_home_pos(ctx: &mut Ctx, target: ObjectGuid, pos: Position) {
    note(
        ctx,
        "set_home_position",
        format!(
            "target={target} pos=({},{},{},{})",
            pos.x, pos.y, pos.z, pos.orientation
        ),
    );
}

pub(super) fn summon(
    ctx: &mut Ctx,
    entry: u32,
    position: Position,
    despawn_ms: u32,
    summon_type: TempSummonType,
) {
    ctx.push_action(Act::SummonCreature {
        summoner: ctx.creature.guid,
        entry,
        position,
        despawn_ms,
        summon_type: summon_type as u8,
    });
}

pub(super) fn quest_event(ctx: &mut Ctx, player: ObjectGuid, quest_id: u32) {
    ctx.push_action(Act::AreaExploredOrEventHappens { player, quest_id });
}

pub(super) fn unit_entry(snap: &WorldScriptUnitSnapLikeCpp) -> u32 {
    if snap.entry == 0 {
        snap.guid.entry()
    } else {
        snap.entry
    }
}

pub(super) fn health_below_pct(health: u64, max_health: u64, pct: u32) -> bool {
    max_health > 0 && health.saturating_mul(100) < max_health.saturating_mul(u64::from(pct))
}

fn valiant_init(me: ObjectGuid) {
    with_state(me, |st| {
        (st.u32_slots[0], st.u32_slots[1]) = (7_000, 10_000);
        st.set_flag(FLAG_VALIANT_INIT, true);
    });
}

/// C++ `npc_argent_valiant` (`zone_icecrown.cpp:41-102`).
#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
fn npc_argent_valiant(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            valiant_init(me);
            move_point(ctx, me, 0, Position::xyz(8599.258, 963.951, 547.553));
            set_faction(ctx, me, FACTION_FRIENDLY);
        }
        CH::Reset => valiant_init(me),
        CH::MovementInform if ctx.movement_type == POINT_MOTION_TYPE => {
            set_faction(ctx, me, FACTION_MONSTER);
        }
        CH::DamageTaken => {
            if u64::from(ctx.damage) <= ctx.creature.health {
                return;
            }
            let Some(p_guid) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            ctx.damage = 0;
            cast(ctx, p_guid, p_guid, SPELL_VALIANT_KILL_CREDIT, true);
            set_faction(ctx, me, FACTION_FRIENDLY);
            ctx.push_action(Act::DespawnSelf { delay_ms: 5_000 });
            set_home_pos(ctx, me, ctx.creature.position);
            ctx.push_action(Act::EnterEvadeMode { target: me });
        }
        CH::UpdateAi => {
            if !ctx.creature.in_combat {
                return;
            }
            let Some(victim) = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty()) else {
                return;
            };
            let diff = ctx.diff_ms;
            let (do_charge, do_breaker) = with_state(me, |st| {
                if !st.has_flag(FLAG_VALIANT_INIT) {
                    (st.u32_slots[0], st.u32_slots[1]) = (7_000, 10_000);
                    st.set_flag(FLAG_VALIANT_INIT, true);
                }
                let charge = if st.u32_slots[0] <= diff {
                    st.u32_slots[0] = 7_000;
                    true
                } else {
                    st.u32_slots[0] -= diff;
                    false
                };
                let breaker = if st.u32_slots[1] <= diff {
                    st.u32_slots[1] = 10_000;
                    true
                } else {
                    st.u32_slots[1] -= diff;
                    false
                };
                (charge, breaker)
            });
            if do_charge {
                cast(ctx, me, victim, SPELL_VALIANT_CHARGE, false);
            }
            if do_breaker {
                cast(ctx, me, victim, SPELL_VALIANT_SHIELD_BREAKER, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_guardian_pavilion` (`zone_icecrown.cpp:117-142`).
fn npc_guardian_pavilion(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => note(
            ctx,
            "set_combat_movement",
            format!("target={me} enabled=false"),
        ),
        CH::MoveInLineOfSight => {
            let Some(who) = ctx.actor.as_ref().filter(|w| w.is_player) else {
                return;
            };
            let area = if ctx.creature.area_id != 0 {
                ctx.creature.area_id
            } else {
                who.area_id
            };
            if area != AREA_SUNREAVER_PAVILION && area != AREA_SILVER_COVENANT_PAVILION {
                return;
            }
            if !ctx.creature.is_hostile_to(who) || ctx.creature.map_id != who.map_id {
                return;
            }
            let in_back = ctx.creature.position.is_within_dist(&who.position, 5.0)
                && !ctx.creature.position.has_in_arc(&who.position, PI);
            if !in_back || who.has_aura(SPELL_TRESPASSER_H) || who.has_aura(SPELL_TRESPASSER_A) {
                return;
            }
            let (who_guid, is_horde) = (who.guid, who.team_is_horde);
            let spell = if is_horde {
                SPELL_TRESPASSER_A
            } else {
                SPELL_TRESPASSER_H
            };
            cast(ctx, who_guid, who_guid, spell, true);
        }
        _ => {}
    }
}

fn dummy_reset(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    ctx.push_action(Act::SetUnitFlags {
        target: me,
        flags: UnitFlags::STUNNED.bits(),
    });
    note(
        ctx,
        "set_controlled",
        format!("target={me} state=UNIT_STATE_STUNNED apply=true"),
    );
    with_state(me, |st| {
        st.set_flag(FLAG_DUMMY_VULNERABLE, false);
        st.set_flag(FLAG_DUMMY_STUNNED, true);
        (st.u32_slots[0], st.u32_slots[1]) = (0, 0);
        st.clear_events();
        st.schedule_event(EVENT_DUMMY_RECAST_DEFEND, 5_000);
    });
}

fn dummy_spell_hit(ctx: &mut Ctx) {
    let Some((caster_guid, caster_veh)) = ctx
        .actor
        .as_ref()
        .filter(|a| (a.is_player || a.is_creature) && !a.guid.is_empty())
        .map(|a| (a.guid, a.vehicle_guid))
    else {
        return;
    };
    let (me, entry, spell_id) = (ctx.creature.guid, unit_entry(&ctx.creature), ctx.spell_id);
    let is_vuln = with_state(me, |st| st.has_flag(FLAG_DUMMY_VULNERABLE));
    match entry {
        NPC_CHARGE_TARGET if spell_id == SPELL_PLAYER_CHARGE && is_vuln => {
            cast(ctx, me, caster_guid, SPELL_CHARGE_CREDIT, true);
        }
        NPC_MELEE_TARGET if spell_id == SPELL_PLAYER_THRUST => {
            cast(ctx, me, caster_guid, SPELL_MELEE_CREDIT, true);
            if let Some(veh_guid) = caster_veh.filter(|g| !g.is_empty()) {
                cast(ctx, me, veh_guid, SPELL_COUNTERATTACK, true);
            }
        }
        NPC_RANGED_TARGET if spell_id == SPELL_PLAYER_BREAK_SHIELD && is_vuln => {
            cast(ctx, me, caster_guid, SPELL_RANGED_CREDIT, true);
        }
        _ => {}
    }
    if spell_id == SPELL_PLAYER_BREAK_SHIELD {
        let no_defend = !ctx.creature.has_aura(SPELL_CHARGE_DEFEND)
            && !ctx.creature.has_aura(SPELL_RANGED_DEFEND);
        with_state(me, |st| {
            st.u32_slots[0] = st.u32_slots[0].saturating_sub(1);
            if no_defend {
                st.set_flag(FLAG_DUMMY_VULNERABLE, true);
            }
        });
    }
}

fn dummy_update_ai(ctx: &mut Ctx) {
    let (me, entry, diff) = (ctx.creature.guid, unit_entry(&ctx.creature), ctx.diff_ms);
    let has_charge_def = ctx.creature.has_aura(SPELL_CHARGE_DEFEND);
    let has_ranged_def = ctx.creature.has_aura(SPELL_RANGED_DEFEND);
    let (due, need_ranged_recast, stunned) = with_state(me, |st| {
        if has_ranged_def {
            st.u32_slots[1] = st.u32_slots[1].saturating_sub(diff);
        } else {
            (st.u32_slots[0], st.u32_slots[1]) = (0, 0);
        }
        let events = st.update_events(diff);
        let need_ranged = !has_ranged_def || st.u32_slots[0] < 3 || st.u32_slots[1] <= 8_000;
        (events, need_ranged, st.has_flag(FLAG_DUMMY_STUNNED))
    });
    for ev in due {
        match ev {
            EVENT_DUMMY_RECAST_DEFEND => {
                match entry {
                    NPC_CHARGE_TARGET if !has_charge_def => {
                        cast(ctx, me, me, SPELL_CHARGE_DEFEND, true);
                    }
                    NPC_RANGED_TARGET if need_ranged_recast => {
                        cast(ctx, me, me, SPELL_RANGED_DEFEND, true);
                        with_state(me, |st| {
                            st.u32_slots[0] = st.u32_slots[0].saturating_add(1).min(3);
                            st.u32_slots[1] = 15_000;
                        });
                    }
                    _ => {}
                }
                with_state(me, |st| {
                    st.set_flag(FLAG_DUMMY_VULNERABLE, false);
                    st.schedule_event(EVENT_DUMMY_RECAST_DEFEND, 5_000);
                });
            }
            EVENT_DUMMY_RESET if ctx.creature.in_combat => {
                ctx.push_action(Act::EnterEvadeMode { target: me });
                dummy_reset(ctx);
                with_state(me, |st| st.schedule_event(EVENT_DUMMY_RESET, 10_000));
            }
            _ => {}
        }
    }
    if ctx.creature.in_combat && !stunned {
        ctx.push_action(Act::SetUnitFlags {
            target: me,
            flags: UnitFlags::STUNNED.bits(),
        });
        with_state(me, |st| st.set_flag(FLAG_DUMMY_STUNNED, true));
    }
}

/// C++ `npc_tournament_training_dummy` (`zone_icecrown.cpp:171-288`).
fn npc_tournament_training_dummy(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => note(
            ctx,
            "set_combat_movement",
            format!("target={me} enabled=false"),
        ),
        CH::Reset => dummy_reset(ctx),
        CH::DamageTaken => {
            ctx.damage = 0;
            with_state(me, |st| st.reschedule_event(EVENT_DUMMY_RESET, 10_000));
        }
        CH::SpellHit => dummy_spell_hit(ctx),
        CH::UpdateAi => dummy_update_ai(ctx),
        CH::MoveInLineOfSight => ctx.handled = true,
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_frostbrood_skytalon` (`zone_icecrown.cpp:673-725`).
fn npc_frostbrood_skytalon(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::IsSummonedBy => {
            if let Some((sg, sp)) = ctx.actor.as_ref().map(|s| (s.guid, s.position)) {
                with_state(me, |st| st.guid_slots[0] = sg);
                move_point(ctx, me, POINT_GRAB_DECOY, Position::xyz(sp.x, sp.y, sp.z));
            }
        }
        CH::MovementInform
            if ctx.movement_type == POINT_MOTION_TYPE
                && ctx.movement_point_id == POINT_GRAB_DECOY =>
        {
            let summoner = with_state(me, |st| st.guid_slots[0]);
            let target = (!summoner.is_empty())
                .then_some(summoner)
                .or(ctx.creature.owner_guid)
                .or_else(|| ctx.actor.as_ref().map(|a| a.guid))
                .filter(|g| !g.is_empty());
            if let Some(decoy) = target {
                cast(ctx, me, decoy, SPELL_SKYTALON_GRAB, false);
            }
        }
        CH::SpellHit => match ctx.spell_id {
            SPELL_SKYTALON_EXPLOSION => cast(ctx, me, me, SPELL_SKYTALON_IMMOLATION, false),
            SPELL_SKYTALON_RIDE => {
                cast(ctx, me, me, SPELL_SKYTALON_PING_BUNNY, false);
                with_state(me, |st| st.schedule_event(EVENT_FLY_AWAY, 100));
            }
            _ => {}
        },
        CH::UpdateAi => {
            let due = with_state(me, |st| st.update_events(ctx.diff_ms));
            for ev in due {
                if ev == EVENT_FLY_AWAY {
                    let cur = ctx.creature.position;
                    let dest = Position::xyz(cur.x + 40.0, cur.y, cur.z + 40.0);
                    move_point(ctx, me, POINT_FLY_AWAY, dest);
                }
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register all `20` non-spell Northrend Shard D scripts across
/// `zone_icecrown.cpp` (`5`), `zone_sholazar_basin.cpp` (`3`),
/// `zone_storm_peaks.cpp` (`7`), and `zone_zuldrak.cpp` (`5`).
pub(crate) fn register_northrend_b(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as C, DamageTaken as T, DoAction as A, GossipSelect as Gs, IsSummonedBy as I,
        JustAppeared as J, JustDied as K, JustEngagedWith as E, JustSummoned as S,
        MoveInLineOfSight as L, MovementInform as M, OnCharmed as Ch, PassengerBoarded as Pb,
        QuestAccept as Q, Reset as R, SetData as D, SetGuidData as G, SpellHit as H,
        SpellHitTarget as Ht, SummonedCreatureDespawn as Sd, SummonedCreatureDies as Sk,
        UpdateAi as U, WaypointReached as W,
    };
    macro_rules! cr {
        ($n:expr => $f:expr; $($h:ident)+) => {
            reg.register_creature_script($n, CreatureScriptHandlerLikeCpp::new(&[$($h),+], $f));
        };
    }
    cr!("npc_argent_valiant" => npc_argent_valiant; J R M T U C);
    cr!("npc_guardian_pavilion" => npc_guardian_pavilion; J L);
    cr!("npc_tournament_training_dummy" => npc_tournament_training_dummy; J R T H U L C);
    cr!("npc_blessed_banner" => b3::blessed_banner; J R E L G S Sk Sd K U C);
    cr!("npc_frostbrood_skytalon" => npc_frostbrood_skytalon; I M H U C);
    cr!("npc_engineer_helice" => b2::engineer_helice; Q W K C);
    cr!("npc_jungle_punch_target" => b2::jungle_punch_target; R L G H U C);
    cr!("npc_haiphoon" => b2::haiphoon; Ht Pb C);
    cr!("npc_brunnhildar_prisoner" => b3::brunnhildar_prisoner; R J H U C);
    cr!("npc_freed_protodrake" => b3::freed_protodrake; R Pb M U C);
    cr!("npc_icefang" => b3::icefang; Pb E K Ch C);
    cr!("npc_hyldsmeet_protodrake" => b3::hyldsmeet_protodrake; R Pb U C);
    cr!("npc_brann_bronzebeard_keystone" => b4::brann_keystone; R Gs S G U C);
    cr!("npc_wild_wyrm" => b4::wild_wyrm; R A H M T Pb U C);
    cr!("npc_king_jokkum_vehicle" => b4::king_jokkum_vehicle; R Ch Pb M U C);
    cr!("npc_released_offspring_harkoa" => b2::released_offspring_harkoa; R M C);
    cr!("npc_crusade_recruit" => b2::crusade_recruit; R Gs U C);
    cr!("npc_alchemist_finklestein" => b2::alchemist_finklestein; R D Gs U C);
    reg.register_gameobject_script(
        "go_finklesteins_cauldron",
        GameObjectScriptHandlerLikeCpp::new(&[GH::OnGossipHello], b2::finklesteins_cauldron),
    );
    cr!("npc_storm_cloud" => b2::storm_cloud; R J H);
}
