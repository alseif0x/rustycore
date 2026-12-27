// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! The represented spell execution entry point that drives effect application
//! (#1363 slice 9d), from the World `session/spell_effects/execution.rs`.

use super::*;

pub(crate) fn spell_go_original_cast_id_like_cpp(
    metadata: SpellCastMetadata,
    cast_id: ObjectGuid,
    selected_full_server_aura: bool,
) -> ObjectGuid {
    if metadata.server_normal_cast_like_cpp || selected_full_server_aura {
        metadata.original_cast_id
    } else {
        metadata.original_cast_id_or(cast_id)
    }
}

pub async fn execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    mut target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    mut spell_visual: wow_packet::packets::spell::SpellCastVisual,
    mut target_data: SpellTargetData,
    mut metadata: SpellCastMetadata,
) -> Result<(), &'static str> {
    let player_guid = host.player_guid().ok_or("No player GUID")?;
    let caster_guid = metadata.caster_guid_override.unwrap_or(player_guid);
    let selected_aura_routes = super::execution_support::selected_aura_execution_routes_like_cpp(
        host,
        spell_id,
        player_guid,
        target_guid,
        caster_guid,
        metadata,
    );
    let player_resurrection_sickness = selected_aura_routes.player_resurrection_sickness;
    let server_triggered_resurrection_sickness =
        selected_aura_routes.server_triggered_resurrection_sickness;
    let server_triggered_player_ghost_wisp =
        selected_aura_routes.server_triggered_player_ghost_wisp;
    let selected_full_server_aura = selected_aura_routes.selected_full_server_aura();
    let selected_execution_effects = selected_aura_routes.selected_effects();
    let mut effect_route_context = super::execution_support::SpellEffectRouteContextLikeCpp {
        player_guid,
        target_guid,
        selected_aura_constructor: selected_execution_effects,
        spell_has_no_unrepresented_runtime_hooks: u32::try_from(spell_id)
            .is_ok_and(|spell_id| host.spell_has_no_unrepresented_runtime_hooks_like_cpp(spell_id)),
        has_registered_spell_script: u32::try_from(spell_id).is_ok_and(|sid| {
            crate::spell_scripts::has_registered_spell_script_like_cpp(
                host.hub_ref()
                    .catalogs
                    .spell_catalogs
                    .spell_script_names_store_like_cpp()
                    .map(AsRef::as_ref),
                sid,
            )
        }),
    };
    let mut script_state = crate::spell_scripts::SpellCastScriptStateLikeCpp::default();
    if selected_execution_effects {
        spell_visual.spell_visual_id = super::selected_cast_visual::resolve(host, spell_id)?;
    }

    // Native normal Player casts execute the exact key admitted during
    // prepare and resolve each represented payload family through the
    // canonical difficulty chain. They do not borrow the legacy key-zero
    // payload. A full-mask
    // selected server aura may instead use a transient carrier after its
    // exact nonzero key is proven; its effects and attributes come from the
    // selected rows, and the carrier is never installed in SpellStore.
    let (legacy_spell_info, has_difficulty_zero_key, normal_spell_info) = {
        let spell_store = host
            .hub_ref()
            .catalogs
            .spell_store()
            .ok_or("Spell not found")?;
        let has_difficulty_zero_key = u32::try_from(spell_id)
            .ok()
            .is_some_and(|spell_id| spell_store.contains_spell_info_exact_like_cpp(spell_id, 0));
        let normal_spell_info = if metadata.server_normal_cast_like_cpp {
            let actual_difficulty = metadata
                .actual_spell_difficulty_id_like_cpp
                .ok_or("Normal Player cast lost selected SpellInfo difficulty")?;
            let difficulties = host
                .hub_ref()
                .catalogs
                .difficulty_store()
                .map(AsRef::as_ref);
            Some(
                spell_store
                    .spell_info_for_exact_key_like_cpp(spell_id, actual_difficulty, difficulties)
                    .map_err(|error| {
                        tracing::warn!(
                            spell_id,
                            actual_difficulty,
                            ?error,
                            "Normal Player cast SpellInfo payload unavailable"
                        );
                        "Normal Player cast SpellInfo payload unavailable"
                    })?
                    .ok_or("Normal Player cast exact SpellInfo key unavailable")?,
            )
        } else {
            None
        };
        (
            spell_store.get(spell_id).cloned(),
            has_difficulty_zero_key,
            normal_spell_info,
        )
    };
    let mut transient_selected_threat_plan = None;
    let mut spell_info = match normal_spell_info {
        Some(spell_info) => spell_info,
        None => match legacy_spell_info {
            Some(spell_info) => spell_info,
            None if selected_full_server_aura && !has_difficulty_zero_key => {
                let (spell_info, threat_plan) =
                    super::selected_effects::resolve_transient_full_aura(host, spell_id)?;
                transient_selected_threat_plan = Some(threat_plan);
                spell_info
            }
            None => return Err("Spell not found"),
        },
    };
    let selected_cast_threat_plan = if selected_execution_effects {
        match transient_selected_threat_plan {
            Some(threat_plan) => threat_plan,
            None => super::selected_effects::resolve(host, spell_id, &mut spell_info)?,
        }
    } else {
        super::selected_effects::SelectedCastThreatPlan::Legacy
    };
    let effect_type = spell_info.effect_type;
    let effect_base_points = spell_info.effect_base_points;

    info!(
        account = host.core().account_id,
        spell_id = spell_id,
        target = ?target_guid,
        effect_type = effect_type,
        "Executing spell effect"
    );

    let is_delayed_impact = metadata.delayed_missile_impact_like_cpp;
    let spell_difficulty_id = metadata
        .actual_spell_difficulty_id_like_cpp
        .unwrap_or_else(|| host.core().current_map_difficulty_id_like_cpp());

    // C++ `Spell::GetCurrentContainer()` (`Spell.cpp:7906-7909`):
    // - Non-triggered `SPELL_ATTR2_AUTO_REPEAT` arms `CURRENT_AUTOREPEAT_SPELL`
    //   (Hunter `Auto Shot` / Wand `Shoot`) and fires immediately when ready.
    // - Non-triggered `SPELL_ATTR0_ON_NEXT_SWING*` arms `CURRENT_MELEE_SPELL`
    //   (`Heroic Strike`, `Cleave`, `Maul`, `Raptor Strike`, `Rune Strike`)
    //   without consuming GCD; `Unit::AttackerStateUpdate` triggers it on the
    //   next ready non-extra `BASE_ATTACK` swing.
    if !is_delayed_impact
        && caster_guid == player_guid
        && (metadata.trigger_cast_flags_like_cpp & wow_entities::TRIGGERED_IGNORE_GCD_LIKE_CPP) == 0
    {
        let (is_auto_repeat, is_on_next_swing) = {
            let hub = host.hub_ref();
            let store = hub.catalogs.spell_store().map(AsRef::as_ref);
            let diffs = hub.catalogs.difficulty_store().map(AsRef::as_ref);
            (
                crate::is_auto_repeat_ranged_spell_like_cpp(
                    store,
                    spell_id,
                    spell_difficulty_id,
                    diffs,
                ),
                crate::is_on_next_swing_melee_spell_like_cpp(
                    store,
                    spell_id,
                    spell_difficulty_id,
                    diffs,
                ),
            )
        };
        if is_auto_repeat {
            if let Err(reason) = crate::arm_auto_repeat_spell_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                spell_id,
                target_guid,
                cast_id,
                spell_visual.clone(),
                target_data,
                metadata,
            )
            .await
            {
                host.send_packet(&wow_packet::packets::spell::CastFailed {
                    cast_id,
                    spell_id,
                    visual: spell_visual,
                    reason: reason as i32,
                    fail_arg1: 0,
                    fail_arg2: 0,
                });
            }
            return Ok(());
        }
        if is_on_next_swing {
            if let Err(reason) = crate::arm_on_next_swing_melee_spell_like_cpp(
                host,
                spell_id,
                target_guid,
                cast_id,
                spell_visual.clone(),
                target_data,
                metadata,
            ) {
                host.send_packet(&wow_packet::packets::spell::CastFailed {
                    cast_id,
                    spell_id,
                    visual: spell_visual,
                    reason: reason as i32,
                    fail_arg1: 0,
                    fail_arg2: 0,
                });
            }
            return Ok(());
        }
    }

    if is_delayed_impact {
        if !super::channel_and_missile::delayed_missile_target_still_valid_like_cpp(
            host,
            spell_id,
            spell_difficulty_id,
            caster_guid,
            target_guid,
        ) {
            return Ok(());
        }
    }

    // Capture C++ `Spell::m_runesState` before `TakePower` / `EffectActivateRune`
    // so `SendSpellGo` publishes `RemainingRunes { start, count }`.
    if !is_delayed_impact && metadata.start_runes_state_like_cpp.is_none() {
        metadata.start_runes_state_like_cpp = host
            .core()
            .with_owned_player_like_cpp(crate::player_cast::player_runes_state_mask_like_cpp);
    }

    let represented_focus_object = if is_delayed_impact {
        None
    } else {
        let Some(focus) = prepare_represented_spell_execution_like_cpp(
            host,
            &spell_info,
            &target_data,
            player_guid,
            target_guid,
            selected_execution_effects,
            spell_id,
            cast_id,
            &spell_visual,
            metadata,
        )?
        else {
            return Ok(());
        };
        focus
    };
    if !is_delayed_impact && metadata.from_client {
        let taken = host
            .split_spell_state_mut()
            .0
            .take_last_taken_power_costs_like_cpp();
        if !taken.is_empty() {
            metadata.consumed_power_costs_like_cpp = taken;
        }
    }

    // C++ `Spell::SelectExplicitTargets` (`Spell.cpp:707-734`): redirect hostile
    // single-target Magic (`SPELL_AURA_SPELL_MAGNET`) or Melee/Ranged
    // (`SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS`) casts before implicit target
    // resolution, `SMSG_SPELL_GO`, missile travel, and effect execution.
    if !is_delayed_impact
        && let Some(redirect) = super::target_redirect::resolve_explicit_spell_redirect_like_cpp(
            host,
            &spell_info,
            spell_id,
            spell_difficulty_id,
            caster_guid,
            target_guid,
            &target_data,
        )
    {
        target_guid = redirect.redirected_target_guid;
        effect_route_context.target_guid = target_guid;
        target_data.unit = target_guid;
        target_data.flags |= super::target_redirect::TARGET_FLAG_UNIT_LIKE_CPP;
    }

    // C++ `Spell::SelectSpellTargets` resolves implicit destinations in
    // effect/target order before `Spell::SendSpellGo`; later selections
    // replace earlier ones through `SpellCastTargets::ModDst`.
    let ResolvedSpellEffectTargetsLikeCpp {
        target_data,
        spell_go_target_data,
        effect_target_data_like_cpp,
    } = resolve_spell_effect_target_data_like_cpp(
        host,
        spell_id,
        caster_guid,
        &spell_info,
        target_data,
        represented_focus_object,
        selected_full_server_aura,
    );
    let mut resolved_multi_targets =
        super::area_targets::resolve_multi_target_spell_unit_targets_like_cpp(
            host,
            &spell_info,
            spell_id,
            spell_difficulty_id,
            caster_guid,
            target_guid,
            &target_data,
            &effect_target_data_like_cpp,
        );
    let mut hit_targets = if resolved_multi_targets.has_multi_target_effects {
        resolved_multi_targets.hit_targets.clone()
    } else {
        super::target_resolution::spell_go_hit_targets_like_cpp(
            &spell_info,
            &target_data,
            target_guid,
        )
    };
    super::target_resolution::apply_spell_script_target_select_hooks_like_cpp(
        host,
        spell_id,
        caster_guid,
        &mut resolved_multi_targets,
        &mut hit_targets,
        &mut script_state,
    );

    let spell_visual_id = spell_visual.spell_visual_id;
    let mut deferred_server_normal_cast_item_use = false;
    let mut take_server_normal_cast_item_before_effects = false;

    if !is_delayed_impact {
        if metadata.server_normal_cast_like_cpp {
            match host.server_normal_pre_go_like_cpp(&spell_info, cast_id, &spell_visual, metadata)
            {
                Ok(plan) => {
                    metadata = plan.metadata;
                    let taken = host
                        .split_spell_state_mut()
                        .0
                        .take_last_taken_power_costs_like_cpp();
                    if !taken.is_empty() {
                        metadata.consumed_power_costs_like_cpp = taken;
                    }
                    deferred_server_normal_cast_item_use = plan.take_cast_item;
                    take_server_normal_cast_item_before_effects =
                        plan.take_cast_item_before_effects;
                }
                Err(failure) => {
                    if std::env::var_os("RUSTYCORE_DEATH_TIMER_TRACE").is_some() {
                        tracing::info!(
                            spell_id,
                            caster_guid = ?caster_guid,
                            ?failure,
                            "RUST_STUCK server_normal_pre_go_failure"
                        );
                    }
                    let (reason, fail_arg1, fail_arg2, unavailable) =
                        server_normal_pre_go_failure_publication_like_cpp(failure);
                    if !matches!(failure, super::ServerNormalPreGoFailureLikeCpp::Power) {
                        host.send_packet(&wow_packet::packets::spell::CastFailed {
                            cast_id,
                            spell_id,
                            visual: spell_visual.clone(),
                            reason,
                            fail_arg1,
                            fail_arg2,
                        });
                    }
                    publish_player_cast_interrupted_frames_like_cpp(
                        host,
                        metadata,
                        cast_id,
                        spell_id,
                        &spell_visual,
                    );
                    if let Some(reason) = unavailable {
                        return Err(reason);
                    }
                    return Ok(());
                }
            }
        }

        let is_channeled = host
            .hub_ref()
            .catalogs
            .spell_store()
            .is_some_and(|store| store.is_channeled_like_cpp(spell_id));
        let travel_time_ms = if !is_channeled {
            super::channel_and_missile::calculate_missile_travel_time_ms_like_cpp(
                host,
                spell_id,
                spell_difficulty_id,
                caster_guid,
                target_guid,
                &target_data,
                metadata,
            )
        } else {
            0
        };
        metadata.missile_travel_time_ms_like_cpp = travel_time_ms;

        // C++ `Spell::HandleLaunchPhase` (`Spell.cpp:3835`) runs before
        // `SendSpellGo` (`Spell.cpp:3843`); `Spell::EffectActivateRune` executes
        // strictly in `SPELL_EFFECT_HANDLE_LAUNCH` (`SpellEffects.cpp:4829`) so
        // `RemainingRunes.Count` reflects post-activation runes.
        super::summon_and_world_effects::apply_activate_rune_launch_effects_like_cpp(
            host,
            &spell_info,
            caster_guid,
            player_guid,
        );
        super::completion::run_launch_phase_spell_scripts_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            spell_id,
            caster_guid,
            target_guid,
            metadata.proc_chain_length_like_cpp,
            &mut script_state,
        )
        .await;

        // Send SMSG_SPELL_GO
        use wow_packet::packets::spell::SpellGoPkt;

        // C++ `SendSpellGo` samples the power that remains after the debit
        // above. Triggered consumers keep their own explicit metadata flags;
        // normal client defaults are never imposed on them.
        let go_phase = crate::PlayerCastPublicationPhaseLikeCpp::Go;
        let publishes_player_cast =
            metadata.client_cast_id.is_some() || metadata.server_normal_cast_like_cpp;
        let (cast_data, cast_flags) = if publishes_player_cast {
            player_cast_publication_like_cpp(host, &spell_info, &metadata, go_phase)
        } else {
            (Default::default(), metadata.cast_flags)
        };
        let send_spell_go =
            if server_triggered_resurrection_sickness || server_triggered_player_ghost_wisp {
                super::resurrection_sickness::should_send_resurrection_sickness_spell_go(
                    host,
                    spell_id,
                    spell_visual.spell_visual_id,
                )?
            } else {
                true
            };
        if send_spell_go {
            let go_caster_guid = if metadata.server_normal_cast_like_cpp {
                metadata.cast_item_guid.unwrap_or(caster_guid)
            } else {
                caster_guid
            };
            let go_pkt = SpellGoPkt {
                cast_data,
                caster: go_caster_guid,
                cast_id,
                original_cast_id: spell_go_original_cast_id_like_cpp(
                    metadata,
                    cast_id,
                    selected_full_server_aura,
                ),
                spell_id,
                visual: spell_visual.clone(),
                cast_flags,
                cast_flags_ex: metadata.cast_flags_ex,
                cast_time_ms: wow_world_core::session::game_time_ms_like_cpp(),
                target: spell_go_target_data,
                hit_targets,
                miss_targets: Vec::new(),
            };
            if publishes_player_cast {
                publish_player_cast_frame_like_cpp(
                    host,
                    metadata,
                    wow_packet::ServerPacket::to_bytes(&go_pkt),
                );
            } else {
                host.send_packet(&go_pkt);
            }
            if caster_guid != player_guid && caster_guid.is_any_type_creature() {
                host.broadcast_creature_packet_to_visible_set_like_cpp(
                    caster_guid,
                    wow_packet::ServerPacket::to_bytes(&go_pkt),
                );
            }
        }
        if take_server_normal_cast_item_before_effects && deferred_server_normal_cast_item_use {
            metadata = host.take_server_normal_cast_item_like_cpp(&spell_info, metadata)?;
        }
        // #1444 H3: TrinityCore `Spell::_cast` raises `OnPlayerSpellCast` for a
        // player caster (`Spell.cpp:3671`). Modules observe a cast that already
        // happened, so it is raised once SMSG_SPELL_GO is out and before the
        // effects apply; a creature or GameObject caster raises nothing.
        if caster_guid == player_guid && host.spell_cast_hook_wanted_like_cpp() {
            host.spell_cast_hook_like_cpp(&crate::SpellCastHookEventLikeCpp {
                guid: player_guid,
                spell_id: spell_id as u32,
                cast_id,
                target_guid,
                triggered: metadata.trigger_cast_flags_like_cpp != 0,
            });
        }
        // C++ `Spell::cast` (`Spell.cpp:3803-3814`): fire `UseItem` (`41`, unless
        // `TRIGGERED_IGNORE_CAST_ITEM`) and `CastSpell` (`29`) once per cast launch
        // (outside delayed-impact reentry).
        if caster_guid == player_guid {
            if (metadata.trigger_cast_flags_like_cpp
                & wow_entities::TRIGGERED_IGNORE_CAST_ITEM_LIKE_CPP)
                == 0
                && let Some(item_entry) = metadata.cast_item_entry
                && item_entry > 0
            {
                let _ = host
                    .hub_ref()
                    .update_achievement_criteria_with_asset_like_cpp(
                        wow_world_core::session::CriteriaTypeLikeCpp::UseItem,
                        item_entry,
                        1,
                    );
            }
            if spell_id > 0 {
                let _ = host
                    .hub_ref()
                    .update_achievement_criteria_with_asset_like_cpp(
                        wow_world_core::session::CriteriaTypeLikeCpp::CastSpell,
                        spell_id as u32,
                        1,
                    );
            }
        }

        // C++ `Spell::cast` (`Spell.cpp:3854-3868`): projectile/delayed spells
        // enter `SPELL_STATE_DELAYED` after `SendSpellGo`, `TakeCastItem`, and
        // `SendSpellCooldown`, deferring effect hits until `m_delayMoment`.
        if travel_time_ms > 0 && !is_channeled {
            if deferred_server_normal_cast_item_use && !take_server_normal_cast_item_before_effects
            {
                metadata = host.take_server_normal_cast_item_like_cpp(&spell_info, metadata)?;
            }
            super::completion::record_player_spell_cooldowns_like_cpp(
                host,
                spell_id,
                caster_guid,
                player_guid,
                &spell_info,
                metadata,
                selected_full_server_aura,
            );
            super::channel_and_missile::enqueue_delayed_missile_impact_like_cpp(
                host,
                spell_id,
                caster_guid,
                target_guid,
                cast_id,
                spell_visual,
                target_data,
                metadata,
                travel_time_ms,
            );
            return Ok(());
        }

        // C++ `Spell::handle_immediate` (`Spell.cpp:3967-3999`): start channeling
        // after `SendSpellGo` and before immediate/area effects apply.
        if is_channeled && caster_guid == player_guid {
            let _ = super::channel_and_missile::start_channeled_spell_like_cpp(
                host,
                &spell_info,
                spell_id,
                spell_difficulty_id,
                caster_guid,
                target_guid,
                cast_id,
                &spell_visual,
                &target_data,
                metadata,
            );
        }
    }
    apply_post_spell_go_target_effects_like_cpp(
        host,
        creature_spawn_catalogs,
        &spell_info,
        &target_data,
        &effect_target_data_like_cpp,
        spell_id,
        caster_guid,
        target_guid,
        spell_visual_id,
        effect_type,
        effect_base_points,
    )
    .await;

    let force_visibility_after_gameobject_summon = apply_spell_gameobject_summon_effects_like_cpp(
        host,
        spell_id,
        &spell_info,
        &target_data,
        &effect_target_data_like_cpp,
        represented_focus_object,
    );
    if force_visibility_after_gameobject_summon {
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }

    host.split_spell_state_mut()
        .0
        .reset_cast_primary_target_missed_like_cpp();

    super::completion::run_spell_script_phase_hook_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        crate::spell_scripts::SpellHookKindLikeCpp::BeforeHit,
        spell_id,
        caster_guid,
        target_guid,
        metadata.proc_chain_length_like_cpp,
        &mut script_state,
    )
    .await;
    let (proc_damage_dealt, proc_heal_dealt, proc_did_dispel) =
        super::execution_effects::execute_direct_spell_effects_like_cpp(
            host,
            super::execution_effects::DirectSpellEffectsContextLikeCpp {
                item_guid_generator,
                creature_spawn_catalogs,
                spell_id,
                target_guid,
                cast_id,
                target_data: &target_data,
                metadata,
                player_guid,
                caster_guid,
                effect_route_context,
                spell_info: &spell_info,
                effect_type,
                effect_base_points,
                spell_difficulty_id,
                effect_target_data_like_cpp: &effect_target_data_like_cpp,
                resolved_multi_targets: &resolved_multi_targets,
                spell_visual_id,
                script_state: &mut script_state,
            },
        )
        .await?;
    super::completion::run_spell_script_phase_hook_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        crate::spell_scripts::SpellHookKindLikeCpp::OnHit,
        spell_id,
        caster_guid,
        target_guid,
        metadata.proc_chain_length_like_cpp,
        &mut script_state,
    )
    .await;

    super::combo_and_duration::maybe_refund_power_cost_on_miss_like_cpp(
        host,
        spell_id,
        spell_difficulty_id,
        caster_guid,
        target_guid,
        metadata,
    );

    super::execution_auras::apply_spell_aura_effects_like_cpp(
        host,
        super::execution_auras::SpellAuraEffectsContextLikeCpp {
            spell_id,
            target_guid,
            cast_id,
            metadata,
            player_guid,
            caster_guid,
            player_resurrection_sickness,
            server_triggered_player_ghost_wisp,
            spell_info: &spell_info,
            spell_difficulty_id,
            spell_visual_id,
            resolved_multi_targets: &resolved_multi_targets,
        },
    )?;
    super::completion::run_spell_script_phase_hook_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        crate::spell_scripts::SpellHookKindLikeCpp::AfterHit,
        spell_id,
        caster_guid,
        target_guid,
        metadata.proc_chain_length_like_cpp,
        &mut script_state,
    )
    .await;

    apply_primary_spell_effect_fallback_like_cpp(
        host,
        effect_type,
        &spell_info,
        spell_id,
        player_guid,
        cast_id,
        spell_visual_id,
        effect_route_context,
    )?;

    // C++ `Spell::DoSpellHitOnUnit` (`Spell.cpp:3105`): fire `CriteriaType::BeSpellTarget` (`28`)
    // at spell impact. Remote hostile direct-damage spells award `BeSpellTarget` inside
    // `apply_pvp_spell_damage_and_kill_like_cpp` strictly on resolved `Hit` (never on miss/immune).
    if spell_id > 0 {
        let effective_hit_target = if target_guid.is_empty() && caster_guid == player_guid {
            player_guid
        } else {
            target_guid
        };
        if effective_hit_target == player_guid {
            let _ = host
                .hub_ref()
                .update_achievement_criteria_with_asset_like_cpp(
                    wow_world_core::session::CriteriaTypeLikeCpp::BeSpellTarget,
                    spell_id as u32,
                    1,
                );
        } else if effective_hit_target.is_player() {
            let has_pvp_damage_effect = if spell_info.effects().is_empty() {
                is_direct_pvp_damage_effect_like_cpp(effect_type)
            } else {
                spell_info
                    .effects()
                    .iter()
                    .any(|eff| is_direct_pvp_damage_effect_like_cpp(eff.effect))
            };
            if !has_pvp_damage_effect {
                let _ = host
                    .hub_ref()
                    .update_remote_player_criteria_with_asset_like_cpp(
                        effective_hit_target,
                        wow_world_core::session::CriteriaTypeLikeCpp::BeSpellTarget,
                        spell_id as u32,
                        1,
                    );
            }
        }
    }

    let proc_school_mask = host
        .hub_ref()
        .catalogs
        .spell_store()
        .and_then(|store| {
            store.hit_metadata_for_difficulty_like_cpp(
                spell_id,
                spell_difficulty_id,
                host.hub_ref()
                    .catalogs
                    .difficulty_store()
                    .map(AsRef::as_ref),
            )
        })
        .map_or(1u8, |m| m.school_mask.max(1));

    // C++ `Spell::TargetInfo::DoDamageAndTriggers` (`Spell.cpp:3003-3007`) and
    // `Spell::GOTargetInfo::DoTargetSpellHit` (`Spell.cpp:3049-3053`): dispatch
    // `SMART_EVENT_SPELLHIT` (`8`) for GameObjects and non-direct-damage creature
    // spells (direct-damage creature spells fire strictly on Hit in `creature_damage.rs`),
    // plus `SMART_EVENT_SPELLHIT_TARGET` (`31`) when the caster is a creature.
    if spell_id > 0 {
        let smart_target = if !target_guid.is_empty() {
            target_guid
        } else if !target_data.unit.is_empty() {
            target_data.unit
        } else {
            ObjectGuid::EMPTY
        };
        let has_direct_damage_effect = if spell_info.effects().is_empty() {
            is_direct_pvp_damage_effect_like_cpp(effect_type)
        } else {
            spell_info
                .effects()
                .iter()
                .any(|eff| is_direct_pvp_damage_effect_like_cpp(eff.effect))
        };
        if smart_target.is_game_object()
            || (smart_target.is_any_type_creature() && !has_direct_damage_effect)
        {
            wow_world_core::session::dispatch_combat_smart_ai_hook_like_cpp(
                host.core(),
                wow_world_core::session::SmartCombatHookEventLikeCpp::SpellHit {
                    target_guid: smart_target,
                    caster_guid: (!caster_guid.is_empty()).then_some(caster_guid),
                    spell_id: spell_id as u32,
                    school_mask: u32::from(proc_school_mask),
                },
            );
        }
        if caster_guid.is_any_type_creature() && !smart_target.is_empty() {
            wow_world_core::session::dispatch_combat_smart_ai_hook_like_cpp(
                host.core(),
                wow_world_core::session::SmartCombatHookEventLikeCpp::SpellHitTarget {
                    caster_guid,
                    target_guid: smart_target,
                    spell_id: spell_id as u32,
                    school_mask: u32::from(proc_school_mask),
                },
            );
        }
    }

    if deferred_server_normal_cast_item_use && !take_server_normal_cast_item_before_effects {
        metadata = host.take_server_normal_cast_item_like_cpp(&spell_info, metadata)?;
    }

    let proc_has_power_cost = spell_info
        .power_costs
        .iter()
        .any(|c| c.mana_cost > 0 || c.power_cost_pct > 0.0 || c.power_cost_max_pct > 0.0);

    complete_spell_execution_like_cpp(
        host,
        spell_id,
        caster_guid,
        target_guid,
        player_guid,
        spell_info,
        metadata,
        selected_full_server_aura,
        selected_cast_threat_plan,
    )?;
    super::completion::run_after_cast_and_delayed_scripts_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        spell_id,
        caster_guid,
        target_guid,
        player_guid,
        metadata.proc_chain_length_like_cpp,
        &mut script_state,
    )
    .await;

    // Issue #33: dispatch C++ `Unit::ProcSkillsAndAuras` after spell effects and
    // completion packets have been published.
    let (type_mask_actor, type_mask_action_target, spell_type_mask, spell_phase_mask) =
        if proc_damage_dealt > 0 {
            (
                [
                    wow_data::spell::PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP,
                    wow_data::spell::PROC_FLAG_2_CAST_SUCCESSFUL_LIKE_CPP,
                ],
                [
                    wow_data::spell::PROC_FLAG_TAKE_HARMFUL_SPELL_LIKE_CPP
                        | wow_data::spell::PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP,
                    0,
                ],
                wow_data::spell::PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
                wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP
                    | wow_data::spell::PROC_SPELL_PHASE_FINISH_LIKE_CPP,
            )
        } else if proc_heal_dealt > 0 {
            (
                [
                    wow_data::spell::PROC_FLAG_DEAL_HELPFUL_SPELL_LIKE_CPP,
                    wow_data::spell::PROC_FLAG_2_CAST_SUCCESSFUL_LIKE_CPP,
                ],
                [wow_data::spell::PROC_FLAG_TAKE_HELPFUL_SPELL_LIKE_CPP, 0],
                wow_data::spell::PROC_SPELL_TYPE_HEAL_LIKE_CPP,
                wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP
                    | wow_data::spell::PROC_SPELL_PHASE_FINISH_LIKE_CPP,
            )
        } else {
            (
                [
                    wow_data::spell::PROC_FLAG_DEAL_HELPFUL_SPELL_LIKE_CPP,
                    wow_data::spell::PROC_FLAG_2_CAST_SUCCESSFUL_LIKE_CPP,
                ],
                [0, 0],
                wow_data::spell::PROC_SPELL_TYPE_NO_DMG_HEAL_LIKE_CPP,
                wow_data::spell::PROC_SPELL_PHASE_CAST_LIKE_CPP
                    | wow_data::spell::PROC_SPELL_PHASE_FINISH_LIKE_CPP,
            )
        };
    let proc_hit_mask = if proc_did_dispel {
        wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP | wow_data::spell::PROC_HIT_DISPEL_LIKE_CPP
    } else {
        wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP
    };
    let spell_phase_mask = if proc_did_dispel {
        spell_phase_mask | wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP
    } else {
        spell_phase_mask
    };
    let proc_event = crate::ProcEventRuntimeInfoLikeCpp {
        actor_guid: caster_guid,
        action_target_guid: target_guid,
        type_mask_actor,
        type_mask_action_target,
        spell_type_mask,
        spell_phase_mask,
        hit_mask: proc_hit_mask,
        school_mask: proc_school_mask,
        triggering_spell_id: Some(spell_id),
        triggering_spell_difficulty: spell_difficulty_id,
        triggering_spell_is_triggered: metadata.trigger_cast_flags_like_cpp != 0,
        triggering_spell_from_item: metadata.cast_item_entry.is_some()
            || metadata.cast_item_guid.is_some(),
        triggering_spell_triggered_by_aura_spell_id: metadata.triggering_aura_spell_id_like_cpp,
        triggering_spell_proc_chain_length: metadata.proc_chain_length_like_cpp,
        triggering_spell_has_positive_power_cost: Some(proc_has_power_cost),
        damage_amount: proc_damage_dealt,
        heal_amount: proc_heal_dealt,
        ..Default::default()
    };
    let _ = crate::trigger_auras_proc_on_event_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        &proc_event,
    )
    .await;

    Ok(())
}

