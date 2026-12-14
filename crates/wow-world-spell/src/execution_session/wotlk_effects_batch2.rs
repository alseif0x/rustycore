// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.11 WotLK 3.4.3 direct spell effects (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_TELEPORT_UNITS_FACE_CASTER` (`43`, `SpellEffects.cpp:2274-2287`)
//! - `SPELL_EFFECT_UNTRAIN_TALENTS` (`73`, `SpellEffects.cpp:2263-2272`)
//! - `SPELL_EFFECT_SPIRIT_HEAL` (`117`, `SpellEffects.cpp:4605-4628`)
//! - `SPELL_EFFECT_PULL_TOWARDS` (`124`, `SpellEffects.cpp:4086-4114`)
//! - `SPELL_EFFECT_STEAL_BENEFICIAL_BUFF` (`126`, `SpellEffects.cpp:4652-4764`)
//! - `SPELL_EFFECT_UNLEARN_SPECIALIZATION` (`133`, `SpellEffects.cpp:1053-1067`)
//! - `SPELL_EFFECT_CLEAR_QUEST` (`139`, `SpellEffects.cpp:4026-4084`)
//! - `SPELL_EFFECT_PULL_TOWARDS_DEST` (`145`, `SpellEffects.cpp:4116-4150`)
//! - `SPELL_EFFECT_QUEST_FAIL` (`147`, `SpellEffects.cpp:4789-4798`)
//! - `SPELL_EFFECT_ALLOW_RENAME_PET` (`159`, `SpellEffects.cpp:5026-5036`)
//!
//! (`SPELL_EFFECT_FORCE_CAST` `140`, `FORCE_CAST_WITH_VALUE` `141`, and
//! `FORCE_CAST_2` `160` share the trigger-spell pipeline in `class_effects.rs`.)

use tracing::debug;
use wow_constants::PowerType;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{attributes, dispel_types, spell_effect_types};
use wow_entities::{AuraCastProvenanceLikeCpp, SpellCastMetadata};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::movement::{
    MonsterMove, MonsterSplineJumpExtraData, MoveUpdateTeleport, MovementInfo,
    MovementMonsterSpline, MovementSpline,
};
use wow_packet::packets::quest::{QuestGiverQuestFailed, QuestUpdateFailedTimer};
use wow_packet::packets::spell::{SpellDispellData, SpellDispellLogPkt, SpellTargetData};
use wow_packet::packets::talent::{RespecWipeConfirm, SPEC_RESET_TALENTS_LIKE_CPP};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;
use super::cast_state::publish_player_cast_frame_like_cpp;
use super::class_effects::{
    MOVEMENT_GRAVITY_LIKE_CPP, SPLINE_FLAG_PARABOLIC_LIKE_CPP, next_spline_id,
    read_unit_pos_and_radius, relocate_unit_on_current_map,
};

/// C++ `UNIT_PET_FLAG_CAN_BE_RENAMED` (`UnitDefines.h`).
const UNIT_PET_FLAG_CAN_BE_RENAMED_LIKE_CPP: u8 = 0x01;
/// C++ `QUEST_STATUS_INCOMPLETE` (`QuestDef.h`).
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
/// C++ `QUEST_STATUS_COMPLETE` (`QuestDef.h`).
const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
/// C++ `QUEST_STATUS_FAILED` (`QuestDef.h`).
const QUEST_STATUS_FAILED_LIKE_CPP: u8 = 5;
/// C++ `QUEST_STATE_FAIL` (`QuestDef.h`).
const QUEST_STATE_FAIL_LIKE_CPP: u32 = 0x0002;
/// C++ Spellsteal maximum stolen aura duration (`2 * MINUTE * IN_MILLISECONDS`, `SpellAuras.cpp`).
const MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP: u32 = 120_000;

