// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Core Wasm Module ABI v1 constants, capability validation, and wire decoding (#583 M4).

use wow_module_api::{
    ChatKind, MAX_SYSTEM_MESSAGE_BYTES, XpGainSource, XpPolicyContribution,
    is_valid_system_message_text,
};

/// Supported Core Wasm ABI version (`rustycore_abi_version()`).
pub const CORE_WASM_ABI_VERSION: i32 = 1;

/// Host import module name permitted for Core Wasm guests.
pub const HOST_IMPORT_MODULE: &str = "rustycore";

/// Capability bitmask constants matching `include/rustycore_module_abi.h`.
pub const CAP_XP_POLICY: u32 = 1 << 0;
pub const CAP_PLAYER_LOGIN: u32 = 1 << 1;
pub const CAP_CHAT_DECISION: u32 = 1 << 2;
pub const CAP_XP_EXCLUSIVE: u32 = 1 << 3;
pub const KNOWN_CAPABILITIES_MASK: u32 =
    CAP_XP_POLICY | CAP_PLAYER_LOGIN | CAP_CHAT_DECISION | CAP_XP_EXCLUSIVE;

/// Allowed host import function names under module `"rustycore"`.
pub const ALLOWED_HOST_IMPORTS: &[&str] = &[
    "host_emit_self_message",
    "host_state_get_u64",
    "host_state_set_u64",
];

/// Validated capability set declared by a Core Wasm guest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WasmCapabilities {
    bits: u32,
}

impl WasmCapabilities {
    pub fn from_raw(raw: i32) -> Result<Self, u32> {
        let bits = raw as u32;
        if bits == 0 || (bits & !KNOWN_CAPABILITIES_MASK) != 0 {
            return Err(bits);
        }
        if (bits & CAP_XP_EXCLUSIVE) != 0 && (bits & CAP_XP_POLICY) == 0 {
            return Err(bits);
        }
        Ok(Self { bits })
    }

    #[must_use]
    pub const fn xp_policy(self) -> bool {
        (self.bits & CAP_XP_POLICY) != 0
    }

    #[must_use]
    pub const fn xp_exclusive(self) -> bool {
        (self.bits & CAP_XP_EXCLUSIVE) != 0
    }

    #[must_use]
    pub const fn player_login(self) -> bool {
        (self.bits & CAP_PLAYER_LOGIN) != 0
    }

    #[must_use]
    pub const fn chat_decision(self) -> bool {
        (self.bits & CAP_CHAT_DECISION) != 0
    }

    #[must_use]
    pub const fn bits(self) -> u32 {
        self.bits
    }
}

pub(crate) fn encode_xp_source(source: XpGainSource) -> i32 {
    match source {
        XpGainSource::Kill => 0,
        XpGainSource::Quest => 1,
        XpGainSource::Exploration => 2,
        XpGainSource::Other => 3,
    }
}

pub(crate) fn decode_xp_contribution(encoded: i64) -> Option<XpPolicyContribution> {
    let raw = encoded as u64;
    let kind = (raw >> 32) as u32;
    let value = (raw & 0xFFFF_FFFF) as u32;
    match kind {
        0 => Some(XpPolicyContribution::Pass),
        1 => Some(XpPolicyContribution::MultiplyPercent(value)),
        2 => Some(XpPolicyContribution::FlatBonus(value as i32)),
        3 => Some(XpPolicyContribution::ExclusiveOverride(value)),
        _ => None,
    }
}

pub(crate) fn encode_chat_kind(kind: ChatKind) -> i32 {
    match kind {
        ChatKind::Say => 0,
        ChatKind::Yell => 1,
        ChatKind::Emote => 2,
        ChatKind::Party => 3,
        ChatKind::Raid => 4,
        ChatKind::RaidWarning => 5,
        ChatKind::InstanceChat => 6,
        ChatKind::Whisper => 7,
        _ => 255,
    }
}

/// Validate a guest-emitted self-directed system message against the effective
/// byte limit (`min(max_message_bytes, MAX_SYSTEM_MESSAGE_BYTES)`) and
/// `wow-module-api`'s empty / control-character rules (`'\n'` allowed).
///
/// Returns negative error codes matching the host-call ABI:
/// - `-1`: empty or exceeds the byte limit
/// - `-4`: contains forbidden control characters
pub(crate) fn validate_guest_self_message(text: &str, max_message_bytes: usize) -> Result<(), i32> {
    let effective_max = max_message_bytes.min(MAX_SYSTEM_MESSAGE_BYTES);
    if text.is_empty() || text.len() > effective_max {
        return Err(-1);
    }
    if !is_valid_system_message_text(text) {
        return Err(-4);
    }
    Ok(())
}
