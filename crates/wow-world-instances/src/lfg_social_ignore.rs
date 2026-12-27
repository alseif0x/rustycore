// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Social ignore compatibility matching for LFG queues (`LFGQueue.cpp:460`, `LFGMgr.cpp:1987`).

use std::collections::{HashMap, HashSet};

use wow_core::ObjectGuid;

use crate::lfg_manager::{
    LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP,
};

/// Per-player social ignore snapshot synced outside locks before LFG queue matching
/// (`LFGQueue.cpp:460`, `LFGMgr.cpp:1987`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgSocialIgnoreSnapshotLikeCpp {
    pub account_guid: ObjectGuid,
    pub ignored_guids: HashSet<ObjectGuid>,
    pub ignored_accounts: HashSet<ObjectGuid>,
}

impl LfgSocialIgnoreSnapshotLikeCpp {
    #[must_use]
    pub fn has_ignore_like_cpp(
        &self,
        other_guid: ObjectGuid,
        other_account_guid: ObjectGuid,
    ) -> bool {
        (!other_guid.is_empty() && self.ignored_guids.contains(&other_guid))
            || (!other_account_guid.is_empty()
                && self.ignored_accounts.contains(&other_account_guid))
    }
}

/// C++ `LFGMgr::HasIgnore(guid1, guid2)` (`LFGMgr.cpp:1987-1994`): true if either player
/// ignores the other by character GUID or WoW account GUID.
#[must_use]
pub(crate) fn players_mutually_ignore_like_cpp(
    social_ignores: &HashMap<ObjectGuid, LfgSocialIgnoreSnapshotLikeCpp>,
    a: ObjectGuid,
    b: ObjectGuid,
) -> bool {
    if a == b {
        return false;
    }
    let snap_a = social_ignores.get(&a);
    let snap_b = social_ignores.get(&b);
    let a_account = snap_a.map_or(ObjectGuid::EMPTY, |s| s.account_guid);
    let b_account = snap_b.map_or(ObjectGuid::EMPTY, |s| s.account_guid);
    snap_a.is_some_and(|s| s.has_ignore_like_cpp(b, b_account))
        || snap_b.is_some_and(|s| s.has_ignore_like_cpp(a, a_account))
}

fn candidate_compatible_with_picked_like_cpp(
    social_ignores: &HashMap<ObjectGuid, LfgSocialIgnoreSnapshotLikeCpp>,
    picked: &[(ObjectGuid, u8, bool)],
    candidate: ObjectGuid,
) -> bool {
    !picked.iter().any(|&(g, _, _)| {
        g == candidate || players_mutually_ignore_like_cpp(social_ignores, g, candidate)
    })
}

