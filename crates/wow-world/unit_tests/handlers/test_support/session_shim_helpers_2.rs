// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::collections::HashSet;
use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_data::reputation::ReputationRankLikeCpp;
use wow_data::{
    EmotesStore, EmotesTextStore, GameObjectTemplateLifecycleStoreLikeCpp, ItemClassStore,
    ItemDisenchantLootStore, ItemPriceBaseStore, PlayerCreateInfoCustomSpellStoreLikeCpp,
    PlayerStatsStore, ServersideSpellStoreLikeCpp, SpellEnchantProcEntryLikeCpp,
    SpellEnchantProcStoreLikeCpp, SpellTotemModelStoreLikeCpp, SummonPropertiesEntry,
};
use wow_entities::{
    ApplyEnchantmentTemplateRef, AuraSubsystem, LootState, PlayerCinematicStateLikeCpp,
    PlayerCollectionStateLikeCpp, PlayerDamageControlStateLikeCpp, PlayerEnchantTimeUpdate,
    PlayerMailRecord, PlayerValuesUpdate, RepresentedAuraEffectLikeCpp, SpellHistory,
};
use wow_map::map::GameObjectSetLootStateOutcomeLikeCpp;
use wow_packet::packets::update::{TraitConfigCreateData, UpdateObject};
use wow_persistence::BattlePetPurchasePersistencePortLikeCpp;
use wow_world_core::session::movement_protocol::MovementAckEventLikeCpp;
use wow_world_core::session::{
    RepresentedFactionReactionInputLikeCpp, RepresentedGameObjectAccessLikeCpp,
};
use wow_world_core::session_policy::ChatLevelRequirementsLikeCpp;
use wow_world_entities::RepresentedCreatureKillEventLikeCpp;
use wow_world_lifecycle::CharacterPetDeclinedNamesRowLikeCpp;
use wow_world_social::{
    PlayerAwayModeLikeCpp, RepresentedDuelAcceptedLikeCpp, RepresentedDuelCancelledLikeCpp,
    TradeHandlerCxLikeCpp,
};

use crate::session::WorldSession;

const SUMMON_PROPERTIES_ONLY_VISIBLE_TO_SUMMONER_LIKE_CPP: u32 = 0x0000_0010;
const SUMMON_PROPERTIES_ONLY_VISIBLE_TO_SUMMONER_GROUP_LIKE_CPP: u32 = 0x0001_0000;

pub(crate) fn canonical_go_access(
    session: &WorldSession,
    guid: ObjectGuid,
) -> Option<RepresentedGameObjectAccessLikeCpp> {
    session.core.canonical_gameobject_access_like_cpp(guid)
}

pub(crate) fn apply_go_cooldown(
    session: &mut WorldSession,
    gameobject_guid: ObjectGuid,
    cooldown_secs: u32,
) -> bool {
    session
        .world_entities
        .apply_represented_gameobject_cooldown_like_cpp(gameobject_guid, cooldown_secs)
}

pub(crate) fn record_go_faction_template(
    session: &mut WorldSession,
    guid: ObjectGuid,
    faction_template: u32,
) {
    session
        .world_entities
        .record_represented_gameobject_faction_template_like_cpp(guid, faction_template)
}

pub(crate) fn go_template_lifecycle_store(
    session: &WorldSession,
) -> Option<&Arc<GameObjectTemplateLifecycleStoreLikeCpp>> {
    session.catalogs.gameobject_template_lifecycle_store()
}

pub(crate) fn duel_accepts(session: &WorldSession) -> &[RepresentedDuelAcceptedLikeCpp] {
    session.social.represented_duel_accepts_like_cpp()
}

pub(crate) fn duel_cancels(session: &WorldSession) -> &[RepresentedDuelCancelledLikeCpp] {
    session.social.represented_duel_cancels_like_cpp()
}

pub(crate) fn resolved_duel_arbiter_guid(session: &WorldSession) -> Option<Option<ObjectGuid>> {
    let (state, hub) = crate::session::split_social_ref(session);
    wow_world_social::resolved_represented_duel_arbiter_guid_like_cpp(hub, state)
}

