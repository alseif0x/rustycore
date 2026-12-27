// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.41 canonical WotLK 3.4.3 `BattlegroundQueue` &
//! `BattlegroundMgr` queue-to-instance matchmaker (`BattlegroundQueue.h/.cpp`,
//! `BattlegroundMgr.h/.cpp`, L16 / #48).
//!
//! Handles:
//! - Faction-balanced Battleground matchmaking (`CheckNormalMatch`) across all 6 WotLK BGs;
//! - Open-instance backfill (`FillPlayersToBG`) when players leave or decline;
//! - C++ 90 s invitation timeout (`INVITE_ACCEPT_WAIT_TIME`) & 20 s reminder (`INVITATION_REMIND_TIME`);
//! - Cross-faction rated Arena MMR matchmaking (`MaxRatingDifference = 150`, `RatingDiscardTimer = 10 min`);
//! - Helper bridging accepted BG invites to [`CharacterBgDataPersistRowLikeCpp`].

use std::collections::{HashMap, HashSet};

use wow_core::{ObjectGuid, Position};
use wow_persistence::CharacterBgDataPersistRowLikeCpp;

use crate::bg_match_tracker::{
    BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BgTeamLikeCpp,
};

/// C++ `INVITE_ACCEPT_WAIT_TIME` (`Battleground.h:131`, 90 seconds).
pub const BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP: u64 = 90_000;
/// C++ `INVITATION_REMIND_TIME` (`Battleground.h:130`, 20 seconds).
pub const BG_INVITATION_REMIND_TIME_MS_LIKE_CPP: u64 = 20_000;
/// C++ default `Arena.MaxRatingDifference` (150 MMR).
pub const ARENA_DEFAULT_MAX_RATING_DIFF_LIKE_CPP: u32 = 150;
/// C++ default `Arena.RatingDiscardTimer` (10 minutes = 600,000 ms).
pub const ARENA_DEFAULT_RATING_DISCARD_MS_LIKE_CPP: u64 = 600_000;

/// Configuration for one Battleground or Arena queue (`BattlegroundQueue::BattlegroundQueueUpdate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgQueueBracketConfigLikeCpp {
    pub map_id: u32,
    pub queue_id: u64,
    pub min_players_per_team: usize,
    pub max_players_per_team: usize,
    pub is_arena: bool,
    pub rated: bool,
    pub max_rating_diff: u32,
    pub rating_discard_ms: u64,
}

impl BgQueueBracketConfigLikeCpp {
    #[must_use]
    pub const fn for_wotlk_bg_map_like_cpp(map_id: u16, queue_id: u64) -> Option<Self> {
        let (min_p, max_p) = match map_id {
            BG_MAP_WARSONG_GULCH_LIKE_CPP => (5, 10),
            BG_MAP_ARATHI_BASIN_LIKE_CPP
            | BG_MAP_EYE_OF_THE_STORM_LIKE_CPP
            | BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP => (8, 15),
            BG_MAP_ALTERAC_VALLEY_LIKE_CPP | BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP => (20, 40),
            _ => return None,
        };
        Some(Self {
            map_id: map_id as u32,
            queue_id,
            min_players_per_team: min_p,
            max_players_per_team: max_p,
            is_arena: false,
            rated: false,
            max_rating_diff: 0,
            rating_discard_ms: 0,
        })
    }

    #[must_use]
    pub const fn for_arena_like_cpp(
        map_id: u32,
        queue_id: u64,
        team_size: usize,
        rated: bool,
    ) -> Self {
        Self {
            map_id,
            queue_id,
            min_players_per_team: team_size,
            max_players_per_team: team_size,
            is_arena: true,
            rated,
            max_rating_diff: ARENA_DEFAULT_MAX_RATING_DIFF_LIKE_CPP,
            rating_discard_ms: ARENA_DEFAULT_RATING_DISCARD_MS_LIKE_CPP,
        }
    }
}

/// One queued solo player or party (`GroupQueueInfo` in `BattlegroundQueue.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgQueuedGroupLikeCpp {
    pub group_queue_id: u64,
    pub map_id: u32,
    pub queue_id: u64,
    pub bracket_id: u8,
    pub team: BgTeamLikeCpp,
    pub members: Vec<ObjectGuid>,
    pub join_time_ms: u64,
    pub is_premade: bool,
    pub arena_mmr: u32,
    pub invited_instance_id: Option<u32>,
    pub invite_expires_ms: Option<u64>,
    pub reminder_sent: bool,
}

