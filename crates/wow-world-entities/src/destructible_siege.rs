// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Siege vehicle and controlled-creature destructible building spell-effect execution
//! (`SPELL_EFFECT_GAMEOBJECT_DAMAGE`, `SPELL_EFFECT_GAMEOBJECT_REPAIR`,
//! `SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE`, Wave P2.213 / `#48`).
//!
//! Invoked under `MapManager` from `charm_possess_runtime::execute_controlled_creature_spell_cast_from_core_like_cpp`,
//! returning serialized `SMSG_DESTRUCTIBLE_BUILDING_DAMAGE` (`0x26f9`) and `UpdateObject` VALUES
//! packets for strictly lock-free broadcast outside `MapManager`, while enqueuing `sEventScripts`
//! and BG/WG `DestroyGate` signals into `wow_map`.

use wow_core::ObjectGuid;
use wow_data::DestructibleModelDataStore;
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::spell_effect_types;
use wow_entities::{DestructibleBuildingWmoDisplaysLikeCpp, GameObjectDestructibleStateLikeCpp};
use wow_map::{
    ManagedMapInnerLikeCpp, PendingDestructibleGateDestroyedLikeCpp,
    PendingGameObjectGameEventLikeCpp, push_pending_destructible_gate_destroyed_like_cpp,
    push_pending_game_object_game_events_like_cpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::DestructibleBuildingDamage;
use wow_world_core::entity_update_bridge::game_object_values_update_to_update_object;
use wow_world_core::session::SessionCore;

/// Serialized packets emitted by one destructible-building hit from a siege vehicle.
#[derive(Debug, Default)]
pub(crate) struct SiegeDestructiblePacketsLikeCpp {
    /// Unicast `SMSG_DESTRUCTIBLE_BUILDING_DAMAGE` (`0x26f9`) for the controlling player.
    pub owner_packets: Vec<Vec<u8>>,
    /// Broadcast `UpdateObject` VALUES packets for nearby players on `(map_id, instance_id)`.
    pub nearby_packets: Vec<Vec<u8>>,
}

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

/// Apply one `SPELL_EFFECT_GAMEOBJECT_{DAMAGE,REPAIR,SET_DESTRUCTION_STATE}` effect from
/// a player-controlled siege vehicle (`creature_guid`, owned by `owner_player_guid`) onto
/// `target_go_guid` on `map`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_siege_vehicle_destructible_effect_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    map_id: u16,
    instance_id: u32,
    faction_templates: Option<&FactionTemplateStore>,
    creature_guid: ObjectGuid,
    owner_player_guid: ObjectGuid,
    target_go_guid: ObjectGuid,
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    misc_value_1: i32,
    out: &mut SiegeDestructiblePacketsLikeCpp,
) -> bool {
    if !target_go_guid.is_game_object() {
        return false;
    }
    let caster_faction_id = map
        .get_typed_creature(creature_guid)
        .map(|c| c.unit().data().faction_template as u32)
        .unwrap_or(0);
    let Some(go) = map.get_typed_game_object_mut(target_go_guid) else {
        return false;
    };
    let target_faction_id = go.data().faction_template.max(0) as u32;
    // C++ `Spell::EffectGameObjectDamage` (`SpellEffects.cpp:4940-4944`):
    // do not damage friendly destructible buildings.
    if effect_type == spell_effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE
        && let Some(store) = faction_templates
        && let Some(target_tpl) = store.get(target_faction_id)
        && let Some(caster_tpl) = store.get(caster_faction_id)
        && caster_tpl.is_friendly_to_like_cpp(target_tpl)
    {
        return false;
    }

    let go_entry = go.world().object().entry();
    let wmo = lookup_wmo_displays_like_cpp(go.destructible_model_rec_like_cpp());
    let raw_amount = base_points.abs().max(1);

    let (send_dmg_pkt, wire_damage, pkt_spell_id, new_state, state_changed, event_ids) =
        match effect_type {
            spell_effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE => {
                let outcome = go.modify_destructible_health_like_cpp(-raw_amount, true, wmo);
                if !outcome.applied {
                    return false;
                }
                let mut evs = Vec::new();
                if let Some(ev) = outcome.damage_event {
                    evs.push(ev);
                }
                if let Some(ev) = outcome.transition_event {
                    evs.push(ev);
                }
                (
                    true,
                    raw_amount,
                    spell_id,
                    outcome.new_state,
                    outcome.state_changed,
                    evs,
                )
            }
            spell_effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR => {
                let outcome = go.modify_destructible_health_like_cpp(raw_amount, true, wmo);
                if !outcome.applied {
                    return false;
                }
                let evs = outcome.transition_event.into_iter().collect();
                (
                    true,
                    -raw_amount,
                    0,
                    outcome.new_state,
                    outcome.state_changed,
                    evs,
                )
            }
            spell_effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE => {
                let prev = go.destructible_state_like_cpp();
                let next = GameObjectDestructibleStateLikeCpp::from_misc_value(misc_value_1);
                let evs = go
                    .set_destructible_state_like_cpp(next, true, true, wmo)
                    .into_iter()
                    .collect();
                (false, 0, spell_id, next, prev != next, evs)
            }
            _ => return false,
        };

    let values_update = go.values_update();
    go.clear_game_object_data_changes();
    if let Some(update_pkt) =
        game_object_values_update_to_update_object(target_go_guid, map_id, &values_update)
    {
        out.nearby_packets.push(update_pkt.to_bytes());
    }
    if send_dmg_pkt {
        out.owner_packets.push(
            DestructibleBuildingDamage {
                target: target_go_guid,
                owner: owner_player_guid,
                caster: creature_guid,
                damage: wire_damage,
                spell_id: pkt_spell_id,
            }
            .to_bytes(),
        );
    }
    if !event_ids.is_empty() {
        push_pending_game_object_game_events_like_cpp(event_ids.into_iter().map(|event_id| {
            PendingGameObjectGameEventLikeCpp {
                map_id,
                instance_id,
                event_id,
                source_guid: Some(creature_guid),
                target_guid: target_go_guid,
            }
        }));
    }
    if state_changed && new_state == GameObjectDestructibleStateLikeCpp::Destroyed {
        push_pending_destructible_gate_destroyed_like_cpp(
            PendingDestructibleGateDestroyedLikeCpp {
                map_id,
                instance_id,
                go_guid: target_go_guid,
                go_entry,
                attacker_player_guid: owner_player_guid,
            },
        );
    }
    true
}

