//! Data retained by a cast or a queued player request, without packet serialization.
//! C++: Spell.h / SpellCastTargets and Player::_pendingSpellCastRequest.

use std::time::Instant;
use wow_core::{ObjectGuid, Position};

pub const TRIGGERED_IGNORE_GCD_LIKE_CPP: u32 = 0x0000_0001;
pub const TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP: u32 = 0x0000_0002;
pub const TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP: u32 = 0x0000_0004;
pub const TRIGGERED_IGNORE_CAST_ITEM_LIKE_CPP: u32 = 0x0000_0008;
pub const TRIGGERED_CAST_DIRECTLY_LIKE_CPP: u32 = 0x0000_0080;
/// C++ `TRIGGERED_IGNORE_SHAPESHIFT` (`SpellDefines.h:252`).
pub const TRIGGERED_IGNORE_SHAPESHIFT_LIKE_CPP: u32 = 0x0000_0400;
pub const TRIGGERED_FULL_MASK_LIKE_CPP: u32 = 0x0007_FFFF;

/// Resolve C++ `SpellEffectInfo::MiscValue` into the target area id.
pub fn bind_area_id_like_cpp(effect_misc_value: i32, current_area_id: u32) -> u32 {
    if effect_misc_value != 0 {
        effect_misc_value as u32
    } else {
        current_area_id
    }
}

/// Item identity retained by the represented battle-pet acquisition effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellCastBattlePetItemModifiersLikeCpp {
    /// Stable identity of the caged item consumed by C++
    /// `SPELL_EFFECT_UNCAGE_BATTLEPET`.
    pub source_item_guid: ObjectGuid,
    pub species_id: u32,
    pub breed_data: u32,
    pub level: u16,
    pub display_id: u32,
}

/// Fixed-capacity `Copy` snapshot of C++ `Spell::m_powerCost` consumed during
/// `Spell::TakePower` (`Spell.cpp:3819, 5378-5447`), carried into effect
/// calculation (`PointsPerResource`), `WorldObject::CalcSpellDuration`, and
/// `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS` refunds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpellConsumedPowerCostsLikeCpp {
    pub entries: [(i8, i32); 4],
    pub len: u8,
}

