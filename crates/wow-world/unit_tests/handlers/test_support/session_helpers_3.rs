// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::sync::Arc;

pub(crate) async fn binder_activate(
    session: &mut crate::session::WorldSession,
    hello: wow_packet::packets::gossip::Hello,
) {
    let generators = session.id_generators_for_test_like_cpp();
    let creature_spawn_catalogs = session.creature_spawn_catalogs_for_test_like_cpp();
    wow_world_character::handle_binder_activate_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        &creature_spawn_catalogs,
        hello,
    )
    .await;
}

pub(crate) async fn gossip_hello(
    session: &mut crate::session::WorldSession,
    hello: wow_packet::packets::gossip::Hello,
) {
    wow_world_character::handle_gossip_hello(session, hello).await
}

pub(crate) async fn gossip_select(
    session: &mut crate::session::WorldSession,
    gossip_unit: wow_core::ObjectGuid,
    gossip_id: i32,
    gossip_option_id: i32,
) {
    gossip_select_opt(
        session,
        wow_packet::packets::gossip::GossipSelectOption {
            gossip_unit,
            gossip_id,
            gossip_option_id,
            promotion_code: String::new(),
        },
    )
    .await
}

pub(crate) async fn gossip_select_opt(
    session: &mut crate::session::WorldSession,
    select: wow_packet::packets::gossip::GossipSelectOption,
) {
    wow_world_character::handle_gossip_select_option(session, select).await
}

pub(crate) fn skill_rewarded_spells_login(
    session: &crate::session::WorldSession,
    skill_id: u16,
    skill_value: u16,
    race: u8,
    class: u8,
    level: u8,
) -> wow_data::SkillRewardedSpellChangesLikeCpp {
    wow_world_character::skill_rewarded_spell_changes_for_login_like_cpp(
        session,
        skill_id,
        skill_value,
        race,
        class,
        level,
    )
}

pub(crate) async fn load_spell_history_pkts(
    session: &mut crate::session::WorldSession,
    guid: wow_core::ObjectGuid,
) -> (
    Vec<wow_packet::packets::misc::SpellHistoryEntry>,
    Vec<wow_packet::packets::misc::SpellChargeEntry>,
) {
    wow_world_character::load_character_spell_history_packets_like_cpp(session, guid).await
}

pub(crate) async fn load_active_trait_configs(
    session: &mut crate::session::WorldSession,
    node_entries: &wow_data::trait_tree::TraitNodeEntryStore,
    guid: wow_core::ObjectGuid,
) -> Vec<wow_packet::packets::update::TraitConfigCreateData> {
    wow_world_character::load_active_player_trait_configs_like_cpp(session, node_entries, guid)
        .await
}

pub(crate) fn mark_spell_cooldowns_loaded(session: &mut crate::session::WorldSession) {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.mark_represented_character_spell_cooldowns_loaded_like_cpp(&mut hub)
}

pub(crate) fn record_loaded_spell_cd(
    session: &mut crate::session::WorldSession,
    spell_id: u32,
    item_id: u32,
    cooldown_end_unix_secs: i64,
    category_id: u32,
    category_end_unix_secs: i64,
) {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.record_loaded_character_spell_cooldown_like_cpp(
        &mut hub,
        spell_id,
        item_id,
        cooldown_end_unix_secs,
        category_id,
        category_end_unix_secs,
    )
}

pub(crate) fn mark_spell_charges_loaded(session: &mut crate::session::WorldSession) {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.mark_represented_character_spell_charges_loaded_like_cpp(&mut hub)
}

pub(crate) fn record_loaded_spell_charge(
    session: &mut crate::session::WorldSession,
    category_id: u32,
    recharge_start_unix_secs: i64,
    recharge_end_unix_secs: i64,
) {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    state.record_loaded_character_spell_charge_like_cpp(
        &mut hub,
        category_id,
        recharge_start_unix_secs,
        recharge_end_unix_secs,
    )
}

pub(crate) fn set_interaction_source(
    session: &mut crate::session::WorldSession,
    source_guid: wow_core::ObjectGuid,
) -> bool {
    let (state, hub) = crate::session::split_interaction(session);
    state.set_player_interaction_source_like_cpp(hub, source_guid)
}

