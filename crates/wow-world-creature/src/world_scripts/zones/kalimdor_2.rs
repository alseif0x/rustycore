// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Kalimdor zone `WorldScript` ports from `TrinityCore` 3.4.3 (part 2):
//! - `zone_azuremyst_isle.cpp` (`4`): `npc_draenei_survivor`, `npc_engineer_spark_overgrind`,
//!   `npc_injured_draenei`, `npc_magwin`
//! - `zone_desolace.cpp` (`1`): `npc_aged_dying_ancient_kodo`
//! - `zone_durotar.cpp` (`2`): `npc_lazy_peon`, `npc_mithaka`
//! - `zone_felwood.cpp` (`1`): `npc_whisperwind_lasher`

use wow_constants::unit::{NPCFlags1, UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};

use crate::world_scripts::actions::WorldScriptActionLikeCpp as Act;
use crate::world_scripts::helpers::{
    cleanup_world_script_state_like_cpp as cleanup_state, distance_3d_like_cpp as dist_3d,
    with_world_script_state_mut_like_cpp as with_state,
    world_script_rng_range_like_cpp as rng_range, world_script_roll_chance_like_cpp as roll_chance,
};
use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;
use crate::world_scripts::types::{
    CreatureHookKindLikeCpp as CH, CreatureScriptCtxLikeCpp as Ctx, CreatureScriptHandlerLikeCpp,
};
use crate::{PET_FOLLOW_ANGLE_LIKE_CPP, PET_FOLLOW_DIST_LIKE_CPP};

use super::kalimdor_1::{
    FACTION_ESCORTEE_N_NEUTRAL_PASSIVE, FACTION_FRIENDLY, FACTION_MONSTER, GOSSIP_ACTION_INFO_DEF,
    GOSSIP_SENDER_MAIN, cast, emote, face_pos, group_event, kill_credit, move_point, note,
    rem_aura, rem_uflags, resolve_entry_guid, resolve_victim, set_faction, set_nflags, set_stand,
    set_uflags, start_attack, start_wp, talk,
};

// ============================================================================
// 1. zone_azuremyst_isle.cpp (4 scripts)
// ============================================================================

const SPELL_IRRIDATION: u32 = 35_046;
const SPELL_STUNNED: u32 = 28_630;
const GIFT_OF_NAARU: &[u32] = &[
    28_880, 59_542, 59_543, 59_544, 59_545, 59_547, 59_548, 121_093,
];

fn draenei_survivor_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, player) = with_state(me, |st| {
        if st.has_flag(1) {
            (st.update_events(ctx.diff_ms), st.guid_slots[0])
        } else {
            (Vec::new(), ObjectGuid::EMPTY)
        }
    });
    for ev in due {
        match ev {
            1 => with_state(me, |st| {
                st.set_flag(0, false);
                st.set_flag(1, false);
            }),
            2 => {
                rem_aura(ctx, me, SPELL_IRRIDATION);
                if !player.is_empty() {
                    talk(ctx, me, 0, Some(player));
                }
                with_state(me, |st| st.schedule_event(3, 10_000));
            }
            3 => {
                let p = ctx.creature.position;
                let ang = p.angle_to(&Position::xyz(-4115.25, -13_754.75, 0.0));
                let dest = Position::xyz(
                    ang.cos().mul_add(28.0, p.x),
                    ang.sin().mul_add(28.0, p.y),
                    p.z + 1.0,
                );
                move_point(ctx, me, 0, dest);
                ctx.push_action(Act::DespawnSelf { delay_ms: 4_000 });
            }
            _ => {}
        }
    }
}

