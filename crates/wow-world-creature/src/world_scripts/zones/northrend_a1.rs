// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard C / `northrend_a`, part 1 of 6):
//! - Shared helpers and unified registration for all `25` non-spell scripts
//!   across `zone_borean_tundra.cpp` (`11`), `zone_dalaran.cpp` (`2`),
//!   `zone_dragonblight.cpp` (`2`), `zone_grizzly_hills.cpp` (`9`), and
//!   `zone_howling_fjord.cpp` (`1`) in exact `AddSC_*` registration order.
//! - `zone_borean_tundra.cpp` part 1 (`4`): `npc_beryl_sorcerer`,
//!   `npc_captured_beryl_sorcerer`, `npc_valiance_keep_cannoneer`,
//!   `npc_hidden_cultist`.

use std::f32::consts::PI;

use wow_constants::object::TempSummonType;
use wow_constants::shared::FactionTemplates;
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
    GameObjectHookKindLikeCpp as GH, GameObjectScriptHandlerLikeCpp,
    WorldScriptUnitSnapLikeCpp as Snap,
};

use super::{
    northrend_a2 as a2, northrend_a3 as a3, northrend_a4 as a4, northrend_a5 as a5,
    northrend_a6 as a6,
};

/// Exact set of all `25` non-spell Northrend Shard C `ScriptName`s across
/// Borean Tundra (`11`), Dalaran (`2`), Dragonblight (`2`), Grizzly Hills (`9`),
/// and Howling Fjord (`1`) in exact C++ `AddSC_*` registration order.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_NORTHREND_A: &[&str] = &[
    "npc_beryl_sorcerer",
    "npc_captured_beryl_sorcerer",
    "go_caribou_trap",
    "go_mammoth_trap",
    "npc_valiance_keep_cannoneer",
    "npc_hidden_cultist",
    "npc_thassarian",
    "npc_general_arlos",
    "npc_leryssa",
    "npc_counselor_talbot",
    "npc_bloodmage_laurith",
    "npc_mageguard_dalaran",
    "npc_minigob_manabonk",
    "npc_commander_eligor_dawnbringer",
    "npc_wyrmrest_defender",
    "npc_emily",
    "npc_mrfloppy",
    "npc_outhouse_bunny",
    "npc_tallhorn_stag",
    "npc_amberpine_woodsman",
    "npc_wounded_skirmisher",
    "npc_venture_co_straggler",
    "npc_lake_frog",
    "npc_rocket_propelled_warhead",
    "npc_daegarn",
];

pub(super) const POINT_MOTION_TYPE: u32 = 8;
pub(super) const POINT_ID_FACING: u32 = u32::MAX;
pub(super) const PET_FOLLOW_DIST: f32 = 1.0;
pub(super) const REACT_PASSIVE: u8 = 0;
pub(super) const REACT_DEFENSIVE: u8 = 1;
pub(super) const REACT_AGGRESSIVE: u8 = 2;
pub(super) const FACTION_MONSTER: u32 = FactionTemplates::Monster as u32;
pub(super) const FACTION_FRIENDLY: u32 = FactionTemplates::Friendly as u32;

const INTERACTION_DISTANCE: f32 = 5.0;

// ---- Quest 11590: Abduction (`zone_borean_tundra.cpp:44-153`) ----
const EV_BERYL_FROSTBOLT: u32 = 1;
const EV_BERYL_ARCANE_CHAINS: u32 = 2;
const NPC_LIBRARIAN_DONATHAN: u32 = 25_262;
const NPC_CAPTURED_BERYL_SORCERER: u32 = 25_474;
const SPELL_FROSTBOLT: u32 = 9_672;
const SPELL_ARCANE_CHAINS: u32 = 45_611;
const SPELL_ARCANE_CHAINS_FORCE_CAST: u32 = 45_625;
const SPELL_ARCANE_CHAINS_CHANNEL_II: u32 = 45_735;

