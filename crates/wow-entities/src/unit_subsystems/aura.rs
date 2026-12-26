// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit aura subsystem.

use super::*;
use std::collections::BTreeMap;

mod application_order;
mod area_aura;
mod duration;
mod healing_mods;
mod periodic;
mod proc_state;
mod reactives_and_health;
mod trigger_on_change;

pub use area_aura::{
    OwnedUnitAreaAuraEffectLikeCpp, OwnedUnitAreaAuraLikeCpp,
    UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP,
};
pub use duration::legacy_aura_duration_pair;
pub use periodic::PeriodicAuraTickStateLikeCpp;
pub use proc_state::AuraProcRuntimeStateLikeCpp;
pub use reactives_and_health::*;
pub use trigger_on_change::PendingAuraTriggerSpellLikeCpp;

mod queries_and_diminishing;

/// Minimal bridge for TrinityCore `Unit` aura containers.
///
/// This is metadata/state only: it does not run aura scripts, periodic ticks, proc logic,
/// packet emission, or update-field masking by itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AuraSubsystem {
    /// Both persisted Player aura row families were read successfully for
    /// this Player lifetime. Empty runtime containers are authoritative only
    /// while this proof is present.
    persisted_player_aura_authority_complete_like_cpp: bool,
    /// Permanent fail-closed marker for a Player lifetime whose login cast
    /// closure could not be retained losslessly.
    spell_hit_aura_authority_tombstoned_like_cpp: bool,
    /// Whether every aura source omitted from this canonical Unit has been
    /// proven inert for the bounded spell-hit resolution.
    ///
    /// This is deliberately private and defaults to false: an empty set of
    /// runtime containers is not evidence that the backing sources were read.
    spell_hit_aura_authority_inert_like_cpp: bool,
    /// Whether omitted aura sources are proven inert for the AP, spell-power,
    /// armor and effective power-cost values embedded in advanced combat-log
    /// packets.
    ///
    /// This proof is intentionally separate from spell-hit authority: the two
    /// consumers depend on different C++ aura families.
    spell_cast_log_aura_authority_inert_like_cpp: bool,
    /// Difficulty-selected aura metadata used by the canonical threat owner.
    threat_snapshots_like_cpp: HashMap<u8, AuraThreatSnapshotLikeCpp>,
    /// Full represented C++ `AuraApplication` values for this Unit. Packet
    /// projection remains in the session adapter; lifetime and mutation live
    /// with the canonical Unit.
    runtime_applications_like_cpp: HashMap<u8, AuraApplicationLikeCpp>,
    /// Net live effect changes since the last Player phase pass. Ordinary
    /// Units leave this disabled, so their applications retain no work.
    player_phase_changes: Option<BTreeMap<(i32, u8, u32), i32>>,
    /// Player persistence provenance not represented by `AuraApplication`.
    /// This is slot-scoped and expires with the canonical runtime application.
    aura_persistence_metadata_by_slot: HashMap<u8, AuraPersistenceMetadata>,
    /// Provenance of the C++ `Aura` base associated with each active aura
    /// slot. The split-damage combat-log projection needs this identity, but
    /// it must not outlive the slot's application or leak into a replacement.
    aura_cast_provenance_by_slot_like_cpp: HashMap<u8, AuraCastProvenanceLikeCpp>,
    pub owned_auras: Vec<OwnedAuraRef>,
    pub applied_auras: Vec<AppliedAuraRef>,
    pub applied_aura_types: HashMap<i32, Vec<AppliedAuraRef>>,
    pub applied_aura_amounts: HashMap<AppliedAuraRef, i32>,
    /// C++ `AuraEffect::GetMiscValue()`; distinct from effect amount.
    pub applied_aura_misc_values: HashMap<AppliedAuraRef, i32>,
    pub loaded_aura_states_like_cpp: HashMap<AuraRef, LoadedAuraStateLikeCpp>,
    pub visible_auras: HashMap<u8, AuraRef>,
    pub visible_aura_applications_like_cpp: HashMap<u8, VisibleAuraApplicationLikeCpp>,
    pub visible_auras_to_update: HashSet<u8>,
    pub removed_auras: Vec<AuraRef>,
    pub removed_auras_count: u32,
    pub passive_auras_like_cpp: HashSet<AuraRef>,
    pub death_persistent_auras_like_cpp: HashSet<AuraRef>,
    pub interruptible_auras: Vec<AppliedAuraRef>,
    pub aura_interrupt_flags: HashMap<AppliedAuraRef, (u32, u32)>,
    pub aura_state_auras: HashMap<u8, Vec<AppliedAuraRef>>,
    pub aura_state_mask: u32,
    pub interrupt_flags: u32,
    pub interrupt_flags2: u32,
    pub proc_depth: u16,
    pub proc_chain_length: i32,
    pub diminishing: [DiminishingReturnState; DIMINISHING_MAX],
    /// Canonical periodic tick timer per `(aura_slot, effect_index)`
    /// (`AuraEffect::Update`, `SpellAuraEffects.cpp:1080-1102`).
    periodic_ticks_like_cpp: HashMap<(u8, u32), PeriodicAuraTickStateLikeCpp>,
    /// Canonical per-aura-slot proc state (charges, internal cooldown, rPPM
    /// timestamps; `SpellAuras.cpp:1750-1792`, `1997-2012`).
    proc_states_like_cpp: HashMap<u8, AuraProcRuntimeStateLikeCpp>,
    /// C++ `Unit::m_transformSpell`: the spell id of the active transform aura
    /// (`AuraEffect::HandleAuraTransform`), or zero when none is active.
    ///
    /// Kept private so the aura apply/remove paths below stay the only writers;
    /// `Player::IsPolymorphed`/`Player::IsInDisallowedMountForm` are readers.
    transform_spell_like_cpp: i32,
    watch_health_change_triggers_like_cpp: bool,
    watch_power_change_triggers_like_cpp: bool,
    prevents_fleeing_like_cpp: bool,
    pending_health_change_transitions_like_cpp: Vec<(u64, u64)>,
    pending_power_change_transitions_like_cpp: Vec<(wow_constants::PowerType, i32, i32)>,
    pending_aura_trigger_spells_like_cpp: Vec<PendingAuraTriggerSpellLikeCpp>,
    /// Canonical `UnitAura` area-aura ownership records (`UnitAura::FillTargetMap` /
    /// `Aura::UpdateTargetMap`, Wave P2.191).
    owned_unit_area_auras_like_cpp: Vec<OwnedUnitAreaAuraLikeCpp>,
    /// C++ `Unit::m_reactiveTimer` (`Unit.h:588-595`, ms).
    reactive_timers_ms_like_cpp: [u32; 2],
}

