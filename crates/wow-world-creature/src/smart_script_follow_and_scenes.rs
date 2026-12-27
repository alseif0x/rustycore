// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI executors for `SMART_ACTION_FOLLOW` (`29`),
//! `SMART_ACTION_SUMMON_CREATURE_GROUP` (`107`), `SMART_ACTION_SCENE_PLAY` (`129`),
//! and `SMART_ACTION_SCENE_CANCEL` (`130`) (`L7` / `#48`).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `AI/SmartScripts/SmartScript.cpp:882-905, 1998-2007, 2300-2315`
//! - `AI/SmartScripts/SmartAI.cpp:290-291, 421-424, 500-506, 811-857, 958-974`
//! - `Entities/Object/Object.cpp:2133-2148` (`WorldObject::SummonCreatureGroup`)
//! - `Entities/Player/SceneMgr.cpp:36-81, 95-103, 178-188`

use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;

use wow_ai::{SmartEventType, SmartTargetSpec, SmartTargetType};
use wow_constants::movement::MovementFlag;
use wow_core::{ObjectGuid, Position};
use wow_data::SUMMONER_TYPE_CREATURE_LIKE_CPP;
use wow_entities::{Creature, MovementGeneratorKind, MovementSlot};
use wow_map::MapManager;
use wow_movement::{ChaseAngle, FollowMovementAction, FollowMovementGenerator, FollowUnitSnapshot};
use wow_packet::ServerPacket;
use wow_packet::packets::movement::{MonsterMove, MonsterMoveStop, MovementMonsterSpline};
use wow_packet::packets::world_services::{CancelScene, PlayScene};
use wow_world_core::creature_movement::CreatureMovementLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::pet_ai_tick::{compute_pet_follow_position_like_cpp, step_position_toward_like_cpp};
use crate::smart_script_go_and_world_actions::resolve_world_object_targets_like_cpp;
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
    apply_smart_action_to_creature, build_event_context,
};

/// C++ `INTERACTION_DISTANCE` (`ObjectDefines.h:24`).
const INTERACTION_DISTANCE_LIKE_CPP: f32 = 5.0;
/// C++ `SmartAI::_followArrivedTimer` default (`SmartAI.cpp:820, 972`).
const FOLLOW_ARRIVED_TIMER_MS_LIKE_CPP: u32 = 1_000;
/// C++ `SmartAI::StopFollow` despawn timer (`SmartAI.cpp:854`).
const FOLLOW_COMPLETE_DESPAWN_MS_LIKE_CPP: u32 = 5_000;
/// C++ `baseMoveSpeed[MOVE_WALK]` / `baseMoveSpeed[MOVE_RUN]` baseline (yd/s).
const BASE_WALK_SPEED_LIKE_CPP: f32 = 2.5;
const BASE_RUN_SPEED_LIKE_CPP: f32 = 7.0;
const FOLLOW_ARRIVAL_EPSILON_LIKE_CPP: f32 = 0.05;

/// Active `SmartAI` follow state owned by [`CreatureSmartScriptRuntimeStateLikeCpp`].
/// Cleared on death or `StopFollow`, preserved across `Reset()` / evade (`SmartAI.cpp:500-506`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SmartFollowStateLikeCpp {
    pub target_guid: ObjectGuid,
    pub arrived_timer_ms: u32,
    pub arrived_entry: u32,
    pub generator: FollowMovementGenerator,
    pub destination: Option<Position>,
    pub walking: bool,
}

impl SmartFollowStateLikeCpp {
    pub(crate) fn reset_for_evade_like_cpp(&mut self) {
        self.generator.reset_like_cpp();
        self.destination = None;
        self.walking = false;
    }
}

