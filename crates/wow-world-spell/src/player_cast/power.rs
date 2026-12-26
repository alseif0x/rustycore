//! Canonical resource checks and consumption for represented cast execution.

use crate::SessionSpellState;
use num_traits::FromPrimitive;
use std::sync::OnceLock;
use tracing::info;
use wow_constants::{PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_packet::packets::spell::{CastFailed, SpellCastVisual};
use wow_world_core::session::{HubMut, game_time_ms_like_cpp};

use super::dk_rune_costs::{
    CLASS_DEATH_KNIGHT_LIKE_CPP, check_dk_rune_costs_like_cpp,
    convert_rune_packet_from_result_like_cpp, is_rune_power_type_like_cpp,
    take_dk_rune_power_like_cpp,
};
use super::power_cost::{
    PlayerPowerCostCatalogsLikeCpp, calc_player_spell_power_costs_like_cpp,
    check_player_spell_power_costs_like_cpp,
};

fn check_player_spell_power_and_dk_runes_like_cpp(
    player: &wow_entities::Player,
    power_costs: &[wow_data::SpellPowerCostLikeCpp],
) -> Result<(), SpellCastResult> {
    if player.unit().data().class_id == CLASS_DEATH_KNIGHT_LIKE_CPP && player.dk_runes().is_some() {
        let non_rune_costs: Vec<_> = power_costs
            .iter()
            .copied()
            .filter(|cost| !is_rune_power_type_like_cpp(cost.power_type))
            .collect();
        check_player_spell_power_costs_like_cpp(player, &non_rune_costs)?;
        check_dk_rune_costs_like_cpp(player, power_costs)?;
        return Ok(());
    }
    check_player_spell_power_costs_like_cpp(player, power_costs)
}

const SPELL_POWER_TRACE_ENV_LIKE_CPP: &str = "RUSTYCORE_SPELL_POWER_TRACE";

fn spell_power_trace_enabled_like_cpp() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var(SPELL_POWER_TRACE_ENV_LIKE_CPP)
            .map(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
            .unwrap_or(false)
    })
}

fn player_power_cost_catalogs_like_cpp<'a>(
    hub: &'a HubMut<'_>,
) -> PlayerPowerCostCatalogsLikeCpp<'a> {
    PlayerPowerCostCatalogsLikeCpp {
        spell_store: hub.catalogs.spell_store().map(AsRef::as_ref),
        difficulty_store: hub.catalogs.difficulty_store().map(AsRef::as_ref),
        class_options: hub
            .catalogs
            .spell_catalogs
            .spell_class_options_store()
            .map(AsRef::as_ref),
        shapeshift_forms: hub
            .catalogs
            .spell_catalogs
            .spell_shapeshift_form_store()
            .map(AsRef::as_ref),
        power_types: hub.catalogs.power_type_store_like_cpp(),
    }
}

fn snapshot_player_power_rows_like_cpp(
    player: &wow_entities::Player,
    power_costs: &[wow_data::SpellPowerCostLikeCpp],
) -> Vec<(i8, i32, i32)> {
    power_costs
        .iter()
        .filter_map(|cost| {
            if cost.power_type == PowerType::Health as i8 {
                return Some((
                    cost.power_type,
                    player.unit().data().health.min(i32::MAX as u64) as i32,
                    player.unit().data().max_health.min(i32::MAX as u64) as i32,
                ));
            }
            let power_type = PowerType::from_i8(cost.power_type)?;
            Some((
                cost.power_type,
                player.get_power(power_type),
                player.get_max_power(power_type),
            ))
        })
        .collect()
}

