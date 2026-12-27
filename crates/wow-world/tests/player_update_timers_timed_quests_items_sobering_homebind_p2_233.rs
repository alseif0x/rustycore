// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.233 end-to-end integration tests: Live `Player::Update` Gameplay Timers
//! 1. `m_timedquests` (`Player.cpp:980-999`, `FailQuest` `:14928-14974`): expired timed
//!    quest fails, emits `SMSG_QUEST_UPDATE_FAILED_TIMER`, and destroys quest-bonded items;
//!    non-expired timed quests stay `INCOMPLETE`.
//! 2. `HandleSobering` (`Player.cpp:854-861, 1080-1085`): strict `> 9_000ms` cadence steps
//!    inebriation down by 1 and resets `m_drunkTimer`.
//! 3. `UpdateHomebindTime` (`Player.cpp:1114, 22581-22611`): `60_000ms` invalid-instance
//!    warning (`SMSG_RAID_GROUP_ONLY` `delay=60_000, reason=4`) and valid cancellation
//!    (`delay=0, reason=0`).
//! 4. Expired account mute cleanup (`Player.cpp:969-978`): clears both `AccountMuteRegistry`
//!    and session `mute_time_like_cpp`, preserving `account_muted` history via `LOGIN_UPD_MUTE_TIME`.
//! 5. Online `UpdateItemDuration` (`Player.cpp:960-966, 12906-12922`) & `UpdateSoulboundTradeItems`
//!    (`Player.cpp:12883-12894`): destroys expired items, updates surviving duration +
//!    `SMSG_ITEM_TIME_UPDATE` while preserving ms remainder, and clears `BOP_TRADEABLE` +
//!    allowed looters on trade-window expiry.
//! 6. Login offline `ITEM_FLAG_REAL_DURATION` expiry (`Player.cpp:17754`): `logout_time`
//!    flows via `apply_offline_xp_rest_bonus_like_cpp` -> `apply_offline_real_duration_on_login_like_cpp`
//!    pruning expired `REAL_DURATION` items while leaving non-`REAL_DURATION` items untouched.

use std::sync::{Arc, Mutex};

