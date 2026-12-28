// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared immutable creature-text / SmartAI catalogs and lifecycle hook types,
//! split from `creature_text_runtime.rs` (`L7` / `#48`).

use std::collections::HashMap;
use std::sync::Arc;

use wow_data::{
    BroadcastTextStore, CreatureTextStoreLikeCpp, DEFAULT_LISTEN_RANGE_SAY_LIKE_CPP,
    DEFAULT_LISTEN_RANGE_TEXTEMOTE_LIKE_CPP, DEFAULT_LISTEN_RANGE_YELL_LIKE_CPP,
    SmartTalkCatalogLikeCpp,
};
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;

/// Immutable creature-text and SmartAI catalogs shared across ticks.
/// Optional post-lifecycle delivery hook invoked after SmartAI / legacy lifecycle talks.
/// Receives a lazy recipient snapshot callback (so callers with no pending talks avoid scanning
/// `PlayerRegistry`) and returns pre-serialized packets for lock-free delivery.
pub type PostLifecycleTalksHookLikeCpp = Arc<
    dyn Fn(
            &CreatureTextCatalogsLikeCpp,
            &SharedCanonicalMapManager,
            &dyn Fn() -> Vec<PlayerCreatureTextRecipientLikeCpp>,
            &dyn Fn(wow_core::ObjectGuid) -> Option<wow_core::ObjectGuid>,
            Option<&HashMap<u32, String>>,
            u32,
            Option<&crate::smart_script_runtime::SmartScriptTickSummaryLikeCpp>,
            &mut Vec<(u16, u32)>,
        ) -> Vec<CreatureTextDeliveryLikeCpp>
        + Send
        + Sync,
>;

/// Callback executed after dropping `smart_runtime_state` (holding `MapManager` before
/// `CanonicalSpawnMetadataLikeCpp`, matching `update_loop.rs`) for `SMART_ACTION_SPAWN_SPAWNGROUP`
/// (`131`) and `SMART_ACTION_DESPAWN_SPAWNGROUP` (`132`).
/// Args: `(map, group_id, spawn, spawn_flags)`. Returns `true` if live spawns or active state changed.
pub type SmartSpawnGroupHookLikeCpp =
    Arc<dyn Fn(&mut wow_map::Map, u32, bool, u32) -> bool + Send + Sync>;

/// Callback executed under a locked `Map` for compatibility-mode pooled `GameObject`
/// despawn/respawn (`GameObject.cpp:1396, 1759-1763`, Wave P2.226).
/// Args: `(map, go_guid, is_delete)`. Returns `true` if the GameObject belonged to a pool and
/// `PoolMgr::UpdatePool<GameObject>` handled it.
pub type CompatGameObjectPoolUpdateHookLikeCpp =
    Arc<dyn Fn(&mut wow_map::Map, wow_core::ObjectGuid, bool) -> bool + Send + Sync>;

/// Callback executed outside `MapManager` and `smart_runtime_state` locks for
/// `SMART_ACTION_GAME_EVENT_START` (`112`) and `SMART_ACTION_GAME_EVENT_STOP` (`111`)
/// (`SmartScript.cpp:2029-2050`). Args: `(start, event_id)`. Returns `true` if applied.
pub type SmartGameEventControlHookLikeCpp = Arc<dyn Fn(bool, u16) -> bool + Send + Sync>;

/// Callback bridging `wow-world` event triggers to `wow_script::event::on_event_trigger_like_cpp`
/// without adding a `wow-script` dependency to `wow-world`.
/// Args: `(script_name, event_id, target_guid, source_guid, map_id, instance_id)`.
pub type EventTriggerScriptHookLikeCpp = Arc<
    dyn Fn(&str, u32, Option<wow_core::ObjectGuid>, Option<wow_core::ObjectGuid>, u16, u32) -> usize
        + Send
        + Sync,
>;

/// Shared read-only `CreatureTemplate` / stats / model-info catalogs used by
/// `summon_temporary_creature_like_cpp` (`L15` / `#48`).
#[derive(Clone)]
pub struct CreatureSummonTemplateCatalogsLikeCpp {
    pub template_store: Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
    pub difficulty_store: Arc<wow_data::CreatureDifficultyStoreLikeCpp>,
    pub base_stats_store: Arc<wow_data::CreatureBaseStatsStoreLikeCpp>,
    pub health_rates: wow_data::CreatureClassificationHealthRatesLikeCpp,
    pub model_info_store: Arc<wow_data::CreatureModelInfoStoreLikeCpp>,
    pub equipment_store: Option<Arc<wow_data::CreatureEquipmentStoreLikeCpp>>,
    pub addon_store: Option<Arc<wow_data::CreatureAddonStoreLikeCpp>>,
    pub chr_classes_store: Option<Arc<wow_data::character_progression::ChrClassesStore>>,
    pub power_type_store: Option<Arc<wow_data::character_progression::PowerTypeStore>>,
}

