// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Represented spell-click plans and their execution at the session boundary
//! (#1363 slice 9e), from the World `session/spell_state/spell_click.rs`:
//! C++ `Unit::HandleSpellClick` (the `SpellClickInfo` user-type, condition
//! and cast-flag selection) and the represented clicker casts.

use wow_constants::TypeId;
use wow_constants::unit::UnitStandStateType;
use wow_core::ObjectGuid;
use wow_data::spell_click::{
    SPELL_CLICK_USER_FRIEND_LIKE_CPP, SPELL_CLICK_USER_PARTY_LIKE_CPP,
    SPELL_CLICK_USER_RAID_LIKE_CPP,
};
use wow_entities::WorldObject;
use wow_packet::packets::spell::SpellTargetData;
use wow_world_core::session::RepresentedGetReactionInputLikeCpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::spell_click_values::{
    NPC_CLICK_CAST_CASTER_CLICKER_LIKE_CPP, NPC_CLICK_CAST_ORIG_CASTER_OWNER_LIKE_CPP,
    NPC_CLICK_CAST_TARGET_CLICKER_LIKE_CPP, RepresentedSpellClickCastLikeCpp,
    RepresentedSpellClickClickeeCasterOutcomeLikeCpp, RepresentedSpellClickExecutionOutcomeLikeCpp,
    RepresentedSpellClickPlanLikeCpp, RepresentedSpellClickUnitRefLikeCpp,
};
use wow_world_inventory::PlayerConditionContextSourceLikeCpp;

use crate::player_cast_session::PlayerCastHostLikeCpp;

pub fn represented_handle_spell_click_plan_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &H,
    creature_guid: ObjectGuid,
) -> RepresentedSpellClickPlanLikeCpp {
    represented_handle_spell_click_plan_with_seat_like_cpp(host, creature_guid, None)
}