pub(crate) fn replace_owned_mails(session: &WorldSession, mails: Vec<PlayerMailRecord>) -> bool {
    crate::session::hub_ref(session).replace_owned_player_mails_like_cpp(mails)
}

pub(crate) fn replace_completed_achievements(
    session: &mut WorldSession,
    achievement_ids: impl IntoIterator<Item = u32>,
) -> bool {
    crate::session::hub_mut(session).replace_completed_achievement_ids_like_cpp(achievement_ids)
}

pub(crate) fn completed_achievements_snapshot(session: &WorldSession) -> Option<HashSet<u32>> {
    crate::session::hub_ref(session).completed_achievement_ids_snapshot_like_cpp()
}

pub(crate) fn has_aura_effect_misc(
    session: &WorldSession,
    effect: RepresentedAuraEffectLikeCpp,
    misc_value: i32,
) -> bool {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.has_represented_aura_effect_with_misc_value_like_cpp(hub, effect, misc_value)
}

pub(crate) fn total_aura_modifier(
    session: &WorldSession,
    effect: RepresentedAuraEffectLikeCpp,
) -> i32 {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.total_represented_aura_modifier_like_cpp(hub, effect)
}

pub(crate) fn total_aura_multiplier(
    session: &WorldSession,
    effect: RepresentedAuraEffectLikeCpp,
) -> f32 {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.total_represented_aura_multiplier_like_cpp(hub, effect)
}

pub(crate) fn set_item_price_base_store(
    session: &mut WorldSession,
    store: Arc<ItemPriceBaseStore>,
) {
    session.catalogs.set_item_price_base_store(store)
}

pub(crate) fn set_item_class_store(session: &mut WorldSession, store: Arc<ItemClassStore>) {
    session.catalogs.set_item_class_store(store)
}

pub(crate) fn cache_item_addon_quest_log_id(
    session: &mut WorldSession,
    item_id: u32,
    quest_log_item_id: u32,
) {
    session
        .catalogs
        .cache_item_template_addon_quest_log_item_id_like_cpp(item_id, quest_log_item_id)
}

pub(crate) fn set_player_create_custom_spell_store(
    session: &mut WorldSession,
    store: Arc<PlayerCreateInfoCustomSpellStoreLikeCpp>,
) {
    session
        .catalogs
        .set_player_create_custom_spell_store_like_cpp(store)
}

pub(crate) fn set_spell_totem_model_store(
    session: &mut WorldSession,
    store: Arc<SpellTotemModelStoreLikeCpp>,
) {
    session.catalogs.set_spell_totem_model_store(store)
}

pub(crate) fn set_serverside_spell_store(
    session: &mut WorldSession,
    store: Arc<ServersideSpellStoreLikeCpp>,
) {
    session.catalogs.set_serverside_spell_store(store)
}

pub(crate) fn collection_state_snapshot(
    session: &WorldSession,
) -> Option<PlayerCollectionStateLikeCpp> {
    crate::session::hub_ref(session).player_collection_state_snapshot_like_cpp()
}

pub(crate) fn add_toy_dyn_field(
    session: &mut WorldSession,
    item_id: u32,
) -> Option<PlayerValuesUpdate> {
    crate::session::hub_mut(session).add_player_toy_dynamic_field_like_cpp(item_id)
}

pub(crate) fn add_heirloom_dyn_fields(
    session: &mut WorldSession,
    item_id: u32,
    flags: u32,
) -> Option<PlayerValuesUpdate> {
    crate::session::hub_mut(session).add_player_heirloom_dynamic_fields_like_cpp(item_id, flags)
}

pub(crate) fn spell_history_snapshot(session: &WorldSession) -> Option<SpellHistory> {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.player_spell_history_snapshot_like_cpp(hub)
}

pub(crate) fn mutate_spell_history<R>(
    session: &mut WorldSession,
    f: impl FnOnce(&mut SpellHistory) -> R,
) -> Option<R> {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.mutate_player_spell_history_like_cpp(&mut hub, f)
}

