// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ `QuestPoolMgr` state, startup reconciliation, and COMMIT-fenced
//! Daily/Weekly/Monthly quest-pool rotation (`QuestPools.cpp:34-293`, Wave P2.226 / `#48`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};

use rand::Rng;

use super::{QuestStore, QuestTemplate};

/// Row from `world.quest_pool_members LEFT JOIN quest_pool_template` (`QuestPoolMgr::LoadFromDB`).
///
/// C++ anchor: `QuestPools.cpp:76-126`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestPoolMemberRowLikeCpp {
    pub quest_id: u32,
    pub pool_id: u32,
    pub pool_index: u32,
    pub num_active: Option<u32>,
}

/// Row from `characters.pool_quest_save` (`QuestPoolMgr::LoadFromDB`).
///
/// C++ anchor: `QuestPools.cpp:128-160`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestPoolSavedActiveRowLikeCpp {
    pub pool_id: u32,
    pub quest_id: u32,
}

/// Quest-pool cadence category matching C++ `QuestPoolMgr::{_dailyPools, _weeklyPools, _monthlyPools}`
/// (`QuestPools.cpp:113`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuestPoolKindLikeCpp {
    Daily,
    Weekly,
    Monthly,
}

impl QuestPoolKindLikeCpp {
    pub(crate) fn from_quest_like_cpp(quest: &QuestTemplate) -> Option<Self> {
        if quest.is_daily_like_cpp() {
            Some(Self::Daily)
        } else if quest.is_weekly_like_cpp() {
            Some(Self::Weekly)
        } else if quest.is_monthly_like_cpp() {
            Some(Self::Monthly)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestPoolLikeCpp {
    pub pool_id: u32,
    pub kind: QuestPoolKindLikeCpp,
    pub num_active: u32,
    pub members: Vec<Vec<u32>>,
    pub active_quests: HashSet<u32>,
}

/// Side-effect report produced by C++ `QuestPoolMgr::LoadFromDB` post-processing
/// (`QuestPools.cpp:133-253`) so callers can persist cleanup and regenerated pools
/// strictly outside locks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestPoolLoadReconcileReportLikeCpp {
    pub unknown_saved_pool_ids: Vec<u32>,
    pub regenerated_pools: Vec<(u32, Vec<u32>)>,
    pub daily_pools: usize,
    pub weekly_pools: usize,
    pub monthly_pools: usize,
}

/// Staged selection for one quest pool planned before DB COMMIT (`QuestPools.cpp:34-48, 258-267`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestPoolRegeneratedSelectionLikeCpp {
    pub pool_id: u32,
    pub members: Vec<Vec<u32>>,
    pub active_quests: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct QuestPoolStoreInnerLikeCpp {
    pools: HashMap<u32, QuestPoolLikeCpp>,
    pool_lookup: HashMap<u32, u32>,
}

/// Live C++ `QuestPoolMgr` state supporting lock-free reads, startup reconciliation
/// (`QuestPools.cpp:65-256`), and COMMIT-fenced Daily/Weekly/Monthly rotation
/// (`QuestPools.cpp:258-267`).
///
/// Wrapping the interior state in `RwLock` allows `Arc<QuestPoolStoreLikeCpp>` shared across
/// already-logged-in sessions to observe Daily/Weekly/Monthly pool rotations immediately.
pub struct QuestPoolStoreLikeCpp {
    inner: RwLock<QuestPoolStoreInnerLikeCpp>,
}

impl std::fmt::Debug for QuestPoolStoreLikeCpp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        f.debug_struct("QuestPoolStoreLikeCpp")
            .field("pools", &guard.pools)
            .field("pool_lookup", &guard.pool_lookup)
            .finish()
    }
}

impl Default for QuestPoolStoreLikeCpp {
    fn default() -> Self {
        Self {
            inner: RwLock::new(QuestPoolStoreInnerLikeCpp::default()),
        }
    }
}

