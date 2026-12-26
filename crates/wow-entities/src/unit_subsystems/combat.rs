// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit combat subsystem.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatReferenceState {
    pub pvp: bool,
    pub suppressed_for_owner: bool,
    pub timeout_ms: Option<u32>,
}

impl CombatReferenceState {
    pub const fn pve() -> Self {
        Self {
            pvp: false,
            suppressed_for_owner: false,
            timeout_ms: None,
        }
    }

    pub const fn pvp() -> Self {
        Self {
            pvp: true,
            suppressed_for_owner: false,
            timeout_ms: Some(PVP_COMBAT_TIMEOUT_MS),
        }
    }

    pub fn refresh(&mut self) {
        self.suppressed_for_owner = false;
        if self.pvp {
            self.timeout_ms = Some(PVP_COMBAT_TIMEOUT_MS);
        }
    }

    pub fn suppress_for_owner(&mut self) {
        self.suppressed_for_owner = true;
    }

    pub fn update_pvp_timer(&mut self, diff_ms: u32) -> bool {
        if !self.pvp {
            return true;
        }
        let Some(timer) = self.timeout_ms.as_mut() else {
            return true;
        };
        if *timer <= diff_ms {
            return false;
        }
        *timer -= diff_ms;
        true
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CombatBeginContextLikeCpp {
    pub same_unit: bool,
    pub attacker_in_world: bool,
    pub victim_in_world: bool,
    pub attacker_alive: bool,
    pub victim_alive: bool,
    pub same_map: bool,
    pub same_phase: bool,
    pub attacker_unit_state: u32,
    pub victim_unit_state: u32,
    pub attacker_combat_disallowed: bool,
    pub victim_combat_disallowed: bool,
    pub relation_represented: bool,
    pub attacker_is_friendly_to_victim: bool,
    pub victim_is_friendly_to_attacker: bool,
    pub attacker_or_owner_player_is_game_master: bool,
    pub victim_or_owner_player_is_game_master: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CombatSubsystem {
    pub threat: HashMap<ObjectGuid, f32>,
    pub threat_refs: HashMap<ObjectGuid, ThreatReferenceState>,
    pub threatened_by_me: HashMap<ObjectGuid, ThreatReferenceState>,
    pub current_victim_guid: Option<ObjectGuid>,
    pub fixate_guid: Option<ObjectGuid>,
    pub owner_can_have_threat_list: bool,
    pub need_client_update: bool,
    pub threat_update_timer_ms: u32,
    pub pve_refs: HashMap<ObjectGuid, CombatReferenceState>,
    pub pvp_refs: HashMap<ObjectGuid, CombatReferenceState>,
    pub attackers: HashSet<ObjectGuid>,
    pub attacking_guid: Option<ObjectGuid>,
    pub last_damaged_target_guid: Option<ObjectGuid>,
    pub extra_attacks_targets: HashMap<ObjectGuid, u32>,
    pub combat_disallowed: bool,
    /// C++ `AddThreat` lets only the target that caused new threat leave
    /// `ONLINE_STATE_SUPPRESSED` once its suppressing condition has cleared.
    pub(super) pending_suppressed_threat_like_cpp: HashMap<ObjectGuid, f32>,
    /// C++ `TauntUpdate` calls `EvaluateSuppressed(true)` for every reference.
    pub(super) reevaluate_all_suppressed_like_cpp: bool,
    /// C++ `ThreatManager::_redirectRegistry`: `(spell_id -> [(victim, pct)])`
    /// (`ThreatManager.h:158`, `ThreatManager.cpp:783-809`).
    pub(super) redirect_registry_like_cpp: std::collections::BTreeMap<i32, Vec<(ObjectGuid, u32)>>,
    /// C++ `ThreatManager::_redirectInfo`: flattened `(victim, pct)` capped at 100% total
    /// (`ThreatManager.cpp:896-913`).
    pub(super) redirect_info_like_cpp: Vec<(ObjectGuid, u32)>,
    /// Queued `SMSG_THREAT_REMOVE` targets emitted on `ClearThreat` / `UpdateOffline`.
    pub(super) pending_threat_removes_like_cpp: Vec<ObjectGuid>,
    /// Queued `SMSG_THREAT_CLEAR` (`CONNECTION_TYPE_REALM`) flag emitted when a non-empty
    /// threat list is cleared (`ClearAllThreat`, evade, death).
    pub(super) pending_threat_clear_like_cpp: bool,
    /// Queued immediate `SMSG_HIGHEST_THREAT_UPDATE` flag when `current_victim_guid` changes.
    pub(super) pending_highest_threat_broadcast_like_cpp: bool,
}

/// Drained threat wire-sync actions for one creature (`ThreatManager.cpp:211-222, 571-584, 811-856`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingCombatThreatSyncLikeCpp {
    /// Emit `SMSG_THREAT_CLEAR` on `CONNECTION_TYPE_REALM`. Supersedes updates/removes.
    pub threat_clear: bool,
    /// Emit `SMSG_THREAT_REMOVE` on `CONNECTION_TYPE_INSTANCE` for each removed/offline GUID.
    pub threat_removes: Vec<ObjectGuid>,
    /// Emit `SMSG_HIGHEST_THREAT_UPDATE` (when `Some((highest_guid, list))`) on `INSTANCE`.
    pub highest_threat_update: Option<(ObjectGuid, Vec<(ObjectGuid, f32)>)>,
    /// Emit `SMSG_THREAT_UPDATE` (when `Some(list)`) on `INSTANCE`.
    pub threat_update: Option<Vec<(ObjectGuid, f32)>>,
}

impl PendingCombatThreatSyncLikeCpp {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.threat_clear
            && self.threat_removes.is_empty()
            && self.highest_threat_update.is_none()
            && self.threat_update.is_none()
    }
}

impl CombatSubsystem {
    pub fn can_begin_combat_like_cpp(context: CombatBeginContextLikeCpp) -> bool {
        if context.same_unit {
            return false;
        }
        if !context.attacker_in_world || !context.victim_in_world {
            return false;
        }
        if !context.attacker_alive || !context.victim_alive {
            return false;
        }
        if !context.same_map {
            return false;
        }
        if !context.same_phase {
            return false;
        }
        if context.attacker_unit_state & UnitState::EVADE.bits() != 0
            || context.victim_unit_state & UnitState::EVADE.bits() != 0
        {
            return false;
        }
        if context.attacker_unit_state & UnitState::IN_FLIGHT.bits() != 0
            || context.victim_unit_state & UnitState::IN_FLIGHT.bits() != 0
        {
            return false;
        }
        if context.attacker_combat_disallowed || context.victim_combat_disallowed {
            return false;
        }
        if context.relation_represented
            && (context.attacker_is_friendly_to_victim || context.victim_is_friendly_to_attacker)
        {
            return false;
        }
        if context.attacker_or_owner_player_is_game_master
            || context.victim_or_owner_player_is_game_master
        {
            return false;
        }
        true
    }