impl SpellConsumedPowerCostsLikeCpp {
    #[inline]
    pub fn push(&mut self, power_type: i8, amount: i32) {
        let idx = usize::from(self.len);
        if idx < self.entries.len() {
            self.entries[idx] = (power_type, amount);
            self.len += 1;
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[(i8, i32)] {
        &self.entries[..usize::from(self.len).min(self.entries.len())]
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn amount_for_power_type(&self, power_type: i8) -> Option<i32> {
        self.as_slice()
            .iter()
            .find(|&&(pt, _)| pt == power_type)
            .map(|&(_, amt)| amt)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpellCastMetadata {
    pub from_client: bool,
    /// Present only for the prepared normal client-request lifecycle. The
    /// request identity is mapped by SpellPrepare, never used as server CastID.
    pub client_cast_id: Option<ObjectGuid>,
    /// Stamp of the admitted residence, not another owner or a lifetime lease.
    /// The map adapter rechecks it before consuming a prepared client cast.
    pub prepared_residence_revision: Option<u64>,
    pub client_started_global_cooldown: bool,
    /// C++ `TriggerCastFlags`, distinct from packet CastFlags.
    pub trigger_cast_flags_like_cpp: u32,
    /// The exact SpellInfo key selected from the caster's current Map.
    pub actual_spell_difficulty_id_like_cpp: Option<u8>,
    /// Overrides the visible/effect caster for represented triggered casts.
    /// Normal player casts leave this empty and use the logged-in player GUID.
    pub caster_guid_override: Option<ObjectGuid>,
    /// C++ `Spell::m_originalCasterGUID`: kept distinct from the caster in
    /// `SMSG_SPELL_GO` and from `caster_guid_override`.
    pub original_caster_guid: Option<ObjectGuid>,
    /// C++ `SpellCastData::CastFlags` for the emitted `SMSG_SPELL_GO`.
    pub cast_flags: u32,
    pub misc: [i32; 2],
    pub cast_item_entry: Option<u32>,
    pub cast_item_guid: Option<ObjectGuid>,
    pub cast_item_level: Option<u32>,
    pub cast_item_battle_pet_modifiers: Option<SpellCastBattlePetItemModifiersLikeCpp>,
    pub cast_flags_ex: u32,
    pub original_cast_id: ObjectGuid,
    pub unit_target_battle_pet_companion_guid: Option<ObjectGuid>,
    pub restore_last_spell_cast_time_on_power_failure: bool,
    pub previous_last_spell_cast_time_on_power_failure: Option<Instant>,
    /// A server-normal cast starts its GCD during prepare like C++.
    pub server_normal_started_global_cooldown: bool,
    pub server_normal_cast_like_cpp: bool,
    /// C++ `SpellCastTargets::HasTraj()`, which is `m_speed != 0` after
    /// `HandleCastSpellOpcode` copies the request's `MissileTrajectory.Speed`.
    pub request_has_trajectory_like_cpp: bool,
    /// C++ `SpellCastTargets::m_pitch`, written back by `SendSpellGo` as
    /// `MissileTrajectory.Pitch` under `CAST_FLAG_ADJUST_MISSILE`.
    pub request_trajectory_pitch_like_cpp: f32,
    /// C++ `SpellCastTargets::m_speed`, used by `CalculateDelayMomentForDst`
    /// when `HasTraj()` is true (`Spell.cpp:851-856`).
    pub request_trajectory_speed_like_cpp: f32,
    /// C++ `Spell::m_delayMoment` (`Spell.cpp:4856`), written into
    /// `MissileTrajectory.TravelTime` when `CAST_FLAG_ADJUST_MISSILE` is set.
    pub missile_travel_time_ms_like_cpp: u32,
    /// C++ `Spell::m_delayAtDamageCount` (`Spell.h:693-700`), capped at 2
    /// pushbacks per cast (`Spell::IsDelayableNoMore`).
    pub delay_at_damage_count: u8,
    /// True when executing the deferred impact phase of a missile spell
    /// (`SPELL_STATE_DELAYED` -> `Spell::handle_delayed`) after `SMSG_SPELL_GO`
    /// and costs/cooldowns were already published at launch.
    pub delayed_missile_impact_like_cpp: bool,
    /// Optional remaining-time override for the race-selected spirit-healer
    /// sickness aura. Its maximum duration continues to come from SpellDuration.
    pub resurrection_sickness_remaining_ms: Option<u32>,
    /// C++ `Spell::m_triggeredByAuraSpell`: the aura spell ID that triggered
    /// this cast via proc, preventing an aura from re-proccing off itself
    /// (`SpellAuras.cpp:1805`).
    pub triggering_aura_spell_id_like_cpp: Option<i32>,
    /// C++ `Spell::m_procChainLength` (`Unit.cpp:5387`), capped at
    /// `ProcChainHardLimit = 10` to prevent infinite proc recursion.
    pub proc_chain_length_like_cpp: i32,
    /// C++ `SPELLVALUE_BASE_POINT0` override used by
    /// `SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE` (`SpellAuraEffects.cpp:5980`)
    /// and `SPELL_EFFECT_TRIGGER_SPELL_WITH_VALUE` (`SpellEffects.cpp:576`).
    pub triggered_effect_base_points_override_like_cpp: Option<i32>,
    /// Recursion guard for `SPELL_EFFECT_TRIGGER_SPELL*` chains (#34).
    pub trigger_depth_like_cpp: u8,
    /// C++ `Spell::m_runesState` (`Spell.cpp:4841, 5486`): Death Knight ready-rune
    /// bitmask captured immediately prior to `TakePower` / `EffectActivateRune`.
    pub start_runes_state_like_cpp: Option<u8>,
    /// C++ `Spell::m_powerCost` snapshot captured at `TakePower` (`Spell.cpp:3819`)
    /// so combo-point finishers (`PointsPerResource` & `CalcSpellDuration`) and
    /// `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS` observe the exact consumed power.
    pub consumed_power_costs_like_cpp: SpellConsumedPowerCostsLikeCpp,
}

impl Default for SpellCastMetadata {
    fn default() -> Self {
        Self {
            from_client: false,
            client_cast_id: None,
            prepared_residence_revision: None,
            client_started_global_cooldown: false,
            trigger_cast_flags_like_cpp: 0,
            actual_spell_difficulty_id_like_cpp: None,
            caster_guid_override: None,
            original_caster_guid: None,
            cast_flags: 0,
            misc: [0, 0],
            cast_item_entry: None,
            cast_item_guid: None,
            cast_item_level: None,
            cast_item_battle_pet_modifiers: None,
            cast_flags_ex: 0,
            original_cast_id: ObjectGuid::EMPTY,
            unit_target_battle_pet_companion_guid: None,
            restore_last_spell_cast_time_on_power_failure: false,
            previous_last_spell_cast_time_on_power_failure: None,
            server_normal_started_global_cooldown: false,
            server_normal_cast_like_cpp: false,
            request_has_trajectory_like_cpp: false,
            request_trajectory_pitch_like_cpp: 0.0,
            request_trajectory_speed_like_cpp: 0.0,
            missile_travel_time_ms_like_cpp: 0,
            delay_at_damage_count: 0,
            delayed_missile_impact_like_cpp: false,
            resurrection_sickness_remaining_ms: None,
            triggering_aura_spell_id_like_cpp: None,
            proc_chain_length_like_cpp: 0,
            triggered_effect_base_points_override_like_cpp: None,
            trigger_depth_like_cpp: 0,
            start_runes_state_like_cpp: None,
            consumed_power_costs_like_cpp: SpellConsumedPowerCostsLikeCpp::default(),
        }
    }
}

impl SpellCastMetadata {
    pub fn original_cast_id_or(self, cast_id: ObjectGuid) -> ObjectGuid {
        if self.original_cast_id.is_empty() && self.client_cast_id.is_none() {
            cast_id
        } else {
            self.original_cast_id
        }
    }
}

/// C++ SpellCastTargets location and optional transport-relative coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SpellCastLocationLikeCpp {
    pub transport: ObjectGuid,
    pub position: Position,
}

/// Retained target values; decoding and encoding belong to the packet adapter.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpellCastTargetsLikeCpp {
    pub flags: u32,
    pub unit: ObjectGuid,
    pub item: ObjectGuid,
    pub src_location: Option<SpellCastLocationLikeCpp>,
    pub dst_location: Option<SpellCastLocationLikeCpp>,
    pub orientation: Option<f32>,
    pub map_id: Option<i32>,
    pub name: String,
}

/// C++ `SpellCastVisual::SpellXSpellVisualID` (`CombatLogPacketsCommon.h`); its stream operators
/// serialize only `SpellXSpellVisualID` (`CombatLogPacketsCommon.cpp`), while the script visual remains
/// retained internally.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpellCastVisualLikeCpp {
    pub spell_visual_id: u32,
    pub script_visual_id: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpellCastState {
    pub spell_id: i32,
    pub target_guid: ObjectGuid,
    pub target_data: SpellCastTargetsLikeCpp,
    pub cast_id: ObjectGuid,
    pub cast_start_time: Instant,
    pub cast_time_ms: u32,
    pub spell_visual: SpellCastVisualLikeCpp,
    pub metadata: SpellCastMetadata,
}

/// Active channeled spell owned by `Unit`'s spell subsystem (`CURRENT_CHANNELED_SPELL`,
/// `SPELL_STATE_CASTING` in `Spell.cpp:3967-3999`, `4254-4290`, `5185-5295`, `7784-7828`).
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveChannelStateLikeCpp {
    pub spell_id: i32,
    pub cast_id: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub target_data: SpellCastTargetsLikeCpp,
    pub spell_visual: SpellCastVisualLikeCpp,
    pub metadata: SpellCastMetadata,
    pub started_at: Instant,
    /// Original channel duration (`m_channeledDuration`) used for 25% pushback math.
    pub total_duration_ms: u32,
    /// Effective channel end offset from `started_at`; reduced on `DelayedChannel()`.
    pub effective_duration_ms: u32,
    /// C++ `Spell::m_delayAtDamageCount` (capped at 2).
    pub delay_at_damage_count: u8,
    pub channel_interrupt_flags: [u32; 2],
    pub channel_objects: Vec<ObjectGuid>,
    /// Optional ground-AOE `DynamicObject` spawned by this channeled spell.
    pub dynamic_object_guid: Option<ObjectGuid>,
    /// Whether single-target alive tracking stops the channel if `target_guid` dies/leaves.
    pub requires_alive_unit_target: bool,
}

impl ActiveChannelStateLikeCpp {
    pub fn remaining_ms(&self) -> u32 {
        self.effective_duration_ms
            .saturating_sub(self.started_at.elapsed().as_millis() as u32)
    }

    pub fn is_expired(&self) -> bool {
        self.remaining_ms() == 0
    }

    /// C++ `Spell::DelayedChannel` (`Spell.cpp:7784-7828`): max 2 pushbacks,
    /// base 25% of `total_duration_ms` reduced by `delay_reduce_pct` (0..=100).
    /// Returns `Some((actual_delay_ms, new_remaining_ms))` when applied.
    pub fn apply_damage_pushback_like_cpp(&mut self, delay_reduce_pct: i32) -> Option<(u32, u32)> {
        if self.delay_at_damage_count >= 2 {
            return None;
        }
        self.delay_at_damage_count += 1;

        if delay_reduce_pct >= 100 {
            return None;
        }
        let base_delay = (self.total_duration_ms / 4) as i64;
        let scaled = base_delay - (base_delay * i64::from(delay_reduce_pct)) / 100;
        let delay_ms = scaled.max(0) as u32;
        if delay_ms == 0 {
            return None;
        }
        let remaining = self.remaining_ms();
        let actual_delay = delay_ms.min(remaining);
        self.effective_duration_ms = self.effective_duration_ms.saturating_sub(actual_delay);
        let new_remaining = self.remaining_ms();
        Some((actual_delay, new_remaining))
    }
}

/// In-flight missile / delayed spell (`SPELL_STATE_DELAYED`, `Spell.cpp:3854-3868`, `4031-4130`).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingDelayedSpellImpactLikeCpp {
    pub spell_id: i32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub cast_id: ObjectGuid,
    pub spell_visual: SpellCastVisualLikeCpp,
    pub target_data: SpellCastTargetsLikeCpp,
    pub metadata: SpellCastMetadata,
    pub prepared_residence_revision: Option<u64>,
    pub fire_at: Instant,
    pub travel_time_ms: u32,
}

/// Canonical tracking state for an active area-spell `DynamicObject`
/// (`SPELL_EFFECT_PERSISTENT_AREA_AURA`, `SpellEffects.cpp:1441-1486`).
/// The `DynamicObject` entity itself remains owned by `Map::entity_world`.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveAreaSpellLikeCpp {
    pub dynamic_object_guid: ObjectGuid,
    pub spell_id: i32,
    pub difficulty_id: u8,
    pub spell_visual_id: u32,
    pub cast_id: ObjectGuid,
    pub caster_guid: ObjectGuid,
    pub center: Position,
    pub radius: f32,
    pub expires_at: Instant,
    /// Units currently inside this area spell's radius (updated on tick for enter/leave).
    pub inside_targets: Vec<ObjectGuid>,
    /// Units currently carrying this `DynamicObject`'s applied `PersistentAreaAura`
    /// (`DynObjAura::UpdateTargetMap`, `SpellAuras.cpp:619-730`).
    pub applied_targets: Vec<ObjectGuid>,
}

/// C++ `CURRENT_AUTOREPEAT_SPELL` (`Unit.cpp:2897-2930`): active auto-repeating
/// ranged spell (Hunter `Auto Shot` `75` or Wand `Shoot` `5019`).
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveAutoRepeatSpellLikeCpp {
    pub spell_id: i32,
    pub cast_id: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub target_data: SpellCastTargetsLikeCpp,
    pub spell_visual: SpellCastVisualLikeCpp,
    pub metadata: SpellCastMetadata,
    pub started_at: Instant,
}

/// C++ `CURRENT_MELEE_SPELL` (`Spell.cpp:7906-7907`, `Unit.cpp:2185-2186`):
/// queued on-next-swing melee spell (`Heroic Strike`, `Cleave`, `Maul`,
/// `Raptor Strike`, `Rune Strike`).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingNextMeleeSpellLikeCpp {
    pub spell_id: i32,
    pub cast_id: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub target_data: SpellCastTargetsLikeCpp,
    pub spell_visual: SpellCastVisualLikeCpp,
    pub metadata: SpellCastMetadata,
    /// Stamped `true` by `Unit::AttackerStateUpdate` when a ready non-extra
    /// `BASE_ATTACK` swing consumes `CurrentSpellSlot::Melee` instead of a
    /// white main-hand swing; drained and executed by the spell driver.
    pub ready_for_execution: bool,
    pub triggered_target_guid: Option<ObjectGuid>,
}

