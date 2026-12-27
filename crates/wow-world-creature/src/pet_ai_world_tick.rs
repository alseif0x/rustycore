// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production world-loop driver for live canonical `Pet` entities (`Pet::Update` +
//! `PetAI::UpdateAI`, `Pet.cpp:890-1080`, `PetAI.cpp:130-460`, Wave P2.158 / #48).
//!
//! Hooked into `deliver_admitted_creature_lifecycle_talks_like_cpp` so every
//! admitted map tick advances temporary-pet duration, focus regen, follow/chase/melee
//! `PetAI` with single-authority `swing_timer_ms`, and cooldown/power-gated autocast
//! spells, delivering all packets strictly outside the `MapManager` lock.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use wow_constants::PowerType;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_entities::{
    ACT_ENABLED_LIKE_CPP, PetDurationUpdateOutcome, PhaseShift, unit_action_button_action_like_cpp,
    unit_action_button_type_like_cpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{AttackerStateUpdate, HIT_INFO_AFFECTS_VICTIM, SAttackStop};
use wow_packet::packets::movement::MonsterMove;
use wow_packet::packets::pet::ClearPetSpells;
use wow_packet::packets::spell::SpellCastLogData;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_lifecycle::deliver_creature_text_packets_like_cpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::pet_ai_tick::{
    PET_AUTOCAST_SLOT_END_LIKE_CPP, PET_AUTOCAST_SLOT_START_LIKE_CPP,
    PET_DEFAULT_RUN_SPEED_LIKE_CPP, PetAiTickActionLikeCpp, step_pet_ai_tick_like_cpp,
};
use crate::smart_script_pending_casts::{
    SmartScriptExecutedCastLikeCpp, append_executed_smart_cast_deliveries_like_cpp,
    apply_smart_cast_aura_to_unit_state_like_cpp, next_smart_cast_guid_like_cpp,
};

static NEXT_PET_SPLINE_ID: AtomicU32 = AtomicU32::new(700_000);

const SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP: u8 = 1;

fn power_type_from_i8_like_cpp(raw: i8) -> Option<PowerType> {
    match raw {
        0 => Some(PowerType::Mana),
        1 => Some(PowerType::Rage),
        2 => Some(PowerType::Focus),
        3 => Some(PowerType::Energy),
        6 => Some(PowerType::RunicPower),
        _ => None,
    }
}

struct PetBroadcastPacketLikeCpp {
    map_id: u16,
    instance_id: u32,
    origin: Position,
    phase: PhaseShift,
    visibility_range: f32,
    bytes: Vec<u8>,
}

struct PetOwnerPacketLikeCpp {
    owner_guid: ObjectGuid,
    bytes: Vec<u8>,
    realm: bool,
}

fn pet_vis_state(map: &wow_map::ManagedMapInnerLikeCpp, pg: ObjectGuid, og: ObjectGuid) -> u8 {
    let (Some(p), Some(o)) = (map.get_typed_pet(pg), map.get_typed_player(og)) else {
        return 0;
    };
    let (c, oc) = (p.creature(), &o.unit().subsystems().control);
    if !c.is_alive() || oc.pet_guid() != pg {
        return 0;
    }
    let pc = &c.unit().subsystems().control;
    if pc.is_possessed() || pc.charmer_guid_like_cpp() == Some(og) || oc.charmed_guid == Some(pg) {
        return 3;
    }
    1 + u8::from(c.position().distance(&o.unit().world().position()) <= map.visibility_range())
}

/// Advance all live canonical `Pet` entities across all maps for `diff_ms` and deliver
/// resulting movement, combat, autocast spell, and expiry packets strictly outside locks.
pub fn tick_live_pets_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    tick_live_pets_on_maps_at_ms_like_cpp(
        catalogs,
        manager,
        registry,
        group_for_player,
        diff_ms,
        wow_world_core::session::unix_now_ms_like_cpp(),
        dirty_maps,
    )
}

