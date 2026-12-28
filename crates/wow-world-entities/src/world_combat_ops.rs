// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Spell/combat/summon handlers (`SpellHandler.cpp:447-569` &
//! `MovementHandler.cpp:568-574`, `Player.cpp:24503-24577`, Wave P2.159 / #48):
//! - `CMSG_KEYBOUND_OVERRIDE` (`0x3223`)
//! - `CMSG_SUMMON_RESPONSE` (`0x366C`)
//! - `CMSG_GET_MIRROR_IMAGE_DATA` (`0x3297`)
//! - `CMSG_MISSILE_TRAJECTORY_COLLISION` (`0x318D`)
//! - `CMSG_UPDATE_MISSILE_TRAJECTORY` (`0x3A43`)

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use tracing::{debug, warn};
use wow_constants::SpellAuraInterruptFlags;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::spell::aura_types::{SPELL_AURA_CLONE_CASTER, SPELL_AURA_KEYBOUND_OVERRIDE};
use wow_data::spell::spell_effect_types;
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraSubsystem, INVENTORY_SLOT_BAG_0,
    RepresentedAuraEffectAmountLikeCpp,
};
use wow_packet::packets::character::ChrCustomizationChoice;
use wow_packet::packets::combat::SpellHealLog;
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::{SpellCastVisual, SpellGoPkt, SpellStartPkt, SpellTargetData};
use wow_packet::packets::world_services::{
    GetMirrorImageData, KeyboundOverride, MirrorImageComponentedData, MirrorImageCreatureData,
    MissileTrajectoryCollision, NotifyMissileTrajectoryCollision, SummonResponse,
    UpdateMissileTrajectory,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::combat_handlers::CombatHandlerCxLikeCpp;
use crate::{PlayerMovementHostLikeCpp, PlayerTeleportHostLikeCpp};

static NEXT_KEYBOUND_CAST_GUID_COUNTER: AtomicI64 = AtomicI64::new(900_000);

const CAST_FLAG_HAS_TRAJECTORY_LIKE_CPP: u32 = 0x0000_0002;
const CAST_FLAG_PENDING_LIKE_CPP: u32 = 0x0000_0001;
const AFLAG_NOCASTER_LIKE_CPP: u32 = 0x0000_0001;
const AFLAG_DURATION_LIKE_CPP: u32 = 0x0000_0004;
const AFLAG_SCALABLE_LIKE_CPP: u32 = 0x0000_0008;
const AFLAG_POSITIVE_LIKE_CPP: u32 = 0x0000_0100;

/// C++ `SpellHandler.cpp:481-494` exact 11 visible equipment slot order for
/// `SMSG_MIRROR_IMAGE_COMPONENTED_DATA`.
const MIRROR_IMAGE_ITEM_SLOTS_LIKE_CPP: [u8; 11] = [
    0,  // EQUIPMENT_SLOT_HEAD
    2,  // EQUIPMENT_SLOT_SHOULDERS
    3,  // EQUIPMENT_SLOT_BODY (Shirt)
    4,  // EQUIPMENT_SLOT_CHEST
    5,  // EQUIPMENT_SLOT_WAIST
    6,  // EQUIPMENT_SLOT_LEGS
    7,  // EQUIPMENT_SLOT_FEET
    8,  // EQUIPMENT_SLOT_WRISTS
    9,  // EQUIPMENT_SLOT_HANDS
    18, // EQUIPMENT_SLOT_TABARD
    14, // EQUIPMENT_SLOT_BACK
];

enum MirrorImageResponseLikeCpp {
    Componented(MirrorImageComponentedData),
    Creature(MirrorImageCreatureData),
}

#[allow(clippy::too_many_arguments)]
fn apply_self_aura_like_cpp(
    auras: &mut AuraSubsystem,
    caster_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    cast_level: u16,
    duration_ms: i32,
    aura_effects: &[(u32, i32, i32, i32)],
    cast_id: ObjectGuid,
) -> Option<AuraInfoLikeCpp> {
    if aura_effects.is_empty() {
        return None;
    }
    let existing_slot = auras
        .runtime_applications_like_cpp()
        .iter()
        .find(|(_, app)| app.spell_id == spell_id && app.caster_guid == caster_guid)
        .map(|(&slot, _)| slot);
    let slot = match existing_slot {
        Some(s) => s,
        None => (0u8..=254).find(|s| !auras.runtime_applications_like_cpp().contains_key(s))?,
    };
    let mut effect_mask = 0u32;
    let mut represented_effect_amounts = Vec::with_capacity(aura_effects.len());
    let mut points = Vec::with_capacity(aura_effects.len());
    let mut has_nonzero_points = false;
    for &(eff_idx, _, base_points, _) in aura_effects {
        if eff_idx < 32 {
            effect_mask |= 1u32 << eff_idx;
            represented_effect_amounts.push(RepresentedAuraEffectAmountLikeCpp {
                effect_index: eff_idx as u8,
                amount: base_points,
            });
            if base_points != 0 {
                has_nonzero_points = true;
            }
            points.push(base_points as f32);
        }
    }
    let mut flags = AFLAG_POSITIVE_LIKE_CPP | AFLAG_NOCASTER_LIKE_CPP;
    if duration_ms >= 0 {
        flags |= AFLAG_DURATION_LIKE_CPP;
    }
    if has_nonzero_points {
        flags |= AFLAG_SCALABLE_LIKE_CPP;
    }
    let (first_amount, first_misc) = aura_effects
        .first()
        .map_or((0, None), |&(_, _, amt, misc)| (amt, Some(misc)));
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id,
        difficulty_id,
        caster_guid,
        slot,
        duration_total: duration_ms,
        duration_remaining: duration_ms,
        stack_count: 1,
        aura_flags: flags,
        effect_mask,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: first_amount,
        represented_effect_amounts,
        represented_misc_value: first_misc,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });
    for &(eff_idx, aura_type, base_points, misc1) in aura_effects {
        if eff_idx < 32 {
            let applied_ref =
                AppliedAuraRef::new(spell_id as u32, caster_guid, slot, 1u32 << eff_idx);
            auras.register_applied_aura_effect_like_cpp(applied_ref, aura_type, base_points, misc1);
        }
    }
    Some(AuraInfoLikeCpp {
        slot,
        aura_data: Some(AuraDataInfoLikeCpp {
            cast_id,
            spell_id,
            spell_visual_id: 0,
            flags: flags as u16,
            active_flags: effect_mask,
            caster_guid,
            cast_level,
            applications: 1,
            duration_ms: (duration_ms >= 0).then_some(duration_ms),
            remaining_ms: (duration_ms >= 0).then_some(duration_ms),
            points: if has_nonzero_points {
                points
            } else {
                Vec::new()
            },
        }),
    })
}

