// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Charge, knockback, leap/jump, and summon spell effects.

use super::*;

pub(in crate::execution_session) fn read_unit_pos_and_radius<H: SpellExecutionHostLikeCpp>(
    host: &H,
    guid: ObjectGuid,
) -> Option<(Position, f32)> {
    let core = host.core();
    let handle = core.player_handle_like_cpp?;
    let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
    let wow_map::PlayerResidenceLikeCpp::Active(key) = manager.player_residence_like_cpp(handle)?
    else {
        return None;
    };
    let map = manager.find_map(key.map_id, key.instance_id)?.map();
    let unit = if guid.is_player() {
        map.get_typed_player(guid).map(|p| p.unit())
    } else if guid.is_creature_or_vehicle() {
        map.get_typed_creature(guid).map(|c| c.unit())
    } else if guid.is_pet() {
        map.get_typed_pet(guid).map(|p| p.creature().unit())
    } else {
        None
    }?;
    Some((
        unit.world().position(),
        unit.data().bounding_radius.max(0.0),
    ))
}

pub(in crate::execution_session) fn relocate_unit_on_current_map<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    guid: ObjectGuid,
    dest: Position,
) -> bool {
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return false;
    };
    let Some(manager_lock) = core.canonical_map_manager.as_ref() else {
        return false;
    };
    let Ok(mut manager) = manager_lock.lock() else {
        return false;
    };
    if guid == player_guid && guid.is_player() {
        return manager.relocate_player_like_cpp(handle, dest).is_ok();
    }
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return false;
    };
    let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id) else {
        return false;
    };
    map_entry
        .map_mut()
        .relocate_map_object_like_cpp(guid, dest)
        .is_ok()
}

/// C++ `Spell::EffectCharge` / `Spell::EffectChargeDest` (`SpellEffects.cpp:3867-3962`).
#[allow(clippy::too_many_arguments)]
pub(in crate::execution_session) async fn apply_charge_effect_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    effect_type: u32,
    trigger_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
) -> Result<(), &'static str> {
    let Some((start_pos, caster_radius)) = read_unit_pos_and_radius(host, caster_guid) else {
        return Ok(());
    };

    let dest = if effect_type == spell_effect_types::SPELL_EFFECT_CHARGE_DEST {
        let Some(dst_pos) = effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|l| l.position)
        else {
            return Ok(());
        };
        let dx = dst_pos.x - start_pos.x;
        let dy = dst_pos.y - start_pos.y;
        Position::new(dst_pos.x, dst_pos.y, dst_pos.z, dy.atan2(dx))
    } else {
        if target_guid.is_empty() || target_guid == caster_guid {
            return Ok(());
        }
        let Some((target_pos, target_radius)) = read_unit_pos_and_radius(host, target_guid) else {
            return Ok(());
        };
        let dx = target_pos.x - start_pos.x;
        let dy = target_pos.y - start_pos.y;
        let dist = (dx * dx + dy * dy).sqrt();
        let angle = if dist > 0.001 {
            dy.atan2(dx)
        } else {
            start_pos.orientation
        };
        let stop_dist = (caster_radius + target_radius + 0.5).min(dist);
        let travel = (dist - stop_dist).max(0.0);
        Position::new(
            start_pos.x + angle.cos() * travel,
            start_pos.y + angle.sin() * travel,
            target_pos.z,
            angle,
        )
    };

    relocate_unit_on_current_map(host, caster_guid, dest);

    let dist = start_pos.distance(&dest);
    let move_time_ms = ((dist / SPEED_CHARGE_LIKE_CPP) * 1000.0)
        .round()
        .clamp(100.0, 10_000.0) as u32;
    let pkt = MonsterMove::single_destination(
        caster_guid,
        start_pos,
        next_spline_id(),
        move_time_ms,
        0,
        dest,
    );
    host.send_packet(&pkt);
    host.broadcast_creature_packet_to_visible_set_like_cpp(caster_guid, pkt.to_bytes());

    if trigger_spell_id > 0 {
        apply_trigger_spell_effect_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            trigger_spell_id,
            None,
            caster_guid,
            target_guid,
            cast_id,
            effect_target_data,
            metadata,
        )
        .await?;
    }

    Ok(())
}