/// Deterministic-clock sibling of [`tick_live_pets_on_maps_like_cpp`] taking `now_ms`.
pub fn tick_live_pets_on_maps_at_ms_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    now_ms: u64,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }

    let mut broadcasts: Vec<PetBroadcastPacketLikeCpp> = Vec::new();
    let mut owner_packets: Vec<PetOwnerPacketLikeCpp> = Vec::new();
    let mut executed_casts: Vec<SmartScriptExecutedCastLikeCpp> = Vec::new();

    {
        let Ok(mut map_guard) = manager.lock() else {
            return 0;
        };
        let mut expired_pets: Vec<(u16, u32, ObjectGuid, ObjectGuid)> = Vec::new();
        let mut out_of_vis_owners: Vec<(u16, u32, ObjectGuid)> = Vec::new();

        map_guard.do_for_all_maps_mut(|managed| {
            let Ok(map_id) = u16::try_from(managed.map_id()) else {
                return;
            };
            let instance_id = managed.instance_id();
            let map_difficulty_id = managed.difficulty() as u8;
            let pets = managed.typed_pet_guids_like_cpp();
            if pets.is_empty() {
                return;
            }

            let now_unix = (now_ms / 1000) as i64;
            for (pet_guid, owner_guid) in pets {
                let vis = pet_vis_state(managed.map(), pet_guid, owner_guid);
                if vis == 1 {
                    out_of_vis_owners.push((map_id, instance_id, owner_guid));
                    continue;
                }
                // 0. C++ `Pet::Update` corpse & alive owner-link removal checks (`Pet.cpp:630-659`).
                if vis == 0
                    && crate::pet_progression_tick::should_remove_pet_for_corpse_or_owner_link_like_cpp(
                    managed.map(),
                    pet_guid,
                    owner_guid,
                    now_unix,
                ) {
                    if let Some(pet) = managed.map_mut().get_typed_pet_mut(pet_guid) {
                        pet.set_removed(true);
                        pet.creature_mut().combat_stop();
                    }
                    expired_pets.push((map_id, instance_id, pet_guid, owner_guid));
                    continue;
                }

                // 1. Temporary pet duration & focus regeneration (`Pet::Update`).
                let mut expired = false;
                let mut swing_timer_ms = 0u32;
                let mut old_pos = Position::ZERO;
                let mut old_victim = None;
                let mut pet_phase = PhaseShift::default();
                let mut visibility_range = 90.0f32;
                let mut pet_alive = false;

                if let Some(pet) = managed.map_mut().get_typed_pet_mut(pet_guid) {
                    if matches!(
                        pet.update_duration_like_cpp(diff_ms),
                        PetDurationUpdateOutcome::Expired { .. }
                    ) {
                        pet.set_removed(true);
                        pet.creature_mut().combat_stop();
                        expired = true;
                    } else {
                        pet_alive = pet.creature().is_alive();
                        if pet_alive && pet.tick_focus_regen_timer(diff_ms) {
                            let _ = pet.regenerate_focus_like_cpp(1.0, 1.0, 0, true);
                        }
                        swing_timer_ms =
                            pet.creature()
                                .ai_ownership()
                                .swing_timer_ms
                                .min(u64::from(u32::MAX)) as u32;
                        old_pos = pet.creature().position();
                        old_victim = pet.creature().unit().attacking();
                        pet_phase = pet.creature().unit().world().phase_shift().clone();
                        visibility_range = pet.creature().visibility_range_like_cpp();
                    }
                } else {
                    continue;
                }

                if expired {
                    expired_pets.push((map_id, instance_id, pet_guid, owner_guid));
                    continue;
                }
                if !pet_alive || vis == 3 {
                    continue;
                }

                // 2. PetAI follow/chase/target-selection/melee swing (`PetAI::UpdateAI`).
                let action = step_pet_ai_tick_like_cpp(
                    managed.map_mut(),
                    pet_guid,
                    owner_guid,
                    diff_ms,
                    &mut swing_timer_ms,
                );
                if let Some(pet) = managed.map_mut().get_typed_pet_mut(pet_guid) {
                    pet.creature_mut().ai_ownership_mut().swing_timer_ms =
                        u64::from(swing_timer_ms);
                }

                match action {
                    PetAiTickActionLikeCpp::Followed {
                        new_position,
                        teleported: _,
                    }
                    | PetAiTickActionLikeCpp::Chased {
                        new_position,
                        target_guid: _,
                    } => {
                        let dist = old_pos.distance(&new_position);
                        if dist > 0.05 {
                            let move_time_ms = if matches!(
                                action,
                                PetAiTickActionLikeCpp::Followed {
                                    teleported: true,
                                    ..
                                }
                            ) {
                                0
                            } else {
                                ((dist / PET_DEFAULT_RUN_SPEED_LIKE_CPP) * 1000.0)
                                    .clamp(50.0, 5000.0) as u32
                            };
                            let spline_id = NEXT_PET_SPLINE_ID.fetch_add(1, Ordering::Relaxed);
                            let move_pkt = MonsterMove::single_destination(
                                pet_guid,
                                old_pos,
                                spline_id,
                                move_time_ms,
                                0,
                                new_position,
                            );
                            broadcasts.push(PetBroadcastPacketLikeCpp {
                                map_id,
                                instance_id,
                                origin: new_position,
                                phase: pet_phase.clone(),
                                visibility_range,
                                bytes: move_pkt.to_bytes(),
                            });
                        }
                    }
                    PetAiTickActionLikeCpp::MeleeHit {
                        target_guid,
                        damage,
                        target_killed,
                    } => {
                        let hit_pkt = AttackerStateUpdate {
                            attacker: pet_guid,
                            victim: target_guid,
                            hit_info: HIT_INFO_AFFECTS_VICTIM,
                            damage: damage as i32,
                            original_damage: damage as i32,
                            over_damage: if target_killed { 0 } else { -1 },
                            blocked: 0,
                            absorbed: 0,
                            victim_state: 1,
                            school_mask: i32::from(SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP),
                        };
                        broadcasts.push(PetBroadcastPacketLikeCpp {
                            map_id,
                            instance_id,
                            origin: old_pos,
                            phase: pet_phase.clone(),
                            visibility_range,
                            bytes: hit_pkt.to_bytes(),
                        });
                        if target_killed {
                            let (victim_upd, pet_upd) =
                                crate::pet_progression_tick::finalize_pet_killing_blow_like_cpp(
                                    managed.map_mut(),
                                    map_id,
                                    pet_guid,
                                    owner_guid,
                                    target_guid,
                                    now_unix,
                                );
                            if let Some(bytes) = victim_upd {
                                broadcasts.push(PetBroadcastPacketLikeCpp {
                                    map_id,
                                    instance_id,
                                    origin: old_pos,
                                    phase: pet_phase.clone(),
                                    visibility_range,
                                    bytes,
                                });
                            }
                            if let Some(bytes) = pet_upd {
                                owner_packets.push(PetOwnerPacketLikeCpp {
                                    owner_guid,
                                    bytes,
                                    realm: false,
                                });
                            }
                            broadcasts.push(PetBroadcastPacketLikeCpp {
                                map_id,
                                instance_id,
                                origin: old_pos,
                                phase: pet_phase.clone(),
                                visibility_range,
                                bytes: SAttackStop {
                                    attacker: pet_guid,
                                    victim: target_guid,
                                    now_dead: true,
                                }
                                .to_bytes(),
                            });
                        }
                    }
                    PetAiTickActionLikeCpp::TargetCleared => {
                        if let Some(prev) = old_victim {
                            broadcasts.push(PetBroadcastPacketLikeCpp {
                                map_id,
                                instance_id,
                                origin: old_pos,
                                phase: pet_phase.clone(),
                                visibility_range,
                                bytes: SAttackStop {
                                    attacker: pet_guid,
                                    victim: prev,
                                    now_dead: true,
                                }
                                .to_bytes(),
                            });
                        }
                    }
                    PetAiTickActionLikeCpp::Idle => {}
                }

                // 3. PetAI autocast (`PetAI.cpp:270-335`) with SpellHistory cooldown/GCD & power check.
                if let Some(executed) = try_execute_live_pet_autocast_like_cpp(
                    managed.map_mut(),
                    map_id,
                    instance_id,
                    map_difficulty_id,
                    pet_guid,
                    catalogs,
                    now_ms,
                ) {
                    if executed.target_killed {
                        let (victim_upd, pet_upd) =
                            crate::pet_progression_tick::finalize_pet_killing_blow_like_cpp(
                                managed.map_mut(),
                                map_id,
                                pet_guid,
                                owner_guid,
                                executed.target_guid,
                                now_unix,
                            );
                        if let Some(bytes) = victim_upd {
                            broadcasts.push(PetBroadcastPacketLikeCpp {
                                map_id,
                                instance_id,
                                origin: old_pos,
                                phase: pet_phase.clone(),
                                visibility_range,
                                bytes,
                            });
                        }
                        if let Some(bytes) = pet_upd {
                            owner_packets.push(PetOwnerPacketLikeCpp {
                                owner_guid,
                                bytes,
                                realm: false,
                            });
                        }
                    }
                    executed_casts.push(executed);
                }
            }
        });

        for &(map_id, instance_id, pet_guid, owner_guid) in &expired_pets {
            if let Some(managed) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let _ = managed.map_mut().remove_map_object(pet_guid);
                if let Some(owner) = managed.map_mut().get_typed_player_mut(owner_guid) {
                    let control = &mut owner.unit_mut().subsystems_mut().control;
                    if control.pet_guid() == pet_guid {
                        control.set_pet_guid(ObjectGuid::EMPTY);
                    }
                    if control.charmed_guid == Some(pet_guid) {
                        control.charmed_guid = None;
                    }
                }
            }
            owner_packets.push(PetOwnerPacketLikeCpp {
                owner_guid,
                bytes: ClearPetSpells.to_bytes(),
                realm: false,
            });
            if !dirty_maps.contains(&(map_id, instance_id)) {
                dirty_maps.push((map_id, instance_id));
            }
        }
        for (m, i, owner_guid) in out_of_vis_owners {
            let f = wow_world_entities::unsummon_pet_temporary_if_any_on_map_like_cpp;
            if let Some(out) = f(&mut map_guard, u32::from(m), i, owner_guid) {
                for bytes in out.owner_packets {
                    owner_packets.push(PetOwnerPacketLikeCpp {
                        owner_guid,
                        bytes,
                        realm: false,
                    });
                }
                dirty_maps.extend(
                    out.visibility_refresh_map
                        .filter(|v| !dirty_maps.contains(v)),
                );
            }
        }
    }

    if broadcasts.is_empty() && owner_packets.is_empty() && executed_casts.is_empty() {
        return 0;
    }

    let recipients = registry.creature_text_recipients(group_for_player);
    if recipients.is_empty() {
        return 0;
    }

    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
    if let Ok(map_guard) = manager.lock() {
        for r in &recipients {
            if let Some(managed) = map_guard.find_map(u32::from(r.map_id), r.instance_id)
                && let Some(player) = managed.map().get_typed_player(r.guid)
            {
                recipient_phases.insert(r.guid, player.unit().world().phase_shift().clone());
            }
        }
    }

    let mut deliveries: Vec<CreatureTextDeliveryLikeCpp> = Vec::new();
    for b in broadcasts {
        let range_sq = b.visibility_range.max(0.0).powi(2);
        for r in &recipients {
            if !r.is_in_world || r.map_id != b.map_id || r.instance_id != b.instance_id {
                continue;
            }
            let dx = r.position.x - b.origin.x;
            let dy = r.position.y - b.origin.y;
            if dx * dx + dy * dy > range_sq {
                continue;
            }
            if !recipient_phases
                .get(&r.guid)
                .is_some_and(|rp| rp.can_see(&b.phase))
            {
                continue;
            }
            deliveries.push(CreatureTextDeliveryLikeCpp {
                registration: r.registration,
                recipient_guid: r.guid,
                packet_bytes: b.bytes.clone(),
                realm: false,
            });
        }
    }
    for op in owner_packets {
        if let Some(r) = recipients.iter().find(|r| r.guid == op.owner_guid) {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                registration: r.registration,
                recipient_guid: r.guid,
                packet_bytes: op.bytes,
                realm: op.realm,
            });
        }
    }
    if !executed_casts.is_empty() {
        append_executed_smart_cast_deliveries_like_cpp(
            &executed_casts,
            &recipients,
            &recipient_phases,
            catalogs.spell_x_spell_visual_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
            &mut deliveries,
        );
    }

    deliver_creature_text_packets_like_cpp(&deliveries, registry)
}

