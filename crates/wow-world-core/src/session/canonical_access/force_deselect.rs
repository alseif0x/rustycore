// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `Spell::EffectForceDeselect` (`93`, `SpellEffects.cpp:3722-3755`)
//! map traversal and hostile visible client fanout strictly outside `MapManager`.

use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_data::progression_rewards::FactionTemplateStore;
use wow_packet::ServerPacket;

use crate::session::SessionCore;

/// Live result of executing `Spell::EffectForceDeselect` over canonical map + registry state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForceDeselectRuntimeOutcomeLikeCpp {
    pub visibility_range_yards: u32,
    pub notified_players: usize,
    pub stopped_pets: usize,
}

fn players_are_hostile_like_cpp(
    caster_faction: u32,
    other_faction: u32,
    is_duel_opponent: bool,
    faction_templates: Option<&FactionTemplateStore>,
) -> bool {
    if is_duel_opponent {
        return true;
    }
    if caster_faction == 0 || other_faction == 0 || caster_faction == other_faction {
        return false;
    }
    if let Some(store) = faction_templates
        && let (Some(c_tpl), Some(o_tpl)) = (store.get(caster_faction), store.get(other_faction))
    {
        return o_tpl.is_hostile_to_like_cpp(c_tpl);
    }
    true
}

/// Execute C++ `Spell::EffectForceDeselect` (`SpellEffects.cpp:3722-3755`):
/// 1. Under `MapManager`: resolve caster's position, visibility range, phase,
///    and faction; collect hostile nearby same-phase non-self players; and
///    `AttackStop` any attacking non-threat-list units (player pets / charmed
///    creatures targeting `caster_guid`).
/// 2. Strictly after releasing `MapManager`: deliver `SMSG_BREAK_TARGET` and
///    `SMSG_CLEAR_TARGET` on `CONNECTION_TYPE_INSTANCE` to each hostile player
///    with `HaveAtClient(caster_guid)` through `PacketPublicationAccessLikeCpp`.
pub fn execute_force_deselect_on_canonical_map_like_cpp(
    core: &SessionCore,
    caster_guid: ObjectGuid,
    faction_templates: Option<&FactionTemplateStore>,
) -> Option<ForceDeselectRuntimeOutcomeLikeCpp> {
    let publication = core.packet_publication_access_like_cpp();
    let manager = Arc::clone(core.canonical_map_manager.as_ref()?);
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();

    let (visibility_range_yards, hostile_players, stopped_pets) = {
        let mut guard = manager.lock().ok()?;
        let managed = guard.find_map_mut(u32::from(map_id), instance_id)?;
        let map = managed.map_mut();
        let (caster_pos, caster_phase, caster_faction, visibility_range, duel_opponent) = {
            let caster = map.get_typed_player(caster_guid)?;
            let unit = caster.unit();
            let vis = map.visibility_range();
            (
                unit.world().position(),
                unit.world().phase_shift().clone(),
                u32::try_from(unit.data().faction_template).unwrap_or(0),
                vis,
                caster.duel_info_like_cpp().and_then(|duel| {
                    caster
                        .is_dueling_opponent_in_progress_like_cpp(duel.opponent)
                        .then_some(duel.opponent)
                }),
            )
        };
        let range_sq = visibility_range * visibility_range;

        let unit_guids = map.typed_combat_unit_guids_like_cpp();
        let mut hostile_players = Vec::new();
        let mut attacking_pets = Vec::new();
        for other_guid in unit_guids {
            if other_guid == caster_guid {
                continue;
            }
            if other_guid.is_player() {
                if let Some(other) = map.get_typed_player(other_guid) {
                    let unit = other.unit();
                    if unit.world().position().distance_sq(&caster_pos) <= range_sq
                        && unit.world().phase_shift().can_see(&caster_phase)
                    {
                        let other_faction =
                            u32::try_from(unit.data().faction_template).unwrap_or(0);
                        let in_duel = duel_opponent == Some(other_guid)
                            || other.is_dueling_opponent_in_progress_like_cpp(caster_guid);
                        if players_are_hostile_like_cpp(
                            caster_faction,
                            other_faction,
                            in_duel,
                            faction_templates,
                        ) {
                            hostile_players.push(other_guid);
                        }
                    }
                }
            } else if other_guid.is_any_type_creature()
                && let Some(creature) = map.get_typed_creature(other_guid)
            {
                let control = &creature.unit().subsystems().control;
                let cannot_have_threat_list = control.owner_guid.is_some()
                    || control.charmer_guid.is_some()
                    || control.controlled_by_player
                    || control.has_charm_info();
                if cannot_have_threat_list && creature.unit().attacking() == Some(caster_guid) {
                    attacking_pets.push(other_guid);
                }
            }
        }

        let mut stopped_pets = 0usize;
        for controlled_guid in attacking_pets {
            let _ = map.with_creature_mut_like_cpp(controlled_guid, |pet| {
                pet.combat_stop();
                stopped_pets += 1;
            });
        }
        for pet_guid in map.typed_pet_guids_like_cpp() {
            if let Some(pet) = map.get_typed_pet_mut(pet_guid)
                && pet.creature().unit().attacking() == Some(caster_guid)
            {
                pet.creature_mut().combat_stop();
                stopped_pets += 1;
            }
        }
        (
            visibility_range.max(0.0).round() as u32,
            hostile_players,
            stopped_pets,
        )
    };

    let packets = [
        wow_packet::packets::combat::BreakTarget {
            unit_guid: caster_guid,
        }
        .to_bytes(),
        wow_packet::packets::spell::ClearTarget { guid: caster_guid }.to_bytes(),
    ];
    let notified_players = publication.send_instance_packets_if_visible_on_map_like_cpp(
        &hostile_players,
        map_id,
        instance_id,
        caster_guid,
        &packets,
    )?;
    Some(ForceDeselectRuntimeOutcomeLikeCpp {
        visibility_range_yards,
        notified_players,
        stopped_pets,
    })
}