    pub fn initialize_threat_list_capability(&mut self, can_have_threat_list: bool) {
        self.owner_can_have_threat_list = can_have_threat_list;
    }

    pub fn add_threat(&mut self, target: ObjectGuid, amount: f32) -> f32 {
        // C++ ThreatManager::AddThreat is a no-op for owners which cannot
        // own a threat list (triggers, pets, totems, minions and guardians),
        // but it still establishes the owner's combat reference.
        if !self.owner_can_have_threat_list {
            self.set_in_combat_with(target, false, false);
            return 0.0;
        }
        let threat_ref = self.threat_refs.entry(target).or_insert_with(|| {
            let mut threat_ref = ThreatReferenceState::default();
            threat_ref.set_online_state(ThreatOnlineState::Online);
            threat_ref
        });
        if threat_ref.is_suppressed() {
            *self
                .pending_suppressed_threat_like_cpp
                .entry(target)
                .or_default() += amount;
        } else {
            // C++ ThreatReference::AddThreat continues accumulating the base
            // value while an otherwise valid reference is temporarily
            // offline. Offline only excludes it from victim selection.
            threat_ref.add_threat(amount);
        }
        let value = threat_ref.threat();
        self.threat.insert(target, value);
        self.need_client_update = true;
        if self.current_victim_guid.is_none() && threat_ref.is_available() {
            self.current_victim_guid = Some(target);
            self.pending_highest_threat_broadcast_like_cpp = true;
        }
        value
    }

    pub fn request_taunt_suppression_reevaluation_like_cpp(&mut self) {
        self.reevaluate_all_suppressed_like_cpp = true;
    }

    pub fn take_suppressed_reactivation_requests_like_cpp(
        &mut self,
    ) -> (bool, HashMap<ObjectGuid, f32>) {
        (
            std::mem::take(&mut self.reevaluate_all_suppressed_like_cpp),
            std::mem::take(&mut self.pending_suppressed_threat_like_cpp),
        )
    }

