// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Remaining 3.4.3 world service, scene, conversation, summon, mirror-image,
//! missile-trajectory, black-market, and token packets (Part-2 Wave P2.6c / #48):
//! - `ScenePackets.cpp`: `PlayScene`, `CancelScene`, `ScenePlaybackComplete`,
//!   `ScenePlaybackCanceled`, `SceneTriggerEvent`
//! - `MiscPackets.cpp`: `ConversationLineStarted`
//! - `SpellPackets.cpp`: `KeyboundOverride`, `GetMirrorImageData`,
//!   `MirrorImageComponentedData`, `MirrorImageCreatureData`,
//!   `MissileTrajectoryCollision`, `NotifyMissileTrajectoryCollision`,
//!   `UpdateMissileTrajectory`
//! - `MovementPackets.cpp`: `SummonResponse`
//! - `BlackMarketPackets.cpp`: `BlackMarketOpen`
//! - `TokenPackets.cpp`: `CommerceTokenGetMarketPrice`,
//!   `CommerceTokenGetMarketPriceResponse`

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::packets::character::ChrCustomizationChoice;
use crate::packets::movement::MovementInfo;
use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

/// `CMSG_SCENE_PLAYBACK_COMPLETE` (`0x321F`, `ScenePackets.cpp:48-51`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScenePlaybackComplete {
    pub scene_instance_id: u32,
}

impl ClientPacket for ScenePlaybackComplete {
    const OPCODE: ClientOpcodes = ClientOpcodes::ScenePlaybackComplete;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            scene_instance_id: pkt.read_uint32()?,
        })
    }
}

/// `CMSG_SCENE_PLAYBACK_CANCELED` (`0x3220`, `ScenePackets.cpp:53-56`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScenePlaybackCanceled {
    pub scene_instance_id: u32,
}

impl ClientPacket for ScenePlaybackCanceled {
    const OPCODE: ClientOpcodes = ClientOpcodes::ScenePlaybackCanceled;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            scene_instance_id: pkt.read_uint32()?,
        })
    }
}

/// `CMSG_SCENE_TRIGGER_EVENT` (`0x3221`, `ScenePackets.cpp:41-46`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneTriggerEvent {
    pub scene_instance_id: u32,
    pub event: String,
}

impl ClientPacket for SceneTriggerEvent {
    const OPCODE: ClientOpcodes = ClientOpcodes::SceneTriggerEvent;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let len = pkt.read_bits(6)? as usize;
        let scene_instance_id = pkt.read_uint32()?;
        let event = pkt.read_string(len)?;
        Ok(Self {
            scene_instance_id,
            event,
        })
    }
}

/// `SMSG_PLAY_SCENE` (`0x2636`, `ScenePackets.cpp:20-32`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayScene {
    pub scene_id: i32,
    pub playback_flags: u32,
    pub scene_instance_id: u32,
    pub scene_script_package_id: i32,
    pub transport_guid: ObjectGuid,
    pub location: [f32; 4],
    pub encrypted: bool,
}

impl ServerPacket for PlayScene {
    const OPCODE: ServerOpcodes = ServerOpcodes::PlayScene;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.scene_id);
        pkt.write_uint32(self.playback_flags);
        pkt.write_uint32(self.scene_instance_id);
        pkt.write_int32(self.scene_script_package_id);
        pkt.write_packed_guid(&self.transport_guid);
        for coord in self.location {
            pkt.write_float(coord);
        }
        pkt.write_bit(self.encrypted);
        pkt.flush_bits();
    }
}

/// `SMSG_CANCEL_SCENE` (`0x2637`, `ScenePackets.cpp:34-39`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelScene {
    pub scene_instance_id: i32,
}

impl ServerPacket for CancelScene {
    const OPCODE: ServerOpcodes = ServerOpcodes::CancelScene;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.scene_instance_id);
    }
}

/// `CMSG_CONVERSATION_LINE_STARTED` (`0x3546`, `MiscPackets.cpp:761-765`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationLineStarted {
    pub conversation_guid: ObjectGuid,
    pub line_id: u32,
}

impl ClientPacket for ConversationLineStarted {
    const OPCODE: ClientOpcodes = ClientOpcodes::ConversationLineStarted;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let conversation_guid = pkt.read_packed_guid()?;
        let line_id = pkt.read_uint32()?;
        Ok(Self {
            conversation_guid,
            line_id,
        })
    }
}

