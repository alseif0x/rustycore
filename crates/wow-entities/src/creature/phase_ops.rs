//! Canonical creature phase operations, part 1 of 2.
//!
//! #1263 F6-8D1 ports the complete per-creature phase operations that C++ keeps
//! on the live `Creature` object onto canonical
//! `Creature`/`CreatureRuntimeLikeCpp` ownership: the aggro/assistance entries,
//! the taunt bookkeeping, the damage and death transitions, the
//! `CombatAI::_events` spell deadline slots, the engagement epoch, the melee
//! swing timer and the creature-owned RNG draws.
//!
//! Every body is the legacy `WorldCreature` bridge body with one owner
//! substituted for another: `self.creature.<x>` becomes `self.<x>`, the
//! creature-local elapsed time is read from
//! [`CreatureRuntimeLikeCpp::runtime_elapsed_ms_like_cpp`] and the runtime RNG
//! from [`CreatureRuntimeLikeCpp::runtime_rng_like_cpp_mut`]. Draw order, timer
//! arithmetic, saturating addition, the engagement-epoch increment and every
//! early return are unchanged, so the draw sequence, the timer consumption and
//! the resulting state are identical to the legacy path.
//!
//! Boundary: the taunt op takes its aura type from the caller because
//! `SPELL_AURA_MOD_TAUNT` lives in the static-data layer, which the
//! domain-runtime `wow-entities` crate must not depend on. C++ reads the same
//! constant in `Aura`/`SpellEffects`; the application layer supplies it here.

use rand::{Rng, RngCore};

use super::*;
use crate::{AppliedAuraRef, AuraCastProvenanceLikeCpp, PhaseShift, ThreatTauntState};

/// C++ `BASE_ATTACK_TIME`.
///
/// `ObjectMgr.cpp:1100-1104` clamps a creature template `BaseAttackTime` of 0
/// to this value at load, so `UNIT_FIELD_BASEATTACKTIME` is never 0 for a
/// loaded creature.
pub const BASE_ATTACK_TIME_LIKE_CPP: u32 = 2_000;

/// C++ `World::GetVisibilityDistance()` default when the map carries no
/// override.
///
/// The legacy map owner held the same value as `VISIBILITY_RADIUS`
/// (`map_manager::grid`); that constant now re-points here so the rule has one
/// source.
pub const VISIBILITY_RADIUS_LIKE_CPP: f32 = 100.0;

impl Creature {
    /// The visibility range the transitional creature phases project.
    ///
    /// Boundary: this is the legacy projection — the unit's explicit
    /// `VisibilityDistanceType` override, else the default range. It is **not**
    /// C++ `WorldObject::GetVisibilityRange`, which additionally consults the
    /// map environment's override and `MAX_VISIBILITY_DISTANCE` for far-visible
    /// objects; that environment seam is D2/D3 work.
    pub fn visibility_range_like_cpp(&self) -> f32 {
        self.unit()
            .world()
            .visibility_distance_override_like_cpp()
            .unwrap_or(VISIBILITY_RADIUS_LIKE_CPP)
    }

    /// C++ `Unit::Update` health-derived `UNIT_FIELD_AURASTATE` bits.
    ///
    /// Mirrors `Unit.cpp:469-476` `ModifyAuraState` calls for an alive unit:
    /// the WOUNDED_* and WOUND_HEALTH_* / HEALTHY_75 states are pure functions
    /// of the health percentage. AURA_STATE values are 1-based flag indices, so
    /// the wire bit is `1 << (state - 1)`. A full-HP creature yields `0x00D00000`.
    /// Shipping 0 here (the bit 0x100000 = AURA_STATE_WOUND_HEALTH_20_80 in
    /// particular) crashes the 3.4.3 client on a per-frame unit tick.
    pub fn health_aura_state_like_cpp(current_health: u64, max_health: u64, alive: bool) -> u32 {
        if !alive || max_health == 0 {
            return 0;
        }
        // C++ HealthBelowPct(p): health < max * p / 100; HealthAbovePct(p): health > max * p / 100.
        let below = |p: u64| current_health.saturating_mul(100) < max_health.saturating_mul(p);
        let above = |p: u64| current_health.saturating_mul(100) > max_health.saturating_mul(p);
        let mut state: u32 = 0;
        let mut set = |flag_index: u32, apply: bool| {
            if apply {
                state |= 1 << (flag_index - 1);
            }
        };
        set(2, below(20)); // AURA_STATE_WOUNDED_20_PERCENT
        set(6, below(25)); // AURA_STATE_WOUNDED_25_PERCENT
        set(13, below(35)); // AURA_STATE_WOUNDED_35_PERCENT
        set(21, below(20) || above(80)); // AURA_STATE_WOUND_HEALTH_20_80
        set(23, above(75)); // AURA_STATE_HEALTHY_75_PERCENT
        set(24, below(35) || above(80)); // AURA_STATE_WOUND_HEALTH_35_80
        state
    }

