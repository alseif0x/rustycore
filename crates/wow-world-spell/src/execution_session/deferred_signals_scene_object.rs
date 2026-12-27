// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.149 live outer consumer for Batch 7 `SceneObject` spell effects:
//! - `SPELL_EFFECT_CREATE_SCENE_OBJECT` (`196`, `Spell::EffectCreateSceneObject`,
//!   `SpellEffects.cpp:5660-5679`)
//! - `SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT` (`197`, `Spell::EffectCreatePrivateSceneObject`,
//!   `SpellEffects.cpp:5681-5700`)
//! - `SceneObject::CreateSceneObject` (`Entities/SceneObject/SceneObject.cpp:92-137`)
//!
//! Kept in its own sibling module so `deferred_signals_items_world.rs` stays below the
//! 1,000-line physical-source review budget.

use std::sync::atomic::{AtomicI64, Ordering};

use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AREA_AURA_ENEMY, SPELL_EFFECT_APPLY_AREA_AURA_FRIEND,
    SPELL_EFFECT_APPLY_AREA_AURA_OWNER, SPELL_EFFECT_APPLY_AREA_AURA_PARTY,
    SPELL_EFFECT_APPLY_AREA_AURA_PET, SPELL_EFFECT_APPLY_AREA_AURA_RAID, SPELL_EFFECT_APPLY_AURA,
    SPELL_EFFECT_APPLY_AURA_ON_PET, SPELL_EFFECT_APPLY_GLYPH, SPELL_EFFECT_PERSISTENT_AREA_AURA,
};
use wow_entities::{MapObjectRecord, SceneObject, SceneType};
use wow_packet::packets::spell::SpellTargetData;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::wotlk_effects_batch7::SpellBatch7SignalLikeCpp;
use crate::SpellExecutionHostLikeCpp;

static NEXT_SCENE_OBJECT_LOW_GUID: AtomicI64 = AtomicI64::new(1);

fn next_scene_object_low_guid() -> i64 {
    NEXT_SCENE_OBJECT_LOW_GUID.fetch_add(1, Ordering::Relaxed)
}

/// C++ `SpellEffectInfo::IsUnitOwnedAuraEffect` (`SpellInfo.cpp`) /
/// `IsUnitTargetSceneObjectAura` (`SpellEffects.cpp:5647-5658`).
fn spell_has_unit_owned_aura_effect_like_cpp(
    host: &impl SpellExecutionHostLikeCpp,
    spell_id: i32,
) -> bool {
    let Some(spell_store) = host.hub_ref().catalogs.spell_store() else {
        return false;
    };
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let difficulty_store = host
        .hub_ref()
        .catalogs
        .difficulty_store()
        .map(AsRef::as_ref);
    let Some(effects) = spell_store
        .effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        .filter(|e| !e.is_empty())
        .or_else(|| {
            spell_store
                .get(spell_id)
                .map(|info| info.effects.as_slice())
        })
    else {
        return false;
    };
    effects.iter().any(|eff| {
        matches!(
            eff.effect,
            SPELL_EFFECT_APPLY_AURA
                | SPELL_EFFECT_PERSISTENT_AREA_AURA
                | SPELL_EFFECT_APPLY_AREA_AURA_PARTY
                | SPELL_EFFECT_APPLY_AREA_AURA_PET
                | SPELL_EFFECT_APPLY_AREA_AURA_FRIEND
                | SPELL_EFFECT_APPLY_AREA_AURA_ENEMY
                | SPELL_EFFECT_APPLY_AREA_AURA_RAID
                | SPELL_EFFECT_APPLY_AREA_AURA_OWNER
                | SPELL_EFFECT_APPLY_AURA_ON_PET
                | SPELL_EFFECT_APPLY_GLYPH
        )
    })
}

