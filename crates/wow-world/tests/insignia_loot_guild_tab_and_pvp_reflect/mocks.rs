// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared mock persistence ports and canonical session builders for P2.147 integration tests.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, ItemSparseTemplateEntry, ItemStatsStore,
    MapEntry, MapStore, SpellCategoryStore, SpellClassOptionsStore, SpellDurationStore,
    SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{Player, SpellCastMetadata};
use wow_loot::LootStores;
use wow_map::{MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_persistence::{
    AccountCollectionLoadOutcomeLikeCpp, AccountCollectionLoadRequestLikeCpp,
    AccountCollectionSaveLikeCpp, GuildBankEventLogPersistRowLikeCpp,
    GuildCreatePersistRequestLikeCpp, GuildEventLogPersistRowLikeCpp,
    GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp, GuildRankPersistRowLikeCpp,
    LoadedGuildSnapshotLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
    PlayerBankSlotPurchaseRequestLikeCpp, PlayerBuybackClearRequestLikeCpp,
    PlayerCharacterBaseLoadOutcomeLikeCpp, PlayerCharacterBaseLoadRequestLikeCpp,
    PlayerCharacterSaveRequestLikeCpp, PlayerCharacterSaveResultLikeCpp,
    PlayerCurrencySaveRequestLikeCpp, PlayerDurabilityRepairSaveLikeCpp,
    PlayerGuildBankRepairAllowanceOutcomeLikeCpp, PlayerGuildBankRepairPersistenceOutcomeLikeCpp,
    PlayerGuildBankRepairPersistenceRequestLikeCpp, PlayerHomebindPersistenceRequestLikeCpp,
    PlayerInitialWorldStatesLoadOutcomeLikeCpp, PlayerLifecyclePortLikeCpp,
    PlayerLoginAdmissionLoadOutcomeLikeCpp, PlayerLoginAdmissionLoadRequestLikeCpp,
    PlayerLoginAuxiliaryLoadOutcomeLikeCpp, PlayerLoginAuxiliaryLoadRequestLikeCpp,
    PlayerLoginItemRepairRequestLikeCpp, PlayerLoginPetTalentResetOutcomeLikeCpp,
    PlayerLoginTransportLoadOutcomeLikeCpp, PlayerLoginTransportLoadRequestLikeCpp,
    PlayerMoneyTransactionOutcomeLikeCpp, PlayerMoneyTransactionRequestLikeCpp,
    PlayerMoneyWriteRequestLikeCpp, PlayerOfflineMarkLikeCpp, PlayerOnlineMarkRequestLikeCpp,
    PlayerRealmCharacterCountRefreshRequestLikeCpp, PlayerTalentResetPersistenceRequestLikeCpp,
    PlayerUncageItemStateLoadOutcomeLikeCpp, PlayerUncageItemStateRequestLikeCpp,
    PlayerXpPersistenceRequestLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;

pub(super) fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

pub(super) fn spell_miss_reasons(pkts: &[(u16, Vec<u8>)], expected_spell: i32) -> Vec<u8> {
    let mut out = Vec::new();
    for (op, body) in pkts {
        if *op != ServerOpcodes::SpellMissLog as u16 {
            continue;
        }
        let mut pkt = WorldPacket::from_bytes(body);
        if pkt.read_int32().ok() != Some(expected_spell) {
            continue;
        }
        let _ = pkt.read_packed_guid();
        if let Ok(count) = pkt.read_uint32() {
            for _ in 0..count {
                let _ = pkt.read_packed_guid();
                if let Ok(reason) = pkt.read_uint8() {
                    let _ = pkt.read_bit();
                    out.push(reason);
                }
            }
        }
    }
    out
}

pub(super) fn map_entry(id: u32, instance_type: i8) -> MapEntry {
    MapEntry {
        id,
        instance_type,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }
}

pub(super) fn sparse_template(max_stack: i32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable: max_stack,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 0.0,
        price_random_value: 0.0,
        max_durability: 0,
        other_faction_item_id: 0,
        content_tuning_id: 0,
        player_level_to_item_level_curve_id: 0,
        limit_category: 0,
        instance_bound: 0,
        zone_bound: [0; 2],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: 0,
        container_slots: 0,
        inventory_type: 0,
    }
}

pub(super) fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    target_a: i16,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura as i16,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: 0,
        effect_points_per_resource: 0.0,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: 0,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_base_points: bp,
        effect_die_sides: 0,
        effect_misc_value: [m1, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [target_a, 0],
    }
}