#[derive(Clone)]
pub struct CreatureTextCatalogsLikeCpp {
    pub texts: Arc<CreatureTextStoreLikeCpp>,
    pub smart_talks: Arc<SmartTalkCatalogLikeCpp>,
    pub smart_scripts: Arc<wow_ai::SmartScriptStore>,
    pub smart_runtime_state:
        Arc<std::sync::Mutex<crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp>>,
    pub broadcast_texts: Option<Arc<BroadcastTextStore>>,
    pub broadcast_text_locales: Option<Arc<wow_data::BroadcastTextLocaleStoreLikeCpp>>,
    pub spell_store: Option<Arc<wow_data::SpellStore>>,
    pub equipment_store: Option<Arc<wow_data::CreatureEquipmentStoreLikeCpp>>,
    pub criteria_tree_catalog: Option<Arc<wow_world_core::session::CriteriaTreeCatalogLikeCpp>>,
    pub phase_store: Option<Arc<wow_data::PhaseStore>>,
    pub phase_group_store: Option<Arc<wow_data::PhaseGroupStore>>,
    pub waypoint_paths: Option<Arc<std::collections::BTreeMap<u32, wow_movement::WaypointPath>>>,
    pub summon_templates: Option<CreatureSummonTemplateCatalogsLikeCpp>,
    pub summon_groups: Option<Arc<wow_data::CreatureSummonGroupStoreLikeCpp>>,
    pub scene_templates: Option<Arc<wow_data::SceneTemplateStoreLikeCpp>>,
    pub scene_script_packages: Option<Arc<wow_data::Db2IdStore>>,
    pub conversations: Option<Arc<wow_data::ConversationDataStoreLikeCpp>>,
    pub condition_store: Option<Arc<wow_data::ConditionEntriesByTypeStore>>,
    pub player_condition_store: Option<Arc<wow_data::PlayerConditionStore>>,
    pub faction_store: Option<Arc<wow_data::progression_rewards::FactionStore>>,
    pub battle_pet_account_registry:
        Option<Arc<wow_world_core::battle_pet_account::BattlePetAccountRegistryLikeCpp>>,
    pub server_expansion: u8,
    pub area_table_store: Option<Arc<wow_data::AreaTableStore>>,
    pub quest_store: Option<Arc<wow_data::quest::QuestStore>>,
    pub item_store: Option<Arc<wow_data::ItemStore>>,
    pub item_stats_store: Option<Arc<wow_data::ItemStatsStore>>,
    pub taxi_network_catalog: Option<Arc<wow_data::TaxiNetworkCatalogLikeCpp>>,
    pub spell_x_spell_visual_store: Option<Arc<wow_data::SpellXSpellVisualStore>>,
    pub difficulty_store: Option<Arc<wow_data::DifficultyStore>>,
    pub spell_duration_store: Option<Arc<wow_data::SpellDurationStore>>,
    pub map_store: Option<Arc<wow_data::MapStore>>,
    pub event_scripts: Option<Arc<wow_data::EventScriptStoreLikeCpp>>,
    pub spell_scripts: Option<Arc<wow_data::SpellScriptStoreLikeCpp>>,
    pub event_trigger_hook: Option<EventTriggerScriptHookLikeCpp>,
    pub spawn_group_hook: Option<SmartSpawnGroupHookLikeCpp>,
    pub compat_go_pool_update_hook: Option<CompatGameObjectPoolUpdateHookLikeCpp>,
    pub game_event_control_hook: Option<SmartGameEventControlHookLikeCpp>,
    pub post_lifecycle_hook: Option<PostLifecycleTalksHookLikeCpp>,
    pub listen_range_say: f32,
    pub listen_range_yell: f32,
    pub listen_range_textemote: f32,
    pub virtual_realm: u32,
}

