//! World state packets.
//!
//! Separated from world_state.rs under #689.

use super::*;

/// C++ `WorldPackets::WorldState::UpdateWorldState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateWorldState {
    pub variable_id: u32,
    pub value: i32,
    pub hidden: bool,
}

impl UpdateWorldState {
    pub fn new(variable_id: u32, value: i32) -> Self {
        Self {
            variable_id,
            value,
            hidden: false,
        }
    }
}

impl ServerPacket for UpdateWorldState {
    const OPCODE: ServerOpcodes = ServerOpcodes::UpdateWorldState;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.variable_id);
        pkt.write_int32(self.value);
        pkt.write_bit(self.hidden);
        pkt.flush_bits();
    }
}

// ── PageText (SMSG 0x2719) ───────────────────────────────────────────

/// Time zone info sent to the client.
pub struct SetTimeZoneInformation {
    pub server_timezone: String,
    pub game_timezone: String,
    pub server_regional_timezone: String,
}

impl SetTimeZoneInformation {
    pub fn utc() -> Self {
        Self {
            server_timezone: "Etc/UTC".into(),
            game_timezone: "Etc/UTC".into(),
            server_regional_timezone: "Etc/UTC".into(),
        }
    }
}

impl ServerPacket for SetTimeZoneInformation {
    const OPCODE: ServerOpcodes = ServerOpcodes::SetTimeZoneInformation;

    fn write(&self, pkt: &mut WorldPacket) {
        // 7-bit length-prefixed strings
        pkt.write_bits(self.server_timezone.len() as u32, 7);
        pkt.write_bits(self.game_timezone.len() as u32, 7);
        pkt.write_bits(self.server_regional_timezone.len() as u32, 7);
        pkt.flush_bits();

        pkt.write_string(&self.server_timezone);
        pkt.write_string(&self.game_timezone);
        pkt.write_string(&self.server_regional_timezone);
    }
}

// ── LoginSetTimeSpeed (SMSG 0x270d) ─────────────────────────────────

/// World state variables for the current zone. Sent after UpdateObject.
/// C++ `WorldPackets::WorldState::InitWorldStates`.
pub struct InitWorldStates {
    pub map_id: i32,
    pub area_id: i32,
    pub subarea_id: i32,
    pub world_states: Vec<(i32, i32)>,
}

impl InitWorldStates {
    pub fn new(map_id: i32, zone_id: i32) -> Self {
        Self {
            map_id,
            area_id: zone_id,
            subarea_id: 0,
            world_states: Vec::new(),
        }
    }

    pub fn with_world_states(
        map_id: i32,
        zone_id: i32,
        area_id: i32,
        world_states: Vec<(i32, i32)>,
    ) -> Self {
        Self {
            map_id,
            area_id: zone_id,
            subarea_id: area_id,
            world_states,
        }
    }
}

impl ServerPacket for InitWorldStates {
    const OPCODE: ServerOpcodes = ServerOpcodes::InitWorldStates;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.map_id);
        pkt.write_int32(self.area_id);
        pkt.write_int32(self.subarea_id);
        pkt.write_uint32(self.world_states.len() as u32);
        for (variable_id, value) in &self.world_states {
            pkt.write_int32(*variable_id);
            pkt.write_int32(*value);
        }
    }
}

// ── Weather (SMSG 0x26A6) ────────────────────────────────────────────

/// C++ `WeatherState` (`Weather.h:45-62`).
pub const WEATHER_STATE_FINE: u32 = 0;
pub const WEATHER_STATE_FOG: u32 = 1;
pub const WEATHER_STATE_DRIZZLE: u32 = 2;
pub const WEATHER_STATE_LIGHT_RAIN: u32 = 3;
pub const WEATHER_STATE_MEDIUM_RAIN: u32 = 4;
pub const WEATHER_STATE_HEAVY_RAIN: u32 = 5;
pub const WEATHER_STATE_LIGHT_SNOW: u32 = 6;
pub const WEATHER_STATE_MEDIUM_SNOW: u32 = 7;
pub const WEATHER_STATE_HEAVY_SNOW: u32 = 8;
pub const WEATHER_STATE_LIGHT_SANDSTORM: u32 = 22;
pub const WEATHER_STATE_MEDIUM_SANDSTORM: u32 = 41;
pub const WEATHER_STATE_HEAVY_SANDSTORM: u32 = 42;
pub const WEATHER_STATE_THUNDERS: u32 = 86;
pub const WEATHER_STATE_BLACKRAIN: u32 = 90;
pub const WEATHER_STATE_BLACKSNOW: u32 = 106;

/// C++ `WorldPackets::Misc::Weather` (`MiscPackets.cpp:307-315`, `SMSG_WEATHER = 0x26A6`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weather {
    pub weather_id: u32,
    pub intensity: f32,
    pub abrupt: bool,
}

impl Weather {
    pub const fn new(weather_id: u32, intensity: f32, abrupt: bool) -> Self {
        Self {
            weather_id,
            intensity,
            abrupt,
        }
    }

