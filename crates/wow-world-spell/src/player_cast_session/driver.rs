// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! The ready-cast take and the active-cast tick (#1363 slice 9e), from the
//! World `session/player_cast.rs` and `session/player_cast/state.rs`: the
//! existing driver entry points over the canonical Player/Unit cast state.

use tracing::warn;
use wow_entities::SpellCastState;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;

pub fn take_ready_player_cast_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
) -> Option<SpellCastState> {
    #[cfg(any(test, feature = "test-fixtures"))]
    if host.test_fixtures_ref_like_cpp().is_some() && host.core().player_handle_like_cpp.is_none() {
        return host
            .mutate_cast_execution_like_cpp(
                wow_entities::CastExecutionStateLikeCpp::take_ready_cast,
            )
            .flatten();
    }
    let handle = host.core().player_handle_like_cpp?;
    if Some(handle.guid()) != host.player_guid() {
        return None;
    }
    let mut manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
    let revision = manager
        .player_active_residence_revision_like_cpp(handle)
        .map(|(_, revision)| revision);
    manager
        .with_player_mut_like_cpp(handle, |player| {
            let state = &mut player.unit_mut().subsystems_mut().spells.execution;
            // Any residence-stamped prepared cast is fenced, not only the
            // normal client request: a server-triggered timed cast
            // prepared in a previous residence must not launch after
            // reentry either.
            if state.active.as_ref().is_some_and(|cast| {
                cast.metadata.prepared_residence_revision.is_some()
                    && cast.metadata.prepared_residence_revision != revision
            }) {
                state.active = None;
                return None;
            }
            state.take_ready_cast()
        })
        .flatten()
}

fn take_ready_delayed_impacts_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
) -> Vec<wow_entities::PendingDelayedSpellImpactLikeCpp> {
    let current_revision = host.core().player_handle_like_cpp.and_then(|handle| {
        let manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
        manager
            .player_active_residence_revision_like_cpp(handle)
            .map(|(_, rev)| rev)
    });
    let ready = host
        .mutate_cast_execution_like_cpp(
            wow_entities::CastExecutionStateLikeCpp::take_ready_delayed_impacts,
        )
        .unwrap_or_default();
    ready
        .into_iter()
        .filter(|impact| {
            impact.prepared_residence_revision.is_none()
                || impact.prepared_residence_revision == current_revision
        })
        .collect()
}

/// Called every ~100ms. Drives ready delayed missile impacts, active channel
/// expiry/target tracking, ground-AOE `DynamicObject` lifetime/target updates,
/// and completed cast execution.
pub async fn tick_active_spell_cast_with_generator_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    // 1. Fire any in-flight missiles whose `m_delayMoment` has arrived (`SPELL_STATE_DELAYED`).
    for impact in take_ready_delayed_impacts_like_cpp(host) {
        let target_data = crate::spell_cast_adapter::present_targets(impact.target_data);
        let spell_visual = crate::spell_cast_adapter::present_visual(impact.spell_visual);
        if let Err(error) =
            crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                impact.spell_id,
                impact.target_guid,
                impact.cast_id,
                spell_visual,
                target_data,
                impact.metadata,
            )
            .await
        {
            warn!(
                account = host.core().account_id,
                spell_id = impact.spell_id,
                "Delayed missile spell execution failed: {}",
                error
            );
        }
    }

    // 2. Drive active channeled spell completion/target-loss, ground-AOE DynamicObjects,
    // player-owned UnitAura area auras (`Aura::UpdateTargetMap`, 500ms interval),
    // and Death Knight rune recharge (`Player::RegenerateAll`, `Player.cpp:1618-1638`).
    crate::tick_active_channel_and_area_spells_like_cpp(host, creature_spawn_catalogs).await;
    crate::tick_player_owned_unit_area_auras_like_cpp(host, 100);
    let _ = crate::player_cast::tick_dk_runes_for_session_like_cpp(host, 100);

    // 2.5. Execute any `CURRENT_MELEE_SPELL` consumed by a ready `BASE_ATTACK` swing
    // and advance `CURRENT_AUTOREPEAT_SPELL` (`Unit::_UpdateAutoRepeatSpell`).
    let _ = super::execute_ready_on_next_swing_melee_spell_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;
    super::tick_auto_repeat_spell_with_diff_like_cpp(
        host,
        100,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;

    // 3. Complete any ready preparing cast (`SPELL_STATE_PREPARING`).
    let Some(cast_state) = take_ready_player_cast_like_cpp(host) else {
        return;
    };

    let spell_id = cast_state.spell_id;
    let target = cast_state.target_guid;
    let target_data = crate::spell_cast_adapter::present_targets(cast_state.target_data);
    let cast_id = cast_state.cast_id;
    let spell_visual = crate::spell_cast_adapter::present_visual(cast_state.spell_visual);
    let metadata = cast_state.metadata;

    // The owner guard is released before effect execution and failure publication.
    if let Err(e) =
        crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            spell_id,
            target,
            cast_id,
            spell_visual.clone(),
            target_data,
            metadata,
        )
        .await
    {
        warn!(
            account = host.core().account_id,
            "Spell execution failed: {}", e
        );
        if host.core().state == wow_world_core::session::SessionState::Disconnecting {
            return;
        }
        // Send CastFailed so client cancels cast animation
        use wow_packet::packets::spell::CastFailed;
        host.send_packet(&CastFailed {
            cast_id,
            spell_id,
            visual: spell_visual,
            reason: 2, // SpellCastResult::NotKnown
            fail_arg1: 0,
            fail_arg2: 0,
        });
    }
}