/// `TrinityCore` `npc_draenei_survivor` (`zone_azuremyst_isle.cpp:60-174`).
fn npc_draenei_survivor(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared | CH::Reset => {
            with_state(me, |st| st.reset());
            cast(ctx, me, me, SPELL_IRRIDATION, true);
            set_uflags(ctx, me, UnitFlags::PLAYER_CONTROLLED | UnitFlags::IN_COMBAT);
            ctx.push_action(Act::SetHpPct {
                target: me,
                pct: 10.0,
            });
            set_stand(ctx, me, UnitStandStateType::Sleep);
        }
        CH::MoveInLineOfSight => {
            let Some(who) = &ctx.actor else { return };
            if !who.is_player
                || !ctx.creature.is_friendly_to(who)
                || dist_3d(ctx.creature.position, who.position) > 25.0
            {
                return;
            }
            let ask = with_state(me, |st| {
                if st.has_flag(0) {
                    false
                } else {
                    st.set_flag(0, true);
                    st.set_flag(1, true);
                    st.schedule_event(1, rng_range(16_000, 20_000));
                    true
                }
            });
            if ask {
                talk(ctx, me, 1, None);
            }
        }
        CH::SpellHit if GIFT_OF_NAARU.contains(&ctx.spell_id) => {
            let first = with_state(me, |st| {
                if st.has_flag(2) {
                    false
                } else {
                    st.clear_events();
                    st.set_flag(2, true);
                    st.set_flag(0, true);
                    st.set_flag(1, true);
                    st.schedule_event(2, 4_000);
                    true
                }
            });
            if !first {
                return;
            }
            rem_uflags(ctx, me, UnitFlags::PLAYER_CONTROLLED);
            set_stand(ctx, me, UnitStandStateType::Stand);
            if let Some(caster) = ctx.actor.clone() {
                with_state(me, |st| st.guid_slots[0] = caster.guid);
                if caster.is_player {
                    kill_credit(ctx, caster.guid, ctx.creature.entry);
                }
                face_pos(ctx, me, ctx.creature.position, caster.position);
            }
            cast(ctx, me, me, SPELL_STUNNED, true);
        }
        CH::UpdateAi => draenei_survivor_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

const AREA_COVE: u32 = 3_579;
const AREA_ISLE: u32 = 3_639;
const SPELL_DYNAMITE: u32 = 7_978;

fn spark_init(me: ObjectGuid, area_id: u32, faction_id: u32) -> (u32, u32) {
    with_state(me, |st| {
        if !st.has_flag(0) {
            st.set_flag(0, true);
            st.u32_slots[0] = faction_id;
            if st.u32_slots[1] == 0 {
                st.u32_slots[1] = NPCFlags1::GOSSIP.bits();
            }
        }
        st.u32_slots[2] = 8_000;
        st.u32_slots[3] = rng_range(120_000, 150_000);
        st.set_flag(1, area_id == AREA_COVE || area_id == AREA_ISLE);
        st.guid_slots[0] = ObjectGuid::EMPTY;
        (st.u32_slots[0], st.u32_slots[1])
    })
}

fn spark_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (emote_due, dyn_due, fallback) = with_state(me, |st| {
        if !st.has_flag(0) {
            st.set_flag(0, true);
            st.u32_slots[0] = ctx.creature.faction_id;
            st.u32_slots[2] = 8_000;
            st.u32_slots[3] = rng_range(120_000, 150_000);
            st.set_flag(1, matches!(ctx.creature.area_id, AREA_COVE | AREA_ISLE));
        }
        let tree = st.has_flag(1);
        if !ctx.creature.in_combat && !tree {
            let fire = st.u32_slots[3] <= ctx.diff_ms;
            st.u32_slots[3] = if fire {
                rng_range(120_000, 150_000)
            } else {
                st.u32_slots[3] - ctx.diff_ms
            };
            return (fire, false, st.guid_slots[0]);
        }
        if tree || !ctx.creature.in_combat {
            return (false, false, st.guid_slots[0]);
        }
        let fire = st.u32_slots[2] <= ctx.diff_ms;
        st.u32_slots[2] = if fire {
            8_000
        } else {
            st.u32_slots[2] - ctx.diff_ms
        };
        (false, fire, st.guid_slots[0])
    });
    if emote_due {
        talk(ctx, me, 0, None);
        talk(ctx, me, 1, None);
    }
    if dyn_due && let Some(v) = resolve_victim(ctx, fallback) {
        cast(ctx, me, v, SPELL_DYNAMITE, false);
    }
}

