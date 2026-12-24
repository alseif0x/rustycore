// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Spell aura-application phase extracted from `execution.rs`.

use super::*;

fn unit_is_in_world_on_map(map: &wow_map::Map, guid: ObjectGuid) -> bool {
    if guid.is_player() {
        map.get_typed_player(guid)
            .is_some_and(|player| player.unit().world().object().is_in_world())
    } else if guid.is_any_type_creature() {
        map.get_typed_creature(guid)
            .is_some_and(|creature| creature.unit().world().object().is_in_world())
    } else if guid.is_pet() {
        map.get_typed_pet(guid)
            .is_some_and(|pet| pet.creature().unit().world().object().is_in_world())
    } else {
        false
    }
}

/// C++ `Spell` resolves a distinct `originalCasterGUID` through the caster's
/// Map and discards it when the Unit is absent or out of world. Equal GUIDs
/// use `m_caster->ToUnit()` directly. Return `None` for an unresolved explicit
/// original so each existing aura path can keep its own caster fallback.
fn resolve_original_aura_caster_guid<H: SpellExecutionHostLikeCpp>(
    host: &H,
    caster_guid: ObjectGuid,
    original_caster_guid: Option<ObjectGuid>,
) -> Option<ObjectGuid> {
    let original_caster_guid = original_caster_guid?;
    if original_caster_guid == caster_guid {
        return Some(caster_guid);
    }

    let core = host.core();
    let player_guid = core.player_guid()?;
    let handle = core.player_handle_like_cpp?;
    if handle.guid() != player_guid || (caster_guid.is_player() && caster_guid != player_guid) {
        return None;
    }
    let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
    let key = match manager.player_residence_like_cpp(handle)? {
        wow_map::PlayerResidenceLikeCpp::Active(key) => key,
        wow_map::PlayerResidenceLikeCpp::Detached => return None,
    };
    let map = manager.find_map(key.map_id, key.instance_id)?.map();
    if !unit_is_in_world_on_map(map, caster_guid) {
        return None;
    }
    unit_is_in_world_on_map(map, original_caster_guid).then_some(original_caster_guid)
}

pub(super) struct SpellAuraEffectsContextLikeCpp<'a> {
    pub(super) spell_id: i32,
    pub(super) target_guid: ObjectGuid,
    pub(super) cast_id: ObjectGuid,
    pub(super) metadata: SpellCastMetadata,
    pub(super) player_guid: ObjectGuid,
    pub(super) caster_guid: ObjectGuid,
    pub(super) player_resurrection_sickness: bool,
    pub(super) server_triggered_player_ghost_wisp: bool,
    pub(super) spell_info: &'a wow_data::SpellInfo,
    pub(super) spell_difficulty_id: u8,
    pub(super) spell_visual_id: u32,
    pub(super) resolved_multi_targets: &'a super::area_targets::ResolvedMultiTargetsLikeCpp,
}