impl Clone for QuestPoolStoreLikeCpp {
    fn clone(&self) -> Self {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        Self {
            inner: RwLock::new(guard.clone()),
        }
    }
}

impl PartialEq for QuestPoolStoreLikeCpp {
    fn eq(&self, other: &Self) -> bool {
        let a = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let b = other.inner.read().unwrap_or_else(|e| e.into_inner());
        *a == *b
    }
}

impl Eq for QuestPoolStoreLikeCpp {}

fn regenerate_pool_members_like_cpp(
    members: &mut [Vec<u32>],
    num_active: u32,
    rng_range: &mut impl FnMut(usize, usize) -> usize,
) -> Vec<u32> {
    if members.is_empty() || num_active == 0 {
        return Vec::new();
    }
    let last_idx = members.len() - 1;
    let count = (num_active as usize).min(members.len());
    let mut active = BTreeSet::new();
    for i in 0..count {
        let j = rng_range(i, last_idx).clamp(i, last_idx);
        if i != j {
            members.swap(i, j);
        }
        for &quest_id in &members[i] {
            active.insert(quest_id);
        }
    }
    active.into_iter().collect()
}

fn default_rng_range(lo: usize, hi: usize) -> usize {
    if lo >= hi {
        return lo;
    }
    rand::thread_rng().gen_range(lo..=hi)
}

impl QuestPoolStoreLikeCpp {
    /// Non-regenerating snapshot constructor matching `QuestPools.cpp:65-160` without DB
    /// regeneration. Preserved for tests/callers supplying exact active quest rows.
    pub fn from_rows_like_cpp(
        quest_store: &QuestStore,
        member_rows: impl IntoIterator<Item = QuestPoolMemberRowLikeCpp>,
        saved_active_rows: impl IntoIterator<Item = QuestPoolSavedActiveRowLikeCpp>,
    ) -> Self {
        let (mut pools, saved_by_pool, _unknown) =
            collect_pool_rows_like_cpp(quest_store, member_rows, saved_active_rows);

        for pool in pools.values_mut() {
            let Some(saved_active) = saved_by_pool.get(&pool.pool_id) else {
                continue;
            };
            for member in &pool.members {
                let Some(first_quest_id) = member.first() else {
                    continue;
                };
                if saved_active.contains(first_quest_id) {
                    pool.active_quests.extend(member.iter().copied());
                }
            }
        }

        let pool_lookup = build_pool_lookup_like_cpp(&pools);
        Self {
            inner: RwLock::new(QuestPoolStoreInnerLikeCpp { pools, pool_lookup }),
        }
    }

    /// Full C++ `QuestPoolMgr::LoadFromDB` (`QuestPools.cpp:65-256`):
    /// - collects unknown `pool_quest_save.pool_id` values for DB cleanup (`141-159`),
    /// - clamps `numActive` to `members.len()` (`170-174`),
    /// - removes empty `poolIndex` slots via swap-pop (`181-190`),
    /// - reconciles saved active quests by `member[0]` (`192-224`),
    /// - regenerates empty or count-mismatched pools (`176, 226-237`) and records them in the
    ///   returned report for transactional `CHAR_DEL_POOL_QUEST_SAVE` + `CHAR_INS_POOL_QUEST_SAVE`.
    pub fn from_rows_and_reconcile_like_cpp(
        quest_store: &QuestStore,
        member_rows: impl IntoIterator<Item = QuestPoolMemberRowLikeCpp>,
        saved_active_rows: impl IntoIterator<Item = QuestPoolSavedActiveRowLikeCpp>,
    ) -> (Self, QuestPoolLoadReconcileReportLikeCpp) {
        Self::from_rows_and_reconcile_with_rng_like_cpp(
            quest_store,
            member_rows,
            saved_active_rows,
            default_rng_range,
        )
    }

