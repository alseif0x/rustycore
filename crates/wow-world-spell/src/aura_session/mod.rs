// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Represented player auras at the session boundary (#1363 slice 9b).
//!
//! C++ `Unit::_AddAura`/`RemoveAura` bookkeeping on the Player, the
//! `Player::_LoadAuras` restore, `AuraEffect::HandleMount` and the
//! interrupt-flag, attribute and expiry removals. Their Rust bodies now live
//! in this crate as free functions over [`AuraHostLikeCpp`]; each host method
//! is the same-named `WorldSession` operation or split, called at the exact
//! point the body called it before the move.

use std::time::Instant;

use wow_core::ObjectGuid;
use wow_entities::{
    AuraApplicationLikeCpp as AuraApplication, RepresentedAuraEffectLikeCpp,
    legacy_aura_duration_pair,
};
use wow_world_core::session::{HubMut, HubRef};
use wow_world_entities::WorldEntitiesState;

use crate::{SpellbookHostLikeCpp, represented_aura_effect_amounts_like_cpp};

mod application;
mod aura_state;
mod combat_aura_rules;
mod damage_break;
mod diminishing;
mod dispel_and_steal;
mod dispel_backlash;
mod dispel_core;
mod duration;
mod mount;
mod periodic_absorb;
mod periodic_and_cc;
mod periodic_leech_and_burn;
mod periodic_math;
mod periodic_special_ticks;
mod power_cost_auras;
mod proc_engine;
mod publication;
mod selected_caster;
pub(crate) mod selected_catalog;
mod selected_charges;
mod selected_creation;
mod selected_flags;
mod selected_lifetime;
mod selected_load;
mod selected_metadata;
mod selected_reaction;
mod selected_refresh;
mod selected_visual;
mod sources;
mod spell_damage_auras;
mod trigger_on_change;
mod wotlk_aura_effects;
mod wotlk_aura_observe;
mod wotlk_aura_sync;
pub(crate) use wotlk_aura_effects::resolve_spell_effects_for_wotlk_aura;
pub use wotlk_aura_effects::WotlkAuraEffectSummaryLikeCpp;
pub(crate) use power_cost_auras::compute_player_healing_taken_multiplier_like_cpp;
#[cfg(test)]
pub(crate) use power_cost_auras::{
    adjust_spell_power_costs_for_player_auras_like_cpp,
    player_healing_taken_from_caster_multiplier_like_cpp,
};
pub use damage_break::{
    SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAG_NON_PERIODIC_DAMAGE_LIKE_CPP,
    interrupt_creature_auras_on_damage_like_cpp, interrupt_player_auras_on_damage_like_cpp,
    interrupt_remote_player_auras_on_damage_like_cpp, interrupt_unit_auras_on_damage_like_cpp,
    sync_unit_cc_flags_and_states_from_auras_like_cpp, sync_unit_cc_states_from_flags_like_cpp,
};
pub use diminishing::{
    DiminishingResolutionLikeCpp, DiminishingReturnsTypeLikeCpp, SpellDiminishInfoLikeCpp,
    classify_spell_diminish_info_like_cpp, on_creature_auras_expired_like_cpp,
    on_player_aura_removed_diminishing_like_cpp,
    record_diminishing_aura_applied_for_host_target_like_cpp,
    resolve_and_advance_diminishing_on_unit_like_cpp, resolve_diminishing_for_host_target_like_cpp,
};
pub use power_cost_auras::{
    collect_crit_chance_versus_target_health_auras_like_cpp,
    collect_ignore_target_resist_amounts_like_cpp,
    crit_chance_for_caster_with_abilities_like_cpp, eval_crit_chance_versus_target_health_like_cpp,
    player_flat_cooldown_mod_ms_like_cpp, player_has_aura_affecting_spell_like_cpp,
    player_spell_category_cooldown_mod_ms_like_cpp, total_aura_modifier_including_runtime_like_cpp,
    victim_caster_filtered_spell_damage_taken_multiplier_like_cpp,
};
pub use combat_aura_rules::{
    ReflectChargeDropOutcomeLikeCpp, attacker_rage_from_damage_dealt_pct_like_cpp,
    consume_spell_reflect_charge_like_cpp, spell_is_area_of_effect_like_cpp,
    unit_power_gain_multiplier_like_cpp, victim_aoe_damage_avoidance_multiplier_like_cpp,
    victim_block_crit_chance_like_cpp, victim_has_detaunt_from_caster_like_cpp,
};
pub use trigger_on_change::{
    AURA_TRIGGER_HEALTH_ABOVE_LIKE_CPP, AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP,
    AURA_TRIGGER_POWER_GAIN_LIKE_CPP, AURA_TRIGGER_POWER_LOSS_LIKE_CPP,
    collect_expire_triggered_spells_like_cpp, count_pct_from_max_health_like_cpp,
    drain_and_execute_aura_trigger_spells_like_cpp, power_pct_of_like_cpp,
    should_trigger_on_health_apply_like_cpp, should_trigger_on_health_change_like_cpp,
    should_trigger_on_power_apply_like_cpp, should_trigger_on_power_change_like_cpp,
};
pub use spell_damage_auras::{
    SpellHitCheckInputsLikeCpp, apply_melee_damage_bonus_taken_like_cpp,
    evaluate_spell_hit_result_like_cpp, spell_reflect_flags_like_cpp,
    victim_damage_percent_taken_multiplier_including_runtime_like_cpp,
    victim_has_caster_in_front_arc_pi_like_cpp, victim_mechanic_damage_taken_multiplier_like_cpp,
    victim_mechanic_resist_chance_like_cpp, victim_melee_spell_damage_taken_like_cpp,
    victim_periodic_damage_taken_multiplier_like_cpp,
    victim_spell_damage_taken_multiplier_like_cpp, victim_spell_reflect_chance_like_cpp,
};

