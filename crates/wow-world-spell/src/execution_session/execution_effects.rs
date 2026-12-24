// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Direct spell-effect dispatch phase extracted from `execution.rs`.

use super::*;

pub(super) struct DirectSpellEffectsContextLikeCpp<'a> {
    pub(super) item_guid_generator: &'a wow_core::ObjectGuidGenerator,
    pub(super) creature_spawn_catalogs: &'a CreatureSpawnCatalogsLikeCpp,
    pub(super) spell_id: i32,
    pub(super) target_guid: ObjectGuid,
    pub(super) cast_id: ObjectGuid,
    pub(super) target_data: &'a SpellTargetData,
    pub(super) metadata: SpellCastMetadata,
    pub(super) player_guid: ObjectGuid,
    pub(super) caster_guid: ObjectGuid,
    pub(super) effect_route_context: super::execution_support::SpellEffectRouteContextLikeCpp,
    pub(super) spell_info: &'a wow_data::SpellInfo,
    pub(super) effect_type: u32,
    pub(super) effect_base_points: i32,
    pub(super) spell_difficulty_id: u8,
    pub(super) effect_target_data_like_cpp: &'a [(u32, SpellTargetData)],
    pub(super) resolved_multi_targets: &'a super::area_targets::ResolvedMultiTargetsLikeCpp,
    pub(super) spell_visual_id: u32,
}

