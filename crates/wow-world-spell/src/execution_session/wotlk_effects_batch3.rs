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
use wow_core::{ObjectGuid, Position};
use wow_data::DestructibleModelDataStore;
use wow_data::spell::spell_effect_types as effect_types;
use wow_entities::{
    DestructibleBuildingWmoDisplaysLikeCpp, GameObject, GameObjectDestructibleStateLikeCpp,
    GoState, LootState, MapObjectRecord,
};
use wow_packet::packets::spell::SpellTargetData;

use super::SpellExecutionHostLikeCpp;
use super::destructible_go_signals::{
    PendingDestructibleBuildingEventLikeCpp, push_pending_destructible_building_event_like_cpp,
};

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

/// Resolve `DestructibleModelData.db2` WMO display IDs for `model_rec` from the
/// process-wide `DestructibleModelDataStore`, if installed.
fn lookup_wmo_displays_like_cpp(model_rec: u32) -> Option<DestructibleBuildingWmoDisplaysLikeCpp> {
    if model_rec == 0 {
        return None;
    }
    let store = DestructibleModelDataStore::global_live_store_like_cpp()?;
    let entry = store.get(model_rec)?;
    Some(DestructibleBuildingWmoDisplaysLikeCpp {
        state1_wmo: entry.state1_wmo,
        state2_wmo: entry.state2_wmo,
        state3_wmo: entry.state3_wmo,
    })
}

/// Apply `GameObject::SetDestructibleState` (`SpellEffects.cpp:4958-4967`) onto a canonical
/// `GameObject` (Wintergrasp walls, SotA/IoC gates, Ulduar beacons).
pub fn apply_go_destructible_state_like_cpp(
    go: &mut GameObject,
    state: GoDestructibleStateLikeCpp,
) {
    let target = match state {
        GoDestructibleStateLikeCpp::Intact => GameObjectDestructibleStateLikeCpp::Intact,
        GoDestructibleStateLikeCpp::Damaged => GameObjectDestructibleStateLikeCpp::Damaged,
        GoDestructibleStateLikeCpp::Destroyed => GameObjectDestructibleStateLikeCpp::Destroyed,
        GoDestructibleStateLikeCpp::Rebuilding => GameObjectDestructibleStateLikeCpp::Rebuilding,
    };
    let wmo = lookup_wmo_displays_like_cpp(go.destructible_model_rec_like_cpp());
    let _ = go.set_destructible_state_like_cpp(target, false, true, wmo);
}