/// C++ `Spell::EffectKnockBack` (`SpellEffects.cpp:3964-4006`) and
/// `Unit::KnockbackFrom` (`Unit.cpp:11704-11743`).
#[allow(clippy::too_many_arguments)]
pub(in crate::execution_session) fn apply_knock_back_effect_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    effect_type: u32,
    misc_value_1: i32,
    base_points: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) -> bool {
    if target_guid.is_empty() {
        return false;
    }

    let speed_xy = misc_value_1 as f32 * 0.1;
    let speed_z = base_points as f32 * 0.1;
    if speed_xy.abs() < 0.01 && speed_z.abs() < 0.01 {
        return false;
    }

    let origin = if effect_type == spell_effect_types::SPELL_EFFECT_KNOCK_BACK_DEST {
        match effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|l| l.position)
        {
            Some(pos) => pos,
            None => return false,
        }
    } else {
        match read_unit_pos_and_radius(host, caster_guid) {
            Some((pos, _)) => pos,
            None => return false,
        }
    };

    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);

    // Check C++ boss and ROOT|STUNNED immunities (`SpellEffects.cpp:3972-3979`).
    let target_state = {
        let core = host.core();
        core.player_handle_like_cpp.and_then(|handle| {
            let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
            let wow_map::PlayerResidenceLikeCpp::Active(key) =
                manager.player_residence_like_cpp(handle)?
            else {
                return None;
            };
            let map = manager.find_map(key.map_id, key.instance_id)?.map();
            if target_guid.is_creature_or_vehicle() {
                let creature = map.get_typed_creature(target_guid)?;
                let unit = creature.unit();
                Some((
                    unit.world().position(),
                    creature.is_world_boss_like_cpp(),
                    unit.unit_flags_like_cpp(),
                    unit.movement_flags_like_cpp(),
                ))
            } else if target_guid.is_player() {
                let player = map.get_typed_player(target_guid)?;
                let unit = player.unit();
                Some((
                    unit.world().position(),
                    false,
                    unit.unit_flags_like_cpp(),
                    unit.movement_flags_like_cpp(),
                ))
            } else if target_guid.is_pet() {
                let pet = map.get_typed_pet(target_guid)?;
                let unit = pet.creature().unit();
                Some((
                    unit.world().position(),
                    false,
                    unit.unit_flags_like_cpp(),
                    unit.movement_flags_like_cpp(),
                ))
            } else {
                None
            }
        })
    };

    let Some((target_pos, is_boss, unit_flags, movement_flags)) = target_state else {
        return false;
    };

    if caster_guid.is_player() && is_boss {
        return false;
    }
    if unit_flags.contains(UnitFlags::STUNNED) || movement_flags.contains(MovementFlag::ROOT) {
        return false;
    }

    // C++ `SpellEffects.cpp:3982-3983`: interrupt non-melee casts without school lockout.
    if target_guid == player_guid {
        let _ =
            super::super::channel_and_missile::finish_or_cancel_active_channel_like_cpp(host, None);
        host.mutate_cast_execution_like_cpp(|state| {
            state.active = None;
        });
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            let spells = &mut player.unit_mut().subsystems_mut().spells;
            spells.clear_current_spell(CurrentSpellSlot::Generic);
            spells.clear_current_spell(CurrentSpellSlot::Channeled);
        });
    } else if let Some(handle) = host.core().player_handle_like_cpp {
        if let Some(manager_lock) = host.core().canonical_map_manager.as_ref() {
            if let Ok(mut manager) = manager_lock.lock() {
                if let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                    manager.player_residence_like_cpp(handle)
                {
                    if let Some(map_entry) = manager.find_map_mut(key.map_id, key.instance_id) {
                        let map = map_entry.map_mut();
                        if let Some(creature) = map.get_typed_creature_mut(target_guid) {
                            let spells = &mut creature.unit_mut().subsystems_mut().spells;
                            spells.clear_current_spell(CurrentSpellSlot::Generic);
                            spells.clear_current_spell(CurrentSpellSlot::Channeled);
                        }
                    }
                }
            }
        }
    }

    let dx = target_pos.x - origin.x;
    let dy = target_pos.y - origin.y;
    let dist = (dx * dx + dy * dy).sqrt();
    let mut angle = if dist > 0.001 {
        dy.atan2(dx)
    } else {
        target_pos.orientation + std::f32::consts::PI
    };
    let mut actual_speed_xy = speed_xy;
    if actual_speed_xy < 0.0 {
        actual_speed_xy = -actual_speed_xy;
        angle -= std::f32::consts::PI;
    }
    let vcos = angle.cos();
    let vsin = angle.sin();

    let flight_time_s = if speed_z > 0.0 {
        (2.0 * speed_z / MOVEMENT_GRAVITY_LIKE_CPP).max(0.25)
    } else {
        0.5
    };
    let travel = actual_speed_xy * flight_time_s;
    let dest = Position::new(
        target_pos.x + vcos * travel,
        target_pos.y + vsin * travel,
        target_pos.z,
        target_pos.orientation,
    );

    relocate_unit_on_current_map(host, target_guid, dest);

    if target_guid == player_guid && target_guid.is_player() {
        let seq = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                player.unit_mut().next_movement_counter_like_cpp()
            })
            .unwrap_or(0);
        // C++ `Unit::KnockbackFrom` (`Unit.cpp:11741`): `SendMoveKnockBack(player, speedXY, -speedZ, vcos, vsin)`.
        let pkt = MoveKnockBack {
            mover_guid: target_guid,
            sequence_index: seq,
            direction_x: vcos,
            direction_y: vsin,
            speeds: MoveKnockBackSpeeds {
                horz_speed: actual_speed_xy,
                vert_speed: -speed_z,
            },
        };
        host.send_packet(&pkt);
    } else {
        let move_time_ms = (flight_time_s * 1000.0).round().clamp(150.0, 5_000.0) as u32;
        let pkt = MonsterMove {
            mover_guid: target_guid,
            current_pos: target_pos,
            spline: MovementMonsterSpline {
                id: next_spline_id(),
                destination: dest,
                movement: MovementSpline {
                    flags: SPLINE_FLAG_PARABOLIC_LIKE_CPP,
                    move_time: move_time_ms,
                    points: vec![dest],
                    jump_extra: Some(MonsterSplineJumpExtraData {
                        jump_gravity: MOVEMENT_GRAVITY_LIKE_CPP,
                        start_time: 0,
                        duration: move_time_ms,
                    }),
                    ..MovementSpline::default()
                },
                ..MovementMonsterSpline::default()
            },
        };
        host.send_packet(&pkt);
        host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, pkt.to_bytes());
    }

    true
}