    /// C++ `Creature::EnterCombat` (`Creature.cpp`) plus `CombatAI`'s own
    /// engagement bookkeeping.
    ///
    /// `enter_combat` is also used when threat selection changes the current
    /// victim. C++ only resets/schedules `CombatAI::_events` for a new
    /// engagement, not every victim switch.
    pub fn enter_combat(&mut self, attacker: ObjectGuid) {
        if self.ai_state() != CreatureAiState::InCombat {
            self.reset_creature_spell_schedule_like_cpp();
        }
        self.enter_ai_combat(attacker);
        self.sync_runtime_motion_master_like_cpp();
    }

    /// C++ `Unit::EngageWithTarget` on a creature victim, as reached from
    /// `Unit::AtTargetAttacked` (`Unit::AttackerStateUpdate`): threat 0 toward
    /// the attacker, which engages the creature (`Creature::AtEngage`) but does
    /// not pick a victim. The victim, `SMSG_AI_REACTION` and
    /// `SMSG_ATTACK_START` come later from `CreatureAI::UpdateVictim` →
    /// `AttackStart` → `Unit::Attack` (#1344).
    pub fn engage_with_target_like_cpp(&mut self, attacker: ObjectGuid) {
        if self.ai_state() != CreatureAiState::InCombat {
            self.reset_creature_spell_schedule_like_cpp();
            self.refresh_can_swim_flag_like_cpp(false);
            self.ai_ownership.state = CreatureAiState::InCombat;
        }
        self.unit_mut()
            .subsystems_mut()
            .combat
            .add_threat(attacker, 0.0);
    }

    pub fn schedule_assistance_like_cpp(
        &mut self,
        victim: ObjectGuid,
        assistants: Vec<ObjectGuid>,
        delay_ms: u32,
    ) -> bool {
        if assistants.is_empty() {
            return false;
        }
        let due_at_ms = self
            .runtime_like_cpp()
            .runtime_elapsed_ms_like_cpp()
            .saturating_add(u64::from(delay_ms));
        self.runtime_like_cpp_mut()
            .pending_assistance_like_cpp
            .push((victim, assistants, due_at_ms));
        true
    }

    pub fn set_no_call_assistance_like_cpp(&mut self) {
        self.runtime_like_cpp_mut().assistance_called_like_cpp = true;
    }

    pub fn take_assistance_call_like_cpp(&mut self) -> Option<ObjectGuid> {
        if self.runtime_like_cpp_mut().assistance_called_like_cpp
            || self
                .unit()
                .subsystems()
                .control
                .charmer_or_owner_guid()
                .is_some()
        {
            return None;
        }
        let victim = self.ai_ownership().combat_target?;
        self.runtime_like_cpp_mut().assistance_called_like_cpp = true;
        Some(victim)
    }

    pub fn take_due_assistance_like_cpp(&mut self) -> Vec<(ObjectGuid, Vec<ObjectGuid>)> {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        let mut due = Vec::new();
        self.runtime_like_cpp_mut()
            .pending_assistance_like_cpp
            .retain(|(victim, assistants, due_at_ms)| {
                if now_ms >= *due_at_ms {
                    due.push((*victim, assistants.clone()));
                    false
                } else {
                    true
                }
            });
        due
    }

    /// Apply C++'s taunt Aura, resolving the `SPELL_AURA_MOD_TAUNT` registration
    /// from the aura type the caller supplies.
    pub fn apply_taunt_aura_like_cpp(
        &mut self,
        caster: ObjectGuid,
        spell_id: u32,
        effect_mask: u32,
        duration_ms: i32,
        aura_type: i32,
    ) -> Option<u8> {
        self.apply_taunt_aura_with_provenance_like_cpp(
            caster,
            spell_id,
            effect_mask,
            duration_ms,
            AuraCastProvenanceLikeCpp::default(),
            aura_type,
        )
    }

