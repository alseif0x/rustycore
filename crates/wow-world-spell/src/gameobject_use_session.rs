// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production GameObject-use post-spell execution (`CMSG_GAME_OBJ_USE`, #13).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Handlers/SpellHandler.cpp:200-211` (`WorldSession::HandleGameObjectUseOpcode`)
//! - `Entities/GameObject/GameObject.cpp:2501-3411` (`GameObject::Use`, post-use
//!   spell cast dispatch at lines 3385-3410, trap cast at 2647-2648, ritual
//!   `animSpell`/`casterTargetSpell` at 2976-3007, new-flag drop pickup at 3262)
//! - `Scripts/World/go_scripts.cpp:296-358` (`go_tele_to_dalaran_crystal`,
//!   `go_tele_to_violet_stand`)

use tracing::{debug, warn};
use wow_core::ObjectGuid;
use wow_entities::{GAMEOBJECT_TYPE_TRAP, SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP};
use wow_packet::packets::spell::SpellTargetData;
use wow_world_core::session::{ItemValuationCatalogsLikeCpp, ObjectMgrCatalogsLikeCpp};
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, RepresentedGameObjectSpellCaster, RepresentedGameObjectUseEffect,
    WorldEntitiesHostLikeCpp,
};

use crate::player_cast_session::{
    PlayerCastHostLikeCpp, try_cast_server_normal_player_spell_with_generator_like_cpp,
};

/// Executes a direct GameObject-originated or triggered post-use spell through
/// the shared spell execution engine (`execute_spell_with_visual_and_target_data_*`).
///
/// Covers `GameObject::CastSpell(user, spellId)` (`caster == GameObject`,
/// `TRIGGERED_FULL_MASK`), triggered player casts (`go_generic_portal`, ritual
/// `animSpell` / `casterTargetSpell`), and valid DB2 spells when strict
/// server-normal catalog authority is unavailable.
async fn execute_gameobject_direct_spell_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id_u32: u32,
    target_guid: ObjectGuid,
    caster_guid_override: Option<ObjectGuid>,
    triggered: bool,
) -> bool {
    let Some(_player_guid) = host.player_guid() else {
        return false;
    };
    let Ok(spell_id) = i32::try_from(spell_id_u32) else {
        return false;
    };
    let requested_difficulty = host.core().current_map_difficulty_id_like_cpp();
    let Some((spell_info, _actual_difficulty)) =
        host.spell_for_difficulty(spell_id, requested_difficulty)
    else {
        debug!(
            account = host.core().account_id,
            spell_id, "GameObject post-use spell missing from SpellStore"
        );
        return false;
    };
    if host.disabled(spell_id) {
        debug!(
            account = host.core().account_id,
            spell_id, "GameObject post-use spell is disabled"
        );
        return false;
    }

    let cast_id = host
        .next_represented_spell_cast_guid_like_cpp(spell_id)
        .unwrap_or(ObjectGuid::EMPTY);
    let spell_visual = host
        .visual(&spell_info)
        .map(crate::spell_cast_adapter::present_visual)
        .unwrap_or_default();
    let target_data = SpellTargetData {
        flags: if target_guid.is_empty() { 0 } else { 0x2 }, // TARGET_FLAG_UNIT
        unit: target_guid,
        item: ObjectGuid::EMPTY,
        ..Default::default()
    };
    let metadata = SpellCastMetadata {
        from_client: false,
        caster_guid_override,
        trigger_cast_flags_like_cpp: if triggered {
            TRIGGERED_FULL_MASK_LIKE_CPP
        } else {
            0
        },
        ..Default::default()
    };

    match crate::execution_session::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        spell_id,
        target_guid,
        cast_id,
        spell_visual,
        target_data,
        metadata,
    )
    .await
    {
        Ok(()) => true,
        Err(reason) => {
            warn!(
                account = host.core().account_id,
                spell_id,
                reason,
                "GameObject post-use direct spell execution failed"
            );
            false
        }
    }
}