/// Represented C++ aura effect families consumed by Player/Unit rules that
/// have not yet been promoted to complete `AuraEffect` execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepresentedAuraEffectLikeCpp {
    FeignDeath,
    FeatherFall,
    Hover,
    SafeFall,
    Fly,
    Ghost,
    Invisibility,
    Mounted,
    SwimSpeed,
    Speed,
    SpeedAlways,
    SpeedNotStack,
    UseNormalMovementSpeed,
    DecreaseSpeed,
    MinimumSpeed,
    MinimumSpeedRate,
    MountedSpeed,
    MountedSpeedAlways,
    MountedSpeedNotStack,
    FlightSpeed,
    VehicleFlightSpeed,
    MountedFlightSpeed,
    MountedFlightSpeedAlways,
    FlightSpeedNotStack,
    ModifyFallDamagePct,
    ModDetectRange,
    ModDetectedRange,
    ModFactionReputationGain,
    ModScale,
    ModSpeedNoControl,
    ModBattlePetXpPct,
    ModReputationGain,
    ModRestedXpConsumption,
    ModTotalStatPercentage,
    ProvideSpellFocus,
    Stealth,
    WaterWalk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepresentedAuraEffectAmountLikeCpp {
    pub effect_index: u8,
    pub amount: i32,
}

/// Full represented application record owned by C++ `Unit`.
#[derive(Debug, Clone, PartialEq)]
pub struct AuraApplicationLikeCpp {
    pub spell_id: i32,
    pub difficulty_id: u8,
    pub caster_guid: ObjectGuid,
    pub slot: u8,
    pub duration_total: i32,
    pub duration_remaining: i32,
    pub stack_count: u8,
    pub aura_flags: u32,
    pub effect_mask: u32,
    pub aura_interrupt_flags: u32,
    pub aura_interrupt_flags2: u32,
    pub represented_effect: Option<RepresentedAuraEffectLikeCpp>,
    pub represented_amount: i32,
    pub represented_effect_amounts: Vec<RepresentedAuraEffectAmountLikeCpp>,
    pub represented_misc_value: Option<i32>,
    pub represented_multiplier: f32,
    pub applied_at: Instant,
}

/// Persisted Aura fields retained for an admitted runtime slot.
///
/// Duration, stacks and current effect amounts remain owned by the runtime
/// application and its effect snapshot; this record stores only provenance
/// that those canonical values do not represent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraPersistenceMetadata {
    pub item_guid: ObjectGuid,
    pub cast_item_id: u32,
    pub cast_item_level: i32,
    pub recalculate_mask: u32,
    pub charges: u8,
    pub base_amounts: Vec<(u8, i32)>,
}

/// Cast identity retained by a C++ `Aura` base for split-damage log entries.
///
/// This is deliberately separate from `AuraApplicationLikeCpp`: the
/// application owns the visible slot while the base owns cast provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuraCastProvenanceLikeCpp {
    pub cast_id: ObjectGuid,
    pub spell_visual_id: i32,
    /// Captured at selected Aura creation; `None` means the origin has no known level.
    pub caster_level: Option<u8>,
}