    pub fn set_threat(&mut self, target: ObjectGuid, value: f32) {
        let threat_ref = self.threat_refs.entry(target).or_insert_with(|| {
            let mut threat_ref = ThreatReferenceState::default();
            threat_ref.set_online_state(ThreatOnlineState::Online);
            threat_ref
        });
        threat_ref.base_amount = value.max(0.0);
        self.threat.insert(target, threat_ref.threat());
        self.need_client_update = true;
    }

    pub fn threat_value(&self, target: ObjectGuid) -> Option<f32> {
        self.threat_ref(target).map(ThreatReferenceState::threat)
    }

    pub fn remove_threat(&mut self, target: ObjectGuid) -> Option<f32> {
        let removed = self.threat_refs.remove(&target).map(|state| state.threat());
        self.threat.remove(&target);
        self.threatened_by_me.remove(&target);
        self.pending_suppressed_threat_like_cpp.remove(&target);
        if self.current_victim_guid == Some(target) {
            self.current_victim_guid = None;
        }
        if self.fixate_guid == Some(target) {
            self.fixate_guid = None;
        }
        if removed.is_some() {
            self.mark_threat_removed_for_clients_like_cpp(target);
        }
        removed
    }

    pub fn clear_threat(&mut self) {
        let had_entries = !self.threat_refs.is_empty();
        self.threat.clear();
        self.threat_refs.clear();
        self.current_victim_guid = None;
        self.fixate_guid = None;
        self.pending_suppressed_threat_like_cpp.clear();
        self.reevaluate_all_suppressed_like_cpp = false;
        self.need_client_update = true;
        if had_entries {
            self.mark_threat_cleared_for_clients_like_cpp();
        }
    }

    pub fn is_threatened_by(&self, target: ObjectGuid) -> bool {
        self.is_threatened_by_with_offline(target, false)
    }

    pub fn is_threatened_by_with_offline(&self, target: ObjectGuid, include_offline: bool) -> bool {
        self.threat_refs
            .get(&target)
            .is_some_and(|threat_ref| include_offline || threat_ref.is_available())
    }

    pub fn threat_ref(&self, target: ObjectGuid) -> Option<&ThreatReferenceState> {
        self.threat_refs.get(&target)
    }

    pub fn threat_ref_mut(&mut self, target: ObjectGuid) -> Option<&mut ThreatReferenceState> {
        self.threat_refs.get_mut(&target)
    }

    pub fn scale_threat(&mut self, target: ObjectGuid, factor: f32) -> Option<f32> {
        let threat_ref = self.threat_refs.get_mut(&target)?;
        threat_ref.scale_threat(factor);
        let value = threat_ref.threat();
        self.threat.insert(target, value);
        self.need_client_update = true;
        Some(value)
    }

    pub fn modify_threat_by_percent(&mut self, target: ObjectGuid, percent: i32) -> Option<f32> {
        let threat_ref = self.threat_refs.get_mut(&target)?;
        threat_ref.modify_threat_by_percent(percent);
        let value = threat_ref.threat();
        self.threat.insert(target, value);
        self.need_client_update = true;
        Some(value)
    }

    pub fn match_unit_threat_to_highest_threat_like_cpp(
        &mut self,
        target: ObjectGuid,
    ) -> Option<f32> {
        let sorted = self.sorted_threat_guids();
        let highest_guid = *sorted
            .iter()
            .find(|guid| self.threat_refs[*guid].is_available())?;
        let mut highest_ref = self.threat_refs[&highest_guid];

        if highest_ref.is_taunting()
            && let Some(next_guid) = sorted
                .into_iter()
                .skip_while(|guid| *guid != highest_guid)
                .nth(1)
        {
            let next_ref = self.threat_refs[&next_guid];
            if next_ref.is_available() && next_ref.threat() > highest_ref.threat() {
                highest_ref = next_ref;
            }
        }

        let current_threat = self
            .threat_refs
            .get(&target)
            .filter(|threat_ref| threat_ref.is_available())
            .map_or(0.0, ThreatReferenceState::threat);
        Some(self.add_threat(target, highest_ref.threat() - current_threat))
    }

    pub fn reset_all_threat(&mut self) {
        for (guid, threat_ref) in &mut self.threat_refs {
            threat_ref.scale_threat(0.0);
            self.threat.insert(*guid, threat_ref.threat());
        }
        self.need_client_update = true;
    }