/// Apply siege damage or repair (`delta < 0` damages, `delta > 0` repairs) on a canonical `GameObject`.
/// Returns the resulting `GoAnimProgress` / `percent_health` (`0..=255`).
pub fn modify_go_health_pct_like_cpp(go: &mut GameObject, delta: i32) -> u8 {
    let wmo = lookup_wmo_displays_like_cpp(go.destructible_model_rec_like_cpp());
    let outcome = go.modify_destructible_health_like_cpp(delta, false, wmo);
    outcome.anim_progress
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
                    debug!(
                        spell_id,
                        slot, glyph_id, "SPELL_EFFECT_APPLY_GLYPH inscribed"
                    );
                }
            });
        }
        effect_types::SPELL_EFFECT_ADD_COMBO_POINTS => {
            super::combo_and_duration::apply_add_combo_points_effect_like_cpp(
                host,
                spell_id,
                base_points,
                target_guid,
                player_guid,
            );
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
            let faction_templates = host.hub_ref().catalogs.faction_template_store().cloned();
            let raw_amount = base_points.abs().max(1);
            let core = host.core();
            if let Some(handle) = core.player_handle_like_cpp
                && let Some(lock) = core.canonical_map_manager.as_ref()
                && let Ok(mut mgr) = lock.lock()
                && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                    mgr.player_residence_like_cpp(handle)
                && let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id)
            {
                let map = map_entry.map_mut();
                let caster_faction_id = if caster_guid.is_player() {
                    map.get_typed_player(caster_guid)
                        .map(|p| p.unit().data().faction_template as u32)
                } else if caster_guid.is_creature_or_vehicle() {
                    map.get_typed_creature(caster_guid)
                        .map(|c| c.unit().data().faction_template as u32)
                } else {
                    map.get_typed_player(player_guid)
                        .map(|p| p.unit().data().faction_template as u32)
                }
                .unwrap_or(0);

                if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                    let target_faction_id = go.data().faction_template.max(0) as u32;
                    // C++ `Spell::EffectGameObjectDamage` (`SpellEffects.cpp:4940-4944`):
                    // do not allow damaging friendly destructible GOs (Wintergrasp walls / Ulduar beacons).
                    if effect_type == effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE
                        && let Some(store) = faction_templates.as_deref()
                        && let Some(target_tpl) = store.get(target_faction_id)
                        && let Some(caster_tpl) = store.get(caster_faction_id)
                        && caster_tpl.is_friendly_to_like_cpp(target_tpl)
                    {
                        debug!(
                            spell_id,
                            %go_guid,
                            caster_faction_id,
                            target_faction_id,
                            "SPELL_EFFECT_GAMEOBJECT_DAMAGE blocked by friendly faction"
                        );
                        return;
                    }

                    let go_entry = go.world().object().entry();
                    let wmo = lookup_wmo_displays_like_cpp(go.destructible_model_rec_like_cpp());
                    match effect_type {
                        effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE => {
                            let outcome =
                                go.modify_destructible_health_like_cpp(-raw_amount, true, wmo);
                            if outcome.applied {
                                let values_update = go.values_update();
                                go.clear_game_object_data_changes();
                                let mut event_ids = Vec::new();
                                if let Some(ev) = outcome.damage_event {
                                    event_ids.push(ev);
                                }
                                if let Some(ev) = outcome.transition_event {
                                    event_ids.push(ev);
                                }
                                push_pending_destructible_building_event_like_cpp(
                                    player_guid,
                                    PendingDestructibleBuildingEventLikeCpp {
                                        map_id: key.map_id as u16,
                                        instance_id: key.instance_id,
                                        go_guid,
                                        go_entry,
                                        caster_guid,
                                        owner_player_guid: player_guid,
                                        spell_id,
                                        wire_damage: raw_amount,
                                        send_damage_packet: true,
                                        new_state: outcome.new_state,
                                        state_changed: outcome.state_changed,
                                        values_update,
                                        event_ids_to_trigger: event_ids,
                                    },
                                );
                                debug!(
                                    spell_id,
                                    %go_guid,
                                    hp = outcome.health,
                                    max_hp = outcome.max_health,
                                    anim = outcome.anim_progress,
                                    "SPELL_EFFECT_GAMEOBJECT_DAMAGE"
                                );
                            }
                        }
                        effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR => {
                            let outcome =
                                go.modify_destructible_health_like_cpp(raw_amount, true, wmo);
                            if outcome.applied {
                                let values_update = go.values_update();
                                go.clear_game_object_data_changes();
                                let mut event_ids = Vec::new();
                                if let Some(ev) = outcome.transition_event {
                                    event_ids.push(ev);
                                }
                                push_pending_destructible_building_event_like_cpp(
                                    player_guid,
                                    PendingDestructibleBuildingEventLikeCpp {
                                        map_id: key.map_id as u16,
                                        instance_id: key.instance_id,
                                        go_guid,
                                        go_entry,
                                        caster_guid,
                                        owner_player_guid: player_guid,
                                        spell_id: 0,
                                        wire_damage: -raw_amount,
                                        send_damage_packet: true,
                                        new_state: outcome.new_state,
                                        state_changed: outcome.state_changed,
                                        values_update,
                                        event_ids_to_trigger: event_ids,
                                    },
                                );
                                debug!(
                                    spell_id,
                                    %go_guid,
                                    hp = outcome.health,
                                    max_hp = outcome.max_health,
                                    "SPELL_EFFECT_GAMEOBJECT_REPAIR"
                                );
                            }
                        }
                        _ => {
                            let prev_state = go.destructible_state_like_cpp();
                            let new_state =
                                GameObjectDestructibleStateLikeCpp::from_misc_value(misc_value_1);
                            let transition_ev =
                                go.set_destructible_state_like_cpp(new_state, true, true, wmo);
                            let values_update = go.values_update();
                            go.clear_game_object_data_changes();
                            let event_ids = transition_ev.into_iter().collect();
                            push_pending_destructible_building_event_like_cpp(
                                player_guid,
                                PendingDestructibleBuildingEventLikeCpp {
                                    map_id: key.map_id as u16,
                                    instance_id: key.instance_id,
                                    go_guid,
                                    go_entry,
                                    caster_guid,
                                    owner_player_guid: player_guid,
                                    spell_id,
                                    wire_damage: 0,
                                    send_damage_packet: false,
                                    new_state,
                                    state_changed: prev_state != new_state,
                                    values_update,
                                    event_ids_to_trigger: event_ids,
                                },
                            );
                            debug!(
                                spell_id,
                                %go_guid,
                                ?new_state,
                                "SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE"
                            );
                        }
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
                let go_guid = ObjectGuid::create_gameobject_like_cpp(
                    realm_id,
                    map_id as u16,
                    go_entry,
                    counter,
                );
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
        // Default C++ building HP = 20_000, damaged threshold = 10_000, GoAnimProgress = 0..=255.
        // Siege hit 1 (-12_000) -> 8_000 / 20_000 (anim = 102), GO_FLAG_DAMAGED set.
        assert_eq!(modify_go_health_pct_like_cpp(&mut go, -12_000), 102);
        assert_eq!(go.destructible_health_like_cpp(), Some((8_000, 20_000)));
        assert_ne!(go.data().flags & GO_FLAG_DAMAGED_LIKE_CPP, 0);
        assert_eq!(go.data().flags & GO_FLAG_DESTROYED_LIKE_CPP, 0);
        assert_eq!(go.data().state, GoState::Ready as i8);
        // Siege hit 2 (-10_000) -> 0 / 20_000 (anim = 0), GO_FLAG_DESTROYED + GoState::Destroyed.
        assert_eq!(modify_go_health_pct_like_cpp(&mut go, -10_000), 0);
        assert_ne!(go.data().flags & GO_FLAG_DESTROYED_LIKE_CPP, 0);
        assert_eq!(go.data().state, GoState::Destroyed as i8);
        // Repair (+20_000) -> full HP (anim = 255), intact again.
        assert_eq!(modify_go_health_pct_like_cpp(&mut go, 20_000), 255);
        assert_eq!(
            go.data().flags & (GO_FLAG_DAMAGED_LIKE_CPP | GO_FLAG_DESTROYED_LIKE_CPP),
            0
        );
        assert_eq!(go.data().state, GoState::Ready as i8);
        // Explicit destruction state override.
        apply_go_destructible_state_like_cpp(&mut go, GoDestructibleStateLikeCpp::Destroyed);
        assert_eq!(go.data().percent_health, 0);
        assert_eq!(go.data().state, GoState::Destroyed as i8);

        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_APPLY_GLYPH
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_ADD_COMBO_POINTS
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_SUMMON_PERSONAL_GAMEOBJECT
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_SANCTUARY_2
        ));
        assert!(is_batch3_effect_like_cpp(
            effect_types::SPELL_EFFECT_REMOVE_AURA_2
        ));
    }
}