/// Returns `true` when `effect_type` is dispatched by this Wave P2.11 module.
#[inline]
pub(super) const fn is_batch2_effect_like_cpp(effect_type: u32) -> bool {
    matches!(
        effect_type,
        spell_effect_types::SPELL_EFFECT_TELEPORT_UNITS_FACE_CASTER
            | spell_effect_types::SPELL_EFFECT_UNTRAIN_TALENTS
            | spell_effect_types::SPELL_EFFECT_SPIRIT_HEAL
            | spell_effect_types::SPELL_EFFECT_PULL_TOWARDS
            | spell_effect_types::SPELL_EFFECT_STEAL_BENEFICIAL_BUFF
            | spell_effect_types::SPELL_EFFECT_UNLEARN_SPECIALIZATION
            | spell_effect_types::SPELL_EFFECT_CLEAR_QUEST
            | spell_effect_types::SPELL_EFFECT_PULL_TOWARDS_DEST
            | spell_effect_types::SPELL_EFFECT_QUEST_FAIL
            | spell_effect_types::SPELL_EFFECT_ALLOW_RENAME_PET
    )
}

/// C++ `Position::GetAbsoluteAngle(Position const*)` (`Position.cpp`), normalized to `[0, 2*PI)`.
pub(crate) fn face_caster_orientation_like_cpp(dest: Position, caster: Position) -> f32 {
    let dx = caster.x - dest.x;
    let dy = caster.y - dest.y;
    let mut angle = dy.atan2(dx);
    if angle < 0.0 {
        angle += std::f32::consts::TAU;
    }
    angle
}

/// C++ `Spell::EffectPullTowards*` vertical jump speed formula
/// (`SpellEffects.cpp:4105, 4141`):
/// `speedZ = (2 * speedXY^2 * distZ + gravity * distXY^2) / (2 * speedXY * distXY)`.
pub(crate) fn calculate_pull_speed_z_like_cpp(
    dist_3d: f32,
    dist_z: f32,
    speed_xy: f32,
) -> Option<f32> {
    if dist_3d < 0.001 || speed_xy <= 0.0 {
        return None;
    }
    let speed_z = (2.0 * speed_xy * speed_xy * dist_z
        + MOVEMENT_GRAVITY_LIKE_CPP * dist_3d * dist_3d)
        / (2.0 * speed_xy * dist_3d);
    speed_z.is_finite().then_some(speed_z)
}

/// C++ Spellsteal caps stolen buff duration to at most 2 minutes (`120_000` ms).
pub(crate) fn cap_stolen_aura_duration_ms_like_cpp(raw_duration_ms: u32) -> u32 {
    if raw_duration_ms == 0 {
        MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP
    } else {
        raw_duration_ms.min(MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP)
    }
}

/// Compact dispatcher for all 10 Wave P2.11 direct spell effects.
#[allow(clippy::too_many_arguments)]
pub(super) async fn dispatch_batch2_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    misc_value_1: i32,
    trigger_spell: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
    difficulty_id: u8,
) -> Result<(), &'static str> {
    match effect_type {
        spell_effect_types::SPELL_EFFECT_TELEPORT_UNITS_FACE_CASTER => {
            apply_teleport_units_face_caster_like_cpp(
                host,
                caster_guid,
                target_guid,
                player_guid,
                effect_target_data,
                fallback_target_data,
            );
        }
        spell_effect_types::SPELL_EFFECT_UNTRAIN_TALENTS => {
            apply_untrain_talents_effect_like_cpp(host, caster_guid, target_guid, player_guid);
        }
        spell_effect_types::SPELL_EFFECT_SPIRIT_HEAL => {
            apply_spirit_heal_effect_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                target_guid,
                player_guid,
            )
            .await?;
        }
        spell_effect_types::SPELL_EFFECT_PULL_TOWARDS
        | spell_effect_types::SPELL_EFFECT_PULL_TOWARDS_DEST => {
            apply_pull_towards_effect_like_cpp(
                host,
                effect_type,
                misc_value_1,
                caster_guid,
                target_guid,
                effect_target_data,
                fallback_target_data,
            );
        }
        spell_effect_types::SPELL_EFFECT_STEAL_BENEFICIAL_BUFF => {
            apply_steal_beneficial_buff_effect_like_cpp(
                host,
                spell_id,
                caster_guid,
                target_guid,
                player_guid,
                misc_value_1,
                base_points,
                difficulty_id,
            );
        }
        spell_effect_types::SPELL_EFFECT_UNLEARN_SPECIALIZATION => {
            if target_guid == player_guid && trigger_spell > 0 {
                crate::remove_known_spell_like_cpp(host, trigger_spell);
            }
        }
        spell_effect_types::SPELL_EFFECT_CLEAR_QUEST => {
            apply_clear_quest_effect_like_cpp(host, misc_value_1, target_guid, player_guid);
        }
        spell_effect_types::SPELL_EFFECT_QUEST_FAIL => {
            apply_quest_fail_effect_like_cpp(host, misc_value_1, target_guid, player_guid);
        }
        spell_effect_types::SPELL_EFFECT_ALLOW_RENAME_PET => {
            apply_allow_rename_pet_effect_like_cpp(host, target_guid);
        }
        _ => {}
    }
    Ok(())
}