    pub fn threat_list_size(&self) -> usize {
        self.threat_refs.len()
    }

    pub fn is_threat_list_empty(&self, include_offline: bool) -> bool {
        if include_offline {
            return self.threat_refs.is_empty();
        }
        self.threat_refs
            .values()
            .all(|threat_ref| !threat_ref.is_available())
    }

    pub fn sorted_threat_guids(&self) -> Vec<ObjectGuid> {
        let mut refs: Vec<_> = self
            .threat_refs
            .iter()
            .map(|(guid, threat_ref)| (*guid, *threat_ref))
            .collect();
        refs.sort_by(|(left_guid, left), (right_guid, right)| {
            compare_threat_refs(*right, *left).then_with(|| {
                (left_guid.high_value(), left_guid.low_value())
                    .cmp(&(right_guid.high_value(), right_guid.low_value()))
            })
        });
        refs.into_iter().map(|(guid, _)| guid).collect()
    }

    pub fn set_threat_online_state(
        &mut self,
        target: ObjectGuid,
        online_state: ThreatOnlineState,
    ) -> bool {
        let Some(threat_ref) = self.threat_refs.get_mut(&target) else {
            return false;
        };
        let was_offline = threat_ref.is_offline();
        threat_ref.set_online_state(online_state);
        self.need_client_update = true;
        if !was_offline && threat_ref.is_offline() {
            self.mark_threat_removed_for_clients_like_cpp(target);
        }
        true
    }

    pub fn set_threat_taunt_state(
        &mut self,
        target: ObjectGuid,
        taunt_state: ThreatTauntState,
    ) -> bool {
        let Some(threat_ref) = self.threat_refs.get_mut(&target) else {
            return false;
        };
        threat_ref.set_taunt_state(taunt_state);
        self.need_client_update = true;
        true
    }

    /// C++ `ThreatManager::UpdateMyTempModifiers` (`ThreatManager.cpp:755-774`):
    /// updates `ThreatReferenceState::temp_modifier` (e.g. `SPELL_AURA_MOD_TOTAL_THREAT`)
    /// and refreshes the effective threat mirror (`max(base_amount + temp_modifier, 0.0)`).
    pub fn set_threat_temp_modifier(&mut self, target: ObjectGuid, temp_modifier: i32) -> bool {
        let Some(threat_ref) = self.threat_refs.get_mut(&target) else {
            return false;
        };
        threat_ref.temp_modifier = temp_modifier;
        self.threat.insert(target, threat_ref.threat());
        self.need_client_update = true;
        true
    }

    pub fn fixate_target(&mut self, target: Option<ObjectGuid>) -> bool {
        if let Some(target) = target {
            if !self.threat_refs.contains_key(&target) {
                return false;
            }
            self.fixate_guid = Some(target);
        } else {
            self.fixate_guid = None;
        }
        true
    }

    pub fn reselect_victim(
        &mut self,
        melee_candidate_guids: &HashSet<ObjectGuid>,
    ) -> Option<ObjectGuid> {
        let prev_victim = self.current_victim_guid;
        let selected = self.reselect_victim_inner_like_cpp(melee_candidate_guids);
        if let Some(new_victim) = selected
            && prev_victim != Some(new_victim)
        {
            self.pending_highest_threat_broadcast_like_cpp = true;
        }
        selected
    }

