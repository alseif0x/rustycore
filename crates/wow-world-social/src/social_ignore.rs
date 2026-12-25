// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical account-level social ignore hydration & mutation synchronization
//! (`PlayerSocial::_ignoredAccounts`, `SocialMgr.cpp:36-195, 320-338`, Wave P2.223 / `#48`).

use tracing::warn;
use wow_core::ObjectGuid;
use wow_persistence::{
    SocialContactListLoadOutcomeLikeCpp, SocialContactLoadRowLikeCpp, SocialPersistencePortLikeCpp,
};
use wow_world_core::session::SessionCore;

use crate::friend_broadcast::wow_account_guid_like_cpp;

/// C++ `SOCIAL_FLAG_IGNORED` (`SocialMgr.h:29`).
pub const SOCIAL_FLAG_IGNORED_LIKE_CPP: u32 = 0x02;

/// Hydrate canonical `Player`'s `social_ignored_entries_like_cpp` & `_ignoredAccounts`
/// from `character_social` during login (`SocialMgr::LoadFromDB`, `SocialMgr.cpp:320-338`).
///
/// Lock discipline: executes the async DB read strictly outside any map lock, then applies
/// the loaded set under a single short canonical player mutation.
pub async fn hydrate_player_social_ignores_on_login_like_cpp(
    core: &SessionCore,
    port: &dyn SocialPersistencePortLikeCpp,
    player_guid: ObjectGuid,
) -> usize {
    if player_guid.is_empty() {
        return 0;
    }
    let rows = match port
        .load_contacts_like_cpp(player_guid.counter(), SOCIAL_FLAG_IGNORED_LIKE_CPP)
        .await
    {
        SocialContactListLoadOutcomeLikeCpp::Loaded(rows) => rows,
        SocialContactListLoadOutcomeLikeCpp::Failed { reason } => {
            warn!(
                player = ?player_guid,
                error = %reason,
                "Failed to hydrate PlayerSocial::_ignoredAccounts on login"
            );
            return 0;
        }
    };
    sync_player_social_ignores_from_contact_rows_like_cpp(core, player_guid, &rows)
}

/// Synchronize canonical `Player`'s ignore state from a loaded `character_social` row set
/// containing `SOCIAL_FLAG_IGNORED` rows.
pub fn sync_player_social_ignores_from_contact_rows_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
    rows: &[SocialContactLoadRowLikeCpp],
) -> usize {
    let entries: Vec<(ObjectGuid, ObjectGuid)> = rows
        .iter()
        .filter(|row| (row.type_flags & SOCIAL_FLAG_IGNORED_LIKE_CPP) != 0)
        .map(|row| {
            (
                ObjectGuid::create_player(0, row.friend_guid),
                wow_account_guid_like_cpp(row.account_id),
            )
        })
        .collect();
    let count = entries.len();
    let _ = core.mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
        player
            .gameplay_state_mut()
            .replace_social_ignores_like_cpp(entries);
    });
    count
}

/// Update canonical `Player`'s in-memory ignore set after `CMSG_ADD_IGNORE` succeeds.
pub fn sync_player_add_ignore_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
    ignore_guid: ObjectGuid,
    ignore_account_guid: ObjectGuid,
) {
    let _ = core.mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
        player
            .gameplay_state_mut()
            .add_social_ignore_like_cpp(ignore_guid, ignore_account_guid);
    });
}

/// Update canonical `Player`'s in-memory ignore set after `CMSG_DEL_IGNORE` succeeds,
/// recomputing `_ignoredAccounts` across remaining ignored characters.
pub fn sync_player_remove_ignore_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
    ignore_guid: ObjectGuid,
) {
    let _ = core.mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
        player
            .gameplay_state_mut()
            .remove_social_ignore_like_cpp(ignore_guid);
    });
}

/// Query canonical `Player::has_ignore_like_cpp(ignore_guid, ignore_account_guid)` on `player_guid`.
#[must_use]
pub fn canonical_player_has_ignore_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
    ignore_guid: ObjectGuid,
    ignore_account_guid: ObjectGuid,
) -> bool {
    wow_world_core::account_mute_registry::canonical_player_ignores_across_maps_like_cpp(
        core,
        player_guid,
        ignore_guid,
        ignore_account_guid,
    )
}