/// `SPELL_EFFECT_TELEPORT_UNITS_FACE_CASTER` (`43`, `SpellEffects.cpp:2274-2287`).
fn apply_teleport_units_face_caster_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) {
    if target_guid.is_empty() {
        return;
    }
    let Some(dst_loc) = effect_target_data
        .dst_location
        .as_ref()
        .or(fallback_target_data.dst_location.as_ref())
    else {
        return;
    };
    let caster_pos = read_unit_pos_and_radius(host, caster_guid)
        .map(|(p, _)| p)
        .unwrap_or(dst_loc.position);
    let orientation = face_caster_orientation_like_cpp(dst_loc.position, caster_pos);
    let dest = Position::new(
        dst_loc.position.x,
        dst_loc.position.y,
        dst_loc.position.z,
        orientation,
    );
    if !relocate_unit_on_current_map(host, target_guid, dest) {
        return;
    }
    if target_guid == player_guid && target_guid.is_player() {
        host.send_packet(&MoveUpdateTeleport {
            status: MovementInfo {
                guid: target_guid,
                position: dest,
                ..MovementInfo::default()
            },
        });
    }
}

/// `SPELL_EFFECT_UNTRAIN_TALENTS` (`73`, `SpellEffects.cpp:2263-2272`).
fn apply_untrain_talents_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    if target_guid != player_guid || caster_guid.is_player() {
        return;
    }
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let cost = host
        .hub_ref()
        .represented_next_reset_talents_cost_like_cpp(now_secs)
        .unwrap_or(0);
    host.send_packet(&RespecWipeConfirm {
        respec_type: SPEC_RESET_TALENTS_LIKE_CPP as i8,
        cost,
        respec_master: caster_guid,
    });
}

/// `SPELL_EFFECT_SPIRIT_HEAL` (`117`, `SpellEffects.cpp:4605-4628`).
async fn apply_spirit_heal_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) -> Result<(), &'static str> {
    if target_guid != player_guid || !target_guid.is_player() {
        return Ok(());
    }
    let Some((in_world, is_alive, max_hp, max_mana)) = host.core().with_owned_player_like_cpp(|p| {
        (p.guid() == player_guid).then(|| {
            (
                p.unit().world().object().is_in_world(),
                p.unit().is_alive(),
                p.unit().data().max_health,
                p.get_max_power(PowerType::Mana).max(0) as u32,
            )
        })
    }) .flatten() else {
        return Ok(());
    };
    if !in_world || is_alive {
        return Ok(());
    }
    let health = u32::try_from(max_hp).unwrap_or(u32::MAX);
    host.self_resurrect_player_like_cpp(item_guid_generator, creature_spawn_catalogs, health, max_mana)
        .await
}

