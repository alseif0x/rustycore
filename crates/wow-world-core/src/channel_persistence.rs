// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Process-wide `ChannelPersistencePortLikeCpp` hook used by GM `.channel set ownership`
//! (`cs_message.cpp:64-124`) without adding `WorldSession` or `SessionResources` fields
//! (Wave P2.227 / `#48`).

use std::sync::{Arc, OnceLock, RwLock};

use wow_persistence::ChannelPersistencePortLikeCpp;

fn global_channel_persistence_port_slot(
) -> &'static RwLock<Option<Arc<dyn ChannelPersistencePortLikeCpp>>> {
    static PORT: OnceLock<RwLock<Option<Arc<dyn ChannelPersistencePortLikeCpp>>>> = OnceLock::new();
    PORT.get_or_init(|| RwLock::new(None))
}

/// Install or clear the process-wide `ChannelPersistencePortLikeCpp`.
pub fn install_global_channel_persistence_port_like_cpp(
    port: Option<Arc<dyn ChannelPersistencePortLikeCpp>>,
) {
    if let Ok(mut guard) = global_channel_persistence_port_slot().write() {
        *guard = port;
    }
}

/// Read the process-wide `ChannelPersistencePortLikeCpp`, if installed.
#[must_use]
pub fn global_channel_persistence_port_like_cpp() -> Option<Arc<dyn ChannelPersistencePortLikeCpp>> {
    global_channel_persistence_port_slot()
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}
