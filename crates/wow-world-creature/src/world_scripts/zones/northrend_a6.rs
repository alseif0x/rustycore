// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone World Scripts (Shard C / `northrend_a`, part 6 of 6):
//! `zone_grizzly_hills.cpp` part 2 (`4`):
//! - `npc_wounded_skirmisher`
//! - `npc_venture_co_straggler`
//! - `npc_lake_frog`
//! - `npc_rocket_propelled_warhead`

use std::f32::consts::{FRAC_PI_2, PI};

use wow_constants::unit::{NPCFlags1, UnitFlags, UnitStandStateType};
use wow_core::Position;

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    WorldScriptEntityStateLikeCpp as EntityState,
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range, world_script_rng_u32_like_cpp as rng_u32,
};
use crate::world_scripts::types::{CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx};

use super::northrend_a1::{
    POINT_ID_FACING, REACT_AGGRESSIVE, REACT_PASSIVE, cast, despawn_self, move_point, note,
    pos_facing, remove_unit_flags, set_npc_flags, set_react, set_stand, set_unit_flags, talk,
    unit_entry,
};

// ---- Quest 12288: Overwhelmed! (`zone_grizzly_hills.cpp:408-463`) ----
const QUEST_OVERWHELMED: u32 = 12_288;
const SPELL_RENEW_SKIRMISHER: u32 = 48_812;
const SPELL_SKIRMISHER_KILL_CREDIT: u32 = 48_813;
const SKIRMISHER_DESPAWN_MS: u32 = 5_000;

// ---- Venture Co. Straggler (`zone_grizzly_hills.cpp:466-562`) ----
const SPELL_SMOKE_BOMB: u32 = 49_075;
const SPELL_CHOP: u32 = 43_410;
const SPELL_VENTURE_STRAGGLER_CREDIT: u32 = 49_093;
const EV_STRAGGLER_1: u32 = 1;
const EV_STRAGGLER_2: u32 = 2;
const EV_STRAGGLER_3: u32 = 3;
const EV_STRAGGLER_4: u32 = 4;
const EV_STRAGGLER_CHOP: u32 = 5;

// ---- Lake Frog (`zone_grizzly_hills.cpp:568-696`) ----
const NPC_LAKE_FROG: u32 = 33_211;
const NPC_MAIDEN_OF_ASHWOOD_LAKE: u32 = 33_220;
const NPC_LAKE_FROG_QUEST: u32 = 33_224;
const ITEM_WARTS_B_GONE_LIP_BALM: u32 = 44_986;
const SPELL_WARTSBGONE_LIP_BALM: u32 = 62_574;
const SPELL_FROG_LOVE: u32 = 62_537;
const SPELL_WARTS: u32 = 62_581;
const SPELL_MAIDEN_TRANSFORM: u32 = 62_550;
const SPELL_SUMMON_ASHWOOD_BRAND: u32 = 62_554;
const SPELL_FROG_KISS: u32 = 62_536;
const TEXT_EMOTE_KISS: u32 = 58;

// ---- Rocket-Propelled Warhead (`zone_grizzly_hills.cpp:752-816`) ----
const SPELL_VEHICLE_WARHEAD_FUSE: u32 = 49_107;
const SPELL_ALLIANCE_KILL_CREDIT_TORPEDO: u32 = 49_510;
const SPELL_HORDE_KILL_CREDIT_TORPEDO: u32 = 49_340;
const NPC_ALLIANCE_LUMBERBOAT: u32 = 27_688;
const NPC_HORDE_LUMBERBOAT: u32 = 27_702;
const SPELL_DETONATE: u32 = 49_250;