pub(crate) fn apply_live_intent(
    session: &mut crate::session::WorldSession,
    intent: wow_world_core::session::RepresentedLiveIntentLikeCpp,
) -> wow_world_core::session::RepresentedLiveIntentApplyOutcomeLikeCpp {
    wow_world_application::apply_represented_live_intent_like_cpp(session, intent)
}

pub(crate) fn interrupt_cast_for_loot(session: &mut crate::session::WorldSession) -> bool {
    wow_world_application::interrupt_non_melee_spell_cast_for_loot_like_cpp(session)
}

pub(crate) fn pending_cast_snapshot(
    session: &crate::session::WorldSession,
) -> Option<Option<crate::session::RepresentedPendingSpellCastRequestLikeCpp>> {
    wow_world_application::pending_spell_cast_snapshot_like_cpp(session)
}

pub(crate) fn remaining_cast_ms(session: &crate::session::WorldSession) -> Option<u32> {
    wow_world_application::remaining_active_spell_cast_ms_like_cpp(session)
}

pub(crate) fn request_spell_cast(
    session: &mut crate::session::WorldSession,
    request: crate::session::RepresentedPendingSpellCastRequestLikeCpp,
) {
    wow_world_application::request_represented_spell_cast_like_cpp(session, request)
}

pub(crate) fn cancel_pending_cast(session: &mut crate::session::WorldSession) -> bool {
    let (state, mut hub) = crate::session::split_spell_state_mut(session);
    wow_world_application::cancel_pending_spell_cast_request_like_cpp(&mut hub, state)
}

pub(crate) fn mount_cap_selection_for_type(
    session: &crate::session::WorldSession,
    mount_type_id: u16,
    riding_skill: u32,
    mount_restriction_flags: Option<u8>,
    is_submerged: bool,
    is_in_water: bool,
) -> Result<wow_data::MountCapabilityEntry, wow_data::MountCapabilityRejectLikeCpp> {
    wow_world_spell::represented_mount_capability_selection_for_type_like_cpp(
        session,
        mount_type_id,
        riding_skill,
        mount_restriction_flags,
        is_submerged,
        is_in_water,
    )
}

pub(crate) fn mount_cap_for_type(
    session: &crate::session::WorldSession,
    mount_type_id: u16,
    riding_skill: u32,
    mount_restriction_flags: Option<u8>,
    is_submerged: bool,
    is_in_water: bool,
) -> Option<wow_data::MountCapabilityEntry> {
    mount_cap_selection_for_type(
        session,
        mount_type_id,
        riding_skill,
        mount_restriction_flags,
        is_submerged,
        is_in_water,
    )
    .ok()
}

pub(crate) fn mount_cap_from_session(
    session: &crate::session::WorldSession,
    mount_type_id: u16,
    mount_restriction_flags: Option<u8>,
) -> Option<wow_data::MountCapabilityEntry> {
    let (is_submerged, is_in_water) =
        crate::session::hub_ref(session).represented_player_mount_liquid_state_like_cpp()?;
    mount_cap_for_type(
        session,
        mount_type_id,
        u32::from(
            crate::session::hub_ref(session)
                .resolved_player_skill_value_like_cpp(crate::session::SKILL_RIDING_LIKE_CPP)?,
        ),
        mount_restriction_flags,
        is_submerged,
        is_in_water,
    )
}

pub(crate) fn with_spell_runtime<R>(
    session: &crate::session::WorldSession,
    query: impl FnOnce(&wow_entities::PlayerSpellRuntimeState) -> R,
) -> Option<R> {
    wow_world_spell::with_player_spell_runtime_like_cpp(session, query)
}

pub(crate) fn resolved_group_guid(session: &crate::session::WorldSession) -> Option<u64> {
    wow_world_instances::group_membership::resolved_group_guid_like_cpp(session)
}

pub(crate) fn bag_has_active_item_loot(
    session: &crate::session::WorldSession,
    bag_guid: wow_core::ObjectGuid,
) -> bool {
    wow_world_loot_ops::represented_bag_contains_active_item_loot_like_cpp(session, bag_guid)
}

pub(crate) fn currency_qty(
    session: &crate::session::WorldSession,
    currency_id: u32,
) -> Option<u32> {
    wow_world_inventory::player_currency_quantity(session, currency_id)
}