pub use dispel_and_steal::{
    apply_dispel_effect_like_cpp, apply_dispel_mechanic_effect_like_cpp,
    apply_steal_beneficial_buff_effect_like_cpp,
};
#[cfg(test)]
pub(crate) use dispel_and_steal::should_run_legacy_dispel_backlash_like_cpp;
pub use dispel_backlash::apply_silence_aura_directly_on_unit_like_cpp;
pub use dispel_core::{
    DispelBacklashEventLikeCpp, DispelBacklashKindLikeCpp, DispelModeLikeCpp,
    DispelRollOutcomeLikeCpp, DispelSuccessEntryLikeCpp, DispellableAuraCandidateLikeCpp,
    MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP, SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP,
    SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
    UNSTABLE_AFFLICTION_SILENCE_FALLBACK_MS_LIKE_CPP, UnitDispelMutationResultLikeCpp,
    apply_dispel_removals_on_unit_like_cpp, build_aura_update_for_dispel_mutations_like_cpp,
    calc_dispel_chance_on_unit_like_cpp, cap_stolen_aura_duration_ms_like_cpp,
    collect_dispellable_auras_on_unit_like_cpp, dispel_mechanic_auras_on_unit_like_cpp,
    execute_dispel_rolls_like_cpp, execute_dispel_rolls_with_rng_like_cpp,
    is_unstable_affliction_spell_like_cpp, is_vampiric_touch_spell_like_cpp,
    units_are_friendly_like_cpp,
};
pub use application::*;
pub use aura_state::*;
pub use duration::*;
pub use mount::*;
pub use periodic_and_cc::*;
pub use periodic_math::{
    MECHANIC_BLEED_LIKE_CPP, POWER_ALL_LIKE_CPP, PeriodicCreatureKillLikeCpp,
    apply_periodic_haste_to_period_ms_like_cpp, calc_obs_mod_power_gain_like_cpp,
    can_periodic_tick_crit_like_cpp, ceil_pct_of_max_health_like_cpp,
    is_periodic_aura_type_like_cpp, is_periodic_damage_reduced_by_armor_like_cpp,
};
pub use proc_engine::*;
pub use publication::*;
pub(super) use selected_caster::selected_caster_level;
pub use selected_charges::{
    active_aura_phase_ids_like_cpp, aura_phase_ids_like_cpp, selected_aura_max_charges,
};
pub(crate) use selected_charges::{
    validate_selected_aura_modifier_absence,
    validate_selected_aura_modifier_absence_from_player_auras,
};
pub(crate) use selected_creation::prepare_selected_aura_creation;
pub(crate) use selected_flags::{
    SelectedAuraFlagsError, SelectedSpellMetadataFacts, SelectedSpellPolarity,
    SelectedSpellPolarityError, build_selected_aura_application_flags,
    classify_selected_spell_polarity, single_effect_player_aura_flags_like_cpp,
};
pub(crate) use selected_lifetime::validate_application as validate_selected_aura_application;
pub use selected_lifetime::*;
pub(crate) use selected_metadata::{SelectedSpellMetadata, selected_spell_metadata};
pub(crate) use selected_reaction::selected_caster_is_friendly;
pub use selected_refresh::{SelectedAuraRefreshPolicy, selected_aura_refresh_policy};
pub use selected_visual::eval_player_caster_unit_condition_like_cpp;
pub(crate) use selected_visual::selected_aura_spell_visual_id;
pub use sources::*;

