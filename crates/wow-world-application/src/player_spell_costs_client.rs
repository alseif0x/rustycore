// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Client-cast reagent validation, consumption, and cooldown application.

use super::*;

/// Check reagents and currency costs for a normal client cast during prepare.
/// Sends `SMSG_CAST_FAILED(Reagents)` and returns `false` on shortage; passes
/// through when synthetic unit-test fixtures omit cast-cost or inventory stores.
pub fn check_client_reagents_like_cpp<H>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    cast_id: ObjectGuid,
    visual: &wow_packet::packets::spell::SpellCastVisual,
    mut metadata: SpellCastMetadata,
) -> bool
where
    H: SpellExecutionHostLikeCpp,
{
    metadata
        .actual_spell_difficulty_id_like_cpp
        .get_or_insert_with(|| host.core().current_map_difficulty_id_like_cpp());
    match wow_world_spell::server_normal_cost_result_like_cpp(
        server_normal_cast_cost_facts_like_cpp(host, spell_info, metadata),
    ) {
        wow_world_spell::ServerNormalCostResultLikeCpp::Affordable
        | wow_world_spell::ServerNormalCostResultLikeCpp::Unavailable(_) => true,
        wow_world_spell::ServerNormalCostResultLikeCpp::MissingReagent(item_id) => {
            host.send_packet(&wow_packet::packets::spell::CastFailed {
                cast_id,
                spell_id: spell_info.spell_id,
                visual: visual.clone(),
                reason: wow_constants::SpellCastResult::Reagents as i32,
                fail_arg1: item_id as i32,
                fail_arg2: 0,
            });
            false
        }
        wow_world_spell::ServerNormalCostResultLikeCpp::MissingCurrency(currency_id) => {
            host.send_packet(&wow_packet::packets::spell::CastFailed {
                cast_id,
                spell_id: spell_info.spell_id,
                visual: visual.clone(),
                reason: wow_constants::SpellCastResult::Reagents as i32,
                fail_arg1: -1,
                fail_arg2: i32::from(currency_id),
            });
            false
        }
    }
}