pub fn represented_handle_spell_click_plan_with_seat_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &H,
    creature_guid: ObjectGuid,
    seat_id: Option<i8>,
) -> RepresentedSpellClickPlanLikeCpp {
    let mut plan = RepresentedSpellClickPlanLikeCpp::default();

    let Some(spell_click_store) = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .npc_spell_click_store
        .as_ref()
    else {
        plan.exact_context_unrepresented = true;
        return plan;
    };
    let Some(condition_store) = host.hub_ref().catalogs.condition_store.as_ref() else {
        plan.exact_context_unrepresented = true;
        return plan;
    };
    let Some(creature) = host.represented_spell_click_creature_snapshot_like_cpp(creature_guid)
    else {
        return plan;
    };
    if !creature.is_in_world {
        return plan;
    }

    let click_bounds = spell_click_store.spell_click_info_map_bounds_like_cpp(creature.entry);
    if click_bounds.is_empty() {
        return plan;
    }

    let Some(clicker_object) = host.hub_ref().build_condition_player_object_like_cpp() else {
        plan.exact_context_unrepresented = true;
        return plan;
    };
    let mut target_object = WorldObject::new(
        false,
        TypeId::Unit,
        wow_constants::TypeMask::OBJECT | wow_constants::TypeMask::UNIT,
    );
    target_object.object_mut().create(creature.guid);
    target_object.object_mut().set_entry(creature.entry);
    let _ = target_object.set_map(creature.map_id, creature.instance_id);
    target_object.relocate(creature.position);
    *target_object.phase_shift_mut() = creature.phase_shift.clone();

    let Some(player_unit_snapshot) = host.hub_ref().condition_player_unit_snapshot_like_cpp()
    else {
        plan.exact_context_unrepresented = true;
        return plan;
    };
    let player_snapshot = host.hub_ref().condition_player_snapshot_like_cpp();
    let creature_unit_snapshot = wow_conditions::ConditionUnitSnapshot {
        level: creature.level,
        health: creature.health,
        max_health: creature.max_health,
        class_mask: 0,
        race: 0,
        creature_type: None,
        is_alive: creature.is_alive,
        is_charmed: false,
        in_water: false,
        unit_state: 0,
        stand_state: UnitStandStateType::Stand as u32,
    };
    let player_condition_store = host.hub_ref().catalogs.player_condition_store().cloned();
    let Some(player_condition_context) = host.represented_player_condition_context_like_cpp()
    else {
        plan.exact_context_unrepresented = true;
        return plan;
    };
    let area_table_store = host.hub_ref().catalogs.area_table_store.as_ref().cloned();

    for click_info in click_bounds {
        let requirements_fit = match click_info.user_type {
            SPELL_CLICK_USER_FRIEND_LIKE_CPP => {
                let player_guid = host.player_guid();
                if creature.is_summon && player_guid.is_some() && creature.owner_guid == player_guid
                {
                    // C++ `SpellClickInfo::IsFitToRequirements` (`ObjectMgr.cpp:192-203`):
                    // summoner is the clicker themselves, and `IsFriendlyTo(this)` is true.
                    true
                } else {
                    let player_faction_template =
                        host.hub_ref().player_faction_template_id_like_cpp();
                    if creature.is_summon
                        || host.hub_ref().catalogs.factions.template_store.is_none()
                        || player_faction_template.is_none()
                    {
                        plan.exact_context_unrepresented = true;
                        continue;
                    }
                    let reaction = host.hub_ref().represented_get_reaction_to_like_cpp(
                        RepresentedGetReactionInputLikeCpp {
                            self_faction_template_id: player_faction_template.unwrap_or(0),
                            target_faction_template_id: creature.faction_template_id,
                            same_object: false,
                            attackable_by_summoner: false,
                            same_charmer_or_owner_or_self: false,
                            self_has_player_owner: true,
                            target_has_player_owner: false,
                            target_player_owner_is_current_session: false,
                            target_owner_forced_rank_for_self: None,
                            same_player_owner: false,
                            duel_in_progress: false,
                            same_raid: false,
                            self_unit_player_controlled: true,
                            target_unit_player_controlled: false,
                            self_ffa_pvp: false,
                            target_ffa_pvp: false,
                            self_ignores_reputation: false,
                            target_ignores_reputation: false,
                            target_is_unit: true,
                            self_player_contested_pvp: false,
                            target_player_contested_pvp: false,
                        },
                    );
                    reaction >= wow_data::reputation::ReputationRankLikeCpp::Friendly
                }
            }
            SPELL_CLICK_USER_PARTY_LIKE_CPP | SPELL_CLICK_USER_RAID_LIKE_CPP => {
                let Some(player_guid) = host.player_guid() else {
                    plan.exact_context_unrepresented = true;
                    continue;
                };
                // C++ `SpellClickInfo::IsFitToRequirements` (`ObjectMgr.cpp:190-211`) +
                // `Unit::IsInPartyWith` / `IsInRaidWith` (`Unit.cpp:11382-11418`):
                // resolve summoner/owner GUID when present, otherwise clickee itself.
                let effective_target_guid = creature
                    .owner_guid
                    .filter(|g| !g.is_empty())
                    .unwrap_or(creature.guid);
                let Some(player_group_guid) = host
                    .core()
                    .player_group_owner_access_like_cpp()
                    .canonical_group_guid_like_cpp()
                else {
                    plan.exact_context_unrepresented = true;
                    continue;
                };
                if player_guid == effective_target_guid {
                    true
                } else if !effective_target_guid.is_player() {
                    false
                } else if let Some(group_guid) = player_group_guid {
                    let Some(group) = host
                        .core()
                        .group_difficulty_access_like_cpp()
                        .group_snapshot_like_cpp(group_guid)
                    else {
                        plan.exact_context_unrepresented = true;
                        continue;
                    };
                    if !group.members.contains(&player_guid)
                        || !group.members.contains(&effective_target_guid)
                    {
                        false
                    } else if click_info.user_type == SPELL_CLICK_USER_RAID_LIKE_CPP
                        || !group.is_raid_group()
                    {
                        true
                    } else {
                        let player_subgroup = group
                            .member_slots
                            .iter()
                            .find(|slot| slot.guid == player_guid)
                            .map(|slot| slot.subgroup);
                        let target_subgroup = group
                            .member_slots
                            .iter()
                            .find(|slot| slot.guid == effective_target_guid)
                            .map(|slot| slot.subgroup);
                        player_subgroup.is_some() && player_subgroup == target_subgroup
                    }
                } else {
                    false
                }
            }
            _ => true,
        };
        if !requirements_fit {
            continue;
        }

        let conditions_match = wow_conditions::is_object_meeting_spell_click_conditions_like_cpp(
            condition_store,
            creature.entry,
            click_info.spell_id,
            Some(&clicker_object),
            Some(&target_object),
            |condition, source_info| {
                source_info.set_unit_target_snapshot(0, player_unit_snapshot);
                source_info.set_player_target_snapshot(0, player_snapshot);
                source_info.set_unit_target_snapshot(1, creature_unit_snapshot);
                if let Some(store) = player_condition_store.as_ref() {
                    source_info.set_player_condition_store(store.as_ref());
                    if let Some(context) = player_condition_context.as_context(host) {
                        source_info.set_player_condition_context(0, context);
                    }
                }
                wow_conditions::condition_meets_basic_like_cpp(
                    condition,
                    source_info,
                    |area_id, required_area_id| {
                        area_table_store.as_ref().is_some_and(|store| {
                            store.is_in_area_like_cpp(area_id, required_area_id)
                        })
                    },
                )
                .value()
                .unwrap_or(false)
            },
        );
        if !conditions_match {
            continue;
        }

        let vehicle_seat_data = if let Some(seat_id) = seat_id {
            let Ok(spell_id) = i32::try_from(click_info.spell_id) else {
                plan.exact_context_unrepresented = true;
                continue;
            };
            let Some(spell_info) = host
                .hub_ref()
                .catalogs
                .spell_store()
                .and_then(|store| store.get(spell_id))
            else {
                plan.exact_context_unrepresented = true;
                continue;
            };
            let Some(control_effect) = spell_info.effects().iter().find(|effect| {
                effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                    && effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_CONTROL_VEHICLE
            }) else {
                continue;
            };
            Some((
                control_effect.effect_index,
                i32::from(seat_id) + 1,
                i32::from(seat_id),
            ))
        } else {
            None
        };

        plan.casts.push(RepresentedSpellClickCastLikeCpp {
            spell_id: click_info.spell_id,
            caster: if (click_info.cast_flags & NPC_CLICK_CAST_CASTER_CLICKER_LIKE_CPP) != 0 {
                RepresentedSpellClickUnitRefLikeCpp::Clicker
            } else {
                RepresentedSpellClickUnitRefLikeCpp::Clickee
            },
            target: if (click_info.cast_flags & NPC_CLICK_CAST_TARGET_CLICKER_LIKE_CPP) != 0 {
                RepresentedSpellClickUnitRefLikeCpp::Clicker
            } else {
                RepresentedSpellClickUnitRefLikeCpp::Clickee
            },
            original_caster: if (click_info.cast_flags & NPC_CLICK_CAST_ORIG_CASTER_OWNER_LIKE_CPP)
                != 0
            {
                RepresentedSpellClickUnitRefLikeCpp::Owner
            } else {
                RepresentedSpellClickUnitRefLikeCpp::Clicker
            },
            cast_flags: click_info.cast_flags,
            vehicle_seat_id: seat_id,
            vehicle_control_effect_index: vehicle_seat_data
                .map(|(effect_index, _, _)| effect_index),
            vehicle_spellmod_basepoint_value: vehicle_seat_data
                .map(|(_, spellmod_value, _)| spellmod_value),
            vehicle_aura_fallback_basepoint_value: vehicle_seat_data
                .map(|(_, _, fallback_value)| fallback_value),
        });
    }

    if creature.guid.is_any_type_creature() {
        plan.ai_on_spell_click_unrepresented = true;
    }
    plan
}

