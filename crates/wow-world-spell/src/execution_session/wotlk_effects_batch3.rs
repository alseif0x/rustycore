// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.48 WotLK 3.4.3 direct spell-effect batch 3 (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_APPLY_GLYPH` (`74`, `SpellEffects.cpp:3336-3398`)
//! - `SPELL_EFFECT_ADD_COMBO_POINTS` (`80`, `SpellEffects.cpp:3164-3181`)
//! - `SPELL_EFFECT_GAMEOBJECT_DAMAGE` (`87`, `SpellEffects.cpp:4932-4945`)
//! - `SPELL_EFFECT_GAMEOBJECT_REPAIR` (`88`, `SpellEffects.cpp:4947-4956`)
//! - `SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE` (`89`, `SpellEffects.cpp:4958-4967`)
//! - `SPELL_EFFECT_SUMMON_PERSONAL_GAMEOBJECT` (`171`, `EffectSummonPersonalGameObject`)
//! - `SPELL_EFFECT_SANCTUARY_2` (`176`, `EffectSanctuary`)
//! - `SPELL_EFFECT_REMOVE_AURA_2` (`203`, `EffectRemoveAura`)

use std::sync::atomic::{AtomicI64, Ordering};

use tracing::debug;
use wow_constants::unit::PowerType;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types as effect_types;
use wow_entities::{GameObject, GoState, LootState, MapObjectRecord};
use wow_packet::packets::spell::SpellTargetData;

use super::SpellExecutionHostLikeCpp;

/// C++ `GO_FLAG_DAMAGED` (`SharedDefines.h:2907`).
pub const GO_FLAG_DAMAGED_LIKE_CPP: u32 = 0x0000_0200;
/// C++ `GO_FLAG_DESTROYED` (`SharedDefines.h:2908`).
pub const GO_FLAG_DESTROYED_LIKE_CPP: u32 = 0x0000_0400;
/// C++ `MAX_COMBO_POINTS` (`UnitDefines.h`).
pub const MAX_COMBO_POINTS_LIKE_CPP: i32 = 5;

static SUMMON_OBJECT_SLOT_COUNTER: AtomicI64 = AtomicI64::new(0x5200_0000);

/// Returns whether `effect` is handled by the Wave P2.48 direct-effect dispatcher.
pub(super) const fn is_batch3_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        effect_types::SPELL_EFFECT_APPLY_GLYPH
            | effect_types::SPELL_EFFECT_ADD_COMBO_POINTS
            | effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE
            | effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR
            | effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE
            | effect_types::SPELL_EFFECT_SUMMON_PERSONAL_GAMEOBJECT
            | effect_types::SPELL_EFFECT_SANCTUARY_2
            | effect_types::SPELL_EFFECT_REMOVE_AURA_2
    )
}

/// Exact C++ 3.4.3 WotLK minimum character level required to unlock `glyph_slot`
/// (`Spell::EffectApplyGlyph`, `SpellEffects.cpp:3350-3358`).
#[must_use]
pub const fn glyph_slot_min_level_like_cpp(glyph_slot: u8) -> Option<u8> {
    match glyph_slot {
        0 | 1 => Some(15),
        2 => Some(50),
        3 => Some(30),
        4 => Some(70),
        5 => Some(80),
        _ => None,
    }
}

/// C++ `GameObjectDestructibleState` (`GameObjectData.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GoDestructibleStateLikeCpp {
    Intact = 0,
    Damaged = 1,
    Destroyed = 2,
    Rebuilding = 3,
}

impl GoDestructibleStateLikeCpp {
    #[must_use]
    pub const fn from_misc(misc: i32) -> Self {
        match misc {
            1 => Self::Damaged,
            2 => Self::Destroyed,
            3 => Self::Rebuilding,
            _ => Self::Intact,
        }
    }
}