/// Re-check and atomically debit reagent/currency costs for a normal client cast
/// immediately before `SMSG_SPELL_GO`.
pub fn take_client_reagents_like_cpp<H>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    cast_id: ObjectGuid,
    visual: &wow_packet::packets::spell::SpellCastVisual,
    mut metadata: SpellCastMetadata,
) -> bool
where
    H: SpellExecutionHostLikeCpp + ItemSessionHostLikeCpp + QuestItemStorageHostLikeCpp,
{
    metadata
        .actual_spell_difficulty_id_like_cpp
        .get_or_insert_with(|| host.core().current_map_difficulty_id_like_cpp());
    let cost_plan = match wow_world_spell::server_normal_cost_plan_like_cpp(
        server_normal_cast_cost_facts_like_cpp(host, spell_info, metadata),
    ) {
        Ok(plan) => plan,
        Err(wow_world_spell::ServerNormalCostResultLikeCpp::MissingReagent(item_id)) => {
            host.send_packet(&wow_packet::packets::spell::CastFailed {
                cast_id,
                spell_id: spell_info.spell_id,
                visual: visual.clone(),
                reason: wow_constants::SpellCastResult::Reagents as i32,
                fail_arg1: item_id as i32,
                fail_arg2: 0,
            });
            return false;
        }
        Err(wow_world_spell::ServerNormalCostResultLikeCpp::MissingCurrency(currency_id)) => {
            host.send_packet(&wow_packet::packets::spell::CastFailed {
                cast_id,
                spell_id: spell_info.spell_id,
                visual: visual.clone(),
                reason: wow_constants::SpellCastResult::Reagents as i32,
                fail_arg1: -1,
                fail_arg2: i32::from(currency_id),
            });
            return false;
        }
        Err(wow_world_spell::ServerNormalCostResultLikeCpp::Affordable) => return true,
        Err(wow_world_spell::ServerNormalCostResultLikeCpp::Unavailable(reason)) => {
            tracing::debug!(
                spell_id = spell_info.spell_id,
                reason,
                "take_client_reagents_like_cpp skipped: cast-cost authority unavailable"
            );
            return true;
        }
    };

    if cost_plan.reagent_debits.is_empty() && cost_plan.currency_debits.is_empty() {
        return true;
    }

    let preflight_ok = host
        .core()
        .with_owned_player_like_cpp(|player| {
            player
                .plan_spell_cast_resource_debits_like_cpp(
                    &cost_plan.reagent_debits,
                    &cost_plan.currency_debits,
                )
                .is_some()
        })
        .unwrap_or(false);
    if !preflight_ok {
        tracing::debug!(
            spell_id = spell_info.spell_id,
            "take_client_reagents_like_cpp skipped: player resource debit preflight unavailable"
        );
        return true;
    }

    for &(entry_id, amount) in &cost_plan.reagent_debits {
        let mut remaining = amount;
        while remaining != 0 {
            let Some(action) = host
                .core()
                .with_owned_player_like_cpp(|player| {
                    player.plan_spell_cast_reagent_step_like_cpp(entry_id, remaining)
                })
                .flatten()
            else {
                break;
            };
            if action.destroys_stack() {
                let _ = remove_item_obtain_auras_like_cpp(host, action.entry_id());
                let _ =
                    remove_item_looted_aura_like_cpp(host, action.entry_id(), action.item_guid());
            }
            if host
                .core()
                .with_owned_player_mut_like_cpp(|player| {
                    player.apply_spell_cast_reagent_step_like_cpp(action)
                })
                .flatten()
                .is_none()
            {
                break;
            }
            if action.destroys_stack() {
                let _ = host.apply_inventory_item_remove_side_effects_like_cpp(
                    action.bag(),
                    action.slot(),
                    action.item_guid(),
                    &[],
                );
            }
            let _ = host.apply_quest_item_removed_like_cpp(entry_id);
            if action.destroys_stack() {
                wow_world_inventory::VendorSessionHostLikeCpp::sync_player_registry_state_like_cpp(
                    host,
                );
            }
            publish_spell_cost_item_step_like_cpp(host, action);
            remaining -= action.removed_count();
        }
    }

    for &(currency_id, amount) in &cost_plan.currency_debits {
        let Some(action) = host
            .core()
            .with_owned_player_like_cpp(|player| {
                player.plan_spell_cast_currency_debit_like_cpp(currency_id, amount)
            })
            .flatten()
        else {
            continue;
        };
        if host
            .core()
            .with_owned_player_mut_like_cpp(|player| {
                player.apply_spell_cast_currency_debit_like_cpp(action)
            })
            .flatten()
            .is_none()
        {
            continue;
        }
        if let Ok(change) = i32::try_from(action.amount()) {
            let (quest_state, _) = host.split_quest_state_mut();
            quest_state.enqueue_represented_quest_objective_progress_like_cpp(
                RepresentedQuestObjectiveProgressEventLikeCpp::CurrencyChanged {
                    currency_id,
                    change: -change,
                },
            );
        }
        host.send_packet(&wow_packet::packets::misc::SetCurrency::spell_loss(
            action.currency_id() as i32,
            action.remaining_quantity() as i32,
            action.amount() as i32,
        ));
    }

    true
}

/// Apply native `SpellHistory` per-spell cooldown, category cooldown, or charge
/// consumption for a completed normal client cast. Returns `false` when full
/// DB2 cooldown/category catalogs or canonical `SpellHistory` are unavailable
/// (allowing legacy unit-test fixtures to fall back to `recovery_time_ms`).
pub fn apply_client_spell_cooldown_like_cpp<H>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    mut metadata: SpellCastMetadata,
) -> bool
where
    H: SpellExecutionHostLikeCpp,
{
    metadata
        .actual_spell_difficulty_id_like_cpp
        .get_or_insert_with(|| host.core().current_map_difficulty_id_like_cpp());
    let Some(facts) = server_normal_cooldown_facts_like_cpp(host, spell_info, metadata) else {
        return false;
    };
    let Ok(plan) = wow_world_spell::server_normal_cooldown_plan_like_cpp(facts) else {
        return false;
    };
    let requires_charges = matches!(
        plan.mutation,
        ServerNormalCooldownMutationLikeCpp::ConsumeCharge { .. }
    );
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let Some((ok, applied_caster)) = host.core().with_owned_player_mut_like_cpp(|player| {
        let caster = player.guid();
        let history = &mut player.unit_mut().subsystems_mut().spells.history;
        if !history.cooldowns_loaded || (requires_charges && !history.charges_loaded) {
            return (false, None);
        }
        if matches!(plan.mutation, ServerNormalCooldownMutationLikeCpp::None) {
            return (true, None);
        }
        let applied =
            wow_world_spell::apply_server_normal_cooldown_plan_like_cpp(history, plan, now_ms);
        (applied, applied.then_some(caster))
    }) else {
        return false;
    };
    if let Some(caster) = applied_caster {
        send_modified_spell_cooldown_if_needed_like_cpp(host, caster, plan.mutation);
    }
    ok
}