/// Existing represented cast execution policy, owned by Unit's spell subsystem.
/// Timestamp semantics are retained until convergence with full SpellHistory policy.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CastExecutionStateLikeCpp {
    pub active: Option<SpellCastState>,
    pub active_channel: Option<ActiveChannelStateLikeCpp>,
    pub active_auto_repeat: Option<ActiveAutoRepeatSpellLikeCpp>,
    pub pending_melee_spell: Option<PendingNextMeleeSpellLikeCpp>,
    pub delayed_impacts: Vec<PendingDelayedSpellImpactLikeCpp>,
    pub active_area_spells: Vec<ActiveAreaSpellLikeCpp>,
    pub last_cast_time: Option<Instant>,
    pub last_cast_time_per_spell: std::collections::HashMap<i32, Instant>,
}

impl CastExecutionStateLikeCpp {
    /// Represented counterpart of C++ Unit::InterruptSpell. The caller selects
    /// the eligible slot/spell; `None` cancels any retained active cast.
    /// Pending player requests and packet publication are separate transitions.
    pub fn interrupt_active_cast(&mut self, spell_id: Option<i32>) -> bool {
        self.take_interrupted_cast(spell_id).is_some()
    }

    pub fn take_interrupted_cast(&mut self, spell_id: Option<i32>) -> Option<SpellCastState> {
        if !self
            .active
            .as_ref()
            .is_some_and(|cast| spell_id.is_none_or(|id| cast.spell_id == id))
        {
            return None;
        }
        let cast = self.active.take()?;
        if cast.metadata.client_started_global_cooldown
            || cast.metadata.server_normal_started_global_cooldown
        {
            self.last_cast_time = None;
        }
        Some(cast)
    }