    pub const fn fine() -> Self {
        Self {
            weather_id: WEATHER_STATE_FINE,
            intensity: 0.0,
            abrupt: false,
        }
    }
}

impl ServerPacket for Weather {
    const OPCODE: ServerOpcodes = ServerOpcodes::Weather;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.weather_id);
        pkt.write_float(self.intensity);
        pkt.write_bit(self.abrupt);
        pkt.flush_bits();
    }
}

#[cfg(test)]
mod weather_tests {
    use super::*;

    #[test]
    fn weather_packet_matches_cpp_343_wire_layout() {
        let bytes = Weather::new(WEATHER_STATE_HEAVY_RAIN, 0.75, true).to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::Weather as u16
        );
        // 2 (opcode) + 4 (weather_id) + 4 (intensity) + 1 (abrupt bit flushed) = 11
        assert_eq!(bytes.len(), 11);
        assert_eq!(&bytes[2..6], &WEATHER_STATE_HEAVY_RAIN.to_le_bytes());
        assert_eq!(&bytes[6..10], &0.75_f32.to_le_bytes());
        assert_eq!(bytes[10], 0x80);

        let fine = Weather::fine().to_bytes();
        assert_eq!(fine.len(), 11);
        assert_eq!(&fine[2..6], &WEATHER_STATE_FINE.to_le_bytes());
        assert_eq!(&fine[6..10], &0.0_f32.to_le_bytes());
        assert_eq!(fine[10], 0x00);
    }
}

// ── UpdateTalentData (SMSG 0x25d7) ──────────────────────────────────

/// Hearthstone bind point. Sent during login.
pub struct BindPointUpdate {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub map_id: u32,
    pub area_id: u32,
}

impl ServerPacket for BindPointUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::BindPointUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_float(self.x);
        pkt.write_float(self.y);
        pkt.write_float(self.z);
        pkt.write_uint32(self.map_id);
        pkt.write_uint32(self.area_id);
    }
}

// ── PlayerBound (SMSG 0x2ff8) ───────────────────────────────────────

/// World server info sent during login and non-seamless far teleport.
/// C++ `WorldPackets::Misc::WorldServerInfo` (`MiscPackets.cpp:205-226`).
pub struct WorldServerInfo {
    pub difficulty_id: i32,
    pub instance_group_size: Option<u32>,
}

impl WorldServerInfo {
    pub fn default_open_world() -> Self {
        Self {
            difficulty_id: 0,
            instance_group_size: None,
        }
    }

    pub fn for_map_difficulty_like_cpp(
        difficulty_id: u8,
        instance_group_size: Option<u32>,
    ) -> Self {
        Self {
            difficulty_id: i32::from(difficulty_id),
            instance_group_size,
        }
    }
}

impl ServerPacket for WorldServerInfo {
    const OPCODE: ServerOpcodes = ServerOpcodes::WorldServerInfo;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.difficulty_id);
        pkt.write_bit(false); // IsTournamentRealm
        pkt.write_bit(false); // XRealmPvpAlert
        pkt.write_bit(false); // RestrictedAccountMaxLevel.HasValue
        pkt.write_bit(false); // RestrictedAccountMaxMoney.HasValue
        pkt.write_bit(self.instance_group_size.is_some()); // InstanceGroupSize.HasValue
        pkt.flush_bits();
        if let Some(instance_group_size) = self.instance_group_size {
            pkt.write_uint32(instance_group_size);
        }
    }
}

// ── InitialSetup (SMSG 0x2580) ─────────────────────────────────────

// ── AllAchievementData (SMSG 0x2570) & AllAccountCriteria (SMSG 0x2571) ─
// Implemented in `achievement.rs`.

// ── DbQueryBulk (CMSG 0x35e5) ─────────────────────────────────────

/// Sent after SuspendTokenResponse, before the client's WorldPortResponse.
/// C++ MovementPackets.cpp:696, Opcodes.cpp:1811: NewWorld on the realm connection.
pub struct NewWorld {
    pub map_id: u32,
    pub pos: wow_core::Position,
    /// C++ Player.h: 16 = Normal teleport, 21 = Seamless.
    pub reason: u32,
}

impl ServerPacket for NewWorld {
    const OPCODE: ServerOpcodes = ServerOpcodes::NewWorld;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.map_id);
        // TeleportLocation: Pos (XYZO) + two unused int32 fields (-1, -1)
        pkt.write_float(self.pos.x);
        pkt.write_float(self.pos.y);
        pkt.write_float(self.pos.z);
        pkt.write_float(self.pos.orientation);
        pkt.write_int32(-1); // Unused901_1
        pkt.write_int32(-1); // Unused901_2
        pkt.write_uint32(self.reason);
        // MovementOffset (all zeros)
        pkt.write_float(0.0);
        pkt.write_float(0.0);
        pkt.write_float(0.0);
    }
}
