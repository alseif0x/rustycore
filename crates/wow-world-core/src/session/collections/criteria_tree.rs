// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.38 WotLK 3.4.3 DB2 `CriteriaTree` / `Criteria` recursive
//! evaluator and timed-criteria tracker (`CriteriaHandler.cpp:850-1155`,
//! `DBCEnums.h:715-745`, L18 / #48).

use std::collections::{HashMap, HashSet};

use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, pack_session_wow_time};
use wow_data::progression_rewards::{AchievementStore, CriteriaStore, CriteriaTreeStore};
use wow_entities::{Player, PlayerAchievementCriteriaRecord, PlayerAchievementRecord};
use wow_packet::packets::misc::{
    AccountCriteriaUpdate, AchievementEarned, AchievementProgress, CriteriaUpdate,
    EarnedAchievement,
};

use super::achievements_runtime::{
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp,
    compute_next_criteria_counter_like_cpp,
};
use crate::session::SessionCore;
use crate::session::connection_identity::unix_now;

/// C++ `CriteriaTreeFlags` (`DBCEnums.h:715-730`).
pub mod criteria_tree_flags {
    pub const PROGRESS_BAR: u16 = 0x0001;
    pub const DO_NOT_DISPLAY: u16 = 0x0002;
    pub const IS_DATE: u16 = 0x0004;
    pub const IS_MONEY: u16 = 0x0008;
    pub const TOAST_ON_COMPLETE: u16 = 0x0010;
    pub const ALLIANCE_ONLY: u16 = 0x0200;
    pub const HORDE_ONLY: u16 = 0x0400;
}

/// C++ `AchievementFlags::ACHIEVEMENT_FLAG_COUNTER` (`DBCEnums.h:84`): statistic counter, never earned.
const ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP: i32 = 0x0000_0001;
/// C++ `AchievementFaction` (`DBCEnums.h:75-80`).
const ACHIEVEMENT_FACTION_HORDE_LIKE_CPP: i8 = 0;
const ACHIEVEMENT_FACTION_ALLIANCE_LIKE_CPP: i8 = 1;
/// C++ `CriteriaFlags::ResetOnStart` (`DBCEnums.h:454`).
const CRITERIA_FLAG_RESET_ON_START_LIKE_CPP: i32 = 0x02;
/// C++ `CriteriaFailEvent::LeaveBattleground` (`DBCEnums.h:414`).
pub const CRITERIA_FAIL_EVENT_LEAVE_BATTLEGROUND_LIKE_CPP: u8 = 3;
/// C++ `CriteriaFlagsCu` (`CriteriaHandler.h:47-51`).
pub const CRITERIA_FLAG_CU_PLAYER_LIKE_CPP: u8 = 0x01;
pub const CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP: u8 = 0x02;
pub const CRITERIA_FLAG_CU_GUILD_LIKE_CPP: u8 = 0x04;
/// C++ `AchievementFlags::ACHIEVEMENT_FLAG_GUILD` / `ACCOUNT` (`DBCEnums.h:98, 101`).
const ACHIEVEMENT_FLAG_GUILD_INTERNAL_LIKE_CPP: i32 = 0x0000_4000;
const ACHIEVEMENT_FLAG_ACCOUNT_INTERNAL_LIKE_CPP: i32 = 0x0002_0000;

/// C++ `CriteriaTreeOperator` (`DBCEnums.h:734-744`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CriteriaTreeOperatorLikeCpp {
    Complete = 0,
    NotComplete = 1,
    CompleteAll = 4,
    Sum = 5,
    Highest = 6,
    StartedAtLeast = 7,
    CompleteAtLeast = 8,
    ProgressBar = 9,
}

impl CriteriaTreeOperatorLikeCpp {
    #[must_use]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Complete),
            1 => Some(Self::NotComplete),
            4 => Some(Self::CompleteAll),
            5 => Some(Self::Sum),
            6 => Some(Self::Highest),
            7 => Some(Self::StartedAtLeast),
            8 => Some(Self::CompleteAtLeast),
            9 => Some(Self::ProgressBar),
            _ => None,
        }
    }
}

/// Additional evaluation filters for [`CriteriaTreeCatalogLikeCpp::evaluate_event_on_player_with_options_like_cpp`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CriteriaEventEvalOptionsLikeCpp {
    /// Optional criterion ID to skip (e.g. `LOOT_MONEY_CRITERION = 4093` when already applied).
    pub exclude_criteria_id: Option<u32>,
    /// C++ `referencePlayer->InBattleground()` (`CriteriaHandler.cpp:1572`).
    pub in_battleground: bool,
    /// C++ `ref && ref->GetTypeId() == TYPEID_PLAYER` (`CriteriaHandler.cpp:1576`).
    pub target_is_player: bool,
}

/// Canonical `Criteria.db2` row projection (`CriteriaEntry`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CriteriaEntryLikeCpp {
    pub id: u32,
    pub criteria_type: CriteriaTypeLikeCpp,
    pub asset: u32,
    pub start_event: u8,
    pub start_asset: u32,
    pub start_timer_secs: u32,
    pub fail_event: u8,
    pub fail_asset: u32,
    pub reset_on_start: bool,
}