    pub fn take_interrupted_channel(
        &mut self,
        spell_id: Option<i32>,
    ) -> Option<ActiveChannelStateLikeCpp> {
        if !self
            .active_channel
            .as_ref()
            .is_some_and(|channel| spell_id.is_none_or(|id| channel.spell_id == id))
        {
            return None;
        }
        self.active_channel.take()
    }

    pub fn take_interrupted_auto_repeat(
        &mut self,
        spell_id: Option<i32>,
    ) -> Option<ActiveAutoRepeatSpellLikeCpp> {
        if !self
            .active_auto_repeat
            .as_ref()
            .is_some_and(|repeat| spell_id.is_none_or(|id| repeat.spell_id == id))
        {
            return None;
        }
        self.active_auto_repeat.take()
    }

    pub fn take_interrupted_melee_spell(
        &mut self,
        spell_id: Option<i32>,
    ) -> Option<PendingNextMeleeSpellLikeCpp> {
        if !self
            .pending_melee_spell
            .as_ref()
            .is_some_and(|melee| spell_id.is_none_or(|id| melee.spell_id == id))
        {
            return None;
        }
        self.pending_melee_spell.take()
    }

    pub fn take_ready_melee_spell(&mut self) -> Option<PendingNextMeleeSpellLikeCpp> {
        if self
            .pending_melee_spell
            .as_ref()
            .is_some_and(|melee| melee.ready_for_execution)
        {
            self.pending_melee_spell.take()
        } else {
            None
        }
    }