/// Apply `GameObject::SetDestructibleState` / `ModifyHealth` (`SpellEffects.cpp:4932-4967`)
/// onto a canonical `GameObject` (Wintergrasp walls, SotA/IoC gates, Ulduar beacons).
pub fn apply_go_destructible_state_like_cpp(go: &mut GameObject, state: GoDestructibleStateLikeCpp) {
    let base_flags = go.data().flags & !(GO_FLAG_DAMAGED_LIKE_CPP | GO_FLAG_DESTROYED_LIKE_CPP);
    match state {
        GoDestructibleStateLikeCpp::Intact | GoDestructibleStateLikeCpp::Rebuilding => {
            go.set_flags(base_flags);
            go.set_go_state(GoState::Ready);
            go.set_percent_health(100);
        }
        GoDestructibleStateLikeCpp::Damaged => {
            go.set_flags(base_flags | GO_FLAG_DAMAGED_LIKE_CPP);
            go.set_go_state(GoState::Ready);
            if go.data().percent_health > 50 || go.data().percent_health == 0 {
                go.set_percent_health(50);
            }
        }
        GoDestructibleStateLikeCpp::Destroyed => {
            go.set_flags(base_flags | GO_FLAG_DESTROYED_LIKE_CPP);
            go.set_go_state(GoState::Destroyed);
            go.set_percent_health(0);
        }
    }
}

/// Apply siege damage or repair (`delta < 0` damages, `delta > 0` repairs) on a canonical `GameObject`.
/// Returns the resulting `percent_health` (`0..=100`).
pub fn modify_go_health_pct_like_cpp(go: &mut GameObject, delta_pct: i32) -> u8 {
    let current = i32::from(go.data().percent_health);
    let next = current.saturating_add(delta_pct).clamp(0, 100) as u8;
    go.set_percent_health(next);
    let base_flags = go.data().flags & !(GO_FLAG_DAMAGED_LIKE_CPP | GO_FLAG_DESTROYED_LIKE_CPP);
    if next == 0 {
        go.set_flags(base_flags | GO_FLAG_DESTROYED_LIKE_CPP);
        go.set_go_state(GoState::Destroyed);
    } else if next <= 50 {
        go.set_flags(base_flags | GO_FLAG_DAMAGED_LIKE_CPP);
        go.set_go_state(GoState::Ready);
    } else {
        go.set_flags(base_flags);
        go.set_go_state(GoState::Ready);
    }
    next
}