    fn reselect_victim_inner_like_cpp(
        &mut self,
        melee_candidate_guids: &HashSet<ObjectGuid>,
    ) -> Option<ObjectGuid> {
        if let Some(fixate) = self.fixate_guid {
            // C++ `ThreatManager::ReselectVictim` (`ThreatManager.cpp:594-596`):
            // fixate holds while `IsAvailable()` (`Online` or `Suppressed`).
            if self
                .threat_refs
                .get(&fixate)
                .is_some_and(ThreatReferenceState::is_available)
            {
                self.current_victim_guid = Some(fixate);
                return Some(fixate);
            }
        }

        if let Some(taunter) = self
            .sorted_threat_guids()
            .into_iter()
            .find(|guid| self.threat_refs[guid].is_online() && self.threat_refs[guid].is_taunting())
        {
            self.current_victim_guid = Some(taunter);
            return Some(taunter);
        }

        let sorted = self.sorted_threat_guids();
        let highest_guid = sorted
            .iter()
            .copied()
            .find(|guid| self.threat_refs[guid].is_online())?;
        let Some(old_guid) = self.current_victim_guid else {
            self.current_victim_guid = Some(highest_guid);
            return Some(highest_guid);
        };
        let Some(old_ref) = self.threat_refs.get(&old_guid).copied() else {
            self.current_victim_guid = Some(highest_guid);
            return Some(highest_guid);
        };
        if !old_ref.is_online() || old_guid == highest_guid {
            self.current_victim_guid = Some(highest_guid);
            return Some(highest_guid);
        }

        let highest_ref = self.threat_refs[&highest_guid];
        if old_ref.threat() * 1.1 >= highest_ref.threat() {
            return self.current_victim_guid;
        }
        if old_ref.threat() * 1.3 < highest_ref.threat()
            || melee_candidate_guids.contains(&highest_guid)
        {
            self.current_victim_guid = Some(highest_guid);
            return self.current_victim_guid;
        }

        for next_guid in sorted
            .into_iter()
            .filter(|guid| self.threat_refs[guid].is_online() && *guid != highest_guid)
        {
            if next_guid == old_guid
                || old_ref.threat() * 1.1 >= self.threat_refs[&next_guid].threat()
            {
                break;
            }
            if melee_candidate_guids.contains(&next_guid) {
                self.current_victim_guid = Some(next_guid);
                break;
            }
        }
        self.current_victim_guid
    }

    pub fn put_threatened_by_me_ref(
        &mut self,
        owner: ObjectGuid,
        threat_ref: ThreatReferenceState,
    ) {
        self.threatened_by_me.insert(owner, threat_ref);
    }

    pub fn purge_threatened_by_me_ref(
        &mut self,
        owner: ObjectGuid,
    ) -> Option<ThreatReferenceState> {
        self.threatened_by_me.remove(&owner)
    }

    pub fn is_threatening_anyone(&self, include_offline: bool) -> bool {
        if include_offline {
            return !self.threatened_by_me.is_empty();
        }
        self.threatened_by_me
            .values()
            .any(ThreatReferenceState::is_available)
    }

    pub fn is_threatening_to(&self, owner: ObjectGuid, include_offline: bool) -> bool {
        self.threatened_by_me
            .get(&owner)
            .is_some_and(|threat_ref| include_offline || threat_ref.is_available())
    }

    pub fn threatened_by_me_owner_guids(&self) -> Vec<ObjectGuid> {
        self.threatened_by_me.keys().copied().collect()
    }

    pub fn set_in_combat_with(
        &mut self,
        target: ObjectGuid,
        both_player_controlled: bool,
        add_target_suppressed: bool,
    ) -> bool {
        if let Some(reference) = self.pvp_refs.get_mut(&target) {
            reference.refresh();
            return !reference.suppressed_for_owner;
        }
        if let Some(reference) = self.pve_refs.get_mut(&target) {
            reference.refresh();
            return !reference.suppressed_for_owner;
        }

        let mut reference = if both_player_controlled {
            CombatReferenceState::pvp()
        } else {
            CombatReferenceState::pve()
        };
        if add_target_suppressed {
            reference.suppress_for_owner();
        }
        if reference.pvp {
            self.pvp_refs.insert(target, reference);
        } else {
            self.pve_refs.insert(target, reference);
        }
        true
    }

    pub fn is_in_combat_with(&self, target: ObjectGuid) -> bool {
        self.pve_refs.contains_key(&target) || self.pvp_refs.contains_key(&target)
    }

    pub fn purge_combat_ref_like_cpp(&mut self, target: ObjectGuid) -> bool {
        let removed =
            self.pve_refs.remove(&target).is_some() || self.pvp_refs.remove(&target).is_some();
        if removed {
            self.remove_threat(target);
            self.threatened_by_me.remove(&target);
        }
        removed
    }

    pub fn has_pve_combat(&self) -> bool {
        self.pve_refs
            .values()
            .any(|reference| !reference.suppressed_for_owner)
    }

    pub fn has_pvp_combat(&self) -> bool {
        self.pvp_refs
            .values()
            .any(|reference| !reference.suppressed_for_owner)
    }

    pub fn has_combat(&self) -> bool {
        self.has_pve_combat() || self.has_pvp_combat()
    }

    pub fn suppress_pvp_combat(&mut self) {
        for reference in self.pvp_refs.values_mut() {
            reference.suppress_for_owner();
        }
    }