pub(super) fn execute_direct_spell_effects_like_cpp<'a, H: SpellExecutionHostLikeCpp>(
    host: &'a mut H,
    ctx: DirectSpellEffectsContextLikeCpp<'a>,
) -> Pin<Box<dyn Future<Output = Result<(u32, u32, bool), &'static str>> + Send + 'a>> {
    // Type-erase the direct-effect phase future so deep callers (such as
    // world-server session finalization) stay well within rustc's default
    // coroutine layout recursion depth.
    Box::pin(async move {
        let DirectSpellEffectsContextLikeCpp {
            item_guid_generator,
            creature_spawn_catalogs,
            spell_id,
            target_guid,
            cast_id,
            target_data,
            metadata,
            player_guid,
            caster_guid,
            effect_route_context,
            spell_info,
            effect_type,
            effect_base_points,
            spell_difficulty_id,
            effect_target_data_like_cpp,
            resolved_multi_targets,
            spell_visual_id,
        } = ctx;
        let direct_spell_effects_like_cpp: Vec<(u32, i32, u32, i32, i32, i32, f32, f32)> =
            if spell_info.effects().is_empty() {
                vec![(effect_type, effect_base_points, 0, 0, 0, 0, 0.0, 0.0)]
            } else {
                spell_info
                    .effects()
                    .iter()
                    .filter(|effect| effect.effect != 0)
                    .map(|effect| {
                        (
                            effect.effect,
                            effect.effect_base_points,
                            effect.effect_index,
                            effect.effect_misc_value_1,
                            effect.effect_misc_value_2,
                            effect.effect_trigger_spell,
                            effect.effect_bonus_coefficient_from_ap,
                            effect.effect_amplitude,
                        )
                    })
                    .collect()
            };
        // C++ owns one `Spell` object per cast, so `_executeLogEffects` starts
        // empty for it; the represented session reuses one accumulator.
        host.split_spell_state_mut()
            .0
            .clear_represented_spell_execute_log_effects_like_cpp();
        let mut proc_damage_dealt: u32 = 0;
        let mut proc_heal_dealt: u32 = 0;
        let mut proc_did_dispel = false;
        let last_weapon_damage_effect_index = direct_spell_effects_like_cpp
            .iter()
            .filter(|(eff, ..)| super::class_effects::is_weapon_damage_effect_like_cpp(*eff))
            .map(|(_, _, idx, ..)| *idx)
            .last();
        for (
            direct_effect_type,
            raw_direct_effect_base_points,
            direct_effect_index,
            direct_effect_misc_value_1,
            direct_effect_misc_value_2,
            direct_effect_trigger_spell,
            direct_effect_bonus_coefficient_from_ap,
            direct_effect_amplitude,
        ) in direct_spell_effects_like_cpp
        {
            let base_points_before_combo = if direct_effect_index == 0 {
                metadata
                    .triggered_effect_base_points_override_like_cpp
                    .unwrap_or(raw_direct_effect_base_points)
            } else {
                raw_direct_effect_base_points
            };
            let direct_effect_base_points =
                super::combo_and_duration::calc_combo_scaled_effect_base_points_like_cpp(
                    host, spell_info, spell_id, spell_difficulty_id, direct_effect_index,
                    base_points_before_combo, caster_guid, metadata,
                );
            let direct_effect_target_data = effect_target_data_like_cpp
                .iter()
                .find(|(effect_index, _)| *effect_index == direct_effect_index)
                .map(|(_, target_data)| target_data)
                .unwrap_or(target_data);
            if resolved_multi_targets.effect_is_multi_target(direct_effect_index) {
                let targets =
                    resolved_multi_targets.targets_for_effect(direct_effect_index, target_guid);
                let (d, h, disp) = super::multi_target_dispatch::execute_multi_target_direct_effect_like_cpp(
                    host, item_guid_generator, creature_spawn_catalogs, spell_info, spell_id,
                    spell_difficulty_id, cast_id, spell_visual_id, caster_guid,
                    direct_effect_type, direct_effect_index, direct_effect_base_points,
                    direct_effect_misc_value_1, direct_effect_bonus_coefficient_from_ap,
                    direct_effect_amplitude, direct_effect_target_data, target_data, metadata,
                    last_weapon_damage_effect_index, &targets,
                ).await?;
                proc_damage_dealt = proc_damage_dealt.saturating_add(d);
                proc_heal_dealt = proc_heal_dealt.saturating_add(h);
                proc_did_dispel |= disp;
                continue;
            }
            match direct_effect_type {
            // Explicit P2.196 contract (`SpellEffects.cpp:3164-3181`): route
            // `SPELL_EFFECT_ADD_COMBO_POINTS` ahead of `is_cpp_null_or_unused_noop`
            // so Rogue/Druid combo-point builders grant CP live (while `bp <= 0`
            // remains a no-op for source-inert fixtures).
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_ADD_COMBO_POINTS => {
                super::combo_and_duration::apply_add_combo_points_effect_like_cpp(
                    host,
                    spell_id,
                    direct_effect_base_points,
                    target_guid,
                    player_guid,
                );
            }
            x if wow_data::spell::spell_effect_types::is_cpp_null_or_unused_noop(x) => {}
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA => {
                if super::channel_and_missile::apply_persistent_area_aura_effect_like_cpp(
                    host,
                    &spell_info,
                    direct_effect_index,
                    spell_id,
                    cast_id,
                    caster_guid,
                    spell_visual_id,
                    direct_effect_target_data,
                    target_data,
                    spell_difficulty_id,
                ) {
                    host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
                        .await;
                }
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DISPEL => {
                let dispel_target = if target_guid.is_empty() { player_guid } else { target_guid };
                proc_did_dispel |= crate::apply_dispel_effect_like_cpp(
                    host, item_guid_generator, creature_spawn_catalogs, spell_id, caster_guid,
                    dispel_target, u32::try_from(direct_effect_misc_value_1).unwrap_or(0),
                    direct_effect_base_points, spell_difficulty_id, false,
                ).await > 0;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_INSTAKILL => {
                apply_instakill_like_cpp(host, item_guid_generator, spell_id, target_guid).await?;
            }
            x if x == super::resurrection_offer::SPELL_EFFECT_RESURRECT
                || x == super::resurrection_offer::SPELL_EFFECT_RESURRECT_NEW
                || x == super::resurrection_offer::SPELL_EFFECT_RESURRECT_WITH_AURA =>
            {
                if let Some(effect_info) = spell_info
                    .effects()
                    .iter()
                    .find(|effect| effect.effect_index == direct_effect_index)
                {
                    let hit_guid = if direct_effect_target_data.unit.is_empty() {
                        target_guid
                    } else {
                        direct_effect_target_data.unit
                    };
                    super::resurrection_offer::apply_resurrection_offer(
                        host,
                        creature_spawn_catalogs,
                        &spell_info,
                        effect_info,
                        caster_guid,
                        hit_guid,
                    );
                }
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL => {
                if let Ok(heal_amount) = u32::try_from(direct_effect_base_points)
                    && !super::totem_and_summon::is_creature_totem_immuned_to_effect_like_cpp(host, target_guid, spell_info, direct_effect_index)
                {
                    let heal_amount = represented_spell_healing_bonus_done_like_cpp(
                        host,
                        spell_id,
                        caster_guid,
                        target_guid,
                        spell_info.effect_bonus_coefficient,
                        direct_effect_bonus_coefficient_from_ap,
                        heal_amount,
                    );
                    apply_heal_from_caster_like_cpp(
                        host,
                        Some(spell_id),
                        caster_guid,
                        target_guid,
                        heal_amount,
                    )
                    .await?;
                    proc_heal_dealt = proc_heal_dealt.saturating_add(heal_amount.max(1));
                } else {
                    debug!(
                        account = host.core().account_id,
                        spell_id,
                        effect_index = direct_effect_index,
                        effect_base_points = direct_effect_base_points,
                        "Skipping SPELL_EFFECT_HEAL because C++ EffectHeal returns when damage < 0"
                    );
                }
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                if let Ok(heal_amount) = u32::try_from(direct_effect_base_points) {
                    apply_heal_from_caster_like_cpp(
                        host,
                        Some(spell_id),
                        caster_guid,
                        target_guid,
                        heal_amount,
                    )
                    .await?;
                    proc_heal_dealt = proc_heal_dealt.saturating_add(heal_amount.max(1));
                } else {
                    debug!(
                        account = host.core().account_id,
                        spell_id,
                        effect_index = direct_effect_index,
                        effect_base_points = direct_effect_base_points,
                        "Skipping SPELL_EFFECT_HEAL_MECHANICAL because C++ EffectHealMechanical returns when damage < 0"
                    );
                }
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL_MAX_HEALTH => {
                apply_heal_max_health_like_cpp(
                    host,
                    spell_id,
                    direct_effect_base_points,
                    caster_guid,
                    target_guid,
                )
                .await?;
                proc_heal_dealt = proc_heal_dealt.saturating_add(1);
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL_PCT => {
                apply_heal_pct_like_cpp(
                    host,
                    spell_id,
                    direct_effect_base_points,
                    caster_guid,
                    target_guid,
                )
                .await?;
                proc_heal_dealt = proc_heal_dealt.saturating_add(1);
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_ADD_EXTRA_ATTACKS => {
                apply_add_extra_attacks_effect_like_cpp(
                    host,
                    x,
                    direct_effect_base_points,
                    target_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_INEBRIATE => {
                super::class_effects::maybe_trigger_drunken_vomit_like_cpp(
                    host, item_guid_generator, creature_spawn_catalogs, player_guid,
                    target_guid, direct_effect_base_points, cast_id, metadata,
                ).await;
                apply_inebriate_effect_like_cpp(
                    host,
                    direct_effect_base_points,
                    target_guid,
                    metadata.cast_item_guid,
                    metadata.cast_item_entry,
                )?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_REPUTATION => {
                host.apply_reputation_effect_like_cpp(
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    target_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_POWER_DRAIN => {
                let drain_damage = power_drain_pre_scaled_damage_like_cpp(
                    host,
                    spell_id,
                    direct_effect_index,
                    caster_guid,
                    target_guid,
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
                    target_guid,
                    false,
                    direct_effect_amplitude,
                    cast_id,
                    spell_visual_id,
                )
                .await;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_ENERGIZE => {
                apply_energize_effect_like_cpp(
                    host,
                    spell_id,
                    caster_guid,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    target_guid,
                    false,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_ENERGIZE_PCT => {
                apply_energize_effect_like_cpp(
                    host,
                    spell_id,
                    caster_guid,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    target_guid,
                    true,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_POWER_BURN => {
                let burn_damage = power_drain_pre_scaled_damage_like_cpp(
                    host,
                    spell_id,
                    direct_effect_index,
                    caster_guid,
                    target_guid,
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
                    burn_damage,
                    direct_effect_misc_value_1,
                    target_guid,
                    true,
                    direct_effect_amplitude,
                    cast_id,
                    spell_visual_id,
                )
                .await;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_HEALTH_LEECH => {
                apply_health_leech_like_cpp(
                    host,
                    item_guid_generator,
                    spell_id,
                    direct_effect_base_points,
                    target_guid,
                )
                .await?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DUAL_WIELD => {
                apply_dual_wield_effect_like_cpp(host, target_guid)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_TITAN_GRIP => {
                apply_titan_grip_effect_like_cpp(host, direct_effect_misc_value_1)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_PARRY => {
                apply_parry_effect_like_cpp(host)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_BLOCK => {
                apply_block_effect_like_cpp(host)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_PROFICIENCY => {
                apply_proficiency_effect_like_cpp(host, spell_id)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DURABILITY_DAMAGE => {
                host.apply_durability_damage_effect_like_cpp(
                    x,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    target_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DURABILITY_DAMAGE_PCT => {
                host.apply_durability_damage_pct_effect_like_cpp(
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    target_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_GIVE_HONOR => {
                apply_give_honor_effect_like_cpp(host, direct_effect_base_points, target_guid)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_THREAT => {
                apply_threat_effect_like_cpp(host, direct_effect_base_points, target_guid)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DISTRACT => {
                apply_distract_effect_like_cpp(
                    host,
                    direct_effect_base_points,
                    target_guid,
                    direct_effect_target_data,
                )?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_MODIFY_THREAT_PERCENT => {
                apply_modify_threat_percent_effect_like_cpp(
                    host,
                    direct_effect_base_points,
                    target_guid,
                )?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_ATTACK_ME => {
                super::class_effects::maybe_trigger_hand_of_reckoning_damage_like_cpp(
                    host, item_guid_generator, creature_spawn_catalogs, spell_id,
                    caster_guid, target_guid, cast_id, direct_effect_target_data, metadata,
                ).await;
                apply_taunt_effect_like_cpp(
                    host,
                    spell_id,
                    target_guid,
                    true,
                    wow_entities::AuraCastProvenanceLikeCpp {
                        cast_id,
                        spell_visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
                        caster_level: None,
                    },
                )?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_MODIFY_COOLDOWN => {
                apply_modify_cooldown_effect_like_cpp(
                    host,
                    direct_effect_base_points,
                    direct_effect_trigger_spell,
                    target_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_MODIFY_CHARGES => {
                apply_modify_spell_charges_effect_like_cpp(
                    host,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    target_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_SANCTUARY => {
                apply_sanctuary_effect_like_cpp(host, target_guid)?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_SELF_RESURRECT => {
                apply_self_resurrect_effect_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    caster_guid,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                )
                .await?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_STUCK => {
                let trace = std::env::var_os("RUSTYCORE_DEATH_TIMER_TRACE").is_some();
                if trace {
                    tracing::info!(?caster_guid, spell_id, direct_effect_index, "RUST_STUCK direct_spell_effect_stuck_before_host");
                }
                let result = host
                    .apply_stuck_effect_like_cpp(item_guid_generator, creature_spawn_catalogs, caster_guid)
                    .await;
                if trace {
                    tracing::info!(?caster_guid, spell_id, direct_effect_index, ?result, "RUST_STUCK direct_spell_effect_stuck_after_host");
                }
                result?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_PLAY_MOVIE => {
                apply_play_movie_effect_like_cpp(host, target_guid, direct_effect_misc_value_1);
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DUEL => {
                host.apply_duel_effect_like_cpp(spell_id, direct_effect_misc_value_1, target_guid);
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DISMISS_PET => {
                apply_dismiss_pet_effect_like_cpp(host, target_guid);
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_FORCE_DESELECT => {
                host.apply_force_deselect_effect_like_cpp();
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_CHANGE_RAID_MARKER => {
                apply_change_raid_marker_effect_like_cpp(
                    host,
                    direct_effect_base_points,
                    direct_effect_target_data,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_LEARN_SPELL => {
                host.apply_learn_spell_effect_like_cpp(direct_effect_trigger_spell, target_guid)
                    .await;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_LEARN_TRANSMOG_SET => {
                apply_learn_transmog_set_effect_like_cpp(
                    host,
                    target_guid,
                    direct_effect_misc_value_1,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_UPGRADE_HEIRLOOM => {
                apply_upgrade_heirloom_effect_like_cpp(host, metadata);
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_UNCAGE_BATTLEPET => {
                wow_world_inventory::apply_uncage_battle_pet_effect_like_cpp(
                    host, spell_id, cast_id, metadata,
                )
                .await;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_GRANT_BATTLEPET_LEVEL => {
                wow_world_inventory::apply_grant_battle_pet_level_effect_like_cpp(
                    host,
                    metadata,
                    direct_effect_base_points as u16,
                )
                .await;
            }
            x if x
                == wow_data::spell::spell_effect_types::SPELL_EFFECT_GRANT_BATTLEPET_EXPERIENCE =>
            {
                wow_world_inventory::apply_grant_battle_pet_experience_effect_like_cpp(
                    host,
                    metadata,
                    direct_effect_base_points as u16,
                )
                .await;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_CHANGE_BATTLEPET_QUALITY
                || x == wow_data::spell::spell_effect_types::SPELL_EFFECT_PULL
                || x == wow_data::spell::spell_effect_types::SPELL_EFFECT_LEARN_TRANSMOG_ILLUSION
                || x == wow_data::spell::spell_effect_types::SPELL_EFFECT_TRADE_SKILL => {}
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_QUEST_COMPLETE => {
                host.apply_quest_complete_effect_like_cpp(
                    item_guid_generator,
                    target_guid,
                    direct_effect_misc_value_1,
                )
                .await?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_KILL_CREDIT => {
                apply_kill_credit_effect_like_cpp(
                    host,
                    item_guid_generator,
                    target_guid,
                    direct_effect_misc_value_1,
                    false,
                )
                .await?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_KILL_CREDIT2 => {
                apply_kill_credit_effect_like_cpp(
                    host,
                    item_guid_generator,
                    target_guid,
                    direct_effect_misc_value_1,
                    true,
                )
                .await?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE => {
                if let Ok(damage_amount) = u32::try_from(direct_effect_base_points) {
                    let damage_amount = represented_spell_damage_bonus_done_like_cpp(
                        host,
                        spell_id,
                        direct_effect_index,
                        caster_guid,
                        target_guid,
                        spell_info.effect_bonus_coefficient,
                        direct_effect_bonus_coefficient_from_ap,
                        damage_amount,
                    );
                    host.apply_damage_from_caster_like_cpp(
                        item_guid_generator,
                        Some(spell_id),
                        caster_guid,
                        target_guid,
                        damage_amount,
                        cast_id,
                        spell_visual_id,
                    )
                    .await?;
                    proc_damage_dealt = proc_damage_dealt.saturating_add(damage_amount);
                } else {
                    debug!(
                        account = host.core().account_id,
                        spell_id,
                        effect_index = direct_effect_index,
                        effect_base_points = direct_effect_base_points,
                        "Skipping SPELL_EFFECT_SCHOOL_DAMAGE because C++ only applies positive m_damage"
                    );
                }
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_ENVIRONMENTAL_DAMAGE => {
                apply_effect_environmental_damage_like_cpp(
                    host,
                    &wow_data::SpellEffectInfo {
                        effect_index: direct_effect_index,
                        effect: direct_effect_type,
                        effect_base_points: direct_effect_base_points,
                        ..Default::default()
                    },
                    target_guid,
                    creature_spawn_catalogs,
                    item_guid_generator,
                )
                .await;
            }
            x if super::class_effects::is_weapon_damage_effect_like_cpp(x) => {
                if Some(direct_effect_index) == last_weapon_damage_effect_index {
                    let dealt = super::class_effects::apply_weapon_damage_effects_like_cpp(
                        host,
                        item_guid_generator,
                        &spell_info,
                        spell_id,
                        direct_effect_index,
                        direct_effect_bonus_coefficient_from_ap,
                        caster_guid,
                        target_guid,
                        cast_id,
                        spell_visual_id,
                        metadata,
                    )
                    .await?;
                    proc_damage_dealt = proc_damage_dealt.saturating_add(dealt);
                }
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_INTERRUPT_CAST => {
                let _ = super::class_effects::apply_interrupt_cast_effect_like_cpp(
                    host,
                    spell_id,
                    direct_effect_base_points,
                    caster_guid,
                    target_guid,
                    spell_difficulty_id,
                );
            }
            x if super::class_effects::is_trigger_spell_effect_like_cpp(x) => {
                let with_value = matches!(
                    x,
                    wow_data::spell::spell_effect_types::SPELL_EFFECT_TRIGGER_SPELL_WITH_VALUE
                        | wow_data::spell::spell_effect_types::SPELL_EFFECT_TRIGGER_MISSILE_SPELL_WITH_VALUE
                        | wow_data::spell::spell_effect_types::SPELL_EFFECT_FORCE_CAST_WITH_VALUE
                );
                let is_force_cast = matches!(
                    x,
                    wow_data::spell::spell_effect_types::SPELL_EFFECT_FORCE_CAST
                        | wow_data::spell::spell_effect_types::SPELL_EFFECT_FORCE_CAST_WITH_VALUE
                        | wow_data::spell::spell_effect_types::SPELL_EFFECT_FORCE_CAST_2
                );
                let (eff_caster, eff_target) = if is_force_cast && !target_guid.is_empty() {
                    (target_guid, caster_guid)
                } else {
                    (caster_guid, target_guid)
                };
                super::class_effects::apply_trigger_spell_effect_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    direct_effect_trigger_spell,
                    with_value.then_some(direct_effect_base_points),
                    eff_caster,
                    eff_target,
                    cast_id,
                    direct_effect_target_data,
                    metadata,
                )
                .await?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_CHARGE
                || x == wow_data::spell::spell_effect_types::SPELL_EFFECT_CHARGE_DEST =>
            {
                super::class_effects::apply_charge_effect_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    x,
                    direct_effect_trigger_spell,
                    caster_guid,
                    target_guid,
                    cast_id,
                    direct_effect_target_data,
                    target_data,
                    metadata,
                )
                .await?;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_KNOCK_BACK
                || x == wow_data::spell::spell_effect_types::SPELL_EFFECT_KNOCK_BACK_DEST =>
            {
                let _ = super::class_effects::apply_knock_back_effect_like_cpp(
                    host,
                    x,
                    direct_effect_misc_value_1,
                    direct_effect_base_points,
                    caster_guid,
                    target_guid,
                    direct_effect_target_data,
                    target_data,
                );
            }
            x if matches!(
                x,
                wow_data::spell::spell_effect_types::SPELL_EFFECT_LEAP
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_LEAP_BACK
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_JUMP
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_JUMP_DEST
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_JUMP_DEST_2
            ) =>
            {
                let _ = super::class_effects::apply_leap_or_jump_effect_like_cpp(
                    host,
                    &spell_info,
                    x,
                    direct_effect_index,
                    direct_effect_misc_value_1,
                    direct_effect_base_points,
                    caster_guid,
                    target_guid,
                    direct_effect_target_data,
                    target_data,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_SUMMON => {
                if let Ok(entry) = u32::try_from(direct_effect_misc_value_1) {
                    let _ = super::totem_and_summon::apply_summon_type_effect_like_cpp(
                        host, creature_spawn_catalogs, spell_id, spell_difficulty_id,
                        entry, direct_effect_misc_value_2, direct_effect_base_points,
                        cast_id, caster_guid, direct_effect_target_data, target_data,
                    )
                    .await;
                }
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DISPEL_MECHANIC => {
                proc_did_dispel |= super::wotlk_effects::apply_dispel_mechanic_effect_like_cpp(
                    host, direct_effect_misc_value_1, target_guid, player_guid,
                ) > 0;
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DESTROY_ALL_TOTEMS => {
                super::wotlk_effects::apply_destroy_all_totems_effect_like_cpp(
                    host, caster_guid, player_guid, direct_effect_base_points,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_PLAY_SOUND => {
                super::wotlk_effects::apply_play_sound_effect_like_cpp(
                    host,
                    direct_effect_misc_value_1,
                    caster_guid,
                    target_guid,
                    player_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_PLAY_MUSIC => {
                super::wotlk_effects::apply_play_music_effect_like_cpp(
                    host,
                    direct_effect_misc_value_1,
                    target_guid,
                    player_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DISCOVER_TAXI => {
                super::wotlk_effects::apply_discover_taxi_effect_like_cpp(
                    host,
                    direct_effect_misc_value_1,
                    target_guid,
                    player_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_TALENT_SPEC_COUNT => {
                super::wotlk_effects::apply_talent_spec_count_effect_like_cpp(
                    host,
                    direct_effect_base_points,
                    target_guid,
                    player_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_TALENT_SPEC_SELECT => {
                super::wotlk_effects::apply_talent_spec_select_effect_like_cpp(
                    host,
                    direct_effect_misc_value_1,
                    target_guid,
                    player_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_REMOVE_AURA => {
                super::wotlk_effects::apply_remove_aura_effect_like_cpp(
                    host,
                    direct_effect_trigger_spell,
                    direct_effect_misc_value_1,
                    target_guid,
                    player_guid,
                );
            }
            x if x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DAMAGE_FROM_MAX_HEALTH_PCT =>
            {
                let dmg = super::wotlk_effects::apply_damage_from_max_health_pct_like_cpp(
                    host,
                    creature_spawn_catalogs,
                    item_guid_generator,
                    spell_id,
                    direct_effect_base_points,
                    caster_guid,
                    target_guid,
                    player_guid,
                    cast_id,
                    spell_visual_id,
                )
                .await?;
                proc_damage_dealt = proc_damage_dealt.saturating_add(dmg);
            }
            x if super::wotlk_effects_batch2::is_batch2_effect_like_cpp(x) => {
                proc_did_dispel |= super::wotlk_effects_batch2::dispatch_batch2_effect_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    spell_id,
                    x,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    direct_effect_trigger_spell,
                    caster_guid,
                    target_guid,
                    player_guid,
                    direct_effect_target_data,
                    target_data,
                    spell_difficulty_id,
                )
                .await?;
            }
            x if super::profession_effects::is_profession_effect_like_cpp(x) => {
                let direct_effect_item_type = host
                    .hub_ref()
                    .catalogs
                    .spell_store()
                    .map(|store| {
                        store.effect_item_type_like_cpp(
                            spell_id,
                            spell_difficulty_id,
                            direct_effect_index,
                        )
                    })
                    .unwrap_or(0);
                super::profession_effects::dispatch_profession_effect_like_cpp(
                    host,
                    item_guid_generator,
                    spell_id,
                    x,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    direct_effect_item_type,
                    caster_guid,
                    target_guid,
                    player_guid,
                    direct_effect_target_data,
                    target_data,
                );
            }
            x if super::pet_and_skill_effects::is_pet_or_skill_effect_like_cpp(x) => {
                super::pet_and_skill_effects::dispatch_pet_or_skill_effect_like_cpp(
                    host,
                    spell_id,
                    x,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    direct_effect_trigger_spell,
                    caster_guid,
                    target_guid,
                    player_guid,
                    direct_effect_target_data,
                    target_data,
                );
            }
            x if super::summon_and_world_effects::is_summon_or_world_effect_like_cpp(x) => {
                super::summon_and_world_effects::dispatch_summon_or_world_effect_like_cpp(
                    host,
                    spell_id,
                    x,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    caster_guid,
                    target_guid,
                    player_guid,
                    direct_effect_target_data,
                    target_data,
                );
            }
            x if super::wotlk_effects_batch3::is_batch3_effect_like_cpp(x) => {
                super::wotlk_effects_batch3::dispatch_batch3_effect_like_cpp(
                    host,
                    spell_id,
                    x,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    direct_effect_trigger_spell,
                    caster_guid,
                    target_guid,
                    player_guid,
                    direct_effect_target_data,
                    target_data,
                );
            }
            x if super::wotlk_effects_batch4::is_batch4_effect_like_cpp(x) => {
                let direct_effect_item_type = host
                    .hub_ref()
                    .catalogs
                    .spell_store()
                    .map(|store| {
                        store.effect_item_type_like_cpp(
                            spell_id,
                            spell_difficulty_id,
                            direct_effect_index,
                        )
                    })
                    .unwrap_or(0);
                super::wotlk_effects_batch4::dispatch_batch4_effect_like_cpp(
                    host,
                    spell_id,
                    x,
                    direct_effect_base_points,
                    direct_effect_misc_value_1,
                    direct_effect_misc_value_2,
                    direct_effect_item_type,
                    metadata.misc[0],
                    direct_effect_trigger_spell,
                    caster_guid,
                    target_guid,
                    player_guid,
                    direct_effect_target_data,
                    target_data,
                );
            }
            _ => match super::execution_support::classify_spell_effect_route_like_cpp(
                &spell_info,
                direct_effect_type,
                Some(direct_effect_index),
                effect_route_context,
            ) {
                super::execution_support::SpellEffectExecutionRouteLikeCpp::PostGo
                | super::execution_support::SpellEffectExecutionRouteLikeCpp::ApplyAura
                | super::execution_support::SpellEffectExecutionRouteLikeCpp::SourceInert => {}
                super::execution_support::SpellEffectExecutionRouteLikeCpp::Direct => {
                    return Err("spell effect direct-dispatch route drifted");
                }
                super::execution_support::SpellEffectExecutionRouteLikeCpp::Unavailable => {
                    return Err("spell effect has no represented execution route");
                }
            },
        }
        }

        super::deferred_signals::consume_deferred_spell_batch_signals_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            caster_guid,
            cast_id,
            target_data,
            metadata,
            player_guid,
        )
        .await;
        Ok((proc_damage_dealt, proc_heal_dealt, proc_did_dispel))
    })
}
