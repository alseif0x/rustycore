// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Void storage adapter: private Session responsibility.
//! Relocated under #1233; canonical state, phase order and public paths are unchanged.
//! The void-storage reads and writes the handlers used moved to
//! `wow_world_application::void_storage_session` with them (#1363 slice 4c).
//! The vault clear, whose last production caller (the login void-storage
//! load) moved to `wow-world-character`, is a test shim since slice 12b4.
