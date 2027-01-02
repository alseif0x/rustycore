//! World-session spell state and its application-owned operations.

#[cfg(test)]
#[path = "../unit_tests/absorb_and_positivity_tests.rs"]
mod absorb_and_positivity_tests;
pub mod aura_effects;
mod aura_rows;
mod aura_session;
mod aura_update_session;
mod effect_session;
mod execution_session;
mod gameobject_use_session;
mod login_spell_application;
pub mod login_spell_rules;
#[cfg(test)]
#[path = "../unit_tests/login_spell_rules_tests.rs"]
mod login_spell_rules_tests;
#[cfg(test)]
#[path = "../unit_tests/melee_and_armor_rules_tests.rs"]
mod melee_and_armor_rules_tests;
pub mod melee_damage;
pub mod melee_rules;
mod module_hooks;
pub mod player_cast;
mod player_cast_session;
mod profession;
mod records;
mod selected_wisp_transform;
mod self_resurrection;
mod session;
mod spell_acquisition;
mod spell_acquisition_application;
#[cfg(test)]
#[path = "../unit_tests/spell_acquisition_application_runtime_tests.rs"]
mod spell_acquisition_application_runtime_tests;
#[cfg(test)]
#[path = "../unit_tests/spell_acquisition_application_validation_tests.rs"]
mod spell_acquisition_application_validation_tests;
#[cfg(test)]
#[path = "../unit_tests/spell_acquisition_planner_tests.rs"]
mod spell_acquisition_planner_tests;
pub mod spell_cast_adapter;
mod spell_click_session;
pub mod spell_crit_and_resist;
mod spell_history_maintenance;
pub mod spell_scripts;
mod spell_state_session;
mod spellbook_session;
mod state;
mod talent_session;
#[cfg(any(test, feature = "test-fixtures"))]
mod test_support;
mod toy_session;