/// One open or running Battleground/Arena instance tracked by [`BattlegroundMatchmakerLikeCpp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgActiveInstanceSlotLikeCpp {
    pub instance_id: u32,
    pub map_id: u32,
    pub queue_id: u64,
    pub bracket_id: u8,
    pub max_players_per_team: usize,
    pub is_arena: bool,
    pub alliance_players: Vec<ObjectGuid>,
    pub horde_players: Vec<ObjectGuid>,
    pub alliance_invited: usize,
    pub horde_invited: usize,
    pub open_for_backfill: bool,
}

impl BgActiveInstanceSlotLikeCpp {
    #[must_use]
    pub fn free_slots_for_team(&self, team: BgTeamLikeCpp) -> usize {
        if !self.open_for_backfill {
            return 0;
        }
        let occupied = match team {
            BgTeamLikeCpp::Alliance => self.alliance_players.len() + self.alliance_invited,
            BgTeamLikeCpp::Horde => self.horde_players.len() + self.horde_invited,
        };
        self.max_players_per_team.saturating_sub(occupied)
    }

    fn adjust_invited(&mut self, team: BgTeamLikeCpp, delta: isize) {
        let slot = match team {
            BgTeamLikeCpp::Alliance => &mut self.alliance_invited,
            BgTeamLikeCpp::Horde => &mut self.horde_invited,
        };
        if delta >= 0 {
            *slot = slot.saturating_add(delta as usize);
        } else {
            *slot = slot.saturating_sub(delta.unsigned_abs());
        }
    }
}

/// Invite or reminder event emitted for packet delivery (`SMSG_BATTLEFIELD_STATUS_NEED_CONFIRMATION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgInviteEventLikeCpp {
    pub player_guid: ObjectGuid,
    pub instance_id: u32,
    pub map_id: u32,
    pub queue_id: u64,
    pub team: BgTeamLikeCpp,
    pub join_time_ms: u64,
    pub invite_timeout_ms: u64,
    pub is_reminder: bool,
}

/// Result of one [`BattlegroundMatchmakerLikeCpp::update_queue_like_cpp`] pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BgQueueTickOutcomeLikeCpp {
    pub created_instances: Vec<u32>,
    pub invites: Vec<BgInviteEventLikeCpp>,
    pub expired_players: Vec<ObjectGuid>,
}

/// Canonical `BattlegroundQueue` + `BattlegroundMgr` matchmaker state.
#[derive(Debug, Default)]
pub struct BattlegroundMatchmakerLikeCpp {
    next_group_queue_id: u64,
    next_instance_id: u32,
    pub testing_mode: bool,
    queued_groups: Vec<BgQueuedGroupLikeCpp>,
    instances: HashMap<u32, BgActiveInstanceSlotLikeCpp>,
}

impl BattlegroundMatchmakerLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn instance(&self, instance_id: u32) -> Option<&BgActiveInstanceSlotLikeCpp> {
        self.instances.get(&instance_id)
    }

    #[must_use]
    pub fn queued_group_count(&self) -> usize {
        self.queued_groups.len()
    }

    /// Enqueue a solo player or party (`BattlegroundQueue::AddGroup`).
    /// Deduplicates members already queued for the same `queue_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_group_like_cpp(
        &mut self,
        map_id: u32,
        queue_id: u64,
        bracket_id: u8,
        team: BgTeamLikeCpp,
        members: Vec<ObjectGuid>,
        join_time_ms: u64,
        is_premade: bool,
        arena_mmr: u32,
    ) -> Option<u64> {
        let mut unique = Vec::with_capacity(members.len());
        let mut seen = HashSet::new();
        for guid in members {
            if !guid.is_empty() && seen.insert(guid) {
                unique.push(guid);
            }
        }
        if unique.is_empty() {
            return None;
        }
        let already_queued = self
            .queued_groups
            .iter()
            .any(|g| g.queue_id == queue_id && g.members.iter().any(|m| seen.contains(m)));
        if already_queued {
            return None;
        }

        self.next_group_queue_id = self.next_group_queue_id.wrapping_add(1).max(1);
        let group_queue_id = self.next_group_queue_id;
        self.queued_groups.push(BgQueuedGroupLikeCpp {
            group_queue_id,
            map_id,
            queue_id,
            bracket_id,
            team,
            members: unique,
            join_time_ms,
            is_premade,
            arena_mmr,
            invited_instance_id: None,
            invite_expires_ms: None,
            reminder_sent: false,
        });
        Some(group_queue_id)
    }

    /// Remove one player from waiting or invited queue entries (`BattlegroundQueue::RemovePlayer`).
    /// Frees any reserved invitation slot on the target instance so backfill can fill it.
    pub fn remove_player_like_cpp(&mut self, player_guid: ObjectGuid, queue_id: u64) -> bool {
        let mut removed = false;
        let mut idx = 0;
        while idx < self.queued_groups.len() {
            let matches = self.queued_groups[idx].queue_id == queue_id
                && self.queued_groups[idx].members.contains(&player_guid);
            if !matches {
                idx += 1;
                continue;
            }
            removed = true;
            let team = self.queued_groups[idx].team;
            let invited_inst = self.queued_groups[idx].invited_instance_id;
            self.queued_groups[idx]
                .members
                .retain(|g| *g != player_guid);
            if let Some(inst_id) = invited_inst
                && let Some(inst) = self.instances.get_mut(&inst_id)
            {
                inst.adjust_invited(team, -1);
                if !inst.is_arena {
                    inst.open_for_backfill = true;
                }
            }
            if self.queued_groups[idx].members.is_empty() {
                self.queued_groups.remove(idx);
            } else {
                idx += 1;
            }
        }
        removed
    }

    /// Accept a pending BG/Arena invitation (`WorldSession::HandleBattlefieldPortOpcode`),
    /// moving the player from `*_invited` into the active instance team roster.
    pub fn accept_invite_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        instance_id: u32,
    ) -> Result<BgTeamLikeCpp, &'static str> {
        let pos = self
            .queued_groups
            .iter()
            .position(|g| {
                g.invited_instance_id == Some(instance_id) && g.members.contains(&player_guid)
            })
            .ok_or("no matching pending battleground invitation")?;
        let team = self.queued_groups[pos].team;
        let inst = self
            .instances
            .get_mut(&instance_id)
            .ok_or("target battleground instance missing")?;

        inst.adjust_invited(team, -1);
        let roster = match team {
            BgTeamLikeCpp::Alliance => &mut inst.alliance_players,
            BgTeamLikeCpp::Horde => &mut inst.horde_players,
        };
        if !roster.contains(&player_guid) {
            roster.push(player_guid);
        }

        self.queued_groups[pos]
            .members
            .retain(|g| *g != player_guid);
        if self.queued_groups[pos].members.is_empty() {
            self.queued_groups.remove(pos);
        }
        Ok(team)
    }

    /// Remove a player from an active BG instance and reopen it for backfill (`AddToBGFreeSlotQueue`).
    pub fn mark_player_left_instance_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        instance_id: u32,
    ) -> bool {
        let Some(inst) = self.instances.get_mut(&instance_id) else {
            return false;
        };
        let before = inst.alliance_players.len() + inst.horde_players.len();
        inst.alliance_players.retain(|g| *g != player_guid);
        inst.horde_players.retain(|g| *g != player_guid);
        let removed = inst.alliance_players.len() + inst.horde_players.len() < before;
        if removed && !inst.is_arena {
            inst.open_for_backfill = true;
        }
        removed
    }

    /// Close an instance (e.g. when the match ends) so no further backfills target it.
    pub fn close_instance_like_cpp(&mut self, instance_id: u32) {
        self.instances.remove(&instance_id);
    }

    /// Run one full C++ `BattlegroundQueue::BattlegroundQueueUpdate` pass:
    /// 1. Expire overdue invitations (`>= 90 s`) and emit 20 s reminders;
    /// 2. Backfill existing open BG instances (`FillPlayersToBG`);
    /// 3. Spawn new balanced BG or rated/skirmish Arena instances (`CheckNormalMatch`).
    pub fn update_queue_like_cpp(
        &mut self,
        cfg: BgQueueBracketConfigLikeCpp,
        bracket_id: u8,
        now_ms: u64,
    ) -> BgQueueTickOutcomeLikeCpp {
        let mut outcome = BgQueueTickOutcomeLikeCpp::default();

        // Phase 1: Invitation reminders & expirations (`BGQueueRemoveEvent`).
        let mut idx = 0;
        while idx < self.queued_groups.len() {
            let g = &self.queued_groups[idx];
            if g.queue_id != cfg.queue_id || g.bracket_id != bracket_id {
                idx += 1;
                continue;
            }
            let Some(expires_ms) = g.invite_expires_ms else {
                idx += 1;
                continue;
            };
            let Some(inst_id) = g.invited_instance_id else {
                idx += 1;
                continue;
            };
            if now_ms >= expires_ms {
                let expired = self.queued_groups.remove(idx);
                if let Some(inst) = self.instances.get_mut(&inst_id) {
                    inst.adjust_invited(expired.team, -(expired.members.len() as isize));
                    if !inst.is_arena {
                        inst.open_for_backfill = true;
                    }
                }
                outcome.expired_players.extend(expired.members);
                continue;
            }
            let remind_at = expires_ms.saturating_sub(
                BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP - BG_INVITATION_REMIND_TIME_MS_LIKE_CPP,
            );
            if !g.reminder_sent && now_ms >= remind_at {
                let g_mut = &mut self.queued_groups[idx];
                g_mut.reminder_sent = true;
                let remaining = expires_ms.saturating_sub(now_ms);
                for &player_guid in &g_mut.members {
                    outcome.invites.push(BgInviteEventLikeCpp {
                        player_guid,
                        instance_id: inst_id,
                        map_id: g_mut.map_id,
                        queue_id: g_mut.queue_id,
                        team: g_mut.team,
                        join_time_ms: g_mut.join_time_ms,
                        invite_timeout_ms: remaining,
                        is_reminder: true,
                    });
                }
            }
            idx += 1;
        }

        // Phase 2: Backfill existing open non-arena Battlegrounds (`FillPlayersToBG`).
        if !cfg.is_arena {
            let open_ids: Vec<u32> = self
                .instances
                .values()
                .filter(|inst| {
                    inst.queue_id == cfg.queue_id
                        && inst.bracket_id == bracket_id
                        && inst.open_for_backfill
                        && !inst.is_arena
                })
                .map(|inst| inst.instance_id)
                .collect();

            for inst_id in open_ids {
                self.backfill_instance(inst_id, cfg.queue_id, bracket_id, now_ms, &mut outcome);
            }
        }

        // Phase 3: Create new matches while waiting pools satisfy match criteria.
        let min_per_team = if self.testing_mode {
            1
        } else {
            cfg.min_players_per_team.max(1)
        };
        let max_per_team = cfg.max_players_per_team.max(min_per_team);

        if cfg.is_arena && cfg.rated {
            self.match_rated_arenas(cfg, bracket_id, now_ms, &mut outcome);
        } else {
            self.match_normal_bg_or_skirmish(
                cfg,
                bracket_id,
                min_per_team,
                max_per_team,
                now_ms,
                &mut outcome,
            );
        }

        outcome
    }

    fn invite_group_to_instance(
        &mut self,
        group_idx: usize,
        instance_id: u32,
        assigned_team: BgTeamLikeCpp,
        now_ms: u64,
        outcome: &mut BgQueueTickOutcomeLikeCpp,
    ) {
        let g = &mut self.queued_groups[group_idx];
        g.team = assigned_team;
        g.invited_instance_id = Some(instance_id);
        g.invite_expires_ms = Some(now_ms.saturating_add(BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP));
        g.reminder_sent = false;

        let member_count = g.members.len();
        if let Some(inst) = self.instances.get_mut(&instance_id) {
            inst.adjust_invited(assigned_team, member_count as isize);
        }
        for &player_guid in &g.members {
            outcome.invites.push(BgInviteEventLikeCpp {
                player_guid,
                instance_id,
                map_id: g.map_id,
                queue_id: g.queue_id,
                team: assigned_team,
                join_time_ms: g.join_time_ms,
                invite_timeout_ms: BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP,
                is_reminder: false,
            });
        }
    }

    fn backfill_instance(
        &mut self,
        instance_id: u32,
        queue_id: u64,
        bracket_id: u8,
        now_ms: u64,
        outcome: &mut BgQueueTickOutcomeLikeCpp,
    ) {
        for team in [BgTeamLikeCpp::Alliance, BgTeamLikeCpp::Horde] {
            loop {
                let free = self
                    .instances
                    .get(&instance_id)
                    .map(|i| i.free_slots_for_team(team))
                    .unwrap_or(0);
                if free == 0 {
                    break;
                }
                let next_idx = self.queued_groups.iter().position(|g| {
                    g.queue_id == queue_id
                        && g.bracket_id == bracket_id
                        && g.invited_instance_id.is_none()
                        && g.team == team
                        && g.members.len() <= free
                });
                let Some(g_idx) = next_idx else {
                    break;
                };
                self.invite_group_to_instance(g_idx, instance_id, team, now_ms, outcome);
            }
        }
        if let Some(inst) = self.instances.get_mut(&instance_id)
            && inst.free_slots_for_team(BgTeamLikeCpp::Alliance) == 0
            && inst.free_slots_for_team(BgTeamLikeCpp::Horde) == 0
        {
            inst.open_for_backfill = false;
        }
    }

    fn match_normal_bg_or_skirmish(
        &mut self,
        cfg: BgQueueBracketConfigLikeCpp,
        bracket_id: u8,
        min_per_team: usize,
        max_per_team: usize,
        now_ms: u64,
        outcome: &mut BgQueueTickOutcomeLikeCpp,
    ) {
        loop {
            let mut ali_selected = Vec::new();
            let mut ali_count = 0usize;
            let mut horde_selected = Vec::new();
            let mut horde_count = 0usize;

            for (idx, g) in self.queued_groups.iter().enumerate() {
                if g.queue_id != cfg.queue_id
                    || g.bracket_id != bracket_id
                    || g.invited_instance_id.is_some()
                {
                    continue;
                }
                match g.team {
                    BgTeamLikeCpp::Alliance => {
                        if ali_count + g.members.len() <= max_per_team {
                            ali_count += g.members.len();
                            ali_selected.push(idx);
                        }
                    }
                    BgTeamLikeCpp::Horde => {
                        if horde_count + g.members.len() <= max_per_team {
                            horde_count += g.members.len();
                            horde_selected.push(idx);
                        }
                    }
                }
            }

            if ali_count < min_per_team || horde_count < min_per_team {
                break;
            }

            let inst_id = self.allocate_instance(cfg, bracket_id, max_per_team);
            outcome.created_instances.push(inst_id);
            for g_idx in ali_selected {
                self.invite_group_to_instance(
                    g_idx,
                    inst_id,
                    BgTeamLikeCpp::Alliance,
                    now_ms,
                    outcome,
                );
            }
            for g_idx in horde_selected {
                self.invite_group_to_instance(
                    g_idx,
                    inst_id,
                    BgTeamLikeCpp::Horde,
                    now_ms,
                    outcome,
                );
            }
            if let Some(inst) = self.instances.get_mut(&inst_id)
                && (inst.is_arena
                    || (inst.free_slots_for_team(BgTeamLikeCpp::Alliance) == 0
                        && inst.free_slots_for_team(BgTeamLikeCpp::Horde) == 0))
            {
                inst.open_for_backfill = false;
            }
        }
    }

    fn match_rated_arenas(
        &mut self,
        cfg: BgQueueBracketConfigLikeCpp,
        bracket_id: u8,
        now_ms: u64,
        outcome: &mut BgQueueTickOutcomeLikeCpp,
    ) {
        loop {
            let waiting: Vec<usize> = self
                .queued_groups
                .iter()
                .enumerate()
                .filter(|(_, g)| {
                    g.queue_id == cfg.queue_id
                        && g.bracket_id == bracket_id
                        && g.invited_instance_id.is_none()
                })
                .map(|(idx, _)| idx)
                .collect();
            if waiting.len() < 2 {
                break;
            }

            let mut matched_pair = None;
            'outer: for i in 0..waiting.len() {
                let a = &self.queued_groups[waiting[i]];
                let a_discard = now_ms.saturating_sub(a.join_time_ms) >= cfg.rating_discard_ms;
                for &j_idx in &waiting[(i + 1)..] {
                    let b = &self.queued_groups[j_idx];
                    let b_discard = now_ms.saturating_sub(b.join_time_ms) >= cfg.rating_discard_ms;
                    let diff = a.arena_mmr.abs_diff(b.arena_mmr);
                    if a_discard || b_discard || diff <= cfg.max_rating_diff {
                        matched_pair = Some((waiting[i], j_idx));
                        break 'outer;
                    }
                }
            }

            let Some((idx_a, idx_b)) = matched_pair else {
                break;
            };
            let inst_id = self.allocate_instance(cfg, bracket_id, cfg.max_players_per_team);
            outcome.created_instances.push(inst_id);
            self.invite_group_to_instance(idx_a, inst_id, BgTeamLikeCpp::Alliance, now_ms, outcome);
            self.invite_group_to_instance(idx_b, inst_id, BgTeamLikeCpp::Horde, now_ms, outcome);
            if let Some(inst) = self.instances.get_mut(&inst_id) {
                inst.open_for_backfill = false;
            }
        }
    }

    fn allocate_instance(
        &mut self,
        cfg: BgQueueBracketConfigLikeCpp,
        bracket_id: u8,
        max_players_per_team: usize,
    ) -> u32 {
        self.next_instance_id = self.next_instance_id.wrapping_add(1).max(1);
        let instance_id = self.next_instance_id;
        self.instances.insert(
            instance_id,
            BgActiveInstanceSlotLikeCpp {
                instance_id,
                map_id: cfg.map_id,
                queue_id: cfg.queue_id,
                bracket_id,
                max_players_per_team,
                is_arena: cfg.is_arena,
                alliance_players: Vec::new(),
                horde_players: Vec::new(),
                alliance_invited: 0,
                horde_invited: 0,
                open_for_backfill: !cfg.is_arena,
            },
        );
        instance_id
    }
}

