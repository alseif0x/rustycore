// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Pet control, action bar, rename, abandon, autocast, and pet-info
//! handlers (`PetHandler.cpp`, Part-2 Wave P2.5 / #48).

use tracing::warn;
use wow_core::ObjectGuid;
use wow_entities::{
    ACT_COMMAND_LIKE_CPP, ACT_DISABLED_LIKE_CPP, ACT_ENABLED_LIKE_CPP, ACT_PASSIVE_LIKE_CPP,
    ACT_REACTION_LIKE_CPP, ReactState, make_unit_action_button_like_cpp,
    unit_action_button_action_like_cpp, unit_action_button_type_like_cpp,
};
use wow_packet::packets::pet::{
    COMMAND_ABANDON_LIKE_CPP, COMMAND_ATTACK_LIKE_CPP, COMMAND_FOLLOW_LIKE_CPP,
    COMMAND_MOVE_TO_LIKE_CPP, COMMAND_STAY_LIKE_CPP, ClearPetSpells,
    PET_ACTION_FEEDBACK_DEAD_LIKE_CPP, PET_ACTION_FEEDBACK_NO_TARGET_LIKE_CPP,
    PET_NAME_INVALID_LIKE_CPP, PET_NAME_NO_NAME_LIKE_CPP, PET_NAME_SUCCESS_LIKE_CPP,
    PET_NAME_THREE_CONSECUTIVE_LIKE_CPP, PET_NAME_TOO_LONG_LIKE_CPP, PET_NAME_TOO_SHORT_LIKE_CPP,
    PetAbandon, PetAction, PetActionFeedback, PetCastSpell, PetMode, PetNameInvalid, PetRename,
    PetSetAction, PetSpellAutocast, PetSpellsMessage, PetStopAttack, REACT_AGGRESSIVE_LIKE_CPP,
    REACT_DEFENSIVE_LIKE_CPP, REACT_PASSIVE_LIKE_CPP, RequestPetInfo,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::combat_handlers::CombatHandlerCxLikeCpp;

/// C++ `UNIT_ACTION_BUTTON_TYPE(action)` (`UnitDefines.h`: `(action & 0xFF000000) >> 24`).
#[inline]
fn unit_action_button_type_raw(action: u32) -> u8 {
    ((action & 0xFF00_0000) >> 24) as u8
}

/// Validate a hunter pet name per C++ `ObjectMgr::CheckPetName`.
#[must_use]
pub fn validate_pet_name_like_cpp(name: &str) -> u8 {
    if name.is_empty() {
        return PET_NAME_NO_NAME_LIKE_CPP;
    }
    let chars: Vec<char> = name.chars().collect();
    if chars.len() < 2 {
        return PET_NAME_TOO_SHORT_LIKE_CPP;
    }
    if chars.len() > 12 {
        return PET_NAME_TOO_LONG_LIKE_CPP;
    }
    let mut prev = '\0';
    let mut run = 0u8;
    for ch in chars {
        if !ch.is_alphabetic() {
            return PET_NAME_INVALID_LIKE_CPP;
        }
        let lc = ch.to_ascii_lowercase();
        if lc == prev {
            run += 1;
            if run >= 3 {
                return PET_NAME_THREE_CONSECUTIVE_LIKE_CPP;
            }
        } else {
            prev = lc;
            run = 1;
        }
    }
    PET_NAME_SUCCESS_LIKE_CPP
}

fn react_state_from_action_id(id: u32) -> Option<ReactState> {
    match id as u8 {
        REACT_PASSIVE_LIKE_CPP => Some(ReactState::Passive),
        REACT_DEFENSIVE_LIKE_CPP => Some(ReactState::Defensive),
        REACT_AGGRESSIVE_LIKE_CPP => Some(ReactState::Aggressive),
        _ => None,
    }
}

impl<'a> CombatHandlerCxLikeCpp<'a> {
    fn owns_pet_guid(&self, pet_guid: ObjectGuid) -> bool {
        if pet_guid.is_empty() {
            return false;
        }
        self.hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let control = &player.unit().subsystems().control;
                control.pet_guid() == pet_guid || control.charmed_guid == Some(pet_guid)
            })
            .unwrap_or(false)
    }

    /// `CMSG_PET_ACTION` (`0x348B`, `PetHandler.cpp:64-116, 141-461`).
    pub async fn handle_pet_action(&mut self, mut pkt: WorldPacket) {
        let req = match PetAction::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetAction parse failed: {error}"
                );
                return;
            }
        };
        if !self.owns_pet_guid(req.pet_guid) {
            return;
        }
        let (action_id, flag) = {
            let flag_343 = unit_action_button_type_like_cpp(req.action);
            let flag_24 = unit_action_button_type_raw(req.action);
            let raw_action_24 = req.action & 0x00FF_FFFF;
            let is_legacy_24 = (req.action & 0x0080_0000) == 0
                && (matches!(
                    flag_24,
                    ACT_ENABLED_LIKE_CPP | ACT_DISABLED_LIKE_CPP | ACT_PASSIVE_LIKE_CPP
                ) || (flag_24 == ACT_COMMAND_LIKE_CPP && raw_action_24 <= 4)
                    || (flag_24 == ACT_REACTION_LIKE_CPP && raw_action_24 <= 3));
            if is_legacy_24 {
                (raw_action_24, flag_24)
            } else {
                (unit_action_button_action_like_cpp(req.action), flag_343)
            }
        };
        // C++ `PetHandler.cpp:290-404`: `ACT_DISABLED`/`ACT_PASSIVE`/`ACT_ENABLED` (plus
        // vehicle spell slots `8..=15` from `VehicleSpellInitialize`) dispatch a manual spell
        // cast directly and do NOT send `SMSG_PET_MODE`.
        if matches!(
            flag,
            ACT_ENABLED_LIKE_CPP | ACT_DISABLED_LIKE_CPP | ACT_PASSIVE_LIKE_CPP
        ) || (8..=15).contains(&flag)
        {
            self.execute_pet_spell_cast_like_cpp(
                req.pet_guid,
                action_id,
                req.target_guid,
                None,
                true,
            );
            return;
        }
        // Charmed/possessed creature commands (`COMMAND_ATTACK`/`FOLLOW`/`STAY`/`MOVE_TO`,
        // `ACT_REACTION`, `COMMAND_ABANDON` -> release charm).
        if req.pet_guid.is_creature_or_vehicle() {
            if flag == ACT_COMMAND_LIKE_CPP && action_id as u8 == COMMAND_ABANDON_LIKE_CPP {
                let player_guid = self.hub.shared().core.player_guid();
                let _ =
                    crate::charm_possess_runtime::remove_charm_or_possess_aura_from_core_like_cpp(
                        self.hub.shared().core,
                        req.pet_guid,
                        player_guid,
                    );
                return;
            }
            let owner_pacified = self
                .hub
                .shared()
                .core
                .with_owned_player_like_cpp(|player| {
                    player
                        .unit()
                        .unit_flags_like_cpp()
                        .contains(wow_constants::unit::UnitFlags::PACIFIED)
                })
                .unwrap_or(false);
            let mode = self.hub.core.mutate_canonical_creature_by_guid_like_cpp(
                req.pet_guid,
                |creature| {
                    if !creature.is_alive() {
                        return Err(PET_ACTION_FEEDBACK_DEAD_LIKE_CPP);
                    }
                    match flag {
                        ACT_REACTION_LIKE_CPP => {
                            if let Some(react) = react_state_from_action_id(action_id) {
                                creature.set_react_state(react);
                                if react == ReactState::Passive {
                                    creature.combat_stop();
                                }
                            }
                        }
                        ACT_COMMAND_LIKE_CPP => match action_id as u8 {
                            COMMAND_STAY_LIKE_CPP | COMMAND_FOLLOW_LIKE_CPP => {
                                creature.combat_stop();
                                if let Some(ci) = creature
                                    .unit_mut()
                                    .subsystems_mut()
                                    .control
                                    .charm_info
                                    .as_mut()
                                {
                                    ci.command_state = action_id as u8;
                                }
                            }
                            COMMAND_ATTACK_LIKE_CPP => {
                                if owner_pacified {
                                    return Ok(None);
                                }
                                if req.target_guid.is_empty() {
                                    return Err(PET_ACTION_FEEDBACK_NO_TARGET_LIKE_CPP);
                                }
                                creature.unit_mut().set_attacking(Some(req.target_guid));
                                if let Some(ci) = creature
                                    .unit_mut()
                                    .subsystems_mut()
                                    .control
                                    .charm_info
                                    .as_mut()
                                {
                                    ci.command_state = COMMAND_ATTACK_LIKE_CPP;
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    let react = creature.react_state() as u8;
                    let cmd = creature
                        .unit()
                        .subsystems()
                        .control
                        .charm_info
                        .as_ref()
                        .map_or(COMMAND_FOLLOW_LIKE_CPP, |ci| ci.command_state);
                    Ok(Some((react, cmd)))
                },
            );
            match mode {
                Some(Err(feedback)) => {
                    self.hub
                        .shared()
                        .core
                        .send_packet_realm(&PetActionFeedback {
                            spell_id: 0,
                            response: feedback,
                        });
                }
                Some(Ok(Some((react_state, command_state)))) => {
                    self.hub.shared().core.send_packet(&PetMode {
                        pet_guid: req.pet_guid,
                        react_state,
                        command_state,
                        flag: 0,
                    });
                }
                _ => {}
            }
            return;
        }
        // C++ `WorldSession::HandlePetActionHelper` (`PetHandler.cpp:183-188`):
        // read owner's `UNIT_FLAG_PACIFIED` before acquiring the pet map lock (never nest locks).
        let owner_pacified = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                player
                    .unit()
                    .unit_flags_like_cpp()
                    .contains(wow_constants::unit::UnitFlags::PACIFIED)
            })
            .unwrap_or(false);

        let result = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(req.pet_guid, |pet| {
                if !pet.creature().is_alive() {
                    return Err(PET_ACTION_FEEDBACK_DEAD_LIKE_CPP);
                }
                match flag {
                    ACT_REACTION_LIKE_CPP => {
                        if let Some(react) = react_state_from_action_id(action_id) {
                            pet.creature_mut().set_react_state(react);
                            if react == ReactState::Passive {
                                pet.creature_mut().combat_stop();
                            }
                        }
                    }
                    ACT_COMMAND_LIKE_CPP => match action_id as u8 {
                        COMMAND_STAY_LIKE_CPP => {
                            pet.creature_mut().combat_stop();
                            if let Some(ci) = pet
                                .creature_mut()
                                .unit_mut()
                                .subsystems_mut()
                                .control
                                .charm_info
                                .as_mut()
                            {
                                ci.command_state = COMMAND_STAY_LIKE_CPP;
                            }
                        }
                        COMMAND_FOLLOW_LIKE_CPP => {
                            pet.creature_mut().combat_stop();
                            if let Some(ci) = pet
                                .creature_mut()
                                .unit_mut()
                                .subsystems_mut()
                                .control
                                .charm_info
                                .as_mut()
                            {
                                ci.command_state = COMMAND_FOLLOW_LIKE_CPP;
                            }
                        }
                        COMMAND_ATTACK_LIKE_CPP => {
                            // C++ `PetHandler.cpp:183-188`: pacified owner silently cannot issue pet attack.
                            if owner_pacified {
                                return Ok((None, false));
                            }
                            if req.target_guid.is_empty() {
                                return Err(PET_ACTION_FEEDBACK_NO_TARGET_LIKE_CPP);
                            }
                            pet.creature_mut()
                                .unit_mut()
                                .set_attacking(Some(req.target_guid));
                            if let Some(ci) = pet
                                .creature_mut()
                                .unit_mut()
                                .subsystems_mut()
                                .control
                                .charm_info
                                .as_mut()
                            {
                                ci.command_state = COMMAND_ATTACK_LIKE_CPP;
                            }
                        }
                        COMMAND_MOVE_TO_LIKE_CPP => {
                            pet.creature_mut().combat_stop();
                            if req.action_position.x != 0.0
                                || req.action_position.y != 0.0
                                || req.action_position.z != 0.0
                            {
                                pet.creature_mut().set_ai_home_position(req.action_position);
                                pet.creature_mut()
                                    .unit_mut()
                                    .world_mut()
                                    .relocate(req.action_position);
                            }
                            if let Some(ci) = pet
                                .creature_mut()
                                .unit_mut()
                                .subsystems_mut()
                                .control
                                .charm_info
                                .as_mut()
                            {
                                ci.command_state = COMMAND_MOVE_TO_LIKE_CPP;
                            }
                        }
                        COMMAND_ABANDON_LIKE_CPP => {
                            return Ok((None, true));
                        }
                        _ => {}
                    },
                    _ => {}
                }
                let react = pet.creature().react_state() as u8;
                let cmd = pet
                    .creature()
                    .unit()
                    .subsystems()
                    .control
                    .charm_info
                    .as_ref()
                    .map_or(COMMAND_FOLLOW_LIKE_CPP, |ci| ci.command_state);
                Ok((Some((react, cmd)), false))
            });

        match result {
            Some(Err(feedback)) => {
                self.hub
                    .shared()
                    .core
                    .send_packet_realm(&PetActionFeedback {
                        spell_id: 0,
                        response: feedback,
                    });
            }
            Some(Ok((_, true))) => {
                if let Some(pet_number) = self.abandon_owned_pet(req.pet_guid) {
                    self.persist_delete_pet_if_present(pet_number).await;
                }
            }
            Some(Ok((Some((react_state, command_state)), false))) => {
                self.hub.shared().core.send_packet(&PetMode {
                    pet_guid: req.pet_guid,
                    react_state,
                    command_state,
                    flag: 0,
                });
            }
            _ => {}
        }
    }

    /// `CMSG_PET_STOP_ATTACK` (`0x348C`, `PetHandler.cpp:118-139`).
    pub async fn handle_pet_stop_attack(&mut self, mut pkt: WorldPacket) {
        let req = match PetStopAttack::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetStopAttack parse failed: {error}"
                );
                return;
            }
        };
        if !self.owns_pet_guid(req.pet_guid) {
            return;
        }
        let _ = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(req.pet_guid, |pet| {
                if pet.creature().is_alive() {
                    pet.creature_mut().combat_stop();
                }
            });
    }

    /// `CMSG_PET_SET_ACTION` (`0x348A`, `PetHandler.cpp:463-527`).
    pub async fn handle_pet_set_action(&mut self, mut pkt: WorldPacket) {
        let req = match PetSetAction::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetSetAction parse failed: {error}"
                );
                return;
            }
        };
        if !self.owns_pet_guid(req.pet_guid) || req.index >= 10 {
            return;
        }
        let idx = req.index as usize;
        let _ = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(req.pet_guid, |pet| {
                if let Some(ci) = pet
                    .creature_mut()
                    .unit_mut()
                    .subsystems_mut()
                    .control
                    .charm_info
                    .as_mut()
                {
                    ci.action_bar[idx] = req.action;
                }
            });
    }

    /// `CMSG_PET_ABANDON` (`0x348D`, `PetHandler.cpp:608-616`).
    pub async fn handle_pet_abandon(&mut self, mut pkt: WorldPacket) {
        let req = match PetAbandon::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetAbandon parse failed: {error}"
                );
                return;
            }
        };
        if !self.owns_pet_guid(req.pet) {
            return;
        }
        if let Some(pet_number) = self.abandon_owned_pet(req.pet) {
            self.persist_delete_pet_if_present(pet_number).await;
        }
    }

    fn abandon_owned_pet(&mut self, pet_guid: ObjectGuid) -> Option<u32> {
        let pet_number = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
                let num = pet
                    .creature()
                    .unit()
                    .subsystems()
                    .control
                    .charm_info
                    .as_ref()
                    .map(|ci| ci.pet_number)
                    .unwrap_or(0);
                pet.set_removed(true);
                pet.creature_mut().combat_stop();
                num
            })
            .filter(|&n| n != 0);
        let _ = self.hub.core.with_owned_player_mut_like_cpp(|player| {
            let control = &mut player.unit_mut().subsystems_mut().control;
            if control.pet_guid() == pet_guid {
                control.set_pet_guid(ObjectGuid::EMPTY);
            }
            if control.charmed_guid == Some(pet_guid) {
                control.charmed_guid = None;
            }
        });
        self.hub.shared().core.send_packet(&ClearPetSpells);
        pet_number
    }

    /// `CMSG_PET_SPELL_AUTOCAST` (`0x348F`, `PetHandler.cpp:618-666`).
    pub async fn handle_pet_spell_autocast(&mut self, mut pkt: WorldPacket) {
        let req = match PetSpellAutocast::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetSpellAutocast parse failed: {error}"
                );
                return;
            }
        };
        if !self.owns_pet_guid(req.pet_guid) || req.spell_id == 0 {
            return;
        }
        let new_state = if req.autocast_enabled {
            ACT_ENABLED_LIKE_CPP
        } else {
            ACT_DISABLED_LIKE_CPP
        };
        let persist_payload = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(req.pet_guid, |pet| {
                let _ = pet.toggle_autocast_like_cpp(req.spell_id, req.autocast_enabled, true);
                let ci = pet
                    .creature_mut()
                    .unit_mut()
                    .subsystems_mut()
                    .control
                    .charm_info
                    .as_mut()?;
                let mut rows = Vec::new();
                for btn in &mut ci.action_bar {
                    let action_id = unit_action_button_action_like_cpp(*btn);
                    if action_id == req.spell_id {
                        *btn = make_unit_action_button_like_cpp(req.spell_id, new_state);
                    }
                    let active = unit_action_button_type_like_cpp(*btn);
                    if action_id != 0
                        && matches!(active, ACT_ENABLED_LIKE_CPP | ACT_DISABLED_LIKE_CPP)
                    {
                        rows.push(wow_persistence::PetSpellPersistRowLikeCpp {
                            spell_id: action_id,
                            active,
                        });
                    }
                }
                (ci.pet_number != 0).then_some((ci.pet_number, rows))
            })
            .flatten();
        if let Some((pet_number, rows)) = persist_payload {
            self.persist_pet_spells_if_present(pet_number, rows).await;
        }
    }

    /// `CMSG_PET_RENAME` (`0x3686`, `PetHandler.cpp:529-606`).
    pub async fn handle_pet_rename(&mut self, mut pkt: WorldPacket) {
        let req = match PetRename::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetRename parse failed: {error}"
                );
                return;
            }
        };
        if !self.owns_pet_guid(req.pet_guid) {
            return;
        }
        let reason = validate_pet_name_like_cpp(&req.new_name);
        if reason != PET_NAME_SUCCESS_LIKE_CPP {
            self.hub.shared().core.send_packet(&PetNameInvalid {
                result: reason,
                pet_guid: req.pet_guid,
                pet_number: req.pet_number,
                new_name: req.new_name,
            });
            return;
        }
        let pet_number = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(req.pet_guid, |pet| {
                pet.set_declined_name(Some(req.new_name.clone()));
                pet.set_group_update_flag(0x0000_0200); // GROUP_UPDATE_FLAG_PET_NAME
                pet.creature()
                    .unit()
                    .subsystems()
                    .control
                    .charm_info
                    .as_ref()
                    .map(|ci| ci.pet_number)
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        let effective_pet_number = u32::try_from(req.pet_number)
            .ok()
            .filter(|&n| n != 0)
            .unwrap_or(pet_number);
        if effective_pet_number != 0 {
            self.persist_rename_pet_if_present(effective_pet_number, req.new_name)
                .await;
        }
    }

    async fn persist_rename_pet_if_present(&self, pet_number: u32, new_name: String) {
        let port = self
            .hub
            .shared()
            .core
            .directory
            .pet_stable_persistence
            .clone();
        let owner_low = self
            .hub
            .shared()
            .core
            .player_guid()
            .map(|g| g.counter() as u64)
            .unwrap_or(0);
        if let (Some(port), true) = (port, owner_low != 0) {
            let outcome = port
                .rename_pet_like_cpp(owner_low, pet_number, new_name)
                .await;
            if !matches!(
                outcome,
                wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::Committed
            ) {
                warn!(
                    pet_number,
                    ?outcome,
                    "pet rename persistence did not commit"
                );
            }
        }
    }

    async fn persist_delete_pet_if_present(&self, pet_number: u32) {
        let port = self
            .hub
            .shared()
            .core
            .directory
            .pet_stable_persistence
            .clone();
        if let Some(port) = port {
            let outcome = port.delete_pet_like_cpp(pet_number).await;
            if !matches!(
                outcome,
                wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::Committed
            ) {
                warn!(
                    pet_number,
                    ?outcome,
                    "pet delete persistence did not commit"
                );
            }
        }
    }

    async fn persist_pet_spells_if_present(
        &self,
        pet_number: u32,
        spells: Vec<wow_persistence::PetSpellPersistRowLikeCpp>,
    ) {
        let port = self
            .hub
            .shared()
            .core
            .directory
            .pet_stable_persistence
            .clone();
        if let Some(port) = port {
            let outcome = port.save_pet_spells_like_cpp(pet_number, spells).await;
            if !matches!(
                outcome,
                wow_persistence::ArenaPetPersistenceOutcomeLikeCpp::Committed
            ) {
                warn!(
                    pet_number,
                    ?outcome,
                    "pet spells persistence did not commit"
                );
            }
        }
    }

    /// `CMSG_PET_CAST_SPELL` (`0x329B`, `PetHandler.cpp:668-755`).
    pub async fn handle_pet_cast_spell(&mut self, mut pkt: WorldPacket) {
        let req = match PetCastSpell::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetCastSpell parse failed: {error}"
                );
                return;
            }
        };
        if !self.owns_pet_guid(req.pet_guid) {
            return;
        }
        let Ok(spell_id) = u32::try_from(req.cast.spell_id) else {
            return;
        };
        self.execute_pet_spell_cast_like_cpp(
            req.pet_guid,
            spell_id,
            req.cast.target.unit,
            Some(req.cast.cast_id),
            false,
        );
    }

    /// `CMSG_REQUEST_PET_INFO` (`0x3490`, `PetHandler.cpp:767-786`).
    pub async fn handle_request_pet_info(&mut self, mut pkt: WorldPacket) {
        if let Err(error) = RequestPetInfo::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "RequestPetInfo parse failed: {error}"
            );
            return;
        }
        let pet_guid = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| player.unit().subsystems().control.pet_guid())
            .unwrap_or(ObjectGuid::EMPTY);
        if pet_guid.is_empty() {
            return;
        }
        let tpl_store = self
            .hub
            .shared()
            .catalogs
            .creature_template_lifecycle_store_like_cpp()
            .cloned();
        let msg = self
            .hub
            .shared()
            .core
            .with_canonical_pet_mut_like_cpp(pet_guid, |pet| {
                let react_state = pet.creature().react_state() as u8;
                let creature_family = tpl_store
                    .as_deref()
                    .and_then(|s| s.get(pet.creature().entry()))
                    .map_or(0, |t| t.family.min(u32::from(u16::MAX)) as u16);
                let (command_state, action_buttons) = pet
                    .creature()
                    .unit()
                    .subsystems()
                    .control
                    .charm_info
                    .as_ref()
                    .map_or((COMMAND_FOLLOW_LIKE_CPP, [0u32; 10]), |ci| {
                        (ci.command_state, ci.action_bar)
                    });
                let actions: Vec<u32> = pet.spells().keys().copied().collect();
                PetSpellsMessage {
                    pet_guid,
                    creature_family,
                    specialization: pet.specialization(),
                    time_limit: pet.duration_ms().max(0) as u32,
                    command_state,
                    flag: 0,
                    react_state,
                    action_buttons,
                    actions,
                }
            });
        if let Some(msg) = msg {
            self.hub.shared().core.send_packet(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pet_name_validation_matches_cpp_length_character_and_repeat_rules() {
        assert_eq!(validate_pet_name_like_cpp(""), PET_NAME_NO_NAME_LIKE_CPP);
        assert_eq!(validate_pet_name_like_cpp("A"), PET_NAME_TOO_SHORT_LIKE_CPP);
        assert_eq!(
            validate_pet_name_like_cpp("ABCDEFGHIJKLM"),
            PET_NAME_TOO_LONG_LIKE_CPP
        );
        assert_eq!(
            validate_pet_name_like_cpp("Wolf1"),
            PET_NAME_INVALID_LIKE_CPP
        );
        assert_eq!(
            validate_pet_name_like_cpp("Wooof"),
            PET_NAME_THREE_CONSECUTIVE_LIKE_CPP
        );
        assert_eq!(
            validate_pet_name_like_cpp("Shadowfang"),
            PET_NAME_SUCCESS_LIKE_CPP
        );
    }
}