/// `CMSG_KEYBOUND_OVERRIDE` (`0x3223`, `SpellPackets.cpp:1024-1027`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboundOverride {
    pub override_id: u16,
}

impl ClientPacket for KeyboundOverride {
    const OPCODE: ClientOpcodes = ClientOpcodes::KeyboundOverride;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            override_id: pkt.read_uint16()?,
        })
    }
}

/// `CMSG_SUMMON_RESPONSE` (`0x366C`, `MovementPackets.cpp:972-976`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummonResponse {
    pub summoner_guid: ObjectGuid,
    pub accept: bool,
}

impl ClientPacket for SummonResponse {
    const OPCODE: ClientOpcodes = ClientOpcodes::SummonResponse;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let summoner_guid = pkt.read_packed_guid()?;
        let accept = pkt.read_bit()?;
        Ok(Self {
            summoner_guid,
            accept,
        })
    }
}

/// `SMSG_SUMMON_REQUEST` (`0x2721`, `MovementPackets.cpp:993-1003`, `CONNECTION_TYPE_INSTANCE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummonRequest {
    pub summoner_guid: ObjectGuid,
    pub summoner_virtual_realm_address: u32,
    pub area_id: i32,
    pub reason: u8,
    pub skip_starting_area: bool,
}

impl ServerPacket for SummonRequest {
    const OPCODE: ServerOpcodes = ServerOpcodes::SummonRequest;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.summoner_guid);
        pkt.write_uint32(self.summoner_virtual_realm_address);
        pkt.write_int32(self.area_id);
        pkt.write_uint8(self.reason);
        pkt.write_bit(self.skip_starting_area);
        pkt.flush_bits();
    }
}

/// `CMSG_GET_MIRROR_IMAGE_DATA` (`0x3297`, `SpellPackets.cpp:878-881`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GetMirrorImageData {
    pub unit_guid: ObjectGuid,
}

impl ClientPacket for GetMirrorImageData {
    const OPCODE: ClientOpcodes = ClientOpcodes::GetMirrorImageData;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            unit_guid: pkt.read_packed_guid()?,
        })
    }
}

/// `SMSG_MIRROR_IMAGE_COMPONENTED_DATA` (`0x2C14`, `SpellPackets.cpp:890-909`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorImageComponentedData {
    pub unit_guid: ObjectGuid,
    pub display_id: i32,
    pub spell_visual_kit_id: i32,
    pub race_id: u8,
    pub gender: u8,
    pub class_id: u8,
    pub customizations: Vec<ChrCustomizationChoice>,
    pub guild_guid: ObjectGuid,
    pub item_display_ids: Vec<i32>,
}

impl ServerPacket for MirrorImageComponentedData {
    const OPCODE: ServerOpcodes = ServerOpcodes::MirrorImageComponentedData;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit_guid);
        pkt.write_int32(self.display_id);
        pkt.write_int32(self.spell_visual_kit_id);
        pkt.write_uint8(self.race_id);
        pkt.write_uint8(self.gender);
        pkt.write_uint8(self.class_id);
        pkt.write_uint32(self.customizations.len() as u32);
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_uint32(self.item_display_ids.len() as u32);
        for c in &self.customizations {
            pkt.write_int32(c.option_id);
            pkt.write_int32(c.choice_id);
        }
        for item_display_id in &self.item_display_ids {
            pkt.write_int32(*item_display_id);
        }
    }
}

/// `SMSG_MIRROR_IMAGE_CREATURE_DATA` (`0x2C13`, `SpellPackets.cpp:911-918`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MirrorImageCreatureData {
    pub unit_guid: ObjectGuid,
    pub display_id: i32,
    pub spell_visual_kit_id: i32,
}

impl ServerPacket for MirrorImageCreatureData {
    const OPCODE: ServerOpcodes = ServerOpcodes::MirrorImageCreatureData;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit_guid);
        pkt.write_int32(self.display_id);
        pkt.write_int32(self.spell_visual_kit_id);
    }
}

/// `CMSG_MISSILE_TRAJECTORY_COLLISION` (`0x318D`, `SpellPackets.cpp:940-946`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MissileTrajectoryCollision {
    pub target: ObjectGuid,
    pub spell_id: i32,
    pub cast_id: ObjectGuid,
    pub collision_pos: [f32; 3],
}

