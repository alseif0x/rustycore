use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn initial_bot_run_result(
    bot: &config::BotConfig,
    dungeon_id: u32,
    login_only: bool,
    void_storage_query_capture: bool,
    stand_state_options: Option<&StandStateSmokeOptions>,
    bank_options: Option<&BankSmokeOptions>,
    homebind_options: Option<&HomebindSmokeOptions>,
    inventory_swap_options: Option<&InventorySwapSmokeOptions>,
    vendor_options: Option<&VendorSmokeOptions>,
    rested_xp_options: Option<&RestedXpSmokeOptions>,
    loot_race_options: Option<&loot_race::LootRaceOptions>,
    group_capacity_options: Option<&loot_race::GroupCapacityRaceOptions>,
    equipment_set_options: Option<&EquipmentSetSmokeOptions>,
    quest_options: Option<&QuestSmokeOptions>,
    void_storage_options: Option<&VoidStorageSmokeOptions>,
    detour_chase_options: Option<&DetourChaseCaptureOptions>,
    creature_spell_options: Option<&CreatureSpellCaptureOptions>,
    cast_lifecycle_options: Option<&cast_lifecycle::Options>,
    post_login_smoke: Option<&PostLoginSmokeOptions>,
) -> BotRunResult {
    BotRunResult {
        account: bot.account.clone(),
        account_id: bot.account_id,
        character_guid: bot.character_guid,
        dungeon_id,
        role: bot.lfg_role,
        join_result: None,
        join_detail: None,
        got_proposal: false,
        accepted_proposal: false,
        got_ready_check: false,
        group_formed: false,
        teleport_denied_reason: None,
        entered_world: false,
        world_auth: false,
        enum_characters: false,
        player_login_verified: false,
        login_instance_object_update_seen: false,
        login_stream_drained: false,
        login_save: None,
        spell_acquisition: None,
        cast_lifecycle: cast_lifecycle_options
            .as_ref()
            .map(|_| cast_lifecycle::Evidence::default()),
        login_only,
        stand_state_smoke: stand_state_options.is_some(),
        stand_state_smoke_passed: None,
        stand_states_requested: stand_state_options
            .as_ref()
            .map(|options| options.states.clone())
            .unwrap_or_default(),
        stand_states_confirmed: Vec::new(),
        stand_state_failure: None,
        bank_smoke: bank_options.is_some(),
        bank_smoke_passed: None,
        bank_banker_entry: bank_options.as_ref().map(|options| options.banker.entry),
        bank_banker_spawn_guid: bank_options
            .as_ref()
            .map(|options| options.banker.spawn_guid),
        bank_banker_guid_counter: bank_options
            .as_ref()
            .map(|options| options.banker.guid_counter),
        bank_item_guid: bank_options.as_ref().map(|options| options.item_guid),
        bank_item_entry: bank_options.as_ref().map(|options| options.item_entry),
        bank_inventory_slot: bank_options.as_ref().map(|options| options.inventory_slot),
        bank_bank_slot: bank_options.as_ref().map(|options| options.bank_slot),
        bank_open_confirmed: false,
        bank_deposit_persisted: false,
        bank_relogin_after_deposit: false,
        bank_withdraw_persisted: false,
        bank_failure: None,
        void_storage_smoke: void_storage_options.is_some() && !void_storage_query_capture,
        void_storage_smoke_passed: None,
        void_storage_query_capture,
        void_storage_query_capture_passed: None,
        void_storage_unlock_persisted: false,
        void_storage_deposit_persisted: false,
        void_storage_deposit_relogin_verified: false,
        void_storage_swap_persisted: false,
        void_storage_swap_relogin_verified: false,
        void_storage_withdraw_persisted: false,
        void_storage_withdraw_relogin_verified: false,
        void_storage_item_id: void_storage_options
            .as_ref()
            .and_then(|options| options.expected_void_item_id),
        void_storage_failure: None,
        homebind_smoke: homebind_options.is_some(),
        homebind_smoke_passed: None,
        homebind_innkeeper_entry: homebind_options
            .as_ref()
            .map(|options| options.innkeeper.entry),
        homebind_innkeeper_spawn_guid: homebind_options
            .as_ref()
            .map(|options| options.innkeeper.spawn_guid),
        homebind_innkeeper_guid_counter: homebind_options
            .as_ref()
            .map(|options| options.innkeeper.guid_counter),
        homebind_spell_go_seen: false,
        homebind_bind_point_update_seen: false,
        homebind_player_bound_seen: false,
        homebind_gossip_complete_seen: false,
        homebind_db_persisted: false,
        homebind_relogin_verified: false,
        homebind_failure: None,
        inventory_swap_smoke: inventory_swap_options.is_some(),
        inventory_swap_smoke_passed: None,
        inventory_swap_item_guid_a: inventory_swap_options
            .as_ref()
            .map(|options| options.item_guid_a),
        inventory_swap_item_guid_b: inventory_swap_options
            .as_ref()
            .map(|options| options.item_guid_b),
        inventory_swap_item_entry_a: inventory_swap_options
            .as_ref()
            .map(|options| options.item_entry_a),
        inventory_swap_item_entry_b: inventory_swap_options
            .as_ref()
            .map(|options| options.item_entry_b),
        inventory_swap_slot_a: inventory_swap_options
            .as_ref()
            .map(|options| options.slot_a),
        inventory_swap_slot_b: inventory_swap_options
            .as_ref()
            .map(|options| options.slot_b),
        inventory_swap_forward_persisted: false,
        inventory_swap_relogin_after_forward: false,
        inventory_swap_reverse_persisted: false,
        inventory_swap_relogin_after_reverse: false,
        inventory_swap_item_create_sha256: None,
        inventory_swap_item_create_relogin_verified: false,
        inventory_swap_item_metadata_persisted: false,
        inventory_swap_validation_gate_seen: false,
        inventory_swap_failure: None,
        vendor_smoke: vendor_options.is_some(),
        vendor_smoke_passed: None,
        vendor_entry: vendor_options.as_ref().map(|options| options.vendor.entry),
        vendor_spawn_guid: vendor_options
            .as_ref()
            .map(|options| options.vendor.spawn_guid),
        vendor_runtime_counter: vendor_options.as_ref().and_then(|options| {
            (options.vendor.guid_counter != 0).then_some(options.vendor.guid_counter)
        }),
        vendor_item_entry: vendor_options.as_ref().map(|options| options.item_entry),
        vendor_extended_cost: vendor_options.as_ref().map(|options| options.extended_cost),
        vendor_currency_id: vendor_options.as_ref().map(|options| options.currency_id),
        vendor_currency_before: vendor_options
            .as_ref()
            .map(|options| options.currency_before),
        vendor_currency_after: None,
        vendor_item_total_after: None,
        vendor_inventory_seen: false,
        vendor_buy_succeeded_seen: false,
        vendor_set_currency_seen: false,
        vendor_item_push_seen: false,
        vendor_relogin_verified: false,
        vendor_failure: None,
        vendor_sell: VendorSellEvidence::for_options(post_login_smoke),
        movement: MovementSmokeEvidence::for_options(post_login_smoke),
        trade: TradeSmokeEvidence::for_options(post_login_smoke),
        equipment_set_smoke: equipment_set_options.is_some(),
        equipment_set_smoke_passed: None,
        equipment_set_type: equipment_set_options
            .as_ref()
            .map(|options| options.set_type),
        equipment_set_id: equipment_set_options.as_ref().map(|options| options.set_id),
        equipment_set_generated_guid: equipment_set_options
            .as_ref()
            .and_then(|options| options.expected_guid),
        equipment_set_login_count: None,
        equipment_set_load_seen: false,
        equipment_set_db_persisted: false,
        equipment_set_relogin_verified: false,
        equipment_set_failure: None,
        rested_xp_smoke: rested_xp_options.is_some(),
        rested_xp_smoke_passed: None,
        rested_xp_offline_wilderness_bonus: None,
        rested_xp_offline_resting_bonus: None,
        rested_xp_target_entry: rested_xp_options
            .as_ref()
            .map(|options| options.target.entry),
        rested_xp_target_spawn_guid: rested_xp_options
            .as_ref()
            .map(|options| options.target.spawn_guid),
        rested_xp_target_guid_counter: rested_xp_options.as_ref().and_then(|options| {
            (options.target.guid_counter != 0).then_some(options.target.guid_counter)
        }),
        rested_xp_packet_amount: None,
        rested_xp_packet_original: None,
        rested_xp_db_xp_before: None,
        rested_xp_db_xp_after: None,
        rested_xp_db_rest_before: None,
        rested_xp_db_rest_after: None,
        rested_xp_relog_verified: false,
        rested_xp_failure: None,
        detour_chase_capture: detour_chase_options.is_some(),
        detour_chase_capture_passed: None,
        detour_chase_target_entry: detour_chase_options
            .as_ref()
            .map(|options| options.target_entry),
        detour_chase_target_spawn_guid: detour_chase_options
            .as_ref()
            .map(|options| options.target_spawn_guid),
        detour_chase_target_runtime_counter: None,
        detour_chase_target_discovered: false,
        detour_chase_active_mover_ack_sent: false,
        detour_chase_attack_start_confirmed: false,
        detour_chase_first_swing_confirmed: false,
        detour_chase_prewindow_target_moves: 0,
        detour_chase_heartbeat_sent: false,
        detour_chase_heartbeat_sha256: None,
        detour_chase_window_target_moves: 0,
        detour_chase_monster_move_sha256: None,
        detour_chase_monster_move_bytes: None,
        detour_chase_ping_serial: None,
        detour_chase_pong_confirmed: false,
        detour_chase_time_sync_before_window: 0,
        detour_chase_time_sync_during_window: 0,
        detour_chase_time_sync_after_fence: 0,
        detour_chase_logout_confirmed: false,
        detour_chase_failure: None,
        creature_spell_capture: creature_spell_options.is_some(),
        creature_spell_capture_passed: None,
        creature_spell_fixture_manifest_sha256: creature_spell_options
            .as_ref()
            .map(|options| options.fixture_manifest_sha256.clone()),
        creature_spell_target_entry: creature_spell_options
            .as_ref()
            .map(|_| CREATURE_SPELL_FIXTURE_ENTRY),
        creature_spell_target_spawn_guid: creature_spell_options
            .as_ref()
            .map(|_| CREATURE_SPELL_FIXTURE_SPAWN_GUID),
        creature_spell_target_runtime_counter: None,
        creature_spell_target_discovered: false,
        creature_spell_heartbeat_sent: false,
        creature_spell_heartbeat_sha256: None,
        creature_spell_start_opcode: None,
        creature_spell_start_body_sha256: None,
        creature_spell_start_body_bytes: None,
        creature_spell_go_opcode: None,
        creature_spell_go_body_sha256: None,
        creature_spell_go_body_bytes: None,
        creature_spell_cast_id_low: None,
        creature_spell_cast_id_high: None,
        creature_spell_caster_guid_low: None,
        creature_spell_caster_guid_high: None,
        creature_spell_victim_guid_low: None,
        creature_spell_victim_guid_high: None,
        creature_spell_spell_id: None,
        creature_spell_start_cast_flags: None,
        creature_spell_go_cast_flags: None,
        creature_spell_cast_flags_ex: None,
        creature_spell_go_hit_target_count: None,
        creature_spell_go_miss_target_count: None,
        creature_spell_full_combat_log: None,
        creature_spell_advanced_logging_sent: false,
        creature_spell_adjacent_start_go: false,
        creature_spell_disconnect_confirmed: false,
        creature_spell_logout_confirmed: false,
        creature_spell_failure: None,
        loot_race_smoke: loot_race_options.is_some(),
        loot_race_smoke_passed: None,
        loot_race_target_entry: loot_race_options
            .as_ref()
            .map(|options| options.target.entry),
        loot_race_target_spawn_guid: loot_race_options
            .as_ref()
            .map(|options| options.target.spawn_guid),
        loot_race_target_runtime_counter: loot_race_options
            .as_ref()
            .and_then(|options| options.resolved_runtime_counter().ok()),
        loot_race_party_confirmed: false,
        loot_race_target_discovered: false,
        loot_race_loot_opened: false,
        loot_race_loot_list_id: None,
        loot_race_loot_coins: None,
        loot_race_item_push_seen: false,
        loot_race_loot_removed_seen: false,
        loot_race_money_notify_amount: None,
        loot_race_coin_removed_seen: false,
        loot_race_db_item_total: None,
        loot_race_db_money_delta: None,
        loot_race_relog_verified: false,
        loot_race_failure: None,
        group_capacity_race_smoke: group_capacity_options.is_some(),
        group_capacity_race_smoke_passed: None,
        group_capacity_group_id: group_capacity_options
            .as_ref()
            .map(|options| options.group_db_store_id),
        group_capacity_outcome: None,
        group_capacity_final_member_count: None,
        group_capacity_failure: None,
        quest_smoke: quest_options.is_some(),
        quest_smoke_passed: None,
        quest_target_entry: None,
        quest_target_spawn_guid: None,
        quest_target_guid_counter: None,
        quest_target_map_id: None,
        quest_gossip_hello_sent: false,
        quest_questgiver_hello_sent: false,
        quest_gossip_id_seen: None,
        quest_gossip_select_sent: false,
        quest_gossip_message_seen: false,
        quest_quest_list_seen: false,
        quest_details_seen: false,
        quest_request_items_seen: false,
        trainer_list_seen: false,
        trainer_id_seen: None,
        trainer_spell_count_seen: None,
        quest_accept_sent: false,
        quest_accept_confirm_seen: false,
        quest_complete_sent: false,
        quest_offer_reward_seen: false,
        quest_choose_reward_sent: false,
        quest_reward_complete_seen: false,
        quest_reward_xp_seen: None,
        quest_reward_money_seen: None,
        quest_rewarded_db_verified: false,
        quest_level_up_seen: None,
        quest_db_level_after: None,
        quest_db_verified: false,
        quest_db_status: None,
        quest_objective_persist: quest_options
            .as_ref()
            .is_some_and(|options| options.objective_persist),
        quest_objective_seeded: quest_options
            .as_ref()
            .map(|options| options.objective_seed.clone())
            .unwrap_or_default(),
        quest_objective_db_before: Vec::new(),
        quest_objective_db_after: Vec::new(),
        quest_objective_db_verified: false,
        quest_character_before: None,
        quest_character_restored: None,
        quest_restore_failure: None,
        quest_objective_update_seen: false,
        quest_objective_update_has_expected: false,
        quest_ids_seen: Vec::new(),
        quest_titles_seen: Vec::new(),
        quest_failure: None,
        seen_opcodes: Vec::new(),
        chat_received: Vec::new(),
        chat_say: None,
    }
}