use wow_constants::item::{InventoryType, ItemBondingType, ItemFlags, ItemUpdateState};
use wow_constants::quest::{QUEST_STATUS_FAILED_LIKE_CPP, QUEST_STATUS_INCOMPLETE_LIKE_CPP};
use wow_constants::{DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::item::stats::ItemSparseTemplateEntry;
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestStore, QuestTemplate,
};
use wow_data::{
    GraveyardStore, ItemRecord, ItemStatsStore, ItemStore, MapEntry, MapStore, SpellStore,
};
use wow_entities::{
    BOP_TRADEABLE_DURATION_SECS, INVENTORY_SLOT_ITEM_START, Item, Player, PlayerInventoryItem,
};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::RAID_GROUP_ERR_REQUIREMENTS_UNMATCH_LIKE_CPP;
use wow_packet::packets::update::ItemCreateData;
use wow_persistence::{
    AccountModerationPersistencePortLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
    PlayerInventoryPersistencePortLikeCpp, PlayerInventoryPersistenceRequestLikeCpp,
};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_application::{
    HOMEBIND_INVALID_INSTANCE_TIMER_MS_LIKE_CPP, RAID_GROUP_ERR_NONE_LIKE_CPP,
    tick_player_gameplay_timers_like_cpp,
};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::account_mute_registry::{
    effective_mute_time_from_core_like_cpp, install_global_account_moderation_port_like_cpp,
    set_live_account_mute_time_like_cpp,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_entities::{CorpseLifecycleCatalogsLikeCpp, CreatureSpawnCatalogsLikeCpp};
use wow_world_inventory::{
    apply_offline_real_duration_on_login_like_cpp,
    tick_player_item_durations_and_soulbound_trade_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const QUEST_EXPIRED_ID: u32 = 83_001;
const QUEST_ACTIVE_ID: u32 = 83_002;
const QUEST_BONDED_ITEM_ENTRY: u32 = 83_101;
const SHORT_DUR_ITEM_ENTRY: u32 = 83_102;
const LONG_DUR_ITEM_ENTRY: u32 = 83_103;
const REAL_DUR_EXPIRED_ENTRY: u32 = 83_104;
const REAL_DUR_SURVIVE_ENTRY: u32 = 83_105;
const TRADEABLE_ITEM_ENTRY: u32 = 83_106;

fn opcode_of(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(pkt) = rx.try_recv() {
        if pkt.len() >= 2 {
            out.push((opcode_of(&pkt), pkt));
        }
    }
    out
}

fn mk_item(guid: ObjectGuid, owner: ObjectGuid, entry: u32, slot: u8, expiration: u32) -> Item {
    let mut item = Item::new(0);
    item.object_mut().create(guid);
    item.object_mut().set_entry(entry);
    item.set_owner_guid(owner);
    item.set_contained_in(owner);
    item.set_slot(slot);
    item.set_count(1);
    item.set_expiration(expiration);
    let _ = item.set_state(ItemUpdateState::Unchanged);
    item
}

fn mk_item_create_data(guid: ObjectGuid, entry: u32, owner: ObjectGuid) -> ItemCreateData {
    ItemCreateData {
        item_guid: guid,
        entry_id: entry as i32,
        owner_guid: owner,
        contained_in: owner,
        stack_count: 1,
        dynamic_flags: 0,
        durability: 0,
        max_durability: 0,
        random_properties_seed: 0,
        random_properties_id: 0,
        enchantments: Default::default(),
        gems: Vec::new(),
        context: 0,
        container_slots: 0,
        container_item_guids: [ObjectGuid::EMPTY; 36],
    }
}

fn timed_quest(id: u32, drop_item_entry: u32) -> QuestTemplate {
    let mut item_drop = [0; QUEST_ITEM_DROP_COUNT];
    let mut item_drop_quantity = [0; QUEST_ITEM_DROP_COUNT];
    if drop_item_entry != 0 {
        item_drop[0] = drop_item_entry;
        item_drop_quantity[0] = 1;
    }
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 0,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 60,
        expansion: 0,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop,
        item_drop_quantity,
        log_title: format!("Timed Quest {id}"),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: Vec::new(),
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 0,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    }
}

fn item_record(id: u32) -> ItemRecord {
    ItemRecord {
        id,
        class_id: 12,
        subclass_id: 0,
        material: 0,
        inventory_type: InventoryType::NonEquip as i8,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn item_sparse(bonding: ItemBondingType, flags0: u32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [flags0, 0, 0, 0],
        bag_family: 0,
        start_quest_id: 0,
        stackable: 1,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 1.0,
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
        bonding: bonding as u8,
        container_slots: 0,
        inventory_type: InventoryType::NonEquip as i8,
    }
}

struct RecordingModerationPort {
    expired_cleared_accounts: Mutex<Vec<u32>>,
}

impl AccountModerationPersistencePortLikeCpp for RecordingModerationPort {
    fn resolve_account_id_by_username_like_cpp<'a>(
        &'a self,
        _username: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
        Box::pin(async { None })
    }
    fn resolve_character_account_id_by_name_like_cpp<'a>(
        &'a self,
        _character_name: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
        Box::pin(async { None })
    }
    fn mute_account_like_cpp<'a>(
        &'a self,
        _account_id: u32,
        _mute_time: i64,
        _duration_minutes: u32,
        _muted_by: String,
        _reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn unmute_account_like_cpp<'a>(
        &'a self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn clear_expired_mute_time_like_cpp(
        &self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<(), String>> {
        self.expired_cleared_accounts
            .lock()
            .unwrap()
            .push(account_id);
        Box::pin(async { Ok(()) })
    }
    fn ban_account_like_cpp<'a>(
        &'a self,
        _account_id: u32,
        _duration_secs: i64,
        _banned_by: String,
        _reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn unban_account_like_cpp<'a>(
        &'a self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

struct AcceptInventoryPersistencePort;

impl PlayerInventoryPersistencePortLikeCpp for AcceptInventoryPersistencePort {
    fn persist_inventory_mutation_like_cpp(
        &self,
        _request: PlayerInventoryPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

fn store_backpack_item(player: &mut Player, slot: u8, item: Item) {
    let guid = item.object().guid();
    let entry_id = item.object().entry();
    let db_guid = guid.counter() as u64;
    let rt = player.inventory_runtime_mut_like_cpp();
    rt.store_item_in_slot_like_cpp(
        slot,
        PlayerInventoryItem {
            guid,
            entry_id,
            db_guid,
            inventory_type: None,
        },
    );
    rt.store_item_object_like_cpp(item);
    player.set_inv_slot(usize::from(slot), guid);
}

fn make_in_world_session(
    account_id: u32,
    player_low: i64,
) -> (WorldSession, ObjectGuid, flume::Receiver<Vec<u8>>) {
    let origin = Position::new(10.0, 20.0, 0.0, 0.0);
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(1, player_low);
    let mut player = Player::new(Some(u64::from(account_id)), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().world_mut().set_map(0, 0).unwrap();
    player.unit_mut().world_mut().relocate(origin);
    player.unit_mut().world_mut().object_mut().add_to_world();
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(1_000);
    player.unit_mut().set_health(1_000);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.set_inventory_slot_count(16);
    player
        .inventory_runtime_mut_like_cpp()
        .set_equipment_inventory_authority_complete_like_cpp(true);
    player
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_persisted_player_aura_authority_complete_like_cpp(true);
    let handle = {
        let mut mgr = canonical.lock().unwrap();
        mgr.create_world_map(0, 0);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), origin)
            .unwrap();
        h
    };

    let (tx, rx) = flume::unbounded();
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        format!("P2233_{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(canonical);
    session.set_player_registry(registry);
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    session
        .lifecycle_mut()
        .set_player_inventory_persistence_port_like_cpp(Arc::new(AcceptInventoryPersistencePort));

    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));

    let item_store = ItemStore::from_records([
        item_record(QUEST_BONDED_ITEM_ENTRY),
        item_record(SHORT_DUR_ITEM_ENTRY),
        item_record(LONG_DUR_ITEM_ENTRY),
        item_record(REAL_DUR_EXPIRED_ENTRY),
        item_record(REAL_DUR_SURVIVE_ENTRY),
        item_record(TRADEABLE_ITEM_ENTRY),
    ]);
    let item_stats = ItemStatsStore::from_sparse_templates([
        (
            QUEST_BONDED_ITEM_ENTRY,
            item_sparse(ItemBondingType::Quest, 0),
        ),
        (SHORT_DUR_ITEM_ENTRY, item_sparse(ItemBondingType::None, 0)),
        (LONG_DUR_ITEM_ENTRY, item_sparse(ItemBondingType::None, 0)),
        (
            REAL_DUR_EXPIRED_ENTRY,
            item_sparse(
                ItemBondingType::None,
                ItemFlags::REAL_DURATION.bits() as u32,
            ),
        ),
        (
            REAL_DUR_SURVIVE_ENTRY,
            item_sparse(
                ItemBondingType::None,
                ItemFlags::REAL_DURATION.bits() as u32,
            ),
        ),
        (
            TRADEABLE_ITEM_ENTRY,
            item_sparse(ItemBondingType::OnAcquire, 0),
        ),
    ]);
    session.set_item_store(Arc::new(item_store));
    session.set_item_stats_store(Arc::new(item_stats));

    let mut quest_store = QuestStore::new();
    quest_store.quests.insert(
        QUEST_EXPIRED_ID,
        timed_quest(QUEST_EXPIRED_ID, QUEST_BONDED_ITEM_ENTRY),
    );
    quest_store
        .quests
        .insert(QUEST_ACTIVE_ID, timed_quest(QUEST_ACTIVE_ID, 0));
    session.set_quest_store(Arc::new(quest_store));
    session.set_spell_store(Arc::new(SpellStore::new()));

    (session, guid, rx)
}

#[tokio::test]
async fn timed_quests_sobering_homebind_and_expired_mute_run_e2e_like_cpp() {
    let mod_port = Arc::new(RecordingModerationPort {
        expired_cleared_accounts: Mutex::new(Vec::new()),
    });
    install_global_account_moderation_port_like_cpp(Some(mod_port.clone()));

    let account_id = 233_001_u32;
    let (mut session, player_guid, rx) = make_in_world_session(account_id, 233_101);
    let quest_item_guid = ObjectGuid::create_item(1, 233_501);

    let _ = session
        .core_mut()
        .mutate_canonical_player_like_cpp(|player| {
            let quests = &mut player.gameplay_state_mut().quests;
            quests.set_status_authority_complete_like_cpp(true);
            quests.set_status_like_cpp(QUEST_EXPIRED_ID, QUEST_STATUS_INCOMPLETE_LIKE_CPP, false);
            quests
                .status_mut_like_cpp(QUEST_EXPIRED_ID)
                .unwrap()
                .end_time_secs = 1_000;
            quests.set_status_like_cpp(QUEST_ACTIVE_ID, QUEST_STATUS_INCOMPLETE_LIKE_CPP, false);
            quests
                .status_mut_like_cpp(QUEST_ACTIVE_ID)
                .unwrap()
                .end_time_secs = 2_000;

            let item = mk_item(
                quest_item_guid,
                player_guid,
                QUEST_BONDED_ITEM_ENTRY,
                INVENTORY_SLOT_ITEM_START,
                0,
            );
            store_backpack_item(player, INVENTORY_SLOT_ITEM_START, item);

            let _ = player.set_drunk_value_like_cpp(60, 0, false);
            player.gameplay_state_mut().instance_invalid_like_cpp = true;
        });
    session.core_mut().account_state.mute_time_like_cpp = 900;
    set_live_account_mute_time_like_cpp(account_id, 900);

    let item_gen = ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let creature_spawns = CreatureSpawnCatalogsLikeCpp::default();
    let graveyards = GraveyardStore::default();
    let corpse_catalogs = CorpseLifecycleCatalogsLikeCpp {
        item_guid_generator: &item_gen,
        creature_spawns: &creature_spawns,
        graveyards: &graveyards,
    };

    // Tick 1: diff = 9_000ms (strictly NOT > 9_000 -> no sobering yet!), now = 1_000.
    let out1 =
        tick_player_gameplay_timers_like_cpp(&mut session, 9_000, 1_000, corpse_catalogs).await;
    assert_eq!(out1.failed_timed_quests, 1);
    assert_eq!(out1.sobering_steps, 0, "sobering requires strict > 9_000ms");
    assert_eq!(out1.homebind_warnings_sent, 1);
    assert_eq!(out1.expired_mutes_cleared, 1);

    let pkts1 = drain_opcodes(&rx);
    assert!(
        pkts1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::QuestUpdateFailedTimer as u16),
        "expected SMSG_QUEST_UPDATE_FAILED_TIMER"
    );
    let (_, raid_warn) = pkts1
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::RaidGroupOnly as u16)
        .expect("expected SMSG_RAID_GROUP_ONLY warning");
    let mut rdr = WorldPacket::from_bytes(&raid_warn[2..]);
    assert_eq!(
        rdr.read_int32().unwrap(),
        HOMEBIND_INVALID_INSTANCE_TIMER_MS_LIKE_CPP as i32
    );
    assert_eq!(
        rdr.read_uint32().unwrap(),
        RAID_GROUP_ERR_REQUIREMENTS_UNMATCH_LIKE_CPP
    );

    assert_eq!(effective_mute_time_from_core_like_cpp(session.core()), 0);
    assert!(
        mod_port
            .expired_cleared_accounts
            .lock()
            .unwrap()
            .contains(&account_id),
        "expected expired mute to invoke LOGIN_UPD_MUTE_TIME-only clear"
    );

    let (exp_status, act_status, item_gone, drunk_after_1) = session
        .core()
        .with_owned_player_like_cpp(|p| {
            let qs = &p.gameplay_state().quests;
            (
                qs.status_like_cpp(QUEST_EXPIRED_ID).map(|r| r.status),
                qs.status_like_cpp(QUEST_ACTIVE_ID).map(|r| r.status),
                !p.inventory_runtime_like_cpp()
                    .item_objects()
                    .contains_key(&quest_item_guid),
                p.inebriation_like_cpp(),
            )
        })
        .unwrap();
    assert_eq!(exp_status, Some(QUEST_STATUS_FAILED_LIKE_CPP));
    assert_eq!(act_status, Some(QUEST_STATUS_INCOMPLETE_LIKE_CPP));
    assert!(
        item_gone,
        "quest-bonded item must be destroyed when timed quest expires"
    );
    assert_eq!(drunk_after_1, 60);

    // Tick 2: diff = 1ms -> sobering fires (60 -> 59); flip instance valid -> cancel RaidGroupOnly(0, 0).
    let _ = session.core_mut().mutate_canonical_player_like_cpp(|p| {
        p.gameplay_state_mut().instance_invalid_like_cpp = false;
    });
    let out2 = tick_player_gameplay_timers_like_cpp(&mut session, 1, 1_001, corpse_catalogs).await;
    assert_eq!(out2.sobering_steps, 1);
    assert_eq!(out2.homebind_cancellations_sent, 1);
    let drunk_after_2 = session
        .core()
        .with_owned_player_like_cpp(|p| p.inebriation_like_cpp())
        .unwrap();
    assert_eq!(drunk_after_2, 59);
    let pkts2 = drain_opcodes(&rx);
    let (_, raid_cancel) = pkts2
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::RaidGroupOnly as u16)
        .expect("expected SMSG_RAID_GROUP_ONLY cancel");
    let mut rdr2 = WorldPacket::from_bytes(&raid_cancel[2..]);
    assert_eq!(rdr2.read_int32().unwrap(), 0);
    assert_eq!(rdr2.read_uint32().unwrap(), RAID_GROUP_ERR_NONE_LIKE_CPP);
}