pub(super) fn apply_spell_aura_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    ctx: SpellAuraEffectsContextLikeCpp<'_>,
) -> Result<(), &'static str> {
    let SpellAuraEffectsContextLikeCpp {
        spell_id,
        target_guid,
        cast_id,
        metadata,
        player_guid,
        caster_guid,
        player_resurrection_sickness,
        server_triggered_player_ghost_wisp,
        spell_info,
        spell_difficulty_id,
        spell_visual_id,
        resolved_multi_targets,
    } = ctx;
    if resolved_multi_targets.has_multi_target_effects
        && !player_resurrection_sickness
        && !server_triggered_player_ghost_wisp
        && spell_info.effects().iter().any(|e| {
            e.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                && resolved_multi_targets.effect_is_multi_target(e.effect_index)
        })
    {
        return apply_multi_target_spell_auras_like_cpp(
            host,
            spell_id,
            cast_id,
            metadata,
            player_guid,
            caster_guid,
            spell_info,
            spell_difficulty_id,
            spell_visual_id,
            resolved_multi_targets,
        );
    }
    if !spell_info.effects().is_empty() {
        if super::unit_area_aura_tick::spell_has_unit_area_aura_effects_like_cpp(spell_info) {
            let aura_caster =
                resolve_original_aura_caster_guid(host, caster_guid, metadata.original_caster_guid)
                    .unwrap_or(caster_guid);
            let _ = super::unit_area_aura_tick::register_and_apply_unit_area_aura_on_cast_like_cpp(
                host, spell_id, spell_difficulty_id, aura_caster, target_guid, cast_id,
                spell_visual_id, spell_info,
            );
        }
        let apply_aura_rows_like_cpp = spell_info
            .effects()
            .iter()
            .filter(|effect| {
                effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
            })
            .count();
        let generic_apply_aura_rows_like_cpp = spell_info
            .effects()
            .iter()
            .filter(|effect| {
                effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                    && !super::execution_support::is_explicitly_handled_player_aura_like_cpp(effect)
            })
            .count();
        // C++ `Spell::EffectApplyAura` applies to `unitTarget`, not to the
        // caster. The represented player chain below is the host-cast path;
        // a creature target receives one canonical `AuraApplication`
        // carrying every applied effect slot.
        let original_aura_caster_guid =
            resolve_original_aura_caster_guid(host, caster_guid, metadata.original_caster_guid);
        if player_resurrection_sickness {
            super::resurrection_sickness::apply_resurrection_sickness_aura(
                host,
                spell_id,
                original_aura_caster_guid.unwrap_or(caster_guid),
                spell_info,
                cast_id,
                spell_visual_id,
                metadata.resurrection_sickness_remaining_ms,
                metadata,
            )?;
        } else if server_triggered_player_ghost_wisp {
            super::resurrection_auras::apply(
                host,
                spell_id,
                original_aura_caster_guid.unwrap_or(player_guid),
                spell_info,
                cast_id,
                spell_visual_id,
            )?;
        }
        let mut creature_aura_applied = false;
        let mut generic_player_aura_applied = false;
        let is_mixed_player_aura = !player_resurrection_sickness
            && !server_triggered_player_ghost_wisp
            && !(target_guid != player_guid && target_guid.is_creature())
            && generic_apply_aura_rows_like_cpp >= 1
            && generic_apply_aura_rows_like_cpp < apply_aura_rows_like_cpp;

        // C++ `Spell::EffectApplyAura`: a multi-effect spell combining explicit player
        // auras (e.g. speed/fly/scale) and generic DB2 auras (e.g. `SPELL_AURA_PLAY_SCENE`)
        // creates ONE canonical `AuraApplication` carrying the combined effect mask FIRST
        // (so `apply.rs` runs PlayScene / CategoryCooldownMod / ForceReaction on the new
        // application), then syncs the explicit side-effects onto that same slot without
        // allocating a second slot or duplicate `AuraUpdate`.
        if is_mixed_player_aura {
            let aura_caster_guid = original_aura_caster_guid.unwrap_or(caster_guid);
            let combined_effect_mask = spell_info
                .effects()
                .iter()
                .filter(|candidate| {
                    candidate.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                })
                .fold(0u32, |mask, candidate| {
                    1u32.checked_shl(candidate.effect_index)
                        .map_or(mask, |bit| mask | bit)
                });
            let aura_flags = {
                let hub = host.hub_ref();
                let attributes = hub.catalogs.spell_store().and_then(|store| {
                    store.misc_attributes_for_difficulty_like_cpp(
                        spell_id,
                        metadata.actual_spell_difficulty_id_like_cpp.unwrap_or(0),
                        hub.catalogs.difficulty_store().map(AsRef::as_ref),
                    )
                });
                crate::aura_session::single_effect_player_aura_flags_like_cpp(
                    spell_info,
                    attributes,
                    aura_caster_guid == player_guid,
                )
            };
            let player_aura_duration_ms =
                super::combo_and_duration::resolve_effective_aura_duration_ms_like_cpp(
                    host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                    player_guid, combined_effect_mask, metadata,
                );
            host.apply_aura_with_effect_mask_and_provenance_like_cpp(
                spell_id,
                aura_caster_guid,
                player_aura_duration_ms,
                aura_flags,
                combined_effect_mask,
                wow_entities::AuraCastProvenanceLikeCpp {
                    cast_id,
                    spell_visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
                    caster_level: None,
                },
                true,
            )?;
            super::combo_and_duration::apply_combo_scaled_aura_amounts_like_cpp(
                host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                player_guid, combined_effect_mask, metadata,
            );
            crate::sync_player_cc_unit_flags_like_cpp(host);
            sync_mixed_explicit_player_aura_side_effects_like_cpp(
                host,
                spell_id,
                aura_caster_guid,
                spell_info,
            );
            super::execution_support::apply_vehicle_and_charm_aura_side_effects_like_cpp(
                host,
                spell_info,
                aura_caster_guid,
                if target_guid.is_pet() { target_guid } else { player_guid },
                combined_effect_mask,
            );
            return Ok(());
        }
        for effect in spell_info.effects().iter().filter(|effect| {
            effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
        }) {
            // C++ `Spell::DoSpellEffectHit` creates the Aura with the resolved
            // original caster when present. Keep the spell's visible caster
            // above for `SMSG_SPELL_GO`; this scoped value reaches only Aura
            // application caster fields and C++ `Aura::GenerateKey` identity.
            let aura_caster_guid = original_aura_caster_guid.unwrap_or(caster_guid);
            if player_resurrection_sickness || server_triggered_player_ghost_wisp {
                continue;
            }
            // The represented taunt path owns `SPELL_AURA_MOD_TAUNT` and
            // its `EffectTaunt` current-victim gate, so that aura keeps
            // flowing through the chain below instead of the generic
            // creature application.
            if target_guid != player_guid
                && target_guid.is_creature()
                && effect.effect_aura != wow_data::spell::aura_types::SPELL_AURA_MOD_TAUNT
            {
                if creature_aura_applied {
                    continue;
                }
                creature_aura_applied = true;
                let effect_mask = spell_info
                    .effects()
                    .iter()
                    .filter(|candidate| {
                        candidate.effect
                            == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                    })
                    .fold(0u32, |mask, candidate| {
                        mask | 1u32.checked_shl(candidate.effect_index).unwrap_or(0)
                    });
                if super::totem_and_summon::is_creature_totem_immuned_to_spell_auras_like_cpp(host, target_guid, spell_info, effect_mask) {
                    continue;
                }
                let creature_aura_duration_ms =
                    super::combo_and_duration::resolve_effective_aura_duration_ms_like_cpp(
                        host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                        target_guid, effect_mask, metadata,
                    );
                let Some((dr_group, diminished_ms)) =
                    crate::resolve_diminishing_for_host_target_like_cpp(
                        host,
                        aura_caster_guid,
                        target_guid,
                        spell_info,
                        spell_difficulty_id,
                        creature_aura_duration_ms.min(i32::MAX as u32) as i32,
                    )
                else {
                    continue;
                };
                if diminished_ms == 0 {
                    continue;
                }
                host.apply_creature_aura_with_provenance_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    target_guid,
                    effect_mask,
                    diminished_ms.max(1) as u32,
                    wow_entities::AuraCastProvenanceLikeCpp {
                        cast_id,
                        spell_visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
                        caster_level: None,
                    },
                )?;
                super::combo_and_duration::apply_combo_scaled_aura_amounts_like_cpp(
                    host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                    target_guid, effect_mask, metadata,
                );
                crate::record_diminishing_aura_applied_for_host_target_like_cpp(
                    host,
                    target_guid,
                    dr_group,
                );
                crate::sync_creature_cc_unit_flags_like_cpp(host, target_guid);
                super::execution_support::apply_vehicle_and_charm_aura_side_effects_like_cpp(
                    host, spell_info, aura_caster_guid, target_guid, effect_mask,
                );
                continue;
            }
            if effect.is_mounted_aura_like_cpp() {
                apply_represented_mounted_aura_like_cpp(host, spell_id, aura_caster_guid, effect)?;
            } else if effect.is_provide_spell_focus_aura_like_cpp() {
                apply_represented_provide_spell_focus_aura_like_cpp(
                    host,
                    spell_id,
                    aura_caster_guid,
                    effect,
                )?;
            } else if effect.is_battle_pet_xp_pct_aura_like_cpp() {
                let (state, mut hub) = host.split_spell_state_mut();
                state.apply_represented_battle_pet_xp_pct_aura_like_cpp(
                    &mut hub,
                    spell_id,
                    aura_caster_guid,
                    effect,
                )?;
            } else if effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_MOD_DETECT_RANGE
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::ModDetectRange,
                    30_000,
                )?;
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_DETECTED_RANGE
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::ModDetectedRange,
                    30_000,
                )?;
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_RESTED_XP_CONSUMPTION
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::ModRestedXpConsumption,
                    30_000,
                )?;
            } else if effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_MOD_TAUNT {
                if !spell_info.effects().iter().any(|effect| {
                    effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_ATTACK_ME
                }) {
                    if !target_guid.is_any_type_creature() {
                        return Err("Taunt aura requires a creature target");
                    }
                    apply_taunt_effect_like_cpp(
                        host,
                        spell_id,
                        target_guid,
                        false,
                        wow_entities::AuraCastProvenanceLikeCpp {
                            cast_id,
                            spell_visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
                            caster_level: None,
                        },
                    )?;
                }
            } else if effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_MOD_SCALE {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::ModScale,
                    30_000,
                )?;
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_SPEED_NO_CONTROL
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::ModSpeedNoControl,
                    30_000,
                )?;
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::Speed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_run_speed_rate_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::SwimSpeed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_swim_speed_rate_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_DECREASE_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::DecreaseSpeed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_forward_speed_rates_like_cpp();
                host.hub_mut()
                    .recompute_represented_backward_speed_rates_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::UseNormalMovementSpeed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_forward_speed_rates_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_MINIMUM_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::MinimumSpeed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_run_speed_rate_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_MINIMUM_SPEED_RATE
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::MinimumSpeedRate,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_run_speed_rate_like_cpp();
            } else if effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_MOD_SPEED_ALWAYS
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::SpeedAlways,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_run_speed_rate_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_SPEED_NOT_STACK
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::SpeedNotStack,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_run_speed_rate_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::MountedSpeed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_mounted_speed_rates_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::MountedSpeedAlways,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_mounted_speed_rates_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::MountedSpeedNotStack,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_mounted_speed_rates_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::MountedFlightSpeed,
                    30_000,
                )?;
                update_represented_flight_flags_for_flight_aura_like_cpp(host, true);
                host.hub_mut()
                    .recompute_represented_mounted_speed_rates_like_cpp();
            } else if effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_FLY {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::Fly,
                    30_000,
                )?;
                update_represented_flight_flags_for_flight_aura_like_cpp(host, true);
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::FlightSpeed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_flight_speed_rate_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::VehicleFlightSpeed,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_flight_speed_rate_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::MountedFlightSpeedAlways,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_mounted_speed_rates_like_cpp();
            } else if effect.effect_aura
                == wow_data::spell::aura_types::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK
            {
                host.apply_represented_aura_modifier_like_cpp(
                    spell_id,
                    aura_caster_guid,
                    effect,
                    RepresentedAuraEffectLikeCpp::FlightSpeedNotStack,
                    30_000,
                )?;
                host.hub_mut()
                    .recompute_represented_mounted_speed_rates_like_cpp();
            } else if super::execution_support::is_explicitly_handled_player_aura_like_cpp(effect) {
                return Err("represented special player aura route drifted");
            } else if apply_aura_rows_like_cpp >= 1
                && generic_apply_aura_rows_like_cpp == apply_aura_rows_like_cpp
            {
                if !generic_player_aura_applied {
                    let combined_effect_mask = spell_info
                        .effects()
                        .iter()
                        .filter(|candidate| {
                            candidate.effect
                                == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                        })
                        .fold(0u32, |mask, candidate| {
                            1u32.checked_shl(candidate.effect_index)
                                .map_or(mask, |bit| mask | bit)
                        });
                    let aura_flags = {
                        let hub = host.hub_ref();
                        let attributes = hub.catalogs.spell_store().and_then(|store| {
                            store.misc_attributes_for_difficulty_like_cpp(
                                spell_id,
                                metadata.actual_spell_difficulty_id_like_cpp.unwrap_or(0),
                                hub.catalogs.difficulty_store().map(AsRef::as_ref),
                            )
                        });
                        crate::aura_session::single_effect_player_aura_flags_like_cpp(
                            spell_info,
                            attributes,
                            aura_caster_guid == player_guid,
                        )
                    };
                    let effective_target = if !target_guid.is_empty() && target_guid.is_player() {
                        target_guid
                    } else {
                        player_guid
                    };
                    let player_aura_duration_ms =
                        super::combo_and_duration::resolve_effective_aura_duration_ms_like_cpp(
                            host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                            effective_target, combined_effect_mask, metadata,
                        );
                    let Some((dr_group, diminished_ms)) =
                        crate::resolve_diminishing_for_host_target_like_cpp(
                            host,
                            aura_caster_guid,
                            effective_target,
                            spell_info,
                            spell_difficulty_id,
                            player_aura_duration_ms.min(i32::MAX as u32) as i32,
                        )
                    else {
                        generic_player_aura_applied = true;
                        continue;
                    };
                    if diminished_ms == 0 {
                        generic_player_aura_applied = true;
                        continue;
                    }
                    let final_dur = diminished_ms.max(1) as u32;
                    if effective_target != player_guid {
                        let _ = super::area_aura_tick::apply_remote_player_area_aura_like_cpp(
                            host, effective_target, spell_id, spell_difficulty_id,
                            aura_caster_guid, final_dur, aura_flags, combined_effect_mask,
                        );
                        crate::record_diminishing_aura_applied_for_host_target_like_cpp(
                            host, effective_target, dr_group,
                        );
                    } else {
                        host.apply_aura_with_effect_mask_and_provenance_like_cpp(
                            spell_id, aura_caster_guid, final_dur, aura_flags,
                            combined_effect_mask,
                            wow_entities::AuraCastProvenanceLikeCpp {
                                cast_id,
                                spell_visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
                                caster_level: None,
                            },
                            true,
                        )?;
                        super::combo_and_duration::apply_combo_scaled_aura_amounts_like_cpp(
                            host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                            player_guid, combined_effect_mask, metadata,
                        );
                        crate::record_diminishing_aura_applied_for_host_target_like_cpp(
                            host, player_guid, dr_group,
                        );
                        crate::sync_player_cc_unit_flags_like_cpp(host);
                    }
                    let side_effect_target = if target_guid.is_pet() {
                        target_guid
                    } else {
                        effective_target
                    };
                    super::execution_support::apply_vehicle_and_charm_aura_side_effects_like_cpp(
                        host,
                        spell_info,
                        aura_caster_guid,
                        side_effect_target,
                        combined_effect_mask,
                    );
                    generic_player_aura_applied = true;
                }
            } else {
                return Err(
                    "represented mixed explicit and generic multi-effect aura grouping is unavailable",
                );
            }
        }
    }

    Ok(())
}

