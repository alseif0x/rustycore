// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Map-backed Mind Control / Possess / Charm / Vehicle-Charm runtime
//! (`Unit::SetCharmedBy`, `Unit::RemoveCharmedBy`, `Unit.cpp:10994-11270`,
//! `SpellAuraEffects.cpp:3010-3103`, `Player.cpp:21242-21359, 24935-24955`).
//!
//! All `SMSG_CONTROL_UPDATE` (`0x2647`, `CONNECTION_TYPE_REALM`), `SMSG_PET_SPELLS_MESSAGE`
//! (`VehicleSpellInitialize`, `PossessSpellInitialize`, `CharmSpellInitialize`,
//! `SendRemoveControlBar`), and `SMSG_THREAT_CLEAR` (`0x26DC`, `CONNECTION_TYPE_REALM`)
//! packets are delivered strictly outside `MapManager` locks.

use wow_constants::{UnitFlags, UnitState};
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_entities::{
    COMMAND_FOLLOW_LIKE_CPP, CharmType, MAX_SPELL_CHARM, MAX_UNIT_ACTION_BAR_INDEX, Unit,
    make_unit_action_button_like_cpp, unit_action_button_action_like_cpp,
};
use wow_map::ManagedMapInnerLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::movement::ControlUpdate;
use wow_packet::packets::pet::PetSpellsMessage;
use wow_world_core::session::SessionCore;
use wow_world_core::session::directory::{
    send_online_packet_from_core_like_cpp, send_realm_packet_to_guids_from_core_like_cpp,
};

use crate::threat_sync::flush_creatures_pending_threat_packets_from_core_like_cpp;

/// C++ `MAX_SPELL_CONTROL_BAR = 10` (`CharmInfo.h:31`, `Player.cpp:21283`).
const MAX_SPELL_CONTROL_BAR_LIKE_CPP: usize = 10;
/// C++ `VehicleSpellInitialize`: `petSpells.Flag = 0x8` (`Player.cpp:21281`).
const VEHICLE_SPELLS_FLAG_LIKE_CPP: u8 = 0x08;
/// C++ `SPELL_ATTR5_NOT_AVAILABLE_WHILE_CHARMED` (`SharedDefines.h`).
const SPELL_ATTR5_NOT_AVAILABLE_WHILE_CHARMED_LIKE_CPP: u32 = 0x0000_0020;

/// One packet queued during a map-locked charm/possess transition for post-lock delivery.
#[derive(Debug, Clone)]
pub struct PendingControlPacketLikeCpp {
    pub recipient_guid: ObjectGuid,
    /// `true` for `SMSG_CONTROL_UPDATE` (`CONNECTION_TYPE_REALM`, `Opcodes.cpp:1301`),
    /// `false` for `SMSG_PET_SPELLS_MESSAGE` (`INSTANCE`).
    pub realm_connection: bool,
    pub bytes: Vec<u8>,
}

/// Outcome of a canonical [`set_charmed_by_on_map_like_cpp`] or
/// [`remove_charmed_by_on_map_like_cpp`] transition.
#[derive(Debug, Clone, Default)]
pub struct CharmTransitionOutcomeLikeCpp {
    pub packets: Vec<PendingControlPacketLikeCpp>,
    /// Creatures whose threat list was cleared and need `SMSG_THREAT_CLEAR` (`REALM`) flushed.
    pub threat_clear_creatures: Vec<ObjectGuid>,
    /// Deferred `SmartAI::PassengerBoarded(passenger, seat_id, apply)` (`27` / `28`)
    /// notifications `(vehicle_guid, passenger_guid, seat_id, apply)` (`Vehicle.cpp:535, 905`).
    pub passenger_boarded_events: Vec<(ObjectGuid, ObjectGuid, i8, bool)>,
    /// Deferred player GUIDs whose carried battleground flags must be dropped (`Vehicle.cpp:850`).
    pub bg_flag_drop_players: Vec<ObjectGuid>,
}

impl CharmTransitionOutcomeLikeCpp {
    pub fn extend_from_like_cpp(&mut self, other: Self) {
        self.packets.extend(other.packets);
        self.threat_clear_creatures
            .extend(other.threat_clear_creatures);
        self.passenger_boarded_events
            .extend(other.passenger_boarded_events);
        self.bg_flag_drop_players.extend(other.bg_flag_drop_players);
    }
}