    /// Apply C++'s taunt Aura using the parent `Spell` object's retained cast
    /// identity. `EffectTaunt` must not allocate a second Cast GUID for the
    /// Aura base created by the same cast.
    pub fn apply_taunt_aura_with_provenance_like_cpp(
        &mut self,
        caster: ObjectGuid,
        spell_id: u32,
        effect_mask: u32,
        duration_ms: i32,
        provenance: AuraCastProvenanceLikeCpp,
        aura_type: i32,
    ) -> Option<u8> {
        let due_at_ms = (duration_ms >= 0).then(|| {
            self.runtime_like_cpp()
                .runtime_elapsed_ms_like_cpp()
                .saturating_add(duration_ms as u64)
        });
        let replaced: Vec<_> = self
            .runtime_like_cpp_mut()
            .active_taunts_like_cpp
            .iter()
            .copied()
            .filter(|active| active.caster == caster && active.spell_id == spell_id)
            .collect();
        self.runtime_like_cpp_mut()
            .active_taunts_like_cpp
            .retain(|active| active.caster != caster || active.spell_id != spell_id);
        let auras = &mut self.unit_mut().subsystems_mut().auras;
        auras.remove_auras_due_to_spell_like_cpp(spell_id, caster, effect_mask);
        for active in replaced {
            auras.clear_visible(active.slot);
        }
        if !auras.add_self_cast_addon_aura_application_like_cpp(spell_id, caster, effect_mask, 0) {
            return None;
        }
        let slot = auras.visible_auras.iter().find_map(|(slot, aura)| {
            (aura.spell_id == spell_id && aura.caster_guid == caster).then_some(*slot)
        })?;
        auras.set_aura_cast_provenance_like_cpp(slot, provenance);
        auras.register_applied_aura_type_like_cpp(
            AppliedAuraRef::new(spell_id, caster, slot, effect_mask),
            aura_type,
        );
        self.runtime_like_cpp_mut()
            .active_taunts_like_cpp
            .push(ActiveTauntLikeCpp {
                caster,
                due_at_ms,
                spell_id,
                effect_mask,
                slot,
            });
        self.refresh_active_taunt_states_like_cpp();
        Some(slot)
    }

    pub fn expire_taunt_auras_if_due_like_cpp(&mut self) -> Vec<u8> {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        if !self
            .runtime_like_cpp_mut()
            .active_taunts_like_cpp
            .iter()
            .any(|active| {
                active
                    .due_at_ms
                    .is_some_and(|due_at_ms| now_ms >= due_at_ms)
            })
        {
            return Vec::new();
        }
        let expired: Vec<_> = self
            .runtime_like_cpp_mut()
            .active_taunts_like_cpp
            .iter()
            .copied()
            .filter(|active| {
                active
                    .due_at_ms
                    .is_some_and(|due_at_ms| now_ms >= due_at_ms)
            })
            .collect();
        self.runtime_like_cpp_mut()
            .active_taunts_like_cpp
            .retain(|active| active.due_at_ms.is_none_or(|due_at_ms| now_ms < due_at_ms));
        for active in &expired {
            let auras = &mut self.unit_mut().subsystems_mut().auras;
            auras.remove_auras_due_to_spell_like_cpp(
                active.spell_id,
                active.caster,
                active.effect_mask,
            );
            auras.clear_visible(active.slot);
        }
        self.refresh_active_taunt_states_like_cpp();
        expired.into_iter().map(|active| active.slot).collect()
    }

    fn refresh_active_taunt_states_like_cpp(&mut self) {
        let active_casters: Vec<_> = self
            .runtime_like_cpp_mut()
            .active_taunts_like_cpp
            .iter()
            .map(|active| active.caster)
            .collect();
        let combat = &mut self.unit_mut().subsystems_mut().combat;
        for guid in combat.sorted_threat_guids() {
            combat.set_threat_taunt_state(guid, ThreatTauntState::None);
        }
        for (priority, caster) in active_casters.into_iter().enumerate() {
            combat.set_threat_taunt_state(caster, ThreatTauntState::Taunt(priority as u32 + 1));
        }
        // C++ `ThreatManager::TauntUpdate` finishes with
        // `EvaluateSuppressed(true)`. The runtime tick owns the target aura
        // snapshots needed for `ShouldBeSuppressed`, so retain that event
        // until the next selection pass.
        combat.request_taunt_suppression_reevaluation_like_cpp();
    }