/// C++ `SMART_ACTION_FOLLOW` (`29`) target helper: empty for `SMART_TARGET_NONE`.
pub(crate) fn resolve_non_none_targets(
    map: &wow_map::Map,
    guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    target: &SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> Vec<ObjectGuid> {
    if target.target_type == SmartTargetType::None {
        Vec::new()
    } else {
        resolve_world_object_targets_like_cpp(map, guid, map_id, instance_id, target, recipients)
    }
}

fn broadcast_follow_movement_packet_like_cpp(
    map_id: u16,
    instance_id: u32,
    origin: Position,
    visibility_range: f32,
    packet_bytes: Vec<u8>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let max_dist_sq = visibility_range * visibility_range;
    for r in recipients {
        if r.is_in_world
            && r.map_id == map_id
            && r.instance_id == instance_id
            && r.position.distance_sq(&origin) <= max_dist_sq
        {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: r.guid,
                registration: r.registration,
                packet_bytes: packet_bytes.clone(),
                realm: false,
            });
        }
    }
}

fn clear_creature_follow_motion_like_cpp(
    creature: &mut Creature,
) -> Option<(Position, f32, Vec<u8>)> {
    let guid = creature.guid();
    let motion = &mut creature.unit_mut().subsystems_mut().motion;
    let _ = motion.remove_generator_kind(MovementGeneratorKind::Follow, MovementSlot::Active);
    motion.move_idle();
    let stop = creature.stop_move_spline_like_cpp()?;
    let bytes = MonsterMoveStop {
        mover_guid: guid,
        current_pos: stop.position,
        spline_id: stop.spline_id,
    }
    .to_bytes();
    Some((stop.position, creature.visibility_range_like_cpp(), bytes))
}

/// C++ `SMART_ACTION_FOLLOW` (`29`, `SmartScript.cpp:882-905`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_follow_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    dist: u32,
    raw_angle: u32,
    entry: u32,
    _credit: u32,
    _credit_type: u32,
    target: &SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    if state.get(map_id, instance_id, guid).is_none() {
        return;
    }
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let targets = resolve_non_none_targets(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    if targets.is_empty() {
        if state.remove_follow(map_id, instance_id, guid).is_some()
            && let Some(stop_packet) = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(guid, clear_creature_follow_motion_like_cpp)
        {
            if let Some((origin, range, bytes)) = stop_packet {
                broadcast_follow_movement_packet_like_cpp(
                    map_id,
                    instance_id,
                    origin,
                    range,
                    bytes,
                    recipients,
                    deliveries,
                );
            }
            summary.state_mutations += 1;
        }
        return;
    }
    let Some(target_guid) = targets
        .into_iter()
        .find(|t| t.is_player() || t.is_creature())
    else {
        return;
    };
    let angle = if raw_angle > 6 {
        (raw_angle as f32) * PI / 180.0
    } else {
        raw_angle as f32
    };
    let distance = (dist as f32) + 0.1;
    let mut generator =
        FollowMovementGenerator::new(target_guid, distance, ChaseAngle::new(angle), None);
    generator.initialize_like_cpp();
    if map_entry
        .map_mut()
        .with_creature_mut_like_cpp(guid, |creature| {
            creature
                .unit_mut()
                .subsystems_mut()
                .motion
                .move_follow(target_guid, None);
        })
        .is_some()
    {
        state.insert_follow(
            map_id,
            instance_id,
            guid,
            SmartFollowStateLikeCpp {
                target_guid,
                arrived_timer_ms: FOLLOW_ARRIVED_TIMER_MS_LIKE_CPP,
                arrived_entry: entry,
                generator,
                destination: None,
                walking: false,
            },
        );
        summary.state_mutations += 1;
    }
}

