// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Final cast bookkeeping after the represented effect phases have completed.

use super::SpellExecutionHostLikeCpp;
use super::selected_effects::SelectedCastThreatPlan;
use crate::effect_session::{
    apply_selected_spell_initial_threat, apply_spell_initial_threat_like_cpp,
    send_spell_execute_log_like_cpp,
};
use std::time::Instant;
use wow_core::ObjectGuid;
use wow_entities::SpellCastMetadata;

pub(super) fn complete_spell_execution_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    spell_info: wow_data::SpellInfo,
    metadata: SpellCastMetadata,
    selected_full_server_aura: bool,
    selected_cast_threat_plan: SelectedCastThreatPlan,
) -> Result<(), &'static str> {
    // C++ `Spell::FinishTargetProcessing` (`Spell.cpp:8493-8496`) publishes
    // the execute log once every effect of the cast has resolved.
    send_spell_execute_log_like_cpp(host, spell_id, caster_guid);

    match selected_cast_threat_plan {
        SelectedCastThreatPlan::Legacy => {
            let mut threat_spell_info = spell_info.clone();
            let difficulty = host.core().current_map_difficulty_id_like_cpp();
            if let Some(effects) = host.hub_ref().catalogs.spell_store().and_then(|store| {
                store.effects_for_difficulty_like_cpp(
                    spell_id,
                    difficulty,
                    host.hub_ref()
                        .catalogs
                        .difficulty_store()
                        .map(AsRef::as_ref),
                )
            }) {
                threat_spell_info.effects = effects.to_vec();
            }
            apply_spell_initial_threat_like_cpp(
                host,
                spell_id,
                caster_guid,
                target_guid,
                wow_data::represented_spell_is_positive_like_cpp(&threat_spell_info),
            );
        }
        SelectedCastThreatPlan::ExcludedByAttributes => {}
        SelectedCastThreatPlan::Selected {
            whole_spell_positive,
            attributes,
        } => apply_selected_spell_initial_threat(
            host,
            spell_id,
            caster_guid,
            target_guid,
            whole_spell_positive,
            &attributes,
        ),
    }

    // The selected route uses TRIGGERED_FULL_MASK, including
    // TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD (SpellDefines.h:243-261).
    // Spell::SendSpellCooldown delegates to SpellHistory::HandleCooldowns,
    // which returns for that flag (Spell.cpp:4195-4203;
    // SpellHistory.cpp:252-255). Skip this route's represented cooldown
    // bookkeeping without changing already stored history; this gate is
    // scoped to the selected healer auras, not every FULL-mask cast or every
    // cast carrying generic ignore-GCD metadata.
    if !metadata.delayed_missile_impact_like_cpp {
        record_player_spell_cooldowns_like_cpp(
            host,
            spell_id,
            caster_guid,
            player_guid,
            &spell_info,
            metadata,
            selected_full_server_aura,
        );
    }

    Ok(())
}

/// Execute a single `SpellScript` lifecycle hook and flush emitted actions outside map locks.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_spell_script_phase_hook_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    hook: crate::spell_scripts::SpellHookKindLikeCpp,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    recursion_depth: i32,
    script_state: &mut crate::spell_scripts::SpellCastScriptStateLikeCpp,
) {
    let store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    let actions = crate::spell_scripts::run_session_spell_lifecycle_hook_like_cpp(
        host.core(),
        store.as_deref(),
        hook,
        spell_id,
        caster_guid,
        target_guid,
        script_state,
    );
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
}

/// Run C++ launch-phase hooks (`BeforeCast` -> `OnCast` -> `EffectLaunch`) in exact order.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_launch_phase_spell_scripts_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    recursion_depth: i32,
    script_state: &mut crate::spell_scripts::SpellCastScriptStateLikeCpp,
) {
    use crate::spell_scripts::SpellHookKindLikeCpp as Hk;
    for hook in [Hk::BeforeCast, Hk::OnCast, Hk::EffectLaunch] {
        run_spell_script_phase_hook_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            hook,
            spell_id,
            caster_guid,
            target_guid,
            recursion_depth,
            script_state,
        )
        .await;
    }
}

/// Run `AfterCast` and drain any zero-delay deferred script events queued by sync hooks.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_after_cast_and_delayed_scripts_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    recursion_depth: i32,
    script_state: &mut crate::spell_scripts::SpellCastScriptStateLikeCpp,
) {
    run_spell_script_phase_hook_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        crate::spell_scripts::SpellHookKindLikeCpp::AfterCast,
        spell_id,
        caster_guid,
        target_guid,
        recursion_depth,
        script_state,
    )
    .await;
    let _ = crate::spell_scripts::drain_and_execute_delayed_script_events_for_host_like_cpp(
        host,
        player_guid,
        0,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;
}