    pub fn reset_combat(&mut self) -> Vec<u8> {
        let active_taunts = std::mem::take(&mut self.runtime_like_cpp_mut().active_taunts_like_cpp);
        for active in &active_taunts {
            let auras = &mut self.unit_mut().subsystems_mut().auras;
            auras.remove_auras_due_to_spell_like_cpp(
                active.spell_id,
                active.caster,
                active.effect_mask,
            );
            auras.clear_visible(active.slot);
        }
        // C++ `AssistDelayEvent` is owned by the caller, not by an assistant's
        // combat state. Preserve represented pending requests across this
        // assistant's independent combat/evade reset; execution revalidates
        // `CanAssistTo` when the delay expires. A real `Unit::AttackStop`
        // resets `m_AlreadyCallAssistance` for the next engagement.
        self.runtime_like_cpp_mut().assistance_called_like_cpp = false;
        self.reset_creature_spell_schedule_like_cpp();
        self.reset_ai_combat(self.runtime_like_cpp().runtime_elapsed_ms_like_cpp());
        self.sync_runtime_motion_master_like_cpp();
        active_taunts
            .into_iter()
            .map(|active| active.slot)
            .collect()
    }

    pub fn take_damage(&mut self, damage: u32) -> bool {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        self.take_ai_damage(damage, now_ms)
    }

    pub fn take_damage_before_death_state_like_cpp(&mut self, damage: u32) -> bool {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        self.apply_ai_damage_before_death_state_like_cpp(damage, now_ms)
    }

    pub fn take_damage_before_death_state_at_game_time_like_cpp(
        &mut self,
        damage: u32,
        game_time_secs: i64,
    ) -> bool {
        let local_elapsed_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        self.apply_ai_damage_before_death_state_at_game_time_like_cpp(
            damage,
            local_elapsed_ms,
            game_time_secs,
        )
    }

    pub fn complete_death_state_after_kill_hooks_like_cpp(&mut self) {
        self.complete_death_state_after_kill_hooks_at_game_time_like_cpp(game_time_secs_like_cpp());
    }

    pub fn complete_death_state_after_kill_hooks_at_game_time_like_cpp(
        &mut self,
        game_time_secs: i64,
    ) {
        let local_elapsed_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        self.complete_ai_death_state_after_kill_hooks_like_cpp(local_elapsed_ms, game_time_secs);
    }

    /// C++ `Creature::Die`'s state transition at the creature's own logical
    /// clock.
    pub fn die(&mut self) {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        self.mark_ai_dead(now_ms);
    }

    pub fn try_aggro(&mut self, player_guid: ObjectGuid, player_pos: &Position) -> bool {
        self.try_ai_aggro(player_guid, player_pos)
    }