/// Annotate the single canonical `AuraApplication` created for a mixed explicit+generic
/// multi-effect player spell and run its explicit movement-speed / flight / scale
/// side-effects without allocating a second aura slot or duplicate `AuraUpdate`.
fn sync_mixed_explicit_player_aura_side_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    aura_caster_guid: ObjectGuid,
    spell_info: &wow_data::SpellInfo,
) {
    use wow_data::spell::aura_types as at;
    use wow_entities::RepresentedAuraEffectLikeCpp as Eff;

    let mut primary_represented: Option<(Eff, i32)> = None;
    let mut recompute_run = false;
    let mut recompute_swim = false;
    let mut recompute_forward = false;
    let mut recompute_backward = false;
    let mut recompute_mounted = false;
    let mut recompute_flight = false;
    let mut enable_flight_flags = false;

    for effect in spell_info
        .effects()
        .iter()
        .filter(|e| e.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA)
    {
        let mapped = match effect.effect_aura {
            at::SPELL_AURA_MOD_DETECT_RANGE => Some(Eff::ModDetectRange),
            at::SPELL_AURA_MOD_DETECTED_RANGE => Some(Eff::ModDetectedRange),
            at::SPELL_AURA_MOD_RESTED_XP_CONSUMPTION => Some(Eff::ModRestedXpConsumption),
            at::SPELL_AURA_MOD_SCALE => Some(Eff::ModScale),
            at::SPELL_AURA_MOD_SPEED_NO_CONTROL => Some(Eff::ModSpeedNoControl),
            at::SPELL_AURA_MOD_INCREASE_SPEED => {
                recompute_run = true;
                Some(Eff::Speed)
            }
            at::SPELL_AURA_MOD_INCREASE_SWIM_SPEED => {
                recompute_swim = true;
                Some(Eff::SwimSpeed)
            }
            at::SPELL_AURA_MOD_DECREASE_SPEED => {
                recompute_forward = true;
                recompute_backward = true;
                Some(Eff::DecreaseSpeed)
            }
            at::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED => {
                recompute_forward = true;
                Some(Eff::UseNormalMovementSpeed)
            }
            at::SPELL_AURA_MOD_MINIMUM_SPEED => {
                recompute_run = true;
                Some(Eff::MinimumSpeed)
            }
            at::SPELL_AURA_MOD_MINIMUM_SPEED_RATE => {
                recompute_run = true;
                Some(Eff::MinimumSpeedRate)
            }
            at::SPELL_AURA_MOD_SPEED_ALWAYS => {
                recompute_run = true;
                Some(Eff::SpeedAlways)
            }
            at::SPELL_AURA_MOD_SPEED_NOT_STACK => {
                recompute_run = true;
                Some(Eff::SpeedNotStack)
            }
            at::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED => {
                recompute_mounted = true;
                Some(Eff::MountedSpeed)
            }
            at::SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS => {
                recompute_mounted = true;
                Some(Eff::MountedSpeedAlways)
            }
            at::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK => {
                recompute_mounted = true;
                Some(Eff::MountedSpeedNotStack)
            }
            at::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED => {
                enable_flight_flags = true;
                recompute_mounted = true;
                Some(Eff::MountedFlightSpeed)
            }
            at::SPELL_AURA_FLY => {
                enable_flight_flags = true;
                Some(Eff::Fly)
            }
            at::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED => {
                recompute_flight = true;
                Some(Eff::FlightSpeed)
            }
            at::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED => {
                recompute_flight = true;
                Some(Eff::VehicleFlightSpeed)
            }
            at::SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS => {
                recompute_mounted = true;
                Some(Eff::MountedFlightSpeedAlways)
            }
            at::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK => {
                recompute_mounted = true;
                Some(Eff::FlightSpeedNotStack)
            }
            _ => None,
        };
        if primary_represented.is_none()
            && let Some(kind) = mapped
        {
            primary_represented = Some((kind, effect.effect_base_points));
        }
    }

    if let Some((kind, amount)) = primary_represented {
        let _ = host.core().with_owned_player_mut_like_cpp(|player| {
            let existing = player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .find(|a| a.spell_id == spell_id && a.caster_guid == aura_caster_guid)
                .cloned();
            if let Some(mut app) = existing {
                app.represented_effect = Some(kind);
                app.represented_amount = amount;
                player.insert_player_visible_aura_like_cpp(app);
            }
        });
    }

    if enable_flight_flags {
        update_represented_flight_flags_for_flight_aura_like_cpp(host, true);
    }
    if recompute_forward {
        host.hub_mut()
            .recompute_represented_forward_speed_rates_like_cpp();
    }
    if recompute_backward {
        host.hub_mut()
            .recompute_represented_backward_speed_rates_like_cpp();
    }
    if recompute_run {
        host.hub_mut()
            .recompute_represented_run_speed_rate_like_cpp();
    }
    if recompute_swim {
        host.hub_mut()
            .recompute_represented_swim_speed_rate_like_cpp();
    }
    if recompute_mounted {
        host.hub_mut()
            .recompute_represented_mounted_speed_rates_like_cpp();
    }
    if recompute_flight {
        host.hub_mut()
            .recompute_represented_flight_speed_rate_like_cpp();
    }
}