pub(super) fn build_spell_store(
    specs: Vec<(i32, u8, [i32; 15], SpellEffectDb2Entry)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _, _, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, school, attrs, eff)) in specs.into_iter().enumerate() {
        store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: eff.effect,
                effect_base_points: eff.effect_base_points,
                effect_bonus_coefficient: 0.0,
                aura_type: (eff.effect_aura != 0).then_some(i32::from(eff.effect_aura)),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: eff.effect,
                    effect_aura: i32::from(eff.effect_aura),
                    effect_base_points: eff.effect_base_points,
                    effect_misc_value_1: eff.effect_misc_value[0],
                    effect_misc_value_2: eff.effect_misc_value[1],
                    ..Default::default()
                }],
            },
        );
        cats.push(SpellCategoriesEntry {
            id: (idx + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 1,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        miscs.push(SpellMiscEntry {
            id: (idx + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            attributes: attrs,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: school,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
        });
        effs.push(eff);
    }
    let misc_store = Arc::new(SpellMiscStore::from_entries(miscs.clone()));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(cats),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effs),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store)
}

pub(super) struct MockPlayerMoneyPort;

impl PlayerLifecyclePortLikeCpp for MockPlayerMoneyPort {
    fn persist_money_transaction_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyTransactionRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        Box::pin(async { PlayerMoneyTransactionOutcomeLikeCpp::Committed })
    }
    fn load_guild_bank_repair_allowance_like_cpp<'a>(
        &'a self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerGuildBankRepairAllowanceOutcomeLikeCpp> {
        Box::pin(async { PlayerGuildBankRepairAllowanceOutcomeLikeCpp::NotInGuild })
    }
    fn persist_guild_bank_repair_like_cpp<'a>(
        &'a self,
        _: PlayerGuildBankRepairPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerGuildBankRepairPersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn mark_offline_like_cpp<'a>(
        &'a self,
        _: PlayerOfflineMarkLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_homebind_like_cpp<'a>(
        &'a self,
        _: PlayerHomebindPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn clear_buyback_like_cpp<'a>(
        &'a self,
        _: PlayerBuybackClearRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_bank_slot_purchase_like_cpp<'a>(
        &'a self,
        _: PlayerBankSlotPurchaseRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn load_uncage_item_state_like_cpp<'a>(
        &'a self,
        _: PlayerUncageItemStateRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerUncageItemStateLoadOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_durability_repair_like_cpp<'a>(
        &'a self,
        _: PlayerDurabilityRepairSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_money_write_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_currency_save_like_cpp<'a>(
        &'a self,
        _: PlayerCurrencySaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_talent_reset_like_cpp<'a>(
        &'a self,
        _: PlayerTalentResetPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_xp_like_cpp<'a>(
        &'a self,
        _: PlayerXpPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn refresh_realm_character_count_like_cpp<'a>(
        &'a self,
        _: PlayerRealmCharacterCountRefreshRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn load_initial_world_states_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PlayerInitialWorldStatesLoadOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn load_login_transports_like_cpp<'a>(
        &'a self,
        _: PlayerLoginTransportLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginTransportLoadOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn load_character_base_like_cpp<'a>(
        &'a self,
        _: PlayerCharacterBaseLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterBaseLoadOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn load_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, AccountCollectionLoadOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn load_login_admission_like_cpp<'a>(
        &'a self,
        _: PlayerLoginAdmissionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAdmissionLoadOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn load_login_auxiliary_like_cpp<'a>(
        &'a self,
        _: PlayerLoginAuxiliaryLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAuxiliaryLoadOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn persist_login_item_repairs_like_cpp<'a>(
        &'a self,
        _: PlayerLoginItemRepairRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn reset_login_pet_talents_like_cpp<'a>(
        &'a self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginPetTalentResetOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn mark_player_online_like_cpp<'a>(
        &'a self,
        _: PlayerOnlineMarkRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn save_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected")
    }
    fn save_character_like_cpp<'a>(
        &'a self,
        _: PlayerCharacterSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterSaveResultLikeCpp> {
        panic!("unexpected")
    }
}