impl SessionSpellState {
    fn spell_power_cost_snapshot_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        spell_info: &wow_data::SpellInfo,
        cast_id: ObjectGuid,
        spell_id: i32,
        phase: &'static str,
    ) -> Option<(
        i32,
        Vec<wow_data::SpellPowerCostLikeCpp>,
        Vec<(i8, i32, i32)>,
        Result<(), SpellCastResult>,
    )> {
        let trace_spell_power = spell_power_trace_enabled_like_cpp();
        let difficulty = hub.core.current_map_difficulty_id_like_cpp();
        let school_mask = hub.catalogs.spell_school_mask_for_difficulty_like_cpp(
            spell_info.spell_id.max(0) as u32,
            difficulty,
        ) as i32;
        let catalogs = player_power_cost_catalogs_like_cpp(hub);
        let Some((caster_create_mana, power_costs, before_power, check_result)) =
            hub.core.mutate_canonical_player_like_cpp(|player| {
                let caster_create_mana = player.unit().get_create_mana_like_cpp();
                let power_costs = if crate::override_spell_ignores_power_cost_like_cpp(
                    player,
                    spell_info.spell_id,
                    difficulty,
                    catalogs.spell_store,
                    catalogs.difficulty_store,
                ) {
                    Vec::new()
                } else {
                    calc_player_spell_power_costs_like_cpp(
                        player,
                        spell_info,
                        difficulty,
                        school_mask,
                        catalogs,
                    )
                };
                let check_result =
                    check_player_spell_power_and_dk_runes_like_cpp(player, &power_costs);
                let before_power = snapshot_player_power_rows_like_cpp(player, &power_costs);
                (caster_create_mana, power_costs, before_power, check_result)
            })
        else {
            if trace_spell_power {
                info!(
                    "RUST_SPELL_POWER_COST phase={} spell_id={} spell_info_id={} cast_id={:?} result=no_canonical_player rows={:?}",
                    phase, spell_id, spell_info.spell_id, cast_id, spell_info.power_costs
                );
            }
            return None;
        };

        if trace_spell_power {
            info!(
                "RUST_SPELL_POWER_COST phase={} spell_id={} spell_info_id={} cast_id={:?} base_mana={} rows={:?} calculated_costs={:?} before_power={:?}",
                phase,
                spell_id,
                spell_info.spell_id,
                cast_id,
                caster_create_mana,
                spell_info.power_costs,
                power_costs,
                before_power
            );
        }

        Some((caster_create_mana, power_costs, before_power, check_result))
    }

    fn send_spell_power_failed_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        cast_id: ObjectGuid,
        spell_id: i32,
        visual: &SpellCastVisual,
        reason: SpellCastResult,
    ) {
        hub.core.send_packet(&CastFailed {
            cast_id,
            spell_id,
            visual: visual.clone(),
            reason: reason as i32,
            fail_arg1: 0,
            fail_arg2: 0,
        });
    }

    pub fn check_spell_power_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        spell_info: &wow_data::SpellInfo,
        cast_id: ObjectGuid,
        spell_id: i32,
        visual: &SpellCastVisual,
    ) -> bool {
        let trace_spell_power = spell_power_trace_enabled_like_cpp();
        let Some((caster_create_mana, power_costs, before_power, check_result)) =
            self.spell_power_cost_snapshot_like_cpp(hub, spell_info, cast_id, spell_id, "check")
        else {
            if spell_info.power_costs.is_empty() {
                return true;
            }
            self.send_spell_power_failed_like_cpp(
                hub,
                cast_id,
                spell_id,
                visual,
                SpellCastResult::NoPower,
            );
            return false;
        };

        if power_costs.is_empty() {
            if trace_spell_power {
                info!(
                    "RUST_SPELL_POWER_COST phase=check spell_id={} cast_id={:?} result=no_represented_cost base_mana={}",
                    spell_id, cast_id, caster_create_mana
                );
            }
            return true;
        }

        if let Err(reason) = check_result {
            if trace_spell_power {
                info!(
                    "RUST_SPELL_POWER_COST phase=check spell_id={} cast_id={:?} result={:?} costs={:?} before_power={:?}",
                    spell_id, cast_id, reason, power_costs, before_power
                );
            }
            self.send_spell_power_failed_like_cpp(hub, cast_id, spell_id, visual, reason);
            return false;
        }

        true
    }

    pub fn take_spell_power_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
        spell_info: &wow_data::SpellInfo,
        cast_id: ObjectGuid,
        spell_id: i32,
        visual: &SpellCastVisual,
    ) -> bool {
        self.last_taken_power_costs_like_cpp = wow_entities::SpellConsumedPowerCostsLikeCpp::default();
        let trace_spell_power = spell_power_trace_enabled_like_cpp();
        let Some((caster_create_mana, power_costs, before_power, check_result)) =
            self.spell_power_cost_snapshot_like_cpp(hub, spell_info, cast_id, spell_id, "take")
        else {
            if spell_info.power_costs.is_empty() {
                return true;
            }
            self.send_spell_power_failed_like_cpp(
                hub,
                cast_id,
                spell_id,
                visual,
                SpellCastResult::NoPower,
            );
            return false;
        };

        if power_costs.is_empty() {
            if trace_spell_power {
                info!(
                    "RUST_SPELL_POWER_COST phase=take spell_id={} cast_id={:?} result=no_represented_cost base_mana={}",
                    spell_id, cast_id, caster_create_mana
                );
            }
            return true;
        }

        if let Err(reason) = check_result {
            if trace_spell_power {
                info!(
                    "RUST_SPELL_POWER_COST phase=take spell_id={} cast_id={:?} result={:?} costs={:?} before_power={:?}",
                    spell_id, cast_id, reason, power_costs, before_power
                );
            }
            self.send_spell_power_failed_like_cpp(hub, cast_id, spell_id, visual, reason);
            return false;
        }

        let difficulty = hub.core.current_map_difficulty_id_like_cpp();
        let school_mask = hub.catalogs.spell_school_mask_for_difficulty_like_cpp(
            spell_info.spell_id.max(0) as u32,
            difficulty,
        ) as i32;
        let catalogs = player_power_cost_catalogs_like_cpp(hub);
        let outcome = hub.core.mutate_canonical_player_like_cpp(|player| {
            // The map update can change resources after the diagnostic snapshot.
            // Recompute and admit the complete debit under the same owner guard
            // as its writes; never launch from a stale successful power check.
            let power_costs = calc_player_spell_power_costs_like_cpp(
                player,
                spell_info,
                difficulty,
                school_mask,
                catalogs,
            );
            if let Err(reason) =
                check_player_spell_power_and_dk_runes_like_cpp(player, &power_costs)
            {
                return Err(reason);
            }
            let use_dk_rune_slots = player.unit().data().class_id == CLASS_DEATH_KNIGHT_LIKE_CPP
                && player.dk_runes().is_some();
            let mut consumed_snapshot = wow_entities::SpellConsumedPowerCostsLikeCpp::default();
            for cost in &power_costs {
                if cost.amount == 0 {
                    continue;
                }
                consumed_snapshot.push(cost.power_type, cost.amount);
                if use_dk_rune_slots && is_rune_power_type_like_cpp(cost.power_type) {
                    continue;
                }
                if cost.power_type == PowerType::Health as i8 {
                    let new_hp = (player.unit().data().health as i64)
                        .saturating_sub(i64::from(cost.amount))
                        .max(0) as u64;
                    player.unit_mut().set_health(new_hp);
                    continue;
                }
                let Some(power_type) = PowerType::from_i8(cost.power_type)
                    .filter(|&pt| !matches!(pt, PowerType::None | PowerType::Max))
                else {
                    continue;
                };
                let current = player.get_power(power_type);
                player
                    .unit_mut()
                    .set_power(power_type, current.saturating_sub(cost.amount).max(0));
            }
            let mut convert_packets = Vec::new();
            if use_dk_rune_slots
                && let Some(spend) = take_dk_rune_power_like_cpp(player, &power_costs, true, 0)?
                && let Some(snapshot) = player.dk_runes_data_snapshot_like_cpp()
            {
                for converted in spend.converted_runes {
                    convert_packets.push(convert_rune_packet_from_result_like_cpp(
                        snapshot.clone(),
                        converted,
                    ));
                }
            }
            // C++ `Spell::TakePower`: after paying a mana cost, mark the
            // MP5 regeneration interrupt start (`Spell.cpp:5444-5445`),
            // consumed by `Player::Regenerate`'s five-second rule.
            if power_costs
                .iter()
                .any(|cost| cost.power_type == PowerType::Mana as i8 && cost.amount != 0)
            {
                player
                    .unit_mut()
                    .set_mp5_regeneration_interrupt_start_like_cpp(game_time_ms_like_cpp());
            }
            let after_power = power_costs
                .iter()
                .filter_map(|cost| {
                    if cost.power_type == PowerType::Health as i8 {
                        return Some((
                            cost.power_type,
                            None,
                            player.unit().data().health.min(i32::MAX as u64) as i32,
                            player.unit().data().max_health.min(i32::MAX as u64) as i32,
                        ));
                    }
                    let power_type = PowerType::from_i8(cost.power_type)?;
                    Some((
                        cost.power_type,
                        player.unit().get_power_index(power_type),
                        player.get_power(power_type),
                        player.get_max_power(power_type),
                    ))
                })
                .collect::<Vec<_>>();
            Ok((
                player.values_update(true),
                after_power,
                consumed_snapshot,
                convert_packets,
            ))
        });
        match outcome {
            Some(Ok((update, after_power, consumed_snapshot, convert_packets))) => {
                self.last_taken_power_costs_like_cpp = consumed_snapshot;
                #[cfg(any(test, feature = "test-fixtures"))]
                for (_, slot, current, max) in &after_power {
                    if let Some(slot) = slot {
                        hub.set_represented_player_power_slot_like_cpp(
                            *slot,
                            *current,
                            Some(*max),
                        );
                    }
                }
                if trace_spell_power {
                    info!(
                        "RUST_SPELL_POWER_COST phase=take spell_id={} cast_id={:?} result=deducted costs={:?} before_power={:?} after_power={:?}",
                        spell_id, cast_id, power_costs, before_power, after_power
                    );
                }
                hub.core.send_player_values_update_like_cpp(&update);
                for convert_pkt in &convert_packets {
                    hub.core.send_packet_realm(convert_pkt);
                }
            }
            Some(Err(reason)) => {
                if trace_spell_power {
                    info!(
                        "RUST_SPELL_POWER_COST phase=take spell_id={} cast_id={:?} result=rejected_at_canonical_debit({:?}) costs={:?}",
                        spell_id, cast_id, reason, power_costs
                    );
                }
                self.send_spell_power_failed_like_cpp(hub, cast_id, spell_id, visual, reason);
                return false;
            }
            None => {
                if trace_spell_power {
                    info!(
                        "RUST_SPELL_POWER_COST phase=take spell_id={} cast_id={:?} result=rejected_at_canonical_debit(no_player) costs={:?}",
                        spell_id, cast_id, power_costs
                    );
                }
                self.send_spell_power_failed_like_cpp(
                    hub,
                    cast_id,
                    spell_id,
                    visual,
                    SpellCastResult::NoPower,
                );
                return false;
            }
        }

        true
    }
}
