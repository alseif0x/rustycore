// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Thin compatibility entry points for the application-owned instance handlers.

#[cfg(test)]
use wow_core::ObjectGuid;

#[cfg(test)]
#[path = "../../../unit_tests/handlers/instances/tests/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../unit_tests/handlers/instances/mod/f3_shims.rs"]
mod f3_shims;