/// C++ `SmartAI::UpdateFollow` (`SmartAI.cpp:958-974`) plus `FollowMovementGenerator` stepping.
#[allow(clippy::too_many_arguments)]
pub(crate) fn update_smart_follows_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    dead_keys: &HashSet<(u16, u32, ObjectGuid)>,
    diff_ms: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let keys = state.follow_keys();
    let store = catalogs.smart_scripts.as_ref();
    let max_dist_sq = INTERACTION_DISTANCE_LIKE_CPP * INTERACTION_DISTANCE_LIKE_CPP;

    for (map_id, instance_id, guid) in keys {
        if dead_keys.contains(&(map_id, instance_id, guid)) {
            state.remove_follow(map_id, instance_id, guid);
            continue;
        }
        let Some(mut follow) = state.follow(map_id, instance_id, guid).copied() else {
            continue;
        };
        let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
            continue;
        };
        let diff_id = map_entry.difficulty() as u32;
        let Some((owner_pos, owner_reach, owner_alive, in_combat, mov_flags)) =
            map_entry.map().get_typed_creature(guid).map(|c| {
                (
                    c.position(),
                    c.unit().data().combat_reach,
                    c.is_alive(),
                    c.is_in_combat(),
                    c.movement_flags_like_cpp() | c.unit().movement_flags_like_cpp(),
                )
            })
        else {
            state.remove_follow(map_id, instance_id, guid);
            continue;
        };
        if !owner_alive {
            continue;
        }

        if follow.arrived_timer_ms < diff_ms {
            let arrived = follow.arrived_entry != 0 && {
                let nearby = map_entry.map().nearby_cell_guids_like_cpp(
                    owner_pos.x,
                    owner_pos.y,
                    INTERACTION_DISTANCE_LIKE_CPP,
                );
                nearby.grid.creatures.into_iter().any(|cg| {
                    cg != guid
                        && map_entry.map().get_typed_creature(cg).is_some_and(|c| {
                            c.is_alive()
                                && c.entry() == follow.arrived_entry
                                && owner_pos.distance_sq(&c.position()) <= max_dist_sq
                        })
                })
            };
            if arrived {
                let _ = state.remove_follow(map_id, instance_id, guid);
                let _ = map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(guid, |creature| {
                        if let Some((origin, range, bytes)) =
                            clear_creature_follow_motion_like_cpp(creature)
                        {
                            broadcast_follow_movement_packet_like_cpp(
                                map_id,
                                instance_id,
                                origin,
                                range,
                                bytes,
                                recipients,
                                deliveries,
                            );
                        }
                        let _ = creature.forced_despawn_runtime(
                            FOLLOW_COMPLETE_DESPAWN_MS_LIKE_CPP,
                            0,
                            unix_now(),
                        );
                        summary.state_mutations += 1;
                        // Upstream TC `SmartAI::StopFollow` (`SmartAI.cpp:832-852`) clears
                        // `_followGUID`/`_followCredit`/`_followCreditType` before `GetPlayer`,
                        // so `player` is always null when invoking `SMART_EVENT_FOLLOW_COMPLETED`.
                        if let Some(rt) = state.get_mut(map_id, instance_id, guid) {
                            let ctx = build_event_context(creature, None, 0, 0, diff_id);
                            let actions = rt.process_events_for(
                                SmartEventType::FollowCompleted,
                                &ctx,
                                Some(store),
                            );
                            summary.events_processed += 1;
                            for action in actions {
                                apply_smart_action_to_creature(
                                    creature,
                                    map_id,
                                    instance_id,
                                    guid,
                                    action,
                                    catalogs,
                                    recipients,
                                    creature_names,
                                    deliveries,
                                    summary,
                                );
                            }
                        }
                    });
                continue;
            }
            follow.arrived_timer_ms = FOLLOW_ARRIVED_TIMER_MS_LIKE_CPP;
        } else {
            follow.arrived_timer_ms -= diff_ms;
        }

        if !in_combat {
            let target_info = if follow.target_guid.is_player() {
                recipients
                    .iter()
                    .find(|r| {
                        r.guid == follow.target_guid
                            && r.is_in_world
                            && r.map_id == map_id
                            && r.instance_id == instance_id
                    })
                    .map(|r| {
                        let (reach, walking) = map_entry
                            .map()
                            .get_typed_player(follow.target_guid)
                            .map_or((1.5, false), |p| {
                                (
                                    p.unit().data().combat_reach,
                                    p.unit()
                                        .movement_flags_like_cpp()
                                        .contains(MovementFlag::WALKING),
                                )
                            });
                        (r.position, reach, walking)
                    })
            } else {
                map_entry
                    .map()
                    .get_typed_creature(follow.target_guid)
                    .filter(|c| c.is_alive())
                    .map(|c| {
                        (
                            c.position(),
                            c.unit().data().combat_reach,
                            (c.movement_flags_like_cpp() | c.unit().movement_flags_like_cpp())
                                .contains(MovementFlag::WALKING),
                        )
                    })
            };
            if let Some((target_pos, target_reach, target_is_walking)) = target_info {
                let can_move = !mov_flags.contains(MovementFlag::ROOT);
                let has_move = follow.destination.is_some();
                let snapshot = FollowUnitSnapshot {
                    owner_position: owner_pos,
                    target_position: target_pos,
                    owner_combat_reach: owner_reach,
                    target_combat_reach: target_reach,
                    owner_alive: true,
                    target_in_world: true,
                    can_move,
                    movement_prevented_by_casting: false,
                    owner_has_follow_move: has_move,
                    owner_movespline_finalized: !has_move,
                    target_is_walking,
                    owner_is_pet_of_target: false,
                };
                match follow
                    .generator
                    .update_like_cpp(true, true, diff_ms, snapshot)
                {
                    FollowMovementAction::Launch(plan) => {
                        let dest = compute_pet_follow_position_like_cpp(
                            target_pos,
                            plan.desired_range + owner_reach + target_reach,
                            plan.desired_relative_angle,
                        );
                        let walk =
                            plan.target_is_walking || mov_flags.contains(MovementFlag::WALKING);
                        follow.destination = Some(dest);
                        follow.walking = walk;
                        if can_move
                            && owner_pos.distance(&dest) > FOLLOW_ARRIVAL_EPSILON_LIKE_CPP
                            && let Some(Some((origin, range, bytes))) = map_entry
                                .map_mut()
                                .with_creature_mut_like_cpp(guid, |creature| {
                                    let range = creature.visibility_range_like_cpp();
                                    let (from, spline) =
                                        CreatureMovementLikeCpp::canonical_like_cpp(creature)
                                            .begin_follow_move_spline_like_cpp(
                                                dest,
                                                walk,
                                                Some(target_pos.orientation),
                                            )?;
                                    let bytes = MonsterMove {
                                        mover_guid: guid,
                                        current_pos: from,
                                        spline: MovementMonsterSpline::from_move_spline(&spline),
                                    }
                                    .to_bytes();
                                    Some((from, range, bytes))
                                })
                        {
                            broadcast_follow_movement_packet_like_cpp(
                                map_id,
                                instance_id,
                                origin,
                                range,
                                bytes,
                                recipients,
                                deliveries,
                            );
                        }
                    }
                    FollowMovementAction::StopMoving
                    | FollowMovementAction::StopMovingAndInform(_)
                    | FollowMovementAction::ClearFollowMoveAndInform(_) => {
                        follow.destination = None;
                        follow.walking = false;
                        if let Some(Some((origin, range, bytes))) = map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(guid, |creature| {
                                let stop = creature.stop_move_spline_like_cpp()?;
                                let bytes = MonsterMoveStop {
                                    mover_guid: guid,
                                    current_pos: stop.position,
                                    spline_id: stop.spline_id,
                                }
                                .to_bytes();
                                Some((stop.position, creature.visibility_range_like_cpp(), bytes))
                            })
                        {
                            broadcast_follow_movement_packet_like_cpp(
                                map_id,
                                instance_id,
                                origin,
                                range,
                                bytes,
                                recipients,
                                deliveries,
                            );
                        }
                    }
                    FollowMovementAction::Continue | FollowMovementAction::Finished => {}
                }
                if can_move && let Some(dest) = follow.destination {
                    let speed = if follow.walking || mov_flags.contains(MovementFlag::WALKING) {
                        BASE_WALK_SPEED_LIKE_CPP
                    } else {
                        BASE_RUN_SPEED_LIKE_CPP
                    };
                    let max_step = speed * (diff_ms as f32 / 1_000.0);
                    if max_step > 0.0 && owner_pos.distance(&dest) > FOLLOW_ARRIVAL_EPSILON_LIKE_CPP
                    {
                        let next_pos = step_position_toward_like_cpp(owner_pos, dest, max_step);
                        if map_entry
                            .map_mut()
                            .relocate_map_object_like_cpp(guid, next_pos)
                            .is_ok()
                        {
                            summary.state_mutations += 1;
                            if next_pos.distance(&dest) <= FOLLOW_ARRIVAL_EPSILON_LIKE_CPP {
                                follow.destination = None;
                                let _ = map_entry.map_mut().with_creature_mut_like_cpp(
                                    guid,
                                    |creature| {
                                        CreatureMovementLikeCpp::canonical_like_cpp(creature)
                                            .finish_move();
                                    },
                                );
                            }
                        }
                    } else {
                        follow.destination = None;
                        let _ = map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(guid, |creature| {
                                CreatureMovementLikeCpp::canonical_like_cpp(creature).finish_move();
                            });
                    }
                }
            }
        }
        state.insert_follow(map_id, instance_id, guid, follow);
    }
}