/// Canonical `CriteriaTree.db2` node (`CriteriaTreeEntry`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CriteriaTreeNodeLikeCpp {
    pub id: u32,
    pub parent_id: u32,
    pub criteria_id: Option<u32>,
    pub operator: CriteriaTreeOperatorLikeCpp,
    pub amount: u64,
    pub flags: u16,
    /// Non-zero on root tree nodes attached to an `Achievement.db2` row.
    pub achievement_id: Option<u32>,
}

/// Indexed `Criteria` + `CriteriaTree` catalog (`CriteriaMgr`).
#[derive(Debug, Clone, Default)]
pub struct CriteriaTreeCatalogLikeCpp {
    criteria: HashMap<u32, CriteriaEntryLikeCpp>,
    nodes: HashMap<u32, CriteriaTreeNodeLikeCpp>,
    children_by_parent: HashMap<u32, Vec<u32>>,
    trees_by_criteria: HashMap<u32, Vec<u32>>,
    criteria_by_type_asset: HashMap<(u16, u32), Vec<u32>>,
    criteria_by_start_event: HashMap<(u8, u32), Vec<u32>>,
    criteria_by_fail_event: HashMap<(u8, u32), Vec<u32>>,
    achievement_flags: HashMap<u32, i32>,
    achievement_points: HashMap<u32, u32>,
    criteria_flags_cu: HashMap<u32, u8>,
}

impl CriteriaTreeCatalogLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a complete indexed [`CriteriaTreeCatalogLikeCpp`] directly from 3.4.3 DB2 stores
    /// (`Achievement.db2`, `Criteria.db2`, `CriteriaTree.db2`), matching C++ `CriteriaMgr::LoadCriteriaList`
    /// (`CriteriaHandler.cpp`, `AchievementMgr.cpp:101-125`).
    #[must_use]
    pub fn from_db2_stores_like_cpp(
        achievements: &AchievementStore,
        criteria: &CriteriaStore,
        trees: &CriteriaTreeStore,
    ) -> Self {
        Self::from_db2_stores_with_overlays_like_cpp(achievements, criteria, trees, None)
    }

    /// Build a complete indexed [`CriteriaTreeCatalogLikeCpp`] from 3.4.3 DB2 stores, optionally
    /// indexing `RevealWorldMapOverlay (43)` criteria by `WorldMapOverlay.db2` `AreaID[0..4]`
    /// (`CriteriaHandler.cpp:4146-4166`).
    #[must_use]
    pub fn from_db2_stores_with_overlays_like_cpp(
        achievements: &AchievementStore,
        criteria: &CriteriaStore,
        trees: &CriteriaTreeStore,
        overlays: Option<&wow_data::WorldMapOverlayStore>,
    ) -> Self {
        let mut catalog = Self::new();

        // Map root `CriteriaTree` ID -> `(achievement_id, faction)` for completable achievements
        // (skipping `ACHIEVEMENT_FLAG_COUNTER` statistic-only rows per `AchievementMgr.cpp:124`).
        let mut achievement_by_tree_id: HashMap<u32, (u32, i8)> = HashMap::new();
        for ach in achievements.entries() {
            if ach.flags != 0 {
                catalog.achievement_flags.insert(ach.id, ach.flags);
            }
            if ach.points > 0 {
                catalog.achievement_points.insert(ach.id, ach.points as u32);
            }
            if ach.criteria_tree == 0 || (ach.flags & ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP) != 0 {
                continue;
            }
            achievement_by_tree_id.insert(ach.criteria_tree, (ach.id, ach.faction));
        }

        // Sort deterministically by ID for reproducible lookup vectors.
        let mut criteria_rows: Vec<_> = criteria.entries().collect();
        criteria_rows.sort_by_key(|row| row.id);
        for row in criteria_rows {
            let Some(criteria_type) = u16::try_from(row.criteria_type)
                .ok()
                .and_then(CriteriaTypeLikeCpp::from_u16)
            else {
                continue;
            };
            catalog.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
                id: row.id,
                criteria_type,
                asset: row.asset.max(0) as u32,
                start_event: u8::try_from(row.start_event).unwrap_or(0),
                start_asset: row.start_asset.max(0) as u32,
                start_timer_secs: u32::from(row.start_timer),
                fail_event: u8::try_from(row.fail_event).unwrap_or(0),
                fail_asset: row.fail_asset.max(0) as u32,
                reset_on_start: (row.flags & CRITERIA_FLAG_RESET_ON_START_LIKE_CPP) != 0,
            });
        }

        // Sort CriteriaTree nodes by `(order_index, id)` matching C++ `CriteriaMgr` child ordering.
        let mut tree_rows: Vec<_> = trees.entries().collect();
        tree_rows.sort_by_key(|row| (row.order_index, row.id));
        for row in tree_rows {
            let Some(operator) = u8::try_from(row.operator)
                .ok()
                .and_then(CriteriaTreeOperatorLikeCpp::from_u8)
            else {
                continue;
            };
            let mut flags = (row.flags as u32 & 0xFFFF) as u16;
            let achievement_id = match achievement_by_tree_id.get(&row.id).copied() {
                Some((ach_id, faction)) => {
                    if faction == ACHIEVEMENT_FACTION_HORDE_LIKE_CPP {
                        flags |= criteria_tree_flags::HORDE_ONLY;
                    } else if faction == ACHIEVEMENT_FACTION_ALLIANCE_LIKE_CPP {
                        flags |= criteria_tree_flags::ALLIANCE_ONLY;
                    }
                    Some(ach_id)
                }
                None => None,
            };
            catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
                id: row.id,
                parent_id: row.parent,
                criteria_id: (row.criteria_id != 0).then_some(row.criteria_id),
                operator,
                amount: u64::from(row.amount),
                flags,
                achievement_id,
            });
        }

        if let Some(overlays) = overlays {
            catalog.index_world_map_overlays_like_cpp(overlays);
        }
        catalog.recompute_criteria_flags_cu_like_cpp();
        catalog
    }

    /// Re-index `CriteriaTypeLikeCpp::RevealWorldMapOverlay` (`43`) criteria under every unique
    /// non-zero `WorldMapOverlayEntry::area_id[0..4]` (`CriteriaHandler.cpp:4146-4166`).
    /// Overlay criteria without matching non-zero area IDs retain their raw `asset` key.
    pub fn index_world_map_overlays_like_cpp(&mut self, overlays: &wow_data::WorldMapOverlayStore) {
        let overlay_criteria: Vec<(u32, u32)> = self
            .criteria
            .values()
            .filter(|entry| entry.criteria_type == CriteriaTypeLikeCpp::RevealWorldMapOverlay)
            .map(|entry| (entry.id, entry.asset))
            .collect();
        let ctype_u16 = CriteriaTypeLikeCpp::RevealWorldMapOverlay as u16;
        for (criteria_id, overlay_id) in overlay_criteria {
            let Some(overlay) = overlays.get(overlay_id) else {
                continue;
            };
            let mut area_ids: Vec<u32> = overlay
                .area_id
                .iter()
                .copied()
                .filter(|&id| id != 0)
                .collect();
            area_ids.sort_unstable();
            area_ids.dedup();
            if area_ids.is_empty() {
                continue;
            }
            if let Some(existing) = self
                .criteria_by_type_asset
                .get_mut(&(ctype_u16, overlay_id))
            {
                existing.retain(|&id| id != criteria_id);
                if existing.is_empty() {
                    self.criteria_by_type_asset.remove(&(ctype_u16, overlay_id));
                }
            }
            for area_id in area_ids {
                let bucket = self
                    .criteria_by_type_asset
                    .entry((ctype_u16, area_id))
                    .or_default();
                if !bucket.contains(&criteria_id) {
                    bucket.push(criteria_id);
                }
            }
        }
    }

    #[must_use]
    pub fn criteria_count(&self) -> usize {
        self.criteria.len()
    }

    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn insert_criteria_like_cpp(&mut self, entry: CriteriaEntryLikeCpp) {
        let key = (entry.criteria_type as u16, entry.asset);
        self.criteria_by_type_asset
            .entry(key)
            .or_default()
            .push(entry.id);
        if entry.start_event != 0 {
            self.criteria_by_start_event
                .entry((entry.start_event, entry.start_asset))
                .or_default()
                .push(entry.id);
        }
        if entry.fail_event != 0 {
            self.criteria_by_fail_event
                .entry((entry.fail_event, entry.fail_asset))
                .or_default()
                .push(entry.id);
        }
        self.criteria.insert(entry.id, entry);
    }

    pub fn insert_tree_node_like_cpp(&mut self, node: CriteriaTreeNodeLikeCpp) {
        if node.parent_id != 0 {
            self.children_by_parent
                .entry(node.parent_id)
                .or_default()
                .push(node.id);
        }
        if let Some(cid) = node.criteria_id {
            self.trees_by_criteria.entry(cid).or_default().push(node.id);
        }
        self.nodes.insert(node.id, node);
    }

    /// Record raw `Achievement.db2` flags (`AchievementEntry::Flags`) for an achievement ID.
    pub fn insert_achievement_flags_like_cpp(&mut self, achievement_id: u32, flags: i32) {
        self.achievement_flags.insert(achievement_id, flags);
    }

    /// Record `Achievement.db2` points (`AchievementEntry::Points`) for an achievement ID.
    pub fn insert_achievement_points_like_cpp(&mut self, achievement_id: u32, points: u32) {
        self.achievement_points.insert(achievement_id, points);
    }

    /// Explicitly override cached `CriteriaFlagsCu` (`CriteriaHandler.h:47-51`) for one criterion.
    pub fn set_criteria_flags_cu_like_cpp(&mut self, criteria_id: u32, flags_cu: u8) {
        self.criteria_flags_cu.insert(criteria_id, flags_cu);
    }

    /// Precompute `CriteriaFlagsCu` for every criterion referenced by any `CriteriaTree`
    /// (`CriteriaMgr::LoadCriteriaList`, `CriteriaHandler.cpp:4122-4138`).
    pub fn recompute_criteria_flags_cu_like_cpp(&mut self) {
        self.criteria_flags_cu.clear();
        let cids: Vec<u32> = self.trees_by_criteria.keys().copied().collect();
        for cid in cids {
            let flags = self.derive_criteria_flags_cu_like_cpp(cid);
            if flags != 0 {
                self.criteria_flags_cu.insert(cid, flags);
            }
        }
    }

    fn derive_criteria_flags_cu_like_cpp(&self, criteria_id: u32) -> u8 {
        let mut flags_cu = 0u8;
        let Some(tree_ids) = self.trees_by_criteria.get(&criteria_id) else {
            return 0;
        };
        for &tree_id in tree_ids {
            let mut cursor = tree_id;
            let mut depth = 0u8;
            while let Some(node) = self.nodes.get(&cursor) {
                if let Some(ach_id) = node.achievement_id {
                    let ach_flags = self.achievement_flags_like_cpp(ach_id);
                    if ach_flags & ACHIEVEMENT_FLAG_GUILD_INTERNAL_LIKE_CPP != 0 {
                        flags_cu |= CRITERIA_FLAG_CU_GUILD_LIKE_CPP;
                    } else if ach_flags & ACHIEVEMENT_FLAG_ACCOUNT_INTERNAL_LIKE_CPP != 0 {
                        flags_cu |= CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP;
                    } else {
                        flags_cu |= CRITERIA_FLAG_CU_PLAYER_LIKE_CPP;
                    }
                    break;
                }
                if node.parent_id == 0 || depth >= 32 {
                    break;
                }
                cursor = node.parent_id;
                depth = depth.saturating_add(1);
            }
        }
        flags_cu
    }

    /// Resolve C++ `CriteriaFlagsCu` (`CriteriaHandler.h:47-51`) for `criteria_id`,
    /// defaulting to `CRITERIA_FLAG_CU_PLAYER` when no achievement tree owns the criterion.
    #[must_use]
    pub fn criteria_flags_cu_like_cpp(&self, criteria_id: u32) -> u8 {
        if let Some(&cached) = self.criteria_flags_cu.get(&criteria_id)
            && cached != 0
        {
            return cached;
        }
        let derived = self.derive_criteria_flags_cu_like_cpp(criteria_id);
        if derived != 0 {
            derived
        } else {
            CRITERIA_FLAG_CU_PLAYER_LIKE_CPP
        }
    }

    /// Raw `Achievement.db2` flags (`0` when absent).
    #[must_use]
    pub fn achievement_flags_like_cpp(&self, achievement_id: u32) -> i32 {
        self.achievement_flags
            .get(&achievement_id)
            .copied()
            .unwrap_or(0)
    }

    /// `Achievement.db2` points (`0` when absent).
    #[must_use]
    pub fn achievement_points_like_cpp(&self, achievement_id: u32) -> u32 {
        self.achievement_points
            .get(&achievement_id)
            .copied()
            .unwrap_or(0)
    }

    #[must_use]
    pub(super) fn criteria_ids_for_type_asset_like_cpp(
        &self,
        criteria_type: CriteriaTypeLikeCpp,
        asset: u32,
    ) -> &[u32] {
        self.criteria_by_type_asset
            .get(&(criteria_type as u16, asset))
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub(super) fn tree_ids_for_criteria_like_cpp(&self, criteria_id: u32) -> &[u32] {
        self.trees_by_criteria
            .get(&criteria_id)
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn criteria(&self, id: u32) -> Option<&CriteriaEntryLikeCpp> {
        self.criteria.get(&id)
    }

    #[must_use]
    pub fn node(&self, id: u32) -> Option<&CriteriaTreeNodeLikeCpp> {
        self.nodes.get(&id)
    }

    /// Iterate over every indexed `CriteriaTree` node (used to locate root trees for an achievement).
    pub fn iter_nodes(&self) -> impl Iterator<Item = &CriteriaTreeNodeLikeCpp> {
        self.nodes.values()
    }

    /// Direct child tree node IDs ordered by `(order_index, id)` under `parent_id`.
    #[must_use]
    pub fn children_of(&self, parent_id: u32) -> &[u32] {
        self.children_by_parent
            .get(&parent_id)
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn criteria_for_start_event(&self, start_event: u8, start_asset: u32) -> &[u32] {
        self.criteria_by_start_event
            .get(&(start_event, start_asset))
            .map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn criteria_for_fail_event(&self, fail_event: u8, fail_asset: u32) -> &[u32] {
        self.criteria_by_fail_event
            .get(&(fail_event, fail_asset))
            .map_or(&[], Vec::as_slice)
    }

    /// Walk up `parent_id` links to find the root `CriteriaTree` node ID (bounded against cycles).
    #[must_use]
    pub fn root_tree_id_like_cpp(&self, mut tree_id: u32) -> u32 {
        for _ in 0..32 {
            let Some(node) = self.nodes.get(&tree_id) else {
                break;
            };
            if node.parent_id == 0 || !self.nodes.contains_key(&node.parent_id) {
                break;
            }
            tree_id = node.parent_id;
        }
        tree_id
    }

    /// C++ `CriteriaHandler::CanUpdateCriteriaTree` (`CriteriaHandler.cpp:1130-1141`).
    #[must_use]
    pub const fn faction_allows_tree_like_cpp(flags: u16, is_alliance: bool) -> bool {
        if (flags & criteria_tree_flags::HORDE_ONLY) != 0 && is_alliance {
            return false;
        }
        if (flags & criteria_tree_flags::ALLIANCE_ONLY) != 0 && !is_alliance {
            return false;
        }
        true
    }

    fn walk_subtree_like_cpp<F>(&self, tree_id: u32, depth: u8, visit: &mut F)
    where
        F: FnMut(&CriteriaTreeNodeLikeCpp),
    {
        if depth >= 32 {
            return;
        }
        let Some(node) = self.nodes.get(&tree_id) else {
            return;
        };
        visit(node);
        if let Some(children) = self.children_by_parent.get(&tree_id) {
            for &child_id in children {
                self.walk_subtree_like_cpp(child_id, depth + 1, visit);
            }
        }
    }

    /// Exact C++ `CriteriaHandler::IsCompletedCriteriaTree` (`CriteriaHandler.cpp:1050-1128`).
    #[must_use]
    pub fn is_tree_completed_like_cpp<F>(
        &self,
        tree_id: u32,
        is_alliance: bool,
        counter_for: &F,
    ) -> bool
    where
        F: Fn(u32) -> u64,
    {
        self.is_tree_completed_depth(tree_id, is_alliance, counter_for, 0)
    }

    fn is_tree_completed_depth<F>(
        &self,
        tree_id: u32,
        is_alliance: bool,
        counter_for: &F,
        depth: u8,
    ) -> bool
    where
        F: Fn(u32) -> u64,
    {
        if depth >= 32 {
            return false;
        }
        let Some(node) = self.nodes.get(&tree_id) else {
            return false;
        };
        if !Self::faction_allows_tree_like_cpp(node.flags, is_alliance) {
            return false;
        }
        let required = node.amount.max(1);
        // C++ `CriteriaHandler::IsCompletedCriteria` (`CriteriaHandler.cpp:1237-1238`):
        // `AchieveSkillStep` stores `PureMaxSkillValue` (75..450) against step count `amount` (1..6).
        let leaf_required = node
            .criteria_id
            .and_then(|cid| self.criteria.get(&cid))
            .filter(|entry| entry.criteria_type == CriteriaTypeLikeCpp::AchieveSkillStep)
            .map_or(required, |_| required.saturating_mul(75));
        match node.operator {
            CriteriaTreeOperatorLikeCpp::Complete => node
                .criteria_id
                .is_some_and(|cid| counter_for(cid) >= leaf_required),
            CriteriaTreeOperatorLikeCpp::NotComplete => node
                .criteria_id
                .is_none_or(|cid| counter_for(cid) < leaf_required),
            CriteriaTreeOperatorLikeCpp::CompleteAll => {
                let Some(children) = self.children_by_parent.get(&tree_id) else {
                    return false;
                };
                !children.is_empty()
                    && children.iter().all(|&child_id| {
                        self.is_tree_completed_depth(child_id, is_alliance, counter_for, depth + 1)
                    })
            }
            CriteriaTreeOperatorLikeCpp::Sum => {
                let mut total = 0u64;
                self.walk_subtree_like_cpp(tree_id, depth, &mut |sub| {
                    if let Some(cid) = sub.criteria_id {
                        total = total.saturating_add(counter_for(cid));
                    }
                });
                total >= required
            }
            CriteriaTreeOperatorLikeCpp::Highest => {
                let mut best = 0u64;
                self.walk_subtree_like_cpp(tree_id, depth, &mut |sub| {
                    if let Some(cid) = sub.criteria_id {
                        best = best.max(counter_for(cid));
                    }
                });
                best >= required
            }
            CriteriaTreeOperatorLikeCpp::StartedAtLeast => {
                let mut started = 0u64;
                if let Some(children) = self.children_by_parent.get(&tree_id) {
                    for &child_id in children {
                        if let Some(cid) = self.nodes.get(&child_id).and_then(|n| n.criteria_id)
                            && counter_for(cid) >= 1
                        {
                            started += 1;
                            if started >= required {
                                return true;
                            }
                        }
                    }
                }
                false
            }
            CriteriaTreeOperatorLikeCpp::CompleteAtLeast => {
                let mut completed = 0u64;
                if let Some(children) = self.children_by_parent.get(&tree_id) {
                    for &child_id in children {
                        if self.is_tree_completed_depth(
                            child_id,
                            is_alliance,
                            counter_for,
                            depth + 1,
                        ) {
                            completed += 1;
                            if completed >= required {
                                return true;
                            }
                        }
                    }
                }
                false
            }
            CriteriaTreeOperatorLikeCpp::ProgressBar => {
                let mut weighted = 0u64;
                self.walk_subtree_like_cpp(tree_id, depth, &mut |sub| {
                    if let Some(cid) = sub.criteria_id {
                        weighted =
                            weighted.saturating_add(counter_for(cid).saturating_mul(sub.amount));
                    }
                });
                weighted >= required
            }
        }
    }

    /// Evaluate a gameplay criteria event against canonical `Player` achievement state,
    /// recursively evaluating parent `CriteriaTree` roots and cascading `EarnAchievement = 8`
    /// for meta-achievements (`CriteriaHandler.cpp:854-858`).
    pub fn evaluate_event_on_player_like_cpp(
        &self,
        player: &mut Player,
        criteria_type: CriteriaTypeLikeCpp,
        asset: u32,
        value: u64,
        mode: CriteriaProgressModeLikeCpp,
        is_alliance: bool,
        now_secs: u64,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        self.evaluate_event_on_player_excluding_criteria_like_cpp(
            player,
            criteria_type,
            asset,
            value,
            mode,
            is_alliance,
            now_secs,
            None,
        )
    }

    /// Evaluate a gameplay criteria event against canonical `Player` achievement state,
    /// optionally skipping `exclude_criteria_id` (e.g. `LOOT_MONEY_CRITERION = 4093` when
    /// already applied by the dedicated durable loot-money persistence path).
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_event_on_player_excluding_criteria_like_cpp(
        &self,
        player: &mut Player,
        criteria_type: CriteriaTypeLikeCpp,
        asset: u32,
        value: u64,
        mode: CriteriaProgressModeLikeCpp,
        is_alliance: bool,
        now_secs: u64,
        exclude_criteria_id: Option<u32>,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        self.evaluate_event_on_player_with_options_like_cpp(
            player,
            criteria_type,
            asset,
            value,
            mode,
            is_alliance,
            now_secs,
            CriteriaEventEvalOptionsLikeCpp {
                exclude_criteria_id,
                ..Default::default()
            },
        )
    }

    /// Evaluate a gameplay criteria event against canonical `Player` achievement state with
    /// explicit C++ `AdditionalRequirementsSatisfied` context (`CriteriaHandler.cpp:1400-1662`).
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_event_on_player_with_options_like_cpp(
        &self,
        player: &mut Player,
        criteria_type: CriteriaTypeLikeCpp,
        asset: u32,
        value: u64,
        mode: CriteriaProgressModeLikeCpp,
        is_alliance: bool,
        now_secs: u64,
        options: CriteriaEventEvalOptionsLikeCpp,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        let mut outcome = AchievementCriteriaUpdateOutcomeLikeCpp::default();
        let mut queue: Vec<(CriteriaTypeLikeCpp, u32, u64, CriteriaProgressModeLikeCpp)> =
            vec![(criteria_type, asset, value, mode)];
        let mut visited_awards: HashSet<u32> = HashSet::new();

        while let Some((ctype, ev_asset, ev_val, ev_mode)) = queue.pop() {
            let mut matched_ids: Vec<u32> = Vec::new();
            // C++ `CriteriaHandler.cpp:1410-1658`: exact non-zero asset criteria types require
            // a matching non-zero asset (no `asset == 0` wildcard).
            let exact_nonzero_asset = matches!(
                ctype,
                CriteriaTypeLikeCpp::KillCreature
                    | CriteriaTypeLikeCpp::SkillRaised
                    | CriteriaTypeLikeCpp::CompleteQuestsInZone
                    | CriteriaTypeLikeCpp::CurrencyGained
                    | CriteriaTypeLikeCpp::CompleteQuest
                    | CriteriaTypeLikeCpp::BeSpellTarget
                    | CriteriaTypeLikeCpp::CastSpell
                    | CriteriaTypeLikeCpp::PVPKillInArea
                    | CriteriaTypeLikeCpp::WinArena
                    | CriteriaTypeLikeCpp::LearnOrKnowSpell
                    | CriteriaTypeLikeCpp::AcquireItem
                    | CriteriaTypeLikeCpp::EarnTeamArenaRating
                    | CriteriaTypeLikeCpp::EarnPersonalArenaRating
                    | CriteriaTypeLikeCpp::AchieveSkillStep
                    | CriteriaTypeLikeCpp::UseItem
                    | CriteriaTypeLikeCpp::LootItem
                    | CriteriaTypeLikeCpp::RevealWorldMapOverlay
                    | CriteriaTypeLikeCpp::ReputationGained
                    | CriteriaTypeLikeCpp::DeliverKillingBlowToClass
                    | CriteriaTypeLikeCpp::DeliverKillingBlowToRace
                    | CriteriaTypeLikeCpp::DoEmote
                    | CriteriaTypeLikeCpp::PlayerTriggerGameEvent
                    | CriteriaTypeLikeCpp::AnyoneTriggerGameEventScenario
                    | CriteriaTypeLikeCpp::DefeatDungeonEncounter
                    | CriteriaTypeLikeCpp::DefeatDungeonEncounterWhileEligibleForLoot
            );
            // C++ `CriteriaHandler.cpp:1406-1408`: `DieOnMap` compares `Asset.MapID == mapId`
            // exactly without wildcard `0`, while `mapId == 0` (Eastern Kingdoms) is a valid map.
            let exact_asset_allow_zero = matches!(ctype, CriteriaTypeLikeCpp::DieOnMap);
            if exact_nonzero_asset && ev_asset == 0 {
                continue;
            }
            if let Some(exact) = self.criteria_by_type_asset.get(&(ctype as u16, ev_asset)) {
                matched_ids.extend_from_slice(exact);
            }
            // Asset == 0 acts as wildcard ("any") when ev_asset != 0 (except exact-asset types above).
            if ev_asset != 0
                && !exact_nonzero_asset
                && !exact_asset_allow_zero
                && let Some(wild) = self.criteria_by_type_asset.get(&(ctype as u16, 0))
            {
                matched_ids.extend_from_slice(wild);
            }
            if matched_ids.is_empty() {
                continue;
            }

            let mut candidate_roots: Vec<u32> = Vec::new();
            for criteria_id in matched_ids {
                if options.exclude_criteria_id == Some(criteria_id) {
                    continue;
                }
                // C++ `CriteriaHandler.cpp:1565-1579`: BG-scoped DamageDealt / HealingDone
                // criteria (`FailEvent == LeaveBattleground`) require `InBattleground()` and
                // a player target.
                if matches!(
                    ctype,
                    CriteriaTypeLikeCpp::DamageDealt | CriteriaTypeLikeCpp::HealingDone
                ) && self.criteria.get(&criteria_id).is_some_and(|entry| {
                    entry.fail_event == CRITERIA_FAIL_EVENT_LEAVE_BATTLEGROUND_LIKE_CPP
                }) && (!options.in_battleground || !options.target_is_player)
                {
                    continue;
                }
                // C++ `CriteriaMgr::LoadCriteriaList` (`CriteriaHandler.cpp:4170-4174`):
                // guild-only criteria live exclusively in `_guildCriteriasByType`, never in
                // `PlayerAchievementMgr::_criteriasByType`.
                if self.criteria_flags_cu_like_cpp(criteria_id)
                    & (CRITERIA_FLAG_CU_PLAYER_LIKE_CPP | CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP)
                    == 0
                {
                    continue;
                }
                // Verify faction gate on at least one tree referencing this criteria.
                let trees = self
                    .trees_by_criteria
                    .get(&criteria_id)
                    .map_or(&[][..], Vec::as_slice);
                if !trees.is_empty()
                    && !trees.iter().any(|&tid| {
                        self.nodes.get(&tid).is_some_and(|n| {
                            Self::faction_allows_tree_like_cpp(n.flags, is_alliance)
                        })
                    })
                {
                    continue;
                }

                let current = player
                    .gameplay_state()
                    .achievement_criteria
                    .iter()
                    .find(|r| r.criteria_id == criteria_id)
                    .map_or(0, |r| r.counter);
                if let Some(next) = compute_next_criteria_counter_like_cpp(current, ev_val, ev_mode)
                {
                    let state = player.gameplay_state_mut();
                    if let Some(row) = state
                        .achievement_criteria
                        .iter_mut()
                        .find(|r| r.criteria_id == criteria_id)
                    {
                        row.counter = next;
                        row.completed_at = Some(now_secs);
                    } else {
                        state
                            .achievement_criteria
                            .push(PlayerAchievementCriteriaRecord {
                                criteria_id,
                                counter: next,
                                completed_at: Some(now_secs),
                            });
                    }
                    outcome.criteria_updated.push((criteria_id, next));
                }

                for &tid in trees {
                    let root = self.root_tree_id_like_cpp(tid);
                    if !candidate_roots.contains(&root) {
                        candidate_roots.push(root);
                    }
                }
            }

            for root_id in candidate_roots {
                let Some(ach_id) = self.nodes.get(&root_id).and_then(|n| n.achievement_id) else {
                    continue;
                };
                if self.achievement_flags_like_cpp(ach_id)
                    & ACHIEVEMENT_FLAG_GUILD_INTERNAL_LIKE_CPP
                    != 0
                {
                    continue;
                }
                if visited_awards.contains(&ach_id)
                    || player
                        .gameplay_state()
                        .achievements
                        .iter()
                        .any(|a| a.achievement_id == ach_id)
                {
                    continue;
                }
                let completed = self.is_tree_completed_like_cpp(root_id, is_alliance, &|cid| {
                    player
                        .gameplay_state()
                        .achievement_criteria
                        .iter()
                        .find(|r| r.criteria_id == cid)
                        .map_or(0, |r| r.counter)
                });
                if completed {
                    visited_awards.insert(ach_id);
                    player
                        .gameplay_state_mut()
                        .achievements
                        .push(PlayerAchievementRecord {
                            achievement_id: ach_id,
                            completed_at: Some(now_secs),
                        });
                    outcome.achievements_earned.push(ach_id);
                    // Cascade meta-achievements depending on `CriteriaType::EarnAchievement (8)`.
                    queue.push((
                        CriteriaTypeLikeCpp::EarnAchievement,
                        ach_id,
                        1,
                        CriteriaProgressModeLikeCpp::Set,
                    ));
                }
            }
        }
        outcome
    }
}

/// Per-player active timed criteria tracker (`CriteriaHandler::_startedCriteria`,
/// `CriteriaHandler.cpp:862-930`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimedCriteriaTrackerLikeCpp {
    active_ms: HashMap<u32, u32>,
}

impl TimedCriteriaTrackerLikeCpp {
    pub fn start_event_like_cpp(
        &mut self,
        catalog: &CriteriaTreeCatalogLikeCpp,
        start_event: u8,
        start_asset: u32,
        time_lost_ms: u32,
    ) -> Vec<u32> {
        let mut started = Vec::new();
        for &cid in catalog.criteria_for_start_event(start_event, start_asset) {
            let Some(entry) = catalog.criteria(cid) else {
                continue;
            };
            // C++ `CriteriaHandler::StartCriteria` (`CriteriaHandler.cpp:895`): skip untimed (`StartTimer == 0`).
            if entry.start_timer_secs == 0 {
                continue;
            }
            let limit_ms = entry
                .start_timer_secs
                .saturating_mul(1_000)
                .saturating_sub(time_lost_ms);
            if self.active_ms.contains_key(&cid) && !entry.reset_on_start {
                continue;
            }
            self.active_ms.insert(cid, limit_ms);
            started.push(cid);
        }
        started
    }

    /// Advance active timed criteria; returns IDs whose timer expired (`RemoveCriteriaProgress`).
    pub fn tick_like_cpp(&mut self, diff_ms: u32) -> Vec<u32> {
        let mut expired = Vec::new();
        self.active_ms.retain(|&cid, remaining| {
            if *remaining <= diff_ms {
                expired.push(cid);
                false
            } else {
                *remaining -= diff_ms;
                true
            }
        });
        expired
    }

    /// Fail active timed criteria matching `(fail_event, fail_asset)`.
    pub fn fail_event_like_cpp(
        &mut self,
        catalog: &CriteriaTreeCatalogLikeCpp,
        fail_event: u8,
        fail_asset: u32,
    ) -> Vec<u32> {
        let mut failed = Vec::new();
        for &cid in catalog.criteria_for_fail_event(fail_event, fail_asset) {
            if self.active_ms.remove(&cid).is_some() {
                failed.push(cid);
            }
        }
        failed
    }

    #[must_use]
    pub fn remaining_ms(&self, criteria_id: u32) -> Option<u32> {
        self.active_ms.get(&criteria_id).copied()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.active_ms.is_empty()
    }
}

/// Canonical SessionCore helper: evaluates a `CriteriaTree` event against the
/// owned Player and emits `CriteriaUpdate` + `AchievementEarned` packets.
pub fn evaluate_criteria_tree_event_canonical_like_cpp(
    core: &SessionCore,
    catalog: &CriteriaTreeCatalogLikeCpp,
    criteria_type: CriteriaTypeLikeCpp,
    asset: u32,
    value: u64,
    mode: CriteriaProgressModeLikeCpp,
    is_alliance: bool,
) -> AchievementCriteriaUpdateOutcomeLikeCpp {
    let Some(guid) = core.player_guid() else {
        return AchievementCriteriaUpdateOutcomeLikeCpp::default();
    };
    let now_secs = unix_now().max(0) as u64;
    let offset = core.account_state.timezone_offset_minutes;
    let packed_date = pack_session_wow_time(now_secs as i64, offset);
    let outcome = core
        .with_owned_player_mut_like_cpp(|player| {
            catalog.evaluate_event_on_player_like_cpp(
                player,
                criteria_type,
                asset,
                value,
                mode,
                is_alliance,
                now_secs,
            )
        })
        .unwrap_or_default();

    let bnet_guid = if core.battlenet_account_id() != 0 {
        ObjectGuid::create_global(
            HighGuid::BNetAccount,
            0,
            i64::from(core.battlenet_account_id()),
        )
    } else {
        ObjectGuid::EMPTY
    };
    for &(criteria_id, quantity) in &outcome.criteria_updated {
        let flags_cu = catalog.criteria_flags_cu_like_cpp(criteria_id);
        // C++ `PlayerAchievementMgr::SendCriteriaUpdate` (`AchievementMgr.cpp:561-599`):
        // account and player criterion updates are independent branches.
        if flags_cu & CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP != 0 {
            core.send_packet(&AccountCriteriaUpdate(AchievementProgress {
                id: criteria_id,
                player: bnet_guid,
                quantity,
                packed_date,
            }));
        }
        if flags_cu & CRITERIA_FLAG_CU_PLAYER_LIKE_CPP != 0 {
            core.send_packet(&CriteriaUpdate(AchievementProgress {
                id: criteria_id,
                player: guid,
                quantity,
                packed_date,
            }));
        }
    }
    let realm = core.virtual_realm_address();
    for &achievement_id in &outcome.achievements_earned {
        core.send_packet(&AchievementEarned(EarnedAchievement {
            id: achievement_id,
            packed_date,
            owner: guid,
            realm,
        }));
    }
    outcome
}

#[cfg(test)]
#[path = "../../../unit_tests/session/collections/criteria_tree.rs"]
mod tests;