    pub fn update_pvp_combat(&mut self, diff_ms: u32) -> Vec<ObjectGuid> {
        let expired: Vec<_> = self
            .pvp_refs
            .iter_mut()
            .filter_map(|(guid, reference)| (!reference.update_pvp_timer(diff_ms)).then_some(*guid))
            .collect();
        for guid in &expired {
            self.pvp_refs.remove(guid);
            // C++ `PvPCombatReference::Update` hands the shared reference to
            // `CombatReference::EndCombat`, which clears threat on both units
            // before removing either combat reference. Rust stores each side
            // independently, so clear the owner-side threat state here before
            // the map purges the reciprocal side.
            self.remove_threat(*guid);
            self.threatened_by_me.remove(guid);
        }
        expired
    }

    pub fn revalidate_combat_like_cpp(
        &mut self,
        mut can_begin_combat: impl FnMut(ObjectGuid, CombatReferenceState) -> bool,
    ) -> Vec<ObjectGuid> {
        let mut removed = Vec::new();
        self.pve_refs.retain(|guid, reference| {
            if can_begin_combat(*guid, *reference) {
                true
            } else {
                removed.push(*guid);
                false
            }
        });
        self.pvp_refs.retain(|guid, reference| {
            if can_begin_combat(*guid, *reference) {
                true
            } else {
                removed.push(*guid);
                false
            }
        });
        for guid in &removed {
            self.remove_threat(*guid);
            self.threatened_by_me.remove(guid);
        }
        removed
    }

    pub fn end_all_pve_combat(&mut self) {
        self.pve_refs.clear();
        self.clear_threat();
        self.threatened_by_me.clear();
    }

    pub fn end_all_pvp_combat(&mut self) {
        self.pvp_refs.clear();
    }

    pub fn end_all_combat(&mut self) {
        self.end_all_pve_combat();
        self.end_all_pvp_combat();
    }

    /// C++ `CombatManager::EndCombatBeyondRange` (`CombatManager.cpp:266-296`).
    pub fn end_combat_beyond_range_like_cpp<F>(
        &mut self,
        range: f32,
        include_pvp: bool,
        mut distance_to: F,
    ) -> Vec<(ObjectGuid, bool)>
    where
        F: FnMut(ObjectGuid) -> Option<f32>,
    {
        let mut dropped = Vec::new();
        for (refs, is_pvp) in [(&mut self.pve_refs, false), (&mut self.pvp_refs, true)] {
            if !is_pvp || include_pvp {
                dropped.extend(
                    refs.extract_if(|&g, _| distance_to(g).is_none_or(|d| d > range))
                        .map(|(g, _)| (g, is_pvp)),
                );
            }
        }
        dropped.sort_unstable();
        for &(g, _) in &dropped {
            self.remove_threat(g);
            self.attackers.remove(&g);
            let _ = self.attacking_guid.take_if(|a| *a == g);
        }
        dropped
    }

    pub fn add_attacker(&mut self, attacker: ObjectGuid) -> bool {
        self.attackers.insert(attacker)
    }

    pub fn remove_attacker(&mut self, attacker: ObjectGuid) -> bool {
        self.attackers.remove(&attacker)
    }

    pub fn clear_attackers(&mut self) {
        self.attackers.clear();
        self.attacking_guid = None;
    }

    pub fn set_attacking(&mut self, victim: Option<ObjectGuid>) {
        self.attacking_guid = victim;
    }

    pub fn set_last_damaged_target_like_cpp(&mut self, target: Option<ObjectGuid>) {
        self.last_damaged_target_guid = target;
    }

    pub fn add_extra_attacks_for_like_cpp(&mut self, target: ObjectGuid, count: u32) -> u32 {
        let entry = self.extra_attacks_targets.entry(target).or_insert(0);
        *entry = entry.saturating_add(count);
        *entry
    }

    pub fn extra_attacks_for_like_cpp(&self, target: ObjectGuid) -> u32 {
        self.extra_attacks_targets
            .get(&target)
            .copied()
            .unwrap_or_default()
    }

    pub fn has_extra_attacks_like_cpp(&self) -> bool {
        self.extra_attacks_targets.values().any(|&count| count > 0)
    }

    /// C++ `Unit::Update` (`Unit.cpp:439-447`): drain queued extra-attack targets
    /// in deterministic GUID order so each entry runs `HandleProcExtraAttackFor`.
    pub fn take_extra_attacks_targets_like_cpp(&mut self) -> Vec<(ObjectGuid, u32)> {
        if self.extra_attacks_targets.is_empty() {
            return Vec::new();
        }
        let mut drained: Vec<(ObjectGuid, u32)> = self
            .extra_attacks_targets
            .drain()
            .filter(|(_, count)| *count > 0)
            .collect();
        drained.sort_unstable_by_key(|(guid, _)| *guid);
        drained
    }