/// `SPELL_EFFECT_PULL_TOWARDS` (`124`, `SpellEffects.cpp:4086-4114`) and
/// `SPELL_EFFECT_PULL_TOWARDS_DEST` (`145`, `SpellEffects.cpp:4116-4150`).
fn apply_pull_towards_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    effect_type: u32,
    misc_value_1: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) {
    if target_guid.is_empty() {
        return;
    }
    let Some((start_pos, _)) = read_unit_pos_and_radius(host, target_guid) else {
        return;
    };
    let dest = if effect_type == spell_effect_types::SPELL_EFFECT_PULL_TOWARDS_DEST {
        let Some(dst) = effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
        else {
            return;
        };
        dst.position
    } else {
        let Some((caster_pos, caster_radius)) = read_unit_pos_and_radius(host, caster_guid) else {
            return;
        };
        let dx = start_pos.x - caster_pos.x;
        let dy = start_pos.y - caster_pos.y;
        let dist_2d = dx.hypot(dy);
        let reach = caster_radius.max(1.5);
        if dist_2d > reach {
            let scale = reach / dist_2d;
            Position::new(
                caster_pos.x + dx * scale,
                caster_pos.y + dy * scale,
                caster_pos.z,
                start_pos.orientation,
            )
        } else {
            Position::new(caster_pos.x, caster_pos.y, caster_pos.z, start_pos.orientation)
        }
    };

    let dist_3d = start_pos.distance(&dest);
    let speed_xy = if misc_value_1 != 0 {
        (misc_value_1 as f32 / 10.0).abs().max(1.0)
    } else {
        30.0
    };
    let dist_z = dest.z - start_pos.z;
    let Some(_speed_z) = calculate_pull_speed_z_like_cpp(dist_3d, dist_z, speed_xy) else {
        return;
    };
    if !relocate_unit_on_current_map(host, target_guid, dest) {
        return;
    }
    let move_time_ms = ((dist_3d / speed_xy) * 1000.0).round().clamp(150.0, 5_000.0) as u32;
    let pkt = MonsterMove {
        mover_guid: target_guid,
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
    host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, pkt.to_bytes());
}

/// `SPELL_EFFECT_STEAL_BENEFICIAL_BUFF` (`126`, `SpellEffects.cpp:4652-4764`).
#[allow(clippy::too_many_arguments)]
fn apply_steal_beneficial_buff_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    steal_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    dispel_type_raw: i32,
    max_count: i32,
    difficulty_id: u8,
) {
    if target_guid.is_empty() || target_guid == caster_guid || !target_guid.is_creature() {
        return;
    }
    let Ok(dispel_type) = u32::try_from(dispel_type_raw) else {
        return;
    };
    let dispel_mask = dispel_types::dispel_mask_for_type_like_cpp(dispel_type);
    if dispel_mask == 0 {
        return;
    }
    let count_limit = usize::try_from(max_count.max(1)).unwrap_or(1);
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let tracked_for_target: Vec<wow_world_entities::RepresentedCreatureAuraLikeCpp> = host
        .split_world_entities_ref()
        .0
        .active_represented_creature_auras_like_cpp()
        .into_iter()
        .filter(|a| a.target_guid == target_guid)
        .collect();

    let mut stolen_entries: Vec<SpellDispellData> = Vec::new();
    let mut stolen_spells: Vec<(i32, u32, u32)> = Vec::new();
    let mut removed_slots: Vec<u8> = Vec::new();

    for tracked in tracked_for_target {
        if stolen_entries.len() >= count_limit {
            break;
        }
        if spell_store.is_passive_like_cpp(tracked.spell_id) {
            continue;
        }
        let Some(info) = spell_store.get(tracked.spell_id) else {
            continue;
        };
        let cannot_be_stolen = spell_store
            .misc_attributes_for_difficulty_like_cpp(
                tracked.spell_id,
                difficulty_id,
                difficulty_store.as_deref(),
            )
            .is_some_and(|attrs| (attrs[4] & attributes::SPELL_ATTR4_CANNOT_BE_STOLEN) != 0);
        if !wow_data::represented_spell_is_positive_like_cpp(info) || cannot_be_stolen {
            continue;
        }
        let aura_dispel = spell_store.dispel_type_for_difficulty_like_cpp(
            tracked.spell_id,
            difficulty_id,
            difficulty_store.as_deref(),
        );
        if aura_dispel == 0 || (dispel_mask & (1u32 << aura_dispel)) == 0 {
            continue;
        }
        let removed = host
            .core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                let auras = &mut creature.unit_mut().subsystems_mut().auras;
                if auras.is_immuned_to_dispel_type_like_cpp(aura_dispel) {
                    return false;
                }
                let spell_u32 = u32::try_from(tracked.spell_id).unwrap_or(0);
                let mut did_remove = false;
                for effect_index in 0..u32::BITS {
                    let bit = 1u32 << effect_index;
                    if tracked.effect_mask & bit == 0 {
                        continue;
                    }
                    let applied = wow_entities::AppliedAuraRef::new(
                        spell_u32,
                        tracked.caster_guid,
                        tracked.slot,
                        bit,
                    );
                    did_remove |= auras.unapply_aura(applied, 0);
                }
                let _ = auras.clear_visible(tracked.slot);
                did_remove
            })
            .unwrap_or(false);
        if removed {
            host.split_world_entities_mut()
                .0
                .remove_represented_creature_aura_slot_like_cpp(target_guid, tracked.slot);
            removed_slots.push(tracked.slot);
            stolen_entries.push(SpellDispellData {
                spell_id: tracked.spell_id,
                harmful: false,
                rolled: None,
                needed: None,
            });
            let elapsed_ms =
                u32::try_from(tracked.applied_at.elapsed().as_millis()).unwrap_or(u32::MAX);
            let remaining_ms = tracked.duration_ms.saturating_sub(elapsed_ms);
            let duration_ms = cap_stolen_aura_duration_ms_like_cpp(remaining_ms);
            stolen_spells.push((tracked.spell_id, tracked.effect_mask.max(1), duration_ms));
        }
    }

    for slot in removed_slots {
        let aura_pkt = AuraUpdate {
            unit_guid: target_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: None,
            }],
        };
        host.send_packet(&aura_pkt);
        host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, aura_pkt.to_bytes());
    }

    if stolen_entries.is_empty() {
        return;
    }

    if caster_guid == player_guid {
        for (stolen_spell_id, effect_mask, duration_ms) in stolen_spells {
            let _ = host.apply_aura_with_effect_mask_and_provenance_like_cpp(
                stolen_spell_id,
                caster_guid,
                duration_ms,
                0x13, // Positive + Cancelable + Duration
                effect_mask,
                AuraCastProvenanceLikeCpp::default(),
                true,
            );
        }
    }

    let pkt = SpellDispellLogPkt {
        is_steal: true,
        is_break: false,
        target_guid,
        caster_guid,
        dispelled_by_spell_id: steal_spell_id,
        data: stolen_entries,
    };
    let revision = host.core().player_handle_like_cpp.and_then(|handle| {
        let manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
        manager
            .player_active_residence_revision_like_cpp(handle)
            .map(|(_, rev)| rev)
    });
    let meta = SpellCastMetadata {
        prepared_residence_revision: revision,
        ..Default::default()
    };
    publish_player_cast_frame_like_cpp(host, meta, pkt.to_bytes());
}