    pub fn take_expired_channel(&mut self) -> Option<ActiveChannelStateLikeCpp> {
        if self
            .active_channel
            .as_ref()
            .is_some_and(ActiveChannelStateLikeCpp::is_expired)
        {
            self.active_channel.take()
        } else {
            None
        }
    }

    /// C++ `Spell::Delayed` (`Spell.cpp:7748-7782`): max 2 pushbacks,
    /// base 500ms reduced by `delay_reduce_pct` (0..=100), clamped so remaining
    /// time never exceeds `cast_time_ms`. Returns `Some(actual_delay_ms)`.
    pub fn delay_active_cast_like_cpp(&mut self, delay_reduce_pct: i32) -> Option<u32> {
        let cast = self.active.as_mut()?;
        if cast.cast_time_ms == 0 {
            return None;
        }
        if cast.metadata.delay_at_damage_count >= 2 {
            return None;
        }
        cast.metadata.delay_at_damage_count += 1;

        if delay_reduce_pct >= 100 {
            return None;
        }
        let base_delay: i64 = 500;
        let scaled = base_delay - (base_delay * i64::from(delay_reduce_pct)) / 100;
        let delay_ms = scaled.max(0) as u32;
        if delay_ms == 0 {
            return None;
        }
        let elapsed_ms = cast.cast_start_time.elapsed().as_millis() as u32;
        let remaining_ms = cast.cast_time_ms.saturating_sub(elapsed_ms);
        let actual_delay = if remaining_ms.saturating_add(delay_ms) > cast.cast_time_ms {
            cast.cast_time_ms.saturating_sub(remaining_ms)
        } else {
            delay_ms
        };
        if actual_delay == 0 {
            return None;
        }
        cast.cast_start_time += std::time::Duration::from_millis(u64::from(actual_delay));
        Some(actual_delay)
    }