/// Build a canonical [`CharacterBgDataPersistRowLikeCpp`] when a player accepts a
/// Battleground/Arena invitation so `character_battleground_data` persists their exact
/// return coordinates (`Player::SetBattlegroundEntryPoint` + `SaveBattlegroundData`).
#[must_use]
pub fn build_bg_data_persist_row_like_cpp(
    player_guid: ObjectGuid,
    instance_id: u32,
    team: BgTeamLikeCpp,
    entry_map_id: u16,
    entry_pos: Position,
    queue_id: u64,
    mount_spell: u32,
) -> CharacterBgDataPersistRowLikeCpp {
    let team_id: u16 = match team {
        BgTeamLikeCpp::Alliance => 469,
        BgTeamLikeCpp::Horde => 67,
    };
    CharacterBgDataPersistRowLikeCpp {
        guid_low: player_guid.counter() as u64,
        instance_id,
        team: team_id,
        join_x: entry_pos.x,
        join_y: entry_pos.y,
        join_z: entry_pos.z,
        join_o: entry_pos.orientation,
        join_map_id: entry_map_id,
        taxi_start: 0,
        taxi_end: 0,
        mount_spell,
        queue_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bg_matchmaker_balances_teams_backfills_leavers_and_expires_invites_like_cpp() {
        let mut mm = BattlegroundMatchmakerLikeCpp::new();
        let cfg = BgQueueBracketConfigLikeCpp {
            min_players_per_team: 2,
            max_players_per_team: 3,
            ..BgQueueBracketConfigLikeCpp::for_wotlk_bg_map_like_cpp(
                BG_MAP_WARSONG_GULCH_LIKE_CPP,
                10,
            )
            .unwrap()
        };

        let a1 = ObjectGuid::create_player(1, 1);
        let a2 = ObjectGuid::create_player(1, 2);
        let a3 = ObjectGuid::create_player(1, 3);
        let h1 = ObjectGuid::create_player(1, 4);
        let h2 = ObjectGuid::create_player(1, 5);

        // 2 Alliance + 1 Horde -> not enough yet.
        mm.enqueue_group_like_cpp(
            cfg.map_id,
            10,
            7,
            BgTeamLikeCpp::Alliance,
            vec![a1, a2],
            1000,
            false,
            0,
        );
        mm.enqueue_group_like_cpp(
            cfg.map_id,
            10,
            7,
            BgTeamLikeCpp::Horde,
            vec![h1],
            1000,
            false,
            0,
        );
        assert!(
            mm.update_queue_like_cpp(cfg, 7, 1500)
                .created_instances
                .is_empty()
        );

        // 2nd Horde joins -> creates WSG instance & invites all 4 players.
        mm.enqueue_group_like_cpp(
            cfg.map_id,
            10,
            7,
            BgTeamLikeCpp::Horde,
            vec![h2],
            2000,
            false,
            0,
        );
        let tick1 = mm.update_queue_like_cpp(cfg, 7, 2000);
        assert_eq!(tick1.created_instances.len(), 1);
        let inst_id = tick1.created_instances[0];
        assert_eq!(tick1.invites.len(), 4);

        // a1, h1, h2 accept; a2 ignores invite.
        assert_eq!(
            mm.accept_invite_like_cpp(a1, inst_id).unwrap(),
            BgTeamLikeCpp::Alliance
        );
        assert_eq!(
            mm.accept_invite_like_cpp(h1, inst_id).unwrap(),
            BgTeamLikeCpp::Horde
        );
        assert_eq!(
            mm.accept_invite_like_cpp(h2, inst_id).unwrap(),
            BgTeamLikeCpp::Horde
        );

        // Verify persistence row builder captures exact return coordinates & team ID.
        let bg_row = build_bg_data_persist_row_like_cpp(
            a1,
            inst_id,
            BgTeamLikeCpp::Alliance,
            571,
            Position::new(5804.0, 624.0, 647.0, 1.5),
            10,
            0,
        );
        assert_eq!(bg_row.team, 469);
        assert_eq!(bg_row.join_map_id, 571);
        assert_eq!(bg_row.instance_id, inst_id);

        // At +20s -> reminder sent once to a2 (still pending).
        let remind_tick = mm.update_queue_like_cpp(cfg, 7, 22_000);
        assert_eq!(remind_tick.invites.len(), 1);
        assert!(remind_tick.invites[0].is_reminder);
        assert_eq!(remind_tick.invites[0].player_guid, a2);

        // New Alliance player a3 queues while match is open -> immediately backfilled!
        mm.enqueue_group_like_cpp(
            cfg.map_id,
            10,
            7,
            BgTeamLikeCpp::Alliance,
            vec![a3],
            30_000,
            false,
            0,
        );
        let backfill = mm.update_queue_like_cpp(cfg, 7, 30_000);
        assert_eq!(backfill.invites.len(), 1);
        assert_eq!(backfill.invites[0].player_guid, a3);
        assert_eq!(backfill.invites[0].instance_id, inst_id);

        // At +90s (92_000ms) -> a2's invite expires & frees slot.
        let expire_tick = mm.update_queue_like_cpp(cfg, 7, 92_000);
        assert_eq!(expire_tick.expired_players, vec![a2]);
    }

    #[test]
    fn rated_arena_matchmaker_respects_mmr_window_and_discard_timer_like_cpp() {
        let mut mm = BattlegroundMatchmakerLikeCpp::new();
        let cfg = BgQueueBracketConfigLikeCpp::for_arena_like_cpp(559, 99, 2, true);

        let t1_a = ObjectGuid::create_player(1, 10);
        let t1_b = ObjectGuid::create_player(1, 11);
        let t2_a = ObjectGuid::create_player(1, 20);
        let t2_b = ObjectGuid::create_player(1, 21);

        // Team 1 (1500 MMR) and Team 2 (1900 MMR, diff=400 > 150) do NOT match immediately.
        mm.enqueue_group_like_cpp(
            559,
            99,
            0,
            BgTeamLikeCpp::Alliance,
            vec![t1_a, t1_b],
            1_000,
            true,
            1500,
        );
        mm.enqueue_group_like_cpp(
            559,
            99,
            0,
            BgTeamLikeCpp::Alliance,
            vec![t2_a, t2_b],
            1_000,
            true,
            1900,
        );
        assert!(
            mm.update_queue_like_cpp(cfg, 0, 5_000)
                .created_instances
                .is_empty()
        );

        // After RatingDiscardTimer (10 min = 600_000ms), they match cross-faction cleanly!
        let matched = mm.update_queue_like_cpp(cfg, 0, 601_000);
        assert_eq!(matched.created_instances.len(), 1);
        assert_eq!(matched.invites.len(), 4);
    }
}
