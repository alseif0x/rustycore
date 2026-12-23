// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Post-kill loot, XP, reputation, quest, and achievement rewards for
//! direct creature spell kills (`creature_damage.rs`).

use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_entities::UnitValuesUpdate;
use wow_world_entities::WorldEntitiesHostLikeCpp;
use wow_world_spell::SpellEffectHostLikeCpp;

use crate::creature_damage::CreatureDamageHostLikeCpp;

#[allow(clippy::too_many_arguments)]
pub(crate) fn finalize_creature_spell_kill_like_cpp<'a, H: CreatureDamageHostLikeCpp>(
    host: &'a mut H,
    item_guid_generator: &'a ObjectGuidGenerator,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
    caster_rewards_session_player: bool,
    entry: u32,
    guid: ObjectGuid,
    move_stop: Option<Vec<u8>>,
    values_update: &'a mut UnitValuesUpdate,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    Box::pin(async move {
    if let Some(bytes) = move_stop {
        let _ = host.core().send_tx().send(bytes);
    }
    wow_world_loot_ops::ensure_represented_creature_kill_loot_like_cpp(host, guid).await;
    let (mob_level, can_give_experience, meta_creature_type) = host
        .core_mut()
        .mutate_world_creature(guid, |creature| {
            (
                creature.level(),
                creature.can_give_experience_like_cpp(),
                creature.lifecycle_metadata().creature_type,
            )
        })
        .unwrap_or((1, false, 0));
    let creature_type = {
        let h = host.hub_ref();
        wow_world_entities::WorldEntitiesState::resolve_creature_type_for_kill_xp_like_cpp(
            h,
            entry,
            meta_creature_type,
        )
    };
    let xp = can_give_experience
        .then(|| {
            let (s, h) = WorldEntitiesHostLikeCpp::split_world_entities_ref(host);
            s.creature_kill_xp(h, mob_level, creature_type)
        })
        .unwrap_or(0);
    if caster_rewards_session_player && xp > 0 {
        host.give_xp(xp, guid, 1.0).await;
    }
    if caster_rewards_session_player {
        let reputation_rate =
            wow_world_entities::represented_creature_kill_reputation_rate_like_cpp(
                host,
                player_guid,
                guid,
            );
        wow_world_entities::reward_reputation_from_creature_kill_like_cpp(
            host,
            entry,
            guid,
            mob_level,
            reputation_rate,
        );
        let in_battleground = host
            .core()
            .with_owned_player_like_cpp(|p| p.battleground_instance_id_like_cpp().is_some())
            .unwrap_or(false);
        if !in_battleground {
            let hub = host.hub_ref();
            let _ = hub.update_achievement_criteria_with_asset_like_cpp(
                wow_world_core::session::CriteriaTypeLikeCpp::KillCreature,
                entry,
                1,
            );
            let _ = hub.update_achievement_criteria_with_asset_like_cpp(
                wow_world_core::session::CriteriaTypeLikeCpp::KillAnyCreature,
                creature_type.and_then(|t| u32::try_from(t).ok()).unwrap_or(0),
                1,
            );
        }
        SpellEffectHostLikeCpp::on_creature_killed_with_generator_like_cpp(
            host,
            item_guid_generator,
            entry,
            guid,
        )
        .await;
        #[cfg(any(test, feature = "test-fixtures"))]
        if host.test_fixtures_ref_like_cpp().is_some() {
            wow_world_entities::record_represented_creature_kill_hooks_like_cpp(
                host,
                player_guid,
                guid,
            );
        }
    }
    if let Some(death_values_update) =
        wow_world_entities::complete_represented_creature_death_state_after_kill_hooks_like_cpp(
            host,
            caster_guid,
            guid,
        )
    {
        *values_update = death_values_update;
    }
    })
}
