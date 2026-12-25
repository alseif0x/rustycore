// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free persistence capability for WotLK 3.4.3 `ChannelMgr` custom channels
//! (`characters.channels`, `ChannelMgr.cpp:40-158`, `Channel.cpp:122-155`, Wave P2.227 / `#48`).

use crate::PersistenceFutureLikeCpp;

/// Durable custom-channel row loaded from or upserted into `characters.channels`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomChannelPersistRowLikeCpp {
    pub name: String,
    /// C++ `Team` ID (`ALLIANCE = 469`, `HORDE = 67`).
    pub team: u32,
    pub announce: bool,
    pub ownership: bool,
    pub password: String,
    /// Space-delimited hex `ObjectGuid` list (`Channel.cpp:127-129`).
    pub banned_list: String,
}

/// Primary key identifying one persisted custom channel row (`name`, `team`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelUsagePersistKeyLikeCpp {
    pub name: String,
    /// C++ `Team` ID (`ALLIANCE = 469`, `HORDE = 67`).
    pub team: u32,
}

/// Durable commit classification for channel mutations (COMMIT-fence safe).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelPersistenceOutcomeLikeCpp {
    Committed,
    PreCommitFailure(String),
    UnknownCommit(String),
}

/// SQLx-free port implemented by `wow-database::MariaDbChannelPersistenceAdapterLikeCpp`.
pub trait ChannelPersistencePortLikeCpp: Send + Sync {
    /// Delete expired owned custom channels (`CHAR_DEL_OLD_CHANNELS`, `ChannelMgr.cpp:52-57`).
    fn purge_old_channels_like_cpp(
        &self,
        max_age_secs: u32,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp>;

    /// Load all persisted custom channels on startup (`ChannelMgr.cpp:59`).
    fn load_custom_channels_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CustomChannelPersistRowLikeCpp>, String>>;

    /// Delete invalid rows discovered during startup hydration (`CHAR_DEL_CHANNEL`, `ChannelMgr.cpp:103-109`).
    fn delete_channels_like_cpp(
        &self,
        keys: Vec<ChannelUsagePersistKeyLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp>;

    /// Atomically persist dirty custom channels (`CHAR_UPD_CHANNEL`) and active channel
    /// usage timestamps (`CHAR_UPD_CHANNEL_USAGE`) (`ChannelMgr::SaveToDB`, `Channel.cpp:122-155`).
    fn save_channel_batch_like_cpp(
        &self,
        upserts: Vec<CustomChannelPersistRowLikeCpp>,
        usage_updates: Vec<ChannelUsagePersistKeyLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp>;

    /// Persist GM `.channel set ownership <channel> <on|off>` (`CHAR_UPD_CHANNEL_OWNERSHIP`,
    /// `cs_message.cpp:105-120`).
    fn update_channel_ownership_like_cpp(
        &self,
        channel_name: String,
        ownership: bool,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp>;
}