/// Dispatch Wave P2.48 direct spell effects on canonical Player/Map/GameObject state.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_batch3_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    misc_value_1: i32,
    trigger_spell: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    cast_target_data: &SpellTargetData,
) {
    match effect_type {
        effect_types::SPELL_EFFECT_APPLY_GLYPH => {
            let glyph_id = u16::try_from(misc_value_1).unwrap_or(0);
            if glyph_id == 0 {
                return;
            }
            // Choose target glyph slot: explicit base_points (0..=5) or first open slot within level cap.
            let active_group = host
                .hub_ref()
                .represented_active_talent_group_like_cpp()
                .unwrap_or(0);
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let level = u8::try_from(player.unit().data().level.max(1)).unwrap_or(1);
                let requested_slot = u8::try_from(base_points).ok().filter(|&s| s < 6);
                let slot = requested_slot.or_else(|| {
                    (0u8..6).find(|&s| {
                        glyph_slot_min_level_like_cpp(s).is_some_and(|min_lvl| level >= min_lvl)
                    })
                });
                let Some(slot) = slot else {
                    return;
                };
                if glyph_slot_min_level_like_cpp(slot).is_none_or(|min_lvl| level < min_lvl) {
                    return;
                }
                let mut rt = player.talent_runtime_like_cpp().clone();
                if rt.set_glyph_like_cpp(active_group, slot, glyph_id) {
                    player.replace_talent_runtime_like_cpp(rt);
                    super::wotlk_effects_batch5::push_spell_batch5_signal_like_cpp(
                        player_guid,
                        super::wotlk_effects_batch5::SpellBatch5SignalLikeCpp::PersistGlyphs,
                    );
                    debug!(spell_id, slot, glyph_id, "SPELL_EFFECT_APPLY_GLYPH inscribed");
                }
            });
        }
        effect_types::SPELL_EFFECT_ADD_COMBO_POINTS => {
            let gain = base_points.max(1);
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let unit = player.unit_mut();
                if unit.get_power_index(PowerType::ComboPoints).is_some() {
                    let cur = unit.get_power(PowerType::ComboPoints);
                    let next = cur.saturating_add(gain).min(MAX_COMBO_POINTS_LIKE_CPP);
                    unit.set_power(PowerType::ComboPoints, next);
                    debug!(spell_id, cur, next, "SPELL_EFFECT_ADD_COMBO_POINTS applied");
                }
            });
        }
        effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE
        | effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR
        | effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE => {
            let go_guid = if target_guid.is_game_object() {
                target_guid
            } else if effect_target_data.unit.is_game_object() {
                effect_target_data.unit
            } else {
                cast_target_data.unit
            };
            if !go_guid.is_game_object() {
                return;
            }
            let delta = base_points.abs().clamp(1, 100);
            let core = host.core();
            if let Some(handle) = core.player_handle_like_cpp
                && let Some(lock) = core.canonical_map_manager.as_ref()
                && let Ok(mut mgr) = lock.lock()
                && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                    mgr.player_residence_like_cpp(handle)
                && let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id)
                && let Some(go) = map_entry.map_mut().get_typed_game_object_mut(go_guid)
            {
                match effect_type {
                    effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE => {
                        let next = modify_go_health_pct_like_cpp(go, -delta);
                        debug!(spell_id, %go_guid, next, "SPELL_EFFECT_GAMEOBJECT_DAMAGE");
                    }
                    effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR => {
                        let next = modify_go_health_pct_like_cpp(go, delta);
                        debug!(spell_id, %go_guid, next, "SPELL_EFFECT_GAMEOBJECT_REPAIR");
                    }
                    _ => {
                        let state = GoDestructibleStateLikeCpp::from_misc(misc_value_1);
                        apply_go_destructible_state_like_cpp(go, state);
                        debug!(spell_id, %go_guid, ?state, "SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE");
                    }
                }
            }
        }
        effect_types::SPELL_EFFECT_SUMMON_PERSONAL_GAMEOBJECT => {
            let go_entry = u32::try_from(misc_value_1).unwrap_or(0);
            if go_entry == 0 {
                return;
            }
            let realm_id = host.core().realm_id();
            let dest_pos = effect_target_data
                .dst_location
                .as_ref()
                .or(cast_target_data.dst_location.as_ref())
                .map(|loc| Position::new(loc.position.x, loc.position.y, loc.position.z, 0.0));
            let core = host.core();
            if let Some(handle) = core.player_handle_like_cpp
                && let Some(lock) = core.canonical_map_manager.as_ref()
                && let Ok(mut mgr) = lock.lock()
                && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                    mgr.player_residence_like_cpp(handle)
                && let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id)
            {
                let map = map_entry.map_mut();
                let spawn_pos = dest_pos
                    .or_else(|| {
                        map.get_typed_player(player_guid)
                            .map(|p| p.unit().world().position())
                    })
                    .unwrap_or(Position::new(0.0, 0.0, 0.0, 0.0));
                let map_id = map.map_id();
                let instance_id = map.instance_id();
                let counter = SUMMON_OBJECT_SLOT_COUNTER.fetch_add(1, Ordering::Relaxed);
                let go_guid =
                    ObjectGuid::create_gameobject_like_cpp(realm_id, map_id as u16, go_entry, counter);
                let mut go = GameObject::new();
                go.world_mut().object_mut().create(go_guid);
                let _ = go.world_mut().set_map(map_id, instance_id);
                go.world_mut().relocate(spawn_pos);
                go.set_go_state(GoState::Ready);
                go.set_loot_state(LootState::Ready, Some(caster_guid));
                if let Ok(record) = MapObjectRecord::new_game_object(go) {
                    let _ = map.add_map_object_record_to_map_like_cpp(record);
                    debug!(spell_id, go_entry, %go_guid, "SPELL_EFFECT_SUMMON_PERSONAL_GAMEOBJECT spawned");
                }
            }
        }
        effect_types::SPELL_EFFECT_SANCTUARY_2 => {
            let _ = crate::effect_session::apply_sanctuary_effect_like_cpp(host, target_guid);
        }
        effect_types::SPELL_EFFECT_REMOVE_AURA_2 => {
            super::wotlk_effects::apply_remove_aura_effect_like_cpp(
                host,
                trigger_spell,
                misc_value_1,
                target_guid,
                player_guid,
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch3_glyph_levels_and_destructible_go_damage_repair_match_cpp() {
        assert_eq!(glyph_slot_min_level_like_cpp(0), Some(15));
        assert_eq!(glyph_slot_min_level_like_cpp(1), Some(15));
        assert_eq!(glyph_slot_min_level_like_cpp(2), Some(50));
        assert_eq!(glyph_slot_min_level_like_cpp(3), Some(30));
        assert_eq!(glyph_slot_min_level_like_cpp(4), Some(70));
        assert_eq!(glyph_slot_min_level_like_cpp(5), Some(80));
        assert_eq!(glyph_slot_min_level_like_cpp(6), None);

        let mut go = GameObject::new();
        go.set_percent_health(100);
        // Siege hit 1 (-60%) -> 40% health, GO_FLAG_DAMAGED set.
        assert_eq!(modify_go_health_pct_like_cpp(&mut go, -60), 40);
        assert_ne!(go.data().flags & GO_FLAG_DAMAGED_LIKE_CPP, 0);
        assert_eq!(go.data().flags & GO_FLAG_DESTROYED_LIKE_CPP, 0);
        assert_eq!(go.data().state, GoState::Ready as i8);
        // Siege hit 2 (-50%) -> 0% health, GO_FLAG_DESTROYED + GoState::Destroyed.
        assert_eq!(modify_go_health_pct_like_cpp(&mut go, -50), 0);
        assert_ne!(go.data().flags & GO_FLAG_DESTROYED_LIKE_CPP, 0);
        assert_eq!(go.data().state, GoState::Destroyed as i8);
        // Repair (+80%) -> intact again.
        assert_eq!(modify_go_health_pct_like_cpp(&mut go, 80), 80);
        assert_eq!(
            go.data().flags & (GO_FLAG_DAMAGED_LIKE_CPP | GO_FLAG_DESTROYED_LIKE_CPP),
            0
        );
        assert_eq!(go.data().state, GoState::Ready as i8);
        // Explicit destruction state override.
        apply_go_destructible_state_like_cpp(&mut go, GoDestructibleStateLikeCpp::Destroyed);
        assert_eq!(go.data().percent_health, 0);
        assert_eq!(go.data().state, GoState::Destroyed as i8);

        assert!(is_batch3_effect_like_cpp(effect_types::SPELL_EFFECT_APPLY_GLYPH));
        assert!(is_batch3_effect_like_cpp(effect_types::SPELL_EFFECT_ADD_COMBO_POINTS));
        assert!(is_batch3_effect_like_cpp(effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE));
        assert!(is_batch3_effect_like_cpp(effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_SUMMON_PERSONAL_GAMEOBJECT
        ));
        assert!(is_batch3_effect_like_cpp(effect_types::SPELL_EFFECT_SANCTUARY_2));
        assert!(is_batch3_effect_like_cpp(effect_types::SPELL_EFFECT_REMOVE_AURA_2));
    }
}