/// `CMSG_SUMMON_RESPONSE` (`0x366C`, `MovementHandler.cpp:568-574`,
/// `Player::SummonIfPossible` `Player.cpp:24534-24577`).
pub async fn handle_summon_response_host_like_cpp<
    H: PlayerTeleportHostLikeCpp + PlayerMovementHostLikeCpp,
>(
    host: &mut H,
    mut pkt: WorldPacket,
) {
    let req = match SummonResponse::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!("SummonResponse parse failed: {error}");
            return;
        }
    };
    let alive = host
        .hub_ref()
        .resolved_player_is_alive_like_cpp()
        .unwrap_or(false);
    let in_combat = host
        .hub_ref()
        .resolved_in_combat_like_cpp()
        .unwrap_or(false);
    if !alive || in_combat {
        debug!(
            account = host.core().account_id,
            "SummonResponse rejected: player dead or in combat"
        );
        return;
    }

    let now_secs = wow_world_core::session::connection_identity::unix_now() as i64;
    // C++ `UNIT_FLAG_DISABLE_MOVE (0x4) | UNIT_FLAG_TAXI_FLIGHT (0x100000)`.
    const TAXI_UNIT_FLAGS_LIKE_CPP: u32 = 0x0010_0004;
    let accepted_dest = host.core().mutate_canonical_player_like_cpp(|player| {
        let pending = player.gameplay_state_mut().pending_summon.take()?;
        if !req.accept {
            return None;
        }
        if pending.expire_unix_secs < now_secs {
            return None;
        }
        if player.gameplay_state().taxi.is_in_flight_like_cpp()
            || !player
                .gameplay_state()
                .taxi
                .destinations_like_cpp()
                .is_empty()
        {
            player.cleanup_after_taxi_flight_like_cpp(TAXI_UNIT_FLAGS_LIKE_CPP);
        }
        Some(pending)
    });

    let Some(Some(pending)) = accepted_dest else {
        return;
    };

    let _ =
        host.remove_auras_with_interrupt_flags_like_cpp(SpellAuraInterruptFlags::SUMMON.bits(), 0);
    let _ =
        crate::teleport_to_with_options_checked(host, pending.map_id, pending.position, 0).await;
}