    /// Deterministic RNG variant of [`Self::from_rows_and_reconcile_like_cpp`] for tests.
    pub fn from_rows_and_reconcile_with_rng_like_cpp(
        quest_store: &QuestStore,
        member_rows: impl IntoIterator<Item = QuestPoolMemberRowLikeCpp>,
        saved_active_rows: impl IntoIterator<Item = QuestPoolSavedActiveRowLikeCpp>,
        mut rng_range: impl FnMut(usize, usize) -> usize,
    ) -> (Self, QuestPoolLoadReconcileReportLikeCpp) {
        let (mut pools, saved_by_pool, unknown_saved_pool_ids) =
            collect_pool_rows_like_cpp(quest_store, member_rows, saved_active_rows);

        let mut pool_ids: Vec<u32> = pools.keys().copied().collect();
        pool_ids.sort_unstable();

        let mut report = QuestPoolLoadReconcileReportLikeCpp {
            unknown_saved_pool_ids,
            ..QuestPoolLoadReconcileReportLikeCpp::default()
        };

        for pool_id in pool_ids {
            let Some(pool) = pools.get_mut(&pool_id) else {
                continue;
            };
            match pool.kind {
                QuestPoolKindLikeCpp::Daily => report.daily_pools += 1,
                QuestPoolKindLikeCpp::Weekly => report.weekly_pools += 1,
                QuestPoolKindLikeCpp::Monthly => report.monthly_pools += 1,
            }

            // C++ `QuestPools.cpp:170-174`: clamp numActive to members.size().
            if pool.members.len() < pool.num_active as usize {
                tracing::error!(
                    pool_id = pool.pool_id,
                    requested = pool.num_active,
                    available = pool.members.len(),
                    "Table `quest_pool_template` requests more active quests than members; clamping"
                );
                pool.num_active = pool.members.len() as u32;
            }

            // Remove empty poolIndex buckets before validation/regeneration (`QuestPools.cpp:181-190`).
            let mut i = pool.members.len();
            while i > 0 {
                i -= 1;
                if pool.members[i].is_empty() {
                    tracing::error!(
                        pool_id = pool.pool_id,
                        pool_index = i,
                        "Table `quest_pool_members` has empty poolIndex; removing"
                    );
                    pool.members.swap_remove(i);
                }
            }
            if pool.members.len() < pool.num_active as usize {
                pool.num_active = pool.members.len() as u32;
            }

            let mut saved_active = saved_by_pool
                .get(&pool.pool_id)
                .cloned()
                .unwrap_or_default();
            let mut do_regenerate = saved_active.is_empty();
            if !do_regenerate {
                let mut accounted_for = HashSet::new();
                let mut active_count: u32 = 0;
                for member in &pool.members {
                    let Some(&first) = member.first() else {
                        continue;
                    };
                    let status = saved_active.remove(&first);
                    if status {
                        accounted_for.insert(first);
                    }
                    for &other in member.iter().skip(1) {
                        let other_status = saved_active.remove(&other);
                        if status != other_status {
                            tracing::warn!(
                                pool_id = pool.pool_id,
                                quest_id = other,
                                first_quest_id = first,
                                active = status,
                                "Table `pool_quest_save` member status mismatch within poolIndex"
                            );
                        }
                        if status {
                            accounted_for.insert(other);
                        }
                    }
                    if status {
                        active_count = active_count.saturating_add(1);
                    }
                }
                for stray in saved_active {
                    tracing::warn!(
                        pool_id = pool.pool_id,
                        quest_id = stray,
                        "Table `pool_quest_save` has saved quest not part of pool; skipped"
                    );
                }
                pool.active_quests = accounted_for;
                if active_count != pool.num_active {
                    do_regenerate = true;
                    tracing::error!(
                        pool_id = pool.pool_id,
                        saved_active = active_count,
                        requested = pool.num_active,
                        "Table `pool_quest_save` active count mismatch; regenerating pool"
                    );
                }
            }

            if do_regenerate && !pool.members.is_empty() {
                let selected = regenerate_pool_members_like_cpp(
                    &mut pool.members,
                    pool.num_active,
                    &mut rng_range,
                );
                pool.active_quests = selected.iter().copied().collect();
                report.regenerated_pools.push((pool.pool_id, selected));
            }
        }

        let pool_lookup = build_pool_lookup_like_cpp(&pools);
        (
            Self {
                inner: RwLock::new(QuestPoolStoreInnerLikeCpp { pools, pool_lookup }),
            },
            report,
        )
    }