fn push_control_update(
    out: &mut Vec<PendingControlPacketLikeCpp>,
    recipient_guid: ObjectGuid,
    target_guid: ObjectGuid,
    on: bool,
) {
    if recipient_guid.is_player() {
        out.push(PendingControlPacketLikeCpp {
            recipient_guid,
            realm_connection: true,
            bytes: ControlUpdate {
                guid: target_guid,
                on,
            }
            .to_bytes(),
        });
    }
}

fn push_instance_pkt<P: ServerPacket>(
    out: &mut Vec<PendingControlPacketLikeCpp>,
    recipient_guid: ObjectGuid,
    pkt: &P,
) {
    if recipient_guid.is_player() {
        out.push(PendingControlPacketLikeCpp {
            recipient_guid,
            realm_connection: false,
            bytes: pkt.to_bytes(),
        });
    }
}

/// Build C++ `Player::SendRemoveControlBar` (`Player.cpp:21355-21359`):
/// an empty `PetSpellsMessage` with `pet_guid = ObjectGuid::EMPTY`.
#[must_use]
pub fn build_remove_control_bar_packet_like_cpp() -> PetSpellsMessage {
    PetSpellsMessage {
        pet_guid: ObjectGuid::EMPTY,
        creature_family: 0,
        specialization: 0,
        time_limit: 0,
        command_state: 0,
        flag: 0,
        react_state: 0,
        action_buttons: [0; MAX_UNIT_ACTION_BAR_INDEX],
        actions: Vec::new(),
    }
}

