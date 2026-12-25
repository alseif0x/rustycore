//! Game object packets.
//!
//! Separated from world_state.rs under #689.

use super::*;

// ── FishNotHooked (SMSG 0x26cf) ─────────────────────────────────────

/// Opens a gameobject-backed interaction UI.
pub struct GameObjectInteraction {
    pub object_guid: ObjectGuid,
    pub interaction_type: i32,
}

impl ServerPacket for GameObjectInteraction {
    const OPCODE: ServerOpcodes = ServerOpcodes::GameObjectInteraction;

    fn write(&self, pkt: &mut WorldPacket) {
        for byte in self.object_guid.to_raw_bytes() {
            pkt.write_uint8(byte);
        }
        pkt.write_int32(self.interaction_type);
    }
}

// ── GameObjectCustomAnim (SMSG 0x25c4) ───────────────────────────────

/// Broadcasts a custom animation for a gameobject (`GameObjectPackets.cpp:63-71`).
///
/// Parity contract (Wave P2.218): C++ `_worldPacket << ObjectGUID` writes a 3.4.3
/// packed 128-bit GUID (`ObjectGuid.cpp:758`), followed by `uint32 CustomAnim`,
/// `1` bit `PlayAsDespawn`, and `FlushBits()`.
pub struct GameObjectCustomAnim {
    pub object_guid: ObjectGuid,
    pub custom_anim: u32,
    pub play_as_despawn: bool,
}

impl ServerPacket for GameObjectCustomAnim {
    const OPCODE: ServerOpcodes = ServerOpcodes::GameObjectCustomAnim;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.object_guid);
        pkt.write_uint32(self.custom_anim);
        pkt.write_bit(self.play_as_despawn);
        pkt.flush_bits();
    }
}

// ── GameObjectDespawn (SMSG 0x25c5) ─────────────────────────────────

/// Notifies the client that a gameobject despawned.
pub struct GameObjectDespawn {
    pub object_guid: ObjectGuid,
}

impl ServerPacket for GameObjectDespawn {
    const OPCODE: ServerOpcodes = ServerOpcodes::GameObjectDespawn;

    fn write(&self, pkt: &mut WorldPacket) {
        for byte in self.object_guid.to_raw_bytes() {
            pkt.write_uint8(byte);
        }
    }
}

// ── CapturePointRemoved (SMSG 0xbadd/UNKNOWN placeholder) ────────────

/// C++ `WorldPackets::Battleground::CapturePointRemoved`.
///
/// The legacy C++ opcode table still marks this battleground packet as
/// `0xBADD`; the archived TrinityCore source marks it as `UNKNOWN_OPCODE` too.
/// Rust cannot model two `ServerOpcodes` enum variants with the same numeric
/// placeholder, so this serializer intentionally shares the current
/// `UpdateCapturePoint` placeholder while preserving the distinct packet type
/// and payload shape.
pub struct CapturePointRemoved {
    pub capture_point_guid: ObjectGuid,
}

impl ServerPacket for CapturePointRemoved {
    const OPCODE: ServerOpcodes = ServerOpcodes::UpdateCapturePoint;

    fn write(&self, pkt: &mut WorldPacket) {
        for byte in self.capture_point_guid.to_raw_bytes() {
            pkt.write_uint8(byte);
        }
    }
}

// ── GameObjectSetStateLocal (SMSG 0x2806) ───────────────────────────

/// Sets a gameobject state only for the receiving client.
pub struct GameObjectSetStateLocal {
    pub object_guid: ObjectGuid,
    pub state: u8,
}

impl ServerPacket for GameObjectSetStateLocal {
    const OPCODE: ServerOpcodes = ServerOpcodes::GameObjectSetStateLocal;

    fn write(&self, pkt: &mut WorldPacket) {
        for byte in self.object_guid.to_raw_bytes() {
            pkt.write_uint8(byte);
        }
        pkt.write_uint8(self.state);
    }
}

// ── AnimKit control packets ────────────────────────────────────────

/// C++ `WorldPackets::Battleground::UpdateCapturePoint`.
pub struct UpdateCapturePoint {
    pub guid: ObjectGuid,
    pub position: Position,
    pub state: u8,
    pub capture_time_ms: u32,
    pub capture_total_duration_ms: u32,
}

impl ServerPacket for UpdateCapturePoint {
    const OPCODE: ServerOpcodes = ServerOpcodes::UpdateCapturePoint;

    fn write(&self, pkt: &mut WorldPacket) {
        for byte in self.guid.to_raw_bytes() {
            pkt.write_uint8(byte);
        }
        pkt.write_float(self.position.x);
        pkt.write_float(self.position.y);
        pkt.write_uint8(self.state);

        if matches!(self.state, 2 | 3) {
            pkt.write_uint32(self.capture_time_ms);
            pkt.write_uint32(self.capture_total_duration_ms);
        }
    }
}

// ── DestructibleBuildingDamage (SMSG 0x26f9) ────────────────────────

/// C++ `WorldPackets::GameObject::DestructibleBuildingDamage`
/// (`GameObjectPackets.h:82-94`, `GameObjectPackets.cpp:52-61`).
///
/// Exact 3.4.3 wire field order: `Target`, `Owner`, `Caster` (packed GUIDs),
/// `int32 Damage`, `int32 SpellID`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DestructibleBuildingDamage {
    pub target: ObjectGuid,
    pub owner: ObjectGuid,
    pub caster: ObjectGuid,
    pub damage: i32,
    pub spell_id: i32,
}

impl ServerPacket for DestructibleBuildingDamage {
    const OPCODE: ServerOpcodes = ServerOpcodes::DestructibleBuildingDamage;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.target);
        pkt.write_packed_guid(&self.owner);
        pkt.write_packed_guid(&self.caster);
        pkt.write_int32(self.damage);
        pkt.write_int32(self.spell_id);
    }
}

#[cfg(test)]
mod destructible_building_damage_tests {
    use super::*;

    #[test]
    fn destructible_building_damage_matches_cpp_343_wire_order_and_opcode() {
        let target = ObjectGuid::create_gameobject_like_cpp(1, 607, 190_722, 42);
        let owner = ObjectGuid::create_player(1, 1001);
        let caster = ObjectGuid::create_creature_like_cpp(1, 607, 28_781, 77);
        let pkt = DestructibleBuildingDamage {
            target,
            owner,
            caster,
            damage: 4_500,
            spell_id: 50_639,
        };
        let bytes = pkt.to_bytes();
        let opcode = u16::from_le_bytes([bytes[0], bytes[1]]);
        assert_eq!(opcode, ServerOpcodes::DestructibleBuildingDamage as u16);
        assert_eq!(opcode, 0x26f9);

        let mut reader = WorldPacket::from_bytes(&bytes);
        assert_eq!(reader.read_uint16().unwrap(), 0x26f9);
        assert_eq!(reader.read_packed_guid().unwrap(), target);
        assert_eq!(reader.read_packed_guid().unwrap(), owner);
        assert_eq!(reader.read_packed_guid().unwrap(), caster);
        assert_eq!(reader.read_int32().unwrap(), 4_500);
        assert_eq!(reader.read_int32().unwrap(), 50_639);
        assert_eq!(reader.remaining(), 0);
    }
}
