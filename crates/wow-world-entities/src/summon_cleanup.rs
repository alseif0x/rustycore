// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `Unit::UnsummonAllTotems` (`Unit.cpp:6525-6536`) and
//! `Unit::RemoveAllControlled` (`Unit.cpp:6394-6419`) cleanup for player native
//! death (`player_death.rs`), player logout (`session_lifecycle/cleanup.rs`),
//! and creature death (`creature_kill_session.rs`) (Wave P2.201 / `#48`).
//!
//! All `AuraUpdate`, `ControlUpdate` (`REALM`), `PetSpellsMessage`
//! (`SendRemoveControlBar`), `ThreatClear`, and visibility-refresh notifications
//! are delivered strictly outside `MapManager` locks.

use wow_constants::UnitFlags;
use wow_core::ObjectGuid;
use wow_entities::{AppliedAuraRef, MAX_SUMMON_SLOT, SUMMON_SLOT_PET, Unit};
use wow_map::ManagedMapInnerLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_world_core::session::SessionCore;

use crate::charm_possess_runtime::{
    CharmTransitionOutcomeLikeCpp, PendingControlPacketLikeCpp,
    build_remove_control_bar_packet_like_cpp, deliver_charm_transition_packets_from_core_like_cpp,
    remove_charmed_by_on_map_like_cpp,
};

/// Result of a map-locked [`cleanup_unit_totems_and_controlled_on_map_like_cpp`] pass.
#[derive(Debug, Clone, Default)]
pub struct SummonCleanupOutcomeLikeCpp {
    pub removed_totems: Vec<ObjectGuid>,
    pub removed_controlled: Vec<ObjectGuid>,
    pub charm_outcome: CharmTransitionOutcomeLikeCpp,
}

fn unit_ref_on_map<'a>(map: &'a ManagedMapInnerLikeCpp, guid: ObjectGuid) -> Option<&'a Unit> {
    if guid.is_player() {
        map.get_typed_player(guid).map(|p| p.unit())
    } else if guid.is_pet() {
        map.get_typed_pet(guid).map(|p| p.creature().unit())
    } else if guid.is_creature_or_vehicle() {
        map.get_typed_creature(guid).map(|c| c.unit())
    } else {
        None
    }
}

fn unit_mut_on_map<'a>(
    map: &'a mut ManagedMapInnerLikeCpp,
    guid: ObjectGuid,
) -> Option<&'a mut Unit> {
    if guid.is_player() {
        map.get_typed_player_mut(guid).map(|p| p.unit_mut())
    } else if guid.is_pet() {
        map.get_typed_pet_mut(guid)
            .map(|p| p.creature_mut().unit_mut())
    } else if guid.is_creature_or_vehicle() {
        map.get_typed_creature_mut(guid).map(|c| c.unit_mut())
    } else {
        None
    }
}

fn strip_totem_owned_area_aura_on_target_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    target_guid: ObjectGuid,
    spell_id: i32,
    totem_guid: ObjectGuid,
    packets: &mut Vec<PendingControlPacketLikeCpp>,
) {
    let Some(unit) = unit_mut_on_map(map, target_guid) else {
        return;
    };
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    let auras = &mut unit.subsystems_mut().auras;
    let slot = auras
        .runtime_applications_like_cpp()
        .values()
        .find(|a| a.spell_id == spell_id && a.caster_guid == totem_guid)
        .map(|a| a.slot)
        .or_else(|| {
            auras
                .visible_auras
                .iter()
                .find(|(_, r)| r.spell_id == spell_u32 && r.caster_guid == totem_guid)
                .map(|(&s, _)| s)
        });
    let Some(slot) = slot else {
        return;
    };
    let matching: Vec<AppliedAuraRef> = auras
        .applied_auras
        .iter()
        .copied()
        .filter(|a| a.spell_id == spell_u32 && a.caster_guid == totem_guid)
        .collect();
    for applied in matching {
        let _ = auras.unapply_aura(applied, 0);
    }
    let _ = auras.clear_visible(slot);
    let _ = auras.remove_runtime_application_like_cpp(slot);
    if target_guid.is_player() {
        packets.push(PendingControlPacketLikeCpp {
            recipient_guid: target_guid,
            realm_connection: false,
            bytes: AuraUpdate {
                unit_guid: target_guid,
                update_all: false,
                auras: vec![AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                }],
            }
            .to_bytes(),
        });
    }
}

