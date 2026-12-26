// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! The represented spell execution at the session boundary (#1363 slice 9d),
//! moved from the World `session/spell_effects/{execution*,execution/**,destinations}.rs`.
//!
//! C++ `Spell::prepare`/`Spell::cast`/`Spell::_cast` (the cast checks and
//! power, `Spell::SelectSpellTargets`, `Spell::SendSpellGo`,
//! `Spell::HandleEffects` and `Spell::finish`) for the represented player
//! cast. The bodies run over [`SpellExecutionHostLikeCpp`]; each host method
//! is the same-named `WorldSession` operation, called at the exact point the
//! body called it before the move.

use std::future::Future;
use std::pin::Pin;

use tracing::{debug, info};
use wow_core::{ObjectGuid, Position};
use wow_entities::{RepresentedAuraEffectLikeCpp, SpellCastMetadata};
use wow_packet::packets::spell::SpellTargetData;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellEffectHostLikeCpp;
use crate::aura_session::{
    apply_represented_mounted_aura_like_cpp, apply_represented_provide_spell_focus_aura_like_cpp,
    update_represented_flight_flags_for_flight_aura_like_cpp,
};
use crate::effect_session::{
    apply_add_extra_attacks_effect_like_cpp, apply_block_effect_like_cpp,
    apply_change_raid_marker_effect_like_cpp, apply_dismiss_pet_effect_like_cpp,
    apply_distract_effect_like_cpp, apply_dual_wield_effect_like_cpp,
    apply_effect_environmental_damage_like_cpp, apply_energize_effect_like_cpp,
    apply_give_honor_effect_like_cpp, apply_heal_from_caster_like_cpp,
    apply_heal_max_health_like_cpp, apply_heal_pct_like_cpp, apply_health_leech_like_cpp,
    apply_inebriate_effect_like_cpp, apply_instakill_like_cpp, apply_kill_credit_effect_like_cpp,
    apply_learn_transmog_set_effect_like_cpp, apply_modify_cooldown_effect_like_cpp,
    apply_modify_spell_charges_effect_like_cpp, apply_modify_threat_percent_effect_like_cpp,
    apply_parry_effect_like_cpp, apply_play_movie_effect_like_cpp,
    apply_power_drain_effect_like_cpp, apply_sanctuary_effect_like_cpp,
    apply_taunt_effect_like_cpp, apply_threat_effect_like_cpp, apply_titan_grip_effect_like_cpp,
    apply_upgrade_heirloom_effect_like_cpp, player_drunk_value_before_inebriate_like_cpp,
    power_drain_pre_scaled_damage_like_cpp, represented_spell_damage_bonus_done_like_cpp,
    represented_spell_healing_bonus_done_like_cpp, should_trigger_drunken_vomit_like_cpp,
    should_trigger_hand_of_reckoning_damage_like_cpp, SPELL_DRUNKEN_VOMIT_LIKE_CPP,
    SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP,
};
use completion::complete_spell_execution_like_cpp;
use post_spell_go::{
    apply_post_spell_go_target_effects_like_cpp, apply_spell_gameobject_summon_effects_like_cpp,
};
use preparation::prepare_represented_spell_execution_like_cpp;
use primary_effect_fallback::apply_primary_spell_effect_fallback_like_cpp;
use target_resolution::{
    ResolvedSpellEffectTargetsLikeCpp, resolve_spell_effect_target_data_like_cpp,
};
pub use target_resolution::{
    normalize_caster_only_stuck_target_data_like_cpp,
    normalize_hearthstone_spell_start_target_data_like_cpp,
};