/// Deliver queued siege destructible building packets strictly outside `MapManager`:
/// `SMSG_DESTRUCTIBLE_BUILDING_DAMAGE` to the controlling player, and `UpdateObject`
/// VALUES updates to all players on `(map_id, instance_id)` including the owner.
pub(crate) fn deliver_siege_destructible_packets_from_core_like_cpp(
    core: &SessionCore,
    map_id: u16,
    instance_id: u32,
    owner_player_guid: ObjectGuid,
    packets: &SiegeDestructiblePacketsLikeCpp,
) {
    for raw in &packets.owner_packets {
        core.send_raw_packet(raw);
    }
    if packets.nearby_packets.is_empty() {
        return;
    }
    for raw in &packets.nearby_packets {
        core.send_raw_packet(raw);
    }
    let other_players: Vec<ObjectGuid> = core
        .canonical_map_manager
        .as_ref()
        .and_then(|lock| lock.lock().ok())
        .and_then(|guard| {
            guard.find_map(u32::from(map_id), instance_id).map(|m| {
                m.map()
                    .typed_combat_unit_guids_like_cpp()
                    .into_iter()
                    .filter(|g| g.is_player() && *g != owner_player_guid)
                    .collect()
            })
        })
        .unwrap_or_default();
    for recipient_guid in other_players {
        for raw in &packets.nearby_packets {
            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                core,
                recipient_guid,
                raw.clone(),
            );
        }
    }
}