pub(crate) fn creature_kill_events(
    session: &WorldSession,
) -> &[RepresentedCreatureKillEventLikeCpp] {
    session
        .world_entities
        .represented_creature_kill_events_like_cpp()
}

pub(crate) fn release_canonical_fishing_hole(
    session: &mut WorldSession,
    guid: ObjectGuid,
    max_opens: Option<u32>,
) -> Option<(u32, LootState, GameObjectSetLootStateOutcomeLikeCpp)> {
    let (state, mut hub) = crate::session::split_world_entities_mut(session);
    state.release_canonical_fishing_hole_like_cpp(&mut hub, guid, max_opens)
}

pub(crate) fn summon_private_object_owner(
    session: &WorldSession,
    caster_guid: ObjectGuid,
    caster_private_object_owner: ObjectGuid,
    properties: &SummonPropertiesEntry,
) -> ObjectGuid {
    let flags = u32::try_from(properties.flags[0]).unwrap_or(0);
    let only_visible_to_summoner = flags & SUMMON_PROPERTIES_ONLY_VISIBLE_TO_SUMMONER_LIKE_CPP != 0;
    let only_visible_to_summoner_group =
        flags & SUMMON_PROPERTIES_ONLY_VISIBLE_TO_SUMMONER_GROUP_LIKE_CPP != 0;
    if !only_visible_to_summoner && !only_visible_to_summoner_group {
        return ObjectGuid::EMPTY;
    }

    if !caster_private_object_owner.is_empty() {
        return caster_private_object_owner;
    }

    if only_visible_to_summoner_group && caster_guid.is_player() {
        if let Some(group_guid) =
            wow_world_instances::group_membership::resolved_group_guid_like_cpp(session)
        {
            return ObjectGuid::create_group(group_guid);
        }
    }

    caster_guid
}

pub(crate) fn set_critter_guid(session: &mut WorldSession, guid: Option<ObjectGuid>) {
    crate::session::hub_mut(session).set_represented_critter_guid_like_cpp(guid)
}

pub(crate) fn rep_critter_guid(session: &WorldSession) -> Option<ObjectGuid> {
    crate::session::hub_ref(session).represented_critter_guid_like_cpp()
}

pub(crate) fn dismissed_critter_guids(session: &WorldSession) -> &[ObjectGuid] {
    session
        .fixtures
        .pets
        .represented_dismissed_critter_guids_like_cpp()
}

pub(crate) fn set_normal_damage_immune(session: &mut WorldSession, immune: bool) {
    crate::session::hub_mut(session).set_player_normal_damage_immune_like_cpp(immune)
}

pub(crate) fn set_env_damage_immune(session: &mut WorldSession, immune: bool) {
    crate::session::hub_mut(session).set_player_environmental_damage_immune_like_cpp(immune)
}

pub(crate) fn resolved_damage_control(
    session: &WorldSession,
) -> Option<PlayerDamageControlStateLikeCpp> {
    crate::session::hub_ref(session).resolved_player_damage_control_like_cpp()
}

pub(crate) fn set_health_after_damage(session: &mut WorldSession, health_after: u64) {
    let Some((_, max_health, _)) =
        crate::session::hub_ref(session).resolved_player_vitals_like_cpp()
    else {
        return;
    };
    let _ = crate::session::hub_mut(session).sync_canonical_player_health_like_cpp(
        health_after.min(u64::from(max_health)) as u32,
        max_health,
    );
    session.sync_player_registry_state_like_cpp();
}

pub(crate) fn faction_reaction_to(
    session: &WorldSession,
    input: RepresentedFactionReactionInputLikeCpp,
) -> ReputationRankLikeCpp {
    crate::session::hub_ref(session).represented_faction_reaction_to_like_cpp(input)
}

pub(crate) fn resolved_watched_faction_idx(session: &WorldSession) -> Option<i32> {
    crate::session::hub_ref(session).resolved_watched_faction_index_like_cpp()
}

pub(crate) fn load_pet_declined_names(
    session: &mut WorldSession,
    pet_number: u32,
    row: Option<CharacterPetDeclinedNamesRowLikeCpp>,
) -> bool {
    wow_world_lifecycle::load_represented_pet_declined_names_like_cpp(session, pet_number, row)
}