// ---- Valiance Keep Cannoneer (`zone_borean_tundra.cpp:451-493`) ----
const GO_VALIANCE_KEEP_CANNON_1: u32 = 187_560;
const GO_VALIANCE_KEEP_CANNON_2: u32 = 188_692;
const EMOTE_ONESHOT_KNEEL: u32 = 16;

// ---- Hidden Cultist (`zone_borean_tundra.cpp:499-693`) ----
const SPELL_SHROUD_OF_THE_DEATH_CULTIST: u32 = 46_077;
const SPELL_RIGHTEOUS_VISION: u32 = 46_078;
const QUEST_THE_HUNT_IS_ON: u32 = 11_794;
const GOSSIP_TEXT_TOM_HEGGER: u32 = 12_528;
const GOSSIP_TEXT_SALTY_JOHN_THORPE: u32 = 12_529;
const GOSSIP_TEXT_GUARD_MITCHELLS: u32 = 12_530;
const NPC_SALTY_JOHN_THORPE: u32 = 25_248;
const NPC_TOM_HEGGER: u32 = 25_827;
const NPC_GUARD_MITCHELLS: u32 = 25_828;
const GOSSIP_SENDER_MAIN: u32 = 1;
const GOSSIP_ACTION_TRADE: u32 = 1;
const GOSSIP_ACTION_INFO_DEF_1: u32 = 1_001;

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

pub(super) fn emote(ctx: &mut Ctx, target: ObjectGuid, emote_id: u32) {
    ctx.push_action(Act::Emote { target, emote_id });
}

pub(super) fn move_point(ctx: &mut Ctx, target: ObjectGuid, point_id: u32, destination: Position) {
    ctx.push_action(Act::MovePoint {
        target,
        point_id,
        destination,
    });
}

pub(super) fn set_walk(ctx: &mut Ctx, target: ObjectGuid, walk: bool) {
    ctx.push_action(Act::SetWalk { target, walk });
}

pub(super) fn set_stand(ctx: &mut Ctx, target: ObjectGuid, state: UnitStandStateType) {
    ctx.push_action(Act::SetStandState {
        target,
        stand_state: state as u8,
    });
}

pub(super) fn set_faction(ctx: &mut Ctx, target: ObjectGuid, faction_id: u32) {
    ctx.push_action(Act::SetFaction { target, faction_id });
}

pub(super) fn set_react(ctx: &mut Ctx, target: ObjectGuid, react_state: u8) {
    ctx.push_action(Act::SetReactState {
        target,
        react_state,
    });
}

pub(super) fn set_npc_flags(ctx: &mut Ctx, target: ObjectGuid, flags: u32) {
    ctx.push_action(Act::SetNpcFlags { target, flags });
}

pub(super) fn set_unit_flags(ctx: &mut Ctx, target: ObjectGuid, flags: u32) {
    ctx.push_action(Act::SetUnitFlags { target, flags });
}

pub(super) fn remove_unit_flags(ctx: &mut Ctx, target: ObjectGuid, flags: u32) {
    ctx.push_action(Act::RemoveUnitFlags { target, flags });
}

pub(super) fn start_attack(ctx: &mut Ctx, attacker: ObjectGuid, victim: ObjectGuid) {
    ctx.push_action(Act::StartAttack { attacker, victim });
}

pub(super) fn despawn_self(ctx: &mut Ctx, delay_ms: u32) {
    let me = ctx.creature.guid;
    ctx.push_action(Act::DespawnSelf { delay_ms });
    let _ = cleanup_state(me);
}

