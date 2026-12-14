// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.10 WotLK 3.4.3 direct spell effects (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_DISPEL_MECHANIC` (`108`, `SpellEffects.cpp:4171-4199`)
//! - `SPELL_EFFECT_DESTROY_ALL_TOTEMS` (`110`, `SpellEffects.cpp:4271-4306`)
//! - `SPELL_EFFECT_PLAY_SOUND` (`131`, `SpellEffects.cpp:5020-5036`)
//! - `SPELL_EFFECT_PLAY_MUSIC` (`132`, `SpellEffects.cpp:5038-5055`)
//! - `SPELL_EFFECT_DISCOVER_TAXI` (`154`, `SpellEffects.cpp:4898-4908`)
//! - `SPELL_EFFECT_TALENT_SPEC_COUNT` (`161`, `SpellEffects.cpp:5057-5068`)
//! - `SPELL_EFFECT_TALENT_SPEC_SELECT` (`162`, `SpellEffects.cpp:5070-5085`)
//! - `SPELL_EFFECT_REMOVE_AURA` (`164`, `SpellEffects.cpp:5113-5122`)
//! - `SPELL_EFFECT_DAMAGE_FROM_MAX_HEALTH_PCT` (`165`, `SpellEffects.cpp:5124-5133`)

use tracing::debug;
use wow_core::ObjectGuid;
use wow_packet::packets::misc::{NewTaxiPath, PlayMusic, PlaySound};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;

/// C++ `Unit::CountPctFromMaxHealth(int32 pct)` (`Unit.h`).
pub(crate) fn count_pct_from_max_health_like_cpp(max_health: u64, pct: i32) -> u32 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    let scaled = (max_health as f64) * (f64::from(pct) / 100.0);
    u32::try_from(scaled.round().max(0.0) as u64).unwrap_or(u32::MAX)
}

/// `SPELL_EFFECT_DAMAGE_FROM_MAX_HEALTH_PCT` (`165`, `SpellEffects.cpp:5124-5133`).
#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_damage_from_max_health_pct_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    spell_id: i32,
    pct: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual_id: u32,
) -> Result<u32, &'static str> {
    if pct <= 0 {
        return Ok(0);
    }
    if target_guid == player_guid {
        let Some(max_hp) = host
            .core()
            .canonical_player_snapshot_like_cpp(|p| p.unit().data().max_health)
        else {
            return Ok(0);
        };
        let damage = count_pct_from_max_health_like_cpp(max_hp, pct);
        if damage == 0 {
            return Ok(0);
        }
        let _ = crate::SpellClickHostLikeCpp::apply_native_player_damage_like_cpp(
            host,
            damage,
            wow_entities::PlayerDeathOperationContext::new(player_guid, false),
            creature_spawn_catalogs,
            item_guid_generator,
        )
        .await;
        host.sync_player_registry_state_like_cpp();
        return Ok(damage);
    }

    let Some(max_hp) = host
        .core()
        .with_represented_creature_like_cpp(target_guid, |c| c.unit().data().max_health)
    else {
        return Ok(0);
    };
    let damage = count_pct_from_max_health_like_cpp(max_hp, pct);
    if damage == 0 {
        return Ok(0);
    }
    host.apply_damage_from_caster_like_cpp(
        item_guid_generator,
        Some(spell_id),
        caster_guid,
        target_guid,
        damage,
        cast_id,
        spell_visual_id,
    )
    .await?;
    Ok(damage)
}

/// `SPELL_EFFECT_REMOVE_AURA` (`164`, `SpellEffects.cpp:5113-5122`).
pub(super) fn apply_remove_aura_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    trigger_spell: i32,
    misc_value_1: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let target_spell_id = if trigger_spell > 0 {
        trigger_spell
    } else if misc_value_1 > 0 {
        misc_value_1
    } else {
        return;
    };
    if target_guid == player_guid {
        let slots: Vec<u8> = host
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .map(|auras| {
                auras
                    .values()
                    .filter(|aura| aura.spell_id == target_spell_id)
                    .map(|aura| aura.slot)
                    .collect()
            })
            .unwrap_or_default();
        for slot in slots {
            let _ = host.remove_aura(slot);
        }
        return;
    }
    host.core_mut()
        .mutate_world_creature(target_guid, |creature| {
            let to_remove: Vec<_> = creature
                .unit()
                .subsystems()
                .auras
                .applied_auras
                .iter()
                .copied()
                .filter(|r| r.spell_id == target_spell_id as u32)
                .collect();
            for aura_ref in to_remove {
                creature.unit_mut().subsystems_mut().auras.unapply_aura(aura_ref, 1);
            }
        });
}