#[test]
fn online_item_duration_soulbound_trade_and_offline_real_duration_match_cpp() {
    let (mut session, player_guid, rx) = make_in_world_session(233_002, 233_202);
    let short_guid = ObjectGuid::create_item(1, 233_601);
    let long_guid = ObjectGuid::create_item(1, 233_602);
    let trade_guid = ObjectGuid::create_item(1, 233_603);
    let real_exp_guid = ObjectGuid::create_item(1, 233_604);
    let real_surv_guid = ObjectGuid::create_item(1, 233_605);
    let looter_guid = ObjectGuid::create_player(1, 233_999);

    session
        .lifecycle_mut()
        .set_total_played_time_like_cpp(100 + BOP_TRADEABLE_DURATION_SECS + 10);

    let _ = session
        .core_mut()
        .mutate_canonical_player_like_cpp(|player| {
            let short_item = mk_item(
                short_guid,
                player_guid,
                SHORT_DUR_ITEM_ENTRY,
                INVENTORY_SLOT_ITEM_START,
                2,
            );
            let long_item = mk_item(
                long_guid,
                player_guid,
                LONG_DUR_ITEM_ENTRY,
                INVENTORY_SLOT_ITEM_START + 1,
                100,
            );
            let mut trade_item = mk_item(
                trade_guid,
                player_guid,
                TRADEABLE_ITEM_ENTRY,
                INVENTORY_SLOT_ITEM_START + 2,
                0,
            );
            trade_item.set_create_played_time(100);
            trade_item.set_soulbound_tradeable([player_guid, looter_guid]);

            let _ = player.add_item_durations(&short_item);
            let _ = player.add_item_durations(&long_item);
            player.add_tradeable_item(&trade_item);

            store_backpack_item(player, INVENTORY_SLOT_ITEM_START, short_item);
            store_backpack_item(player, INVENTORY_SLOT_ITEM_START + 1, long_item);
            store_backpack_item(player, INVENTORY_SLOT_ITEM_START + 2, trade_item);
        });

    // Online tick: 2_500ms -> 2s elapsed, 500ms remainder preserved.
    let tick_out = tick_player_item_durations_and_soulbound_trade_like_cpp(&mut session, 2_500);
    assert_eq!(tick_out.expired_items, 1);
    assert_eq!(tick_out.expired_trade_timers, 1);
    assert!(tick_out.time_updates_sent >= 1);

    let pkts = drain_opcodes(&rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::ItemTimeUpdate as u16),
        "expected SMSG_ITEM_TIME_UPDATE for surviving duration item"
    );

    let (short_gone, long_rem, trade_still_bop, accum_rem) = session
        .core()
        .with_owned_player_like_cpp(|p| {
            let objs = p.inventory_runtime_like_cpp().item_objects();
            (
                !objs.contains_key(&short_guid),
                objs.get(&long_guid).map(|i| i.data().expiration),
                objs.get(&trade_guid).is_some_and(Item::is_bop_tradeable),
                p.gameplay_state().item_duration_accum_ms_like_cpp,
            )
        })
        .unwrap();
    assert!(short_gone, "expired 2s item must be destroyed");
    assert_eq!(long_rem, Some(98));
    assert!(
        !trade_still_bop,
        "expired soulbound trade item must clear BOP_TRADEABLE"
    );
    assert_eq!(accum_rem, 500, "sub-second ms remainder must be preserved");

    // Offline REAL_DURATION login test: verify logout_time propagation & pruning of expired REAL_DURATION item.
    let _ = session
        .core_mut()
        .mutate_canonical_player_like_cpp(|player| {
            let _ = player.apply_offline_xp_rest_bonus_like_cpp(1_000, 1_500, 1.0, false, false);
            assert_eq!(
                player.gameplay_state().login_logout_time_secs_like_cpp,
                1_000
            );

            for (slot, guid, entry, dur) in [
                (
                    INVENTORY_SLOT_ITEM_START + 3,
                    real_exp_guid,
                    REAL_DUR_EXPIRED_ENTRY,
                    300_u32,
                ),
                (
                    INVENTORY_SLOT_ITEM_START + 4,
                    real_surv_guid,
                    REAL_DUR_SURVIVE_ENTRY,
                    900_u32,
                ),
            ] {
                let item = mk_item(guid, player_guid, entry, slot, dur);
                let _ = player.add_item_durations(&item);
                store_backpack_item(player, slot, item);
            }
        });

    let mut visible_items = [(0i32, 0u16, 0u16); 19];
    let mut inv_slots = [ObjectGuid::EMPTY; 141];
    inv_slots[usize::from(INVENTORY_SLOT_ITEM_START + 3)] = real_exp_guid;
    inv_slots[usize::from(INVENTORY_SLOT_ITEM_START + 4)] = real_surv_guid;
    let mut item_creates = vec![
        mk_item_create_data(real_exp_guid, REAL_DUR_EXPIRED_ENTRY, player_guid),
        mk_item_create_data(real_surv_guid, REAL_DUR_SURVIVE_ENTRY, player_guid),
    ];
    let mut loaded_eq = Vec::new();
    let mut loaded_time_updates = vec![
        wow_entities::PlayerItemTimeUpdate {
            item_guid: real_exp_guid,
            expiration: 300,
        },
        wow_entities::PlayerItemTimeUpdate {
            item_guid: real_surv_guid,
            expiration: 900,
        },
        wow_entities::PlayerItemTimeUpdate {
            item_guid: long_guid,
            expiration: 98,
        },
    ];
    let mut loaded_ench_updates = Vec::new();

    let delete_req = apply_offline_real_duration_on_login_like_cpp(
        &mut session,
        player_guid,
        500,
        &mut visible_items,
        &mut inv_slots,
        &mut item_creates,
        &mut loaded_eq,
        &mut loaded_time_updates,
        &mut loaded_ench_updates,
    );
    assert!(
        matches!(
            delete_req,
            Some(PlayerInventoryPersistenceRequestLikeCpp::GraphDestroy(_))
        ),
        "expected DB GraphDestroy persistence request for offline-expired REAL_DURATION item"
    );
    assert!(inv_slots[usize::from(INVENTORY_SLOT_ITEM_START + 3)].is_empty());
    assert_eq!(
        inv_slots[usize::from(INVENTORY_SLOT_ITEM_START + 4)],
        real_surv_guid
    );
    assert_eq!(item_creates.len(), 1);
    assert_eq!(item_creates[0].item_guid, real_surv_guid);
    assert!(
        loaded_time_updates
            .iter()
            .all(|u| u.item_guid != real_exp_guid)
    );
    assert!(
        loaded_time_updates
            .iter()
            .any(|u| u.item_guid == real_surv_guid && u.expiration == 400)
    );
    assert!(
        loaded_time_updates
            .iter()
            .any(|u| u.item_guid == long_guid && u.expiration == 98),
        "non-REAL_DURATION item must not tick offline"
    );
}