/// Build C++ `Player::VehicleSpellInitialize` (`Player.cpp:21268-21313`).
#[must_use]
pub fn build_vehicle_spell_bar_packet_like_cpp(
    vehicle_guid: ObjectGuid,
    react_state: u8,
    creature_spells: &[u32; 8],
    spell_store: Option<&wow_data::SpellStore>,
) -> PetSpellsMessage {
    let mut action_buttons = [0u32; MAX_UNIT_ACTION_BAR_INDEX];
    for (i, slot) in action_buttons
        .iter_mut()
        .take(MAX_SPELL_CONTROL_BAR_LIKE_CPP)
        .enumerate()
    {
        *slot = make_unit_action_button_like_cpp(0, (i + 8) as u8);
    }
    for (i, &spell_id) in creature_spells.iter().enumerate() {
        if spell_id == 0 || i >= MAX_UNIT_ACTION_BAR_INDEX {
            continue;
        }
        if let Some(store) = spell_store
            && store.has_attribute_for_difficulty_like_cpp(
                spell_id as i32,
                0,
                None,
                5,
                SPELL_ATTR5_NOT_AVAILABLE_WHILE_CHARMED_LIKE_CPP,
            )
        {
            continue;
        }
        action_buttons[i] = make_unit_action_button_like_cpp(spell_id, (i + 8) as u8);
    }
    PetSpellsMessage {
        pet_guid: vehicle_guid,
        creature_family: 0,
        specialization: 0,
        time_limit: 0,
        command_state: COMMAND_FOLLOW_LIKE_CPP as u8,
        flag: VEHICLE_SPELLS_FLAG_LIKE_CPP,
        react_state,
        action_buttons,
        actions: Vec::new(),
    }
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

/// C++ `Unit::SetCharmedBy` (`Unit.cpp:10994-11168`):
/// establishes charm/possess/vehicle control between `charmer_guid` and `target_guid`,
/// swaps faction, clears creature threat (`ThreatClear`), sets `UNIT_FLAG_POSSESSED` /
/// `UNIT_FLAG_REMOVE_CLIENT_CONTROL` / `UNIT_STATE_{CHARMED,POSSESSED}`, initializes
/// `CharmInfoState`, and queues `SMSG_CONTROL_UPDATE` (`REALM`) + `SMSG_PET_SPELLS_MESSAGE`.
pub fn set_charmed_by_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    target_guid: ObjectGuid,
    charmer_guid: ObjectGuid,
    charm_type: CharmType,
    spell_store: Option<&wow_data::SpellStore>,
) -> Option<CharmTransitionOutcomeLikeCpp> {
    if target_guid.is_empty() || charmer_guid.is_empty() || target_guid == charmer_guid {
        return None;
    }

    let (charmer_faction, charmer_is_player, existing_charmed) = {
        let charmer = unit_ref_on_map(map, charmer_guid)?;
        if !charmer.is_alive() {
            return None;
        }
        (
            charmer.data().faction_template.max(0) as u32,
            charmer_guid.is_player(),
            charmer.subsystems().control.charmed_guid,
        )
    };

    // C++ `Unit::SetCharmedBy` (`Unit.cpp:11006`): only players can possess.
    if charm_type == CharmType::Possess && !charmer_is_player {
        return None;
    }

    let (
        target_old_faction,
        target_already_charmed,
        target_is_player,
        creature_spells,
        react_state,
    ) = {
        let target = unit_ref_on_map(map, target_guid)?;
        if !target.is_alive() {
            return None;
        }
        let (spells, react) = if target_guid.is_pet() {
            map.get_typed_pet(target_guid)
                .map_or(([0u32; 8], 1u8), |p| {
                    (p.creature().spells(), p.creature().react_state() as u8)
                })
        } else if target_guid.is_creature_or_vehicle() {
            map.get_typed_creature(target_guid)
                .map_or(([0u32; 8], 1u8), |c| (c.spells(), c.react_state() as u8))
        } else {
            ([0u32; 8], 1u8)
        };
        (
            target.data().faction_template.max(0) as u32,
            target.subsystems().control.charmer_guid.is_some(),
            target_guid.is_player(),
            spells,
            react,
        )
    };
    if target_already_charmed {
        return None;
    }

    let mut outcome = CharmTransitionOutcomeLikeCpp::default();

    // Release any previous charm held by `charmer` (`Unit.cpp:11039-11043`).
    if let Some(prev_charmed) = existing_charmed
        && prev_charmed != target_guid
        && let Some(prev_out) =
            remove_charmed_by_on_map_like_cpp(map, prev_charmed, Some(charmer_guid))
    {
        outcome.packets.extend(prev_out.packets);
        outcome
            .threat_clear_creatures
            .extend(prev_out.threat_clear_creatures);
    }

    // Mutate target (`Unit.cpp:11064-11155`).
    let (action_buttons, charm_actions, command_state) = {
        let target = unit_mut_on_map(map, target_guid)?;
        target.set_faction(charmer_faction);
        target.add_unit_state(UnitState::CHARMED.bits());
        let had_threat = !target.subsystems().combat.threat_refs.is_empty();
        if target_guid.is_creature_or_vehicle() {
            target.subsystems_mut().combat.clear_threat();
            target.subsystems_mut().combat.clear_attackers();
            if had_threat {
                outcome.threat_clear_creatures.push(target_guid);
            }
        }
        let ctrl = &mut target.subsystems_mut().control;
        if !ctrl.apply_charmed_by(
            charmer_guid,
            charm_type,
            charmer_is_player,
            Some(target_old_faction),
            false,
        ) {
            return None;
        }
        if matches!(charm_type, CharmType::Vehicle | CharmType::Possess) && charmer_is_player {
            ctrl.player_moving_me = Some(charmer_guid);
        }
        if charm_type != CharmType::Vehicle
            && !target_guid.is_pet()
            && let Some(ci) = ctrl.charm_info.as_mut()
        {
            if charm_type == CharmType::Possess {
                ci.init_possess_create_spells_like_cpp(&creature_spells);
            } else {
                ci.init_charm_create_spells_like_cpp(&creature_spells);
            }
        }
        let (btns, actions, cmd_state) = ctrl.charm_info.as_ref().map_or(
            (
                [0u32; MAX_UNIT_ACTION_BAR_INDEX],
                Vec::new(),
                COMMAND_FOLLOW_LIKE_CPP as u8,
            ),
            |ci| {
                let actions: Vec<u32> = ci
                    .charm_spells
                    .iter()
                    .copied()
                    .take(MAX_SPELL_CHARM)
                    .filter(|&packed| unit_action_button_action_like_cpp(packed) != 0)
                    .collect();
                (ci.action_bar, actions, ci.command_state)
            },
        );

        match charm_type {
            CharmType::Vehicle => {
                let f = target.unit_flags_like_cpp();
                target.set_unit_flags_like_cpp(f | UnitFlags::POSSESSED);
            }
            CharmType::Possess => {
                let f = target.unit_flags_like_cpp();
                target.set_unit_flags_like_cpp(f | UnitFlags::POSSESSED);
                target.add_unit_state(UnitState::POSSESSED.bits());
            }
            CharmType::Charm | CharmType::Convert => {}
        }
        (btns, actions, cmd_state)
    };

    // Mutate charmer (`Unit.cpp:11082, 11124`).
    if let Some(charmer) = unit_mut_on_map(map, charmer_guid) {
        let ctrl = &mut charmer.subsystems_mut().control;
        ctrl.apply_charm_as_controller(target_guid, charmer_is_player);
        if matches!(charm_type, CharmType::Vehicle | CharmType::Possess) && charmer_is_player {
            ctrl.unit_moved_by_me = Some(target_guid);
        }
        if charm_type == CharmType::Possess {
            let f = charmer.unit_flags_like_cpp();
            charmer.set_unit_flags_like_cpp(f | UnitFlags::REMOVE_CLIENT_CONTROL);
        }
    }

    // Charmed player loses client control (`Unit.cpp:11089`).
    if target_is_player {
        push_control_update(&mut outcome.packets, target_guid, target_guid, false);
    }

    // Charmer control + spell bar packets (`Unit.cpp:11113-11152`).
    if charmer_is_player {
        match charm_type {
            CharmType::Vehicle => {
                push_control_update(&mut outcome.packets, charmer_guid, target_guid, true);
                let filtered_spells =
                    crate::vehicle_accessories::filter_and_apply_vehicle_spells_on_map_like_cpp(
                        map,
                        charmer_guid,
                        target_guid,
                        creature_spells,
                        spell_store,
                    );
                let pkt = build_vehicle_spell_bar_packet_like_cpp(
                    target_guid,
                    react_state,
                    &filtered_spells,
                    spell_store,
                );
                push_instance_pkt(&mut outcome.packets, charmer_guid, &pkt);
            }
            CharmType::Possess => {
                push_control_update(&mut outcome.packets, charmer_guid, target_guid, true);
                let pkt = PetSpellsMessage {
                    pet_guid: target_guid,
                    creature_family: 0,
                    specialization: 0,
                    time_limit: 0,
                    command_state: 0,
                    flag: 0,
                    react_state: 0,
                    action_buttons,
                    actions: Vec::new(),
                };
                push_instance_pkt(&mut outcome.packets, charmer_guid, &pkt);
            }
            CharmType::Charm => {
                let pkt = PetSpellsMessage {
                    pet_guid: target_guid,
                    creature_family: 0,
                    specialization: 0,
                    time_limit: 0,
                    command_state: if target_is_player { 0 } else { command_state },
                    flag: 0,
                    react_state: if target_is_player { 0 } else { react_state },
                    action_buttons,
                    actions: charm_actions,
                };
                push_instance_pkt(&mut outcome.packets, charmer_guid, &pkt);
            }
            CharmType::Convert => {}
        }
    }

    Some(outcome)
}