/// Apply `SPELL_EFFECT_APPLY_AURA` across all resolved multi-target units
/// (AoE debuffs/slows/roots, party/raid buffs like Power Word: Fortitude /
/// Arcane Brilliance, cone slows like Cone of Cold, etc.).
#[allow(clippy::too_many_arguments)]
fn apply_multi_target_spell_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    cast_id: ObjectGuid,
    metadata: SpellCastMetadata,
    player_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    spell_info: &wow_data::SpellInfo,
    spell_difficulty_id: u8,
    spell_visual_id: u32,
    resolved_multi_targets: &super::area_targets::ResolvedMultiTargetsLikeCpp,
) -> Result<(), &'static str> {
    use std::collections::BTreeMap;

    let aura_caster_guid =
        resolve_original_aura_caster_guid(host, caster_guid, metadata.original_caster_guid)
            .unwrap_or(caster_guid);
    let mut target_masks: BTreeMap<[u8; 16], (ObjectGuid, u32)> = BTreeMap::new();
    for effect in spell_info.effects().iter().filter(|e| {
        e.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
            && e.effect_index < 32
    }) {
        let bit = 1u32 << effect.effect_index;
        let targets = resolved_multi_targets.targets_for_effect(effect.effect_index, player_guid);
        for t in targets {
            let entry = target_masks
                .entry(t.guid.to_raw_bytes())
                .or_insert((t.guid, 0));
            entry.1 |= bit;
        }
    }
    if target_masks.is_empty() {
        return Ok(());
    }

    let provenance = wow_entities::AuraCastProvenanceLikeCpp {
        cast_id,
        spell_visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
        caster_level: None,
    };
    let player_aura_flags = {
        let hub = host.hub_ref();
        let attrs = hub.catalogs.spell_store().and_then(|store| {
            store.misc_attributes_for_difficulty_like_cpp(
                spell_id,
                spell_difficulty_id,
                hub.catalogs.difficulty_store().map(AsRef::as_ref),
            )
        });
        crate::aura_session::single_effect_player_aura_flags_like_cpp(
            spell_info,
            attrs,
            aura_caster_guid == player_guid,
        )
    };

    for (_, (target_guid, effect_mask)) in target_masks {
        if effect_mask == 0 {
            continue;
        }
        let duration_ms = super::combo_and_duration::resolve_effective_aura_duration_ms_like_cpp(
            host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
            target_guid, effect_mask, metadata,
        );
        let Some((dr_group, diminished_ms)) = crate::resolve_diminishing_for_host_target_like_cpp(
            host, aura_caster_guid, target_guid, spell_info, spell_difficulty_id,
            duration_ms.min(i32::MAX as u32) as i32,
        ) else {
            continue;
        };
        if diminished_ms == 0 {
            continue;
        }
        let final_dur = diminished_ms.max(1) as u32;
        if target_guid == player_guid {
            host.apply_aura_with_effect_mask_and_provenance_like_cpp(
                spell_id, aura_caster_guid, final_dur, player_aura_flags, effect_mask, provenance, true,
            )?;
            super::combo_and_duration::apply_combo_scaled_aura_amounts_like_cpp(
                host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                player_guid, effect_mask, metadata,
            );
            crate::record_diminishing_aura_applied_for_host_target_like_cpp(host, player_guid, dr_group);
            crate::sync_player_cc_unit_flags_like_cpp(host);
        } else if target_guid.is_creature()
            && !super::totem_and_summon::is_creature_totem_immuned_to_spell_auras_like_cpp(host, target_guid, spell_info, effect_mask)
        {
            host.apply_creature_aura_with_provenance_like_cpp(
                spell_id, aura_caster_guid, target_guid, effect_mask, final_dur, provenance,
            )?;
            super::combo_and_duration::apply_combo_scaled_aura_amounts_like_cpp(
                host, spell_info, spell_id, spell_difficulty_id, aura_caster_guid,
                target_guid, effect_mask, metadata,
            );
            crate::record_diminishing_aura_applied_for_host_target_like_cpp(host, target_guid, dr_group);
            crate::sync_creature_cc_unit_flags_like_cpp(host, target_guid);
        } else if target_guid.is_player() {
            let _ = super::area_aura_tick::apply_remote_player_area_aura_like_cpp(
                host, target_guid, spell_id, spell_difficulty_id, aura_caster_guid,
                final_dur, player_aura_flags, effect_mask,
            );
            crate::record_diminishing_aura_applied_for_host_target_like_cpp(host, target_guid, dr_group);
        }
        super::execution_support::apply_vehicle_and_charm_aura_side_effects_like_cpp(
            host, spell_info, aura_caster_guid, target_guid, effect_mask,
        );
    }
    Ok(())
}
