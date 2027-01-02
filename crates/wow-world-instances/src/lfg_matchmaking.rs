// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ `LFGQueue::FindGroups` / `LFGQueue::CheckCompatibility` unit-based matchmaking
//! (`LFGQueue.cpp:288-580`, `LFGMgr.cpp:1922, 2059`):
//! - Strict same-faction queue partitioning (`Team::Alliance` vs `Team::Horde`).
//! - Atomic premade party preservation (premade parties are never split or partially dropped).
//! - At most one active `is_continue` backfill LFG group per proposal (`numLfgGroups <= 1`).
//! - Social ignore exclusion (`LFGMgr::HasIgnore`) and exact 1-Tank / 1-Healer / 3-DPS role check.
//! - Uniform random dungeon selection across the intersection of compatible dungeon slots
//!   (`Trinity::Containers::SelectRandomContainerElement(proposalDungeons)`).

use std::collections::HashMap;

use wow_constants::Team;
use wow_core::ObjectGuid;
use wow_data::{LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp};

use crate::lfg_manager::{
    LFG_ROLE_ANY_COMBAT_LIKE_CPP, LfgActiveDungeonRunLikeCpp, LfgPlayerQueueState,
    LfgQueueManagerLikeCpp, LfgStateLikeCpp,
};
use crate::lfg_social_ignore::{
    LfgSocialIgnoreSnapshotLikeCpp, players_mutually_ignore_like_cpp,
    select_compatible_five_man_like_cpp,
};

#[derive(Debug, Clone)]
struct LfgQueueUnitLikeCpp {
    unit_id: ObjectGuid,
    group_guid: Option<ObjectGuid>,
    is_backfill: bool,
    team: Option<Team>,
    earliest_ticket_id: u32,
    members: Vec<(ObjectGuid, u8)>,
    slots: Vec<u32>,
}

/// Matched 5-player proposal ready to be installed in [`crate::lfg_manager::LfgQueueManagerLikeCpp`].
#[derive(Debug, Clone)]
pub(crate) struct MatchedLfgProposalLikeCpp {
    pub slot: u32,
    pub backfill_group_guid: Option<ObjectGuid>,
    pub players: Vec<(ObjectGuid, u8, Option<bool>)>,
}

fn intersect_sorted_slots(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out
}

fn normalize_slots(slots: &[u32]) -> Vec<u32> {
    let mut out = slots.to_vec();
    out.sort_unstable();
    out.dedup();
    out
}

fn collect_atomic_queue_units_like_cpp(
    players: &HashMap<ObjectGuid, LfgPlayerQueueState>,
) -> Vec<LfgQueueUnitLikeCpp> {
    let mut grouped_all: HashMap<ObjectGuid, Vec<(ObjectGuid, &LfgPlayerQueueState)>> =
        HashMap::new();
    let mut units = Vec::new();

    for (&guid, st) in players {
        if let Some(gg) = st.group_guid {
            grouped_all.entry(gg).or_default().push((guid, st));
        } else if st.state == LfgStateLikeCpp::Queued && st.proposal_id.is_none() {
            let slots = normalize_slots(&st.slots);
            if !slots.is_empty() {
                units.push(LfgQueueUnitLikeCpp {
                    unit_id: guid,
                    group_guid: None,
                    is_backfill: false,
                    team: st.team,
                    earliest_ticket_id: st.ticket.id,
                    members: vec![(guid, st.roles)],
                    slots,
                });
            }
        }
    }

    for (gg, group_entries) in grouped_all {
        // Keep premade/backfill parties strictly atomic: every known member of the group
        // must be in `Queued` state without an active proposal, and within the 5-man cap.
        if group_entries.is_empty()
            || group_entries.len() > 5
            || !group_entries
                .iter()
                .all(|(_, st)| st.state == LfgStateLikeCpp::Queued && st.proposal_id.is_none())
        {
            continue;
        }
        // Reject mixed-faction premades defensively.
        let mut unit_team: Option<Team> = None;
        let mut mixed_team = false;
        for (_, st) in &group_entries {
            if let Some(t) = st.team {
                if let Some(prev) = unit_team {
                    if prev != t {
                        mixed_team = true;
                        break;
                    }
                } else {
                    unit_team = Some(t);
                }
            }
        }
        if mixed_team {
            continue;
        }
        let mut common_slots: Option<Vec<u32>> = None;
        let mut earliest_ticket_id = u32::MAX;
        let mut is_backfill = false;
        let mut members = Vec::with_capacity(group_entries.len());
        for (guid, st) in group_entries {
            let member_slots = normalize_slots(&st.slots);
            common_slots = Some(match common_slots {
                None => member_slots,
                Some(prev) => intersect_sorted_slots(&prev, &member_slots),
            });
            earliest_ticket_id = earliest_ticket_id.min(st.ticket.id);
            if st.old_state == LfgStateLikeCpp::Dungeon {
                is_backfill = true;
            }
            members.push((guid, st.roles));
        }
        let slots = common_slots.unwrap_or_default();
        if slots.is_empty() {
            continue;
        }
        members.sort_unstable_by_key(|&(g, _)| g);
        units.push(LfgQueueUnitLikeCpp {
            unit_id: gg,
            group_guid: Some(gg),
            is_backfill,
            team: unit_team,
            earliest_ticket_id,
            members,
            slots,
        });
    }

    // Prioritize active backfill LFG groups, then FIFO queue order (`earliest_ticket_id`),
    // breaking ties deterministically by `unit_id`.
    units.sort_unstable_by_key(|u| (!u.is_backfill, u.earliest_ticket_id, u.unit_id));
    units
}