/// `CMSG_UPDATE_MISSILE_TRAJECTORY` (`0x3A43`, `SpellHandler.cpp:542-556`).
pub async fn handle_update_missile_trajectory_host_like_cpp<H: PlayerMovementHostLikeCpp>(
    host: &mut H,
    mut pkt: WorldPacket,
) {
    let req = match UpdateMissileTrajectory::read(&mut pkt) {
        Ok(req) => req,
        Err(error) => {
            warn!("UpdateMissileTrajectory parse failed: {error}");
            return;
        }
    };
    if req.guid.is_empty() || req.spell_id <= 0 {
        return;
    }
    let Some(player_guid) = host.core().player_guid() else {
        return;
    };

    let updated = {
        let Some(manager_arc) = host.core().canonical_map_manager.as_ref() else {
            return;
        };
        let Ok(mut map_guard) = manager_arc.lock() else {
            return;
        };
        let mut applied = false;
        map_guard.do_for_all_maps_mut(|managed| {
            if applied {
                return;
            }
            let authorized = if req.guid == player_guid {
                true
            } else {
                managed
                    .map()
                    .get_typed_player(player_guid)
                    .is_some_and(|p| {
                        let ctrl = &p.unit().subsystems().control;
                        ctrl.pet_guid() == req.guid || ctrl.charmed_guid == Some(req.guid)
                    })
            };
            if !authorized {
                return;
            }
            let mutate_cast = |exec: &mut wow_entities::CastExecutionStateLikeCpp| -> bool {
                let Some(active) = exec.active.as_mut() else {
                    return false;
                };
                if active.spell_id != req.spell_id || active.cast_id != req.cast_id {
                    return false;
                }
                let (Some(src), Some(dst)) = (
                    active.target_data.src_location.as_mut(),
                    active.target_data.dst_location.as_mut(),
                ) else {
                    return false;
                };
                src.position.x = req.fire_pos[0];
                src.position.y = req.fire_pos[1];
                src.position.z = req.fire_pos[2];
                dst.position.x = req.impact_pos[0];
                dst.position.y = req.impact_pos[1];
                dst.position.z = req.impact_pos[2];
                active.metadata.request_trajectory_pitch_like_cpp = req.pitch;
                active.metadata.request_trajectory_speed_like_cpp = req.speed;
                true
            };
            if req.guid.is_player() {
                if let Some(p) = managed.map_mut().get_typed_player_mut(req.guid) {
                    applied = mutate_cast(&mut p.unit_mut().subsystems_mut().spells.execution);
                }
            } else if req.guid.is_pet() {
                if let Some(pet) = managed.map_mut().get_typed_pet_mut(req.guid) {
                    applied = mutate_cast(
                        &mut pet
                            .creature_mut()
                            .unit_mut()
                            .subsystems_mut()
                            .spells
                            .execution,
                    );
                }
            } else if req.guid.is_creature_or_vehicle() {
                let _ = managed.map_mut().with_creature_mut_like_cpp(req.guid, |c| {
                    applied = mutate_cast(&mut c.unit_mut().subsystems_mut().spells.execution);
                });
            }
        });
        applied
    };

    if !updated {
        return;
    }

    // C++ `SpellHandler.cpp:554-555`: if trailing `MovementInfo` status is present,
    // apply `CMSG_MOVE_STOP` position/movement state update on the canonical player.
    if let Some(status) = req.status
        && status.position.is_valid_map_coord_like_cpp()
    {
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            player.unit_mut().world_mut().relocate(status.position);
            player.unit_mut().set_movement_flags_like_cpp(status.flags);
        });
        host.sync_player_registry_state_like_cpp();
    }
}