pub(super) struct MockGuildPort {
    pub outcome: Arc<Mutex<GuildPersistenceOutcomeLikeCpp>>,
    pub tab_commits: Arc<Mutex<Vec<(u64, u8, Option<GuildBankEventLogPersistRowLikeCpp>)>>>,
}

impl GuildPersistencePortLikeCpp for MockGuildPort {
    fn load_all_guilds_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedGuildSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedGuildSnapshotLikeCpp::default()) })
    }
    fn create_guild_like_cpp(
        &self,
        _: GuildCreatePersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn disband_guild_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn remove_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_member_rank_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_leader_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: u64,
        _: u8,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_motd_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_info_text_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_member_note_like_cpp(
        &self,
        _: u64,
        _: String,
        _: bool,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn add_rank_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_rank_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn shift_rank_orders_like_cpp(
        &self,
        _: u64,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_rank_permissions_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_emblem_like_cpp(
        &self,
        _: u64,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn buy_guild_bank_tab_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        event_log: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let outcome = self.outcome.lock().unwrap().clone();
        self.tab_commits
            .lock()
            .unwrap()
            .push((guild_id, tab_id, event_log));
        Box::pin(async move { outcome })
    }
    fn update_guild_bank_tab_info_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: String,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_tab_text_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_guild_bank_money_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<(u64, u64)>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn upsert_guild_bank_item_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: u8,
        _: Option<u64>,
        _: Option<(u64, [u32; 8])>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
    fn reset_guild_member_withdrawals_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn make_session(
    account_id: u32,
    player_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    race: u8,
    level: u8,
    money: u64,
    pos: Position,
    manager: Arc<Mutex<MapManager>>,
    spell_store: Arc<wow_data::SpellStore>,
    misc_store: Arc<SpellMiscStore>,
    map_store: Arc<MapStore>,
    loot_stores: Option<Arc<LootStores>>,
    item_stats: Option<Arc<ItemStatsStore>>,
) -> (
    WorldSession,
    flume::Sender<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    flume::Sender<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    PlayerHandle,
) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Box::new(Player::new(Some(u64::from(account_id)), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().set_race(race);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(level);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.set_money(money);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), instance_id), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        account_id,
        format!("P2147_{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    session.set_player_lifecycle_port_like_cpp(Arc::new(MockPlayerMoneyPort));
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.install_realm_send_channel_for_test(realm_tx.clone());
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(misc_store);
        cat.spell_catalogs.spell_duration_store =
            Some(Arc::new(SpellDurationStore::from_entries([])));
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.maps.store = Some(map_store);
    }
    if let Some(stores) = loot_stores {
        session.set_loot_stores(stores);
    }
    if let Some(stats) = item_stats {
        session.set_item_stats_store(stats);
    }
    session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
    session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
    wow_world::session::install_serverside_spell_catalog(
        &mut session,
        Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
    );
    session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
        ..Default::default()
    });
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);
    (session, send_tx, send_rx, realm_tx, realm_rx, handle)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn register_player_on_directory(
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    map_id: u16,
    instance_id: u32,
    race: u8,
    handle: PlayerHandle,
    send_tx: flume::Sender<Vec<u8>>,
    realm_tx: flume::Sender<Vec<u8>>,
) {
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                race,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
                position: Position::ZERO,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
}

pub(super) async fn exec_spell(
    session: &mut WorldSession,
    hc: &SessionHandlerCatalogsLikeCpp,
    spell_id: i32,
    target_guid: ObjectGuid,
    target_data: SpellTargetData,
) {
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, spell_id as u32, 1);
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        hc.id_generators.item.as_ref(),
        hc.creature_spawns.as_ref(),
        spell_id,
        target_guid,
        cast_id,
        SpellCastVisual::default(),
        target_data,
        SpellCastMetadata::default(),
    )
    .await
    .expect("spell execution succeeds");
}

pub(super) fn dispatch_handler_entry(
    opcode: ClientOpcodes,
) -> wow_handler::PacketHandlerEntry<WorldSession, SessionHandlerCatalogsLikeCpp> {
    registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("handler entry must exist")
}

pub(super) fn read_player_money(
    manager: &Arc<Mutex<MapManager>>,
    map_id: u32,
    inst: u32,
    guid: ObjectGuid,
) -> u64 {
    manager
        .lock()
        .unwrap()
        .find_map(map_id, inst)
        .unwrap()
        .map()
        .get_typed_player(guid)
        .unwrap()
        .active_data()
        .coinage
}