    /// C++ `QuestPoolMgr::IsQuestActive`: non-pooled quests are active; pooled quests are
    /// active iff present in their pool's `activeQuests` set.
    ///
    /// C++ anchor: `QuestPools.cpp:286-293`.
    pub fn is_quest_active_like_cpp(&self, quest_id: u32) -> bool {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let Some(pool_id) = guard.pool_lookup.get(&quest_id) else {
            return true;
        };
        guard
            .pools
            .get(pool_id)
            .is_none_or(|pool| pool.active_quests.contains(&quest_id))
    }

    pub fn is_quest_pooled_like_cpp(&self, quest_id: u32) -> bool {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.pool_lookup.contains_key(&quest_id)
    }

    /// Count `(daily, weekly, monthly)` pools currently registered.
    pub fn pool_kind_counts_like_cpp(&self) -> (usize, usize, usize) {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut daily = 0;
        let mut weekly = 0;
        let mut monthly = 0;
        for pool in guard.pools.values() {
            match pool.kind {
                QuestPoolKindLikeCpp::Daily => daily += 1,
                QuestPoolKindLikeCpp::Weekly => weekly += 1,
                QuestPoolKindLikeCpp::Monthly => monthly += 1,
            }
        }
        (daily, weekly, monthly)
    }

    /// Return the sorted currently active quest IDs for `pool_id`, if present.
    pub fn active_quests_for_pool_like_cpp(&self, pool_id: u32) -> Option<Vec<u32>> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let pool = guard.pools.get(&pool_id)?;
        let mut out: Vec<u32> = pool.active_quests.iter().copied().collect();
        out.sort_unstable();
        Some(out)
    }

    /// Stage new selections for all pools of `kind` (`Daily`/`Weekly`/`Monthly`) without
    /// mutating live in-memory state yet, so callers can persist via DB transaction first
    /// (COMMIT fence) and then call [`Self::apply_regenerated_selections_like_cpp`].
    pub fn plan_regenerate_kind_like_cpp(
        &self,
        kind: QuestPoolKindLikeCpp,
    ) -> Vec<QuestPoolRegeneratedSelectionLikeCpp> {
        self.plan_regenerate_kind_with_rng_like_cpp(kind, default_rng_range)
    }

    /// Deterministic RNG variant of [`Self::plan_regenerate_kind_like_cpp`] for tests.
    pub fn plan_regenerate_kind_with_rng_like_cpp(
        &self,
        kind: QuestPoolKindLikeCpp,
        mut rng_range: impl FnMut(usize, usize) -> usize,
    ) -> Vec<QuestPoolRegeneratedSelectionLikeCpp> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut pool_ids: Vec<u32> = guard
            .pools
            .values()
            .filter(|pool| pool.kind == kind && !pool.members.is_empty())
            .map(|pool| pool.pool_id)
            .collect();
        pool_ids.sort_unstable();

        let mut selections = Vec::with_capacity(pool_ids.len());
        for pool_id in pool_ids {
            let Some(pool) = guard.pools.get(&pool_id) else {
                continue;
            };
            let mut members = pool.members.clone();
            let active_quests =
                regenerate_pool_members_like_cpp(&mut members, pool.num_active, &mut rng_range);
            selections.push(QuestPoolRegeneratedSelectionLikeCpp {
                pool_id,
                members,
                active_quests,
            });
        }
        selections
    }

    /// Commit staged selections into live memory strictly after the DB transaction commits.
    pub fn apply_regenerated_selections_like_cpp(
        &self,
        selections: &[QuestPoolRegeneratedSelectionLikeCpp],
    ) -> usize {
        if selections.is_empty() {
            return 0;
        }
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let mut applied = 0;
        for selection in selections {
            if let Some(pool) = guard.pools.get_mut(&selection.pool_id) {
                pool.members = selection.members.clone();
                pool.active_quests = selection.active_quests.iter().copied().collect();
                applied += 1;
            }
        }
        applied
    }
}