pub(super) fn record_player_spell_cooldowns_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
    spell_info: &wow_data::SpellInfo,
    metadata: SpellCastMetadata,
    selected_full_server_aura: bool,
) {
    if caster_guid == player_guid && !selected_full_server_aura {
        // This represented cooldown state belongs to the session player.
        // A triggered creature cast (for example innkeeper bind spell
        // 3286) must not start or advertise a player cooldown.
        if host
            .mutate_cast_execution_like_cpp(|state| {
                // A prepared client cast already started its global
                // cooldown in `Spell::prepare`; a `TRIGGERED_FULL_MASK`
                // server cast carries `TRIGGERED_IGNORE_GCD` and never
                // starts one.
                if metadata.client_cast_id.is_none()
                    && metadata.trigger_cast_flags_like_cpp
                        & wow_entities::TRIGGERED_IGNORE_GCD_LIKE_CPP
                        == 0
                    && !metadata.server_normal_cast_like_cpp
                {
                    state.last_cast_time = Some(Instant::now());
                }
                state
                    .last_cast_time_per_spell
                    .insert(spell_id, Instant::now());
            })
            .is_none()
        {
            return;
        }
        if !metadata.server_normal_cast_like_cpp
            && !host.apply_client_spell_cooldown_like_cpp(spell_info, metadata)
        {
            let actual_spell_difficulty_id = metadata
                .actual_spell_difficulty_id_like_cpp
                .or_else(|| Some(host.core().current_map_difficulty_id_like_cpp()));
            let (s, mut h) = host.split_spell_state_mut();
            // Only record genuine per-spell recovery time, never `cooldown_ms`
            // (StartRecoveryTime / GCD), which must not persist to
            // `character_spell_cooldown`.
            s.record_cast_character_spell_cooldown_like_cpp(
                &mut h,
                spell_id,
                actual_spell_difficulty_id,
                spell_info.recovery_time_ms,
            );
        }
    }
}

/// C++ `Player::RewardQuest` (`Player.cpp:14833-14858`): cast `RewardSpell` (or
/// fallback `RewardDisplaySpell[0..3]`) with `TRIGGERED_FULL_MASK` after the
/// C++ `Player::RewardQuest` (`Player.cpp:14833-14858`):
/// casts `RewardSpell` (if > 0) or each non-zero `RewardDisplaySpell` onto the
/// player after quest reward commits. Selects `questGiver` as caster only when
/// `questGiver` is a Unit, `QUEST_FLAGS_PLAYER_CAST_COMPLETE` is unset, and
/// `spellInfo` does not carry `TARGET_UNIT_CASTER` (`1`). Only casts spells
/// present in `SpellStore`, keeping synthetic quest-reward fixtures untouched.
pub async fn execute_quest_reward_spells_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    quest: &wow_data::quest::QuestTemplate,
    quest_giver_guid: ObjectGuid,
) {
    const TARGET_UNIT_CASTER_LIKE_CPP: u32 = 1;

    let Some(player_guid) = host.player_guid() else {
        return;
    };
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return;
    };
    let default_spawns = wow_world_entities::CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let owned_spawns = host.split_spell_state_ref().0.creature_spawns.clone();
    let creature_spawn_catalogs = owned_spawns.as_deref().unwrap_or(&default_spawns);

    let spell_ids: Vec<i32> = if quest.reward_spell > 0 {
        i32::try_from(quest.reward_spell).into_iter().collect()
    } else {
        quest
            .reward_display_spell
            .into_iter()
            .filter(|&id| id > 0)
            .filter_map(|id| i32::try_from(id).ok())
            .collect()
    };
    if spell_ids.is_empty() {
        return;
    }

    let player_cast_complete =
        (quest.flags & wow_constants::quest::QUEST_FLAGS_PLAYER_CAST_COMPLETE_LIKE_CPP) != 0;
    let quest_giver_is_unit =
        quest_giver_guid.is_any_type_creature() || quest_giver_guid.is_player();
    let map_difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    for spell_id in spell_ids {
        let Some(spell_info) = spell_store.get(spell_id) else {
            continue;
        };
        let has_target_unit_caster = spell_info.effects().iter().any(|effect| {
            effect.implicit_target_1 == TARGET_UNIT_CASTER_LIKE_CPP
                || effect.implicit_target_2 == TARGET_UNIT_CASTER_LIKE_CPP
        });
        let caster_guid =
            if !player_cast_complete && quest_giver_is_unit && !has_target_unit_caster {
                quest_giver_guid
            } else {
                player_guid
            };
        let mut metadata = wow_entities::SpellCastMetadata::default();
        metadata.caster_guid_override = Some(caster_guid);
        metadata.trigger_cast_flags_like_cpp = wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;
        if u32::try_from(spell_id)
            .ok()
            .is_some_and(|id| spell_store.contains_spell_info_exact_like_cpp(id, map_difficulty_id))
        {
            metadata.actual_spell_difficulty_id_like_cpp = Some(map_difficulty_id);
        }
        let _ =
            crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                spell_id,
                player_guid,
                ObjectGuid::EMPTY,
                wow_packet::packets::spell::SpellCastVisual::default(),
                wow_packet::packets::spell::SpellTargetData {
                    unit: player_guid,
                    ..Default::default()
                },
                metadata,
            )
            .await;
    }
}