    /// C++ `ThreatManager::RegisterRedirectThreat` (`ThreatManager.cpp:783-787`).
    pub fn register_redirect_threat_like_cpp(
        &mut self,
        spell_id: i32,
        victim: ObjectGuid,
        pct: u32,
    ) {
        let entries = self.redirect_registry_like_cpp.entry(spell_id).or_default();
        if let Some((_, existing_pct)) = entries.iter_mut().find(|(g, _)| *g == victim) {
            *existing_pct = pct;
        } else {
            entries.push((victim, pct));
        }
        self.update_redirect_info_like_cpp();
    }

    /// C++ `ThreatManager::UnregisterRedirectThreat(uint32 spellId)` (`ThreatManager.cpp:789-796`).
    pub fn unregister_redirect_threat_like_cpp(&mut self, spell_id: i32) {
        if self.redirect_registry_like_cpp.remove(&spell_id).is_some() {
            self.update_redirect_info_like_cpp();
        }
    }

    /// C++ `ThreatManager::UnregisterRedirectThreat(uint32 spellId, ObjectGuid const& victim)`
    /// (`ThreatManager.cpp:798-809`).
    pub fn unregister_redirect_threat_for_victim_like_cpp(
        &mut self,
        spell_id: i32,
        victim: ObjectGuid,
    ) {
        let mut changed = false;
        let mut now_empty = false;
        if let Some(entries) = self.redirect_registry_like_cpp.get_mut(&spell_id) {
            let before = entries.len();
            entries.retain(|(g, _)| *g != victim);
            changed = before != entries.len();
            now_empty = entries.is_empty();
        }
        if now_empty {
            self.redirect_registry_like_cpp.remove(&spell_id);
        }
        if changed {
            self.update_redirect_info_like_cpp();
        }
    }

    pub fn clear_all_redirect_threats_like_cpp(&mut self) {
        self.redirect_registry_like_cpp.clear();
        self.redirect_info_like_cpp.clear();
    }

    /// Active flattened redirect list `(victim, pct)` capped at 100% total (`ThreatManager.cpp:896-913`).
    #[must_use]
    pub fn redirect_info_like_cpp(&self) -> &[(ObjectGuid, u32)] {
        &self.redirect_info_like_cpp
    }

    /// Lookup the active `(victim, pct)` entry registered for `spell_id`.
    #[must_use]
    pub fn lookup_redirect_threat_like_cpp(&self, spell_id: i32) -> Option<(ObjectGuid, u32)> {
        self.redirect_registry_like_cpp
            .get(&spell_id)
            .and_then(|v| v.first().copied())
    }

    fn update_redirect_info_like_cpp(&mut self) {
        self.redirect_info_like_cpp.clear();
        let mut total_pct: u32 = 0;
        for entries in self.redirect_registry_like_cpp.values() {
            for &(victim, pct) in entries {
                let this_pct = (100u32.saturating_sub(total_pct)).min(pct);
                if this_pct > 0 {
                    self.redirect_info_like_cpp.push((victim, this_pct));
                    total_pct = total_pct.saturating_add(this_pct);
                    if total_pct >= 100 {
                        return;
                    }
                }
            }
        }
    }

    /// Available (`Online` or `Suppressed`; excludes `Offline`) sorted threat list entries
    /// matching `ThreatManager::SendThreatListToClients` (`ThreatManager.cpp:832-841`).
    #[must_use]
    pub fn available_threat_entries_like_cpp(&self) -> Vec<(ObjectGuid, f32)> {
        self.sorted_threat_guids()
            .into_iter()
            .filter_map(|guid| {
                let r = self.threat_refs.get(&guid)?;
                r.is_available().then_some((guid, r.threat()))
            })
            .collect()
    }

    pub fn mark_threat_removed_for_clients_like_cpp(&mut self, about_guid: ObjectGuid) {
        if !about_guid.is_empty() && !self.pending_threat_removes_like_cpp.contains(&about_guid) {
            self.pending_threat_removes_like_cpp.push(about_guid);
        }
    }

    pub fn mark_threat_cleared_for_clients_like_cpp(&mut self) {
        self.pending_threat_clear_like_cpp = true;
        self.pending_threat_removes_like_cpp.clear();
        self.pending_highest_threat_broadcast_like_cpp = false;
    }