/// C++ `Spell::EffectLeap` (`29`, Blink), `Spell::EffectLeapBack` (`138`, Disengage),
/// and `Spell::EffectJump` / `EffectJumpDest` (`41`, `42`, `213`).
#[allow(clippy::too_many_arguments)]
pub(in crate::execution_session) fn apply_leap_or_jump_effect_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    effect_type: u32,
    effect_index: u32,
    misc_value_1: i32,
    base_points: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) -> bool {
    let Some((start_pos, _)) = read_unit_pos_and_radius(host, caster_guid) else {
        return false;
    };
    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);

    match effect_type {
        spell_effect_types::SPELL_EFFECT_LEAP => {
            let dest = effect_target_data
                .dst_location
                .as_ref()
                .or(fallback_target_data.dst_location.as_ref())
                .map(|l| l.position)
                .unwrap_or_else(|| {
                    let dist = if base_points > 0 {
                        base_points as f32
                    } else {
                        20.0
                    };
                    Position::new(
                        start_pos.x + start_pos.orientation.cos() * dist,
                        start_pos.y + start_pos.orientation.sin() * dist,
                        start_pos.z,
                        start_pos.orientation,
                    )
                });
            relocate_unit_on_current_map(host, caster_guid, dest);
            if caster_guid == player_guid && caster_guid.is_player() {
                let seq = host
                    .core()
                    .mutate_canonical_player_like_cpp(|player| {
                        player.unit_mut().next_movement_counter_like_cpp()
                    })
                    .unwrap_or(0);
                host.send_packet(&MoveTeleport {
                    mover_guid: caster_guid,
                    position: dest,
                    facing: dest.orientation,
                    sequence_index: seq,
                    preload_world: 0,
                    transport_guid: None,
                });
                let update_pkt = MoveUpdateTeleport {
                    status: MovementInfo {
                        guid: caster_guid,
                        position: dest,
                        ..MovementInfo::default()
                    },
                };
                host.broadcast_creature_packet_to_visible_set_like_cpp(
                    caster_guid,
                    update_pkt.to_bytes(),
                );
            }
            true
        }
        spell_effect_types::SPELL_EFFECT_LEAP_BACK => {
            let speed_xy = misc_value_1 as f32 * 0.1;
            let speed_z = base_points as f32 * 0.1;
            if speed_xy.abs() < 0.01 && speed_z.abs() < 0.01 {
                return false;
            }
            let facing_offset = spell_info
                .effects()
                .iter()
                .find(|eff| eff.effect_index == effect_index)
                .map(|eff| eff.position_facing)
                .filter(|&f| f.abs() > 0.001)
                .unwrap_or(std::f32::consts::PI);
            let angle = start_pos.orientation + facing_offset;
            let vcos = angle.cos();
            let vsin = angle.sin();
            let flight_time_s = if speed_z > 0.0 {
                (2.0 * speed_z / MOVEMENT_GRAVITY_LIKE_CPP).max(0.25)
            } else {
                0.5
            };
            let travel = speed_xy * flight_time_s;
            let dest = Position::new(
                start_pos.x + vcos * travel,
                start_pos.y + vsin * travel,
                start_pos.z,
                start_pos.orientation,
            );
            relocate_unit_on_current_map(host, caster_guid, dest);
            if caster_guid == player_guid && caster_guid.is_player() {
                let seq = host
                    .core()
                    .mutate_canonical_player_like_cpp(|player| {
                        player.unit_mut().next_movement_counter_like_cpp()
                    })
                    .unwrap_or(0);
                host.send_packet(&MoveKnockBack {
                    mover_guid: caster_guid,
                    sequence_index: seq,
                    direction_x: vcos,
                    direction_y: vsin,
                    speeds: MoveKnockBackSpeeds {
                        horz_speed: speed_xy,
                        vert_speed: -speed_z,
                    },
                });
            }
            true
        }
        spell_effect_types::SPELL_EFFECT_JUMP
        | spell_effect_types::SPELL_EFFECT_JUMP_DEST
        | spell_effect_types::SPELL_EFFECT_JUMP_DEST_2 => {
            let dest = effect_target_data
                .dst_location
                .as_ref()
                .or(fallback_target_data.dst_location.as_ref())
                .map(|l| l.position)
                .or_else(|| {
                    if !target_guid.is_empty() && target_guid != caster_guid {
                        read_unit_pos_and_radius(host, target_guid).map(|(p, _)| p)
                    } else {
                        None
                    }
                });
            let Some(dest) = dest else {
                return false;
            };
            relocate_unit_on_current_map(host, caster_guid, dest);
            let dist = start_pos.distance(&dest);
            let speed_xy = (misc_value_1 as f32).max(15.0);
            let move_time_ms = ((dist / speed_xy) * 1000.0).round().clamp(200.0, 5_000.0) as u32;
            let pkt = MonsterMove {
                mover_guid: caster_guid,
                current_pos: start_pos,
                spline: MovementMonsterSpline {
                    id: next_spline_id(),
                    destination: dest,
                    movement: MovementSpline {
                        flags: SPLINE_FLAG_PARABOLIC_LIKE_CPP,
                        move_time: move_time_ms,
                        points: vec![dest],
                        jump_extra: Some(MonsterSplineJumpExtraData {
                            jump_gravity: MOVEMENT_GRAVITY_LIKE_CPP,
                            start_time: 0,
                            duration: move_time_ms,
                        }),
                        ..MovementSpline::default()
                    },
                    ..MovementMonsterSpline::default()
                },
            };
            host.send_packet(&pkt);
            host.broadcast_creature_packet_to_visible_set_like_cpp(caster_guid, pkt.to_bytes());
            true
        }
        _ => false,
    }
}