pub use aura_rows::{CharacterAuraEffectRowLikeCpp, CharacterAuraRowLikeCpp};
#[cfg(any(test, feature = "test-fixtures"))]
pub use aura_session::update_represented_flight_flags_for_flight_aura_like_cpp;
pub use aura_session::{
    AURA_TRIGGER_HEALTH_ABOVE_LIKE_CPP, AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP,
    AURA_TRIGGER_POWER_GAIN_LIKE_CPP, AURA_TRIGGER_POWER_LOSS_LIKE_CPP,
    DiminishingResolutionLikeCpp, DiminishingReturnsTypeLikeCpp, ReflectChargeDropOutcomeLikeCpp,
    SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAG_NON_PERIODIC_DAMAGE_LIKE_CPP, SpellDiminishInfoLikeCpp,
    SpellHitCheckInputsLikeCpp, WotlkAuraEffectSummaryLikeCpp, active_aura_phase_ids_like_cpp,
    apply_melee_damage_bonus_taken_like_cpp, attacker_rage_from_damage_dealt_pct_like_cpp,
    aura_phase_ids_like_cpp, classify_spell_diminish_info_like_cpp,
    collect_crit_chance_versus_target_health_auras_like_cpp,
    collect_expire_triggered_spells_like_cpp, collect_ignore_target_resist_amounts_like_cpp,
    consume_spell_reflect_charge_like_cpp, count_pct_from_max_health_like_cpp,
    crit_chance_for_caster_with_abilities_like_cpp, drain_and_execute_aura_trigger_spells_like_cpp,
    eval_crit_chance_versus_target_health_like_cpp, evaluate_spell_hit_result_like_cpp,
    interrupt_creature_auras_on_damage_like_cpp, interrupt_player_auras_on_damage_like_cpp,
    interrupt_remote_player_auras_on_damage_like_cpp, interrupt_unit_auras_on_damage_like_cpp,
    on_creature_auras_expired_like_cpp, on_player_aura_removed_diminishing_like_cpp,
    player_flat_cooldown_mod_ms_like_cpp, player_has_aura_affecting_spell_like_cpp,
    player_spell_category_cooldown_mod_ms_like_cpp, power_pct_of_like_cpp,
    record_diminishing_aura_applied_for_host_target_like_cpp,
    resolve_and_advance_diminishing_on_unit_like_cpp, resolve_diminishing_for_host_target_like_cpp,
    selected_aura_max_charges, should_trigger_on_health_apply_like_cpp,
    should_trigger_on_health_change_like_cpp, should_trigger_on_power_apply_like_cpp,
    should_trigger_on_power_change_like_cpp, spell_is_area_of_effect_like_cpp,
    spell_reflect_flags_like_cpp, sync_unit_cc_flags_and_states_from_auras_like_cpp,
    sync_unit_cc_states_from_flags_like_cpp, total_aura_modifier_including_runtime_like_cpp,
    unit_power_gain_multiplier_like_cpp, victim_aoe_damage_avoidance_multiplier_like_cpp,
    victim_block_crit_chance_like_cpp,
    victim_caster_filtered_spell_damage_taken_multiplier_like_cpp,
    victim_damage_percent_taken_multiplier_including_runtime_like_cpp,
    victim_has_caster_in_front_arc_pi_like_cpp, victim_has_detaunt_from_caster_like_cpp,
    victim_mechanic_damage_taken_multiplier_like_cpp, victim_mechanic_resist_chance_like_cpp,
    victim_melee_spell_damage_taken_like_cpp, victim_periodic_damage_taken_multiplier_like_cpp,
    victim_spell_damage_taken_multiplier_like_cpp, victim_spell_reflect_chance_like_cpp,
};
pub use aura_session::{
    AuraHostLikeCpp, DispelBacklashEventLikeCpp, DispelBacklashKindLikeCpp, DispelModeLikeCpp,
    DispelRollOutcomeLikeCpp, DispelSuccessEntryLikeCpp, DispellableAuraCandidateLikeCpp,
    MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP, MECHANIC_BLEED_LIKE_CPP, POWER_ALL_LIKE_CPP,
    PROC_CHAIN_HARD_LIMIT_LIKE_CPP, PeriodicCreatureKillLikeCpp, ProcDispatchSummaryLikeCpp,
    ProcEventRuntimeInfoLikeCpp, SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP,
    SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP, SelectedAuraLifetimeResult,
    UNSTABLE_AFFLICTION_SILENCE_FALLBACK_MS_LIKE_CPP, UnitDispelMutationResultLikeCpp,
    apply_dispel_effect_like_cpp, apply_dispel_mechanic_effect_like_cpp,
    apply_dispel_removals_on_unit_like_cpp, apply_periodic_haste_to_period_ms_like_cpp,
    apply_silence_aura_directly_on_unit_like_cpp, apply_steal_beneficial_buff_effect_like_cpp,
    build_aura_update_for_dispel_mutations_like_cpp, calc_dispel_chance_on_unit_like_cpp,
    calc_obs_mod_power_gain_like_cpp, calc_ppm_proc_chance_like_cpp, calc_proc_chance_like_cpp,
    calc_real_ppm_proc_chance_like_cpp, can_periodic_tick_crit_like_cpp,
    cap_stolen_aura_duration_ms_like_cpp, ceil_pct_of_max_health_like_cpp,
    clear_non_death_persistent_player_auras_on_death_like_cpp,
    collect_dispellable_auras_on_unit_like_cpp, dispatch_pvp_victim_spell_procs_like_cpp,
    dispel_mechanic_auras_on_unit_like_cpp, eval_player_caster_unit_condition_like_cpp,
    execute_dispel_rolls_like_cpp, execute_dispel_rolls_with_rng_like_cpp,
    insert_player_visible_aura_like_cpp, is_periodic_aura_type_like_cpp,
    is_periodic_damage_reduced_by_armor_like_cpp, is_unstable_affliction_spell_like_cpp,
    is_vampiric_touch_spell_like_cpp, load_represented_character_auras_like_cpp,
    melee_hit_mask_from_hit_info_like_cpp, next_player_visible_aura_slot_like_cpp,
    process_delayed_bg_restore_operations_like_cpp, remove_auras_with_interrupt_flags_like_cpp,
    remove_indoor_outdoor_auras_for_current_position_represented_like_cpp,
    remove_moving_or_turning_interrupt_auras_for_far_teleport_like_cpp,
    remove_represented_auras_due_to_item_spell_like_cpp,
    remove_represented_auras_due_to_spell_like_cpp,
    remove_represented_mounted_auras_by_type_like_cpp,
    remove_represented_owned_auras_due_to_spell_like_cpp,
    represented_mount_capability_selection_for_type_like_cpp,
    represented_spell_area_autocast_source_is_empty_like_cpp,
    represented_trait_config_aura_source_is_empty_like_cpp, send_aura_update_applied,
    set_player_aura_duration, sync_creature_cc_unit_flags_like_cpp,
    sync_player_cc_unit_flags_like_cpp, tick_auras_expiry_only,
    tick_periodic_auras_collecting_kills_like_cpp, tick_periodic_auras_like_cpp,
    tick_selected_aura_lifetimes, trigger_auras_proc_on_event_like_cpp,
    trigger_auras_proc_on_event_with_clock_and_roller_like_cpp,
    trigger_creature_melee_taken_proc_like_cpp, trigger_melee_proc_on_player_session_like_cpp,
    trigger_player_jump_proc_like_cpp, trigger_player_melee_swings_proc_like_cpp,
    units_are_friendly_like_cpp, update_player_collision_height_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use aura_session::{
    SPELL_AURA_INTERRUPT_FLAG_MOVING_LIKE_CPP, apply_represented_mounted_aura_like_cpp,
    apply_represented_provide_spell_focus_aura_like_cpp,
    represented_mount_aura_display_candidates_like_cpp,
    represented_player_aura_state_mask_like_cpp, represented_unit_aura_state_mask_like_cpp,
};
pub use aura_session::{SelectedAuraRefreshPolicy, selected_aura_refresh_policy};
#[cfg(any(test, feature = "test-fixtures"))]
pub use aura_session::{flush_pending_selected_aura_updates, tick_auras};
pub use aura_update_session::handle_player_aura_update;
#[cfg(any(test, feature = "test-fixtures"))]
pub use effect_session::{
    ApplyEffectSummonObjectSlotSessionOutcomeLikeCpp,
    ApplyEffectSummonObjectSlotSessionStatusLikeCpp, apply_effect_summon_object_slot_like_cpp,
    apply_modify_spell_charges_effect_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use effect_session::{
    ApplyEffectSummonObjectWildSessionOutcomeLikeCpp,
    ApplyEffectSummonObjectWildSessionStatusLikeCpp, DAMAGE_FIRE_LIKE_CPP,
    apply_damage_with_generator_like_cpp, apply_effect_add_farsight_like_cpp,
    apply_effect_summon_object_wild_like_cpp, apply_heal, apply_heal_max_health_like_cpp,
    apply_spell_initial_threat_like_cpp, implicit_target_conditions_like_cpp,
    player_homebind_update_request_like_cpp, represented_melee_damage_bonus_done_like_cpp,
    represented_spell_damage_bonus_done_like_cpp, represented_spell_healing_bonus_done_like_cpp,
    represented_target_aura_state_mask_like_cpp, represented_target_creature_type_mask_like_cpp,
    represented_target_mechanic_mask_like_cpp,
};
pub use effect_session::{
    SPELL_DRUNKEN_VOMIT_LIKE_CPP, SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP,
    SPELL_HAND_OF_RECKONING_LIKE_CPP, SpellEffectHostLikeCpp, apply_block_effect_like_cpp,
    apply_dismiss_pet_effect_like_cpp, apply_parry_effect_like_cpp,
    canonical_threatened_by_me_owner_guids_like_cpp, current_map_dungeon_state_like_cpp,
    current_map_is_dungeon_like_cpp, disallowed_mount_form_from_catalogs,
    hydrate_canonical_threat_relevant_auras_like_cpp,
    notify_other_players_visibility_changed_like_cpp, persist_player_homebind_like_cpp,
    player_current_map_instanceable_like_cpp, record_spell_execute_log_durability_damage_like_cpp,
    record_spell_execute_log_unsummon_object_like_cpp, represented_disallowed_mount_form_like_cpp,
    represented_homebind_like_cpp, set_represented_homebind_like_cpp,
    should_trigger_drunken_vomit_like_cpp, should_trigger_hand_of_reckoning_damage_like_cpp,
    sync_represented_creature_threat_to_canonical_like_cpp,
};
pub use execution_session::take_spell_power_like_cpp;
pub use execution_session::{
    ACTION_BUTTON_CAST_OFFSET_LIKE_CPP, DamagePushbackOutcomeLikeCpp, GO_FLAG_DAMAGED_LIKE_CPP,
    GO_FLAG_DESTROYED_LIKE_CPP, GUILD_VAULT_MAX_TABS_LIKE_CPP, GoDestructibleStateLikeCpp,
    MAX_COMBO_POINTS_LIKE_CPP, OwnerGuardianStatSnapshotLikeCpp,
    PendingDestructibleBuildingEventLikeCpp, PendingInsigniaLootLikeCpp,
    PendingPetLifecycleSignalLikeCpp, PendingProfessionLootSignalLikeCpp,
    PendingSpellSummonRequestLikeCpp, PendingTalentSpecSignalLikeCpp,
    SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP, SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST_LIKE_CPP,
    SPELL_FEED_PET_EFFECT_LIKE_CPP, SPELL_TOTEMIC_RECALL_ENERGIZE_LIKE_CPP,
    SUMMON_CATEGORY_ALLY_LIKE_CPP, SUMMON_CATEGORY_PET_LIKE_CPP, SUMMON_CATEGORY_PUPPET_LIKE_CPP,
    SUMMON_CATEGORY_UNK_LIKE_CPP, SUMMON_CATEGORY_VEHICLE_LIKE_CPP, SUMMON_CATEGORY_WILD_LIKE_CPP,
    SUMMON_TITLE_COMPANION_LIKE_CPP, SUMMON_TITLE_GUARDIAN_LIKE_CPP,
    SUMMON_TITLE_LIGHTWELL_LIKE_CPP, SUMMON_TITLE_MINION_LIKE_CPP, SUMMON_TITLE_MOUNT_LIKE_CPP,
    SUMMON_TITLE_NONE_LIKE_CPP, SUMMON_TITLE_PET_LIKE_CPP, SUMMON_TITLE_RUNEBLADE_LIKE_CPP,
    SUMMON_TITLE_TOTEM_LIKE_CPP, SUMMON_TITLE_VEHICLE_LIKE_CPP, ServerNormalPreGoFailureLikeCpp,
    ServerNormalPreGoPlanLikeCpp, SpellBatch5SignalLikeCpp, SpellBatch6SignalLikeCpp,
    SpellBatch7SignalLikeCpp, SpellDeferredSignalPlanLikeCpp, SpellExecutionHostLikeCpp,
    SpellRedirectKindLikeCpp, SpellRedirectOutcomeLikeCpp, TARGET_FLAG_UNIT_ENEMY_LIKE_CPP,
    TARGET_FLAG_UNIT_LIKE_CPP, TriggeredSpellEventLikeCpp,
    apply_damage_pushback_and_interrupt_like_cpp, apply_durability_damage_effect_like_cpp,
    apply_give_rested_xp_like_cpp, apply_give_xp_capped_like_cpp,
    apply_go_destructible_state_like_cpp,
    apply_inventory_item_obtain_spells_with_generator_like_cpp,
    apply_item_looted_spell_with_generator_like_cpp, apply_proficiency_effect_like_cpp,
    build_pet_spells_message_for_pet_like_cpp, cast_all_obtain_spells_like_cpp,
    check_client_cast_prerequisites_like_cpp, check_represented_cast_preparation_like_cpp,
    check_represented_caster_death_like_cpp, clear_all_spell_batch_signals_like_cpp,
    clear_pending_destructible_building_events_for_tests_like_cpp,
    client_spell_on_cooldown_like_cpp, compute_battle_pet_heal_pct_like_cpp,
    compute_modified_aura_stacks_like_cpp, consume_add_farsight_set_seer_outcome_like_cpp,
    drain_and_apply_deferred_spell_phase_signals_like_cpp, execute_quest_reward_spells_like_cpp,
    execute_server_triggered_spell_like_cpp,
    execute_spell_with_visual_and_target_data_and_generator_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    feed_pet_benefit_pct_like_cpp, finish_or_cancel_active_channel_like_cpp,
    glyph_slot_min_level_like_cpp, init_pet_stats_and_spells_for_level_like_cpp,
    interrupt_active_player_cast_on_movement_like_cpp, is_multi_summon_properties_id_like_cpp,
    is_paladin_specific_aura_like_cpp, magic_spell_allows_redirection_like_cpp,
    modify_go_health_pct_like_cpp, normalize_caster_only_stuck_target_data_like_cpp,
    normalize_hearthstone_spell_start_target_data_like_cpp,
    override_spell_ignores_power_cost_like_cpp, player_can_cast_spell_while_moving_like_cpp,
    player_cast_publication_like_cpp, publish_player_cast_frame_like_cpp,
    push_pending_destructible_building_event_like_cpp, push_pending_pet_lifecycle_signal_like_cpp,
    push_pending_profession_loot_signal_like_cpp, push_pending_talent_spec_signal_like_cpp,
    push_spell_batch5_signal_like_cpp, push_spell_batch6_signal_like_cpp,
    push_spell_batch7_signal_like_cpp, register_pending_spell_summon_like_cpp,
    remove_player_talent_like_cpp, represented_cast_spell_info_with_trigger_flags_like_cpp,
    represented_nearby_entry_destination_like_cpp,
    resolve_actionbar_override_from_player_auras_like_cpp,
    resolve_magic_or_melee_spell_redirect_on_map_like_cpp,
    take_and_classify_spell_batch_signals_like_cpp,
    take_pending_destructible_building_events_like_cpp, take_pending_insignia_loots_like_cpp,
    take_pending_pet_lifecycle_signals_like_cpp, take_pending_profession_loot_signals_like_cpp,
    take_pending_spell_summon_like_cpp, take_pending_talent_spec_signals_like_cpp,
    take_spell_batch5_signals_like_cpp, take_spell_batch6_signals_like_cpp,
    take_spell_batch7_signals_like_cpp, take_triggered_spell_events_like_cpp,
    tamed_pet_level_like_cpp, teardown_player_owned_unit_area_auras_like_cpp,
    teardown_player_spells_on_death_or_transfer_like_cpp,
    tick_active_channel_and_area_spells_like_cpp, tick_player_owned_unit_area_auras_like_cpp,
    totem_is_immuned_to_spell_effect_like_cpp, unlock_guild_vault_tab_index_like_cpp,
    validate_server_normal_spell_execution_availability_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use execution_session::{
    represented_transport_destination_world_position_like_cpp,
    send_set_viewpoint_target_visibility_like_cpp,
};
pub use gameobject_use_session::{
    handle_game_obj_use_with_spell_execution_like_cpp,
    tick_represented_gameobjects_and_trap_spells_with_generator_like_cpp,
};
pub use login_spell_application::{
    apply_loaded_known_spell_dependencies_like_cpp,
    apply_loaded_spell_dependencies_from_roots_like_cpp,
    apply_loaded_spell_dependency_skills_like_cpp,
    apply_login_known_spell_combat_capabilities_like_cpp,
    apply_represented_first_login_cast_spells_with_catalogs_like_cpp,
    apply_represented_first_login_flag_if_needed_like_cpp,
    apply_represented_start_all_spells_with_catalogs_like_cpp,
    init_death_knight_runes_on_login_like_cpp, load_account_mounts_like_cpp,
    promote_loaded_character_mount_spells_like_cpp, set_account_mounts_like_cpp,
    set_known_spells_like_cpp, set_represented_favorite_known_spells_like_cpp,
};
pub use module_hooks::SpellCastHookEventLikeCpp;
pub use player_cast::{
    DkRuneSpellCostLikeCpp, PlayerCastPublicationPhaseLikeCpp,
    add_rune_power_packet_from_mask_like_cpp, check_dk_rune_costs_like_cpp,
    convert_rune_packet_from_result_like_cpp, is_rune_power_type_like_cpp,
    resync_runes_packet_from_snapshot_like_cpp, rune_data_from_snapshot_like_cpp,
    rune_regen_debug_packet_for_player_like_cpp, take_dk_rune_power_like_cpp,
    tick_dk_runes_for_session_like_cpp,
};
pub use player_cast::{
    PhysicalCastItemLikeCpp, ServerNormalCastCostFactsLikeCpp, ServerNormalCastItemUsePlanLikeCpp,
    ServerNormalCastItemUsePlanResultLikeCpp, ServerNormalCooldownFactsLikeCpp,
    ServerNormalCooldownMutationLikeCpp, ServerNormalCooldownPlanLikeCpp,
    ServerNormalCostResultLikeCpp, add_server_normal_global_cooldown_like_cpp,
    apply_server_normal_cooldown_plan_like_cpp, resolved_spell_cooldown_category_id_like_cpp,
    server_normal_cast_item_use_plan_like_cpp, server_normal_cooldown_plan_like_cpp,
    server_normal_cooldown_ready_like_cpp, server_normal_cost_plan_like_cpp,
    server_normal_cost_result_like_cpp, server_normal_global_cooldown_state_like_cpp,
    server_normal_take_cast_item_before_effects_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use player_cast_session::take_ready_player_cast_like_cpp;
pub use player_cast_session::{
    PlayerCastHostLikeCpp, SpellCastEntryKindLikeCpp, allocate_player_cast_identity_like_cpp,
    handle_cast_spell_with_catalogs_like_cpp, handle_player_cast_publication_like_cpp,
    handle_self_res_with_generator_like_cpp, handle_spell_cast_entry_with_catalogs_like_cpp,
    handle_spell_click_with_generator_like_cpp, handle_use_item_with_catalogs_like_cpp,
    is_spell_disabled_for_player_like_cpp, next_represented_spell_cast_guid_like_cpp,
    tick_active_spell_cast_with_generator_like_cpp,
};
pub use player_cast_session::{
    cast_server_normal_player_spell_with_generator_like_cpp,
    try_cast_server_normal_player_spell_with_generator_like_cpp,
};
pub use profession::{
    DEFAULT_MAX_PRIMARY_TRADE_SKILLS_LIKE_CPP, MAX_PRIMARY_TRADE_SKILLS_CONFIG_LIKE_CPP,
    NO_PRIMARY_PROFESSION_EQUIPMENT_SLOT_LIKE_CPP, PlannedPrimaryProfessionLikeCpp,
    PlayerSkillProfessionSnapshotLikeCpp, PrimaryProfessionCapacityAnalysisLikeCpp,
    PrimaryProfessionCapacityPlanErrorLikeCpp, PrimaryProfessionCapacityPlanLikeCpp,
    PrimaryProfessionEquipmentSlotLikeCpp, PrimaryProfessionSlotNormalizationLikeCpp,
    PrimaryProfessionSlotNormalizationReasonLikeCpp, analyze_primary_professions_like_cpp,
    plan_primary_professions_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use records::canonical_player_spell_runtime_like_cpp;
pub use records::{
    RepresentedCharacterSpellChargeLikeCpp, RepresentedCharacterSpellCooldownLikeCpp,
    RepresentedPlayerSpellLikeCpp, RepresentedPlayerSpellRuntimeLikeCpp,
    RepresentedPlayerSpellStateLikeCpp, RepresentedSpellFocusObjectLikeCpp,
    canonical_player_spell_record_like_cpp, represented_player_spell_record_like_cpp,
    represented_player_spell_runtime_like_cpp,
};
pub use selected_wisp_transform::apply_selected_wisp_transform;
pub use session::{
    AREA_FLAG_FREE_FOR_ALL_PVP_LIKE_CPP, RepresentedShapeshiftMutationLikeCpp,
    SelectedAuraPublicationCatalogs, collect_player_pending_selected_aura_updates,
    player_aura_info_like_cpp, represented_aura_effect_amounts_like_cpp,
    shapeshift_form_of_spell_like_cpp, unit_owned_apply_aura_effect_mask_like_cpp,
};

pub(crate) use aura_session::validate_selected_aura_application;
pub use player_cast_session::{
    HUNTER_AUTO_SHOT_SPELL_ID_LIKE_CPP, WAND_SHOOT_SPELL_ID_LIKE_CPP,
    arm_auto_repeat_spell_like_cpp, arm_on_next_swing_melee_spell_like_cpp,
    cancel_auto_repeat_spell_like_cpp, cancel_auto_repeat_spell_on_hub_like_cpp,
    cancel_on_next_swing_melee_spell_on_hub_like_cpp, check_ranged_weapon_and_ammo_like_cpp,
    execute_ready_on_next_swing_melee_spell_like_cpp, is_auto_repeat_ranged_spell_like_cpp,
    is_on_next_swing_melee_spell_like_cpp, ranged_mod_range_multiplier_like_cpp,
    tick_auto_repeat_spell_with_diff_like_cpp,
};
pub use self_resurrection::{
    SelfResurrectionError, active_spell_cooldown_aura_affects_like_cpp,
    initialize_self_resurrection_spells,
};
pub use spell_acquisition_application::{
    EffectLearningRuntimeLikeCpp, PlayerSpellAcquisitionPersistenceOutcomeLikeCpp,
    PlayerSpellAcquisitionPrepareErrorLikeCpp, PlayerSpellAcquisitionPublicationFaultPointLikeCpp,
    PlayerSpellAcquisitionRuntimeApplyErrorLikeCpp, PlayerSpellAcquisitionRuntimeLikeCpp,
    PreparedPlayerSpellAcquisitionActionsLikeCpp, PreparedPlayerSpellAcquisitionLikeCpp,
    PreparedPlayerSpellAcquisitionOutcomeLikeCpp, apply_base_learning_like_cpp,
    apply_prepared_player_spell_acquisition_actions_like_cpp,
    apply_prepared_player_spell_acquisition_before_save_like_cpp,
    apply_prepared_player_spell_acquisition_like_cpp,
    apply_prepared_player_spell_acquisition_with_before_actions_like_cpp,
    apply_prepared_player_spell_acquisition_with_fault_like_cpp,
    commit_exclusive_player_money_and_spell_acquisition_like_cpp, execute_effect_learning_like_cpp,
    install_prepared_player_spell_acquisition_actions_runtime_like_cpp,
    install_prepared_player_spell_acquisition_runtime_like_cpp,
    may_shallow_fallback_after_profession_plan_error_like_cpp,
    persist_player_spell_acquisition_through_port_like_cpp,
    player_spell_acquisition_persistence_request_like_cpp,
    prepare_player_spell_acquisition_like_cpp, snapshot_has_pending_durable_save_like_cpp,
    validate_prepared_player_spell_acquisition_actions_runtime_like_cpp,
    validate_prepared_player_spell_acquisition_runtime_like_cpp,
};
pub use spell_cast_adapter::present_visual;
pub use spell_click_session::{
    SpellClickHostLikeCpp, represented_handle_spell_click_plan_with_seat_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use spell_click_session::{
    execute_represented_spell_click_plan_with_generator_like_cpp,
    represented_handle_spell_click_plan_like_cpp,
};
pub use spell_history_maintenance::update_player_spell_history;
pub use spell_state_session::{
    SpellStateHostLikeCpp, apply_login_known_spell_proficiencies_like_cpp,
    has_represented_self_res_spell_like_cpp, interrupt_non_melee_spells_for_far_teleport_like_cpp,
    player_persistent_capability_state_snapshot_like_cpp,
    player_resurrection_state_snapshot_like_cpp, player_target_spell_is_hit_inert_like_cpp,
    publish_spell_pull_attack_start_like_cpp, remove_represented_at_login_flag_like_cpp,
    represented_active_glyph_aura_source_is_empty_like_cpp,
    represented_add_player_to_map_aura_source_is_empty_like_cpp,
    represented_cast_speed_multiplier_like_cpp, represented_login_passive_spell_cast_gate_like_cpp,
    represented_player_is_polymorphed_like_cpp,
    represented_update_area_pvp_rule_aura_source_is_empty_like_cpp,
    represented_update_zone_script_aura_source_is_hit_inert_like_cpp,
    resolved_has_represented_aura_effect_like_cpp, resolved_represented_at_login_flags_like_cpp,
    resolved_total_represented_aura_modifier_by_misc_value_like_cpp,
    resolved_total_represented_aura_multiplier_like_cpp,
    set_player_aura_authority_complete_like_cpp, set_represented_at_login_flags_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use spellbook_session::{
    SPELL_AURA_INTERRUPT_FLAG2_CHANGE_TALENT_LIKE_CPP,
    remove_known_spell_with_suppress_messaging_like_cpp,
    replace_loaded_represented_player_spell_rows_like_cpp, resolved_known_spells_like_cpp,
    spell_learn_skill_like_cpp,
};
pub use spellbook_session::{
    SpellbookHostLikeCpp, add_represented_override_spell_like_cpp,
    apply_represented_active_talent_spell_side_effects_like_cpp,
    begin_represented_trait_config_load_like_cpp, clear_represented_fallback_spell_rows_like_cpp,
    clear_represented_trait_and_override_state_like_cpp,
    clear_represented_trait_config_rows_like_cpp, complete_represented_override_spells_like_cpp,
    complete_represented_player_spell_rows_like_cpp,
    complete_represented_spell_trait_definition_ids_like_cpp,
    complete_represented_trait_config_rows_like_cpp, install_loaded_spell_row_like_cpp,
    invalidate_represented_player_spell_rows_like_cpp,
    invalidate_represented_spell_acquisition_auxiliary_authority_like_cpp, known_spells_like_cpp,
    learn_account_mount_spells_like_cpp, learn_dependent_known_spell_like_cpp,
    learn_known_spell_like_cpp, load_represented_talent_row_with_spell_side_effects_like_cpp,
    mark_represented_spell_acquisition_snapshot_complete_like_cpp,
    player_spell_runtime_snapshot_like_cpp, remove_known_spell_like_cpp,
    remove_represented_override_spell_like_cpp, represented_cast_spell_info_like_cpp,
    represented_dependent_known_spells_like_cpp, represented_direct_learn_spell_triggers_like_cpp,
    represented_override_spells_like_cpp, represented_spell_valid_for_learning_like_cpp,
    represented_talent_override_spell_pair_like_cpp, represented_talent_spell_id_like_cpp,
    set_complete_represented_player_spell_rows_like_cpp,
    set_complete_represented_spell_trait_definition_ids_like_cpp,
    take_represented_trait_definition_id_like_cpp, with_player_spell_runtime_like_cpp,
};
pub use state::SessionSpellState;
pub use talent_session::{
    TalentHostLikeCpp, apply_represented_login_talent_reset_if_needed_like_cpp,
    handle_learn_talent, learn_represented_talent_like_cpp,
    remove_represented_active_talent_side_effects_like_cpp, reset_represented_talents_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use test_support::PlayerSpellAndTraitTestFixtureLikeCpp;
pub use toy_session::{
    CAST_FLAG_EX_USE_TOY_SPELL_LIKE_CPP, handle_use_toy_with_generator_like_cpp,
};