    /// C++ `Spell::DelayedChannel` (`Spell.cpp:7784-7828`) on the active channel.
    /// Returns `Some((actual_delay_ms, new_remaining_ms, dynamic_object_guid))`.
    pub fn delay_active_channel_like_cpp(
        &mut self,
        delay_reduce_pct: i32,
    ) -> Option<(u32, u32, Option<ObjectGuid>)> {
        let channel = self.active_channel.as_mut()?;
        let (actual_delay, new_remaining) =
            channel.apply_damage_pushback_like_cpp(delay_reduce_pct)?;
        Some((actual_delay, new_remaining, channel.dynamic_object_guid))
    }

    pub fn take_ready_delayed_impacts(&mut self) -> Vec<PendingDelayedSpellImpactLikeCpp> {
        let now = Instant::now();
        let mut ready = Vec::new();
        let mut pending = Vec::with_capacity(self.delayed_impacts.len());
        for impact in self.delayed_impacts.drain(..) {
            if impact.fire_at <= now {
                ready.push(impact);
            } else {
                pending.push(impact);
            }
        }
        self.delayed_impacts = pending;
        ready
    }

    pub fn remaining_cast_ms(&self) -> u32 {
        self.active.as_ref().map_or(0, |cast| {
            cast.cast_time_ms
                .saturating_sub(cast.cast_start_time.elapsed().as_millis() as u32)
        })
    }

    pub fn remaining_channel_ms(&self) -> u32 {
        self.active_channel
            .as_ref()
            .map_or(0, ActiveChannelStateLikeCpp::remaining_ms)
    }

    /// Remaining time of either an active preparing cast or an active channel,
    /// used by `Player::RequestSpellCast` (`<= 400ms` spell-queue window).
    pub fn remaining_blocking_cast_or_channel_ms(&self) -> u32 {
        self.remaining_cast_ms().max(self.remaining_channel_ms())
    }

    /// Retains the existing Instant-based cooldown policy; this is not a claim
    /// of complete C++ SpellHistory policy or diff-timer convergence.
    pub fn remaining_global_cooldown_ms(&self, cooldown_ms: u32) -> u32 {
        self.last_cast_time.map_or(0, |last| {
            cooldown_ms.saturating_sub(last.elapsed().as_millis() as u32)
        })
    }

