// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure C++ `LFGMgr::GetCompatibleDungeons` (`LFGMgr.cpp:818-870`) filter and
//! lock-status constants (`LFG.h:97-110`), kept separate from `lfg_manager.rs`
//! (`L27` / `#48`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use wow_constants::{Team, TypeId};
use wow_core::ObjectGuid;
use wow_data::{
    AccessRequirementStoreLikeCpp, DISABLE_TYPE_LFG_MAP, DISABLE_TYPE_MAP, DisableMgrLikeCpp,
    DisableWorldObjectRefLikeCpp, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp, MapStore,
};

/// C++ `LfgLockStatusType` (`LFG.h:96-112`).
pub const LFG_LOCKSTATUS_INSUFFICIENT_EXPANSION_LIKE_CPP: u32 = 1;
pub const LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP: u32 = 2;
pub const LFG_LOCKSTATUS_TOO_HIGH_LEVEL_LIKE_CPP: u32 = 3;
pub const LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP: u32 = 4;
pub const LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP: u32 = 6;
pub const LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP: u32 = 1022;
pub const LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP: u32 = 1025;
pub const LFG_LOCKSTATUS_NOT_IN_SEASON_LIKE_CPP: u32 = 1031;
pub const LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP: u32 = 1034;

/// Per-member snapshot evaluated by C++ `LFGMgr::GetLockedDungeons` (`LFGMgr.cpp:1726-1799`).
#[derive(Debug, Clone)]
pub struct LfgMemberLockSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub name: String,
    pub expansion: u8,
    pub level: u8,
    pub team: Team,
    /// C++ `WorldSession::HasPermission(RBAC_PERM_JOIN_DUNGEON_FINDER)` (`6`).
    pub can_join_dungeon_finder: bool,
    pub map_id: u16,
    pub area_id: u32,
    pub in_battleground_or_arena: bool,
    pub has_deserter_aura: bool,
    pub has_cooldown_aura: bool,
    pub has_freeze_aura: bool,
    pub avg_item_level: f32,
    pub achievements: HashSet<u32>,
    pub rewarded_quests: HashSet<u32>,
    pub item_ids: HashSet<u32>,
}

/// Evaluate all 9 C++ `LFGMgr::GetLockedDungeons` (`LFGMgr.cpp:1748-1795`) gates for one local or
/// remote party member across `candidate_ids`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_member_locked_dungeons_like_cpp<FSeason, FLock>(
    member: &LfgMemberLockSnapshotLikeCpp,
    candidate_ids: &[u32],
    lfg_dungeons: &LfgDungeonStoreLikeCpp,
    map_store: Option<&MapStore>,
    disable_mgr: Option<&DisableMgrLikeCpp>,
    access_requirements: Option<&AccessRequirementStoreLikeCpp>,
    mut is_season_active: FSeason,
    mut has_active_instance_lock: FLock,
) -> Vec<(u32, LfgLockInfoLikeCpp)>
where
    FSeason: FnMut(u32) -> bool,
    FLock: FnMut(ObjectGuid, u32) -> bool,
{
    let mut out = Vec::new();
    for &cid in candidate_ids {
        let Some(d) = lfg_dungeons.get(cid) else {
            continue;
        };
        let is_random = d.type_id == LFG_TYPE_RANDOM_LIKE_CPP;
        let disable_ref = DisableWorldObjectRefLikeCpp {
            type_id: TypeId::Player,
            map_id: u32::from(member.map_id),
            area_id: member.area_id,
            is_pet: false,
            is_battle_arena: false,
            is_battleground: member.in_battleground_or_arena,
            player_map_difficulty: Some(d.difficulty),
        };
        let lock_status = if !member.can_join_dungeon_finder {
            Some(LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP)
        } else if d.expansion > member.expansion {
            Some(LFG_LOCKSTATUS_INSUFFICIENT_EXPANSION_LIKE_CPP)
        } else if !is_random
            && disable_mgr.is_some_and(|dm| {
                dm.is_disabled_for_like_cpp(
                    DISABLE_TYPE_MAP,
                    d.map,
                    Some(disable_ref),
                    0,
                    map_store,
                )
            })
        {
            Some(LFG_LOCKSTATUS_NOT_IN_SEASON_LIKE_CPP)
        } else if !is_random
            && disable_mgr.is_some_and(|dm| {
                dm.is_disabled_for_like_cpp(
                    DISABLE_TYPE_LFG_MAP,
                    d.map,
                    Some(disable_ref),
                    0,
                    map_store,
                )
            })
        {
            Some(LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP)
        } else if !is_random && has_active_instance_lock(member.guid, cid) {
            Some(LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP)
        } else if d.min_level > member.level {
            Some(LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP)
        } else if d.max_level < member.level {
            Some(LFG_LOCKSTATUS_TOO_HIGH_LEVEL_LIKE_CPP)
        } else if d.seasonal && !is_season_active(cid) {
            Some(LFG_LOCKSTATUS_NOT_IN_SEASON_LIKE_CPP)
        } else if d.required_item_level > 0
            && f32::from(d.required_item_level) > member.avg_item_level
        {
            Some(LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP)
        } else if !is_random
            && let Some(ar) = access_requirements.and_then(|s| s.get(d.map, d.difficulty))
        {
            if ar.completed_achievement != 0
                && !member.achievements.contains(&ar.completed_achievement)
            {
                Some(LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP)
            } else if member.team == Team::Alliance
                && ar.quest_done_a != 0
                && !member.rewarded_quests.contains(&ar.quest_done_a)
            {
                Some(LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP)
            } else if member.team == Team::Horde
                && ar.quest_done_h != 0
                && !member.rewarded_quests.contains(&ar.quest_done_h)
            {
                Some(LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP)
            } else if ar.item != 0 {
                if !member.item_ids.contains(&ar.item)
                    && (ar.item2 == 0 || !member.item_ids.contains(&ar.item2))
                {
                    Some(LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP)
                } else {
                    None
                }
            } else if ar.item2 != 0 && !member.item_ids.contains(&ar.item2) {
                Some(LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(lock_status) = lock_status {
            out.push((
                cid,
                LfgLockInfoLikeCpp {
                    lock_status,
                    required_item_level: d.required_item_level,
                    current_item_level: member.avg_item_level as i32,
                },
            ));
        }
    }
    out
}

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
        assert_eq!(
            locks
                .get(&p1)
                .and_then(|m| m.get(&242))
                .map(|l| l.lock_status),
            Some(6)
        );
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