fn units_ignore_conflict(
    social_ignores: &HashMap<ObjectGuid, LfgSocialIgnoreSnapshotLikeCpp>,
    chosen_members: &[(ObjectGuid, u8, bool)],
    candidate: &LfgQueueUnitLikeCpp,
) -> bool {
    for &(cg, _) in &candidate.members {
        for &(pg, _, _) in chosen_members {
            if pg == cg || players_mutually_ignore_like_cpp(social_ignores, pg, cg) {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn search_compatible_units(
    units: &[&LfgQueueUnitLikeCpp],
    start_idx: usize,
    social_ignores: &HashMap<ObjectGuid, LfgSocialIgnoreSnapshotLikeCpp>,
    chosen_members: &mut Vec<(ObjectGuid, u8, bool)>,
    chosen_bf_group: Option<ObjectGuid>,
    common_slots: &[u32],
    require_bf: bool,
) -> Option<(Vec<u32>, Option<ObjectGuid>, [(ObjectGuid, u8, bool); 5])> {
    if chosen_members.len() == 5 {
        if require_bf && chosen_bf_group.is_none() {
            return None;
        }
        let mut pool = chosen_members.clone();
        pool.sort_unstable_by_key(|&(g, r, is_bf)| {
            (!is_bf, (r & LFG_ROLE_ANY_COMBAT_LIKE_CPP).count_ones(), g)
        });
        let bf_count = chosen_bf_group.map(|_| pool.iter().filter(|&&(_, _, bf)| bf).count());
        let assigned = select_compatible_five_man_like_cpp(social_ignores, &pool, bf_count)?;
        return Some((common_slots.to_vec(), chosen_bf_group, assigned));
    }

    let remaining_needed = 5 - chosen_members.len();
    for idx in start_idx..units.len() {
        let unit = units[idx];
        if unit.members.len() > remaining_needed {
            continue;
        }
        if unit.is_backfill && chosen_bf_group.is_some() {
            continue;
        }
        if !require_bf && unit.is_backfill {
            continue;
        }
        // A backfill group alone cannot be a 5-man match (C++ requires at least 1 newcomer).
        if unit.is_backfill && unit.members.len() >= 5 {
            continue;
        }
        let next_slots = if chosen_members.is_empty() {
            unit.slots.clone()
        } else {
            intersect_sorted_slots(common_slots, &unit.slots)
        };
        if next_slots.is_empty() {
            continue;
        }
        if units_ignore_conflict(social_ignores, chosen_members, unit) {
            continue;
        }
        let prev_len = chosen_members.len();
        for &(g, r) in &unit.members {
            chosen_members.push((g, r, unit.is_backfill));
        }
        let next_bf = if unit.is_backfill {
            unit.group_guid
        } else {
            chosen_bf_group
        };
        if let Some(found) = search_compatible_units(
            units,
            idx + 1,
            social_ignores,
            chosen_members,
            next_bf,
            &next_slots,
            require_bf,
        ) {
            return Some(found);
        }
        chosen_members.truncate(prev_len);
    }
    None
}

/// Find a compatible 5-player proposal respecting faction isolation, atomic premade party
/// preservation, single-backfill constraint, social ignores, role composition, and randomized
/// dungeon selection across all mutually eligible dungeon slots.
pub(crate) fn find_compatible_proposal_like_cpp<F>(
    players: &HashMap<ObjectGuid, LfgPlayerQueueState>,
    social_ignores: &HashMap<ObjectGuid, LfgSocialIgnoreSnapshotLikeCpp>,
    pick_dungeon_index: F,
) -> Option<MatchedLfgProposalLikeCpp>
where
    F: FnOnce(usize) -> usize,
{
    let units = collect_atomic_queue_units_like_cpp(players);
    if units.is_empty() {
        return None;
    }

    // Strict same-faction queue partitioning (`LFGMgr::QueuesStore` keyed by `Team`):
    // Alliance, Horde, and unspecified legacy-test queues NEVER mix.
    let buckets: [Option<Team>; 3] = [Some(Team::Alliance), Some(Team::Horde), None];
    for team_bucket in buckets {
        let bucket_units: Vec<&LfgQueueUnitLikeCpp> =
            units.iter().filter(|u| u.team == team_bucket).collect();
        let total_players: usize = bucket_units.iter().map(|u| u.members.len()).sum();
        if total_players < 5 {
            continue;
        }

        let has_backfill = bucket_units.iter().any(|u| u.is_backfill);
        let mut chosen = Vec::with_capacity(5);
        // Try backfill matches first (matching C++ priority), then pure new 5-man groups.
        let found = if has_backfill {
            search_compatible_units(
                &bucket_units,
                0,
                social_ignores,
                &mut chosen,
                None,
                &[],
                true,
            )
            .or_else(|| {
                chosen.clear();
                search_compatible_units(
                    &bucket_units,
                    0,
                    social_ignores,
                    &mut chosen,
                    None,
                    &[],
                    false,
                )
            })
        } else {
            search_compatible_units(
                &bucket_units,
                0,
                social_ignores,
                &mut chosen,
                None,
                &[],
                false,
            )
        };

        if let Some((common_slots, backfill_group_guid, assigned)) = found {
            if common_slots.is_empty() {
                continue;
            }
            let idx = pick_dungeon_index(common_slots.len()) % common_slots.len();
            let slot = common_slots[idx];
            let is_new = backfill_group_guid.is_none();
            let players = assigned
                .into_iter()
                .map(|(g, r, is_bf)| (g, r, (!is_new && is_bf).then_some(true)))
                .collect();
            return Some(MatchedLfgProposalLikeCpp {
                slot,
                backfill_group_guid,
                players,
            });
        }
    }
    None
}

impl LfgQueueManagerLikeCpp {
    fn alloc_run_group_guid(&mut self) -> ObjectGuid {
        self.next_run_group_id = self.next_run_group_id.wrapping_add(1).max(1);
        ObjectGuid::create_group(0x4000_0000_u64.wrapping_add(self.next_run_group_id))
    }

    /// Resolve an accepted LFG proposal (`LFG_PROPOSAL_SUCCESS`) into an active dungeon run via
    /// [`Self::start_dungeon_run_like_cpp`], choosing a uniform random candidate for random queues
    /// (`LFGQueue::CheckCompatibility`, `LFGQueue.cpp:545`).
    pub fn start_run_for_accepted_proposal_like_cpp(
        &mut self,
        slot: u32,
        players: &[(ObjectGuid, u8, Option<bool>)],
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
    ) -> Option<ObjectGuid> {
        self.start_run_for_accepted_proposal_ex_like_cpp(
            slot,
            None,
            true,
            players,
            lfg_dungeons,
            |len| rand::Rng::gen_range(&mut rand::thread_rng(), 0..len),
        )
    }

    /// Backfill-aware variant of [`Self::start_run_for_accepted_proposal_like_cpp`] honoring
    /// `proposal.group` & `proposal.isNew` (`LFGMgr::MakeNewGroup`, `LFGMgr.cpp:945-1036`).
    pub fn start_run_for_accepted_proposal_ex_like_cpp<F>(
        &mut self,
        slot: u32,
        proposal_group_guid: Option<ObjectGuid>,
        is_new: bool,
        players: &[(ObjectGuid, u8, Option<bool>)],
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
        pick_index: F,
    ) -> Option<ObjectGuid>
    where
        F: FnOnce(usize) -> usize,
    {
        if players.is_empty() {
            return None;
        }
        let queued_id = slot & 0x00FF_FFFF;
        let entry = lfg_dungeons.get(queued_id)?;
        let (random_dungeon_id, actual_dungeon_id) = if entry.type_id == LFG_TYPE_RANDOM_LIKE_CPP {
            if entry.group == 0 {
                return None;
            }
            let candidates = lfg_dungeons.dungeons_by_random_like_cpp(queued_id);
            if candidates.is_empty() {
                return None;
            }
            let idx = pick_index(candidates.len()) % candidates.len();
            let actual = *candidates.iter().nth(idx)?;
            (queued_id, actual)
        } else {
            (queued_id, queued_id)
        };
        let first_group = players
            .first()
            .and_then(|(g, _, _)| self.players.get(g).and_then(|p| p.group_guid));
        let group_guid = if !is_new && let Some(gg) = proposal_group_guid {
            gg
        } else {
            match first_group {
                Some(gg)
                    if players.iter().all(|(g, _, _)| {
                        self.players.get(g).and_then(|p| p.group_guid) == Some(gg)
                    }) =>
                {
                    gg
                }
                _ => self.alloc_run_group_guid(),
            }
        };
        let new_selected: Vec<(ObjectGuid, u8, u32)> = players
            .iter()
            .map(|(g, _, _)| {
                let size = self.players.get(g).map_or(0, |p| p.party_size_at_join);
                let sel = self
                    .get_selected_dungeons_like_cpp(*g)
                    .first()
                    .copied()
                    .map_or(random_dungeon_id, |s| s & 0x00FF_FFFF);
                (*g, size, sel)
            })
            .collect();
        for (g, _, _) in players {
            if let Some(p) = self.players.get_mut(g) {
                p.group_guid = Some(group_guid);
                p.state = LfgStateLikeCpp::Dungeon;
                p.old_state = LfgStateLikeCpp::Dungeon;
                p.proposal_id = None;
            }
        }
        if !is_new && let Some(run) = self.active_runs.get_mut(&group_guid) {
            for (g, size, sel) in new_selected {
                if !run.participants.iter().any(|&(existing, _)| existing == g) {
                    run.participants.push((g, size));
                }
                run.participant_selected_dungeons.entry(g).or_insert(sel);
            }
        } else {
            let participants = new_selected.iter().map(|&(g, s, _)| (g, s)).collect();
            let participant_selected_dungeons =
                new_selected.iter().map(|&(g, _, sel)| (g, sel)).collect();
            self.active_runs.insert(
                group_guid,
                LfgActiveDungeonRunLikeCpp {
                    group_guid,
                    random_dungeon_id,
                    actual_dungeon_id,
                    participants,
                    participant_selected_dungeons,
                    rewarded: false,
                },
            );
        }
        Some(group_guid)
    }

    /// Deterministic-picker variant of [`Self::start_run_for_accepted_proposal_like_cpp`].
    pub fn start_run_for_accepted_proposal_with_picker_like_cpp<F>(
        &mut self,
        slot: u32,
        players: &[(ObjectGuid, u8, Option<bool>)],
        lfg_dungeons: &LfgDungeonStoreLikeCpp,
        pick_index: F,
    ) -> Option<ObjectGuid>
    where
        F: FnOnce(usize) -> usize,
    {
        self.start_run_for_accepted_proposal_ex_like_cpp(
            slot,
            None,
            true,
            players,
            lfg_dungeons,
            pick_index,
        )
    }

    /// Look up the `group_guid` of an active (unrewarded) LFG run containing `player_guid`.
    #[must_use]
    pub fn active_run_group_guid_for_player_like_cpp(
        &self,
        player_guid: ObjectGuid,
    ) -> Option<ObjectGuid> {
        self.active_runs.values().find_map(|run| {
            (!run.rewarded && run.participants.iter().any(|&(g, _)| g == player_guid))
                .then_some(run.group_guid)
        })
    }

    /// Register an active LFG dungeon run for `group_guid` so `RewardDungeonDoneFor`
    /// knows the random dungeon queue entry, concrete dungeon ID, and join party sizes.
    pub fn start_dungeon_run_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
        random_dungeon_id: u32,
        actual_dungeon_id: u32,
        participants: Vec<(ObjectGuid, u8)>,
    ) {
        self.active_runs.insert(
            group_guid,
            LfgActiveDungeonRunLikeCpp {
                group_guid,
                random_dungeon_id,
                actual_dungeon_id,
                participants,
                participant_selected_dungeons: HashMap::new(),
                rewarded: false,
            },
        );
    }

    #[must_use]
    pub fn active_dungeon_run_like_cpp(
        &self,
        group_guid: ObjectGuid,
    ) -> Option<&LfgActiveDungeonRunLikeCpp> {
        self.active_runs.get(&group_guid)
    }

    /// Atomically claim the end-of-dungeon reward once per LFG run (`LFG_STATE_FINISHED_DUNGEON`).
    pub fn claim_dungeon_run_reward_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
    ) -> Option<LfgActiveDungeonRunLikeCpp> {
        let run = self.active_runs.get_mut(&group_guid)?;
        if run.rewarded {
            return None;
        }
        run.rewarded = true;
        let snapshot = run.clone();
        for &(player_guid, _) in &snapshot.participants {
            if let Some(player_state) = self.players.get_mut(&player_guid) {
                player_state.state = LfgStateLikeCpp::FinishedDungeon;
            }
        }
        Some(snapshot)
    }

    pub fn clear_dungeon_run_like_cpp(
        &mut self,
        group_guid: ObjectGuid,
    ) -> Option<LfgActiveDungeonRunLikeCpp> {
        self.active_runs.remove(&group_guid)
    }
}