    /// C++ Spell::update (PREPARING) executes only when its timer is ready.
    /// Consume once and retain the prior timestamp for the represented late
    /// power-failure rollback. The returned value is an execution outcome, not
    /// a copied live cast; effect execution and delivery belong to the caller.
    pub fn take_ready_cast(&mut self) -> Option<SpellCastState> {
        let elapsed_ms = self.active.as_ref()?.cast_start_time.elapsed().as_millis() as u32;
        self.take_ready_cast_after_elapsed(elapsed_ms, Instant::now)
    }

    fn take_ready_cast_after_elapsed(
        &mut self,
        elapsed_ms: u32,
        timestamp: impl FnOnce() -> Instant,
    ) -> Option<SpellCastState> {
        if elapsed_ms < self.active.as_ref()?.cast_time_ms {
            return None;
        }
        let mut cast = self.active.take()?;
        if cast.metadata.client_cast_id.is_some() || cast.metadata.server_normal_cast_like_cpp {
            // Normal client casts start GCD during preparation. Consuming a
            // ready cast must not restart it or apply the old triggered-cast
            // timestamp rollback policy to that already-published start.
            return Some(cast);
        }
        cast.metadata.restore_last_spell_cast_time_on_power_failure = true;
        cast.metadata.previous_last_spell_cast_time_on_power_failure = self.last_cast_time;
        self.last_cast_time = Some(timestamp());
        Some(cast)
    }
}

