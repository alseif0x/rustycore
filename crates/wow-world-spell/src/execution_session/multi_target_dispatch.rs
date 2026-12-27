// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Multi-target direct spell-effect fan-out (`Spell::DoEffectOnLaunchTarget` /
//! `Spell::HandleEffects`, `Spell.cpp:8289-8361`) with C++ 3.4.3 player AoE damage
//! cap (`AOE_DAMAGE_TARGET_CAP = 20`) and chain-jump `EffectChainAmplitude` decay.

use wow_core::ObjectGuid;
use wow_data::spell::{attributes, spell_effect_types};
use wow_entities::SpellCastMetadata;
use wow_packet::packets::spell::SpellTargetData;

use super::area_targets::{ResolvedEffectUnitTargetLikeCpp, scale_multi_target_amount_like_cpp};
use super::{
    SpellExecutionHostLikeCpp, apply_energize_effect_like_cpp, apply_heal_from_caster_like_cpp,
    apply_heal_max_health_like_cpp, apply_heal_pct_like_cpp, apply_health_leech_like_cpp,
    apply_power_drain_effect_like_cpp, power_drain_pre_scaled_damage_like_cpp,
    represented_spell_damage_bonus_done_like_cpp, represented_spell_healing_bonus_done_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

/// Execute one direct spell effect across a multi-target resolved unit list.
/// Returns `(proc_damage_dealt, proc_heal_dealt)` accumulated across all hit targets.
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_multi_target_direct_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    spell_difficulty_id: u8,
    cast_id: ObjectGuid,
    spell_visual_id: u32,
    caster_guid: ObjectGuid,
    direct_effect_type: u32,
    direct_effect_index: u32,
    direct_effect_base_points: i32,
    direct_effect_misc_value_1: i32,
    direct_effect_bonus_coefficient_from_ap: f32,
    direct_effect_amplitude: f32,
    direct_effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
    last_weapon_damage_effect_index: Option<u32>,
    targets: &[ResolvedEffectUnitTargetLikeCpp],
    script_state: &mut crate::spell_scripts::SpellCastScriptStateLikeCpp,
) -> Result<(u32, u32, bool), &'static str> {
    if targets.is_empty() {
        return Ok((0, 0, false));
    }
    let is_player_caster = caster_guid.is_player();
    let target_count = targets.len();
    let is_aoe_cap_eligible = is_player_caster && {
        let is_chain = spell_info
            .effects()
            .iter()
            .find(|e| e.effect_index == direct_effect_index)
            .is_some_and(|e| e.chain_targets > 1);
        let treat_as_aoe = {
            let hub = host.hub_ref();
            let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
            hub.catalogs.spell_store().is_some_and(|s| {
                s.misc_attributes_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    difficulties,
                )
                .is_some_and(|a| {
                    a[5] & attributes::SPELL_ATTR5_TREAT_AS_AREA_EFFECT != 0
                        || a[7] & attributes::SPELL_ATTR7_TREAT_AS_NPC_AOE != 0
                })
            })
        };
        !is_chain || treat_as_aoe
    };

    let mut total_damage: u32 = 0;
    let mut total_heal: u32 = 0;
    let mut did_dispel = false;

    for target in targets {
        let t_guid = target.guid;
        let chain_mult = target.chain_multiplier;
        let (prevent_default, direct_effect_base_points) =
            super::execution_effects_batches::run_direct_effect_spell_script_hooks_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                spell_id,
                direct_effect_index,
                caster_guid,
                t_guid,
                direct_effect_base_points,
                metadata.proc_chain_length_like_cpp,
                script_state,
            )
            .await;
        if prevent_default {
            continue;
        }
        match direct_effect_type {
            x if x == spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE => {
                if let Ok(base_damage) = u32::try_from(direct_effect_base_points) {
                    let bonus_damage = represented_spell_damage_bonus_done_like_cpp(
                        host,
                        spell_id,
                        direct_effect_index,
                        caster_guid,
                        t_guid,
                        spell_info.effect_bonus_coefficient,
                        direct_effect_bonus_coefficient_from_ap,
                        base_damage,
                    );
                    let bonus_damage = crate::spell_scripts::run_session_calc_value_hook_like_cpp(
                        host.core(),
                        host.hub_ref()
                            .catalogs
                            .spell_catalogs
                            .spell_script_names_store_like_cpp()
                            .map(AsRef::as_ref),
                        crate::spell_scripts::SpellHookKindLikeCpp::CalcDamage,
                        spell_id,
                        direct_effect_index,
                        caster_guid,
                        t_guid,
                        bonus_damage,
                    );
                    let scaled = scale_multi_target_amount_like_cpp(
                        bonus_damage,
                        chain_mult,
                        target_count,
                        is_aoe_cap_eligible,
                    );
                    if scaled > 0 {
                        host.apply_damage_from_caster_like_cpp(
                            item_guid_generator,
                            Some(spell_id),
                            caster_guid,
                            t_guid,
                            scaled,
                            cast_id,
                            spell_visual_id,
                        )
                        .await?;
                        total_damage = total_damage.saturating_add(scaled);
                    }
                }
            }
            x if super::class_effects::is_weapon_damage_effect_like_cpp(x) => {
                if Some(direct_effect_index) == last_weapon_damage_effect_index {
                    let dealt = super::class_effects::apply_weapon_damage_effects_scaled_like_cpp(
                        host,
                        item_guid_generator,
                        spell_info,
                        spell_id,
                        direct_effect_index,
                        direct_effect_bonus_coefficient_from_ap,
                        caster_guid,
                        t_guid,
                        cast_id,
                        spell_visual_id,
                        metadata,
                        chain_mult,
                        target_count,
                        is_aoe_cap_eligible,
                    )
                    .await?;
                    total_damage = total_damage.saturating_add(dealt);
                }
            }
            x if x == spell_effect_types::SPELL_EFFECT_HEAL => {
                if let Ok(base_heal) = u32::try_from(direct_effect_base_points) {
                    let bonus_heal = represented_spell_healing_bonus_done_like_cpp(
                        host,
                        spell_id,
                        caster_guid,
                        t_guid,
                        spell_info.effect_bonus_coefficient,
                        direct_effect_bonus_coefficient_from_ap,
                        base_heal,
                    );
                    let scaled = scale_multi_target_amount_like_cpp(
                        bonus_heal,
                        chain_mult,
                        target_count,
                        false,
                    );
                    if scaled > 0 {
                        apply_heal_from_caster_like_cpp(
                            host,
                            Some(spell_id),
                            caster_guid,
                            t_guid,
                            scaled,
                        )
                        .await?;
                        total_heal = total_heal.saturating_add(scaled.max(1));
                    }
                }
            }
            x if x == spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                if let Ok(base_heal) = u32::try_from(direct_effect_base_points) {
                    let scaled = scale_multi_target_amount_like_cpp(
                        base_heal,
                        chain_mult,
                        target_count,
                        false,
                    );
                    if scaled > 0 {
                        apply_heal_from_caster_like_cpp(
                            host,
                            Some(spell_id),
                            caster_guid,
                            t_guid,
                            scaled,
                        )
                        .await?;
                        total_heal = total_heal.saturating_add(scaled.max(1));
                    }
                }
            }
            x if x == spell_effect_types::SPELL_EFFECT_HEAL_MAX_HEALTH => {
                apply_heal_max_health_like_cpp(
                    host,
                    spell_id,
                    direct_effect_base_points,
                    caster_guid,
                    t_guid,
                )
                .await?;
                total_heal = total_heal.saturating_add(1);
            }
            x if x == spell_effect_types::SPELL_EFFECT_HEAL_PCT => {
                apply_heal_pct_like_cpp(
                    host,
                    spell_id,
                    direct_effect_base_points,
                    caster_guid,
                    t_guid,
                )
                .await?;
                total_heal = total_heal.saturating_add(1);
            }
            x if x == spell_effect_types::SPELL_EFFECT_ENERGIZE => {
                apply_energize_effect_like_cpp(
                    host,
                    spell_id,
                    caster_guid,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    t_guid,
                    false,
                );
            }
            x if x == spell_effect_types::SPELL_EFFECT_ENERGIZE_PCT => {
                apply_energize_effect_like_cpp(
                    host,
                    spell_id,
                    caster_guid,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    t_guid,
                    true,
                );
            }
            x if x == spell_effect_types::SPELL_EFFECT_POWER_DRAIN
                || x == spell_effect_types::SPELL_EFFECT_POWER_BURN =>
            {
                let drain_damage = power_drain_pre_scaled_damage_like_cpp(
                    host,
                    spell_id,
                    direct_effect_index,
                    caster_guid,
                    t_guid,
                    spell_info.effect_bonus_coefficient,
                    direct_effect_bonus_coefficient_from_ap,
                    direct_effect_base_points,
                );
                apply_power_drain_effect_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    spell_id,
                    x,
                    drain_damage,
                    direct_effect_misc_value_1,
                    t_guid,
                    x == spell_effect_types::SPELL_EFFECT_POWER_BURN,
                    direct_effect_amplitude,
                    cast_id,
                    spell_visual_id,
                )
                .await;
            }
            x if x == spell_effect_types::SPELL_EFFECT_HEALTH_LEECH => {
                apply_health_leech_like_cpp(
                    host,
                    item_guid_generator,
                    spell_id,
                    direct_effect_base_points,
                    t_guid,
                )
                .await?;
            }
            x if x == spell_effect_types::SPELL_EFFECT_DISPEL => {
                if crate::apply_dispel_effect_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    spell_id,
                    caster_guid,
                    t_guid,
                    u32::try_from(direct_effect_misc_value_1).unwrap_or(0),
                    direct_effect_base_points,
                    spell_difficulty_id,
                    false,
                )
                .await
                    > 0
                {
                    did_dispel = true;
                }
            }
            x if x == spell_effect_types::SPELL_EFFECT_INTERRUPT_CAST => {
                let _ = super::class_effects::apply_interrupt_cast_effect_like_cpp(
                    host,
                    spell_id,
                    direct_effect_base_points,
                    caster_guid,
                    t_guid,
                    spell_difficulty_id,
                );
            }
            x if x == spell_effect_types::SPELL_EFFECT_KNOCK_BACK
                || x == spell_effect_types::SPELL_EFFECT_KNOCK_BACK_DEST =>
            {
                let _ = super::class_effects::apply_knock_back_effect_like_cpp(
                    host,
                    x,
                    direct_effect_misc_value_1,
                    direct_effect_base_points,
                    caster_guid,
                    t_guid,
                    direct_effect_target_data,
                    fallback_target_data,
                );
            }
            _ => {}
        }
    }

    Ok((total_damage, total_heal, did_dispel))
}