impl Default for CreatureTextCatalogsLikeCpp {
    fn default() -> Self {
        Self {
            texts: Arc::new(CreatureTextStoreLikeCpp::default()),
            smart_talks: Arc::new(SmartTalkCatalogLikeCpp::default()),
            smart_scripts: Arc::new(wow_ai::SmartScriptStore::default()),
            smart_runtime_state: Arc::new(std::sync::Mutex::new(
                crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp::default(),
            )),
            broadcast_texts: None,
            broadcast_text_locales: None,
            spell_store: None,
            equipment_store: None,
            criteria_tree_catalog: None,
            phase_store: None,
            phase_group_store: None,
            waypoint_paths: None,
            summon_templates: None,
            summon_groups: None,
            scene_templates: None,
            scene_script_packages: None,
            conversations: None,
            condition_store: None,
            player_condition_store: None,
            faction_store: None,
            battle_pet_account_registry: None,
            server_expansion: 2,
            area_table_store: None,
            quest_store: None,
            item_store: None,
            item_stats_store: None,
            taxi_network_catalog: None,
            spell_x_spell_visual_store: None,
            difficulty_store: None,
            spell_duration_store: None,
            map_store: None,
            event_scripts: None,
            spell_scripts: None,
            event_trigger_hook: None,
            spawn_group_hook: None,
            compat_go_pool_update_hook: None,
            game_event_control_hook: None,
            post_lifecycle_hook: None,
            listen_range_say: DEFAULT_LISTEN_RANGE_SAY_LIKE_CPP,
            listen_range_yell: DEFAULT_LISTEN_RANGE_YELL_LIKE_CPP,
            listen_range_textemote: DEFAULT_LISTEN_RANGE_TEXTEMOTE_LIKE_CPP,
            virtual_realm: 0,
        }
    }
}

impl CreatureTextCatalogsLikeCpp {
    /// Resolve a creature's display name for `SMSG_CHAT` `SenderName`
    /// (`Creature::GetNameForLocaleIdx`), preferring explicit overrides,
    /// then `creature_template.name` from `summon_templates.template_store`,
    /// and falling back to `"Creature {entry}"` only when no template is loaded.
    #[must_use]
    pub fn resolve_creature_name_like_cpp(
        &self,
        entry: u32,
        creature_names: Option<&HashMap<u32, String>>,
    ) -> String {
        if let Some(name) = creature_names
            .and_then(|names| names.get(&entry))
            .filter(|name| !name.is_empty())
        {
            return name.clone();
        }
        if let Some(name) = self
            .summon_templates
            .as_ref()
            .and_then(|summon| summon.template_store.get(entry))
            .map(|tpl| tpl.name.as_str())
            .filter(|name| !name.is_empty())
        {
            return name.to_string();
        }
        format!("Creature {entry}")
    }

    #[must_use]
    pub fn from_loaded_parts_like_cpp(
        texts: Arc<CreatureTextStoreLikeCpp>,
        smart_talks: Arc<SmartTalkCatalogLikeCpp>,
        broadcast_texts: Option<Arc<BroadcastTextStore>>,
        listen_range_say: f32,
        listen_range_yell: f32,
        listen_range_textemote: f32,
        virtual_realm: u32,
    ) -> Self {
        Self {
            texts,
            smart_talks,
            smart_scripts: Arc::new(wow_ai::SmartScriptStore::default()),
            smart_runtime_state: Arc::new(std::sync::Mutex::new(
                crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp::default(),
            )),
            broadcast_texts,
            broadcast_text_locales: None,
            spell_store: None,
            equipment_store: None,
            criteria_tree_catalog: None,
            phase_store: None,
            phase_group_store: None,
            waypoint_paths: None,
            summon_templates: None,
            summon_groups: None,
            scene_templates: None,
            scene_script_packages: None,
            conversations: None,
            condition_store: None,
            player_condition_store: None,
            faction_store: None,
            battle_pet_account_registry: None,
            server_expansion: 2,
            area_table_store: None,
            quest_store: None,
            item_store: None,
            item_stats_store: None,
            taxi_network_catalog: None,
            spell_x_spell_visual_store: None,
            difficulty_store: None,
            spell_duration_store: None,
            map_store: None,
            event_scripts: None,
            spell_scripts: None,
            event_trigger_hook: None,
            spawn_group_hook: None,
            compat_go_pool_update_hook: None,
            game_event_control_hook: None,
            post_lifecycle_hook: None,
            listen_range_say,
            listen_range_yell,
            listen_range_textemote,
            virtual_realm,
        }
    }

    #[must_use]
    pub fn with_smart_scripts_like_cpp(
        mut self,
        smart_scripts: Arc<wow_ai::SmartScriptStore>,
    ) -> Self {
        self.smart_scripts = smart_scripts;
        self
    }

