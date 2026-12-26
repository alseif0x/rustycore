// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Non-spell Zone World Scripts ported from TrinityCore 3.4.3
//! `src/server/scripts/{EasternKingdoms,Kalimdor,Outland,Northrend}/zone_*.cpp`.
//!
//! - Wave `P2.254`: EK-Core (`24`), Kalimdor (`23`), Outland (`31`) = `78` scripts.
//! - Wave `P2.255`: Silverpine Forest (`36`), Northrend (`45`, excl. `7` Wintergrasp
//!   in `wow-world-instances::wintergrasp_scripts`) = `81` scripts.

mod ek_core_1;
mod ek_core_2;
mod ek_core_3;
mod kalimdor_1;
mod kalimdor_2;
mod kalimdor_3;
mod kalimdor_4;
mod kalimdor_5;
mod northrend_a1;
mod northrend_a2;
mod northrend_a3;
mod northrend_a4;
mod northrend_a5;
mod northrend_a6;
mod northrend_b1;
mod northrend_b2;
mod northrend_b3;
mod northrend_b4;
mod outland_a1;
mod outland_a2;
mod outland_a3;
mod outland_b1;
mod outland_b2;
mod outland_b3;
mod silverpine_a1;
mod silverpine_a2;
mod silverpine_a3;
mod silverpine_a4;
mod silverpine_b1;
mod silverpine_b2;
mod silverpine_b3;
mod silverpine_b4;

use crate::world_scripts::registry::WorldScriptRegistryLikeCpp;

#[cfg(test)]
pub(crate) use ek_core_1::{SCRIPT_NAMES_EK_CORE, register_ek_core};
#[cfg(test)]
pub(crate) use kalimdor_1::{SCRIPT_NAMES_KALIMDOR, register_kalimdor};
#[cfg(test)]
pub(crate) use northrend_a1::{SCRIPT_NAMES_NORTHREND_A, register_northrend_a};
#[cfg(test)]
pub(crate) use northrend_b1::{SCRIPT_NAMES_NORTHREND_B, register_northrend_b};
#[cfg(test)]
pub(crate) use outland_a1::{SCRIPT_NAMES_OUTLAND_A, register_outland_a};
#[cfg(test)]
pub(crate) use outland_b1::{SCRIPT_NAMES_OUTLAND_B, register_outland_b};
#[cfg(test)]
pub(crate) use silverpine_a1::{SCRIPT_NAMES_SILVERPINE_A, register_silverpine_a};
#[cfg(test)]
pub(crate) use silverpine_b1::{SCRIPT_NAMES_SILVERPINE_B, register_silverpine_b};

/// Register all `159` Zone World Scripts into `reg`.
pub(crate) fn register(reg: &mut WorldScriptRegistryLikeCpp) {
    ek_core_1::register_ek_core(reg);
    kalimdor_1::register_kalimdor(reg);
    outland_a1::register_outland_a(reg);
    outland_b1::register_outland_b(reg);
    silverpine_a1::register_silverpine_a(reg);
    silverpine_b1::register_silverpine_b(reg);
    northrend_a1::register_northrend_a(reg);
    northrend_b1::register_northrend_b(reg);
}

#[cfg(test)]
#[path = "../../../unit_tests/zones_ek_core_tests.rs"]
mod zones_ek_core_tests;

#[cfg(test)]
#[path = "../../../unit_tests/zones_kalimdor_tests.rs"]
mod zones_kalimdor_tests;

#[cfg(test)]
#[path = "../../../unit_tests/zones_outland_a_tests.rs"]
mod zones_outland_a_tests;

#[cfg(test)]
#[path = "../../../unit_tests/zones_outland_b_tests.rs"]
mod zones_outland_b_tests;

#[cfg(test)]
#[path = "../../../unit_tests/zones_silverpine_a_tests.rs"]
mod zones_silverpine_a_tests;

#[cfg(test)]
#[path = "../../../unit_tests/zones_silverpine_b_tests.rs"]
mod zones_silverpine_b_tests;

#[cfg(test)]
#[path = "../../../unit_tests/zones_northrend_a_tests.rs"]
mod zones_northrend_a_tests;

#[cfg(test)]
#[path = "../../../unit_tests/zones_northrend_b_tests.rs"]
mod zones_northrend_b_tests;