/// Consume `CreateSceneObject` (`196`) or `CreatePersonalSceneObject` (`197`) from Batch 7.
/// Returns `true` if handled (including graceful no-op on missing `SceneTemplate`, matching C++
/// `SceneObject::CreateSceneObject` returning `nullptr`).
#[allow(clippy::too_many_arguments)]
pub(super) async fn consume_batch7_scene_object_signal_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    caster_guid: ObjectGuid,
    cast_id: ObjectGuid,
    target_data: &SpellTargetData,
    player_guid: ObjectGuid,
    signal: &SpellBatch7SignalLikeCpp,
) -> bool {
    let (spell_id, scene_id, private_owner) = match *signal {
        SpellBatch7SignalLikeCpp::CreateSceneObject { spell_id, scene_id } => {
            (spell_id, scene_id, ObjectGuid::EMPTY)
        }
        SpellBatch7SignalLikeCpp::CreatePersonalSceneObject {
            spell_id,
            scene_id,
            private_owner,
        } => (spell_id, scene_id, private_owner),
        _ => return false,
    };

    if scene_id == 0 {
        return true;
    }

    let Some(scene_template) = host
        .hub_ref()
        .catalogs
        .scene_template_store
        .as_deref()
        .and_then(|store| store.get_scene_template_like_cpp(scene_id))
        .copied()
    else {
        tracing::debug!(
            spell_id,
            scene_id,
            "SceneObject::CreateSceneObject: missing SceneTemplate"
        );
        return true;
    };

    let creator_guid = if caster_guid.is_empty() {
        player_guid
    } else {
        caster_guid
    };
    let link_to_spell_cast =
        !cast_id.is_empty() && spell_has_unit_owned_aura_effect_like_cpp(host, spell_id);
    let dst_pos = target_data.dst_location.as_ref().map(|loc| loc.position);

    let Some(manager_lock) = host.core().canonical_map_manager.clone() else {
        return true;
    };
    let Some(key) = host.core().current_canonical_player_map_key_like_cpp() else {
        return true;
    };

    let spawned = {
        let Ok(mut mgr) = manager_lock.lock() else {
            return true;
        };
        let Some(managed) = mgr.find_map_mut(key.map_id, key.instance_id) else {
            return true;
        };
        let map = managed.map_mut();
        let Some((creator_pos, phase_shift)) = map
            .get_typed_player(creator_guid)
            .map(|p| {
                (
                    p.unit().world().position(),
                    p.unit().world().phase_shift().clone(),
                )
            })
            .or_else(|| {
                map.get_typed_creature(creator_guid).map(|c| {
                    (
                        c.unit().world().position(),
                        c.unit().world().phase_shift().clone(),
                    )
                })
            })
            .or_else(|| {
                map.get_typed_player(player_guid).map(|p| {
                    (
                        p.unit().world().position(),
                        p.unit().world().phase_shift().clone(),
                    )
                })
            })
        else {
            return true;
        };
        let spawn_pos = dst_pos
            .map(|d| Position::new(d.x, d.y, d.z, creator_pos.orientation))
            .unwrap_or(creator_pos);
        let map_id_u16 = key.map_id as u16;
        let scene_guid = ObjectGuid::create_world_object(
            HighGuid::SceneObject,
            0,
            creator_guid.realm_id(),
            map_id_u16,
            0,
            scene_id,
            next_scene_object_low_guid(),
        );
        let mut scene = SceneObject::new();
        if scene
            .world_mut()
            .set_map(key.map_id, key.instance_id)
            .is_err()
        {
            return true;
        }
        scene.world_mut().object_mut().create(scene_guid);
        scene.world_mut().relocate(spawn_pos);
        scene.relocate_stationary_position(spawn_pos);
        scene.set_private_object_owner(private_owner);
        *scene.world_mut().phase_shift_mut() = phase_shift;
        scene
            .world_mut()
            .object_mut()
            .set_entry(scene_template.scene_package_id);
        scene.world_mut().object_mut().set_scale(1.0);
        scene.set_script_package_id(scene_template.scene_package_id as i32);
        let rnd_seed_val = (wow_core::GameTime::unix_time_nanos() / 1_000_000) as u32;
        scene.set_rnd_seed_val(rnd_seed_val);
        scene.set_created_by(creator_guid);
        scene.set_scene_type(SceneType::Normal);
        scene.set_enforce_live_lifecycle_like_cpp(true);
        if link_to_spell_cast {
            scene.set_created_by_spell_cast(cast_id);
        }
        // Let `Map::add_map_object_record_to_map_like_cpp` register the SceneObject into its
        // spatial cell and call `add_to_world()` (calling `add_to_world()` beforehand would
        // skip cell insertion via the `already_in_world` fast path).
        let Ok(record) = MapObjectRecord::new_scene_object(scene) else {
            return true;
        };
        map.add_map_object_record_to_map_like_cpp(record).is_ok()
    };

    if spawned {
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }
    true
}