/// C++ `SMART_ACTION_SUMMON_CREATURE_GROUP` (`107`, `SmartScript.cpp:1998-2007`,
/// `Object.cpp:2133-2148`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_summon_creature_group_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    group: u8,
    attack_invoker: bool,
    invoker: Option<ObjectGuid>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(groups) = catalogs.summon_groups.as_deref() else {
        return;
    };
    let Some((summoner_entry, summoner_spawn, diff_id)) = map_guard
        .find_map(u32::from(map_id), instance_id)
        .and_then(|m| {
            m.map()
                .get_typed_creature(guid)
                .map(|c| (c.entry(), c.spawn_id(), m.difficulty() as u32))
        })
    else {
        return;
    };
    let Some(entries) =
        groups.get_summon_group_like_cpp(summoner_entry, SUMMONER_TYPE_CREATURE_LIKE_CPP, group)
    else {
        return;
    };
    let mut spawned = Vec::new();
    // Gate on `invoker.is_some()` because `summon_temporary_creature_like_cpp` falls back to
    // `summoner_victim`, whereas `SmartScript.cpp:2005` only calls `AttackStart(unit)` when set.
    let should_attack = attack_invoker && invoker.is_some();
    for row in entries {
        let pos = Position::new(
            row.position_x,
            row.position_y,
            row.position_z,
            row.orientation,
        );
        let resolved_type =
            wow_entities::temp_summon_type_from_u32_like_cpp(u32::from(row.summon_type))
                .unwrap_or(wow_constants::object::TempSummonType::ManualDespawn);
        if let Some(summon_guid) =
            crate::smart_script_summon::summon_temporary_creature_with_type_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                row.entry,
                Some(pos),
                resolved_type,
                row.summon_time_ms,
                should_attack,
                invoker,
                catalogs.summon_templates.as_ref(),
            )
        {
            spawned.push((summon_guid, row.entry));
        }
    }
    if !spawned.is_empty() {
        summary.state_mutations += 1;
        summary.mark_visibility_dirty_like_cpp(map_id, instance_id);
        let store = catalogs.smart_scripts.as_ref();
        for (summon_guid, summon_entry) in spawned {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let _ = map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(guid, |creature| {
                        if let Some((rt, _)) = state.ensure_runtime(
                            (map_id, instance_id, guid),
                            summoner_entry,
                            summoner_spawn,
                            store,
                        ) {
                            let ctx = build_event_context(
                                creature,
                                Some(summon_guid),
                                summon_entry,
                                0,
                                diff_id,
                            );
                            let chained = rt.process_events_for(
                                SmartEventType::SummonedUnit,
                                &ctx,
                                Some(store),
                            );
                            if !chained.is_empty() {
                                summary.events_processed += 1;
                            }
                            for next in chained {
                                apply_smart_action_to_creature(
                                    creature,
                                    map_id,
                                    instance_id,
                                    guid,
                                    next,
                                    catalogs,
                                    recipients,
                                    creature_names,
                                    deliveries,
                                    summary,
                                );
                            }
                        }
                    });
            }
            crate::smart_script_combat::dispatch_just_summoned_smart_ai_like_cpp(
                map_guard,
                state,
                map_id,
                instance_id,
                summon_guid,
                Some(guid),
                catalogs,
                recipients,
                creature_names,
                deliveries,
                summary,
            );
        }
    }
}