/// `SPELL_EFFECT_CLEAR_QUEST` (`139`, `SpellEffects.cpp:4026-4084`).
fn apply_clear_quest_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    quest_id_raw: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(quest_id) = u32::try_from(quest_id_raw) else {
        return;
    };
    if target_guid != player_guid || quest_id == 0 {
        return;
    }
    let cleared = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            let had_status = player
                .gameplay_state_mut()
                .quests
                .remove_status_like_cpp(quest_id)
                .is_some();
            let was_rewarded = player
                .gameplay_state()
                .quests
                .rewarded_quest_ids_like_cpp()
                .contains(&quest_id);
            if was_rewarded {
                player
                    .gameplay_state_mut()
                    .quests
                    .set_rewarded_like_cpp(quest_id, false);
                player
                    .gameplay_state_mut()
                    .quests
                    .set_rewarded_row_like_cpp(quest_id, false);
            }
            player
                .gameplay_state_mut()
                .quests
                .set_daily_like_cpp(quest_id, false);
            player
                .gameplay_state_mut()
                .quests
                .set_weekly_like_cpp(quest_id, false);
            player
                .gameplay_state_mut()
                .quests
                .set_monthly_like_cpp(quest_id, false);
            if let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
                let _ = player.set_quest_slot_like_cpp(slot, 0);
            }
            had_status || was_rewarded
        })
        .unwrap_or(false);
    debug!(
        account = host.core().account_id,
        quest_id,
        cleared,
        "EffectQuestClear processed"
    );
}

