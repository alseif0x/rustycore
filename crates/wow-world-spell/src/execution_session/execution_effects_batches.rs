// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Secondary batch direct-effect dispatch tail and effect-level `SpellScript`
//! hook runner split out of `execution_effects.rs` to keep file size under budget.

use super::*;

/// Run `EffectLaunchTarget`, `EffectHit`, and `EffectHitTarget` hooks for a
/// single direct spell effect, flushing emitted [`ScriptActionLikeCpp`] outside
/// all map locks. Returns `(prevent_default_effect, updated_effect_value)`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_direct_effect_spell_script_hooks_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    effect_index: u32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_value: i32,
    recursion_depth: i32,
    script_state: &mut crate::spell_scripts::SpellCastScriptStateLikeCpp,
) -> (bool, i32) {
    use crate::spell_scripts::SpellHookKindLikeCpp as Hk;
    let store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    let eff_idx_u8 = effect_index.min(u32::from(u8::MAX)) as u8;
    let mut val = effect_value;
    let mut prevent = false;
    let mut actions = Vec::new();
    for hook in [Hk::EffectLaunchTarget, Hk::EffectHit, Hk::EffectHitTarget] {
        let out = crate::spell_scripts::run_session_effect_hit_hook_like_cpp(
            host.core(),
            store.as_deref(),
            hook,
            spell_id,
            eff_idx_u8,
            caster_guid,
            target_guid,
            val,
            val,
            val,
            script_state,
        );
        prevent |= out.prevent_default_effect;
        if out.effect_value != val {
            val = out.effect_value;
        } else if out.hit_damage != val {
            val = out.hit_damage;
        } else if out.hit_heal != val {
            val = out.hit_heal;
        }
        actions.extend(out.actions);
    }
    if !actions.is_empty() {
        let _ = crate::spell_scripts::flush_script_actions_for_player_host_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            actions,
            recursion_depth,
        )
        .await;
    }
    (prevent, val)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_secondary_batch_direct_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    spell_difficulty_id: u8,
    direct_effect_type: u32,
    direct_effect_index: u32,
    direct_effect_base_points: i32,
    direct_effect_misc_value_1: i32,
    direct_effect_misc_value_2: i32,
    direct_effect_trigger_spell: i32,
    metadata: SpellCastMetadata,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    direct_effect_target_data: &SpellTargetData,
    target_data: &SpellTargetData,
    effect_route_context: super::execution_support::SpellEffectRouteContextLikeCpp,
) -> Result<(), &'static str> {
    match direct_effect_type {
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
                metadata.cast_item_entry,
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
        x if (x == wow_data::spell::spell_effect_types::SPELL_EFFECT_DUMMY
            || x == wow_data::spell::spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT)
            && effect_route_context.has_registered_spell_script => {}
        _ => match super::execution_support::classify_spell_effect_route_like_cpp(
            spell_info,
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
    Ok(())
}