fn collect_pool_rows_like_cpp(
    quest_store: &QuestStore,
    member_rows: impl IntoIterator<Item = QuestPoolMemberRowLikeCpp>,
    saved_active_rows: impl IntoIterator<Item = QuestPoolSavedActiveRowLikeCpp>,
) -> (
    HashMap<u32, QuestPoolLikeCpp>,
    HashMap<u32, HashSet<u32>>,
    Vec<u32>,
) {
    let mut pools: HashMap<u32, QuestPoolLikeCpp> = HashMap::new();

    for row in member_rows {
        let Some(num_active) = row.num_active else {
            continue;
        };
        let Some(quest) = quest_store.get(row.quest_id) else {
            continue;
        };
        let Some(kind) = QuestPoolKindLikeCpp::from_quest_like_cpp(quest) else {
            continue;
        };

        let pool = pools
            .entry(row.pool_id)
            .or_insert_with(|| QuestPoolLikeCpp {
                pool_id: row.pool_id,
                kind,
                num_active,
                members: Vec::new(),
                active_quests: HashSet::new(),
            });

        let pool_index = row.pool_index as usize;
        if pool_index >= pool.members.len() {
            pool.members.resize_with(pool_index + 1, Vec::new);
        }
        pool.members[pool_index].push(row.quest_id);
    }

    let mut saved_active_by_pool: HashMap<u32, HashSet<u32>> = HashMap::new();
    let mut unknown_pool_ids: BTreeSet<u32> = BTreeSet::new();
    for row in saved_active_rows {
        if pools.contains_key(&row.pool_id) {
            saved_active_by_pool
                .entry(row.pool_id)
                .or_default()
                .insert(row.quest_id);
        } else {
            unknown_pool_ids.insert(row.pool_id);
        }
    }

    (
        pools,
        saved_active_by_pool,
        unknown_pool_ids.into_iter().collect(),
    )
}

fn build_pool_lookup_like_cpp(pools: &HashMap<u32, QuestPoolLikeCpp>) -> HashMap<u32, u32> {
    let mut pool_ids: Vec<u32> = pools.keys().copied().collect();
    pool_ids.sort_unstable();
    let mut pool_lookup = HashMap::new();
    for pool_id in pool_ids {
        if let Some(pool) = pools.get(&pool_id) {
            for quest_id in pool.members.iter().flatten().copied() {
                pool_lookup.entry(quest_id).or_insert(pool_id);
            }
        }
    }
    pool_lookup
}

static GLOBAL_QUEST_POOL_STORE_LIKE_CPP: OnceLock<RwLock<Option<Arc<QuestPoolStoreLikeCpp>>>> =
    OnceLock::new();

/// Install the canonical process-wide [`QuestPoolStoreLikeCpp`] shared between startup,
/// live `WorldSession`s, and periodic Daily/Weekly/Monthly rotation (`World.cpp:3533, 3569, 3608`).
pub fn install_global_quest_pool_store_like_cpp(store: Arc<QuestPoolStoreLikeCpp>) {
    let cell = GLOBAL_QUEST_POOL_STORE_LIKE_CPP.get_or_init(|| RwLock::new(None));
    let mut guard = cell.write().unwrap_or_else(|e| e.into_inner());
    *guard = Some(store);
}

/// Read the canonical process-wide [`QuestPoolStoreLikeCpp`], if installed.
#[must_use]
pub fn global_quest_pool_store_like_cpp() -> Option<Arc<QuestPoolStoreLikeCpp>> {
    let cell = GLOBAL_QUEST_POOL_STORE_LIKE_CPP.get()?;
    let guard = cell.read().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().map(Arc::clone)
}
