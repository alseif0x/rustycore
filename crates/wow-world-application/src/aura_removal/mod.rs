// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Aura application/removal choreography over selected canonical owners.
//! Effect phases remain private and recursive transitions reuse this owner.

mod initial;
mod item_effects;
mod mount_control;
mod movement_speeds;
mod no_reagent;
mod play_scene;
mod publication;
mod shapeshift;
mod shapeshift_display;
mod sickness;
mod stat_application;
mod threat;
pub use item_effects::plan_item_set_aura_refresh_with_access_like_cpp;
mod apply;
mod category_cooldown;
mod context;
mod event_cooldown;
mod feign_death;
mod force_reaction;
mod force_weather;
mod ghost_wisp;
mod item_scaling;
mod remove;
mod trainer_views;
mod trigger_on_change;
mod vehicle_and_charm;
pub use context::AuraApplicationCatalogsLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use context::AuraApplicationFixtureRefsLikeCpp;
pub use context::player_aura_application_cx_like_cpp;

pub struct AuraRemovalCxLikeCpp<'a> {
    spell: &'a mut wow_world_spell::SessionSpellState,
    inventory: &'a mut wow_world_inventory::InventoryState,
    player: wow_world_core::session::PlayerAuraRemovalAccessLikeCpp<'a>,
    mount: wow_world_core::session::AuraMountControlAccessLikeCpp<'a>,
    stats: wow_world_core::session::AuraStatsAccessBuilderLikeCpp<'a>,
    mount_capabilities: Option<&'a wow_data::MountCapabilityStore>,
    spell_store: Option<&'a std::sync::Arc<wow_data::SpellStore>>,
    serverside_spell_store: Option<&'a std::sync::Arc<wow_data::ServersideSpellStoreLikeCpp>>,
    spell_aura_options_store: Option<&'a wow_data::SpellAuraOptionsStore>,
    spell_misc_store: Option<&'a wow_data::SpellMiscStore>,
    spell_category_store: Option<&'a wow_data::SpellCategoryStore>,
    spell_class_options_store: Option<&'a wow_data::SpellClassOptionsStore>,
    spell_duration_store: Option<&'a wow_data::SpellDurationStore>,
    spell_proc_store: Option<&'a wow_data::SpellProcStoreLikeCpp>,
    spell_group_store: Option<&'a wow_data::SpellGroupStoreLikeCpp>,
    spell_group_stack_rule_store: Option<&'a wow_data::SpellGroupStackRuleStoreLikeCpp>,
    spell_chain_store: Option<&'a wow_data::SpellChainStoreLikeCpp>,
    spell_script_names_store: Option<&'a wow_data::SpellScriptNamesStoreLikeCpp>,
    classes_store: Option<&'a wow_data::character_progression::ChrClassesStore>,
    difficulty_store: Option<&'a wow_data::DifficultyStore>,
    item_sets: wow_world_core::session::OwnedItemSetAccessLikeCpp<'a>,
    item_store: Option<&'a std::sync::Arc<wow_data::ItemStore>>,
    item_stats: Option<&'a std::sync::Arc<wow_data::ItemStatsStore>>,
    item_effects: Option<&'a std::sync::Arc<wow_data::ItemEffectStore>>,
    form_store: Option<&'a wow_data::SpellShapeshiftFormStore>,
    map_difficulty_id: u8,
    display_info_store: Option<&'a wow_data::CreatureDisplayInfoStore>,
    display_info_extra_store: Option<&'a wow_data::CreatureDisplayInfoExtraStore>,
    model_data_store: Option<&'a wow_data::CreatureModelDataStore>,
    races_store: Option<&'a wow_data::character_progression::ChrRacesStore>,
    #[allow(dead_code)]
    shapeshift_display_links_absent: Option<bool>,
    creature_template_store: Option<&'a wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
    creature_model_info_store: Option<&'a wow_data::CreatureModelInfoStoreLikeCpp>,
    map_store: Option<&'a wow_data::map::MapStore>,
    scene_template_store: Option<&'a wow_data::SceneTemplateStoreLikeCpp>,
    scene_script_package_store: Option<&'a wow_data::Db2IdStore>,
    script_name_interner: Option<&'a wow_data::ScriptNameInternerLikeCpp>,
    phase_store: Option<&'a wow_data::PhaseStore>,
    phase_group_store: Option<&'a wow_data::PhaseGroupStore>,
    item_mod_catalogs: wow_world_inventory::ItemModsCatalogsViewLikeCpp<'a>,
    loot: &'a wow_world_loot::LootState,
    consumer_test: bool,
    #[cfg(any(test, feature = "test-fixtures"))]
    shapeshift_form: &'a mut u32,
    #[cfg(any(test, feature = "test-fixtures"))]
    player_class: &'a u8,
    #[cfg(any(test, feature = "test-fixtures"))]
    player_level: &'a u8,
    #[cfg(any(test, feature = "test-fixtures"))]
    scaling_fixture: item_scaling::AuraScalingFixtureRefsLikeCpp<'a>,
    #[cfg(any(test, feature = "test-fixtures"))]
    mount_evidence: mount_control::MountRemovalEvidenceRefsLikeCpp<'a>,
}

struct RemovedAuraLikeCpp {
    aura: wow_entities::AuraApplicationLikeCpp,
    was_mounted: bool,
}