impl<'a> CombatHandlerCxLikeCpp<'a> {
    /// `CMSG_KEYBOUND_OVERRIDE` (`0x3223`, `SpellHandler.cpp:558-569`).
    pub async fn handle_keybound_override(&mut self, mut pkt: WorldPacket) {
        let req = match KeyboundOverride::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("KeyboundOverride parse failed: {error}");
                return;
            }
        };
        let shared = self.hub.shared();
        let Some(player_guid) = shared.core.player_guid() else {
            return;
        };
        let override_id = u32::from(req.override_id);
        let spell_id = shared
            .catalogs
            .spell_catalogs
            .spell_keybound_override_store
            .as_deref()
            .and_then(|s| s.get(override_id))
            .map(|entry| entry.data)
            .or_else(|| {
                shared
                    .catalogs
                    .spell_store()
                    .and_then(|s| s.keybound_override_spell_id_like_cpp(override_id))
            });
        let Some(spell_id) = spell_id.filter(|&id| id > 0) else {
            return;
        };
        let Some(spell_store) = shared.catalogs.spell_store() else {
            return;
        };
        let Some(spell_info) = spell_store.get(spell_id) else {
            return;
        };
        let difficulty_store = shared.catalogs.difficulty_store().map(AsRef::as_ref);
        let spell_duration_store = shared
            .catalogs
            .spell_catalogs
            .spell_duration_store
            .as_deref();
        let map_id = shared.core.player_map_id_like_cpp();
        let now_ms = wow_world_core::session::unix_now_ms_like_cpp();

        let cast_result = shared.core.mutate_canonical_player_like_cpp(|player| {
            if !player
                .unit()
                .subsystems()
                .auras
                .has_aura_type_with_misc_value_like_cpp(
                    SPELL_AURA_KEYBOUND_OVERRIDE,
                    i32::from(req.override_id),
                )
            {
                return None;
            }
            if !player.unit().is_alive() {
                return None;
            }
            let counter = NEXT_KEYBOUND_CAST_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
            let cast_id = ObjectGuid::create_world_object(
                HighGuid::Cast,
                0,
                player_guid.realm_id(),
                map_id,
                0,
                spell_id as u32,
                counter,
            );
            let mut heal_amt = 0u32;
            let mut aura_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
            for eff in spell_info.effects() {
                match eff.effect {
                    spell_effect_types::SPELL_EFFECT_HEAL
                    | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                        if let Ok(h) = u32::try_from(eff.effect_base_points) {
                            heal_amt = heal_amt.saturating_add(h);
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA => {
                        aura_effects.push((
                            eff.effect_index,
                            eff.effect_aura,
                            eff.effect_base_points,
                            eff.effect_misc_value_1,
                        ));
                    }
                    _ => {}
                }
            }
            let mut heal_applied = 0u32;
            if heal_amt > 0 {
                let cur = player.unit().data().health;
                let max_hp = player.unit().data().max_health;
                let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
            }
            let duration_ms = if aura_effects.is_empty() {
                -1
            } else {
                spell_store
                    .duration_index_for_difficulty_like_cpp(spell_id, 0, difficulty_store)
                    .filter(|&idx| idx != 0)
                    .and_then(|idx| spell_duration_store.and_then(|ds| ds.get(u32::from(idx))))
                    .map_or(-1, |entry| entry.duration)
            };
            let level = u16::from(player.unit().data().level.max(1) as u8);
            let applied_aura = apply_self_aura_like_cpp(
                &mut player.unit_mut().subsystems_mut().auras,
                player_guid,
                spell_id,
                0,
                level,
                duration_ms,
                &aura_effects,
                cast_id,
            );
            if spell_info.recovery_time_ms > 0 {
                let _ = player
                    .unit_mut()
                    .subsystems_mut()
                    .spells
                    .history
                    .start_cooldown(
                        now_ms,
                        spell_id as u32,
                        0,
                        u64::from(spell_info.recovery_time_ms),
                        0,
                        0,
                        false,
                    );
            }
            Some((
                cast_id,
                spell_info.cast_time_ms,
                heal_amt,
                heal_amt.saturating_sub(heal_applied),
                applied_aura,
            ))
        });

        let Some(Some((cast_id, cast_time_ms, heal_raw, heal_overheal, applied_aura))) =
            cast_result
        else {
            return;
        };

        let core = self.hub.shared().core;
        let visual = SpellCastVisual {
            spell_visual_id: 0,
            script_visual_id: 0,
        };
        let target = SpellTargetData {
            flags: 0x2,
            unit: player_guid,
            item: ObjectGuid::EMPTY,
            ..Default::default()
        };
        core.send_packet(&SpellStartPkt {
            cast_data: Default::default(),
            caster: player_guid,
            cast_id,
            original_cast_id: ObjectGuid::EMPTY,
            spell_id,
            visual: visual.clone(),
            cast_flags: CAST_FLAG_PENDING_LIKE_CPP | CAST_FLAG_HAS_TRAJECTORY_LIKE_CPP,
            cast_flags_ex: 0,
            cast_time_ms,
            target: target.clone(),
        });
        core.send_packet(&SpellGoPkt {
            cast_data: Default::default(),
            caster: player_guid,
            cast_id,
            original_cast_id: ObjectGuid::EMPTY,
            spell_id,
            visual,
            cast_flags: CAST_FLAG_HAS_TRAJECTORY_LIKE_CPP,
            cast_flags_ex: 0,
            cast_time_ms: 0,
            target,
            hit_targets: vec![player_guid],
            miss_targets: Vec::new(),
        });
        if heal_raw > 0 {
            core.send_packet(&SpellHealLog {
                target: player_guid,
                caster: player_guid,
                spell_id,
                health: heal_raw.min(i32::MAX as u32) as i32,
                original_heal: heal_raw.min(i32::MAX as u32) as i32,
                over_heal: heal_overheal.min(i32::MAX as u32) as i32,
                absorbed: 0,
                crit: false,
            });
        }
        if let Some(aura) = applied_aura {
            core.send_packet(&AuraUpdate {
                unit_guid: player_guid,
                update_all: false,
                auras: vec![aura],
            });
        }
    }

    /// `CMSG_GET_MIRROR_IMAGE_DATA` (`0x3297`, `SpellHandler.cpp:447-516`).
    pub async fn handle_get_mirror_image_data(&mut self, mut pkt: WorldPacket) {
        let req = match GetMirrorImageData::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("GetMirrorImageData parse failed: {error}");
                return;
            }
        };
        if req.unit_guid.is_empty() {
            return;
        }
        let shared = self.hub.shared();
        let realm_id = shared.core.realm_id();
        let mod_app_store = shared.catalogs.items.modified_appearance_store.as_deref();
        let app_store = shared.catalogs.items.appearance_store.as_deref();

        let response = {
            let Some(manager_arc) = shared.core.canonical_map_manager.as_ref() else {
                return;
            };
            let Ok(map_guard) = manager_arc.lock() else {
                return;
            };
            let mut found: Option<MirrorImageResponseLikeCpp> = None;
            map_guard.do_for_all_maps(|managed| {
                if found.is_some() {
                    return;
                }
                let map = managed.map();
                let creator_guid = if req.unit_guid.is_creature_or_vehicle() {
                    map.get_typed_creature(req.unit_guid).and_then(|c| {
                        c.unit()
                            .subsystems()
                            .auras
                            .first_aura_caster_by_type_like_cpp(SPELL_AURA_CLONE_CASTER)
                    })
                } else if req.unit_guid.is_pet() {
                    map.get_typed_pet(req.unit_guid).and_then(|pet| {
                        pet.creature()
                            .unit()
                            .subsystems()
                            .auras
                            .first_aura_caster_by_type_like_cpp(SPELL_AURA_CLONE_CASTER)
                    })
                } else if req.unit_guid.is_player() {
                    map.get_typed_player(req.unit_guid).and_then(|p| {
                        p.unit()
                            .subsystems()
                            .auras
                            .first_aura_caster_by_type_like_cpp(SPELL_AURA_CLONE_CASTER)
                    })
                } else {
                    None
                };
                let Some(creator_guid) = creator_guid else {
                    return;
                };

                if let Some(player) = map.get_typed_player(creator_guid) {
                    let udata = player.unit().data();
                    let active_talent_group =
                        usize::from(player.lifecycle_metadata().active_talent_group.unwrap_or(0));
                    let customizations = player
                        .gameplay_state()
                        .customizations
                        .iter()
                        .map(|c| ChrCustomizationChoice {
                            option_id: c.option_id as i32,
                            choice_id: c.choice_id as i32,
                        })
                        .collect();
                    let guild_guid = player
                        .gameplay_state()
                        .guild
                        .guild_id
                        .filter(|&id| id != 0)
                        .map(|id| ObjectGuid::create_guild(HighGuid::Guild, realm_id, id as i64))
                        .unwrap_or(ObjectGuid::EMPTY);

                    let mut item_display_ids =
                        Vec::with_capacity(MIRROR_IMAGE_ITEM_SLOTS_LIKE_CPP.len());
                    let inv_rt = player.inventory_runtime_like_cpp();
                    for slot in MIRROR_IMAGE_ITEM_SLOTS_LIKE_CPP {
                        let display_id = player
                            .get_item_by_pos(INVENTORY_SLOT_BAG_0, slot)
                            .or_else(|| inv_rt.inventory_items().get(&slot).map(|i| i.guid))
                            .and_then(|guid| inv_rt.item_objects().get(&guid))
                            .and_then(|item| {
                                item.display_id_like_cpp(
                                    active_talent_group,
                                    |mod_app_id| {
                                        if mod_app_id == 0 {
                                            return None;
                                        }
                                        let m = mod_app_store?.get(mod_app_id)?;
                                        let app = app_store?
                                            .get(u32::try_from(m.item_appearance_id).ok()?)?;
                                        u32::try_from(app.item_display_info_id).ok()
                                    },
                                    |entry_id, app_mod_id| {
                                        let m =
                                            mod_app_store?.get_for_item(entry_id, app_mod_id)?;
                                        let app = app_store?
                                            .get(u32::try_from(m.item_appearance_id).ok()?)?;
                                        u32::try_from(app.item_display_info_id).ok()
                                    },
                                )
                            })
                            .unwrap_or(0) as i32;
                        item_display_ids.push(display_id);
                    }
                    found = Some(MirrorImageResponseLikeCpp::Componented(
                        MirrorImageComponentedData {
                            unit_guid: req.unit_guid,
                            display_id: udata.display_id,
                            spell_visual_kit_id: 0,
                            race_id: udata.race,
                            gender: udata.sex,
                            class_id: udata.class_id,
                            customizations,
                            guild_guid,
                            item_display_ids,
                        },
                    ));
                } else if let Some(creature) = map.get_typed_creature(creator_guid) {
                    found = Some(MirrorImageResponseLikeCpp::Creature(
                        MirrorImageCreatureData {
                            unit_guid: req.unit_guid,
                            display_id: creature.unit().data().display_id,
                            spell_visual_kit_id: 0,
                        },
                    ));
                } else if let Some(pet) = map.get_typed_pet(creator_guid) {
                    found = Some(MirrorImageResponseLikeCpp::Creature(
                        MirrorImageCreatureData {
                            unit_guid: req.unit_guid,
                            display_id: pet.creature().unit().data().display_id,
                            spell_visual_kit_id: 0,
                        },
                    ));
                }
            });
            found
        };

        // C++ `Opcodes.cpp:1688-1689`: BOTH mirror image responses use `CONNECTION_TYPE_REALM`.
        match response {
            Some(MirrorImageResponseLikeCpp::Componented(pkt)) => {
                self.hub.shared().core.send_packet_realm(&pkt);
            }
            Some(MirrorImageResponseLikeCpp::Creature(pkt)) => {
                self.hub.shared().core.send_packet_realm(&pkt);
            }
            None => {}
        }
    }

    /// `CMSG_MISSILE_TRAJECTORY_COLLISION` (`0x318D`, `SpellHandler.cpp:518-540`).
    pub async fn handle_missile_trajectory_collision(&mut self, mut pkt: WorldPacket) {
        let req = match MissileTrajectoryCollision::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("MissileTrajectoryCollision parse failed: {error}");
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        if req.target != player_guid || req.spell_id <= 0 {
            return;
        }
        self.hub
            .core
            .send_packet(&NotifyMissileTrajectoryCollision {
                caster: req.target,
                cast_id: req.cast_id,
                collision_pos: req.collision_pos,
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_combat_ops_wire_types_present() {
        assert_eq!(
            KeyboundOverride::OPCODE,
            wow_constants::ClientOpcodes::KeyboundOverride
        );
        assert_eq!(
            SummonResponse::OPCODE,
            wow_constants::ClientOpcodes::SummonResponse
        );
        assert_eq!(
            GetMirrorImageData::OPCODE,
            wow_constants::ClientOpcodes::GetMirrorImageData
        );
        assert_eq!(
            MissileTrajectoryCollision::OPCODE,
            wow_constants::ClientOpcodes::MissileTrajectoryCollision
        );
        assert_eq!(
            UpdateMissileTrajectory::OPCODE,
            wow_constants::ClientOpcodes::UpdateMissileTrajectory
        );
    }
}