    pub fn try_aggro_with_target_combat_reach_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
        player_pos: &Position,
        player_combat_reach: f32,
    ) -> bool {
        self.try_ai_aggro_with_target_combat_reach_like_cpp(
            player_guid,
            player_pos,
            player_combat_reach,
        )
    }

    pub fn creature_spell_schedule_initialized_like_cpp(&self) -> bool {
        self.runtime_like_cpp()
            .creature_spell_schedule_initialized_like_cpp
    }

    pub fn mark_creature_spell_schedule_initialized_like_cpp(&mut self) {
        self.runtime_like_cpp_mut()
            .creature_spell_schedule_initialized_like_cpp = true;
    }

    pub fn reset_creature_spell_schedule_like_cpp(&mut self) {
        self.runtime_like_cpp_mut()
            .creature_spell_due_at_ms_like_cpp = [None; MAX_CREATURE_SPELLS];
        self.runtime_like_cpp_mut()
            .creature_spell_schedule_initialized_like_cpp = false;
        let engagement_epoch = self
            .runtime_like_cpp()
            .creature_spell_engagement_epoch_like_cpp
            .wrapping_add(1);
        self.runtime_like_cpp_mut()
            .creature_spell_engagement_epoch_like_cpp = engagement_epoch;
        if self
            .unit
            .is_non_melee_spell_cast_like_cpp(false, false, false, true)
        {
            self.unit.interrupt_non_melee_spells(None, false, true);
        }
    }

    pub fn active_creature_noninstant_cast_like_cpp(
        &self,
    ) -> Option<&PendingCreatureNonInstantCastLikeCpp> {
        self.runtime_like_cpp()
            .active_creature_noninstant_cast_like_cpp
            .as_ref()
    }

    pub fn set_active_creature_noninstant_cast_like_cpp(
        &mut self,
        pending: Option<PendingCreatureNonInstantCastLikeCpp>,
    ) {
        self.runtime_like_cpp_mut()
            .active_creature_noninstant_cast_like_cpp = pending;
    }

    pub fn take_active_creature_noninstant_cast_like_cpp(
        &mut self,
    ) -> Option<PendingCreatureNonInstantCastLikeCpp> {
        self.runtime_like_cpp_mut()
            .active_creature_noninstant_cast_like_cpp
            .take()
    }

    pub fn creature_spell_engagement_epoch_like_cpp(&self) -> u64 {
        self.runtime_like_cpp()
            .creature_spell_engagement_epoch_like_cpp
    }

    pub fn schedule_creature_spell_slot_after_like_cpp(&mut self, slot: usize, delay_ms: u64) {
        let due_at_ms = self
            .runtime_like_cpp()
            .runtime_elapsed_ms_like_cpp()
            .saturating_add(delay_ms);
        if let Some(due_at) = self
            .runtime_like_cpp_mut()
            .creature_spell_due_at_ms_like_cpp
            .get_mut(slot)
        {
            *due_at = Some(due_at_ms);
        }
    }

    pub fn clear_creature_spell_slot_like_cpp(&mut self, slot: usize) {
        if let Some(due_at) = self
            .runtime_like_cpp_mut()
            .creature_spell_due_at_ms_like_cpp
            .get_mut(slot)
        {
            *due_at = None;
        }
    }

    pub fn first_due_creature_spell_slot_like_cpp(&self) -> Option<usize> {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        self.runtime_like_cpp()
            .creature_spell_due_at_ms_like_cpp
            .iter()
            .enumerate()
            .filter_map(|(slot, due_at)| due_at.map(|due_at| (slot, due_at)))
            .filter(|(_, due_at)| now_ms >= *due_at)
            // C++ `CombatAI::UpdateAI` invokes `EventMap::ExecuteEvent` once
            // per update, so simultaneous events are consumed one at a time.
            .min_by_key(|(slot, due_at)| (*due_at, *slot))
            .map(|(slot, _)| slot)
    }

    #[cfg(test)]
    pub fn creature_spell_due_in_ms_for_test(&self, slot: usize) -> Option<u64> {
        self.runtime_like_cpp()
            .creature_spell_due_at_ms_like_cpp
            .get(slot)
            .copied()
            .flatten()
            .map(|due_at| {
                due_at.saturating_sub(self.runtime_like_cpp().runtime_elapsed_ms_like_cpp())
            })
    }

    pub fn random_creature_spell_delay_like_cpp(
        &mut self,
        minimum_ms: u64,
        maximum_ms: u64,
    ) -> Option<u64> {
        if !self
            .runtime_like_cpp()
            .runtime_rng_authority_complete_like_cpp()
        {
            return None;
        }
        if minimum_ms > maximum_ms {
            self.runtime_like_cpp_mut()
                .invalidate_runtime_rng_authority_like_cpp();
            return None;
        }
        if minimum_ms == maximum_ms {
            // C++ `urand(min, max)` still invokes its process-global engine
            // when both inclusive bounds are equal. Preserve that logical
            // draw in the Creature-owned represented stream.
            let _ = self
                .runtime_like_cpp_mut()
                .runtime_rng_like_cpp_mut()
                .next_u32();
            return Some(minimum_ms);
        }
        Some(
            self.runtime_like_cpp_mut()
                .runtime_rng_like_cpp_mut()
                .gen_range(minimum_ms..=maximum_ms),
        )
    }

    pub fn random_creature_spell_hit_roll_like_cpp(&mut self) -> Option<u32> {
        self.runtime_like_cpp()
            .runtime_rng_authority_complete_like_cpp()
            .then(|| {
                self.runtime_like_cpp_mut()
                    .runtime_rng_like_cpp_mut()
                    .gen_range(0..=9_999)
            })
    }

    /// C++ `Trinity::Containers::SelectRandomContainerElement` (`Containers.h:109-114`):
    /// draws `urand(0, len - 1)` from the creature's represented runtime RNG,
    /// including the `urand(0, 0)` draw when `len == 1`.
    pub fn random_creature_spell_target_index_like_cpp(&mut self, len: usize) -> Option<usize> {
        if len == 0
            || !self
                .runtime_like_cpp()
                .runtime_rng_authority_complete_like_cpp()
        {
            return None;
        }
        if len == 1 {
            let _ = self
                .runtime_like_cpp_mut()
                .runtime_rng_like_cpp_mut()
                .next_u32();
            return Some(0);
        }
        Some(
            self.runtime_like_cpp_mut()
                .runtime_rng_like_cpp_mut()
                .gen_range(0..len),
        )
    }

    /// C++ `Unit::CalculateMeleeDamage`'s creature weapon damage roll.
    ///
    /// The draw order is the legacy order: an invalid range tombstones exact
    /// RNG authority without drawing, an equal range still performs the
    /// process-global draw `urand(min, max)` would have performed, and a real
    /// range draws once.
    pub fn roll_damage(&mut self) -> Option<u32> {
        let min_dmg = self.ai_ownership().min_damage;
        let max_dmg = self.ai_ownership().max_damage;
        if min_dmg > max_dmg {
            self.runtime_like_cpp_mut()
                .invalidate_runtime_rng_authority_like_cpp();
            return None;
        }
        if min_dmg == max_dmg {
            let _ = self
                .runtime_like_cpp_mut()
                .runtime_rng_like_cpp_mut()
                .next_u32();
            return Some(min_dmg);
        }
        Some(
            self.runtime_like_cpp_mut()
                .runtime_rng_like_cpp_mut()
                .gen_range(min_dmg..=max_dmg),
        )
    }

    /// `UNIT_FIELD_BASEATTACKTIME` for `BASE_ATTACK`, clamped the way C++
    /// clamps a template value of 0 at load (`ObjectMgr.cpp:1100-1104`).
    ///
    /// The legacy bridge read the same value through `CreatureCreateData`,
    /// which `WorldCreature::create_data_from_canonical_like_cpp` builds from
    /// this exact unit field with the same clamp, and which the production
    /// loaded-grid registry installs back onto the unit
    /// (`creature_registry.rs`). The two sources therefore agree for every
    /// creature the loaded-grid path publishes.
    pub fn base_attack_time_like_cpp(&self) -> u64 {
        match self.unit().base_attack_speed()[WeaponAttackType::BaseAttack as usize] {
            0 => u64::from(BASE_ATTACK_TIME_LIKE_CPP),
            time => u64::from(time),
        }
    }

    pub fn can_swing(&self) -> bool {
        self.is_alive()
            && self.ai_state() == CreatureAiState::InCombat
            && self
                .runtime_like_cpp()
                .runtime_elapsed_ms_like_cpp()
                .saturating_sub(self.ai_ownership().last_swing_ms)
                >= self.ai_ownership().swing_timer_ms
    }

    pub fn record_swing(&mut self) {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        let base_attack_time = self.base_attack_time_like_cpp();
        let ai = self.ai_ownership_mut();
        ai.last_swing_ms = now_ms;
        ai.swing_timer_ms = base_attack_time;
    }

    pub fn record_failed_swing_retry_like_cpp(&mut self) {
        let now_ms = self.runtime_like_cpp().runtime_elapsed_ms_like_cpp();
        let ai = self.ai_ownership_mut();
        ai.last_swing_ms = now_ms;
        ai.swing_timer_ms = 100;
    }

    /// Remaining milliseconds until this creature's next main-hand melee swing.
    #[must_use]
    pub fn remaining_swing_timer_ms_like_cpp(&self) -> u32 {
        let elapsed = self
            .runtime_like_cpp()
            .runtime_elapsed_ms_like_cpp()
            .saturating_sub(self.ai_ownership().last_swing_ms);
        self.ai_ownership()
            .swing_timer_ms
            .saturating_sub(elapsed)
            .min(u64::from(u32::MAX)) as u32
    }

    /// Shorten this creature's active swing timer after parrying (`Unit::DealMeleeDamage`,
    /// `Unit.cpp:1475-1506`), preserving the `last_swing_ms` anchor so `can_swing()` fires
    /// `new_remaining_ms` from the creature's current runtime clock.
    pub fn apply_parry_haste_timer_like_cpp(&mut self, new_remaining_ms: u32) {
        let elapsed = self
            .runtime_like_cpp()
            .runtime_elapsed_ms_like_cpp()
            .saturating_sub(self.ai_ownership().last_swing_ms);
        self.ai_ownership_mut().swing_timer_ms =
            elapsed.saturating_add(u64::from(new_remaining_ms));
    }

    /// Canonical accessor: the creature-local elapsed time lives on
    /// [`CreatureRuntimeLikeCpp`], and this owner is the only writer.
    pub const fn runtime_elapsed_ms_like_cpp(&self) -> u64 {
        self.runtime_like_cpp().runtime_elapsed_ms_like_cpp()
    }

    pub fn advance_runtime_clock_like_cpp(&mut self, diff_ms: u32) {
        self.runtime_like_cpp_mut()
            .advance_runtime_clock_like_cpp(diff_ms);
    }

    pub fn runtime_rng_authority_complete_like_cpp(&self) -> bool {
        self.runtime_like_cpp()
            .runtime_rng_authority_complete_like_cpp()
    }

    /// Permanently tombstone exact creature-spell RNG authority for this loaded
    /// creature. C++ keeps the same generator across combat resets, so neither
    /// a new target nor a new engagement epoch can restore a provable draw
    /// position. Existing transitional melee and movement continue to consume
    /// their best-effort stream so an unrepresented spell cannot freeze normal
    /// gameplay.
    pub fn invalidate_runtime_rng_authority_like_cpp(&mut self) {
        self.runtime_like_cpp_mut()
            .invalidate_runtime_rng_authority_like_cpp();
    }

    #[cfg(test)]
    pub fn seed_runtime_rng_like_cpp(&mut self, seed: u64) {
        self.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(seed);
    }

    #[cfg(test)]
    pub fn backdate_runtime_clock_for_test(&mut self, elapsed: std::time::Duration) {
        self.runtime_like_cpp_mut()
            .set_runtime_elapsed_ms_like_cpp(elapsed.as_millis().min(u128::from(u64::MAX)) as u64);
    }

    pub fn map_id(&self) -> u32 {
        self.unit().world().map_id()
    }

    pub fn instance_id(&self) -> u32 {
        self.unit().world().instance_id()
    }

    pub fn phase_shift(&self) -> &PhaseShift {
        self.unit().world().phase_shift()
    }

    pub fn current_hp(&self) -> u32 {
        self.current_health().min(u64::from(u32::MAX)) as u32
    }

    pub fn max_hp(&self) -> u32 {
        self.max_health().min(u64::from(u32::MAX)) as u32
    }

    pub fn npc_flags(&self) -> u32 {
        self.ai_ownership().npc_flags
    }

    pub fn npc_flags2(&self) -> u32 {
        self.ai_ownership().npc_flags2
    }

    pub fn npc_flags_mask_like_cpp(&self) -> u64 {
        (u64::from(self.npc_flags2()) << 32) | u64::from(self.npc_flags())
    }

    pub fn unit_flags(&self) -> u32 {
        self.ai_ownership().unit_flags
    }

    pub fn display_id(&self) -> u32 {
        self.ai_ownership().display_id
    }

    pub fn faction(&self) -> u32 {
        self.ai_ownership().faction
    }

    pub fn min_dmg(&self) -> u32 {
        self.ai_ownership().min_damage
    }

    pub fn max_dmg(&self) -> u32 {
        self.ai_ownership().max_damage
    }

    pub fn state(&self) -> CreatureAiState {
        self.ai_state()
    }

    pub fn unit_flags2_like_cpp(&self) -> UnitFlags2 {
        self.unit().unit_flags2_like_cpp()
    }
}