/// `TrinityCore` `npc_engineer_spark_overgrind` (`zone_azuremyst_isle.cpp:192-274`).
fn npc_engineer_spark_overgrind(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::JustAppeared => _ = spark_init(me, ctx.creature.area_id, ctx.creature.faction_id),
        CH::Reset => {
            let (norm, flags) = spark_init(me, ctx.creature.area_id, ctx.creature.faction_id);
            if norm != 0 {
                set_faction(ctx, me, norm);
            }
            set_nflags(ctx, me, flags);
        }
        CH::SetData if ctx.data_id == 1 => with_state(me, |st| st.u32_slots[1] = ctx.data_value),
        CH::JustEngagedWith => {
            let target = ctx.actor.as_ref().map(|a| a.guid);
            if let Some(v) = target {
                with_state(me, |st| st.guid_slots[0] = v);
            }
            talk(ctx, me, 2, target);
        }
        CH::GossipSelect => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                let _ = spark_init(me, ctx.creature.area_id, ctx.creature.faction_id);
                with_state(me, |st| st.guid_slots[0] = p_guid);
                ctx.push_action(Act::CloseGossipMenu { player: p_guid });
                set_faction(ctx, me, FACTION_MONSTER);
                start_attack(ctx, me, p_guid);
            }
            ctx.handled = false;
        }
        CH::UpdateAi => spark_update(ctx),
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// `TrinityCore` `npc_injured_draenei` (`zone_azuremyst_isle.cpp:280-316`).
fn npc_injured_draenei(ctx: &mut Ctx, hook: CH) {
    if !matches!(hook, CH::Reset | CH::JustAppeared) {
        return;
    }
    let me = ctx.creature.guid;
    set_uflags(ctx, me, UnitFlags::IN_COMBAT);
    ctx.push_action(Act::SetHpPct {
        target: me,
        pct: 15.0,
    });
    set_stand(
        ctx,
        me,
        if rng_range(0, 1) == 0 {
            UnitStandStateType::Sit
        } else {
            UnitStandStateType::Sleep
        },
    );
}

const NPC_COWLEN: u32 = 17_311;
const QUEST_A_CRY_FOR_HELP: u32 = 9_528;
const PATH_ESCORT_MAGWIN: u32 = 138_498;

fn magwin_update(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let (due, player, cowlen_slot) = with_state(me, |st| {
        (
            st.update_events(ctx.diff_ms),
            st.guid_slots[0],
            st.guid_slots[1],
        )
    });
    for ev in due {
        match ev {
            1 => {
                if !player.is_empty() {
                    talk(ctx, me, 0, Some(player));
                }
                set_faction(ctx, me, FACTION_ESCORTEE_N_NEUTRAL_PASSIVE);
                with_state(me, |st| st.schedule_event(2, 1_000));
            }
            2 => {
                if !player.is_empty() {
                    start_wp(ctx, me, PATH_ESCORT_MAGWIN);
                }
                with_state(me, |st| st.schedule_event(3, 2_000));
            }
            3 => set_stand(ctx, me, UnitStandStateType::Stand),
            4 => {
                if !player.is_empty() {
                    talk(ctx, me, 3, Some(player));
                }
                with_state(me, |st| st.schedule_event(5, 2_000));
            }
            5 => {
                if let Some(cowlen) = resolve_entry_guid(ctx, NPC_COWLEN, 50.0, cowlen_slot) {
                    talk(ctx, cowlen, 0, None);
                }
            }
            _ => {}
        }
    }
}