/// `SPELL_EFFECT_QUEST_FAIL` (`147`, `SpellEffects.cpp:4789-4798`, `Player::FailQuest`).
fn apply_quest_fail_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    quest_id_raw: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(quest_id) = u32::try_from(quest_id_raw) else {
        return;
    };
    if target_guid != player_guid || quest_id == 0 {
        return;
    }
    let quest_template = host
        .hub_ref()
        .catalogs
        .quests
        .store
        .as_ref()
        .and_then(|store| store.get(quest_id))
        .cloned();
    let has_limit_time = quest_template
        .as_ref()
        .is_some_and(|q| q.limit_time_secs > 0);
    let has_objectives = quest_template
        .as_ref()
        .is_some_and(|q| !q.objectives.is_empty());

    let failed = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            let can_fail = player
                .gameplay_state()
                .quests
                .status_like_cpp(quest_id)
                .is_some_and(|status| {
                    status.status == QUEST_STATUS_INCOMPLETE_LIKE_CPP
                        || (status.status == QUEST_STATUS_COMPLETE_LIKE_CPP
                            && has_limit_time
                            && !has_objectives)
                });
            if !can_fail {
                return false;
            }
            if let Some(record) = player
                .gameplay_state_mut()
                .quests
                .status_mut_like_cpp(quest_id)
            {
                record.status = QUEST_STATUS_FAILED_LIKE_CPP;
                if has_limit_time {
                    record.end_time_secs = 0;
                }
            }
            if let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
                let _ = player.set_quest_slot_state_like_cpp(slot, QUEST_STATE_FAIL_LIKE_CPP);
            }
            true
        })
        .unwrap_or(false);

    if failed {
        if has_limit_time {
            host.send_packet(&QuestUpdateFailedTimer { quest_id });
        } else {
            host.send_packet(&QuestGiverQuestFailed {
                quest_id,
                reason: 0,
            });
        }
    }
}

/// `SPELL_EFFECT_ALLOW_RENAME_PET` (`159`, `SpellEffects.cpp:5026-5036`).
fn apply_allow_rename_pet_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
) {
    if !target_guid.is_pet() && !target_guid.is_creature() {
        return;
    }
    host.core_mut()
        .mutate_world_creature(target_guid, |creature| {
            let flags = creature.unit().pet_flags_like_cpp();
            creature
                .unit_mut()
                .replace_all_pet_flags_like_cpp(flags | UNIT_PET_FLAG_CAN_BE_RENAMED_LIKE_CPP);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_caster_orientation_normalizes_to_cpp_two_pi_range() {
        let dest = Position::new(0.0, 0.0, 0.0, 0.0);
        let east = face_caster_orientation_like_cpp(dest, Position::new(10.0, 0.0, 0.0, 0.0));
        let north = face_caster_orientation_like_cpp(dest, Position::new(0.0, 10.0, 0.0, 0.0));
        let south = face_caster_orientation_like_cpp(dest, Position::new(0.0, -10.0, 0.0, 0.0));
        assert!((east - 0.0).abs() < 1e-5);
        assert!((north - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((south - (3.0 * std::f32::consts::FRAC_PI_2)).abs() < 1e-5);
    }

    #[test]
    fn calculate_pull_speed_z_matches_cpp_formula() {
        assert_eq!(calculate_pull_speed_z_like_cpp(0.0001, 0.0, 30.0), None);
        let flat = calculate_pull_speed_z_like_cpp(30.0, 0.0, 30.0).unwrap();
        assert!((flat - (MOVEMENT_GRAVITY_LIKE_CPP * 0.5)).abs() < 1e-4);
        let uphill = calculate_pull_speed_z_like_cpp(30.0, 10.0, 30.0).unwrap();
        assert!(uphill > flat);
    }

    #[test]
    fn cap_stolen_aura_duration_enforces_two_minute_cpp_limit() {
        assert_eq!(cap_stolen_aura_duration_ms_like_cpp(0), 120_000);
        assert_eq!(cap_stolen_aura_duration_ms_like_cpp(45_000), 45_000);
        assert_eq!(cap_stolen_aura_duration_ms_like_cpp(1_800_000), 120_000);
    }
}