/// C++ `Unit::RemoveCharmedBy` (`Unit.cpp:11170-11270`):
/// restores faction, flags, `UnitState`, clears `ControlSubsystem` links, clears creature
/// threat (`ThreatClear`), restores `SMSG_CONTROL_UPDATE` (`REALM`), and sends
/// `SendRemoveControlBar` (or restores own pet bar after `MOD_POSSESS_PET`).
pub fn remove_charmed_by_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    target_guid: ObjectGuid,
    expected_charmer: Option<ObjectGuid>,
) -> Option<CharmTransitionOutcomeLikeCpp> {
    if target_guid.is_empty() {
        return None;
    }

    let (charmer_guid, charm_type, old_faction, target_is_player, target_is_pet) = {
        let target = unit_ref_on_map(map, target_guid)?;
        let ctrl = &target.subsystems().control;
        let charmer = ctrl.charmer_guid?;
        if expected_charmer.is_some_and(|exp| exp != charmer) {
            return None;
        }
        let ct = ctrl.charm_type.unwrap_or_else(|| {
            if target.has_unit_state(UnitState::POSSESSED.bits()) {
                CharmType::Possess
            } else {
                CharmType::Charm
            }
        });
        (
            charmer,
            ct,
            ctrl.old_faction_id,
            target_guid.is_player(),
            target_guid.is_pet(),
        )
    };

    let charmer_is_player = charmer_guid.is_player();
    let mut outcome = CharmTransitionOutcomeLikeCpp::default();

    // Restore target (`Unit.cpp:11190-11258`).
    let (target_still_flee_or_confuse, pet_owner_same) = {
        let target = unit_mut_on_map(map, target_guid)?;
        if let Some(old_f) = old_faction
            && old_f != 0
        {
            target.set_faction(old_f);
        }
        target.clear_unit_state(UnitState::CHARMED.bits());
        if charm_type == CharmType::Possess {
            target.clear_unit_state(UnitState::POSSESSED.bits());
        }
        if matches!(charm_type, CharmType::Vehicle | CharmType::Possess) {
            let f = target.unit_flags_like_cpp();
            target.set_unit_flags_like_cpp(f & !UnitFlags::POSSESSED);
        }
        if target_guid.is_creature_or_vehicle() {
            let had_threat = !target.subsystems().combat.threat_refs.is_empty();
            target.subsystems_mut().combat.clear_threat();
            target.subsystems_mut().combat.clear_attackers();
            if had_threat {
                outcome.threat_clear_creatures.push(target_guid);
            }
        }
        let ctrl = &mut target.subsystems_mut().control;
        let pet_owner_same = target_is_pet && ctrl.owner_guid == Some(charmer_guid);
        let _ = ctrl.remove_charmed_by(Some(charmer_guid), target_is_pet);
        if ctrl.player_moving_me == Some(charmer_guid) {
            ctrl.player_moving_me = None;
        }
        let flee_or_confuse =
            target.has_unit_state(UnitState::FLEEING.bits() | UnitState::CONFUSED.bits());
        (flee_or_confuse, pet_owner_same)
    };

    // Restore charmer (`Unit.cpp:11211-11255`).
    let charmer_still_flee_or_confuse = if let Some(charmer) = unit_mut_on_map(map, charmer_guid) {
        let ctrl = &mut charmer.subsystems_mut().control;
        ctrl.remove_charm_as_controller(
            target_guid,
            pet_owner_same,
            target_is_pet,
            target_is_player,
        );
        if ctrl.unit_moved_by_me == Some(target_guid) {
            ctrl.unit_moved_by_me = None;
        }
        if charm_type == CharmType::Possess {
            let f = charmer.unit_flags_like_cpp();
            charmer.set_unit_flags_like_cpp(f & !UnitFlags::REMOVE_CLIENT_CONTROL);
        }
        charmer.has_unit_state(UnitState::FLEEING.bits() | UnitState::CONFUSED.bits())
    } else {
        false
    };

    if charmer_is_player {
        if matches!(charm_type, CharmType::Vehicle | CharmType::Possess) {
            push_control_update(&mut outcome.packets, charmer_guid, target_guid, false);
            push_control_update(
                &mut outcome.packets,
                charmer_guid,
                charmer_guid,
                !charmer_still_flee_or_confuse,
            );
        }
        if pet_owner_same {
            // C++ `HandleModPossessPet` (`SpellAuraEffects.cpp:3066`): restore pet bar.
            if let Some(pet) = map.get_typed_pet(target_guid) {
                let (cmd, btns) = pet
                    .creature()
                    .unit()
                    .subsystems()
                    .control
                    .charm_info
                    .as_ref()
                    .map_or(
                        (
                            COMMAND_FOLLOW_LIKE_CPP as u8,
                            [0u32; MAX_UNIT_ACTION_BAR_INDEX],
                        ),
                        |ci| (ci.command_state, ci.action_bar),
                    );
                let pkt = PetSpellsMessage {
                    pet_guid: target_guid,
                    creature_family: 0,
                    specialization: 0,
                    time_limit: 0,
                    command_state: cmd,
                    flag: 0,
                    react_state: pet.creature().react_state() as u8,
                    action_buttons: btns,
                    actions: pet.spells().keys().copied().collect(),
                };
                push_instance_pkt(&mut outcome.packets, charmer_guid, &pkt);
            }
        } else {
            let remove_bar = build_remove_control_bar_packet_like_cpp();
            push_instance_pkt(&mut outcome.packets, charmer_guid, &remove_bar);
        }
    }

    if target_is_player {
        push_control_update(
            &mut outcome.packets,
            target_guid,
            target_guid,
            !target_still_flee_or_confuse,
        );
    }

    Some(outcome)
}