/// C++ `npc_wounded_skirmisher` (`zone_grizzly_hills.cpp:419-463`).
pub(super) fn npc_wounded_skirmisher(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.u32_slots[0] = SKIRMISHER_DESPAWN_MS),
        CH::SetData if ctx.data_id == 1 => {
            let not_standing = ctx.data_value != 0;
            with_state(me, |st| st.set_flag(0, not_standing));
        }
        CH::MovementInform if ctx.movement_point_id == 1 => {
            let timer = with_state(me, |st| {
                if st.u32_slots[0] == 0 {
                    SKIRMISHER_DESPAWN_MS
                } else {
                    st.u32_slots[0]
                }
            });
            despawn_self(ctx, timer);
        }
        CH::SpellHit if ctx.spell_id == SPELL_RENEW_SKIRMISHER => {
            let Some(pg) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.has_active_quest(QUEST_OVERWHELMED))
                .map(|a| a.guid)
            else {
                return;
            };
            cast(ctx, me, pg, SPELL_SKIRMISHER_KILL_CREDIT, false);
            talk(ctx, me, 0, Some(pg));
            let (not_standing, timer) = with_state(me, |st| {
                let ms = if st.u32_slots[0] == 0 {
                    SKIRMISHER_DESPAWN_MS
                } else {
                    st.u32_slots[0]
                };
                (st.has_flag(0), ms)
            });
            if not_standing {
                set_stand(ctx, me, UnitStandStateType::Stand);
                despawn_self(ctx, timer);
            } else {
                let p = ctx.creature.position;
                move_point(ctx, me, 1, Position::xyz(p.x + 7.0, p.y + 7.0, p.z));
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// C++ `npc_venture_co_straggler` (`zone_grizzly_hills.cpp:488-562`).
pub(super) fn npc_venture_co_straggler(ctx: &mut Ctx, hook: CH) {
    let (me, pos) = (ctx.creature.guid, ctx.creature.position);
    match hook {
        CH::Reset => {
            with_state(me, EntityState::reset);
            let mask = (UnitFlags::NON_ATTACKABLE | UnitFlags::IMMUNE_TO_PC).bits();
            remove_unit_flags(ctx, me, mask);
            set_react(ctx, me, REACT_AGGRESSIVE);
        }
        CH::JustEngagedWith => with_state(me, |st| {
            st.schedule_event(EV_STRAGGLER_CHOP, rng_range(3_000, 6_000));
        }),
        CH::SpellHit if ctx.spell_id == SPELL_SMOKE_BOMB => {
            let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) else {
                return;
            };
            let mask = (UnitFlags::NON_ATTACKABLE | UnitFlags::IMMUNE_TO_PC).bits();
            set_unit_flags(ctx, me, mask);
            set_react(ctx, me, REACT_PASSIVE);
            ctx.push_action(Act::CombatStop { target: me });
            with_state(me, |st| {
                st.guid_slots[0] = pg;
                st.schedule_event(EV_STRAGGLER_1, 3_500);
            });
        }
        CH::UpdateAi => {
            let victim = ctx.actor.as_ref().map(|a| a.guid).filter(|g| !g.is_empty());
            let (due, pg) = with_state(me, |st| (st.update_events(ctx.diff_ms), st.guid_slots[0]));
            for ev in due {
                match ev {
                    EV_STRAGGLER_1 => {
                        if !pg.is_empty() {
                            cast(ctx, me, pg, SPELL_VENTURE_STRAGGLER_CREDIT, false);
                        }
                        move_point(ctx, me, 0, Position::xyz(pos.x - 7.0, pos.y + 7.0, pos.z));
                        with_state(me, |st| st.schedule_event(EV_STRAGGLER_2, 2_500));
                    }
                    EV_STRAGGLER_2 => {
                        talk(ctx, me, 0, None);
                        move_point(ctx, me, 0, Position::xyz(pos.x - 7.0, pos.y - 5.0, pos.z));
                        with_state(me, |st| st.schedule_event(EV_STRAGGLER_3, 2_500));
                    }
                    EV_STRAGGLER_3 => {
                        move_point(ctx, me, 0, Position::xyz(pos.x - 5.0, pos.y - 5.0, pos.z));
                        with_state(me, |st| st.schedule_event(EV_STRAGGLER_4, 2_500));
                    }
                    EV_STRAGGLER_4 => {
                        despawn_self(ctx, 0);
                        return;
                    }
                    EV_STRAGGLER_CHOP => {
                        if ctx.creature.in_combat
                            && let Some(v) = victim
                        {
                            cast(ctx, me, v, SPELL_CHOP, false);
                        }
                        with_state(me, |st| {
                            st.schedule_event(EV_STRAGGLER_CHOP, rng_range(10_000, 12_000));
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

fn lake_frog_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (following, due) = with_state(me, |st| (st.has_flag(0), st.update_events(ctx.diff_ms)));
    if following && !ctx.creature.has_aura(SPELL_FROG_LOVE) {
        despawn_self(ctx, 1_000);
        return;
    }
    for ev in due {
        match ev {
            1 => {
                cast(ctx, me, me, SPELL_MAIDEN_TRANSFORM, false);
                note(
                    ctx,
                    "set_entry",
                    format!("target={me} entry={NPC_MAIDEN_OF_ASHWOOD_LAKE}"),
                );
                with_state(me, |st| st.schedule_event(2, 2_000));
            }
            2 => {
                talk(ctx, me, 0, None);
                with_state(me, |st| st.schedule_event(3, 3_000));
            }
            3 => {
                set_npc_flags(ctx, me, NPCFlags1::GOSSIP.bits());
                with_state(me, |st| st.schedule_event(4, 25_000));
            }
            4 => {
                set_npc_flags(ctx, me, NPCFlags1::NONE.bits());
                with_state(me, |st| st.schedule_event(5, 2_000));
            }
            5 => {
                talk(ctx, me, 1, None);
                despawn_self(ctx, 4_000);
                return;
            }
            _ => {}
        }
    }
}

/// C++ `npc_lake_frog` (`zone_grizzly_hills.cpp:597-696`).
pub(super) fn npc_lake_frog(ctx: &mut Ctx, hook: CH) {
    let (me, pos, entry) = (
        ctx.creature.guid,
        ctx.creature.position,
        unit_entry(&ctx.creature),
    );
    match hook {
        CH::Reset => {
            with_state(me, EntityState::reset);
            if entry == NPC_LAKE_FROG_QUEST {
                set_npc_flags(ctx, me, NPCFlags1::NONE.bits());
            }
        }
        CH::ReceiveEmote if ctx.emote_id == TEXT_EMOTE_KISS => {
            if with_state(me, |st| st.has_flag(0) || st.has_flag(1)) {
                return;
            }
            let Some((pg, p_pos, has_balm)) = ctx
                .actor
                .as_ref()
                .filter(|a| {
                    a.is_player
                        && dist_3d(pos, a.position) <= 30.0
                        && a.has_item(ITEM_WARTS_B_GONE_LIP_BALM, 1)
                })
                .map(|p| (p.guid, p.position, p.has_aura(SPELL_WARTSBGONE_LIP_BALM)))
            else {
                return;
            };
            if !has_balm {
                cast(ctx, pg, pg, SPELL_WARTS, true);
                return;
            }
            cast(ctx, me, pg, SPELL_FROG_KISS, false);
            if entry == NPC_LAKE_FROG {
                cast(ctx, me, me, SPELL_FROG_LOVE, true);
                let angle = FRAC_PI_2 + (f64::from(rng_u32()) / f64::from(u32::MAX)) as f32 * PI;
                ctx.push_action(Act::MoveFollow {
                    target: me,
                    follow_target: pg,
                    distance: 0.3,
                    angle,
                });
                with_state(me, |st| st.set_flag(0, true));
            } else if entry == NPC_LAKE_FROG_QUEST {
                note(ctx, "move_idle", format!("target={me}"));
                move_point(ctx, me, POINT_ID_FACING, pos_facing(pos, p_pos));
                with_state(me, |st| {
                    st.set_flag(1, true);
                    st.schedule_event(1, 2_000);
                });
            }
        }
        CH::GossipSelect => {
            if let Some(pg) = ctx.actor.as_ref().filter(|a| a.is_player).map(|a| a.guid) {
                cast(ctx, me, pg, SPELL_SUMMON_ASHWOOD_BRAND, false);
            }
            ctx.handled = false;
        }
        CH::UpdateAi => lake_frog_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

fn warhead_finish_quest(ctx: &mut Ctx, success: bool) {
    let me = ctx.creature.guid;
    let Some(is_horde) = with_state(me, |st| {
        if st.has_flag(0) {
            return None;
        }
        st.set_flag(0, true);
        Some(st.has_flag(1))
    }) else {
        return;
    };
    if success {
        let credit = if is_horde {
            SPELL_HORDE_KILL_CREDIT_TORPEDO
        } else {
            SPELL_ALLIANCE_KILL_CREDIT_TORPEDO
        };
        cast(ctx, me, me, credit, false);
    }
    cast(ctx, me, me, SPELL_DETONATE, false);
    for &sid in &ctx.creature.active_aura_spell_ids {
        ctx.actions.push(Act::remove_aura(me, sid, None));
    }
    note(ctx, "remove_all_auras", format!("target={me}"));
    note(ctx, "set_visible", format!("target={me} visible=false"));
    note(ctx, "move_targeted_home", format!("target={me}"));
}

/// C++ `npc_rocket_propelled_warhead` (`zone_grizzly_hills.cpp:762-816`).
pub(super) fn npc_rocket_propelled_warhead(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.set_flag(0, false);
            st.set_flag(1, false);
        }),
        CH::PassengerBoarded if ctx.apply => {
            if let Some(is_horde) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player)
                .map(|a| a.team_is_horde)
            {
                cast(ctx, me, me, SPELL_VEHICLE_WARHEAD_FUSE, false);
                with_state(me, |st| st.set_flag(1, is_horde));
            }
        }
        CH::JustReachedHome => {
            with_state(me, |st| st.set_flag(0, false));
            note(ctx, "set_visible", format!("target={me} visible=true"));
            note(ctx, "motion_clear", format!("target={me}"));
        }
        CH::DoAction => warhead_finish_quest(ctx, false),
        CH::SpellHit => {
            let is_boat = ctx.actor.as_ref().is_some_and(|a| {
                matches!(
                    unit_entry(a),
                    NPC_HORDE_LUMBERBOAT | NPC_ALLIANCE_LUMBERBOAT
                )
            });
            if is_boat {
                warhead_finish_quest(ctx, true);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}