mod area_aura_tick;
mod area_targets;
mod cast_prerequisites;
mod cast_state;
mod destructible_go_signals;
mod channel_and_missile;
mod checks;
mod class_effects;
mod combo_and_duration;
mod completion;
mod deferred_signals;
mod deferred_signals_items_world;
mod deferred_signals_scene_object;
mod fishing_bobber_spawn;
mod vellum_enchant;
pub use deferred_signals_items_world::{
    PendingInsigniaLootLikeCpp, take_pending_insignia_loots_like_cpp,
};
mod destinations;
mod execution;
mod execution_auras;
mod execution_auras_mixed;
mod execution_effects;
mod execution_effects_batches;
mod execution_support;
mod farsight;
mod guardian_stats;
pub use guardian_stats::{
    OwnerGuardianStatSnapshotLikeCpp, build_pet_spells_message_for_pet_like_cpp,
    init_pet_stats_and_spells_for_level_like_cpp,
};
mod item_effects;
mod multi_target_dispatch;
mod nearby_entry;
mod overloads;
pub(crate) mod override_actionbar;
pub use override_actionbar::{
    SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST_LIKE_CPP,
    override_spell_ignores_power_cost_like_cpp,
    represented_cast_spell_info_with_trigger_flags_like_cpp,
    resolve_actionbar_override_from_player_auras_like_cpp,
};
mod pet_and_skill_effects;
pub use pet_and_skill_effects::{
    SPELL_FEED_PET_EFFECT_LIKE_CPP, feed_pet_benefit_pct_like_cpp,
};
mod pet_lifecycle_signals;
pub use pet_lifecycle_signals::{
    PendingPetLifecycleSignalLikeCpp, push_pending_pet_lifecycle_signal_like_cpp,
    take_pending_pet_lifecycle_signals_like_cpp,
};
mod player_effects;
mod post_spell_go;
mod preparation;
mod primary_effect_fallback;
mod profession_effects;
mod profession_loot_signals;
pub use profession_loot_signals::{
    PendingProfessionLootSignalLikeCpp, push_pending_profession_loot_signal_like_cpp,
    take_pending_profession_loot_signals_like_cpp,
};
mod resurrection_auras;
mod resurrection_offer;
mod resurrection_sickness;
mod selected_cast_visual;
mod selected_creation;
mod selected_effects;
mod shapeshift_checks;
mod summon_and_world_effects;
mod talent_spec_signals;
pub use talent_spec_signals::{
    PendingTalentSpecSignalLikeCpp, push_pending_talent_spec_signal_like_cpp,
    take_pending_talent_spec_signals_like_cpp,
};
mod target_redirect;
mod target_resolution;
pub(crate) mod totem_and_summon;
mod totem_summon_helpers;
mod unit_area_aura_targets;
mod unit_area_aura_tick;
pub use summon_and_world_effects::{
    TriggeredSpellEventLikeCpp, take_triggered_spell_events_like_cpp, tamed_pet_level_like_cpp,
};
pub use totem_and_summon::{
    SPELL_TOTEMIC_RECALL_ENERGIZE_LIKE_CPP, SUMMON_CATEGORY_ALLY_LIKE_CPP,
    SUMMON_CATEGORY_PET_LIKE_CPP, SUMMON_CATEGORY_PUPPET_LIKE_CPP, SUMMON_CATEGORY_UNK_LIKE_CPP,
    SUMMON_CATEGORY_VEHICLE_LIKE_CPP, SUMMON_CATEGORY_WILD_LIKE_CPP,
    SUMMON_TITLE_COMPANION_LIKE_CPP, SUMMON_TITLE_GUARDIAN_LIKE_CPP,
    SUMMON_TITLE_LIGHTWELL_LIKE_CPP, SUMMON_TITLE_MINION_LIKE_CPP, SUMMON_TITLE_MOUNT_LIKE_CPP,
    SUMMON_TITLE_NONE_LIKE_CPP, SUMMON_TITLE_PET_LIKE_CPP, SUMMON_TITLE_RUNEBLADE_LIKE_CPP,
    SUMMON_TITLE_TOTEM_LIKE_CPP, SUMMON_TITLE_VEHICLE_LIKE_CPP,
    is_multi_summon_properties_id_like_cpp, totem_is_immuned_to_spell_effect_like_cpp,
};
pub(crate) mod wotlk_effects;
mod wotlk_effects_batch2;
mod wotlk_effects_batch3;
pub use destructible_go_signals::{
    PendingDestructibleBuildingEventLikeCpp,
    clear_pending_destructible_building_events_for_tests_like_cpp,
    push_pending_destructible_building_event_like_cpp,
    take_pending_destructible_building_events_like_cpp,
};
pub use wotlk_effects_batch3::{
    GO_FLAG_DAMAGED_LIKE_CPP, GO_FLAG_DESTROYED_LIKE_CPP, GoDestructibleStateLikeCpp,
    MAX_COMBO_POINTS_LIKE_CPP, apply_go_destructible_state_like_cpp, glyph_slot_min_level_like_cpp,
    modify_go_health_pct_like_cpp,
};
mod wotlk_effects_batch4;
pub use wotlk_effects_batch4::{
    PendingSpellSummonRequestLikeCpp, apply_give_rested_xp_like_cpp, apply_give_xp_capped_like_cpp,
    compute_modified_aura_stacks_like_cpp, register_pending_spell_summon_like_cpp,
    remove_player_talent_like_cpp, take_pending_spell_summon_like_cpp,
};
mod wotlk_effects_batch5;
pub use wotlk_effects_batch5::{
    SpellBatch5SignalLikeCpp, compute_battle_pet_heal_pct_like_cpp,
    push_spell_batch5_signal_like_cpp, take_spell_batch5_signals_like_cpp,
};
mod wotlk_effects_batch6;
pub use wotlk_effects_batch6::{
    ACTION_BUTTON_CAST_OFFSET_LIKE_CPP, GUILD_VAULT_MAX_TABS_LIKE_CPP, SpellBatch6SignalLikeCpp,
    push_spell_batch6_signal_like_cpp, take_spell_batch6_signals_like_cpp,
    unlock_guild_vault_tab_index_like_cpp,
};
mod wotlk_effects_batch7;
pub use wotlk_effects_batch7::{
    SpellBatch7SignalLikeCpp, SpellDeferredSignalPlanLikeCpp,
    clear_all_spell_batch_signals_like_cpp, drain_and_apply_deferred_spell_phase_signals_like_cpp,
    push_spell_batch7_signal_like_cpp, take_and_classify_spell_batch_signals_like_cpp,
    take_spell_batch7_signals_like_cpp,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerNormalPreGoFailureLikeCpp {
    MissingReagent(u32),
    MissingCurrency(u16),
    Power,
    Unavailable(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ServerNormalPreGoPlanLikeCpp {
    pub metadata: SpellCastMetadata,
    pub take_cast_item: bool,
    pub take_cast_item_before_effects: bool,
}

pub use cast_prerequisites::*;
pub use cast_state::*;
pub use channel_and_missile::*;
pub use unit_area_aura_tick::{
    is_paladin_specific_aura_like_cpp, teardown_player_owned_unit_area_auras_like_cpp,
    tick_player_owned_unit_area_auras_like_cpp,
};
pub use checks::*;
pub use completion::execute_quest_reward_spells_like_cpp;
pub use destinations::*;
#[cfg(test)]
pub(crate) use execution::spell_go_original_cast_id_like_cpp;
pub use execution::*;
pub use execution_support::validate_server_normal_spell_execution_availability_like_cpp;
#[cfg(test)]
pub(crate) use execution_support::{
    validate_spell_effect_routes_like_cpp, validate_spell_effect_routes_with_script_like_cpp,
};
pub use farsight::*;
pub use item_effects::*;
pub use nearby_entry::*;
pub use overloads::*;
pub use player_effects::*;
pub use target_redirect::*;

/// The World session as the spell execution's host (supertrait: the spell
/// effect host). The effect bodies that reach the World quest, social,
/// visibility, item and acquisition state are called here as host methods;
/// where such a body has moved to this crate or above it (#1363 slice 12b2),
/// the World impl names the moved free function.
pub trait SpellExecutionHostLikeCpp:
    SpellEffectHostLikeCpp + wow_world_inventory::BattlePetSessionHostLikeCpp + Send + Sync
{
    /// Resolve a physical Player item through its canonical owner and the
    /// existing effective item-level catalogs before a normal cast retains it.
    fn server_normal_physical_item_facts_like_cpp(
        &self,
        item_guid: ObjectGuid,
    ) -> Option<(u32, u32)>;
    /// Source `TakePower`/`TakeReagents`/`SendSpellCooldown` operation. It
    /// applies canonical native costs and history before SpellGo and returns
    /// only the deferred physical cast-item action.
    fn server_normal_pre_go_like_cpp(
        &mut self,
        spell_info: &wow_data::SpellInfo,
        cast_id: ObjectGuid,
        visual: &wow_packet::packets::spell::SpellCastVisual,
        metadata: SpellCastMetadata,
    ) -> Result<ServerNormalPreGoPlanLikeCpp, ServerNormalPreGoFailureLikeCpp>;
    /// Check reagent/currency costs for a normal client cast during prepare.
    /// Sends `SMSG_CAST_FAILED(Reagents)` and returns `false` on shortage.
    fn check_client_reagents_like_cpp(
        &mut self,
        _spell_info: &wow_data::SpellInfo,
        _cast_id: ObjectGuid,
        _visual: &wow_packet::packets::spell::SpellCastVisual,
        _metadata: SpellCastMetadata,
    ) -> bool {
        true
    }
    /// Atomically re-check and debit reagent/currency costs for a normal client
    /// cast before `SMSG_SPELL_GO`. Sends `SMSG_CAST_FAILED(Reagents)` and
    /// returns `false` if reagents were removed mid-cast.
    fn take_client_reagents_like_cpp(
        &mut self,
        _spell_info: &wow_data::SpellInfo,
        _cast_id: ObjectGuid,
        _visual: &wow_packet::packets::spell::SpellCastVisual,
        _metadata: SpellCastMetadata,
    ) -> bool {
        true
    }
    /// Record per-spell/category cooldown or consume a spell charge in native
    /// `SpellHistory` for a normal client cast. Returns `true` when handled via
    /// canonical `SpellHistory`, or `false` when the fallback recorder should run.
    fn apply_client_spell_cooldown_like_cpp(
        &mut self,
        _spell_info: &wow_data::SpellInfo,
        _metadata: SpellCastMetadata,
    ) -> bool {
        false
    }
    /// Source `TakeCastItem`, called at its actual hit-delay phase. The World
    /// adapter re-reads the retained physical item here, after any intervening
    /// effects, and recomputes charge/count consumption.
    fn take_server_normal_cast_item_like_cpp(
        &mut self,
        spell_info: &wow_data::SpellInfo,
        metadata: SpellCastMetadata,
    ) -> Result<SpellCastMetadata, &'static str>;
    fn mutate_cast_execution_like_cpp<R>(
        &mut self,
        f: impl FnOnce(&mut wow_entities::CastExecutionStateLikeCpp) -> R,
    ) -> Option<R>;
    /// Prove the complete absence of C++ script and linked-spell runtime hooks
    /// for one exact source spell. Hosts without that authority fail closed.
    fn spell_has_no_unrepresented_runtime_hooks_like_cpp(&self, spell_id: u32) -> bool {
        let _ = spell_id;
        false
    }
    fn has_represented_battle_pet_journal_lock_like_cpp(&self) -> bool;
    fn represented_battle_pet_like_cpp(
        &self,
        pet_guid: ObjectGuid,
    ) -> Option<wow_world_core::session::RepresentedBattlePetDataLikeCpp>;
    fn force_update_visibility_with_catalogs_like_cpp(
        &mut self,
        creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    ) -> impl Future<Output = ()> + Send;
    fn consume_add_farsight_set_seer_outcome_like_cpp(
        &mut self,
        outcome: &wow_map::map::FarsightDynamicObjectCreateOutcomeLikeCpp,
    ) -> bool;
    fn represented_nearby_entry_destination_like_cpp(
        &self,
        effect: &wow_data::SpellEffectInfo,
        caster_position: &Position,
        range: f32,
        implicit_conditions: Option<&[wow_data::Condition]>,
    ) -> Option<Position>;
    fn apply_creature_aura_with_provenance_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        target_guid: ObjectGuid,
        effect_mask: u32,
        duration_ms: u32,
        provenance: wow_entities::AuraCastProvenanceLikeCpp,
    ) -> Result<(), &'static str>;
    fn apply_aura_with_effect_mask_and_provenance_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        duration_ms: u32,
        aura_flags: u32,
        effect_mask: u32,
        provenance: wow_entities::AuraCastProvenanceLikeCpp,
        send_update: bool,
    ) -> Result<(), &'static str>;
    fn apply_ghost_wisp_aura(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        spell_info: &wow_data::SpellInfo,
        duration_ms: u32,
        effect_mask: u32,
        stack_amount: u32,
        attributes1: u32,
        attributes5: u32,
        creation: Result<(u32, wow_entities::AuraCastProvenanceLikeCpp, u8), &'static str>,
    ) -> Result<(), &'static str>;
    fn apply_resurrection_sickness_aura(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        spell_info: &wow_data::SpellInfo,
        duration_total: i32,
        stack_amount: u32,
        attributes1: u32,
        attributes5: u32,
        creation: Result<(u32, wow_entities::AuraCastProvenanceLikeCpp, u8), &'static str>,
        cast_metadata: SpellCastMetadata,
    ) -> Result<(), &'static str>;
    fn apply_durability_damage_effect_like_cpp(
        &mut self,
        effect: u32,
        damage: i32,
        slot: i32,
        target_guid: ObjectGuid,
    );
    fn apply_durability_damage_pct_effect_like_cpp(
        &mut self,
        damage: i32,
        slot: i32,
        target_guid: ObjectGuid,
    );
    fn apply_duel_effect_like_cpp(
        &mut self,
        spell_id: i32,
        gameobject_entry: i32,
        target_guid: ObjectGuid,
    ) -> bool;
    fn apply_learn_spell_effect_like_cpp(
        &mut self,
        spell: i32,
        target: ObjectGuid,
    ) -> impl Future<Output = bool> + Send;
    fn apply_reputation_effect_like_cpp(
        &mut self,
        damage: i32,
        misc_value: i32,
        target_guid: ObjectGuid,
    ) -> bool;
    fn apply_quest_complete_effect_like_cpp(
        &mut self,
        item_guid_generator: &wow_core::ObjectGuidGenerator,
        target_guid: ObjectGuid,
        quest_id: i32,
    ) -> impl Future<Output = Result<(), &'static str>> + Send;
    fn apply_force_deselect_effect_like_cpp(&mut self) -> bool;
    /// C++ `Spell::EffectStuck` spans canonical spell history, death/repop,
    /// and teleport owners. This boxed callback breaks the obtain-spell cast
    /// recursion while the Application operation retains those owners.
    fn apply_stuck_effect_like_cpp<'a>(
        &'a mut self,
        item_guid_generator: &'a wow_core::ObjectGuidGenerator,
        creature_spawn_catalogs: &'a CreatureSpawnCatalogsLikeCpp,
        caster_guid: ObjectGuid,
    ) -> Pin<Box<dyn Future<Output = Result<(), &'static str>> + Send + 'a>>;
    /// C++ `Spell::EffectSelfResurrect` after its input values are frozen.
    /// The boxed future breaks the real obtain-spell -> normal-cast -> effect
    /// recursion while retaining the canonical Player continuation.
    fn self_resurrect_player_like_cpp<'a>(
        &'a mut self,
        item_guid_generator: &'a wow_core::ObjectGuidGenerator,
        creature_spawn_catalogs: &'a CreatureSpawnCatalogsLikeCpp,
        health: u32,
        mana: u32,
    ) -> Pin<Box<dyn Future<Output = Result<(), &'static str>> + Send + 'a>>;
    /// The World test session's handle-less capability owner for the moved
    /// proficiency effect's fixture step; `None` for every other host.
    #[cfg(any(test, feature = "test-fixtures"))]
    fn mutate_player_persistent_capability_state_like_cpp<R>(
        &mut self,
        mutate: impl FnOnce(&mut wow_entities::PlayerPersistentCapabilityStateLikeCpp) -> R,
    ) -> Option<R> {
        let _ = mutate;
        None
    }
    /// The World test session's represented seer fixture, which the moved
    /// farsight seer consumer writes; a no-op for every other host.
    #[cfg(any(test, feature = "test-fixtures"))]
    fn set_represented_seer_guid_fixture_like_cpp(&mut self, guid: Option<ObjectGuid>) {
        let _ = guid;
    }

    /// Whether any linked module wants `player.spell_cast` (#1444 H3).
    fn spell_cast_hook_wanted_like_cpp(&self) -> bool {
        false
    }

    /// `player.spell_cast`: TrinityCore `OnPlayerSpellCast`, raised once per
    /// player cast after `SMSG_SPELL_GO`, with no guard or await in scope.
    fn spell_cast_hook_like_cpp(&mut self, _event: &crate::SpellCastHookEventLikeCpp) {}
}