pub(crate) fn add_currency_refund(
    session: &mut crate::session::WorldSession,
    currency_id: u32,
    amount: u32,
) -> Result<Option<wow_world_core::session::PlayerCurrencyDelta>, ()> {
    wow_world_inventory::add_currency_item_refund(session, currency_id, amount)
}

pub(crate) fn stage_money_change(
    session: &mut crate::session::WorldSession,
    old_money: u64,
    new_money: u64,
) -> bool {
    wow_world_inventory::stage_player_money_change_like_cpp(session, old_money, new_money)
}

pub(crate) async fn buy_item(
    session: &mut crate::session::WorldSession,
    buy: wow_packet::packets::misc::BuyItem,
) {
    let Some(generator) = session.item_guid_generator_like_cpp_for_bridge() else {
        return;
    };
    wow_world_inventory::handle_buy_item_with_generator_like_cpp(session, generator.as_ref(), buy)
        .await;
}

pub(crate) async fn repair_item(
    session: &mut crate::session::WorldSession,
    repair: wow_packet::packets::misc::RepairItem,
) {
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_inventory::handle_repair_item_with_generator_like_cpp(
        session,
        generators.item.as_ref(),
        repair,
    )
    .await;
}

pub(crate) async fn buy_bank_slot(
    session: &mut crate::session::WorldSession,
    buy: wow_packet::packets::misc::BuyBankSlot,
) {
    let prices = session
        .bank_bag_slot_prices_store_for_test_like_cpp()
        .cloned()
        .unwrap_or_else(|| Arc::new(wow_data::BankBagSlotPricesStore::from_entries([])));
    let generators = session.id_generators_for_test_like_cpp();
    wow_world_inventory::handle_buy_bank_slot_with_prices_and_generator_like_cpp(
        session,
        prices.as_ref(),
        generators.item.as_ref(),
        buy,
    )
    .await;
}

pub(crate) async fn banker_activate(
    session: &mut crate::session::WorldSession,
    hello: wow_packet::packets::gossip::Hello,
) {
    wow_world_inventory::handle_banker_activate(session, hello).await;
}

pub(crate) fn update_vendor_item_count(
    session: &mut crate::session::WorldSession,
    vendor_guid: wow_core::ObjectGuid,
    item_id: u32,
    max_count: u32,
    incr_time: u32,
    buy_count: u32,
    used_count: u32,
) -> u32 {
    wow_world_inventory::update_vendor_item_current_count(
        session,
        vendor_guid,
        item_id,
        max_count,
        incr_time,
        buy_count,
        used_count,
    )
}

pub(crate) fn has_direct_inv_item_count(
    session: &crate::session::WorldSession,
    item_entry: u32,
    count: u32,
) -> bool {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.has_item_count_direct_inventory(hub, item_entry, count)
}

pub(crate) fn plan_destroy_direct_inv(
    session: &crate::session::WorldSession,
    item_entry: u32,
    count: u32,
) -> Option<Vec<wow_world_inventory::ExtendedCostItemTurninChange>> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.plan_destroy_item_count_direct_inventory(hub, item_entry, count)
}

pub(crate) fn set_buyback_slot_meta(
    session: &mut crate::session::WorldSession,
    slot: u8,
    price: u32,
    timestamp: i64,
) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_buyback_slot_metadata_like_cpp(&mut hub, slot, price, timestamp)
}

pub(crate) fn resolved_buyback_price(
    session: &crate::session::WorldSession,
) -> Option<[u32; wow_entities::BUYBACK_SLOT_COUNT]> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.resolved_buyback_price_like_cpp(hub)
}

pub(crate) fn bank_bag_slot_count(session: &crate::session::WorldSession) -> Option<u8> {
    let (state, hub) = crate::session::split_inventory_ref(session);
    state.resolved_player_bank_bag_slot_count_like_cpp(hub)
}

pub(crate) fn set_inv_item_slot(
    session: &mut crate::session::WorldSession,
    item_guid: wow_core::ObjectGuid,
    slot: u8,
) {
    let (state, mut hub) = crate::session::split_inventory_mut(session);
    state.set_inventory_item_object_slot(&mut hub, item_guid, slot)
}

pub(crate) fn send_sell_err(
    session: &crate::session::WorldSession,
    result: wow_constants::SellResult,
    creature_guid: Option<wow_core::ObjectGuid>,
    item_guid: wow_core::ObjectGuid,
) {
    session
        .core
        .send_sell_error(result, creature_guid, item_guid)
}