/// `SPELL_EFFECT_DISPEL_MECHANIC` (`108`, `SpellEffects.cpp:4171-4199`).
pub(super) fn apply_dispel_mechanic_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    mechanic: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(mechanic_u32) = u32::try_from(mechanic) else {
        return;
    };
    if mechanic_u32 == 0 || mechanic_u32 >= 64 {
        return;
    }
    let mechanic_bit = 1u64 << mechanic_u32;
    if target_guid != player_guid {
        return;
    }
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let slots: Vec<u8> = host
        .hub_ref()
        .resolved_player_visible_auras_like_cpp()
        .map(|auras| {
            auras
                .values()
                .filter(|aura| {
                    spell_store.as_deref().is_some_and(|store| {
                        store
                            .get(aura.spell_id)
                            .is_some_and(|info| {
                                info.effects().iter().any(|eff| {
                                    u32::try_from(eff.effect_mechanic)
                                        .ok()
                                        .is_some_and(|m| m < 64 && ((1u64 << m) & mechanic_bit) != 0)
                                })
                            })
                    })
                })
                .map(|aura| aura.slot)
                .collect()
        })
        .unwrap_or_default();
    for slot in slots {
        let _ = host.remove_aura(slot);
    }
}

/// `SPELL_EFFECT_DESTROY_ALL_TOTEMS` (`110`, `SpellEffects.cpp:4271-4306`).
pub(super) fn apply_destroy_all_totems_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    if caster_guid != player_guid {
        return;
    }
    let destroyed = host.hub_mut().destroy_all_represented_totems_like_cpp();
    debug!(
        account = host.core().account_id,
        destroyed,
        "EffectDestroyAllTotems processed"
    );
}

/// `SPELL_EFFECT_PLAY_SOUND` (`131`, `SpellEffects.cpp:5020-5036`).
pub(super) fn apply_play_sound_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    sound_kit_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    if target_guid != player_guid || sound_kit_id <= 0 {
        return;
    }
    host.send_packet(&PlaySound {
        sound_kit_id,
        source_object_guid: caster_guid,
        broadcast_text_id: 0,
    });
}

/// `SPELL_EFFECT_PLAY_MUSIC` (`132`, `SpellEffects.cpp:5038-5055`).
pub(super) fn apply_play_music_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    sound_kit_id: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(sound_id) = u32::try_from(sound_kit_id) else {
        return;
    };
    if target_guid != player_guid || sound_id == 0 {
        return;
    }
    host.send_packet(&PlayMusic {
        sound_kit_id: sound_id,
    });
}

/// `SPELL_EFFECT_DISCOVER_TAXI` (`154`, `SpellEffects.cpp:4898-4908`).
pub(super) fn apply_discover_taxi_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    node_id: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    let Ok(node_id) = u32::try_from(node_id) else {
        return;
    };
    if target_guid != player_guid || node_id == 0 {
        return;
    }
    let newly_known = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            let mut taxi = player.taxi_state_like_cpp().clone();
            let newly_known = taxi.set_taximask_node_like_cpp(node_id);
            if newly_known {
                player.replace_taxi_state_like_cpp(taxi);
            }
            newly_known
        })
        .unwrap_or(false);
    if newly_known {
        host.send_packet(&NewTaxiPath);
    }
}

/// `SPELL_EFFECT_TALENT_SPEC_COUNT` (`161`, `SpellEffects.cpp:5057-5068`).
pub(super) fn apply_talent_spec_count_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    base_points: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    if target_guid != player_guid {
        return;
    }
    let Ok(bonus_groups) = u8::try_from(base_points) else {
        return;
    };
    let _ = host
        .hub_mut()
        .set_represented_bonus_talent_groups_like_cpp(bonus_groups);
}

/// `SPELL_EFFECT_TALENT_SPEC_SELECT` (`162`, `SpellEffects.cpp:5070-5085`).
pub(super) fn apply_talent_spec_select_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    misc_value_1: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    if target_guid != player_guid {
        return;
    }
    let Ok(active_group) = u8::try_from(misc_value_1) else {
        return;
    };
    let _ = host
        .hub_mut()
        .set_represented_active_talent_group_like_cpp(active_group);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_pct_from_max_health_matches_cpp() {
        assert_eq!(count_pct_from_max_health_like_cpp(10_000, 15), 1_500);
        assert_eq!(count_pct_from_max_health_like_cpp(10_000, 0), 0);
        assert_eq!(count_pct_from_max_health_like_cpp(10_000, -5), 0);
        assert_eq!(count_pct_from_max_health_like_cpp(250, 50), 125);
    }
}