    /// Advance the `THREAT_UPDATE_INTERVAL_MS` (`1_000 ms`) timer and drain any pending
    /// client threat sync packets (`ThreatManager::Update` / `UpdateVictim`,
    /// `ThreatManager.cpp:211-222, 571-584, 811-856`).
    pub fn take_pending_threat_broadcasts_like_cpp(
        &mut self,
        diff_ms: u32,
        force_immediate_highest: bool,
    ) -> PendingCombatThreatSyncLikeCpp {
        if self.pending_threat_clear_like_cpp {
            self.pending_threat_clear_like_cpp = false;
            self.pending_threat_removes_like_cpp.clear();
            self.pending_highest_threat_broadcast_like_cpp = false;
            self.need_client_update = false;
            self.threat_update_timer_ms = THREAT_UPDATE_INTERVAL_MS;
            return PendingCombatThreatSyncLikeCpp {
                threat_clear: true,
                ..Default::default()
            };
        }

        let mut out = PendingCombatThreatSyncLikeCpp {
            threat_removes: std::mem::take(&mut self.pending_threat_removes_like_cpp),
            ..Default::default()
        };

        if !self.owner_can_have_threat_list || self.threat_refs.is_empty() {
            self.pending_highest_threat_broadcast_like_cpp = false;
            return out;
        }

        let emit_highest =
            force_immediate_highest || self.pending_highest_threat_broadcast_like_cpp;
        if emit_highest
            && let Some(highest_guid) = self.current_victim_guid
            && self
                .threat_refs
                .get(&highest_guid)
                .is_some_and(ThreatReferenceState::is_available)
        {
            self.pending_highest_threat_broadcast_like_cpp = false;
            self.need_client_update = false;
            self.threat_update_timer_ms = THREAT_UPDATE_INTERVAL_MS;
            let entries = self.available_threat_entries_like_cpp();
            out.highest_threat_update = Some((highest_guid, entries));
            return out;
        }
        self.pending_highest_threat_broadcast_like_cpp = false;

        if diff_ms > 0 {
            if self.threat_update_timer_ms <= diff_ms {
                self.threat_update_timer_ms = THREAT_UPDATE_INTERVAL_MS;
                if self.need_client_update {
                    self.need_client_update = false;
                    let entries = self.available_threat_entries_like_cpp();
                    if !entries.is_empty() {
                        out.threat_update = Some(entries);
                    }
                }
            } else {
                self.threat_update_timer_ms -= diff_ms;
            }
        }

        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlledOwnerAttackedNotification {
    pub controlled: ObjectGuid,
    pub victim: ObjectGuid,
}

#[cfg(test)]
mod combat_range_tests {
    use super::*;
    #[test]
    fn end_combat_beyond_range_drops_far_and_missing_targets() {
        let [near, missing, pvp, far] = [1, 2, 3, 4].map(|l| ObjectGuid::new(1, l));
        let mut c = CombatSubsystem::default();
        c.initialize_threat_list_capability(true);
        for (g, is_pvp) in [(far, false), (near, false), (missing, false), (pvp, true)] {
            c.set_in_combat_with(g, is_pvp, false);
            c.add_threat(g, 10.0);
            c.put_threatened_by_me_ref(g, ThreatReferenceState::default());
            c.add_attacker(g);
        }
        (c.attacking_guid, c.fixate_guid) = (Some(far), Some(far));
        let ds = [None, Some(100.0), None, Some(150.0), Some(100.1)];
        let dist = |g: ObjectGuid| ds[g.low_value() as usize];
        let pve_only = c.end_combat_beyond_range_like_cpp(100.0, false, dist);
        assert_eq!(pve_only, [(missing, false), (far, false)]);
        assert!(c.pve_refs.len() == 1 && c.is_in_combat_with(near) && c.is_in_combat_with(pvp));
        assert!([c.current_victim_guid, c.attacking_guid, c.fixate_guid] == [None; 3]);
        assert!(!c.threat_refs.contains_key(&far) && !c.threat.contains_key(&far));
        assert!(!c.threatened_by_me.contains_key(&far) && !c.attackers.contains(&far));
        let with_pvp = c.end_combat_beyond_range_like_cpp(100.0, true, dist);
        assert_eq!(with_pvp, [(pvp, true)]);
        assert!(c.is_in_combat_with(near) && !c.is_in_combat_with(pvp));
    }
}