pub(super) fn despawn_target(ctx: &mut Ctx, target: ObjectGuid, delay_ms: u32) {
    ctx.push_action(Act::DespawnTarget { target, delay_ms });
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

pub(super) fn note(ctx: &mut Ctx, tag: &'static str, detail: String) {
    ctx.push_action(Act::CustomNote { tag, detail });
}

pub(super) fn pos_facing(from: Position, toward: Position) -> Position {
    Position::new(from.x, from.y, from.z, from.angle_to(&toward))
}

pub(super) fn unit_entry(snap: &Snap) -> u32 {
    if snap.entry == 0 {
        snap.guid.entry()
    } else {
        snap.entry
    }
}

pub(super) fn path_id(ctx: &Ctx) -> u32 {
    if ctx.data_id == 0 {
        ctx.movement_type
    } else {
        ctx.data_id
    }
}

pub(super) fn cache_pos(st: &mut EntityState, pos: Position, flag: u8) {
    (st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]) = (pos.x, pos.y, pos.z);
    st.set_flag(flag, true);
}

pub(super) fn read_pos(st: &EntityState, flag: u8) -> Option<Position> {
    st.has_flag(flag)
        .then(|| Position::xyz(st.f32_slots[0], st.f32_slots[1], st.f32_slots[2]))
}

fn beryl_sorcerer_update(ctx: &mut Ctx) {
    if !ctx.creature.in_combat {
        return;
    }
    let me = ctx.creature.guid;
    let victim = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty());
    let (due, player_guid) = with_state(me, |st| {
        let events = st.update_events(ctx.diff_ms);
        if events.contains(&EV_BERYL_FROSTBOLT) && !events.contains(&EV_BERYL_ARCANE_CHAINS) {
            st.schedule_event(EV_BERYL_FROSTBOLT, rng_range(3_000, 4_000));
        }
        (events, st.guid_slots[0])
    });
    for ev in due {
        match ev {
            EV_BERYL_FROSTBOLT => {
                if let Some(v) = victim {
                    cast(ctx, me, v, SPELL_FROSTBOLT, false);
                }
            }
            EV_BERYL_ARCANE_CHAINS => {
                if !player_guid.is_empty() {
                    cast(ctx, me, player_guid, SPELL_ARCANE_CHAINS_FORCE_CAST, false);
                    ctx.push_action(Act::KillCredit {
                        player: player_guid,
                        creature_entry: NPC_CAPTURED_BERYL_SORCERER,
                    });
                }
                despawn_self(ctx, 0);
                return;
            }
            _ => {}
        }
    }
}

/// C++ `npc_beryl_sorcerer` (`zone_borean_tundra.cpp:60-122`).
fn npc_beryl_sorcerer(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, EntityState::reset),
        CH::JustAppeared => set_react(ctx, me, REACT_AGGRESSIVE),
        CH::JustEngagedWith => {
            let valid_victim = ctx
                .actor
                .as_ref()
                .filter(|w| !w.guid.is_empty() && w.is_alive && ctx.creature.is_hostile_to(w))
                .map(|w| w.guid);
            if let Some(v) = valid_victim {
                start_attack(ctx, me, v);
                with_state(me, |st| {
                    st.schedule_event(EV_BERYL_FROSTBOLT, rng_range(3_000, 4_000));
                });
            }
        }
        CH::SpellHit if ctx.spell_id == SPELL_ARCANE_CHAINS => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            with_state(me, |st| {
                if !st.has_flag(0) {
                    st.guid_slots[0] = pg;
                    st.set_flag(0, true);
                    st.schedule_event(EV_BERYL_ARCANE_CHAINS, 4_000);
                }
            });
        }
        CH::UpdateAi => beryl_sorcerer_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn captured_beryl_start_follow(ctx: &mut Ctx, summoner: ObjectGuid) {
    let me = ctx.creature.guid;
    let should_start = with_state(me, |st| {
        if st.has_flag(0) {
            return false;
        }
        st.set_flag(0, true);
        st.guid_slots[0] = summoner;
        true
    });
    if should_start {
        cast(
            ctx,
            summoner,
            summoner,
            SPELL_ARCANE_CHAINS_CHANNEL_II,
            false,
        );
        ctx.push_action(Act::MoveFollow {
            target: me,
            follow_target: summoner,
            distance: PET_FOLLOW_DIST,
            angle: PI,
        });
    }
}

