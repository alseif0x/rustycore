// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Prepare represented casts before target snapshots and SpellGo publication.

use super::{
    SpellExecutionHostLikeCpp, check_client_cast_prerequisites_like_cpp,
    check_represented_cast_preparation_like_cpp, check_represented_caster_death_like_cpp,
    publish_player_cast_interrupted_frames_like_cpp,
    represented_gameobject_summon_missing_nearby_entry_destination_like_cpp,
    take_spell_power_like_cpp,
};
use crate::RepresentedSpellFocusObjectLikeCpp;
use tracing::debug;
use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::SpellCastMetadata;
use wow_packet::packets::spell::SpellTargetData;

pub(super) fn prepare_represented_spell_execution_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    target_data: &SpellTargetData,
    player_guid: ObjectGuid,
    target_guid: ObjectGuid,
    selected_aura_constructor: bool,
    spell_id: i32,
    cast_id: ObjectGuid,
    spell_visual: &wow_packet::packets::spell::SpellCastVisual,
    mut metadata: SpellCastMetadata,
) -> Result<Option<Option<RepresentedSpellFocusObjectLikeCpp>>, &'static str> {
    if !check_represented_caster_death_like_cpp(
        host,
        spell_info,
        cast_id,
        spell_visual,
        &mut metadata,
    )? {
        publish_player_cast_interrupted_frames_like_cpp(
            host,
            metadata,
            cast_id,
            spell_id,
            spell_visual,
        );
        return Ok(None);
    }

    let Some(represented_focus_object) = check_represented_cast_preparation_like_cpp(
        host,
        spell_info,
        cast_id,
        spell_visual,
        metadata,
    )?
    else {
        publish_player_cast_interrupted_frames_like_cpp(
            host,
            metadata,
            cast_id,
            spell_id,
            spell_visual,
        );
        return Ok(None);
    };

    let dst_pos = target_data.dst_location.as_ref().map(|loc| loc.position);
    let prereq_target = if !target_data.item.is_empty() {
        target_data.item
    } else {
        target_guid
    };
    if !check_client_cast_prerequisites_like_cpp(
        host,
        spell_info,
        cast_id,
        spell_visual,
        prereq_target,
        dst_pos,
        spell_info.cast_time_ms,
        false,
        metadata,
    ) || !super::vellum_enchant::check_enchant_item_cast_prerequisites_like_cpp(
        host,
        spell_info,
        cast_id,
        spell_visual,
        target_data,
        metadata,
    ) {
        publish_player_cast_interrupted_frames_like_cpp(
            host,
            metadata,
            cast_id,
            spell_id,
            spell_visual,
        );
        return Ok(None);
    }

    if represented_gameobject_summon_missing_nearby_entry_destination_like_cpp(
        host,
        spell_id,
        spell_info,
        target_data,
        represented_focus_object,
    ) {
        // C++ `Spell::SelectImplicitNearbyTargets` rejects this cast before
        // `SMSG_SPELL_GO` when a required nearby-entry destination is absent.
        host.send_packet(&wow_packet::packets::spell::CastFailed {
            cast_id,
            spell_id,
            visual: spell_visual.clone(),
            reason: SpellCastResult::BadImplicitTargets as i32,
            fail_arg1: 0,
            fail_arg2: 0,
        });
        debug!(
            account = host.core().account_id,
            spell_id = spell_id,
            "Failing represented GameObject summon because C++ nearby-entry destination search found no target"
        );
        publish_player_cast_interrupted_frames_like_cpp(
            host,
            metadata,
            cast_id,
            spell_id,
            spell_visual,
        );
        return Ok(None);
    }

    let script_store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    let check_cast_caster = metadata.caster_guid_override.unwrap_or(player_guid);
    if let Some((reason, custom_err)) = crate::spell_scripts::run_session_check_cast_hook_like_cpp(
        host.core(),
        script_store.as_deref(),
        spell_id,
        check_cast_caster,
        target_guid,
    ) {
        host.send_packet(&wow_packet::packets::spell::CastFailed {
            cast_id,
            spell_id,
            visual: spell_visual.clone(),
            reason: i32::from(reason),
            fail_arg1: custom_err as i32,
            fail_arg2: 0,
        });
        publish_player_cast_interrupted_frames_like_cpp(
            host,
            metadata,
            cast_id,
            spell_id,
            spell_visual,
        );
        return Ok(None);
    }

    let spell_has_no_unrepresented_runtime_hooks = u32::try_from(spell_id)
        .is_ok_and(|spell_id| host.spell_has_no_unrepresented_runtime_hooks_like_cpp(spell_id));
    let has_registered_spell_script = u32::try_from(spell_id).is_ok_and(|sid| {
        crate::spell_scripts::has_registered_spell_script_like_cpp(script_store.as_deref(), sid)
    });
    super::execution_support::validate_spell_effect_routes_with_script_like_cpp(
        spell_info,
        spell_info.effect_type,
        player_guid,
        target_guid,
        selected_aura_constructor,
        spell_has_no_unrepresented_runtime_hooks,
        has_registered_spell_script,
    )?;

    if metadata.from_client {
        // Check & debit reagents before power so a late reagent shortage never
        // drains mana while rejecting the cast.
        if !host.take_client_reagents_like_cpp(spell_info, cast_id, spell_visual, metadata)
            || !take_spell_power_like_cpp(host, spell_info, cast_id, spell_id, spell_visual)
        {
            if metadata.restore_last_spell_cast_time_on_power_failure {
                let _ = host.mutate_cast_execution_like_cpp(|state| {
                    state.last_cast_time = metadata.previous_last_spell_cast_time_on_power_failure;
                });
            }
            publish_player_cast_interrupted_frames_like_cpp(
                host,
                metadata,
                cast_id,
                spell_id,
                spell_visual,
            );
            return Ok(None);
        }
    }

    Ok(Some(represented_focus_object))
}