pub(crate) fn tick_player_regen(
    session: &mut crate::session::WorldSession,
    diff_ms: u32,
    power_types: &wow_data::character_progression::PowerTypeStore,
    regen_game_tables: Option<&wow_data::RegenGameTablesLikeCpp>,
    rates: &wow_world_core::session_policy::PlayerRegenerationRatesLikeCpp,
) {
    wow_world_entities::tick_player_regeneration_like_cpp(
        session,
        diff_ms,
        power_types,
        regen_game_tables,
        rates,
    )
}

pub(crate) fn send_power_update(
    session: &crate::session::WorldSession,
    guid: wow_core::ObjectGuid,
    power: wow_constants::PowerType,
    value: i32,
) {
    wow_world_entities::send_player_power_update_like_cpp(session, guid, power, value)
}

pub(crate) fn apply_creature_melee_cmd(
    session: &mut crate::session::WorldSession,
    command: wow_world_core::session::mailbox::ApplyCreatureMeleeDamageLikeCppCommand,
) {
    wow_world_entities::handle_apply_creature_melee_damage_like_cpp_command_like_cpp(
        session, command,
    )
}

pub(crate) fn loot_money_tracker(
    session: &crate::session::WorldSession,
) -> Arc<crate::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp> {
    Arc::clone(
        session
            .lifecycle
            .durable_loot_money_persistence_tracker_like_cpp(),
    )
}

pub(crate) fn set_pet_mode_with_spell(
    session: &mut crate::session::WorldSession,
    pet_guid: Option<wow_core::ObjectGuid>,
    react_state: u8,
    command_state: u8,
    created_by_spell: u32,
) {
    wow_world_lifecycle::set_represented_pet_mode_state_with_spell_like_cpp(
        session,
        pet_guid,
        react_state,
        command_state,
        created_by_spell,
    )
}

pub(crate) fn load_pet_auras_timediff(
    session: &mut crate::session::WorldSession,
    pet_number: u32,
    rows: impl IntoIterator<Item = wow_world_lifecycle::CharacterPetAuraRowLikeCpp>,
    timediff_secs: u32,
) -> usize {
    wow_world_lifecycle::load_represented_pet_aura_rows_with_timediff_like_cpp(
        session,
        pet_number,
        rows,
        timediff_secs,
    )
}

pub(crate) fn load_pet_spells(
    session: &mut crate::session::WorldSession,
    pet_number: u32,
    rows: impl IntoIterator<Item = wow_world_lifecycle::CharacterPetSpellRowLikeCpp>,
) -> usize {
    wow_world_lifecycle::load_represented_pet_spell_rows_like_cpp(session, pet_number, rows)
}

pub(crate) fn load_pet_aura_effects(
    session: &mut crate::session::WorldSession,
    pet_number: u32,
    rows: impl IntoIterator<Item = wow_world_lifecycle::CharacterPetAuraEffectRowLikeCpp>,
) -> usize {
    wow_world_lifecycle::load_represented_pet_aura_effect_rows_like_cpp(session, pet_number, rows)
}

pub(crate) fn load_pet_spell_cds(
    session: &mut crate::session::WorldSession,
    pet_number: u32,
    rows: impl IntoIterator<Item = wow_world_lifecycle::CharacterPetSpellCooldownRowLikeCpp>,
) -> usize {
    wow_world_lifecycle::load_represented_pet_spell_cooldown_rows_like_cpp(
        session, pet_number, rows,
    )
}

pub(crate) fn load_pet_auras(
    session: &mut crate::session::WorldSession,
    pet_number: u32,
    rows: impl IntoIterator<Item = wow_world_lifecycle::CharacterPetAuraRowLikeCpp>,
) -> usize {
    wow_world_lifecycle::load_represented_pet_aura_rows_like_cpp(session, pet_number, rows)
}

pub(crate) fn load_pet_spell_charges(
    session: &mut crate::session::WorldSession,
    pet_number: u32,
    rows: impl IntoIterator<Item = wow_world_lifecycle::CharacterPetSpellChargeRowLikeCpp>,
) -> usize {
    wow_world_lifecycle::load_represented_pet_spell_charge_rows_like_cpp(session, pet_number, rows)
}