/// C++ `npc_captured_beryl_sorcerer` (`zone_borean_tundra.cpp:125-153`).
fn npc_captured_beryl_sorcerer(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => {
            set_react(ctx, me, REACT_DEFENSIVE);
            let immune = (UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC).bits();
            set_unit_flags(ctx, me, immune);
            let actor_player = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid);
            let owner_player = ctx.creature.owner_guid.filter(ObjectGuid::is_player);
            let cached = with_state(me, |st| {
                st.set_flag(1, true);
                st.guid_slots[0].is_player().then_some(st.guid_slots[0])
            });
            if let Some(pg) = actor_player.or(owner_player).or(cached) {
                captured_beryl_start_follow(ctx, pg);
            }
        }
        CH::IsSummonedBy => {
            if let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) {
                let appeared = with_state(me, |st| {
                    st.guid_slots[0] = pg;
                    st.has_flag(1)
                });
                if appeared {
                    captured_beryl_start_follow(ctx, pg);
                }
            }
        }
        CH::MoveInLineOfSight => {
            let near_donathan = ctx.actor.as_ref().is_some_and(|w| {
                unit_entry(w) == NPC_LIBRARIAN_DONATHAN
                    && dist_3d(ctx.creature.position, w.position) <= INTERACTION_DISTANCE
            });
            if near_donathan {
                note(ctx, "set_follow_complete", format!("target={me}"));
                despawn_self(ctx, 0);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_valiance_keep_cannoneer` (`zone_borean_tundra.cpp:457-493`).
fn npc_valiance_keep_cannoneer(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.u32_slots[0] = rng_range(13_000, 18_000);
            st.set_flag(0, true);
        }),
        CH::MoveInLineOfSight => {
            if let Some(a) = ctx.actor.as_ref()
                && dist_3d(ctx.creature.position, a.position) <= 10.0
            {
                let (e, g) = (unit_entry(a), a.guid);
                if e == GO_VALIANCE_KEEP_CANNON_1 {
                    with_state(me, |st| st.guid_slots[0] = g);
                } else if e == GO_VALIANCE_KEEP_CANNON_2 {
                    with_state(me, |st| st.guid_slots[1] = g);
                }
            }
        }
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            let g = ctx.data_guid;
            if ctx.data_id == 1 || g.entry() == GO_VALIANCE_KEEP_CANNON_1 {
                with_state(me, |st| st.guid_slots[0] = g);
            } else if ctx.data_id == 2 || g.entry() == GO_VALIANCE_KEEP_CANNON_2 {
                with_state(me, |st| st.guid_slots[1] = g);
            }
        }
        CH::UpdateAi => {
            let (due, c1, c2) = with_state(me, |st| {
                if !st.has_flag(0) {
                    st.u32_slots[0] = rng_range(13_000, 18_000);
                    st.set_flag(0, true);
                }
                let fired = if st.u32_slots[0] <= ctx.diff_ms {
                    st.u32_slots[0] = rng_range(13_000, 18_000);
                    true
                } else {
                    st.u32_slots[0] -= ctx.diff_ms;
                    false
                };
                (fired, st.guid_slots[0], st.guid_slots[1])
            });
            if !due {
                return;
            }
            emote(ctx, me, EMOTE_ONESHOT_KNEEL);
            let near = ctx
                .actor
                .as_ref()
                .filter(|a| dist_3d(ctx.creature.position, a.position) <= 10.0)
                .map(|a| (unit_entry(a), a.guid));
            let cannon = near
                .filter(|&(e, _)| e == GO_VALIANCE_KEEP_CANNON_1)
                .map(|(_, g)| g)
                .or_else(|| (!c1.is_empty()).then_some(c1))
                .or_else(|| {
                    near.filter(|&(e, _)| e == GO_VALIANCE_KEEP_CANNON_2)
                        .map(|(_, g)| g)
                })
                .or_else(|| (!c2.is_empty()).then_some(c2));
            if let Some(go_guid) = cannon {
                ctx.push_action(Act::UseGameObject {
                    go_guid,
                    user: Some(me),
                });
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn hidden_cultist_start_event(ctx: &mut Ctx) {
    let (me, me_pos) = (ctx.creature.guid, ctx.creature.position);
    let p_guid = with_state(me, |st| {
        st.u32_slots[0] = 3_000;
        st.phase = 1;
        st.guid_slots[0]
    });
    let face_pos = ctx
        .actor
        .as_ref()
        .filter(|a| a.is_player && (p_guid.is_empty() || a.guid == p_guid))
        .map(|a| pos_facing(me_pos, a.position));
    note(ctx, "stop_moving", format!("target={me}"));
    set_npc_flags(ctx, me, NPCFlags1::NONE.bits());
    emote(ctx, me, 0);
    if let Some(dst) = face_pos {
        move_point(ctx, me, POINT_ID_FACING, dst);
    }
}

fn hidden_cultist_gossip_hello(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (text_id, option_text) = match unit_entry(&ctx.creature) {
        NPC_TOM_HEGGER => (
            GOSSIP_TEXT_TOM_HEGGER,
            "What do you know about the Cult of the Damned?",
        ),
        NPC_SALTY_JOHN_THORPE => (
            GOSSIP_TEXT_SALTY_JOHN_THORPE,
            "I have a reason to believe you're involved in the cultist activity",
        ),
        NPC_GUARD_MITCHELLS => (
            GOSSIP_TEXT_GUARD_MITCHELLS,
            "How long have you worked for the Cult of the Damned?",
        ),
        _ => {
            ctx.handled = false;
            return;
        }
    };
    let Some((pg, can_expose)) = ctx.actor.as_ref().filter(|a| a.is_player).map(|p| {
        (
            p.guid,
            p.has_aura(SPELL_RIGHTEOUS_VISION) && p.has_active_quest(QUEST_THE_HUNT_IS_ON),
        )
    }) else {
        return;
    };
    if can_expose {
        ctx.push_action(Act::AddGossipItem {
            player: pg,
            icon: 0,
            text: option_text.to_owned(),
            sender: GOSSIP_SENDER_MAIN,
            action: GOSSIP_ACTION_INFO_DEF_1,
        });
    }
    if (with_state(me, |st| st.u32_slots[2]) & NPCFlags1::VENDOR.bits()) != 0 {
        ctx.push_action(Act::AddGossipItem {
            player: pg,
            icon: 1,
            text: "I'd like to browse your goods.".to_owned(),
            sender: GOSSIP_SENDER_MAIN,
            action: GOSSIP_ACTION_TRADE,
        });
    }
    ctx.push_action(Act::SendGossipMenu {
        player: pg,
        text_id,
        sender: me,
    });
    ctx.handled = true;
}

fn hidden_cultist_update(ctx: &mut Ctx) {
    let (me, entry, me_pos) = (
        ctx.creature.guid,
        unit_entry(&ctx.creature),
        ctx.creature.position,
    );
    let fired = with_state(me, |st| {
        if st.u32_slots[0] > 0 && st.u32_slots[0] <= ctx.diff_ms {
            Some((st.phase, st.guid_slots[0]))
        } else {
            st.u32_slots[0] = st.u32_slots[0].saturating_sub(ctx.diff_ms);
            None
        }
    });
    let Some((phase, player)) = fired else {
        return;
    };
    let attack = |c: &mut Ctx| {
        set_faction(c, me, FACTION_MONSTER);
        if !player.is_empty() {
            start_attack(c, me, player);
        }
        with_state(me, |st| (st.phase, st.u32_slots[0]) = (0, 0));
    };
    match (phase, entry) {
        (1, NPC_SALTY_JOHN_THORPE) => {
            talk(ctx, me, 0, None);
            with_state(me, |st| (st.phase, st.u32_slots[0]) = (2, 5_000));
        }
        (1, NPC_GUARD_MITCHELLS) => {
            talk(ctx, me, 1, None);
            with_state(me, |st| (st.phase, st.u32_slots[0]) = (2, 5_000));
        }
        (1, NPC_TOM_HEGGER) => {
            if !player.is_empty() {
                talk(ctx, me, 2, Some(player));
            }
            with_state(me, |st| (st.phase, st.u32_slots[0]) = (2, 5_000));
        }
        (2, NPC_SALTY_JOHN_THORPE) => {
            talk(ctx, me, 3, None);
            if let Some(p_pos) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.guid == player)
                .map(|a| a.position)
            {
                move_point(ctx, me, POINT_ID_FACING, pos_facing(me_pos, p_pos));
            }
            with_state(me, |st| (st.phase, st.u32_slots[0]) = (3, 3_000));
        }
        (2, NPC_GUARD_MITCHELLS | NPC_TOM_HEGGER) | (3, NPC_SALTY_JOHN_THORPE) => attack(ctx),
        _ => {}
    }
}

/// C++ `npc_hidden_cultist` (`zone_borean_tundra.cpp:525-693`).
fn npc_hidden_cultist(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => {
            let (saved_emote, saved_npc_flags) = with_state(me, |st| {
                (st.u32_slots[0], st.phase, st.guid_slots[0]) = (0, 0, ObjectGuid::EMPTY);
                (st.u32_slots[1], st.u32_slots[2])
            });
            if saved_emote != 0 {
                emote(ctx, me, saved_emote);
            }
            if saved_npc_flags != 0 {
                set_npc_flags(ctx, me, saved_npc_flags);
            }
            cast(ctx, me, me, SPELL_SHROUD_OF_THE_DEATH_CULTIST, false);
            note(ctx, "restore_faction", format!("target={me}"));
        }
        CH::SetData => with_state(me, |st| match ctx.data_id {
            1 => st.u32_slots[1] = ctx.data_value,
            2 => st.u32_slots[2] = ctx.data_value,
            _ => {}
        }),
        CH::DoAction => hidden_cultist_start_event(ctx),
        CH::GossipHello => hidden_cultist_gossip_hello(ctx),
        CH::GossipSelect => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            if ctx.gossip_action == GOSSIP_ACTION_INFO_DEF_1 {
                ctx.push_action(Act::CloseGossipMenu { player: pg });
                with_state(me, |st| st.guid_slots[0] = pg);
                hidden_cultist_start_event(ctx);
            }
            if ctx.gossip_action == GOSSIP_ACTION_TRADE {
                note(
                    ctx,
                    "send_list_inventory",
                    format!("player={pg} vendor={me}"),
                );
            }
            ctx.handled = true;
        }
        CH::UpdateAi => hidden_cultist_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register all `25` non-spell Northrend Shard C scripts across Borean Tundra,
/// Dalaran, Dragonblight, Grizzly Hills, and Howling Fjord.
pub(crate) fn register_northrend_a(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, GossipHello as Gh, GossipSelect as Gs,
        IsSummonedBy as Is, JustAppeared as Ja, JustDied as Jd, JustEngagedWith as Je,
        JustReachedHome as Jh, JustSummoned as Js, MoveInLineOfSight as Los, MovementInform as Mi,
        OnCharmed as Oc, PassengerBoarded as Pb, QuestAccept as Qa, ReceiveEmote as Re,
        Reset as Rs, SetData as Sd, SetGuidData as Sg, SpellHit as Sh,
        SummonedCreatureDespawn as Scde, SummonedCreatureDies as Scdi, UpdateAi as Ua,
        WaypointReached as Wr,
    };
    macro_rules! cr {
        ($n:expr => $f:expr; $($h:ident)+) => {
            reg.register_creature_script($n, CreatureScriptHandlerLikeCpp::new(&[$($h),+], $f));
        };
    }
    cr!("npc_beryl_sorcerer" => npc_beryl_sorcerer; Rs Ja Je Sh Ua Cr);
    cr!("npc_captured_beryl_sorcerer" => npc_captured_beryl_sorcerer; Ja Is Los Cr);
    reg.register_gameobject_script(
        "go_caribou_trap",
        GameObjectScriptHandlerLikeCpp::new(
            &[
                GH::DoAction,
                GH::OnLootStateChanged,
                GH::SetData,
                GH::SpellHit,
                GH::UpdateAi,
            ],
            a2::go_caribou_trap,
        ),
    );
    reg.register_gameobject_script(
        "go_mammoth_trap",
        GameObjectScriptHandlerLikeCpp::new(
            &[
                GH::DoAction,
                GH::OnLootStateChanged,
                GH::SetData,
                GH::SpellHit,
                GH::UpdateAi,
            ],
            a2::go_mammoth_trap,
        ),
    );
    cr!("npc_valiance_keep_cannoneer" => npc_valiance_keep_cannoneer; Rs Los Sg Ua Cr);
    cr!("npc_hidden_cultist" => npc_hidden_cultist; Rs Sd Da Gh Gs Ua Cr);
    cr!("npc_thassarian" => a3::npc_thassarian; Rs Ja Gs Wr Js Sg Da Ua Jd Cr);
    cr!("npc_general_arlos" => a3::npc_general_arlos; Is Wr Sg Cr);
    cr!("npc_leryssa" => a3::npc_leryssa; Is Wr Sg Cr);
    cr!("npc_counselor_talbot" => a3::npc_counselor_talbot; Rs Is Sg Je Ua Jd Cr);
    cr!("npc_bloodmage_laurith" => a2::npc_bloodmage_laurith; Rs Ja Sg Ua Cr);
    cr!("npc_mageguard_dalaran" => a4::npc_mageguard_dalaran; Rs Je Los Sd Sg Cr);
    cr!("npc_minigob_manabonk" => a4::npc_minigob_manabonk; Ja Rs Los Sd Sg Ua Cr);
    cr!("npc_commander_eligor_dawnbringer" => a4::npc_commander_eligor_dawnbringer; Rs Los Sg Mi Ua Cr);
    cr!("npc_wyrmrest_defender" => a4::npc_wyrmrest_defender; Rs Ua Sh Gs Oc Cr);
    cr!("npc_emily" => a5::npc_emily; Rs Qa Los Sg Js Je Wr Cr);
    cr!("npc_mrfloppy" => a5::npc_mrfloppy; Rs Los Sg Je Cr);
    cr!("npc_outhouse_bunny" => a5::npc_outhouse_bunny; Rs Sd Sh Cr);
    cr!("npc_tallhorn_stag" => a5::npc_tallhorn_stag; Rs Los Sg Ua Cr);
    cr!("npc_amberpine_woodsman" => a5::npc_amberpine_woodsman; Rs Los Sg Ua Cr);
    cr!("npc_wounded_skirmisher" => a6::npc_wounded_skirmisher; Rs Sd Mi Sh Cr);
    cr!("npc_venture_co_straggler" => a6::npc_venture_co_straggler; Rs Je Sh Ua Cr);
    cr!("npc_lake_frog" => a6::npc_lake_frog; Rs Re Gs Ua Cr);
    cr!("npc_rocket_propelled_warhead" => a6::npc_rocket_propelled_warhead; Rs Pb Jh Da Sh Cr);
    cr!("npc_daegarn" => a2::npc_daegarn; Rs Qa Js Scde Scdi Ua Cr);
}