/// Deliver all queued control/spell-bar/threat-clear packets strictly outside `MapManager` locks.
pub fn deliver_charm_transition_packets_from_core_like_cpp(
    core: &SessionCore,
    outcome: &CharmTransitionOutcomeLikeCpp,
) {
    let self_guid = core.player_guid();
    for pkt in &outcome.packets {
        if Some(pkt.recipient_guid) == self_guid {
            if pkt.realm_connection {
                core.send_raw_packet_realm(&pkt.bytes);
            } else {
                core.send_raw_packet(&pkt.bytes);
            }
        } else if pkt.realm_connection {
            let _ = send_realm_packet_to_guids_from_core_like_cpp(
                core,
                &[pkt.recipient_guid],
                &pkt.bytes,
            );
        } else {
            let _ =
                send_online_packet_from_core_like_cpp(core, pkt.recipient_guid, pkt.bytes.clone());
        }
    }
    if !outcome.threat_clear_creatures.is_empty() {
        let _ = flush_creatures_pending_threat_packets_from_core_like_cpp(
            core,
            &outcome.threat_clear_creatures,
        );
    }
    for &player_guid in &outcome.bg_flag_drop_players {
        let _ = wow_world_core::session::dispatch_bg_flag_drop_hook_like_cpp(core, player_guid);
    }
    for &(vehicle_guid, passenger_guid, seat_id, apply) in &outcome.passenger_boarded_events {
        wow_world_core::session::dispatch_passenger_boarded_smart_ai_hook_like_cpp(
            core,
            vehicle_guid,
            passenger_guid,
            seat_id,
            apply,
        );
    }
}