/// `TrinityCore` `npc_magwin` (`zone_azuremyst_isle.cpp:341-440`).
fn npc_magwin(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.clear_events()),
        CH::JustEngagedWith => talk(ctx, me, 1, ctx.actor.as_ref().map(|a| a.guid)),
        CH::QuestAccept if ctx.quest_id == QUEST_A_CRY_FOR_HELP => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                with_state(me, |st| {
                    st.guid_slots[0] = p_guid;
                    st.schedule_event(1, 2_000);
                });
            }
        }
        CH::WaypointReached => {
            let (player, cowlen_slot) = with_state(me, |st| (st.guid_slots[0], st.guid_slots[1]));
            if player.is_empty() {
                return;
            }
            match ctx.movement_point_id {
                17 => talk(ctx, me, 2, Some(player)),
                28 => {
                    group_event(ctx, player, QUEST_A_CRY_FOR_HELP);
                    with_state(me, |st| st.schedule_event(4, 2_000));
                }
                29 => {
                    if let Some(cowlen) = resolve_entry_guid(ctx, NPC_COWLEN, 50.0, cowlen_slot) {
                        talk(ctx, me, 5, Some(cowlen));
                    }
                    talk(ctx, me, 4, Some(player));
                }
                _ => {}
            }
        }
        CH::UpdateAi => magwin_update(ctx),
        CH::SetGuidData if !ctx.data_guid.is_empty() => {
            with_state(me, |st| st.guid_slots[1] = ctx.data_guid);
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

// ============================================================================
// 2. zone_desolace.cpp, zone_durotar.cpp, zone_felwood.cpp
// ============================================================================

const NPC_SMEED: u32 = 11_596;
const NPC_TAMED_KODO: u32 = 11_627;
const SPELL_KODO_ITEM: u32 = 18_153;
const SPELL_KODO_PLAYER_BUFF: u32 = 18_172;
const SPELL_KODO_DESPAWN_BUFF: u32 = 18_377;
const SPELL_KODO_GOSSIP: u32 = 18_362;

fn kodo_spell_hit(ctx: &mut Ctx) {
    let me = ctx.creature.guid;
    let Some(caster) = ctx.actor.clone() else {
        return;
    };
    if ctx.spell_id == SPELL_KODO_ITEM {
        let busy = caster.has_aura(SPELL_KODO_PLAYER_BUFF)
            || ctx.creature.has_aura(SPELL_KODO_DESPAWN_BUFF);
        if !busy && matches!(ctx.creature.entry, 4_700..=4_702) {
            cast(ctx, caster.guid, caster.guid, SPELL_KODO_PLAYER_BUFF, true);
            cast(ctx, me, me, SPELL_KODO_DESPAWN_BUFF, true);
            note(
                ctx,
                "update_entry",
                format!("creature={me} entry={NPC_TAMED_KODO}"),
            );
            ctx.push_action(Act::CombatStop { target: me });
            set_faction(ctx, me, FACTION_FRIENDLY);
            note(
                ctx,
                "set_speed_rate",
                format!("unit={me} move_type=run rate=0.6"),
            );
            ctx.push_action(Act::MoveFollow {
                target: me,
                follow_target: caster.guid,
                distance: PET_FOLLOW_DIST_LIKE_CPP,
                angle: PET_FOLLOW_ANGLE_LIKE_CPP,
            });
            set_nflags(ctx, me, NPCFlags1::NONE.bits());
            with_state(me, |st| st.u32_slots[0] = NPC_TAMED_KODO);
        }
    } else if ctx.spell_id == SPELL_KODO_GOSSIP {
        let p = ctx.creature.position;
        set_nflags(ctx, me, NPCFlags1::GOSSIP.bits());
        note(
            ctx,
            "set_home_position",
            format!("{me} {:.3} {:.3} {:.3}", p.x, p.y, p.z),
        );
        ctx.push_action(Act::DespawnSelf { delay_ms: 60_000 });
    }
}

/// `TrinityCore` `npc_aged_dying_ancient_kodo` (`zone_desolace.cpp:56-131`).
fn npc_aged_dying_ancient_kodo(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::MoveInLineOfSight => {
            if let Some(who) = &ctx.actor
                && (who.entry == NPC_SMEED || who.guid.entry() == NPC_SMEED)
                && dist_3d(ctx.creature.position, who.position) <= 10.0
                && !ctx.creature.has_aura(SPELL_KODO_GOSSIP)
            {
                let (smeed, is_c) = (who.guid, who.is_creature);
                cast(ctx, me, me, SPELL_KODO_GOSSIP, true);
                if is_c {
                    talk(ctx, smeed, 0, None);
                }
            }
        }
        CH::SpellHit => kodo_spell_hit(ctx),
        CH::GossipHello => {
            if let Some(p) = ctx.actor.clone().filter(|a| a.is_player) {
                if p.has_aura(SPELL_KODO_PLAYER_BUFF)
                    && ctx.creature.has_aura(SPELL_KODO_DESPAWN_BUFF)
                {
                    let saved = with_state(me, |st| st.u32_slots[0]);
                    kill_credit(
                        ctx,
                        p.guid,
                        if saved == 0 {
                            ctx.creature.entry
                        } else {
                            saved
                        },
                    );
                    rem_aura(ctx, p.guid, SPELL_KODO_PLAYER_BUFF);
                }
                ctx.push_action(Act::SendGossipMenu {
                    player: p.guid,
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

const EMOTE_WORK_CHOPWOOD: u32 = 466;
const QUEST_LAZY_PEONS: u32 = 37_446;
const GO_LUMBERPILE: u32 = 175_784;
const SPELL_BUFF_SLEEP: u32 = 17_743;
const SPELL_AWAKEN_PEON: u32 = 19_938;

/// `TrinityCore` `npc_lazy_peon` (`zone_durotar.cpp:46-114`).
fn npc_lazy_peon(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| {
            st.u32_slots[0] = 0;
            st.set_flag(0, false);
        }),
        CH::MoveInLineOfSight => {
            if let Some(a) = &ctx.actor
                && (a.entry == GO_LUMBERPILE || a.guid.entry() == GO_LUMBERPILE)
                && dist_3d(ctx.creature.position, a.position) <= 20.0
            {
                let p = a.position;
                with_state(me, |st| {
                    st.f32_slots = [p.x, p.y, p.z, p.orientation];
                    st.set_flag(1, true);
                });
            }
        }
        CH::MovementInform if ctx.movement_point_id == 1 => {
            with_state(me, |st| st.set_flag(0, true));
        }
        CH::SpellHit if ctx.spell_id == SPELL_AWAKEN_PEON => {
            let Some(p) = ctx
                .actor
                .as_ref()
                .filter(|a| a.is_player && a.has_active_quest(QUEST_LAZY_PEONS))
            else {
                return;
            };
            let p_guid = p.guid;
            kill_credit(ctx, p_guid, ctx.creature.entry);
            talk(ctx, me, 0, Some(p_guid));
            rem_aura(ctx, me, SPELL_BUFF_SLEEP);
            note(ctx, "remove_all_auras", format!("unit={me}"));
            let lumber = with_state(me, |st| {
                st.has_flag(1)
                    .then(|| Position::xyz(st.f32_slots[0] - 1.0, st.f32_slots[1], st.f32_slots[2]))
            });
            if let Some(dest) = lumber {
                move_point(ctx, me, 1, dest);
            }
        }
        CH::UpdateAi => {
            let (work, sleep_due) = with_state(me, |st| {
                let due = st.u32_slots[0] <= ctx.diff_ms;
                st.u32_slots[0] = if due {
                    300_000
                } else {
                    st.u32_slots[0] - ctx.diff_ms
                };
                (st.has_flag(0), due)
            });
            if work {
                emote(ctx, me, EMOTE_WORK_CHOPWOOD);
            }
            if sleep_due {
                cast(ctx, me, me, SPELL_BUFF_SLEEP, false);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// `TrinityCore` `npc_mithaka` (`zone_durotar.cpp:155-177`).
fn npc_mithaka(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.set_flag(0, false)),
        CH::SetData => with_state(me, |st| st.set_flag(0, ctx.data_value == 1)),
        CH::GossipHello => {
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                let p_guid = p.guid;
                if !with_state(me, |st| st.has_flag(0)) {
                    ctx.push_action(Act::AddGossipItem {
                        player: p_guid,
                        icon: 0,
                        text: "menu:23225:0".to_owned(),
                        sender: GOSSIP_SENDER_MAIN,
                        action: GOSSIP_ACTION_INFO_DEF + 1,
                    });
                }
                ctx.push_action(Act::SendGossipMenu {
                    player: p_guid,
                    text_id: 35_969,
                    sender: me,
                });
            }
            ctx.handled = true;
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// `TrinityCore` `npc_whisperwind_lasher` (`zone_felwood.cpp:39-109`).
fn npc_whisperwind_lasher(ctx: &mut Ctx, hook: CH) {
    let me = ctx.creature.guid;
    match hook {
        CH::Reset => with_state(me, |st| st.reset()),
        CH::SpellHit | CH::DoAction
            if ctx.apply && (hook == CH::SpellHit || ctx.action_id == 1) =>
        {
            if roll_chance(30) {
                cast(ctx, me, me, 52_225, false);
                note(ctx, "set_entry", format!("creature={me} entry=48387"));
                set_faction(ctx, me, FACTION_MONSTER);
            } else {
                set_uflags(ctx, me, UnitFlags::UNINTERACTIBLE);
            }
            set_nflags(ctx, me, NPCFlags1::NONE.bits());
            cast(ctx, me, me, 37_752, false);
            note(ctx, "move_random", format!("creature={me} radius=8.0"));
            with_state(me, |st| {
                st.schedule_event(1, 20_000);
                st.set_flag(0, true);
            });
            if let Some(p) = ctx.actor.as_ref().filter(|a| a.is_player) {
                kill_credit(ctx, p.guid, 47_747);
            }
        }
        CH::UpdateAi => {
            let despawn = with_state(me, |st| {
                if !st.has_flag(0) {
                    return false;
                }
                let hit = st.update_events(ctx.diff_ms).contains(&1);
                if hit && ctx.creature.in_combat {
                    st.schedule_event(1, 5_000);
                }
                hit && !ctx.creature.in_combat
            });
            if despawn {
                ctx.push_action(Act::DespawnSelf { delay_ms: 0 });
                let _ = cleanup_state(me);
            }
        }
        CH::CorpseRemoved => _ = cleanup_state(me),
        _ => {}
    }
}

/// Register Azuremyst (`4`), Desolace (`1`), Durotar (`2`), and Felwood (`1`).
pub(super) fn register_kalimdor_2(reg: &mut WorldScriptRegistryLikeCpp) {
    use CH::{
        CorpseRemoved as Cr, DoAction as Da, GossipHello as Gh, GossipSelect as Gs,
        JustAppeared as Ja, JustEngagedWith as Je, MoveInLineOfSight as Los, MovementInform as Mi,
        QuestAccept as Qa, Reset as Rs, SetData as Sd, SetGuidData as Sg, SpellHit as Sh,
        UpdateAi as Ua, WaypointReached as Wr,
    };
    let mut add = |n: &'static str, h: &[CH], f: fn(&mut Ctx, CH)| {
        reg.register_creature_script(n, CreatureScriptHandlerLikeCpp::new(h, f));
    };
    add(
        "npc_draenei_survivor",
        &[Ja, Rs, Los, Sh, Ua, Cr],
        npc_draenei_survivor,
    );
    add(
        "npc_engineer_spark_overgrind",
        &[Ja, Rs, Sd, Je, Gs, Ua, Cr],
        npc_engineer_spark_overgrind,
    );
    add("npc_injured_draenei", &[Ja, Rs], npc_injured_draenei);
    add("npc_magwin", &[Rs, Je, Qa, Wr, Ua, Sg, Cr], npc_magwin);
    add(
        "npc_aged_dying_ancient_kodo",
        &[Los, Sh, Gh, Cr],
        npc_aged_dying_ancient_kodo,
    );
    add("npc_lazy_peon", &[Rs, Los, Mi, Sh, Ua, Cr], npc_lazy_peon);
    add("npc_mithaka", &[Rs, Sd, Gh, Cr], npc_mithaka);
    add(
        "npc_whisperwind_lasher",
        &[Rs, Sh, Da, Ua, Cr],
        npc_whisperwind_lasher,
    );
}