/// C++ `Spell::EffectSummonType` (`SPELL_EFFECT_SUMMON = 28`, `SpellEffects.cpp:3140-3220`):
/// spawns a canonical creature/totem/guardian on the caster's current map, records
/// `UnitDataValues::summon` on the caster, and refreshes visibility.
#[allow(clippy::too_many_arguments)]
pub(in crate::execution_session) async fn apply_summon_creature_effect_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    creature_entry: u32,
    caster_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) -> Option<ObjectGuid> {
    if creature_entry == 0 {
        return None;
    }

    let realm_id = host.core().realm_id as u16;
    let spawned_guid = {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        let (caster_pos, caster_level, caster_faction, caster_phase) = {
            let unit = if caster_guid.is_player() {
                map.get_typed_player(caster_guid).map(|p| p.unit())
            } else if caster_guid.is_creature_or_vehicle() {
                map.get_typed_creature(caster_guid).map(|c| c.unit())
            } else {
                None
            }?;
            (
                unit.world().position(),
                unit.data().level.max(1) as u8,
                unit.data().faction_template.max(0) as u32,
                unit.world().phase_shift().clone(),
            )
        };

        let spawn_pos = effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|l| l.position)
            .unwrap_or_else(|| {
                Position::new(
                    caster_pos.x + caster_pos.orientation.cos() * 2.0,
                    caster_pos.y + caster_pos.orientation.sin() * 2.0,
                    caster_pos.z,
                    caster_pos.orientation,
                )
            });

        let counter = NEXT_SUMMON_GUID_COUNTER.fetch_add(1, Ordering::Relaxed) as i64;
        let guid = ObjectGuid::create_world_object(
            HighGuid::Creature,
            0,
            realm_id,
            key.map_id as u16,
            key.instance_id,
            creature_entry,
            counter,
        );

        let mut creature = wow_entities::Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(creature_entry);
        let _ = creature
            .unit_mut()
            .world_mut()
            .set_map(key.map_id, key.instance_id);
        creature.unit_mut().world_mut().relocate(spawn_pos);
        *creature.unit_mut().world_mut().phase_shift_mut() = caster_phase;
        creature.unit_mut().set_level(caster_level);
        let max_hp = u64::from(caster_level).saturating_mul(100).max(100);
        creature.unit_mut().set_max_health(max_hp);
        creature.unit_mut().set_health(max_hp);
        creature.set_ai_identity_runtime(creature_entry, caster_faction, 0, 0);

        let record = MapObjectRecord::new_creature(creature).ok()?;
        map.add_map_object_record_to_map_like_cpp(record).ok()?;

        if caster_guid.is_player() {
            if let Some(player) = map.get_typed_player_mut(caster_guid) {
                player.unit_mut().set_minion_guid_like_cpp(Some(guid));
            }
        }
        Some(guid)
    }?;

    host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
        .await;
    Some(spawned_guid)
}