impl ClientPacket for MissileTrajectoryCollision {
    const OPCODE: ClientOpcodes = ClientOpcodes::MissileTrajectoryCollision;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let target = pkt.read_packed_guid()?;
        let spell_id = pkt.read_int32()?;
        let cast_id = pkt.read_packed_guid()?;
        let collision_pos = [pkt.read_float()?, pkt.read_float()?, pkt.read_float()?];
        Ok(Self {
            target,
            spell_id,
            cast_id,
            collision_pos,
        })
    }
}

/// `SMSG_NOTIFY_MISSILE_TRAJECTORY_COLLISION` (`0x26AA`, `SpellPackets.cpp:948-955`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NotifyMissileTrajectoryCollision {
    pub caster: ObjectGuid,
    pub cast_id: ObjectGuid,
    pub collision_pos: [f32; 3],
}

impl ServerPacket for NotifyMissileTrajectoryCollision {
    const OPCODE: ServerOpcodes = ServerOpcodes::NotifyMissileTrajectoryCollision;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.caster);
        pkt.write_packed_guid(&self.cast_id);
        for coord in self.collision_pos {
            pkt.write_float(coord);
        }
    }
}

/// `CMSG_UPDATE_MISSILE_TRAJECTORY` (`0x3A43`, `SpellPackets.cpp:957-972`).
#[derive(Debug, Clone)]
pub struct UpdateMissileTrajectory {
    pub guid: ObjectGuid,
    pub cast_id: ObjectGuid,
    pub move_msg_id: u16,
    pub spell_id: i32,
    pub pitch: f32,
    pub speed: f32,
    pub fire_pos: [f32; 3],
    pub impact_pos: [f32; 3],
    pub has_status: bool,
    pub status: Option<MovementInfo>,
}

impl ClientPacket for UpdateMissileTrajectory {
    const OPCODE: ClientOpcodes = ClientOpcodes::UpdateMissileTrajectory;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let guid = pkt.read_packed_guid()?;
        let cast_id = pkt.read_packed_guid()?;
        let move_msg_id = pkt.read_uint16()?;
        let spell_id = pkt.read_int32()?;
        let pitch = pkt.read_float()?;
        let speed = pkt.read_float()?;
        let fire_pos = [pkt.read_float()?, pkt.read_float()?, pkt.read_float()?];
        let impact_pos = [pkt.read_float()?, pkt.read_float()?, pkt.read_float()?];
        let has_status = pkt.read_bit()?;
        pkt.reset_bits();
        let status = if has_status {
            Some(MovementInfo::read(pkt)?)
        } else {
            None
        };
        Ok(Self {
            guid,
            cast_id,
            move_msg_id,
            spell_id,
            pitch,
            speed,
            fire_pos,
            impact_pos,
            has_status,
            status,
        })
    }
}

/// `CMSG_BLACK_MARKET_OPEN` (`0x352B`, `BlackMarketPackets.cpp:20-23`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlackMarketOpen {
    pub guid: ObjectGuid,
}