/// C++ `Unit::UnsummonAllTotems` (`Unit.cpp:6525-6536`):
/// unsummons every non-pet slot in `m_SummonSlot[1..MAX_SUMMON_SLOT]`, strips
/// each totem's owned area auras from nearby player/pet targets, clears
/// `m_SummonSlot[i]`, and removes each totem creature from `map`.
pub fn unsummon_all_totems_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    owner_guid: ObjectGuid,
    exclude_pet_guid: Option<ObjectGuid>,
) -> SummonCleanupOutcomeLikeCpp {
    let mut outcome = SummonCleanupOutcomeLikeCpp::default();
    let slots_to_clear: Vec<(usize, ObjectGuid)> = {
        let Some(owner) = unit_ref_on_map(map, owner_guid) else {
            return outcome;
        };
        owner
            .subsystems()
            .control
            .summon_slots
            .iter()
            .enumerate()
            .filter_map(|(slot, &guid)| {
                if slot == SUMMON_SLOT_PET || guid.is_empty() || Some(guid) == exclude_pet_guid {
                    return None;
                }
                Some((slot, guid))
            })
            .collect()
    };

    for (slot, totem_guid) in slots_to_clear {
        // Strip every area aura owned by this totem (`Totem::UnSummon`, `Totem.cpp:104-121`).
        let (owned_auras, fallback_spell) = map
            .get_typed_creature_mut(totem_guid)
            .map(|totem| {
                let spell0 = totem.spells()[0];
                let owned = std::mem::take(
                    totem
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .owned_unit_area_auras_mut_like_cpp(),
                );
                (owned, spell0)
            })
            .unwrap_or_default();

        let mut stripped_owner = false;
        for aura in owned_auras {
            for (target_guid, _) in aura.applied_targets {
                if target_guid == owner_guid {
                    stripped_owner = true;
                }
                strip_totem_owned_area_aura_on_target_like_cpp(
                    map,
                    target_guid,
                    aura.spell_id,
                    totem_guid,
                    &mut outcome.charm_outcome.packets,
                );
            }
        }
        if !stripped_owner
            && fallback_spell != 0
            && let Ok(spell_i32) = i32::try_from(fallback_spell)
        {
            strip_totem_owned_area_aura_on_target_like_cpp(
                map,
                owner_guid,
                spell_i32,
                totem_guid,
                &mut outcome.charm_outcome.packets,
            );
        }

        if let Some(owner) = unit_mut_on_map(map, owner_guid)
            && slot < MAX_SUMMON_SLOT
            && owner.subsystems().control.summon_slots[slot] == totem_guid
        {
            let _ = owner.subsystems_mut().control.clear_summon_slot(slot);
        }

        let _ = map.remove_from_map_like_cpp(totem_guid, true);
        outcome.removed_totems.push(totem_guid);
    }

    outcome
}

/// C++ `Unit::RemoveAllControlled` (`Unit.cpp:6394-6419`):
/// releases every charmed unit via [`remove_charmed_by_on_map_like_cpp`],
/// unsummons every owned temporary summon/minion/guardian/puppet in
/// `m_Controlled` (plus `m_minionGUID`), clears `UNIT_FLAG_PET_IN_COMBAT`, and
/// emits `SendRemoveControlBar` when the player's active minion bar is cleared.
pub fn remove_all_controlled_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    owner_guid: ObjectGuid,
    exclude_pet_guid: Option<ObjectGuid>,
) -> SummonCleanupOutcomeLikeCpp {
    let mut outcome = SummonCleanupOutcomeLikeCpp::default();
    let (mut controlled_list, minion_guid, pet_guid) = {
        let Some(owner) = unit_ref_on_map(map, owner_guid) else {
            return outcome;
        };
        let ctrl = &owner.subsystems().control;
        let mut guids: Vec<ObjectGuid> = ctrl
            .controlled_guids
            .iter()
            .copied()
            .filter(|g| Some(*g) != exclude_pet_guid)
            .collect();
        guids.sort_by_key(ObjectGuid::to_raw_bytes);
        (guids, owner.minion_guid_like_cpp(), ctrl.pet_guid())
    };

    if let Some(mg) = minion_guid
        && !mg.is_empty()
        && Some(mg) != exclude_pet_guid
        && mg != pet_guid
        && !controlled_list.contains(&mg)
    {
        controlled_list.push(mg);
    }

    let mut cleared_active_minion_bar = false;
    for target_guid in controlled_list {
        if let Some(owner) = unit_mut_on_map(map, owner_guid) {
            owner
                .subsystems_mut()
                .control
                .controlled_guids
                .remove(&target_guid);
        }

        let is_charmed_by_owner = unit_ref_on_map(map, target_guid)
            .is_some_and(|u| u.subsystems().control.charmer_guid == Some(owner_guid));
        if is_charmed_by_owner
            && let Some(charm_out) =
                remove_charmed_by_on_map_like_cpp(map, target_guid, Some(owner_guid))
        {
            outcome.charm_outcome.packets.extend(charm_out.packets);
            outcome
                .charm_outcome
                .threat_clear_creatures
                .extend(charm_out.threat_clear_creatures);
        }

        // Unsummon owned temporary summons / minions / guardians / puppets (`Unit.cpp:6406-6407`).
        let is_owned_summon = target_guid.is_creature_or_vehicle()
            && map.get_typed_creature(target_guid).is_some_and(|c| {
                c.unit().subsystems().control.owner_guid == Some(owner_guid)
                    && (c.is_summon_like_cpp()
                        || c.is_minion_unit_type_like_cpp()
                        || c.is_guardian_unit_type_like_cpp()
                        || c.is_puppet_unit_type_like_cpp()
                        || c.temp_summon_state_like_cpp().is_some())
            });
        if is_owned_summon {
            if let Some(creature) = map.get_typed_creature_mut(target_guid) {
                creature.combat_stop();
            }
            if minion_guid == Some(target_guid) && !is_charmed_by_owner {
                cleared_active_minion_bar = true;
            }
            let _ = map.remove_from_map_like_cpp(target_guid, true);
        }

        outcome.removed_controlled.push(target_guid);
    }

    if let Some(owner) = unit_mut_on_map(map, owner_guid) {
        if let Some(mg) = owner.minion_guid_like_cpp()
            && Some(mg) != exclude_pet_guid
            && mg != pet_guid
        {
            owner.set_minion_guid_like_cpp(None);
        }
        if owner.subsystems().control.controlled_guids.is_empty() && !owner_guid.is_pet() {
            owner.remove_unit_flags_like_cpp(UnitFlags::PET_IN_COMBAT);
        }
    }

    if cleared_active_minion_bar && owner_guid.is_player() && pet_guid.is_empty() {
        outcome
            .charm_outcome
            .packets
            .push(PendingControlPacketLikeCpp {
                recipient_guid: owner_guid,
                realm_connection: false,
                bytes: build_remove_control_bar_packet_like_cpp().to_bytes(),
            });
    }

    outcome
}