    #[must_use]
    pub fn with_texts_like_cpp(mut self, texts: Arc<CreatureTextStoreLikeCpp>) -> Self {
        self.texts = texts;
        self
    }

    #[must_use]
    pub fn with_spell_store_like_cpp(mut self, spell_store: Arc<wow_data::SpellStore>) -> Self {
        self.spell_store = Some(spell_store);
        self
    }

    #[must_use]
    pub fn with_equipment_store_like_cpp(
        mut self,
        equipment_store: Arc<wow_data::CreatureEquipmentStoreLikeCpp>,
    ) -> Self {
        self.equipment_store = Some(equipment_store);
        self
    }

    #[must_use]
    pub fn with_criteria_tree_catalog_like_cpp(
        mut self,
        catalog: Option<Arc<wow_world_core::session::CriteriaTreeCatalogLikeCpp>>,
    ) -> Self {
        self.criteria_tree_catalog = catalog;
        self
    }

    #[must_use]
    pub fn with_phase_stores_like_cpp(
        mut self,
        phase_store: Arc<wow_data::PhaseStore>,
        phase_group_store: Arc<wow_data::PhaseGroupStore>,
    ) -> Self {
        self.phase_store = Some(phase_store);
        self.phase_group_store = Some(phase_group_store);
        self
    }

    #[must_use]
    pub fn with_waypoint_paths_like_cpp(
        mut self,
        waypoint_paths: Arc<std::collections::BTreeMap<u32, wow_movement::WaypointPath>>,
    ) -> Self {
        self.waypoint_paths = Some(waypoint_paths);
        self
    }

    #[must_use]
    pub fn with_summon_template_catalogs_like_cpp(
        mut self,
        template_store: Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
        difficulty_store: Arc<wow_data::CreatureDifficultyStoreLikeCpp>,
        base_stats_store: Arc<wow_data::CreatureBaseStatsStoreLikeCpp>,
        health_rates: wow_data::CreatureClassificationHealthRatesLikeCpp,
        model_info_store: Arc<wow_data::CreatureModelInfoStoreLikeCpp>,
    ) -> Self {
        self.summon_templates = Some(CreatureSummonTemplateCatalogsLikeCpp {
            template_store,
            difficulty_store,
            base_stats_store,
            health_rates,
            model_info_store,
            equipment_store: None,
            addon_store: None,
            chr_classes_store: None,
            power_type_store: None,
        });
        self
    }

    #[must_use]
    pub fn with_summon_extras_like_cpp(
        mut self,
        equipment_store: Arc<wow_data::CreatureEquipmentStoreLikeCpp>,
        addon_store: Arc<wow_data::CreatureAddonStoreLikeCpp>,
        chr_classes_store: Arc<wow_data::character_progression::ChrClassesStore>,
        power_type_store: Arc<wow_data::character_progression::PowerTypeStore>,
    ) -> Self {
        if let Some(ref mut summon) = self.summon_templates {
            summon.equipment_store = Some(equipment_store);
            summon.addon_store = Some(addon_store);
            summon.chr_classes_store = Some(chr_classes_store);
            summon.power_type_store = Some(power_type_store);
        }
        self
    }

    #[must_use]
    pub fn with_post_lifecycle_hook_like_cpp(
        mut self,
        hook: PostLifecycleTalksHookLikeCpp,
    ) -> Self {
        self.post_lifecycle_hook = Some(hook);
        self
    }

    #[must_use]
    pub fn with_summon_groups_like_cpp(
        mut self,
        summon_groups: Arc<wow_data::CreatureSummonGroupStoreLikeCpp>,
    ) -> Self {
        self.summon_groups = Some(summon_groups);
        self
    }

    #[must_use]
    pub fn with_scene_stores_like_cpp(
        mut self,
        scene_templates: Arc<wow_data::SceneTemplateStoreLikeCpp>,
        scene_script_packages: Arc<wow_data::Db2IdStore>,
    ) -> Self {
        self.scene_templates = Some(scene_templates);
        self.scene_script_packages = Some(scene_script_packages);
        self
    }

    #[must_use]
    pub fn with_conversations_like_cpp(
        mut self,
        conversations: Arc<wow_data::ConversationDataStoreLikeCpp>,
    ) -> Self {
        self.conversations = Some(conversations);
        self
    }

    #[must_use]
    pub fn with_condition_store_like_cpp(
        mut self,
        condition_store: Arc<wow_data::ConditionEntriesByTypeStore>,
    ) -> Self {
        self.condition_store = Some(condition_store);
        self
    }