#[cfg(test)]
#[path = "../../unit_tests/aura_session/selected_caster.rs"]
mod selected_caster_tests;

#[cfg(test)]
#[path = "../../unit_tests/aura_session/selected_charges.rs"]
mod selected_charges_tests;

#[cfg(test)]
#[path = "../../unit_tests/aura_session/selected_visual.rs"]
mod selected_visual_tests;

#[cfg(test)]
#[path = "../../unit_tests/aura_session/selected_flags.rs"]
mod selected_flags_tests;

/// The World session as the auras' host (supertrait: the spellbook host).
pub trait AuraHostLikeCpp: SpellbookHostLikeCpp {
    fn split_world_entities_ref(&self) -> (&WorldEntitiesState, HubRef<'_>);
    fn split_world_entities_mut(&mut self) -> (&mut WorldEntitiesState, HubMut<'_>);
    fn remove_aura(&mut self, slot: u8) -> Result<(), &'static str>;
    fn apply_loaded_ghost_wisp_aura(&mut self, aura: &AuraApplication) -> Result<(), &'static str>;
    /// The represented player aura modifier (#1363 slice 9e), moved from the
    /// World `session/spell_state/aura_application.rs` as this provided
    /// method so its 23 spell call sites keep their method form.
    fn apply_represented_aura_modifier_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        effect: &wow_data::SpellEffectInfo,
        represented_effect: RepresentedAuraEffectLikeCpp,
        duration_ms: u32,
    ) -> Result<(), &'static str>
    where
        Self: Sized,
    {
        let Some((duration_total, duration_remaining)) =
            legacy_aura_duration_pair(duration_ms, duration_ms)
        else {
            return Err("Aura duration exceeds the signed application range");
        };
        let slot = next_player_visible_aura_slot_like_cpp(self)
            .ok_or("No free aura slots or missing Player aura owner")?;

        let aura = AuraApplication {
            spell_id,
            difficulty_id: self.core().current_map_difficulty_id_like_cpp(),
            caster_guid,
            slot,
            duration_total,
            duration_remaining,
            stack_count: 1,
            aura_flags: 0x0000_0001,
            effect_mask: 1u32 << effect.effect_index,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: Some(represented_effect),
            represented_amount: effect.effect_base_points,
            represented_effect_amounts: represented_aura_effect_amounts_like_cpp(effect),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        };

        if !insert_player_visible_aura_like_cpp(self, aura) {
            return Err("Missing Player aura owner");
        }
        send_aura_update_applied(
            self,
            spell_id,
            slot,
            caster_guid,
            duration_ms,
            0x0000_0001,
            1u32 << effect.effect_index,
        );

        Ok(())
    }
    fn represented_mount_x_display_usable_like_cpp(&self, player_condition_id: u32) -> bool;
    fn next_represented_spell_cast_guid_like_cpp(&self, spell_id: i32) -> Option<ObjectGuid>;
    fn tick_represented_creature_auras_like_cpp(&mut self);
    fn represented_spell_area_quest_status_like_cpp(&self, quest_id: u32) -> Option<u8>;
}
