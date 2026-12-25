// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.218 canonical `GAMEOBJECT_TYPE_FISHING_NODE` bobber spawn, `ChannelObjects[0]`
//! VALUES publication, and channel-cancel bobber cleanup
//! (`SpellEffects.cpp:4450-4471`, `GameObject.h:158`, `GameObject.cpp:2892-2894`).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::{GAMEOBJECT_TYPE_FISHING_NODE, LootState};
use wow_map::Map;
use wow_packet::packets::update::{UnitDataValuesDeltaUpdate, UpdateObject};

use super::SpellExecutionHostLikeCpp;

/// C++ `FISHING_BOBBER_READY_TIME` (`GameObject.h:158`): 5 seconds splash/catch window.
const FISHING_BOBBER_READY_TIME_MS_LIKE_CPP: i32 = 5_000;

/// Exact port of `Spell::EffectTransmitted` fishing bobber duration randomization
/// (`SpellEffects.cpp:4460-4469`).
#[must_use]
pub fn compute_fishing_bobber_duration_ms_like_cpp(spell_duration_ms: i32, roll_idx: u8) -> i32 {
    let base = if spell_duration_ms > 0 {
        spell_duration_ms
    } else {
        22_000
    };
    let last_sec: i32 = match roll_idx % 3 {
        0 => 3,
        1 => 7,
        _ => 13,
    };
    let adjusted = base.saturating_sub(last_sec * 1_000) + FISHING_BOBBER_READY_TIME_MS_LIKE_CPP;
    base.min(adjusted).max(FISHING_BOBBER_READY_TIME_MS_LIKE_CPP)
}

/// Configure a freshly spawned canonical `GAMEOBJECT_TYPE_FISHING_NODE` on `map`
/// inside the caller's existing `MapManager` lock (`SpellEffects.cpp:4450-4471`).
pub(super) fn configure_spawned_fishing_bobber_like_cpp(
    map: &mut Map,
    caster_guid: ObjectGuid,
    bobber_guid: ObjectGuid,
    spell_duration_ms: i32,
    now_unix: i64,
) {
    let caster_faction = map
        .get_typed_player(caster_guid)
        .and_then(|p| u32::try_from(p.unit().data().faction_template).ok())
        .unwrap_or(0);
    let roll_idx: u8 = rand::thread_rng().gen_range(0..=2);
    let bobber_dur_ms = compute_fishing_bobber_duration_ms_like_cpp(spell_duration_ms, roll_idx);
    let bobber_dur_secs = i64::from((bobber_dur_ms / 1_000).max(1));

    if let Some(go) = map.get_typed_game_object_mut(bobber_guid) {
        go.set_owner_guid_like_cpp(caster_guid);
        go.set_created_by(caster_guid);
        if caster_faction != 0 {
            go.set_faction(caster_faction);
        }
        go.set_loot_state(LootState::NotReady, None);
        go.set_respawn_time(now_unix.saturating_add(bobber_dur_secs));
    }
}

/// Emit `UpdateObject` VALUES setting `UnitData::ChannelObjects` on `caster_guid`
/// (`Unit::SetChannelObject(0, bobberGuid)` / clear on channel end).
fn send_channel_objects_values_update_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    caster_guid: ObjectGuid,
    channel_objects: Vec<ObjectGuid>,
) {
    let mut data = UnitDataValuesDeltaUpdate::default();
    data.unit_data_mask[0] |= (1 << 0) | (1 << 4);
    data.channel_objects = channel_objects;
    let map_id = host.core().player_map_id_like_cpp();
    host.send_packet(&UpdateObject::unit_values_update(
        caster_guid,
        map_id,
        data,
    ));
}

/// Bind `bobber_guid` into `ChannelObjects[0]` on the active channel state and
/// publish the `UpdateObject` VALUES delta strictly outside `MapManager` locks
/// (`SpellEffects.cpp:4455`: client requires bobber GUID in slot 0 to click it).
pub(super) fn bind_fishing_bobber_channel_object_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    caster_guid: ObjectGuid,
    bobber_guid: ObjectGuid,
) {
    let _ = host.mutate_cast_execution_like_cpp(|state| {
        if let Some(ch) = state.active_channel.as_mut() {
            if ch.channel_objects.is_empty() {
                ch.channel_objects.push(bobber_guid);
            } else {
                ch.channel_objects[0] = bobber_guid;
            }
        }
    });
    send_channel_objects_values_update_like_cpp(host, caster_guid, vec![bobber_guid]);
}

/// Called from `finish_or_cancel_active_channel_like_cpp` strictly outside `MapManager` locks:
/// clears `UnitData::ChannelObjects` and removes any owned canonical `GAMEOBJECT_TYPE_FISHING_NODE`
/// whose `spell_id` is still non-zero (uncaught/cancelled cast; caught bobbers clear `spell_id = 0`
/// per `GameObject.cpp:2894` so the loot window remains open).
pub(super) fn cleanup_fishing_bobber_on_channel_finish_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    caster_guid: ObjectGuid,
    channel_objects: &[ObjectGuid],
) {
    if channel_objects.is_empty() {
        return;
    }

    send_channel_objects_values_update_like_cpp(host, caster_guid, Vec::new());

    let Some(handle) = host.core().player_handle_like_cpp else {
        return;
    };
    let Some(manager_lock) = host.core().canonical_map_manager.clone() else {
        return;
    };

    let mut removed_guids = Vec::new();
    if let Ok(mut mgr) = manager_lock.lock()
        && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            mgr.player_residence_like_cpp(handle)
        && let Some(managed) = mgr.find_map_mut(key.map_id, key.instance_id)
    {
        let map = managed.map_mut();
        for &go_guid in channel_objects {
            if !go_guid.is_game_object() {
                continue;
            }
            let should_remove = map.get_typed_game_object(go_guid).is_some_and(|go| {
                go.data().type_id == GAMEOBJECT_TYPE_FISHING_NODE as i8
                    && go.owner_guid() == caster_guid
                    && go.spell_id() != 0
            });
            if should_remove {
                let _ = map.remove_from_map_like_cpp(go_guid, true);
                removed_guids.push(go_guid);
            }
        }
    }

    if !removed_guids.is_empty() {
        let map_id = host.core().player_map_id_like_cpp();
        host.send_packet(&UpdateObject::out_of_range_objects(removed_guids, map_id));
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
    }
}