/// Represented player-caster queue payload; cancellation does not cancel the active cast.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingSpellCastRequestLikeCpp {
    pub cast_id: ObjectGuid,
    pub spell_id: i32,
    pub casting_unit_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub target_data: SpellCastTargetsLikeCpp,
    pub spell_visual: SpellCastVisualLikeCpp,
    pub metadata: SpellCastMetadata,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_area_id_preserves_signed_misc_bits() {
        assert_eq!(bind_area_id_like_cpp(777, 34), 777);
        assert_eq!(bind_area_id_like_cpp(0, 34), 34);
        assert_eq!(bind_area_id_like_cpp(-1, 34), u32::MAX);
    }
    use std::time::Duration;

    #[test]
    fn prepared_client_cast_consumes_once_without_restarting_global_cooldown() {
        let started = Instant::now();
        let mut active = cast(started, 1_500);
        active.metadata.client_cast_id = Some(ObjectGuid::EMPTY);
        active.metadata.client_started_global_cooldown = true;
        let mut execution = CastExecutionStateLikeCpp {
            active: Some(active),
            last_cast_time: Some(started),
            ..Default::default()
        };
        assert!(
            execution
                .take_ready_cast_after_elapsed(1_499, || panic!("not ready"))
                .is_none()
        );
        assert!(
            execution
                .take_ready_cast_after_elapsed(1_500, || panic!("client GCD already started"))
                .is_some()
        );
        assert_eq!(execution.last_cast_time, Some(started));
        assert!(
            execution
                .take_ready_cast_after_elapsed(1_501, || panic!("already consumed"))
                .is_none()
        );
    }

    #[test]
    fn cancellation_clears_only_the_matching_prepared_cast_global_cooldown() {
        let started = Instant::now();
        let mut active = cast(started, 1_500);
        active.metadata.client_cast_id = Some(ObjectGuid::EMPTY);
        active.metadata.client_started_global_cooldown = true;
        let id = active.spell_id;
        let mut execution = CastExecutionStateLikeCpp {
            active: Some(active),
            last_cast_time: Some(started),
            ..Default::default()
        };
        assert!(execution.take_interrupted_cast(Some(id + 1)).is_none());
        assert_eq!(execution.last_cast_time, Some(started));
        assert!(execution.take_interrupted_cast(Some(id)).is_some());
        assert!(execution.last_cast_time.is_none());
        assert!(execution.active.is_none());
    }

    fn cast(start: Instant, cast_time_ms: u32) -> SpellCastState {
        SpellCastState {
            spell_id: 133,
            target_guid: ObjectGuid::create_player(1, 42),
            target_data: SpellCastTargetsLikeCpp {
                name: "retained target".into(),
                ..Default::default()
            },
            cast_id: ObjectGuid::new(6, 17),
            cast_start_time: start,
            cast_time_ms,
            spell_visual: SpellCastVisualLikeCpp {
                spell_visual_id: 12,
                script_visual_id: 23,
            },
            metadata: SpellCastMetadata::default(),
        }
    }

    #[test]
    fn readiness_preserves_unready_state_and_consumes_at_exact_boundary_once() {
        let stamp = Instant::now();
        let mut execution = CastExecutionStateLikeCpp {
            active: Some(cast(stamp, 1_500)),
            last_cast_time: Some(stamp - Duration::from_secs(5)),
            last_cast_time_per_spell: [(133, stamp)].into_iter().collect(),
            ..Default::default()
        };
        let before = execution.clone();
        assert!(
            execution
                .take_ready_cast_after_elapsed(1_499, || panic!("unready cast must not stamp"))
                .is_none()
        );
        assert_eq!(execution, before);

        let ready = execution
            .take_ready_cast_after_elapsed(1_500, || stamp)
            .unwrap();
        let mut expected = before.active.unwrap();
        expected
            .metadata
            .restore_last_spell_cast_time_on_power_failure = true;
        expected
            .metadata
            .previous_last_spell_cast_time_on_power_failure = before.last_cast_time;
        assert_eq!(
            ready, expected,
            "retain every target, visual and cast field"
        );
        assert!(execution.active.is_none());
        assert_eq!(execution.last_cast_time, Some(stamp));
        assert_eq!(
            execution.last_cast_time_per_spell,
            before.last_cast_time_per_spell
        );
        let completed = execution.clone();
        assert!(
            execution
                .take_ready_cast_after_elapsed(1_501, || panic!("empty cast must not stamp"))
                .is_none()
        );
        assert_eq!(execution, completed);
    }

    #[test]
    fn instant_cast_is_ready_without_a_previous_timestamp() {
        let stamp = Instant::now();
        let mut execution = CastExecutionStateLikeCpp {
            active: Some(cast(stamp, 0)),
            ..Default::default()
        };
        let ready = execution
            .take_ready_cast_after_elapsed(0, || stamp)
            .unwrap();
        assert!(ready.metadata.restore_last_spell_cast_time_on_power_failure);
        assert_eq!(
            ready
                .metadata
                .previous_last_spell_cast_time_on_power_failure,
            None
        );
        assert_eq!(execution.last_cast_time, Some(stamp));
        assert!(execution.last_cast_time_per_spell.is_empty());
    }

    #[test]
    fn interruption_matches_exact_or_any_spell_without_erasing_timestamps() {
        let stamp = Instant::now();
        for selected in [None, Some(133)] {
            let mut execution = CastExecutionStateLikeCpp {
                active: Some(cast(stamp, 1_500)),
                last_cast_time: Some(stamp),
                last_cast_time_per_spell: [(133, stamp)].into_iter().collect(),
                ..Default::default()
            };
            let before = execution.clone();
            assert!(!execution.interrupt_active_cast(Some(134)));
            assert_eq!(execution, before);
            assert!(execution.interrupt_active_cast(selected));
            assert!(!execution.interrupt_active_cast(selected));
            assert!(execution.active.is_none());
            assert_eq!(execution.last_cast_time, before.last_cast_time);
            assert_eq!(
                execution.last_cast_time_per_spell,
                before.last_cast_time_per_spell
            );
        }
    }

    #[test]
    fn absent_and_expired_cast_or_cooldown_report_zero_without_mutation() {
        let empty = CastExecutionStateLikeCpp::default();
        assert_eq!(empty.remaining_cast_ms(), 0);
        assert_eq!(empty.remaining_global_cooldown_ms(1_500), 0);
        let start = Instant::now() - Duration::from_secs(10);
        let execution = CastExecutionStateLikeCpp {
            active: Some(cast(start, 1_500)),
            last_cast_time: Some(start),
            ..Default::default()
        };
        let before = execution.clone();
        assert_eq!(execution.remaining_cast_ms(), 0);
        assert_eq!(execution.remaining_global_cooldown_ms(1_500), 0);
        assert_eq!(execution.remaining_global_cooldown_ms(0), 0);
        assert_eq!(execution, before);
    }
}