/// Apply a charm/possess aura effect (`MOD_POSSESS = 2`, `MOD_CHARM = 6`,
/// `AOE_CHARM = 177`, `MOD_POSSESS_PET = 378`) on the canonical map and deliver packets.
pub fn apply_charm_or_possess_aura_from_core_like_cpp(
    core: &SessionCore,
    spell_store: Option<&wow_data::SpellStore>,
    aura_type: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> bool {
    let charm_type = match aura_type {
        aura_types::SPELL_AURA_MOD_POSSESS => {
            if caster_guid.is_player() {
                CharmType::Possess
            } else {
                // C++ `HandleModPossess` (`SpellAuraEffects.cpp:3020-3024`):
                // creature casters fall back to `HandleModCharm`.
                CharmType::Charm
            }
        }
        aura_types::SPELL_AURA_MOD_POSSESS_PET => {
            if !caster_guid.is_player() || !target_guid.is_pet() {
                return false;
            }
            CharmType::Possess
        }
        aura_types::SPELL_AURA_MOD_CHARM | aura_types::SPELL_AURA_AOE_CHARM => CharmType::Charm,
        _ => return false,
    };

    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return false;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return false;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return false;
        };
        let map = managed.map_mut();
        if aura_type == aura_types::SPELL_AURA_MOD_POSSESS_PET {
            let owns_pet = map
                .get_typed_player(caster_guid)
                .is_some_and(|p| p.unit().subsystems().control.pet_guid() == target_guid);
            if !owns_pet {
                return false;
            }
        }
        set_charmed_by_on_map_like_cpp(map, target_guid, caster_guid, charm_type, spell_store)
    };
    let Some(outcome) = outcome else {
        return false;
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome);
    true
}

/// Remove a charm/possess aura effect (`MOD_POSSESS = 2`, `MOD_CHARM = 6`,
/// `AOE_CHARM = 177`, `MOD_POSSESS_PET = 378`) on the canonical map and deliver packets.
pub fn remove_charm_or_possess_aura_from_core_like_cpp(
    core: &SessionCore,
    target_guid: ObjectGuid,
    expected_charmer: Option<ObjectGuid>,
) -> bool {
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return false;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return false;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return false;
        };
        remove_charmed_by_on_map_like_cpp(managed.map_mut(), target_guid, expected_charmer)
    };
    let Some(outcome) = outcome else {
        return false;
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome);
    true
}

/// Execute a live spell cast from a player-controlled vehicle or charmed/possessed
/// creature (`CMSG_PET_ACTION` flags `ACT_*`/`8..=15` or `CMSG_PET_CAST_SPELL`,
/// `PetHandler.cpp:290-404, 668-755`).
#[allow(clippy::too_many_arguments)]
pub fn execute_controlled_creature_spell_cast_from_core_like_cpp(
    core: &SessionCore,
    spell_store: Option<&wow_data::SpellStore>,
    creature_guid: ObjectGuid,
    spell_id: u32,
    requested_target: ObjectGuid,
    client_cast_id: Option<ObjectGuid>,
) -> bool {
    execute_controlled_creature_spell_cast_with_factions_from_core_like_cpp(
        core,
        spell_store,
        None,
        creature_guid,
        spell_id,
        requested_target,
        client_cast_id,
    )
}