/// Select a mutually non-ignoring 5-player group `(Tank, Healer, DPS x3)` honoring
/// atomic backfill group placement (`require_bf_count`) and C++ `LFGQueue::CheckCompatibility`.
pub(crate) fn select_compatible_five_man_like_cpp(
    social_ignores: &HashMap<ObjectGuid, LfgSocialIgnoreSnapshotLikeCpp>,
    pool: &[(ObjectGuid, u8, bool)],
    require_bf_count: Option<usize>,
) -> Option<[(ObjectGuid, u8, bool); 5]> {
    let tanks: Vec<(ObjectGuid, u8, bool)> = pool
        .iter()
        .copied()
        .filter(|&(_, r, _)| (r & LFG_ROLE_TANK_LIKE_CPP) != 0)
        .map(|(g, _, bf)| (g, LFG_ROLE_TANK_LIKE_CPP, bf))
        .collect();
    let healers: Vec<(ObjectGuid, u8, bool)> = pool
        .iter()
        .copied()
        .filter(|&(_, r, _)| (r & LFG_ROLE_HEALER_LIKE_CPP) != 0)
        .map(|(g, _, bf)| (g, LFG_ROLE_HEALER_LIKE_CPP, bf))
        .collect();
    let dps_pool: Vec<(ObjectGuid, u8, bool)> = pool
        .iter()
        .copied()
        .filter(|&(_, r, _)| (r & LFG_ROLE_DAMAGE_LIKE_CPP) != 0)
        .map(|(g, _, bf)| (g, LFG_ROLE_DAMAGE_LIKE_CPP, bf))
        .collect();

    for &t in &tanks {
        let picked_t = [t];
        for &h in &healers {
            if !candidate_compatible_with_picked_like_cpp(social_ignores, &picked_t, h.0) {
                continue;
            }
            let picked_th = [t, h];
            for (i, &d1) in dps_pool.iter().enumerate() {
                if !candidate_compatible_with_picked_like_cpp(social_ignores, &picked_th, d1.0) {
                    continue;
                }
                for (j, &d2) in dps_pool.iter().enumerate().skip(i + 1) {
                    if !candidate_compatible_with_picked_like_cpp(social_ignores, &picked_th, d2.0)
                        || players_mutually_ignore_like_cpp(social_ignores, d1.0, d2.0)
                    {
                        continue;
                    }
                    for &d3 in dps_pool.iter().skip(j + 1) {
                        if !candidate_compatible_with_picked_like_cpp(
                            social_ignores,
                            &picked_th,
                            d3.0,
                        ) || players_mutually_ignore_like_cpp(social_ignores, d1.0, d3.0)
                            || players_mutually_ignore_like_cpp(social_ignores, d2.0, d3.0)
                        {
                            continue;
                        }
                        if let Some(expected_bf) = require_bf_count {
                            let placed_bf = usize::from(t.2)
                                + usize::from(h.2)
                                + usize::from(d1.2)
                                + usize::from(d2.2)
                                + usize::from(d3.2);
                            if placed_bf != expected_bf {
                                continue;
                            }
                        }
                        return Some([t, h, d1, d2, d3]);
                    }
                }
            }
        }
    }
    None
}

/// Snapshot live online players' account GUIDs and canonical ignore lists strictly outside
/// `GLOBAL_LFG_MANAGER` locks.
pub(crate) fn collect_online_lfg_social_ignore_snapshots_like_cpp(
    core: &wow_world_core::session::SessionCore,
) -> HashMap<ObjectGuid, LfgSocialIgnoreSnapshotLikeCpp> {
    let online = wow_world_core::session::directory::online_who_players_from_core_like_cpp(core);
    let mut guids: Vec<ObjectGuid> = online.iter().map(|p| p.guid).collect();
    if let Some(self_guid) = core.player_guid()
        && !guids.contains(&self_guid)
    {
        guids.push(self_guid);
    }
    let canonical =
        wow_world_core::account_mute_registry::canonical_player_ignore_snapshots_across_maps_like_cpp(
            core, &guids,
        );
    let mut out = HashMap::with_capacity(guids.len());
    for p in online {
        let snap = canonical.get(&p.guid);
        out.insert(
            p.guid,
            LfgSocialIgnoreSnapshotLikeCpp {
                account_guid:
                    wow_world_core::account_mute_registry::wow_account_guid_from_id_like_cpp(
                        p.account_id,
                    ),
                ignored_guids: snap.map(|s| s.ignored_guids.clone()).unwrap_or_default(),
                ignored_accounts: snap.map(|s| s.ignored_accounts.clone()).unwrap_or_default(),
            },
        );
    }
    if let Some(self_guid) = core.player_guid()
        && !out.contains_key(&self_guid)
    {
        let snap = canonical.get(&self_guid);
        out.insert(
            self_guid,
            LfgSocialIgnoreSnapshotLikeCpp {
                account_guid:
                    wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(core),
                ignored_guids: snap.map(|s| s.ignored_guids.clone()).unwrap_or_default(),
                ignored_accounts: snap.map(|s| s.ignored_accounts.clone()).unwrap_or_default(),
            },
        );
    }
    out
}
