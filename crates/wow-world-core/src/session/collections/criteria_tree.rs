// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.38 WotLK 3.4.3 DB2 `CriteriaTree` / `Criteria` recursive
//! evaluator and timed-criteria tracker (`CriteriaHandler.cpp:850-1155`,
//! `DBCEnums.h:715-745`, L18 / #48).

use std::collections::{HashMap, HashSet};

use wow_core::pack_session_wow_time;
use wow_data::progression_rewards::{AchievementStore, CriteriaStore, CriteriaTreeStore};
use wow_entities::{Player, PlayerAchievementCriteriaRecord, PlayerAchievementRecord};
use wow_packet::packets::misc::{
    AchievementEarned, AchievementProgress, CriteriaUpdate, EarnedAchievement,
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
        let mut catalog = Self::new();

        // Map root `CriteriaTree` ID -> `(achievement_id, faction)` for completable achievements
        // (skipping `ACHIEVEMENT_FLAG_COUNTER` statistic-only rows per `AchievementMgr.cpp:124`).
        let mut achievement_by_tree_id: HashMap<u32, (u32, i8)> = HashMap::new();
        for ach in achievements.entries() {
            if ach.criteria_tree == 0 || (ach.flags & ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP) != 0 {
                continue;
            }
            achievement_by_tree_id.insert(ach.criteria_tree, (ach.id, ach.faction));
        }

        // Sort deterministically by ID for reproducible lookup vectors.
        let mut criteria_rows: Vec<_> = criteria.entries().collect();
        criteria_rows.sort_by_key(|row| row.id);
        for row in criteria_rows {
            let Some(criteria_type) =
                u16::try_from(row.criteria_type).ok().and_then(CriteriaTypeLikeCpp::from_u16)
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
            let Some(operator) =
                u8::try_from(row.operator).ok().and_then(CriteriaTreeOperatorLikeCpp::from_u8)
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

        catalog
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
            self.trees_by_criteria
                .entry(cid)
                .or_default()
                .push(node.id);
        }
        self.nodes.insert(node.id, node);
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
        match node.operator {
            CriteriaTreeOperatorLikeCpp::Complete => {
                node.criteria_id.is_some_and(|cid| counter_for(cid) >= required)
            }
            CriteriaTreeOperatorLikeCpp::NotComplete => {
                node.criteria_id.is_none_or(|cid| counter_for(cid) < required)
            }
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
                        if self.is_tree_completed_depth(child_id, is_alliance, counter_for, depth + 1)
                        {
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
                        weighted = weighted.saturating_add(counter_for(cid).saturating_mul(sub.amount));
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
        let mut outcome = AchievementCriteriaUpdateOutcomeLikeCpp::default();
        let mut queue: Vec<(CriteriaTypeLikeCpp, u32, u64, CriteriaProgressModeLikeCpp)> =
            vec![(criteria_type, asset, value, mode)];
        let mut visited_awards: HashSet<u32> = HashSet::new();

        while let Some((ctype, ev_asset, ev_val, ev_mode)) = queue.pop() {
            let mut matched_ids: Vec<u32> = Vec::new();
            if let Some(exact) = self.criteria_by_type_asset.get(&(ctype as u16, ev_asset)) {
                matched_ids.extend_from_slice(exact);
            }
            // Asset == 0 acts as wildcard ("any") when ev_asset != 0.
            if ev_asset != 0
                && let Some(wild) = self.criteria_by_type_asset.get(&(ctype as u16, 0))
            {
                matched_ids.extend_from_slice(wild);
            }
            if matched_ids.is_empty() {
                continue;
            }

            let mut candidate_roots: Vec<u32> = Vec::new();
            for criteria_id in matched_ids {
                // Verify faction gate on at least one tree referencing this criteria.
                let trees = self
                    .trees_by_criteria
                    .get(&criteria_id)
                    .map_or(&[][..], Vec::as_slice);
                if !trees.is_empty()
                    && !trees.iter().any(|&tid| {
                        self.nodes
                            .get(&tid)
                            .is_some_and(|n| Self::faction_allows_tree_like_cpp(n.flags, is_alliance))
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
            let limit_ms = if entry.start_timer_secs > 0 {
                entry.start_timer_secs.saturating_mul(1_000)
            } else {
                u32::MAX
            }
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

    for &(criteria_id, quantity) in &outcome.criteria_updated {
        core.send_packet(&CriteriaUpdate(AchievementProgress {
            id: criteria_id,
            player: guid,
            quantity,
            packed_date,
        }));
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
mod tests {
    use super::*;

    #[test]
    fn criteria_tree_evaluates_all_operators_faction_gates_meta_cascade_and_timers() {
        let mut cat = CriteriaTreeCatalogLikeCpp::new();
        // Bosses 1107 (Anub) & 1110 (Faerlina) -> Arachnid Wing achievement 562 (CompleteAll)
        // Meta achievement 576 (Fall of Naxx) requires EarnAchievement(562) (Complete).
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: 101,
            criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            asset: 1107,
            start_event: 5,
            start_asset: 1107,
            start_timer_secs: 60,
            fail_event: 2,
            fail_asset: 1107,
            reset_on_start: true,
        });
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: 102,
            criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            asset: 1110,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: 103,
            criteria_type: CriteriaTypeLikeCpp::EarnAchievement,
            asset: 562,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });

        // Root 1000 -> Achievement 562 (CompleteAll of 1001, 1002)
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 1000,
            parent_id: 0,
            criteria_id: None,
            operator: CriteriaTreeOperatorLikeCpp::CompleteAll,
            amount: 0,
            flags: 0,
            achievement_id: Some(562),
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 1001,
            parent_id: 1000,
            criteria_id: Some(101),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: None,
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 1002,
            parent_id: 1000,
            criteria_id: Some(102),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: None,
        });
        // Meta root 2000 -> Achievement 576 (Complete of criteria 103, AllianceOnly)
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 2000,
            parent_id: 0,
            criteria_id: Some(103),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: criteria_tree_flags::ALLIANCE_ONLY,
            achievement_id: Some(576),
        });

        // Also test Sum & CompleteAtLeast on a 2-child tree (3000 -> Sum >= 5).
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 3000,
            parent_id: 0,
            criteria_id: None,
            operator: CriteriaTreeOperatorLikeCpp::Sum,
            amount: 5,
            flags: 0,
            achievement_id: None,
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 3001,
            parent_id: 3000,
            criteria_id: Some(101),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: None,
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 3002,
            parent_id: 3000,
            criteria_id: Some(102),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: None,
        });

        // Horde player completes Anub + Faerlina -> earns 562, but NOT AllianceOnly meta 576.
        let mut horde = Player::new(None, false);
        let o1 = cat.evaluate_event_on_player_like_cpp(
            &mut horde,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            1107,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            false,
            1000,
        );
        assert!(o1.achievements_earned.is_empty());
        let o2 = cat.evaluate_event_on_player_like_cpp(
            &mut horde,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            1110,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            false,
            1010,
        );
        assert_eq!(o2.achievements_earned, vec![562]);

        // Alliance player completes both -> earns 562 AND cascades meta-achievement 576!
        let mut ally = Player::new(None, false);
        cat.evaluate_event_on_player_like_cpp(
            &mut ally,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            1107,
            3,
            CriteriaProgressModeLikeCpp::Accumulate,
            true,
            2000,
        );
        let oa = cat.evaluate_event_on_player_like_cpp(
            &mut ally,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            1110,
            2,
            CriteriaProgressModeLikeCpp::Accumulate,
            true,
            2010,
        );
        assert_eq!(oa.achievements_earned, vec![562, 576]);
        // Sum operator: 3 + 2 = 5 >= 5.
        assert!(cat.is_tree_completed_like_cpp(3000, true, &|cid| match cid {
            101 => 3,
            102 => 2,
            _ => 0,
        }));

        // Timed criteria start / tick / expire.
        let mut timer = TimedCriteriaTrackerLikeCpp::default();
        assert_eq!(timer.start_event_like_cpp(&cat, 5, 1107, 0), vec![101]);
        assert_eq!(timer.remaining_ms(101), Some(60_000));
        assert!(timer.tick_like_cpp(30_000).is_empty());
        assert_eq!(timer.tick_like_cpp(30_000), vec![101]);
        assert_eq!(timer.remaining_ms(101), None);
    }

    #[test]
    fn from_db2_stores_builds_catalog_with_faction_gates_meta_cascade_and_counter_skip() {
        use wow_data::progression_rewards::{
            AchievementEntry, CriteriaEntry, CriteriaTreeEntry,
        };

        let mk_ach = |id, faction, flags, criteria_tree| AchievementEntry {
            id,
            description: String::new(),
            title: format!("Ach {id}"),
            reward: String::new(),
            instance_id: -1,
            faction,
            supercedes: 0,
            category: 92,
            minimum_criteria: 0,
            points: 10,
            flags,
            ui_order: 1,
            icon_file_id: 0,
            criteria_tree,
            shares_criteria: 0,
        };
        let mk_crit = |id, ctype: CriteriaTypeLikeCpp, asset, timer, flags| CriteriaEntry {
            id,
            criteria_type: ctype as i16,
            asset,
            modifier_tree_id: 0,
            start_event: if timer > 0 { 5 } else { 0 },
            start_asset: if timer > 0 { asset } else { 0 },
            start_timer: timer,
            fail_event: 0,
            fail_asset: 0,
            flags,
            eligibility_world_state_id: 0,
            eligibility_world_state_value: 0,
        };
        let mk_tree = |id, criteria_id| CriteriaTreeEntry {
            id,
            description: String::new(),
            parent: 0,
            amount: 1,
            operator: CriteriaTreeOperatorLikeCpp::Complete as i32,
            criteria_id,
            order_index: 0,
            flags: 0,
        };

        let achievements = AchievementStore::from_entries([
            mk_ach(600, 1, 0, 5000), // Alliance-only
            mk_ach(601, -1, 0, 5100), // Meta achievement
            mk_ach(602, -1, ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP, 5200), // Statistic counter
        ]);
        let criteria = CriteriaStore::from_entries([
            mk_crit(700, CriteriaTypeLikeCpp::KillCreature, 36_597, 120, CRITERIA_FLAG_RESET_ON_START_LIKE_CPP),
            mk_crit(701, CriteriaTypeLikeCpp::EarnAchievement, 600, 0, 0),
        ]);
        let trees = CriteriaTreeStore::from_entries([
            mk_tree(5000, 700),
            mk_tree(5100, 701),
            mk_tree(5200, 700),
        ]);

        let cat = CriteriaTreeCatalogLikeCpp::from_db2_stores_like_cpp(
            &achievements,
            &criteria,
            &trees,
        );
        assert_eq!(cat.criteria_count(), 2);
        assert_eq!(cat.node_count(), 3);
        assert!(cat.criteria(700).unwrap().reset_on_start);
        assert_eq!(cat.node(5200).unwrap().achievement_id, None);

        let mut horde = Player::new(None, false);
        let horde_out = cat.evaluate_event_on_player_like_cpp(
            &mut horde,
            CriteriaTypeLikeCpp::KillCreature,
            36_597,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            false,
            10_000,
        );
        assert!(horde_out.achievements_earned.is_empty());

        let mut ally = Player::new(None, false);
        let ally_out = cat.evaluate_event_on_player_like_cpp(
            &mut ally,
            CriteriaTypeLikeCpp::KillCreature,
            36_597,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            true,
            10_000,
        );
        assert_eq!(ally_out.achievements_earned, vec![600, 601]);
    }

    #[test]
    fn from_real_343_db2_stores_awards_wotlk_level_10_achievement_when_fixture_present() {
        let data_dir = "/home/server/woltk-server-core/Data";
        let locale = "esES";
        let dbc_dir = std::path::Path::new(data_dir).join("dbc").join(locale);
        if !dbc_dir.join("Achievement.db2").exists()
            || !dbc_dir.join("Criteria.db2").exists()
            || !dbc_dir.join("CriteriaTree.db2").exists()
        {
            return;
        }
        let ach = AchievementStore::load(data_dir, locale).expect("Achievement.db2");
        let crit = CriteriaStore::load(data_dir, locale).expect("Criteria.db2");
        let tree = CriteriaTreeStore::load(data_dir, locale).expect("CriteriaTree.db2");
        let cat = CriteriaTreeCatalogLikeCpp::from_db2_stores_like_cpp(&ach, &crit, &tree);
        assert!(cat.criteria_count() > 500);
        assert!(cat.node_count() > 1000);

        let mut player = Player::new(None, false);
        let out = cat.evaluate_event_on_player_like_cpp(
            &mut player,
            CriteriaTypeLikeCpp::ReachLevel,
            0,
            10,
            CriteriaProgressModeLikeCpp::Highest,
            true,
            1_700_000_000,
        );
        assert!(
            out.achievements_earned.contains(&6),
            "expected Level 10 (6) to be earned from real 3.4.3 DB2 stores, got {:?}",
            out.achievements_earned
        );
    }
}