/// Executes one recorded `GameObjectPostUseSpellCast` effect matching C++
/// `GameObject::Use` (`GameObject.cpp:3400-3410`):
/// - `User` non-triggered casts use the shared server-normal player cast
///   pipeline (`try_cast_server_normal_player_spell_with_generator_like_cpp`)
///   so dead/busy/GCD/cooldown/cast-time gates are honored, falling back to
///   direct DB2 execution only when strict server-normal catalog authority is
///   unavailable (never overriding a gameplay rejection).
/// - `GameObject` casts (`spellCaster == nullptr`) and triggered casts execute
///   directly with `caster_guid_override` and `TRIGGERED_FULL_MASK`.
async fn execute_gameobject_post_use_spell_like_cpp<H: PlayerCastHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    gameobject_guid: ObjectGuid,
    target_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    spell_id: u32,
    triggered: bool,
    caster: RepresentedGameObjectSpellCaster,
) -> bool {
    let Some(player_guid) = host.player_guid() else {
        return false;
    };
    if caster == RepresentedGameObjectSpellCaster::User
        && !triggered
        && caster_guid == player_guid
    {
        let Ok(spell_id_i32) = i32::try_from(spell_id) else {
            return false;
        };
        match try_cast_server_normal_player_spell_with_generator_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            spell_id_i32,
            target_guid,
            SpellCastMetadata::default(),
        )
        .await
        {
            Ok(accepted) => return accepted,
            Err(reason) => {
                debug!(
                    account = host.core().account_id,
                    gameobject = ?gameobject_guid,
                    spell_id,
                    reason,
                    "GameObject user post-use spell falling back to direct DB2 execution"
                );
            }
        }
    }

    let caster_guid_override = match caster {
        RepresentedGameObjectSpellCaster::GameObject => Some(caster_guid),
        RepresentedGameObjectSpellCaster::User => (caster_guid != player_guid).then_some(caster_guid),
    };
    let effective_triggered =
        triggered || caster == RepresentedGameObjectSpellCaster::GameObject;
    execute_gameobject_direct_spell_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        spell_id,
        target_guid,
        caster_guid_override,
        effective_triggered,
    )
    .await
}

/// Production `CMSG_GAME_OBJ_USE` entry point integrating
/// `wow_world_entities::handle_game_obj_use_with_catalogs_like_cpp` with live
/// spell and portal execution through the shared `wow-world-spell` engine (#13).
pub async fn handle_game_obj_use_with_spell_execution_like_cpp<
    H: PlayerCastHostLikeCpp + WorldEntitiesHostLikeCpp,
>(
    host: &mut H,
    catalogs: &ObjectMgrCatalogsLikeCpp,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    item_valuation: &ItemValuationCatalogsLikeCpp,
    pkt: wow_packet::WorldPacket,
) {
    let effect_start = host
        .world_entities()
        .represented_gameobject_use_effects_len_like_cpp();

    wow_world_entities::handle_game_obj_use_with_catalogs_like_cpp(
        host,
        catalogs,
        item_guid_generator,
        item_valuation,
        pkt,
    )
    .await;

    let emitted_effects: Vec<RepresentedGameObjectUseEffect> = host
        .world_entities()
        .represented_gameobject_use_effects_since_like_cpp(effect_start)
        .to_vec();

    for effect in emitted_effects {
        match effect {
            RepresentedGameObjectUseEffect::GameObjectPostUseSpellCast {
                gameobject_guid,
                target_guid,
                caster_guid,
                spell_id,
                triggered,
                caster,
                ..
            } => {
                let _ = execute_gameobject_post_use_spell_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    gameobject_guid,
                    target_guid,
                    caster_guid,
                    spell_id,
                    triggered,
                    caster,
                )
                .await;
            }
            RepresentedGameObjectUseEffect::CastSpell {
                gameobject_guid,
                player_guid: effect_player_guid,
                spell_id,
            } => {
                let is_trap = host
                    .world_entities()
                    .represented_gameobject_use_state_like_cpp(gameobject_guid)
                    .and_then(|state| state.go_type)
                    == Some(GAMEOBJECT_TYPE_TRAP as u8);
                let caster_override = is_trap.then_some(gameobject_guid);
                let _ = execute_gameobject_direct_spell_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    spell_id,
                    effect_player_guid,
                    caster_override,
                    true,
                )
                .await;
            }
            RepresentedGameObjectUseEffect::RitualCasterTargetSpellCast {
                caster_guid,
                target_guid,
                spell_id,
                triggered,
                ..
            } => {
                let caster_override =
                    (host.player_guid() != Some(caster_guid)).then_some(caster_guid);
                let _ = execute_gameobject_direct_spell_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    spell_id,
                    target_guid,
                    caster_override,
                    triggered,
                )
                .await;
            }
            _ => {}
        }
    }
}
