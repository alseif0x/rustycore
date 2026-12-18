// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure C++ `LFGMgr::GetCompatibleDungeons` (`LFGMgr.cpp:818-870`) filter and
//! lock-status constants (`LFG.h:97-110`), kept separate from `lfg_manager.rs`
//! (`L27` / `#48`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use wow_core::ObjectGuid;

/// C++ `LfgLockStatusType` (`LFG.h:97-110`).
pub const LFG_LOCKSTATUS_INSUFFICIENT_EXPANSION_LIKE_CPP: u32 = 1;
pub const LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP: u32 = 2;
pub const LFG_LOCKSTATUS_TOO_HIGH_LEVEL_LIKE_CPP: u32 = 3;
pub const LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP: u32 = 6;
pub const LFG_LOCKSTATUS_NOT_IN_SEASON_LIKE_CPP: u32 = 1031;

/// C++ `lfg::LfgLockInfoData` (`LFG.h:143-155`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LfgLockInfoLikeCpp {
    pub lock_status: u32,
    pub required_item_level: u16,
    pub current_item_level: i32,
}

/// C++ `lfg::LfgLockPartyMap` (`std::map<ObjectGuid, LfgLockMap>`).
pub type LfgLockPartyMapLikeCpp = BTreeMap<ObjectGuid, BTreeMap<u32, LfgLockInfoLikeCpp>>;

/// C++ `LFGMgr::GetCompatibleDungeons` (`LFGMgr.cpp:818-870`).
///
/// Strips `(type << 24)` tag bytes when comparing locked entries against `dungeons`.
/// A `LFG_LOCKSTATUS_RAID_LOCKED` entry is kept only when `is_continue` is `true`
/// and every locked player resolves to the same active instance ID for that dungeon.
/// When at least one compatible dungeon remains after erasing incompatible entries,
/// `lock_map` is cleared (matching `LFGMgr.cpp:868-869`).
pub fn get_compatible_dungeons_like_cpp<FLocks, FBind, FName>(
    dungeons: &mut BTreeSet<u32>,
    players: &[ObjectGuid],
    is_continue: bool,
    mut locked_dungeons_for: FLocks,
    mut active_lock_instance_id_for: FBind,
    mut player_name_for: FName,
) -> (LfgLockPartyMapLikeCpp, Vec<String>)
where
    FLocks: FnMut(ObjectGuid) -> Vec<(u32, LfgLockInfoLikeCpp)>,
    FBind: FnMut(ObjectGuid, u32) -> Option<u32>,
    FName: FnMut(ObjectGuid) -> String,
{
    let mut lock_map: LfgLockPartyMapLikeCpp = BTreeMap::new();
    let mut players_missing_requirement: Vec<String> = Vec::new();
    let mut locked_dungeons: HashMap<u32, u32> = HashMap::new();
    let mut dungeons_to_remove: HashSet<u32> = HashSet::new();

    for &guid in players {
        if dungeons.is_empty() {
            break;
        }
        let cached_locks = locked_dungeons_for(guid);
        for (entry, lock_info) in cached_locks {
            if dungeons.is_empty() {
                break;
            }
            let dungeon_id = entry & 0x00FF_FFFF;
            if !dungeons.contains(&dungeon_id) {
                continue;
            }
            let mut erase_dungeon = true;
            if lock_info.lock_status == LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP
                && is_continue
                && let Some(instance_id) = active_lock_instance_id_for(guid, dungeon_id)
            {
                if locked_dungeons
                    .get(&dungeon_id)
                    .is_none_or(|&prev| prev == instance_id)
                {
                    erase_dungeon = false;
                }
                locked_dungeons.insert(dungeon_id, instance_id);
            }
            if erase_dungeon {
                dungeons_to_remove.insert(dungeon_id);
            }
            lock_map
                .entry(guid)
                .or_default()
                .insert(dungeon_id, lock_info);
            players_missing_requirement.push(player_name_for(guid));
        }
    }

    for dungeon_id in dungeons_to_remove {
        dungeons.remove(&dungeon_id);
    }
    if !dungeons.is_empty() {
        lock_map.clear();
    }
    (lock_map, players_missing_requirement)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(status: u32) -> LfgLockInfoLikeCpp {
        LfgLockInfoLikeCpp {
            lock_status: status,
            required_item_level: 180,
            current_item_level: 150,
        }
    }

    #[test]
    fn p2_102_get_compatible_dungeons_handles_tags_continue_and_lock_map_clear() {
        let p1 = ObjectGuid::create_player(1, 1);
        let p2 = ObjectGuid::create_player(1, 2);
        let p3 = ObjectGuid::create_player(1, 3);
        let name = |g: ObjectGuid| format!("P{}", g.counter());

        // Wire-tagged `(1 << 24) | 242` matches `242`; surviving `243` clears `lock_map`.
        let mut dungeons = BTreeSet::from([242, 243]);
        let (locks, missing) = get_compatible_dungeons_like_cpp(
            &mut dungeons,
            &[p1, p2],
            false,
            |g| {
                if g == p1 {
                    vec![((1 << 24) | 242, lock(LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP))]
                } else {
                    Vec::new()
                }
            },
            |_, _| None,
            name,
        );
        assert_eq!(dungeons, BTreeSet::from([243]));
        assert!(locks.is_empty());
        assert_eq!(missing, vec!["P1"]);

        // When no dungeon survives, `lock_map` and missing names are retained.
        let mut dungeons = BTreeSet::from([242]);
        let (locks, missing) = get_compatible_dungeons_like_cpp(
            &mut dungeons,
            &[p1],
            false,
            |_| vec![(242, lock(LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP))],
            |_, _| Some(700),
            name,
        );
        assert!(dungeons.is_empty());
        assert_eq!(locks.get(&p1).and_then(|m| m.get(&242)).map(|l| l.lock_status), Some(6));
        assert_eq!(missing, vec!["P1"]);

        // `is_continue == true` keeps `RAID_LOCKED` when all locked players share one instance ID.
        let mut dungeons = BTreeSet::from([242]);
        let (locks, _) = get_compatible_dungeons_like_cpp(
            &mut dungeons,
            &[p1, p2],
            true,
            |_| vec![(242, lock(LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP))],
            |_, _| Some(700),
            name,
        );
        assert_eq!(dungeons, BTreeSet::from([242]));
        assert!(locks.is_empty());

        // Mismatched instance IDs (`700`, `701`, `700`) keep the dungeon removed.
        let mut dungeons = BTreeSet::from([242]);
        let (locks, _) = get_compatible_dungeons_like_cpp(
            &mut dungeons,
            &[p1, p2, p3],
            true,
            |_| vec![(242, lock(LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP))],
            |g, _| Some(if g == p2 { 701 } else { 700 }),
            name,
        );
        assert!(dungeons.is_empty());
        assert_eq!(locks.len(), 3);
    }
}
