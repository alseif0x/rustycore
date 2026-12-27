// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Outer post-cast consumer for `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` spell hits
//! (`SPELL_EFFECT_GAMEOBJECT_DAMAGE`, `SPELL_EFFECT_GAMEOBJECT_REPAIR`,
//! `SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE`, Wave P2.213 / `#48`).
//!
//! Runs strictly outside `MapManager` locks inside `post_cast_signals.rs`:
//! 1. Sends `SMSG_DESTRUCTIBLE_BUILDING_DAMAGE` (`0x26f9`) to the controlling player.
//! 2. Broadcasts `UpdateObject` VALUES updates to nearby players on `(map_id, instance_id)`.
//! 3. Queues `DamageEvent` / `DamagedEvent` / `DestroyedEvent` / `RebuildingEvent` IDs
//!    into `wow_map` for `sEventScripts` / `ScriptMgr::OnEventTrigger` dispatch.
//! 4. Drives SotA / IoC / Wintergrasp `DestroyGate` when transitioning to `Destroyed`.

use wow_core::ObjectGuid;
use wow_entities::GameObjectDestructibleStateLikeCpp;
use wow_map::{
    PendingGameObjectGameEventLikeCpp, push_pending_game_object_game_events_like_cpp,
    take_pending_destructible_gates_destroyed_like_cpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::DestructibleBuildingDamage;
use wow_world_core::entity_update_bridge::game_object_values_update_to_update_object;
use wow_world_spell::{SpellEffectHostLikeCpp, take_pending_destructible_building_events_like_cpp};

/// Drain all queued destructible building spell-effect updates for `player_guid`
/// (plus any siege-vehicle gate destructions) strictly outside `MapManager`.
pub fn drain_pending_destructible_building_events_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
) {
    let events = take_pending_destructible_building_events_like_cpp(player_guid);
    for ev in events {
        if ev.send_damage_packet {
            host.send_packet(&DestructibleBuildingDamage {
                target: ev.go_guid,
                owner: ev.owner_player_guid,
                caster: ev.caster_guid,
                damage: ev.wire_damage,
                spell_id: ev.spell_id,
            });
        }
        if let Some(update_pkt) =
            game_object_values_update_to_update_object(ev.go_guid, ev.map_id, &ev.values_update)
        {
            let bytes = update_pkt.to_bytes();
            host.core().send_raw_packet(&bytes);
            let other_players: Vec<ObjectGuid> = host
                .core()
                .canonical_map_manager
                .as_ref()
                .and_then(|lock| lock.lock().ok())
                .and_then(|guard| {
                    guard
                        .find_map(u32::from(ev.map_id), ev.instance_id)
                        .map(|m| {
                            m.map()
                                .typed_combat_unit_guids_like_cpp()
                                .into_iter()
                                .filter(|g| g.is_player() && *g != player_guid)
                                .collect()
                        })
                })
                .unwrap_or_default();
            for recipient_guid in other_players {
                let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                    host.core(),
                    recipient_guid,
                    bytes.clone(),
                );
            }
        }
        if !ev.event_ids_to_trigger.is_empty() {
            push_pending_game_object_game_events_like_cpp(ev.event_ids_to_trigger.into_iter().map(
                |event_id| PendingGameObjectGameEventLikeCpp {
                    map_id: ev.map_id,
                    instance_id: ev.instance_id,
                    event_id,
                    source_guid: Some(ev.caster_guid),
                    target_guid: ev.go_guid,
                },
            ));
        }
        if ev.state_changed && ev.new_state == GameObjectDestructibleStateLikeCpp::Destroyed {
            let _ = wow_world_instances::bg_runtime_destroy_destructible_go_like_cpp(
                ev.map_id,
                ev.instance_id,
                ev.go_entry,
                ev.owner_player_guid,
            );
        }
    }

    for gate in take_pending_destructible_gates_destroyed_like_cpp() {
        let _ = wow_world_instances::bg_runtime_destroy_destructible_go_like_cpp(
            gate.map_id,
            gate.instance_id,
            gate.go_entry,
            gate.attacker_player_guid,
        );
    }
}