impl Default for AuraCastProvenanceLikeCpp {
    fn default() -> Self {
        Self {
            cast_id: ObjectGuid::EMPTY,
            spell_visual_id: 0,
            caster_level: None,
        }
    }
}

/// Immutable, difficulty-selected C++ `AuraEffect` metadata retained beside
/// the owning Unit aura application rather than on its WorldSession adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraThreatSnapshotLikeCpp {
    interrupt_flags: [u32; 2],
    effects: Vec<(u32, i32, i32, i32)>,
}

impl AuraThreatSnapshotLikeCpp {
    pub fn new(interrupt_flags: [u32; 2], effects: Vec<(u32, i32, i32, i32)>) -> Self {
        Self {
            interrupt_flags,
            effects,
        }
    }

    pub const fn interrupt_flags(&self) -> [u32; 2] {
        self.interrupt_flags
    }

    pub fn effects(&self) -> &[(u32, i32, i32, i32)] {
        &self.effects
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedAuraStateLikeCpp {
    pub max_duration_ms: i32,
    pub duration_ms: i32,
    pub charges: u8,
    pub stack_amount: u8,
    pub recalculate_mask: u32,
    /// Cast difficulty retained when these fields came from a persisted pet aura.
    /// Other loaded-state producers leave it unknown instead of assuming difficulty zero.
    pub cast_difficulty: Option<u8>,
    /// Indexed persisted base amounts for effects loaded with this aura.
    pub base_amounts: Vec<(u8, i32)>,
}

impl LoadedAuraStateLikeCpp {
    pub const fn new(
        max_duration_ms: i32,
        duration_ms: i32,
        charges: u8,
        stack_amount: u8,
        recalculate_mask: u32,
    ) -> Self {
        Self {
            max_duration_ms,
            duration_ms,
            charges,
            stack_amount,
            recalculate_mask,
            cast_difficulty: None,
            base_amounts: Vec::new(),
        }
    }

    pub fn with_pet_persistence_fields_like_cpp(
        mut self,
        cast_difficulty: u8,
        base_amounts: Vec<(u8, i32)>,
    ) -> Self {
        self.cast_difficulty = Some(cast_difficulty);
        self.base_amounts = base_amounts;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuraRef {
    pub spell_id: u32,
    pub caster_guid: ObjectGuid,
}

impl AuraRef {
    pub const fn new(spell_id: u32, caster_guid: ObjectGuid) -> Self {
        Self {
            spell_id,
            caster_guid,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OwnedAuraRef {
    pub spell_id: u32,
    pub caster_guid: ObjectGuid,
    pub item_caster_guid: Option<ObjectGuid>,
}

impl OwnedAuraRef {
    pub const fn new(
        spell_id: u32,
        caster_guid: ObjectGuid,
        item_caster_guid: Option<ObjectGuid>,
    ) -> Self {
        Self {
            spell_id,
            caster_guid,
            item_caster_guid,
        }
    }

    pub const fn aura_ref(self) -> AuraRef {
        AuraRef::new(self.spell_id, self.caster_guid)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AppliedAuraRef {
    pub spell_id: u32,
    pub caster_guid: ObjectGuid,
    pub slot: u8,
    pub effect_mask: u32,
}

impl AppliedAuraRef {
    pub const fn new(spell_id: u32, caster_guid: ObjectGuid, slot: u8, effect_mask: u32) -> Self {
        Self {
            spell_id,
            caster_guid,
            slot,
            effect_mask,
        }
    }

    pub const fn aura_ref(self) -> AuraRef {
        AuraRef::new(self.spell_id, self.caster_guid)
    }
}

/// Bounded snapshot of the C++ `AuraApplication` fields needed by
/// `PartyMemberAuraStates`.
///
/// This is only representation data. It does not own aura lifetime, scripts,
/// effect recalculation, proc state, or packet fanout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VisibleAuraApplicationLikeCpp {
    pub flags: u32,
    pub effect_amounts: Vec<VisibleAuraEffectAmountLikeCpp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleAuraEffectAmountLikeCpp {
    pub effect_index: u8,
    pub amount: i32,
}

impl VisibleAuraApplicationLikeCpp {
    pub fn new(flags: u32, effect_amounts: Vec<VisibleAuraEffectAmountLikeCpp>) -> Self {
        Self {
            flags,
            effect_amounts,
        }
    }
}

impl AuraSubsystem {
    /// C++ `Unit::GetTransformSpell` (`Unit.h:1530`).
    pub const fn transform_spell_like_cpp(&self) -> i32 {
        self.transform_spell_like_cpp
    }

    /// C++ `AuraEffect::HandleAuraTransform` apply rule
    /// (`SpellAuraEffects.cpp:1944-1951`): the applied transform aura only
    /// overwrites `m_transformSpell` when there is no current transform spell
    /// info, when the new spell is not positive, or when the current transform
    /// spell is positive. `current_is_positive == None` models the C++
    /// `!transformSpellInfo` case (no current transform, or no loaded
    /// `SpellInfo` for it).
    pub fn apply_transform_aura_like_cpp(
        &mut self,
        spell_id: i32,
        new_is_positive: bool,
        current_is_positive: Option<bool>,
    ) {
        if current_is_positive.is_none() || !new_is_positive || current_is_positive == Some(true) {
            self.transform_spell_like_cpp = spell_id;
        }
    }

    /// C++ `AuraEffect::HandleAuraTransform` remove rule
    /// (`SpellAuraEffects.cpp:2129-2131`): only the aura that currently owns
    /// the transform spell clears it.
    pub fn remove_transform_aura_like_cpp(&mut self, spell_id: i32) -> bool {
        if self.transform_spell_like_cpp == spell_id {
            self.transform_spell_like_cpp = 0;
            return true;
        }
        false
    }

    pub fn runtime_applications_like_cpp(&self) -> &HashMap<u8, AuraApplicationLikeCpp> {
        &self.runtime_applications_like_cpp
    }

    pub fn runtime_application_like_cpp(&self, slot: u8) -> Option<&AuraApplicationLikeCpp> {
        self.runtime_applications_like_cpp.get(&slot)
    }

    pub fn reset_player_phase_tracking_like_cpp(&mut self) {
        self.player_phase_changes = Some(BTreeMap::new());
    }

    pub fn has_player_phase_changes_like_cpp(&self) -> bool {
        self.player_phase_changes
            .as_ref()
            .is_some_and(|changes| !changes.is_empty())
    }

    pub fn take_player_phase_changes_like_cpp(&mut self) -> BTreeMap<(i32, u8, u32), i32> {
        self.player_phase_changes
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    fn note_player_phase_change(&mut self, aura: &AuraApplicationLikeCpp, change: i32) {
        if let Some(changes) = &mut self.player_phase_changes {
            let key = (aura.spell_id, aura.difficulty_id, aura.effect_mask);
            let total = changes.entry(key).or_default();
            *total += change;
            if *total == 0 {
                changes.remove(&key);
            }
        }
    }

    pub fn runtime_application_mut_like_cpp(
        &mut self,
        slot: u8,
    ) -> Option<&mut AuraApplicationLikeCpp> {
        if self.runtime_applications_like_cpp.contains_key(&slot) {
            self.invalidate_spell_hit_aura_authority_like_cpp();
        }
        self.runtime_applications_like_cpp.get_mut(&slot)
    }

    pub fn insert_runtime_application_like_cpp(&mut self, aura: AuraApplicationLikeCpp) {
        // A runtime slot is an identity boundary. The next application must
        // receive its provenance explicitly instead of inheriting the prior
        // Aura base's cast metadata.
        self.remove_aura_cast_provenance_like_cpp(aura.slot);
        self.aura_persistence_metadata_by_slot.remove(&aura.slot);
        let refresh_same_aura = self
            .runtime_applications_like_cpp
            .get(&aura.slot)
            .is_some_and(|prev| {
                prev.spell_id == aura.spell_id && prev.caster_guid == aura.caster_guid
            });
        let slot = aura.slot;
        let duration_total = aura.duration_total;
        self.note_player_phase_change(&aura, 1);
        if let Some(previous) = self.runtime_applications_like_cpp.insert(aura.slot, aura) {
            self.note_player_phase_change(&previous, -1);
        }
        if refresh_same_aura {
            for ((tick_slot, _), state) in self.periodic_ticks_like_cpp.iter_mut() {
                if *tick_slot == slot {
                    state.refresh_duration(duration_total);
                }
            }
        } else {
            self.clear_periodic_ticks_for_slot_like_cpp(slot);
            self.proc_states_like_cpp.remove(&slot);
        }
        self.invalidate_spell_hit_aura_authority_like_cpp();
    }

    pub fn clear_periodic_ticks_for_slot_like_cpp(&mut self, slot: u8) {
        self.periodic_ticks_like_cpp
            .retain(|(tick_slot, _), _| *tick_slot != slot);
    }

    pub fn init_aura_proc_state_like_cpp(&mut self, slot: u8, charges: u8, now: Instant) {
        self.proc_states_like_cpp
            .insert(slot, AuraProcRuntimeStateLikeCpp::new(charges, now));
    }

    pub fn aura_proc_state_like_cpp(&self, slot: u8) -> Option<&AuraProcRuntimeStateLikeCpp> {
        self.proc_states_like_cpp.get(&slot)
    }

    pub fn aura_proc_state_mut_or_init_like_cpp(
        &mut self,
        slot: u8,
        default_charges: u8,
        now: Instant,
    ) -> &mut AuraProcRuntimeStateLikeCpp {
        self.proc_states_like_cpp
            .entry(slot)
            .or_insert_with(|| AuraProcRuntimeStateLikeCpp::new(default_charges, now))
    }

    /// C++ `Aura::ModStackAmount(delta)` on a canonical runtime aura slot.
    /// Returns the new stack count (`0` means the caller should remove the aura).
    pub fn mod_runtime_aura_stack_count_like_cpp(&mut self, slot: u8, delta: i8) -> Option<u8> {
        let app = self.runtime_applications_like_cpp.get_mut(&slot)?;
        let next = i16::from(app.stack_count) + i16::from(delta);
        app.stack_count = next.clamp(0, i16::from(u8::MAX)) as u8;
        Some(app.stack_count)
    }

    /// Advance the canonical periodic tick timer for `(slot, effect_index)` by
    /// `diff_ms`, initializing it lazily on first tick from `(period_ms, duration_total_ms)`.
    pub fn advance_periodic_aura_tick_like_cpp(
        &mut self,
        slot: u8,
        effect_index: u32,
        period_ms: u32,
        duration_total_ms: i32,
        diff_ms: u32,
    ) -> u32 {
        self.advance_periodic_aura_tick_with_options_like_cpp(
            slot,
            effect_index,
            period_ms,
            duration_total_ms,
            false,
            diff_ms,
        )
        .0
    }

    /// Advance the canonical periodic tick timer with C++ `SPELL_ATTR5_EXTRA_INITIAL_PERIOD`
    /// support, returning `(ticks_fired, ticks_done_before_first_fired)`.
    pub fn advance_periodic_aura_tick_with_options_like_cpp(
        &mut self,
        slot: u8,
        effect_index: u32,
        period_ms: u32,
        duration_total_ms: i32,
        extra_initial_period: bool,
        diff_ms: u32,
    ) -> (u32, u32) {
        if period_ms == 0 {
            return (0, 0);
        }
        let state = self
            .periodic_ticks_like_cpp
            .entry((slot, effect_index))
            .or_insert_with(|| {
                PeriodicAuraTickStateLikeCpp::new_with_extra_initial_period(
                    period_ms,
                    duration_total_ms,
                    extra_initial_period,
                )
            });
        let before = state.ticks_done;
        let fired = state.advance(diff_ms);
        (fired, before)
    }

    pub fn remove_runtime_application_like_cpp(
        &mut self,
        slot: u8,
    ) -> Option<AuraApplicationLikeCpp> {
        let removed = self.runtime_applications_like_cpp.remove(&slot);
        self.aura_persistence_metadata_by_slot.remove(&slot);
        self.clear_periodic_ticks_for_slot_like_cpp(slot);
        self.proc_states_like_cpp.remove(&slot);
        if let Some(aura) = &removed {
            self.note_player_phase_change(aura, -1);
            self.invalidate_spell_hit_aura_authority_like_cpp();
            self.remove_aura_cast_provenance_like_cpp(slot);
        }
        removed
    }

    pub fn clear_runtime_applications_like_cpp(&mut self) {
        let removed_slots = self
            .runtime_applications_like_cpp
            .keys()
            .copied()
            .collect::<Vec<_>>();
        if !self.runtime_applications_like_cpp.is_empty() {
            let applications = std::mem::take(&mut self.runtime_applications_like_cpp);
            for application in applications.into_values() {
                self.note_player_phase_change(&application, -1);
            }
            self.invalidate_spell_hit_aura_authority_like_cpp();
        }
        self.aura_persistence_metadata_by_slot.clear();
        for slot in removed_slots {
            self.remove_aura_cast_provenance_like_cpp(slot);
        }
        // C++ drops `m_transformSpell` with each removed transform aura; a bulk
        // clear is the character-identity boundary, where the reused canonical
        // Unit must not inherit the previous character's active transform.
        self.transform_spell_like_cpp = 0;
    }

    pub fn aura_persistence_metadata(&self, slot: u8) -> Option<&AuraPersistenceMetadata> {
        self.aura_persistence_metadata_by_slot.get(&slot)
    }

    /// Store metadata only while the matching canonical runtime slot exists.
    pub fn set_aura_persistence_metadata(
        &mut self,
        slot: u8,
        metadata: AuraPersistenceMetadata,
    ) -> bool {
        if !self.runtime_applications_like_cpp.contains_key(&slot) {
            return false;
        }
        self.aura_persistence_metadata_by_slot
            .insert(slot, metadata);
        true
    }

    /// Install the cast identity retained by the C++ `Aura` base for `slot`.
    ///
    /// Callers install this after admitting the corresponding application;
    /// replacement/removal paths clear the old value before a slot can be
    /// reused.
    pub fn set_aura_cast_provenance_like_cpp(
        &mut self,
        slot: u8,
        provenance: AuraCastProvenanceLikeCpp,
    ) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        self.aura_cast_provenance_by_slot_like_cpp
            .insert(slot, provenance);
    }

    /// Return the cast identity for `slot`, or the C++-equivalent empty
    /// provenance when no live Aura base owns that slot.
    pub fn aura_cast_provenance_like_cpp(&self, slot: u8) -> AuraCastProvenanceLikeCpp {
        self.aura_cast_provenance_by_slot_like_cpp
            .get(&slot)
            .copied()
            .unwrap_or_default()
    }

    /// Remove and return the cast identity for `slot`.
    pub fn remove_aura_cast_provenance_like_cpp(
        &mut self,
        slot: u8,
    ) -> Option<AuraCastProvenanceLikeCpp> {
        let removed = self.aura_cast_provenance_by_slot_like_cpp.remove(&slot);
        if removed.is_some() {
            self.invalidate_spell_hit_aura_authority_like_cpp();
        }
        removed
    }

    pub const fn persisted_player_aura_authority_complete_like_cpp(&self) -> bool {
        self.persisted_player_aura_authority_complete_like_cpp
    }

    pub fn set_persisted_player_aura_authority_complete_like_cpp(&mut self, complete: bool) {
        self.persisted_player_aura_authority_complete_like_cpp = complete;
        if !complete {
            self.invalidate_spell_hit_aura_authority_like_cpp();
        }
    }

    pub const fn spell_hit_aura_authority_tombstoned_like_cpp(&self) -> bool {
        self.spell_hit_aura_authority_tombstoned_like_cpp
    }

    pub fn tombstone_spell_hit_aura_authority_like_cpp(&mut self) {
        self.spell_hit_aura_authority_tombstoned_like_cpp = true;
        self.invalidate_spell_hit_aura_authority_like_cpp();
    }

    pub fn reset_player_aura_source_authority_like_cpp(&mut self) {
        self.persisted_player_aura_authority_complete_like_cpp = false;
        self.spell_hit_aura_authority_tombstoned_like_cpp = false;
        self.threat_snapshots_like_cpp.clear();
        self.invalidate_spell_hit_aura_authority_like_cpp();
    }

    pub fn threat_snapshot_like_cpp(&self, slot: u8) -> Option<&AuraThreatSnapshotLikeCpp> {
        self.threat_snapshots_like_cpp.get(&slot)
    }

    pub fn insert_threat_snapshot_like_cpp(
        &mut self,
        slot: u8,
        snapshot: AuraThreatSnapshotLikeCpp,
    ) {
        self.threat_snapshots_like_cpp.insert(slot, snapshot);
    }

    pub fn remove_threat_snapshot_like_cpp(
        &mut self,
        slot: u8,
    ) -> Option<AuraThreatSnapshotLikeCpp> {
        self.threat_snapshots_like_cpp.remove(&slot)
    }

    pub fn set_spell_hit_aura_authority_inert_like_cpp(&mut self, inert: bool) {
        self.spell_hit_aura_authority_inert_like_cpp = inert;
    }

    pub fn set_spell_cast_log_aura_authority_inert_like_cpp(&mut self, inert: bool) {
        self.spell_cast_log_aura_authority_inert_like_cpp = inert;
    }

    pub fn invalidate_spell_hit_aura_authority_like_cpp(&mut self) {
        self.spell_hit_aura_authority_inert_like_cpp = false;
        self.spell_cast_log_aura_authority_inert_like_cpp = false;
    }

    /// Proves that the represented Unit has no aura state capable of
    /// influencing the bounded spell-hit resolution.
    ///
    /// The private marker accredits omitted source state as hit-inert. Local
    /// canonical containers must still be empty because this subsystem does
    /// not classify their effects. Every local aura mutation revokes the
    /// marker, so adding and later removing an aura cannot resurrect stale
    /// authority merely because the containers became empty again.
    pub fn has_complete_spell_hit_inert_aura_authority_like_cpp(&self) -> bool {
        self.spell_hit_aura_authority_inert_like_cpp && self.has_no_local_aura_state_like_cpp()
    }

    /// Returns `true` when either omitted+local aura state is proven hit-inert OR
    /// every active local aura type is within the explicitly represented C++
    /// `WorldObject::SpellHitResult` aura set (`Reflect`, `SchoolImmunity`,
    /// `DamageImmunity`, `DeflectSpells`, `IgnoreHitDirection`) with no untracked
    /// persisted rows.
    pub fn has_represented_spell_hit_aura_authority_like_cpp(&self) -> bool {
        if self.has_complete_spell_hit_inert_aura_authority_like_cpp() {
            return true;
        }
        if !self.loaded_aura_states_like_cpp.is_empty() || self.applied_aura_types.is_empty() {
            return false;
        }
        self.applied_aura_types.keys().all(|&aura_type| {
            matches!(
                aura_type,
                3 /* SPELL_AURA_PERIODIC_DAMAGE */
                    | 5 /* SPELL_AURA_MOD_CONFUSE */
                    | 7 /* SPELL_AURA_MOD_FEAR */
                    | 8 /* SPELL_AURA_PERIODIC_HEAL */
                    | 12 /* SPELL_AURA_MOD_STUN */
                    | 14 /* SPELL_AURA_MOD_DAMAGE_TAKEN */
                    | 15 /* SPELL_AURA_DAMAGE_SHIELD */
                    | 25 /* SPELL_AURA_MOD_PACIFY */
                    | 26 /* SPELL_AURA_MOD_ROOT */
                    | 27 /* SPELL_AURA_MOD_SILENCE */
                    | 28 /* SPELL_AURA_REFLECT_SPELLS */
                    | 31 /* SPELL_AURA_MOD_PACIFY_SILENCE */
                    | 39 /* SPELL_AURA_SCHOOL_IMMUNITY */
                    | 40 /* SPELL_AURA_DAMAGE_IMMUNITY */
                    | 69 /* SPELL_AURA_SCHOOL_ABSORB */
                    | 74 /* SPELL_AURA_REFLECT_SPELLS_SCHOOL */
                    | 87 /* SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN */
                    | 96 /* SPELL_AURA_SPELL_MAGNET */
                    | 97 /* SPELL_AURA_MANA_SHIELD */
                    | 111 /* SPELL_AURA_INTERCEPT_MELEE_RANGED_ATTACKS */
                    | 255 /* SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT */
                    | 287 /* SPELL_AURA_DEFLECT_SPELLS */
                    | 288 /* SPELL_AURA_IGNORE_HIT_DIRECTION */
            )
        })
    }

    /// Proves that no represented or omitted aura can alter the advanced
    /// combat-log stat snapshot.
    pub fn has_complete_spell_cast_log_aura_authority_like_cpp(&self) -> bool {
        self.spell_cast_log_aura_authority_inert_like_cpp && self.has_no_local_aura_state_like_cpp()
    }

    /// Returns whether the represented local aura containers and flags covered here are empty.
    ///
    /// This predicate excludes `runtime_applications_like_cpp`; callers that
    /// require complete native-container emptiness must check that map separately.
    /// Local emptiness does not establish that persisted aura/effect rows were
    /// loaded or authorize replacing them.
    pub fn has_no_local_aura_state_like_cpp(&self) -> bool {
        self.owned_auras.is_empty()
            && self.applied_auras.is_empty()
            && self.applied_aura_types.is_empty()
            && self.applied_aura_amounts.is_empty()
            && self.applied_aura_misc_values.is_empty()
            && self.loaded_aura_states_like_cpp.is_empty()
            && self.visible_auras.is_empty()
            && self.visible_aura_applications_like_cpp.is_empty()
            && self.aura_cast_provenance_by_slot_like_cpp.is_empty()
            && self.visible_auras_to_update.is_empty()
            && self.removed_auras.is_empty()
            && self.removed_auras_count == 0
            && self.passive_auras_like_cpp.is_empty()
            && self.death_persistent_auras_like_cpp.is_empty()
            && self.interruptible_auras.is_empty()
            && self.aura_interrupt_flags.is_empty()
            && self.aura_state_auras.is_empty()
            && self.aura_state_mask == 0
            && self.interrupt_flags == 0
            && self.interrupt_flags2 == 0
    }

    pub fn add_owned(&mut self, aura: OwnedAuraRef) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        if !self.owned_auras.contains(&aura) {
            self.owned_auras.push(aura);
        }
    }

    pub fn remove_owned(&mut self, aura: OwnedAuraRef) -> bool {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        let before = self.owned_auras.len();
        self.owned_auras.retain(|known| *known != aura);
        before != self.owned_auras.len()
    }

    pub fn remove_owned_by_aura_ref_like_cpp(&mut self, aura: AuraRef) -> bool {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        let before = self.owned_auras.len();
        self.owned_auras.retain(|known| known.aura_ref() != aura);
        before != self.owned_auras.len()
    }

    pub fn has_owned(&self, aura: OwnedAuraRef) -> bool {
        self.owned_auras.contains(&aura)
    }

    pub fn add_applied(&mut self, aura: AppliedAuraRef) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        if !self.applied_auras.contains(&aura) {
            self.applied_auras.push(aura);
        }
    }

    pub fn set_loaded_aura_state_like_cpp(&mut self, aura: AuraRef, state: LoadedAuraStateLikeCpp) {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        self.loaded_aura_states_like_cpp.insert(aura, state);
    }

    pub fn loaded_aura_state_like_cpp(&self, aura: AuraRef) -> Option<&LoadedAuraStateLikeCpp> {
        self.loaded_aura_states_like_cpp.get(&aura)
    }

    pub fn register_applied_aura_type_like_cpp(&mut self, aura: AppliedAuraRef, aura_type: i32) {
        self.add_applied(aura);
        let typed_auras = self.applied_aura_types.entry(aura_type).or_default();
        if !typed_auras.contains(&aura) {
            typed_auras.push(aura);
        }
    }

    pub fn register_applied_aura_modifier_like_cpp(
        &mut self,
        aura: AppliedAuraRef,
        aura_type: i32,
        amount: i32,
    ) {
        self.register_applied_aura_type_like_cpp(aura, aura_type);
        self.applied_aura_amounts.insert(aura, amount);
    }

    /// Cached `SPELL_AURA_PREVENTS_FLEEING (92)` presence synced by aura sync
    /// (`SpellAuraEffects.cpp:2946-2959`, `Creature.cpp:998`).
    #[must_use]
    pub const fn prevents_fleeing_like_cpp(&self) -> bool {
        self.prevents_fleeing_like_cpp
    }

    pub fn set_prevents_fleeing_like_cpp(&mut self, prevents: bool) {
        self.prevents_fleeing_like_cpp = prevents;
    }

    pub fn register_applied_aura_effect_like_cpp(
        &mut self,
        aura: AppliedAuraRef,
        aura_type: i32,
        amount: i32,
        misc_value: i32,
    ) {
        self.register_applied_aura_modifier_like_cpp(aura, aura_type, amount);
        self.applied_aura_misc_values.insert(aura, misc_value);
    }

    pub fn remove_applied(&mut self, aura: AppliedAuraRef) -> bool {
        self.invalidate_spell_hit_aura_authority_like_cpp();
        let before = self.applied_auras.len();
        self.applied_auras.retain(|known| *known != aura);
        for typed_auras in self.applied_aura_types.values_mut() {
            typed_auras.retain(|known| *known != aura);
        }
        self.applied_aura_types
            .retain(|_, typed_auras| !typed_auras.is_empty());
        self.interruptible_auras.retain(|known| *known != aura);
        self.aura_interrupt_flags.remove(&aura);
        for auras in self.aura_state_auras.values_mut() {
            auras.retain(|known| *known != aura);
        }
        self.aura_state_auras.retain(|_, auras| !auras.is_empty());
        self.applied_aura_amounts.remove(&aura);
        self.applied_aura_misc_values.remove(&aura);
        self.loaded_aura_states_like_cpp.remove(&aura.aura_ref());
        let removed = before != self.applied_auras.len();
        if removed
            && !self
                .applied_auras
                .iter()
                .any(|known| known.slot == aura.slot)
        {
            self.remove_aura_cast_provenance_like_cpp(aura.slot);
        }
        self.update_interrupt_masks();
        removed
    }

    pub fn has_applied(&self, aura: AppliedAuraRef) -> bool {
        self.applied_auras.contains(&aura)
    }

    /// C++ `Spell::HandleLaunchPhase` / `Aura::DropCharge`: consume one charge of
    /// the first active `SPELL_AURA_REFLECT_SPELLS` (`28`) or matching-school
    /// `SPELL_AURA_REFLECT_SPELLS_SCHOOL` (`74`) aura when a reflection triggers.
    pub fn consume_one_spell_reflect_charge_like_cpp(&mut self, school_mask: u32) -> bool {
        const SPELL_AURA_REFLECT_SPELLS: i32 = 28;
        const SPELL_AURA_REFLECT_SPELLS_SCHOOL: i32 = 74;
        let candidate = self
            .applied_aura_types
            .get(&SPELL_AURA_REFLECT_SPELLS)
            .and_then(|list| list.first().copied())
            .or_else(|| {
                self.applied_aura_types
                    .get(&SPELL_AURA_REFLECT_SPELLS_SCHOOL)
                    .into_iter()
                    .flatten()
                    .copied()
                    .find(|aura| {
                        let misc = self
                            .applied_aura_misc_values
                            .get(aura)
                            .copied()
                            .unwrap_or(0) as u32;
                        misc == 0 || (misc & school_mask) != 0
                    })
            });
        let Some(aura) = candidate else {
            return false;
        };
        let matching_slot = self
            .runtime_applications_like_cpp
            .iter()
            .find_map(|(&slot, app)| (app.spell_id == aura.spell_id as i32).then_some(slot));
        if let Some(slot) = matching_slot
            && let Some(proc_state) = self.proc_states_like_cpp.get_mut(&slot)
            && let Some(remaining) = proc_state.drop_charge()
        {
            if remaining == 0 {
                let _ = self.remove_runtime_application_like_cpp(slot);
                self.unapply_aura(aura, 1);
            }
            return true;
        }
        self.unapply_aura(aura, 1);
        if let Some(slot) = matching_slot {
            let _ = self.remove_runtime_application_like_cpp(slot);
        }
        true
    }
}