/// Combined C++ `Unit::UnsummonAllTotems` + `Unit::RemoveAllControlled` pass on a locked map.
pub fn cleanup_unit_totems_and_controlled_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    owner_guid: ObjectGuid,
    exclude_pet_guid: Option<ObjectGuid>,
) -> SummonCleanupOutcomeLikeCpp {
    let mut totems = unsummon_all_totems_on_map_like_cpp(map, owner_guid, exclude_pet_guid);
    let controlled = remove_all_controlled_on_map_like_cpp(map, owner_guid, exclude_pet_guid);
    totems.removed_controlled = controlled.removed_controlled;
    totems
        .charm_outcome
        .packets
        .extend(controlled.charm_outcome.packets);
    totems
        .charm_outcome
        .threat_clear_creatures
        .extend(controlled.charm_outcome.threat_clear_creatures);
    totems
}

fn deliver_cleanup_outcome_from_core_like_cpp(
    core: &SessionCore,
    outcome: &SummonCleanupOutcomeLikeCpp,
) {
    if !outcome.charm_outcome.packets.is_empty()
        || !outcome.charm_outcome.threat_clear_creatures.is_empty()
    {
        deliver_charm_transition_packets_from_core_like_cpp(core, &outcome.charm_outcome);
    }
}

/// Unsummon all totems and controlled minions/guardians/puppets for the session's
/// canonical player (`Unit::UnsummonAllTotems` + `Unit::RemoveAllControlled`),
/// delivering packets strictly outside `MapManager` locks.
pub fn cleanup_player_totems_and_controlled_from_core_like_cpp(
    core: &SessionCore,
    exclude_pet_guid: Option<ObjectGuid>,
) -> usize {
    let Some(player_guid) = core.player_guid() else {
        return 0;
    };
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return 0;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return 0;
        };
        cleanup_unit_totems_and_controlled_on_map_like_cpp(
            managed.map_mut(),
            player_guid,
            exclude_pet_guid,
        )
    };
    let removed = outcome.removed_totems.len() + outcome.removed_controlled.len();
    deliver_cleanup_outcome_from_core_like_cpp(core, &outcome);
    removed
}

/// Unsummon all totems and controlled summons owned by a dying creature
/// (`Unit::setDeathState(JUST_DIED)`, `Unit.cpp:6394-6536`).
pub fn cleanup_creature_totems_and_controlled_from_core_like_cpp(
    core: &SessionCore,
    creature_guid: ObjectGuid,
) -> usize {
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return 0;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return 0;
        };
        cleanup_unit_totems_and_controlled_on_map_like_cpp(managed.map_mut(), creature_guid, None)
    };
    let removed = outcome.removed_totems.len() + outcome.removed_controlled.len();
    deliver_cleanup_outcome_from_core_like_cpp(core, &outcome);
    removed
}
