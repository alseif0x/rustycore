// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Lock-free process-wide account mute registry (`account.mutetime`) and cross-map
//! canonical `PlayerSocial::HasIgnore` lookup helpers (Wave P2.223 / `#48`).
//!
//! Consulting this lock-free `DashMap<u32, i64>` from `SessionCore::can_speak_like_cpp`
//! lets GM `.mute`/`.unmute` and login `mutetime` activation take immediate effect
//! across online sessions without adding any `SessionCommand` variants or `SessionCore`
//! inherent methods.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};

use dashmap::DashMap;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_persistence::AccountModerationPersistencePortLikeCpp;

use crate::session::state::SessionCore;

fn global_account_moderation_port_slot(
) -> &'static RwLock<Option<Arc<dyn AccountModerationPersistencePortLikeCpp>>> {
    static PORT: OnceLock<RwLock<Option<Arc<dyn AccountModerationPersistencePortLikeCpp>>>> =
        OnceLock::new();
    PORT.get_or_init(|| RwLock::new(None))
}

/// Install or clear the process-wide `AccountModerationPersistencePortLikeCpp` used by
/// GM `.mute`/`.unmute`/`.ban`/`.unban` without adding `WorldSession` or `SessionResources` fields.
pub fn install_global_account_moderation_port_like_cpp(
    port: Option<Arc<dyn AccountModerationPersistencePortLikeCpp>>,
) {
    if let Ok(mut guard) = global_account_moderation_port_slot().write() {
        *guard = port;
    }
}

/// Read the process-wide `AccountModerationPersistencePortLikeCpp`, if installed.
#[must_use]
pub fn global_account_moderation_port_like_cpp(
) -> Option<Arc<dyn AccountModerationPersistencePortLikeCpp>> {
    global_account_moderation_port_slot()
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

fn live_account_mutes() -> &'static DashMap<u32, i64> {
    static MAP: OnceLock<DashMap<u32, i64>> = OnceLock::new();
    MAP.get_or_init(DashMap::new)
}

/// Set or clear (`0`) the live Unix mute expiration timestamp for `account_id`.
pub fn set_live_account_mute_time_like_cpp(account_id: u32, mute_until_unix: i64) {
    if account_id == 0 {
        return;
    }
    live_account_mutes().insert(account_id, mute_until_unix.max(0));
}

/// Read the live mute override for `account_id`, if registered.
#[must_use]
pub fn live_account_mute_time_like_cpp(account_id: u32) -> Option<i64> {
    if account_id == 0 {
        return None;
    }
    live_account_mutes().get(&account_id).map(|v| *v)
}

/// Remove a live mute override entry (primarily for isolated test teardown).
pub fn clear_live_account_mute_entry_like_cpp(account_id: u32) {
    live_account_mutes().remove(&account_id);
}

/// Extend an existing live mute entry when chat flood protection bumps mute time.
pub fn extend_live_account_mute_if_present_like_cpp(account_id: u32, mute_until_unix: i64) {
    if account_id == 0 {
        return;
    }
    if let Some(mut entry) = live_account_mutes().get_mut(&account_id)
        && *entry < mute_until_unix
    {
        *entry = mute_until_unix;
    }
}

/// Effective account mute expiration Unix timestamp for a `SessionCore`: live
/// `AccountMuteRegistry` override when registered, falling back to session-local state.
#[must_use]
pub fn effective_mute_time_from_core_like_cpp(core: &SessionCore) -> i64 {
    live_account_mute_time_like_cpp(core.account_id).unwrap_or(core.account_state.mute_time_like_cpp)
}

/// Apply a chat flood-throttle mute expiration, updating both session-local state and any
/// registered live `AccountMuteRegistry` entry.
pub fn apply_flood_mute_time_from_core_like_cpp(core: &mut SessionCore, new_mute: i64) {
    if core.account_state.mute_time_like_cpp < new_mute {
        core.account_state.mute_time_like_cpp = new_mute;
    }
    extend_live_account_mute_if_present_like_cpp(core.account_id, new_mute);
}

/// Build C++ `ObjectGuid::Create<HighGuid::WowAccount>(account_id)`.
#[must_use]
pub fn wow_account_guid_from_id_like_cpp(account_id: u32) -> ObjectGuid {
    if account_id == 0 {
        ObjectGuid::EMPTY
    } else {
        ObjectGuid::create_global(HighGuid::WowAccount, 0, i64::from(account_id))
    }
}

/// Return C++ `ObjectGuid::Create<HighGuid::WowAccount>(GetAccountId())` for a `SessionCore`.
#[must_use]
pub fn account_guid_from_core_like_cpp(core: &SessionCore) -> ObjectGuid {
    wow_account_guid_from_id_like_cpp(core.account_id)
}