fn collect_pet_autocast_candidates_like_cpp(pet: &wow_entities::Pet) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for &spell_id in pet.autospells() {
        if spell_id != 0 && !out.contains(&spell_id) {
            out.push(spell_id);
        }
    }
    if let Some(ci) = pet
        .creature()
        .unit()
        .subsystems()
        .control
        .charm_info
        .as_ref()
    {
        for &packed in
            &ci.action_bar[PET_AUTOCAST_SLOT_START_LIKE_CPP..PET_AUTOCAST_SLOT_END_LIKE_CPP]
        {
            let active_23 = unit_action_button_type_like_cpp(packed);
            let active_24 = ((packed & 0xFF00_0000) >> 24) as u8;
            if active_23 == ACT_ENABLED_LIKE_CPP || active_24 == ACT_ENABLED_LIKE_CPP {
                let spell_id = unit_action_button_action_like_cpp(packed);
                if spell_id != 0 && !out.contains(&spell_id) {
                    out.push(spell_id);
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn try_execute_live_pet_autocast_like_cpp(
    map: &mut wow_map::Map,
    map_id: u16,
    instance_id: u32,
    map_difficulty_id: u8,
    pet_guid: ObjectGuid,
    catalogs: &CreatureTextCatalogsLikeCpp,
    now_ms: u64,
) -> Option<SmartScriptExecutedCastLikeCpp> {
    let spell_store = catalogs.spell_store.as_deref()?;
    let difficulty_store = catalogs.difficulty_store.as_deref();
    let spell_duration_store = catalogs.spell_duration_store.as_deref();

    let (
        target_guid,
        pet_level,
        pet_pos,
        pet_phase,
        visibility_range,
        selected_spell_id,
        gcd_ms,
        recovery_ms,
        category_recovery_ms,
        category_id,
        start_recovery_category,
        power_cost_to_spend,
    ) = {
        let pet = map.get_typed_pet(pet_guid)?;
        let creature = pet.creature();
        if !creature.is_alive() {
            return None;
        }
        let target_guid = creature.unit().attacking()?;
        if !target_guid.is_creature()
            || !map
                .get_typed_creature(target_guid)
                .is_some_and(|c| c.is_alive())
        {
            return None;
        }
        let candidates = collect_pet_autocast_candidates_like_cpp(pet);
        if candidates.is_empty() {
            return None;
        }
        let history = &creature.unit().subsystems().spells.history;
        let mut chosen = None;
        for spell_id in candidates {
            let Some(info) = spell_store.get(spell_id as i32) else {
                continue;
            };
            if spell_store.is_passive_like_cpp(spell_id as i32) {
                continue;
            }
            let (gcd_ms, recovery_ms, category_recovery_ms) = spell_store
                .cooldown_components_at_difficulty_like_cpp(
                    spell_id as i32,
                    map_difficulty_id,
                    difficulty_store,
                )
                .unwrap_or((info.cooldown_ms, info.recovery_time_ms, 0));
            let category_id = spell_store
                .category_id_at_difficulty(spell_id, map_difficulty_id, difficulty_store)
                .unwrap_or(0);
            let start_recovery_category = spell_store
                .start_recovery_category_at_difficulty_like_cpp(
                    spell_id,
                    map_difficulty_id,
                    difficulty_store,
                )
                .unwrap_or(0);
            if history.has_cooldown(spell_id, category_id, now_ms) {
                continue;
            }
            if start_recovery_category != 0
                && history.has_global_cooldown(start_recovery_category, now_ms)
            {
                continue;
            }
            let mut power_spend: Option<(PowerType, i32)> = None;
            let mut enough_power = true;
            if let Some(cost) = info.power_costs.first()
                && cost.mana_cost > 0
                && let Some(pt) = power_type_from_i8_like_cpp(cost.power_type)
            {
                if creature.unit().get_power(pt) < cost.mana_cost {
                    enough_power = false;
                } else {
                    power_spend = Some((pt, cost.mana_cost));
                }
            }
            if !enough_power {
                continue;
            }
            chosen = Some((
                spell_id,
                gcd_ms,
                recovery_ms,
                category_recovery_ms,
                category_id,
                start_recovery_category,
                power_spend,
            ));
            break;
        }
        let (
            spell_id,
            gcd_ms,
            recovery_ms,
            category_recovery_ms,
            category_id,
            start_recovery_category,
            power_spend,
        ) = chosen?;
        (
            target_guid,
            u16::from(creature.unit().data().level.max(1) as u8),
            creature.position(),
            creature.unit().world().phase_shift().clone(),
            creature.visibility_range_like_cpp(),
            spell_id,
            gcd_ms,
            recovery_ms,
            category_recovery_ms,
            category_id,
            start_recovery_category,
            power_spend,
        )
    };

    let info = spell_store.get(selected_spell_id as i32)?;
    let cast_time_ms = info.cast_time_ms;
    let mut damage_amt = 0u32;
    let mut heal_amt = 0u32;
    let mut aura_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
    for eff in info.effects() {
        match eff.effect {
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
            | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
            | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                if let Ok(dmg) = u32::try_from(eff.effect_base_points) {
                    damage_amt = damage_amt.saturating_add(dmg);
                }
            }
            spell_effect_types::SPELL_EFFECT_HEAL
            | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                if let Ok(heal) = u32::try_from(eff.effect_base_points) {
                    heal_amt = heal_amt.saturating_add(heal);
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

    // Spend power and start SpellHistory cooldown / GCD on the pet.
    if let Some(pet) = map.get_typed_pet_mut(pet_guid) {
        if let Some((pt, cost)) = power_cost_to_spend {
            let cur = pet.creature().unit().get_power(pt);
            pet.creature_mut()
                .unit_mut()
                .set_power(pt, cur.saturating_sub(cost));
        }
        let history = &mut pet
            .creature_mut()
            .unit_mut()
            .subsystems_mut()
            .spells
            .history;
        if recovery_ms > 0 || category_recovery_ms > 0 {
            let _ = history.start_cooldown(
                now_ms,
                selected_spell_id,
                0,
                u64::from(recovery_ms),
                category_id,
                u64::from(category_recovery_ms),
                false,
            );
        }
        if gcd_ms > 0 && start_recovery_category != 0 {
            history.add_global_cooldown(start_recovery_category, now_ms, u64::from(gcd_ms));
        }
    }

    let school_mask = spell_store
        .school_mask_for_difficulty_like_cpp(
            selected_spell_id as i32,
            map_difficulty_id,
            difficulty_store,
        )
        .filter(|&m| m != 0)
        .unwrap_or(SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP);
    let aura_duration_ms = if aura_effects.is_empty() {
        -1
    } else {
        spell_store
            .duration_index_for_difficulty_like_cpp(
                selected_spell_id as i32,
                map_difficulty_id,
                difficulty_store,
            )
            .filter(|&idx| idx != 0)
            .and_then(|idx| spell_duration_store.and_then(|ds| ds.get(u32::from(idx))))
            .map_or(-1, |entry| entry.duration)
    };
    let effective_target = if damage_amt == 0 && heal_amt > 0 {
        pet_guid
    } else {
        target_guid
    };
    let aura_is_positive = effective_target == pet_guid || (damage_amt == 0 && heal_amt > 0);
    let cast_id =
        next_smart_cast_guid_like_cpp(pet_guid.realm_id(), map_id, selected_spell_id as i32);

    let mut damage_applied = 0u32;
    let mut heal_applied = 0u32;
    let mut applied_aura = None;
    let mut target_killed = false;

    if effective_target == pet_guid {
        if let Some(pet) = map.get_typed_pet_mut(pet_guid) {
            if heal_amt > 0 {
                let cur = pet.creature().current_health();
                let max_hp = pet.creature().max_health();
                let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                pet.creature_mut().unit_mut().set_health(next);
            }
            if !aura_effects.is_empty() {
                applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                    &mut pet.creature_mut().unit_mut().subsystems_mut().auras,
                    pet_guid,
                    pet_guid,
                    cast_id,
                    selected_spell_id as i32,
                    map_difficulty_id,
                    pet_level,
                    aura_duration_ms,
                    aura_is_positive,
                    &aura_effects,
                );
            }
        }
    } else if effective_target.is_creature() {
        let _ = map.with_creature_mut_like_cpp(effective_target, |target| {
            if !target.is_alive() {
                return;
            }
            if damage_amt > 0 {
                let cur = target.current_health();
                let next = cur.saturating_sub(u64::from(damage_amt));
                damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                target.unit_mut().set_health(next);
                if next == 0 {
                    target_killed = true;
                    target.combat_stop();
                } else {
                    let combat = &mut target.unit_mut().subsystems_mut().combat;
                    let _ = combat.set_in_combat_with(pet_guid, false, false);
                    combat.add_threat(pet_guid, damage_applied as f32);
                }
            }
            if !aura_effects.is_empty() && target.is_alive() {
                applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                    &mut target.unit_mut().subsystems_mut().auras,
                    pet_guid,
                    effective_target,
                    cast_id,
                    selected_spell_id as i32,
                    map_difficulty_id,
                    pet_level,
                    aura_duration_ms,
                    aura_is_positive,
                    &aura_effects,
                );
            }
        });
    }

    Some(SmartScriptExecutedCastLikeCpp {
        map_id,
        instance_id,
        caster_guid: pet_guid,
        target_guid: effective_target,
        cast_id,
        spell_id: selected_spell_id,
        hit_result:
            wow_world_entities::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp::Hit,
        damage_applied,
        damage_raw: damage_amt,
        damage_overkill: damage_amt.saturating_sub(damage_applied),
        damage_absorbed: 0,
        damage_resisted: 0,
        reflected_damage_applied: 0,
        reflected_damage_raw: 0,
        reflected_damage_overkill: 0,
        reflected_applied_aura: None,
        target_killed,
        school_mask,
        heal_applied,
        heal_raw: heal_amt,
        heal_overheal: heal_amt.saturating_sub(heal_applied),
        caster_position: pet_pos,
        caster_phase: pet_phase,
        cast_time_ms,
        visibility_range,
        map_difficulty_id,
        caster_log_data: SpellCastLogData::default(),
        target_log_data: None,
        applied_aura,
        triggered_spell_script_effects: Vec::new(),
    })
}