fn is_direct_pvp_damage_effect_like_cpp(effect: u32) -> bool {
    use wow_data::spell::spell_effect_types as et;
    matches!(
        effect,
        et::SPELL_EFFECT_SCHOOL_DAMAGE
            | et::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
            | et::SPELL_EFFECT_WEAPON_DAMAGE
            | et::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
            | et::SPELL_EFFECT_NORMALIZED_WEAPON_DMG
            | et::SPELL_EFFECT_HEALTH_LEECH
            | et::SPELL_EFFECT_POWER_BURN
    )
}

fn server_normal_pre_go_failure_publication_like_cpp(
    failure: super::ServerNormalPreGoFailureLikeCpp,
) -> (i32, i32, i32, Option<&'static str>) {
    match failure {
        super::ServerNormalPreGoFailureLikeCpp::MissingReagent(entry_id) => (
            wow_constants::SpellCastResult::Reagents as i32,
            entry_id as i32,
            0,
            None,
        ),
        super::ServerNormalPreGoFailureLikeCpp::MissingCurrency(currency_id) => (
            wow_constants::SpellCastResult::Reagents as i32,
            -1,
            i32::from(currency_id),
            None,
        ),
        super::ServerNormalPreGoFailureLikeCpp::Power => (
            wow_constants::SpellCastResult::DontReport as i32,
            0,
            0,
            None,
        ),
        super::ServerNormalPreGoFailureLikeCpp::Unavailable(reason) => {
            tracing::warn!(reason, "Normal Player pre-GO authority unavailable");
            (
                wow_constants::SpellCastResult::SpellUnavailable as i32,
                0,
                0,
                Some(reason),
            )
        }
    }
}

#[cfg(test)]
#[path = "../../unit_tests/execution_session_tests.rs"]
mod tests;