/// Owned snapshot of one canonical `Player`'s ignore lists (`_playerSocialMap` + `_ignoredAccounts`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CanonicalPlayerIgnoreSnapshotLikeCpp {
    pub ignored_guids: HashSet<ObjectGuid>,
    pub ignored_accounts: HashSet<ObjectGuid>,
}

impl CanonicalPlayerIgnoreSnapshotLikeCpp {
    #[must_use]
    pub fn has_ignore_like_cpp(
        &self,
        sender_guid: ObjectGuid,
        sender_account_guid: ObjectGuid,
    ) -> bool {
        (!sender_guid.is_empty() && self.ignored_guids.contains(&sender_guid))
            || (!sender_account_guid.is_empty()
                && self.ignored_accounts.contains(&sender_account_guid))
    }
}

/// Cross-map canonical `viewer->GetSocial()->HasIgnore(sender_guid, sender_account_guid)`
/// (`SocialMgr.cpp:189-192`). Holds the map-manager mutex briefly without touching `PlayerRegistry`.
#[must_use]
pub fn canonical_player_ignores_across_maps_like_cpp(
    core: &SessionCore,
    viewer_guid: ObjectGuid,
    sender_guid: ObjectGuid,
    sender_account_guid: ObjectGuid,
) -> bool {
    if viewer_guid.is_empty() || (sender_guid.is_empty() && sender_account_guid.is_empty()) {
        return false;
    }
    let Some(manager) = core.canonical_map_manager.as_ref() else {
        return false;
    };
    let Ok(manager) = manager.lock() else {
        return false;
    };
    let mut ignores = false;
    manager.do_for_all_maps(|managed| {
        if !ignores
            && let Some(player) = managed.map().get_typed_player(viewer_guid)
        {
            ignores = player
                .gameplay_state()
                .has_ignore_like_cpp(sender_guid, sender_account_guid);
        }
    });
    ignores
}

/// Filter `recipients` across all canonical maps in one short lock acquisition, dropping any
/// online recipient whose canonical `Player` ignores `(sender_guid, sender_account_guid)`.
#[must_use]
pub fn filter_non_ignoring_recipients_across_maps_like_cpp(
    core: &SessionCore,
    recipients: Vec<ObjectGuid>,
    sender_guid: ObjectGuid,
    sender_account_guid: ObjectGuid,
) -> Vec<ObjectGuid> {
    if recipients.is_empty() || (sender_guid.is_empty() && sender_account_guid.is_empty()) {
        return recipients;
    }
    let Some(manager) = core.canonical_map_manager.as_ref() else {
        return recipients;
    };
    let Ok(manager) = manager.lock() else {
        return recipients;
    };
    let mut ignoring = HashSet::new();
    let target_set: HashSet<ObjectGuid> = recipients.iter().copied().collect();
    manager.do_for_all_maps(|managed| {
        for &guid in &target_set {
            if !ignoring.contains(&guid)
                && let Some(player) = managed.map().get_typed_player(guid)
                && player
                    .gameplay_state()
                    .has_ignore_like_cpp(sender_guid, sender_account_guid)
            {
                ignoring.insert(guid);
            }
        }
    });
    recipients
        .into_iter()
        .filter(|guid| !ignoring.contains(guid))
        .collect()
}

/// Snapshot canonical ignore sets for every requested `guid` found across all maps.
#[must_use]
pub fn canonical_player_ignore_snapshots_across_maps_like_cpp(
    core: &SessionCore,
    guids: &[ObjectGuid],
) -> HashMap<ObjectGuid, CanonicalPlayerIgnoreSnapshotLikeCpp> {
    let mut out = HashMap::new();
    if guids.is_empty() {
        return out;
    }
    let Some(manager) = core.canonical_map_manager.as_ref() else {
        return out;
    };
    let Ok(manager) = manager.lock() else {
        return out;
    };
    let target_set: HashSet<ObjectGuid> = guids.iter().copied().collect();
    manager.do_for_all_maps(|managed| {
        for &guid in &target_set {
            if !out.contains_key(&guid)
                && let Some(player) = managed.map().get_typed_player(guid)
            {
                let gs = player.gameplay_state();
                let mut ignored_guids: HashSet<ObjectGuid> = gs
                    .social_ignored_entries_like_cpp
                    .keys()
                    .copied()
                    .collect();
                ignored_guids.extend(gs.social.ignore_guids.iter().copied());
                let ignored_accounts: HashSet<ObjectGuid> = gs
                    .social_ignored_accounts_like_cpp
                    .iter()
                    .copied()
                    .collect();
                out.insert(
                    guid,
                    CanonicalPlayerIgnoreSnapshotLikeCpp {
                        ignored_guids,
                        ignored_accounts,
                    },
                );
            }
        }
    });
    out
}
