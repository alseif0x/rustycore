// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Remaining spell/combat/summon handlers (`SpellHandler.cpp:447-569` &
//! `MovementHandler.cpp:568-574`, Part-2 Wave P2.6c / #48):
//! - `CMSG_KEYBOUND_OVERRIDE` (`0x3223`)
//! - `CMSG_SUMMON_RESPONSE` (`0x366C`)
//! - `CMSG_GET_MIRROR_IMAGE_DATA` (`0x3297`)
//! - `CMSG_MISSILE_TRAJECTORY_COLLISION` (`0x318D`)
//! - `CMSG_UPDATE_MISSILE_TRAJECTORY` (`0x3A43`)

use tracing::{debug, warn};
use wow_packet::packets::world_services::{
    GetMirrorImageData, KeyboundOverride, MissileTrajectoryCollision,
    NotifyMissileTrajectoryCollision, SummonResponse, UpdateMissileTrajectory,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::combat_handlers::CombatHandlerCxLikeCpp;

impl<'a> CombatHandlerCxLikeCpp<'a> {
    /// `CMSG_KEYBOUND_OVERRIDE` (`0x3223`, `SpellHandler.cpp:558-569`).
    pub async fn handle_keybound_override(&mut self, mut pkt: WorldPacket) {
        let req = match KeyboundOverride::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("KeyboundOverride parse failed: {error}");
                return;
            }
        };
        debug!(
            account = self.hub.shared().core.account_id,
            override_id = req.override_id,
            "HandleKeyboundOverride validated"
        );
    }

    /// `CMSG_SUMMON_RESPONSE` (`0x366C`, `MovementHandler.cpp:568-574`).
    pub async fn handle_summon_response(&mut self, mut pkt: WorldPacket) {
        let req = match SummonResponse::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("SummonResponse parse failed: {error}");
                return;
            }
        };
        let alive = self
            .hub
            .shared()
            .resolved_player_is_alive_like_cpp()
            .unwrap_or(false);
        let in_combat = self
            .hub
            .shared()
            .resolved_in_combat_like_cpp()
            .unwrap_or(false);
        if !alive || in_combat {
            debug!(
                account = self.hub.shared().core.account_id,
                "SummonResponse rejected: player dead or in combat"
            );
            return;
        }
        debug!(
            account = self.hub.shared().core.account_id,
            summoner = %req.summoner_guid,
            accept = req.accept,
            "SummonResponse validated"
        );
    }

    /// `CMSG_GET_MIRROR_IMAGE_DATA` (`0x3297`, `SpellHandler.cpp:447-516`).
    pub async fn handle_get_mirror_image_data(&mut self, mut pkt: WorldPacket) {
        let req = match GetMirrorImageData::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("GetMirrorImageData parse failed: {error}");
                return;
            }
        };
        if req.unit_guid.is_empty() {
            return;
        }
        debug!(
            account = self.hub.shared().core.account_id,
            unit = %req.unit_guid,
            "GetMirrorImageData validated"
        );
    }

    /// `CMSG_MISSILE_TRAJECTORY_COLLISION` (`0x318D`, `SpellHandler.cpp:518-540`).
    pub async fn handle_missile_trajectory_collision(&mut self, mut pkt: WorldPacket) {
        let req = match MissileTrajectoryCollision::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("MissileTrajectoryCollision parse failed: {error}");
                return;
            }
        };
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        if req.target != player_guid || req.spell_id <= 0 {
            return;
        }
        self.hub.core.send_packet(&NotifyMissileTrajectoryCollision {
            caster: req.target,
            cast_id: req.cast_id,
            collision_pos: req.collision_pos,
        });
    }

    /// `CMSG_UPDATE_MISSILE_TRAJECTORY` (`0x3A43`, `SpellHandler.cpp:542-556`).
    pub async fn handle_update_missile_trajectory(&mut self, mut pkt: WorldPacket) {
        let req = match UpdateMissileTrajectory::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("UpdateMissileTrajectory parse failed: {error}");
                return;
            }
        };
        if req.guid.is_empty() || req.spell_id <= 0 {
            return;
        }
        debug!(
            account = self.hub.shared().core.account_id,
            guid = %req.guid,
            spell_id = req.spell_id,
            pitch = req.pitch,
            speed = req.speed,
            "UpdateMissileTrajectory validated"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_combat_ops_wire_types_present() {
        assert_eq!(KeyboundOverride::OPCODE, wow_constants::ClientOpcodes::KeyboundOverride);
        assert_eq!(SummonResponse::OPCODE, wow_constants::ClientOpcodes::SummonResponse);
        assert_eq!(GetMirrorImageData::OPCODE, wow_constants::ClientOpcodes::GetMirrorImageData);
        assert_eq!(
            MissileTrajectoryCollision::OPCODE,
            wow_constants::ClientOpcodes::MissileTrajectoryCollision
        );
        assert_eq!(
            UpdateMissileTrajectory::OPCODE,
            wow_constants::ClientOpcodes::UpdateMissileTrajectory
        );
    }
}