pub async fn execute_represented_spell_click_plan_with_generator_like_cpp<
    H: PlayerCastHostLikeCpp,
>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    creature_guid: ObjectGuid,
    plan: &RepresentedSpellClickPlanLikeCpp,
) -> RepresentedSpellClickExecutionOutcomeLikeCpp {
    let Some(player_guid) = host.player_guid() else {
        return RepresentedSpellClickExecutionOutcomeLikeCpp {
            planned_casts: plan.casts.len(),
            failed_casts: plan.casts.len(),
            ..Default::default()
        };
    };
    let clickee_owner_guid = host
        .represented_spell_click_creature_snapshot_like_cpp(creature_guid)
        .and_then(|creature| creature.owner_guid);

    let mut outcome = RepresentedSpellClickExecutionOutcomeLikeCpp {
        planned_casts: plan.casts.len(),
        ..Default::default()
    };

    let map_difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    for cast in &plan.casts {
        if cast.vehicle_seat_id.is_some() {
            outcome.skipped_unrepresented_caster += 1;
            continue;
        }
        let target_guid = match cast.target {
            RepresentedSpellClickUnitRefLikeCpp::Clicker => player_guid,
            RepresentedSpellClickUnitRefLikeCpp::Clickee => creature_guid,
            RepresentedSpellClickUnitRefLikeCpp::Owner => {
                let Some(owner_guid) = clickee_owner_guid.filter(|g| !g.is_empty()) else {
                    outcome.skipped_unrepresented_target += 1;
                    continue;
                };
                owner_guid
            }
        };
        let orig_caster_guid = match cast.original_caster {
            RepresentedSpellClickUnitRefLikeCpp::Clicker => Some(player_guid),
            RepresentedSpellClickUnitRefLikeCpp::Clickee => Some(creature_guid),
            RepresentedSpellClickUnitRefLikeCpp::Owner => {
                clickee_owner_guid.filter(|g| !g.is_empty())
            }
        };

        if cast.caster == RepresentedSpellClickUnitRefLikeCpp::Clickee {
            let clickee_is_pure_school_damage = i32::try_from(cast.spell_id)
                .ok()
                .and_then(|spell_id| {
                    host.hub_ref()
                        .catalogs
                        .spell_store()
                        .and_then(|store| store.get(spell_id))
                        .map(|spell| {
                            wow_world_entities::spell_click_values::represented_spell_click_school_damage_amount_like_cpp(spell).is_some()
                        })
                })
                .unwrap_or(false);
            if clickee_is_pure_school_damage
                && !matches!(cast.target, RepresentedSpellClickUnitRefLikeCpp::Owner)
            {
                match super::execute_represented_spell_click_clickee_caster_like_cpp(
                    host,
                    creature_guid,
                    cast,
                    player_guid,
                    clickee_owner_guid,
                    creature_spawn_catalogs,
                    item_guid_generator,
                )
                .await
                {
                    RepresentedSpellClickClickeeCasterOutcomeLikeCpp::Executed => {
                        outcome.executed_casts += 1;
                    }
                    RepresentedSpellClickClickeeCasterOutcomeLikeCpp::UnsupportedCaster => {
                        outcome.skipped_unrepresented_caster += 1;
                    }
                    RepresentedSpellClickClickeeCasterOutcomeLikeCpp::UnsupportedTarget => {
                        outcome.skipped_unrepresented_target += 1;
                    }
                    RepresentedSpellClickClickeeCasterOutcomeLikeCpp::UnsupportedOriginalCaster => {
                        outcome.skipped_unrepresented_original_caster += 1;
                    }
                    RepresentedSpellClickClickeeCasterOutcomeLikeCpp::Failed => {
                        outcome.failed_casts += 1;
                    }
                }
                continue;
            }
            let Ok(spell_id) = i32::try_from(cast.spell_id) else {
                outcome.failed_casts += 1;
                continue;
            };
            let Some(cast_id) = host.next_represented_spell_cast_guid_like_cpp(spell_id) else {
                outcome.failed_casts += 1;
                continue;
            };
            let mut metadata = wow_entities::SpellCastMetadata {
                caster_guid_override: Some(creature_guid),
                original_caster_guid: orig_caster_guid,
                ..wow_entities::SpellCastMetadata::default()
            };
            if host
                .hub_ref()
                .catalogs
                .spell_store()
                .is_some_and(|store| {
                    store.contains_spell_info_exact_like_cpp(cast.spell_id, map_difficulty_id)
                })
            {
                metadata.actual_spell_difficulty_id_like_cpp = Some(map_difficulty_id);
            }
            let result =
                crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    spell_id,
                    target_guid,
                    cast_id,
                    wow_packet::packets::spell::SpellCastVisual::default(),
                    SpellTargetData {
                        flags: 0x2,
                        unit: target_guid,
                        item: ObjectGuid::EMPTY,
                        ..SpellTargetData::default()
                    },
                    metadata,
                )
                .await;
            if result.is_ok() {
                outcome.executed_casts += 1;
            } else {
                outcome.failed_casts += 1;
            }
            continue;
        }
        if cast.caster != RepresentedSpellClickUnitRefLikeCpp::Clicker {
            outcome.skipped_unrepresented_caster += 1;
            continue;
        }

        let Ok(spell_id) = i32::try_from(cast.spell_id) else {
            outcome.failed_casts += 1;
            continue;
        };
        let Some(cast_id) = host.next_represented_spell_cast_guid_like_cpp(spell_id) else {
            outcome.failed_casts += 1;
            continue;
        };
        let mut metadata = wow_entities::SpellCastMetadata {
            original_caster_guid: orig_caster_guid,
            ..wow_entities::SpellCastMetadata::default()
        };
        if host
            .hub_ref()
            .catalogs
            .spell_store()
            .is_some_and(|store| {
                store.contains_spell_info_exact_like_cpp(cast.spell_id, map_difficulty_id)
            })
        {
            metadata.actual_spell_difficulty_id_like_cpp = Some(map_difficulty_id);
        }

        let result =
            crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                spell_id,
                target_guid,
                cast_id,
                wow_packet::packets::spell::SpellCastVisual::default(),
                SpellTargetData {
                    flags: 0x2,
                    unit: target_guid,
                    item: ObjectGuid::EMPTY,
                    ..SpellTargetData::default()
                },
                metadata,
            )
            .await;
        if result.is_ok() {
            outcome.executed_casts += 1;
        } else {
            outcome.failed_casts += 1;
        }
    }

    if plan.ai_on_spell_click_unrepresented {
        let has_unrepresented_or_failed_casts = outcome.skipped_unrepresented_caster > 0
            || outcome.skipped_unrepresented_target > 0
            || outcome.skipped_unrepresented_original_caster > 0
            || outcome.failed_casts > 0;
        if outcome.executed_casts > 0 {
            let represented = if host
                .core_mut()
                .mutate_world_creature(creature_guid, |creature| {
                    creature.record_ai_spell_click_inform(player_guid, true);
                })
                .is_some()
            {
                true
            } else {
                host.core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(creature_guid, |creature| {
                        creature.record_ai_spell_click_inform(player_guid, true);
                    })
                    .is_some()
            };
            outcome.ai_on_spell_click_represented = represented;
            outcome.ai_on_spell_click_unrepresented =
                !represented || has_unrepresented_or_failed_casts;
        } else {
            outcome.ai_on_spell_click_unrepresented = true;
        }
    }

    outcome
}