    #[must_use]
    pub fn with_conversation_condition_catalogs_like_cpp(
        mut self,
        player_condition_store: Arc<wow_data::PlayerConditionStore>,
        faction_store: Arc<wow_data::progression_rewards::FactionStore>,
        battle_pet_account_registry: Option<
            Arc<wow_world_core::battle_pet_account::BattlePetAccountRegistryLikeCpp>,
        >,
        server_expansion: u8,
    ) -> Self {
        self.player_condition_store = Some(player_condition_store);
        self.faction_store = Some(faction_store);
        self.battle_pet_account_registry = battle_pet_account_registry;
        self.server_expansion = server_expansion;
        self
    }

    #[must_use]
    pub fn with_area_table_store_like_cpp(
        mut self,
        area_table_store: Arc<wow_data::AreaTableStore>,
    ) -> Self {
        self.area_table_store = Some(area_table_store);
        self
    }

    #[must_use]
    pub fn with_quest_store_like_cpp(
        mut self,
        quest_store: Arc<wow_data::quest::QuestStore>,
    ) -> Self {
        self.quest_store = Some(quest_store);
        self
    }

    #[must_use]
    pub fn with_item_stores_like_cpp(
        mut self,
        item_store: Arc<wow_data::ItemStore>,
        item_stats_store: Arc<wow_data::ItemStatsStore>,
    ) -> Self {
        self.item_store = Some(item_store);
        self.item_stats_store = Some(item_stats_store);
        self
    }

    #[must_use]
    pub fn with_taxi_network_catalog_like_cpp(
        mut self,
        taxi_network_catalog: Arc<wow_data::TaxiNetworkCatalogLikeCpp>,
    ) -> Self {
        self.taxi_network_catalog = Some(taxi_network_catalog);
        self
    }

    #[must_use]
    pub fn with_spell_visual_stores_like_cpp(
        mut self,
        spell_x_spell_visual_store: Arc<wow_data::SpellXSpellVisualStore>,
        difficulty_store: Arc<wow_data::DifficultyStore>,
    ) -> Self {
        self.spell_x_spell_visual_store = Some(spell_x_spell_visual_store);
        self.difficulty_store = Some(difficulty_store);
        self
    }

    #[must_use]
    pub fn with_broadcast_text_locales_like_cpp(
        mut self,
        broadcast_text_locales: Arc<wow_data::BroadcastTextLocaleStoreLikeCpp>,
    ) -> Self {
        self.broadcast_text_locales = Some(broadcast_text_locales);
        self
    }

    #[must_use]
    pub fn with_spawn_group_hook_like_cpp(mut self, hook: SmartSpawnGroupHookLikeCpp) -> Self {
        self.spawn_group_hook = Some(hook);
        self
    }

    #[must_use]
    pub fn with_game_event_control_hook_like_cpp(
        mut self,
        hook: SmartGameEventControlHookLikeCpp,
    ) -> Self {
        self.game_event_control_hook = Some(hook);
        self
    }

    #[must_use]
    pub fn with_compat_go_pool_update_hook_like_cpp(
        mut self,
        hook: CompatGameObjectPoolUpdateHookLikeCpp,
    ) -> Self {
        self.compat_go_pool_update_hook = Some(hook);
        self
    }

    #[must_use]
    pub fn with_spell_duration_store_like_cpp(
        mut self,
        spell_duration_store: Arc<wow_data::SpellDurationStore>,
    ) -> Self {
        self.spell_duration_store = Some(spell_duration_store);
        self
    }

    #[must_use]
    pub fn with_map_store_like_cpp(mut self, map_store: Arc<wow_data::MapStore>) -> Self {
        self.map_store = Some(map_store);
        self
    }

    #[must_use]
    pub fn with_event_scripts_like_cpp(
        mut self,
        event_scripts: Arc<wow_data::EventScriptStoreLikeCpp>,
    ) -> Self {
        self.event_scripts = Some(event_scripts);
        self
    }

    #[must_use]
    pub fn with_spell_scripts_like_cpp(
        mut self,
        spell_scripts: Arc<wow_data::SpellScriptStoreLikeCpp>,
    ) -> Self {
        self.spell_scripts = Some(spell_scripts);
        self
    }

    #[must_use]
    pub fn with_event_trigger_hook_like_cpp(mut self, hook: EventTriggerScriptHookLikeCpp) -> Self {
        self.event_trigger_hook = Some(hook);
        self
    }
}