pub(crate) fn set_bp_purchase_port(
    session: &mut WorldSession,
    store: Arc<dyn BattlePetPurchasePersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_battle_pet_purchase_persistence_port_like_cpp(store);
}

pub(crate) fn set_declined_names_used(session: &mut WorldSession, used: bool) {
    session.config.set_declined_names_used_like_cpp(used)
}

pub(crate) fn set_start_all_explored(session: &mut WorldSession, enabled: bool) {
    session.catalogs.set_start_all_explored_like_cpp(enabled)
}

pub(crate) fn start_all_explored(session: &WorldSession) -> bool {
    session.catalogs.start_all_explored_like_cpp()
}

pub(crate) fn set_is_outdoors(session: &mut WorldSession, is_outdoors: bool) {
    crate::session::hub_mut(session).set_represented_is_outdoors_like_cpp(is_outdoors)
}

pub(crate) fn total_stat_multipliers(session: &WorldSession) -> [f32; 5] {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_total_stat_multipliers_like_cpp(hub)
}

pub(crate) fn total_stat_buff_multipliers(session: &WorldSession) -> [f32; 5] {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.represented_total_stat_buff_multipliers_like_cpp(hub)
}

pub(crate) fn player_stats_store(session: &WorldSession) -> Option<&Arc<PlayerStatsStore>> {
    session.catalogs.player_stats()
}

pub(crate) fn item_disenchant_loot(
    session: &WorldSession,
    item_id: u32,
    quality: u32,
    item_level: u32,
    can_disenchant_bonus: bool,
) -> Option<(u32, u16)> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.item_disenchant_loot_like_cpp(hub, item_id, quality, item_level, can_disenchant_bonus)
}

pub(crate) fn set_item_disenchant_loot_store(
    session: &mut WorldSession,
    store: Arc<ItemDisenchantLootStore>,
) {
    session.catalogs.set_item_disenchant_loot_store(store)
}

pub(crate) fn set_spell_enchant_proc_store(
    session: &mut WorldSession,
    store: Arc<SpellEnchantProcStoreLikeCpp>,
) {
    session.catalogs.set_spell_enchant_proc_store(store)
}

pub(crate) fn spell_enchant_proc_event(
    session: &WorldSession,
    enchantment_id: u32,
) -> Option<&SpellEnchantProcEntryLikeCpp> {
    session
        .catalogs
        .spell_enchant_proc_event_like_cpp(enchantment_id)
}

pub(crate) fn send_enchant_time_update_plan(
    session: &WorldSession,
    owner_guid: ObjectGuid,
    update: &PlayerEnchantTimeUpdate,
) {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.send_item_enchant_time_update_plan(hub, owner_guid, update)
}

pub(crate) fn is_arena_allowed_enchant(session: &WorldSession, enchantment_id: u32) -> bool {
    session
        .catalogs
        .is_arena_allowed_enchantment(enchantment_id)
}

pub(crate) fn apply_enchant_template_ref(
    session: &WorldSession,
    enchantment_id: i32,
    required_skill_value: u16,
    condition_fits: bool,
) -> Option<ApplyEnchantmentTemplateRef> {
    session.catalogs.apply_enchantment_template_ref(
        enchantment_id,
        required_skill_value,
        condition_fits,
    )
}

pub(crate) fn check_instance_count_at(
    session: &mut WorldSession,
    instance_id: u32,
    now_secs: u64,
) -> bool {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.check_instance_count_at_like_cpp(&mut hub, instance_id, now_secs)
}

pub(crate) fn rep_recent_instance_id(session: &WorldSession, map_id: u32) -> u32 {
    let (state, hub) = crate::session::split_instances_ref(session);
    state.represented_player_recent_instance_id_like_cpp(hub, map_id)
}

pub(crate) fn forget_recent_instance(session: &mut WorldSession, map_id: u32) -> bool {
    let (state, mut hub) = crate::session::split_instances_mut(session);
    state.forget_represented_player_recent_instance_like_cpp(&mut hub, map_id)
}