/// C++ `SMART_ACTION_SCENE_PLAY` (`129`, `SmartScript.cpp:2300-2307`, `SceneMgr.cpp:36-81`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_scene_play_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    scene_id: u32,
    target: &SmartTargetSpec,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(tpl) = catalogs
        .scene_templates
        .as_deref()
        .and_then(|s| s.get_scene_template_like_cpp(scene_id))
    else {
        return;
    };
    if !catalogs
        .scene_script_packages
        .as_deref()
        .is_some_and(|p| p.contains(tpl.scene_package_id))
    {
        return;
    }
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let targets = resolve_non_none_targets(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    for target_guid in targets {
        if !target_guid.is_player() {
            continue;
        }
        let Some(r) = recipients.iter().find(|r| {
            r.guid == target_guid
                && r.is_in_world
                && r.map_id == map_id
                && r.instance_id == instance_id
        }) else {
            continue;
        };
        let Some(scene_instance_id) =
            map_entry
                .map_mut()
                .get_typed_player_mut(target_guid)
                .map(|p| {
                    p.gameplay_state_mut().scenes.allocate_template_like_cpp(
                        tpl.scene_id,
                        tpl.playback_flags,
                        tpl.scene_package_id,
                        tpl.encrypted,
                        tpl.script_id.0,
                    )
                })
        else {
            continue;
        };
        deliveries.push(CreatureTextDeliveryLikeCpp {
            registration: r.registration,
            recipient_guid: r.guid,
            packet_bytes: PlayScene {
                scene_id: tpl.scene_id as i32,
                playback_flags: tpl.playback_flags,
                scene_instance_id,
                scene_script_package_id: tpl.scene_package_id as i32,
                transport_guid: ObjectGuid::EMPTY,
                location: [
                    r.position.x,
                    r.position.y,
                    r.position.z,
                    r.position.orientation,
                ],
                encrypted: tpl.encrypted,
            }
            .to_bytes(),
            realm: false,
        });
        summary.state_mutations += 1;
    }
}

/// C++ `SMART_ACTION_SCENE_CANCEL` (`130`, `SmartScript.cpp:2308-2315`, `SceneMgr.cpp:178-188`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_scene_cancel_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    scene_id: u32,
    target: &SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let targets = resolve_non_none_targets(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    for target_guid in targets {
        if !target_guid.is_player() {
            continue;
        }
        let Some(r) = recipients.iter().find(|r| {
            r.guid == target_guid
                && r.is_in_world
                && r.map_id == map_id
                && r.instance_id == instance_id
        }) else {
            continue;
        };
        let removed = map_entry
            .map_mut()
            .get_typed_player_mut(target_guid)
            .map(|p| {
                p.gameplay_state_mut()
                    .scenes
                    .cancel_by_scene_id_like_cpp(scene_id)
            })
            .unwrap_or_default();
        for scene_instance_id in removed {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                registration: r.registration,
                recipient_guid: r.guid,
                packet_bytes: CancelScene {
                    scene_instance_id: scene_instance_id as i32,
                }
                .to_bytes(),
                realm: false,
            });
            summary.state_mutations += 1;
        }
    }
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_follow_and_scenes.rs"]
mod tests;