/// Same as [`execute_controlled_creature_spell_cast_from_core_like_cpp`], supplying
/// `FactionTemplateStore` for friendly-faction checks on siege destructible buildings.
#[allow(clippy::too_many_arguments)]
pub fn execute_controlled_creature_spell_cast_with_factions_from_core_like_cpp(
    core: &SessionCore,
    spell_store: Option<&wow_data::SpellStore>,
    faction_templates: Option<&wow_data::progression_rewards::FactionTemplateStore>,
    creature_guid: ObjectGuid,
    spell_id: u32,
    requested_target: ObjectGuid,
    client_cast_id: Option<ObjectGuid>,
) -> bool {
    if !creature_guid.is_creature_or_vehicle() || spell_id == 0 {
        return false;
    }
    let Some(player_guid) = core.player_guid() else {
        return false;
    };
    let Some(spell_info) = spell_store.and_then(|s| s.get(spell_id as i32)) else {
        return false;
    };
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return false;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };

    let mut death_transitions = CharmTransitionOutcomeLikeCpp::default();
    let mut destructible_pkts =
        crate::destructible_siege::SiegeDestructiblePacketsLikeCpp::default();
    let packets: Vec<Vec<u8>> = {
        let Ok(mut guard) = manager.lock() else {
            return false;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return false;
        };
        let map = managed.map_mut();
        let controls = map
            .get_typed_player(player_guid)
            .is_some_and(|p| p.unit().subsystems().control.charmed_guid == Some(creature_guid));
        if !controls {
            return false;
        }
        let Some(caster) = map.get_typed_creature(creature_guid) else {
            return false;
        };
        if !caster.is_alive() {
            return false;
        }
        let known = caster.spells().contains(&spell_id)
            || caster
                .unit()
                .subsystems()
                .control
                .charm_info
                .as_ref()
                .is_some_and(|ci| {
                    ci.action_bar
                        .iter()
                        .chain(ci.charm_spells.iter())
                        .any(|&packed| unit_action_button_action_like_cpp(packed) == spell_id)
                });
        if !known {
            return false;
        }

        let target_guid = if !requested_target.is_empty() {
            requested_target
        } else {
            creature_guid
        };
        let cast_id = client_cast_id.unwrap_or_else(|| {
            wow_core::ObjectGuid::create_world_object(
                wow_core::guid::HighGuid::Cast,
                0,
                creature_guid.realm_id(),
                map_key.map_id as u16,
                0,
                spell_id,
                1,
            )
        });

        let mut out_pkts = Vec::new();
        let mut hit_targets = Vec::new();
        let mut victim_died_creature: Option<ObjectGuid> = None;
        for eff in spell_info.effects() {
            match eff.effect {
                wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE => {
                    let dmg = eff.effect_base_points.max(0) as u32;
                    if dmg > 0 && target_guid != creature_guid {
                        if target_guid.is_creature_or_vehicle()
                            && let Some(victim) = map.get_typed_creature_mut(target_guid)
                            && victim.is_alive()
                        {
                            let pre_hp = victim.current_hp();
                            let died = victim.take_damage_before_death_state_like_cpp(dmg);
                            let after_hp = victim.current_hp();
                            if died {
                                victim.unit_mut().subsystems_mut().combat.clear_threat();
                                victim
                                    .unit_mut()
                                    .set_death_state(wow_constants::DeathState::JustDied);
                                victim_died_creature = Some(target_guid);
                            } else {
                                let _ = crate::threat_sync::add_threat_with_redirects_on_map_like_cpp(
                                    map,
                                    target_guid,
                                    creature_guid,
                                    dmg as f32,
                                    false,
                                );
                            }
                            hit_targets.push(target_guid);
                            out_pkts.push(
                                wow_packet::packets::combat::HealthUpdate {
                                    guid: target_guid,
                                    health: after_hp as i64,
                                }
                                .to_bytes(),
                            );
                            out_pkts.push(
                                wow_packet::packets::combat::SpellNonMeleeDamageLog {
                                    target: target_guid,
                                    caster: creature_guid,
                                    cast_id,
                                    spell_id: spell_id as i32,
                                    visual_id: 0,
                                    damage: dmg.min(i32::MAX as u32) as i32,
                                    original_damage: dmg.min(i32::MAX as u32) as i32,
                                    overkill: if dmg > pre_hp {
                                        (dmg - pre_hp).min(i32::MAX as u32) as i32
                                    } else {
                                        -1
                                    },
                                    school_mask: 1,
                                    absorbed: 0,
                                    resisted: 0,
                                    shield_block: 0,
                                    periodic: false,
                                    flags: 0,
                                }
                                .to_bytes(),
                            );
                        } else if target_guid.is_player()
                            && let Some(victim) = map.get_typed_player_mut(target_guid)
                            && victim.unit().is_alive()
                        {
                            let cur = victim.unit().data().health;
                            let next = cur.saturating_sub(u64::from(dmg));
                            victim.unit_mut().set_health(next);
                            hit_targets.push(target_guid);
                            out_pkts.push(
                                wow_packet::packets::combat::HealthUpdate {
                                    guid: target_guid,
                                    health: next as i64,
                                }
                                .to_bytes(),
                            );
                        }
                    }
                }
                wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL => {
                    let heal = eff.effect_base_points.max(0) as u64;
                    if heal > 0
                        && let Some(u) = unit_mut_on_map(map, target_guid)
                        && u.is_alive()
                    {
                        let cur = u.data().health;
                        let max_hp = u.data().max_health;
                        let next = cur.saturating_add(heal).min(max_hp);
                        u.set_health(next);
                        hit_targets.push(target_guid);
                        out_pkts.push(
                            wow_packet::packets::combat::HealthUpdate {
                                guid: target_guid,
                                health: next as i64,
                            }
                            .to_bytes(),
                        );
                    }
                }
                wow_data::spell::spell_effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE
                | wow_data::spell::spell_effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR
                | wow_data::spell::spell_effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE =>
                {
                    if crate::destructible_siege::apply_siege_vehicle_destructible_effect_on_map_like_cpp(
                        map,
                        map_key.map_id as u16,
                        map_key.instance_id,
                        faction_templates,
                        creature_guid,
                        player_guid,
                        target_guid,
                        spell_id as i32,
                        eff.effect,
                        eff.effect_base_points,
                        eff.effect_misc_value_1,
                        &mut destructible_pkts,
                    ) {
                        hit_targets.push(target_guid);
                    }
                }
                _ => {}
            }
        }
        if let Some(dead_guid) = victim_died_creature {
            let veh_out = crate::vehicle_runtime::uninstall_vehicle_and_eject_all_on_map_like_cpp(
                map, dead_guid,
            );
            death_transitions.packets.extend(veh_out.packets);
            death_transitions
                .threat_clear_creatures
                .extend(veh_out.threat_clear_creatures);
            if let Some(charm_out) = remove_charmed_by_on_map_like_cpp(map, dead_guid, None) {
                death_transitions.packets.extend(charm_out.packets);
                death_transitions
                    .threat_clear_creatures
                    .extend(charm_out.threat_clear_creatures);
            }
        }
        if hit_targets.is_empty() {
            hit_targets.push(target_guid);
        }
        let go = wow_packet::packets::spell::SpellGoPkt {
            caster: creature_guid,
            cast_id,
            original_cast_id: ObjectGuid::EMPTY,
            spell_id: spell_id as i32,
            visual: wow_packet::packets::spell::SpellCastVisual::default(),
            cast_flags: 0,
            cast_flags_ex: 0,
            cast_time_ms: 0,
            target: wow_packet::packets::spell::SpellTargetData {
                flags: 0x02,
                unit: target_guid,
                ..Default::default()
            },
            cast_data: wow_packet::packets::spell::SpellCastData {
                caster_unit: Some(creature_guid),
                ..Default::default()
            },
            hit_targets,
            miss_targets: Vec::new(),
        };
        let mut final_pkts = vec![go.to_bytes()];
        final_pkts.extend(out_pkts);
        final_pkts
    };

    if packets.is_empty() {
        return false;
    }
    for raw in packets {
        core.send_raw_packet(&raw);
    }
    crate::destructible_siege::deliver_siege_destructible_packets_from_core_like_cpp(
        core,
        map_key.map_id as u16,
        map_key.instance_id,
        player_guid,
        &destructible_pkts,
    );
    if !death_transitions.packets.is_empty() || !death_transitions.threat_clear_creatures.is_empty()
    {
        deliver_charm_transition_packets_from_core_like_cpp(core, &death_transitions);
    }
    true
}