impl ClientPacket for BlackMarketOpen {
    const OPCODE: ClientOpcodes = ClientOpcodes::BlackMarketOpen;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            guid: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_COMMERCE_TOKEN_GET_MARKET_PRICE` (`0x36ED`, `TokenPackets.cpp:42-45`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommerceTokenGetMarketPrice {
    pub unk_int: u32,
}

impl ClientPacket for CommerceTokenGetMarketPrice {
    const OPCODE: ClientOpcodes = ClientOpcodes::CommerceTokenGetMarketPrice;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            unk_int: pkt.read_uint32()?,
        })
    }
}

/// `SMSG_COMMERCE_TOKEN_GET_MARKET_PRICE_RESPONSE` (`0x27D5`, `TokenPackets.cpp:47-55`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommerceTokenGetMarketPriceResponse {
    pub current_market_price: u64,
    pub unk_int: u32,
    pub result: u32,
    pub auction_duration: u32,
}

impl ServerPacket for CommerceTokenGetMarketPriceResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::CommerceTokenGetMarketPriceResponse;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.current_market_price);
        pkt.write_uint32(self.unk_int);
        pkt.write_uint32(self.result);
        pkt.write_uint32(self.auction_duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_service_and_scene_packets_match_cpp_wire_layout() {
        let mut st = WorldPacket::new_empty();
        st.write_bits(5, 6);
        st.flush_bits();
        st.write_uint32(42);
        st.write_string("Intro");
        st.reset_read();
        let trig = SceneTriggerEvent::read(&mut st).unwrap();
        assert_eq!(trig.scene_instance_id, 42);
        assert_eq!(trig.event, "Intro");

        let guid = ObjectGuid::create_player(1, 99);
        let mut sr = WorldPacket::new_empty();
        sr.write_packed_guid(&guid);
        sr.write_bit(true);
        sr.flush_bits();
        sr.reset_read();
        let summon = SummonResponse::read(&mut sr).unwrap();
        assert_eq!(summon.summoner_guid, guid);
        assert!(summon.accept);

        let mut mtc = WorldPacket::new_empty();
        mtc.write_packed_guid(&guid);
        mtc.write_int32(133);
        mtc.write_packed_guid(&guid);
        mtc.write_float(1.0);
        mtc.write_float(2.0);
        mtc.write_float(3.0);
        mtc.reset_read();
        let col = MissileTrajectoryCollision::read(&mut mtc).unwrap();
        assert_eq!(col.spell_id, 133);
        assert_eq!(col.collision_pos, [1.0, 2.0, 3.0]);

        let mut umt = WorldPacket::new_empty();
        umt.write_packed_guid(&guid);
        umt.write_packed_guid(&guid);
        umt.write_uint16(12);
        umt.write_int32(133);
        umt.write_float(0.5);
        umt.write_float(25.0);
        for v in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0] {
            umt.write_float(v);
        }
        umt.write_bit(false);
        umt.flush_bits();
        umt.reset_read();
        let traj = UpdateMissileTrajectory::read(&mut umt).unwrap();
        assert_eq!(traj.move_msg_id, 12);
        assert!(!traj.has_status);
        assert!(traj.status.is_none());

        let mut umt_with_status = WorldPacket::new_empty();
        umt_with_status.write_packed_guid(&guid);
        umt_with_status.write_packed_guid(&guid);
        umt_with_status.write_uint16(12);
        umt_with_status.write_int32(133);
        umt_with_status.write_float(0.5);
        umt_with_status.write_float(25.0);
        for v in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0] {
            umt_with_status.write_float(v);
        }
        umt_with_status.write_bit(true);
        umt_with_status.flush_bits();
        MovementInfo {
            guid,
            position: wow_core::Position::new(10.0, 20.0, 30.0, 1.5),
            ..Default::default()
        }
        .write(&mut umt_with_status);
        umt_with_status.reset_read();
        let traj2 = UpdateMissileTrajectory::read(&mut umt_with_status).unwrap();
        assert!(traj2.has_status);
        assert_eq!(
            traj2.status.unwrap().position,
            wow_core::Position::new(10.0, 20.0, 30.0, 1.5)
        );

        let sr_bytes = SummonRequest {
            summoner_guid: guid,
            summoner_virtual_realm_address: 1,
            area_id: 12,
            reason: 0,
            skip_starting_area: false,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([sr_bytes[0], sr_bytes[1]]),
            ServerOpcodes::SummonRequest as u16
        );

        let tok_bytes = CommerceTokenGetMarketPriceResponse {
            current_market_price: 300_000_000,
            unk_int: 7,
            result: 0,
            auction_duration: 0,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([tok_bytes[0], tok_bytes[1]]),
            ServerOpcodes::CommerceTokenGetMarketPriceResponse as u16
        );
        let mut tp = WorldPacket::from_bytes(&tok_bytes[2..]);
        assert_eq!(tp.read_uint64().unwrap(), 300_000_000);
        assert_eq!(tp.read_uint32().unwrap(), 7);
        assert_eq!(tp.read_uint32().unwrap(), 0);
        assert_eq!(tp.read_uint32().unwrap(), 0);

        let mi_bytes = MirrorImageCreatureData {
            unit_guid: guid,
            display_id: 1234,
            spell_visual_kit_id: 0,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([mi_bytes[0], mi_bytes[1]]),
            ServerOpcodes::MirrorImageCreatureData as u16
        );
    }
}