pub(crate) fn owned_trait_configs_for_create(
    session: &WorldSession,
) -> Option<Vec<TraitConfigCreateData>> {
    crate::session::hub_ref(session).owned_trait_configs_for_create_like_cpp()
}

pub(crate) fn retain_loaded_trait_configs(
    session: &mut WorldSession,
    configs: &[TraitConfigCreateData],
) -> bool {
    crate::session::hub_mut(session).retain_loaded_trait_configs_like_cpp(configs)
}

pub(crate) fn trade_cancel_statuses(session: &WorldSession) -> &[u8] {
    session.social.represented_trade_cancel_statuses_like_cpp()
}

pub(crate) fn set_active_trade_partner(
    session: &mut WorldSession,
    partner_guid: Option<ObjectGuid>,
) -> bool {
    let (social, inventory, spell_state, hub) = crate::session::split_trade_mut(session);
    TradeHandlerCxLikeCpp::new(hub, social, inventory, spell_state)
        .set_represented_active_trade_partner_like_cpp(partner_guid)
}

pub(crate) fn set_emotes_store(session: &mut WorldSession, store: Arc<EmotesStore>) {
    session.catalogs.set_emotes_store_like_cpp(store)
}

pub(crate) fn set_emotes_text_store(session: &mut WorldSession, store: Arc<EmotesTextStore>) {
    session.catalogs.set_emotes_text_store_like_cpp(store)
}

pub(crate) fn set_chat_level_reqs(
    session: &mut WorldSession,
    requirements: ChatLevelRequirementsLikeCpp,
) {
    session
        .config
        .set_chat_level_requirements_like_cpp(requirements)
}

pub(crate) fn player_emote_state(session: &WorldSession) -> u32 {
    let (state, hub) = crate::session::split_social_ref(session);
    state.player_emote_state_like_cpp(hub)
}

pub(crate) fn set_player_emote_state(
    session: &mut WorldSession,
    emote_state: u32,
) -> Option<UpdateObject> {
    crate::session::hub_mut(session).set_player_emote_state_like_cpp(emote_state)
}

pub(crate) fn apply_chat_away_mode(
    session: &mut WorldSession,
    mode: PlayerAwayModeLikeCpp,
    text: String,
) -> bool {
    let (state, mut hub) = crate::session::split_social_mut(session);
    state.apply_chat_away_mode_like_cpp(&mut hub, mode, text)
}

pub(crate) fn rep_cinematic(session: &WorldSession) -> Option<u32> {
    crate::session::hub_ref(session).represented_cinematic_like_cpp()
}

pub(crate) fn rep_cinematic_camera_idx(session: &WorldSession) -> i32 {
    crate::session::hub_ref(session).represented_cinematic_camera_index_like_cpp()
}

pub(crate) fn rep_cinematic_next_events(session: &WorldSession) -> &[u16] {
    session
        .fixtures
        .presentation
        .represented_cinematic_next_camera_events_like_cpp()
}

pub(crate) fn rep_movie(session: &WorldSession) -> Option<u32> {
    crate::session::hub_ref(session).represented_movie_like_cpp()
}

pub(crate) fn cinematic_state_snapshot(
    session: &WorldSession,
) -> Option<PlayerCinematicStateLikeCpp> {
    crate::session::hub_ref(session).player_cinematic_state_snapshot_like_cpp()
}

pub(crate) fn movement_ack_events(session: &WorldSession) -> &[MovementAckEventLikeCpp] {
    session.fixtures.movement.movement_ack_events_like_cpp()
}

pub(crate) fn aura_authority_complete(session: &WorldSession) -> bool {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.player_aura_authority_complete_like_cpp(hub)
}

pub(crate) fn resolved_aura_authority_complete(session: &WorldSession) -> Option<bool> {
    let (state, hub) = crate::session::split_spell_state_ref(session);
    state.resolved_player_aura_authority_complete_like_cpp(hub)
}

pub(crate) fn aura_subsystem_snapshot(session: &WorldSession) -> Option<AuraSubsystem> {
    crate::session::hub_ref(session).player_aura_subsystem_snapshot_like_cpp()
}
