// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.209 end-to-end integration tests:
//! Live Guild Bank Vault protocol (`SMSG_GUILD_BANK_QUERY_RESULTS`,
//! `SMSG_GUILD_BANK_LOG_QUERY_RESULTS`, `SMSG_GUILD_BANK_TEXT_QUERY_RESULT`,
//! `SMSG_GUILD_EVENT_TAB_MODIFIED`, `SMSG_GUILD_EVENT_TAB_TEXT_CHANGED`,
//! `SMSG_GUILD_EVENT_BANK_CONTENTS_CHANGED`, `SMSG_GUILD_MEMBER_DAILY_RESET`),
//! COMMIT-fenced tab buy/update/text & gold/item transfers, soulbound checks,
//! enchant/gem metadata preservation, 2-way inventory<->vault swaps, vault<->vault
//! split/merge/swap, daily limits, and periodic daily withdrawal reset.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::item::{EnchantmentSlot, ItemFieldFlags};
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore};
use wow_entities::{
    GAMEOBJECT_TYPE_GUILD_BANK, GameObject, INVENTORY_SLOT_ITEM_START, Item, MapObjectRecord,
    NULL_SLOT, Player, PlayerInventoryItem, SocketedGem,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::WorldPacket;
use wow_persistence::{
    GuildBankEventLogPersistRowLikeCpp, GuildCreatePersistRequestLikeCpp,
    GuildEventLogPersistRowLikeCpp, GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp,
    GuildRankPersistRowLikeCpp, LoadedGuildSnapshotLikeCpp,
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
    PersistenceFutureLikeCpp,
};
use wow_social::guild::{
    GUILD_BANK_MAX_TABS, GuildBankTabRight, GuildMemberSeed, GuildRegistry, bank_rights,
    rank_rights,
};
use wow_world::build_periodic_quest_reset_hook_with_guild_persistence_like_cpp;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_test_support::map_objects::shared_map_manager;

#[derive(Default)]
struct RecordingGuildPort {
    outcome: Mutex<Option<GuildPersistenceOutcomeLikeCpp>>,
    tab_buys: Mutex<Vec<(u64, u8)>>,
    tab_updates: Mutex<Vec<(u64, u8, String, String)>>,
    tab_texts: Mutex<Vec<(u64, u8, String)>>,
    money_writes: Mutex<Vec<(u64, u64, Option<(u64, u64)>)>>,
    item_writes: Mutex<Vec<(u64, u8, u8, Option<u64>)>>,
    daily_resets: AtomicUsize,
}

impl RecordingGuildPort {
    fn set_outcome(&self, outcome: GuildPersistenceOutcomeLikeCpp) {
        *self.outcome.lock().unwrap() = Some(outcome);
    }

    fn current_outcome(&self) -> GuildPersistenceOutcomeLikeCpp {
        self.outcome
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(GuildPersistenceOutcomeLikeCpp::Committed)
    }
}

impl GuildPersistencePortLikeCpp for RecordingGuildPort {
    fn load_all_guilds_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedGuildSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedGuildSnapshotLikeCpp::default()) })
    }
    fn create_guild_like_cpp(
        &self,
        _: GuildCreatePersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn disband_guild_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn add_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn remove_member_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_member_rank_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_leader_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: u8,
        _: u64,
        _: u8,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_motd_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_info_text_like_cpp(
        &self,
        _: u64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_member_note_like_cpp(
        &self,
        _: u64,
        _: String,
        _: bool,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn add_rank_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn delete_rank_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn shift_rank_orders_like_cpp(
        &self,
        _: u64,
        _: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_rank_permissions_like_cpp(
        &self,
        _: u64,
        _: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        let out = self.current_outcome();
        Box::pin(async move { out })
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
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn buy_guild_bank_tab_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.tab_buys.lock().unwrap().push((guild_id, tab_id));
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_guild_bank_tab_info_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        name: String,
        icon: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.tab_updates
            .lock()
            .unwrap()
            .push((guild_id, tab_id, name, icon));
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_guild_bank_tab_text_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        text: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.tab_texts
            .lock()
            .unwrap()
            .push((guild_id, tab_id, text));
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn update_guild_bank_money_like_cpp(
        &self,
        guild_id: u64,
        new_bank_money: u64,
        member_withdraw_money: Option<(u64, u64)>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.money_writes
            .lock()
            .unwrap()
            .push((guild_id, new_bank_money, member_withdraw_money));
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn upsert_guild_bank_item_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        slot_id: u8,
        item_guid_low: Option<u64>,
        _: Option<(u64, [u32; 8])>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.item_writes
            .lock()
            .unwrap()
            .push((guild_id, tab_id, slot_id, item_guid_low));
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
    fn reset_guild_member_withdrawals_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.daily_resets.fetch_add(1, Ordering::SeqCst);
        let out = self.current_outcome();
        Box::pin(async move { out })
    }
}

struct NoopQuestResetPort;
impl PeriodicQuestResetPersistencePortLikeCpp for NoopQuestResetPort {
    fn reset_daily_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
    fn reset_weekly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
    fn reset_monthly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
}

fn sparse_template(max_stack: i32) -> ItemSparseTemplateEntry {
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

fn spawn_guild_bank_go(
    canonical: &SharedCanonicalMapManager,
    map_id: u32,
    go_guid: ObjectGuid,
    pos: Position,
) {
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(go_guid);
    go.world_mut().object_mut().set_entry(187_299);
    go.world_mut().set_map(map_id, 0).unwrap();
    go.world_mut().relocate(pos);
    go.set_go_type(GAMEOBJECT_TYPE_GUILD_BANK as u8);
    go.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    if guard.find_map(map_id, 0).is_none() {
        guard.create_map_entry(map_id, 0, 0, ManagedMapKind::World);
    }
    guard
        .find_map_mut(map_id, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn spawn_player_session(
    canonical: &SharedCanonicalMapManager,
    player_registry: &Arc<PlayerRegistry>,
    guild_registry: &Arc<GuildRegistry>,
    guild_port: &Arc<RecordingGuildPort>,
    item_store: &Arc<ItemStore>,
    item_stats: &Arc<ItemStatsStore>,
    map_id: u16,
    guid: ObjectGuid,
    name: &str,
    guild_id: u64,
    money: u64,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let handle = {
        let mut guard = canonical.lock().unwrap();
        if guard.find_map(u32::from(map_id), 0).is_none() {
            guard.create_map_entry(u32::from(map_id), 0, 0, ManagedMapKind::World);
        }
        let mut p = Box::new(Player::new(Some(guid.counter() as u64), false));
        p.unit_mut().world_mut().object_mut().create(guid);
        p.unit_mut().world_mut().set_name(name);
        p.unit_mut().set_race(1);
        p.unit_mut().set_class(1);
        p.unit_mut().set_level(80);
        p.unit_mut().set_death_state(DeathState::Alive);
        p.set_guild_id_like_cpp(guild_id);
        p.set_money(money);
        let h = guard.install_detached_player_like_cpp(p).unwrap();
        guard
            .attach_player_like_cpp(h, MapKey::new(u32::from(map_id), 0), pos)
            .unwrap();
        h
    };
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut s = WorldSession::new(
        guid.counter() as u32,
        name.to_owned(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    s.set_canonical_map_manager(Arc::clone(canonical));
    s.set_player_registry(Arc::clone(player_registry));
    s.set_item_store(Arc::clone(item_store));
    s.set_item_stats_store(Arc::clone(item_stats));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut s);
        core.install_realm_send_channel_for_test(realm_tx.clone());
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.directory.guild_registry = Some(Arc::clone(guild_registry));
        core.directory.guild_persistence =
            Some(Arc::clone(guild_port) as Arc<dyn GuildPersistencePortLikeCpp>);
    }
    s.set_state(SessionState::LoggedIn);
    player_registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                1,
                1,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: s.session_command_tx(),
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
    (s, send_rx, realm_rx)
}

fn add_backpack_item(
    canonical: &SharedCanonicalMapManager,
    map_id: u32,
    player_guid: ObjectGuid,
    slot: u8,
    db_guid: i64,
    entry: u32,
    count: u32,
    soulbound: bool,
    enchant_id: i32,
    gem_item_id: i32,
) -> ObjectGuid {
    let item_guid = ObjectGuid::create_item(1, db_guid);
    let mut item = Item::new(0);
    item.object_mut().create(item_guid);
    item.object_mut().set_entry(entry);
    item.set_owner_guid(player_guid);
    item.set_contained_in(player_guid);
    item.set_slot(slot);
    item.set_count(count);
    if soulbound {
        item.replace_all_item_flags(ItemFieldFlags::SOULBOUND);
    }
    if enchant_id != 0 {
        item.set_enchantment(EnchantmentSlot::EnhancementPermanent, enchant_id, 0, 0);
    }
    if gem_item_id != 0 {
        let mut gems = vec![SocketedGem::default(); 3];
        gems[0].item_id = gem_item_id;
        item.set_gems(gems);
    }
    let mut guard = canonical.lock().unwrap();
    let map = guard.find_map_mut(map_id, 0).unwrap().map_mut();
    let player = map.get_typed_player_mut(player_guid).unwrap();
    let inv = player.inventory_runtime_mut_like_cpp();
    inv.store_item_object_like_cpp(item);
    inv.store_item_in_slot_like_cpp(
        slot,
        PlayerInventoryItem {
            guid: item_guid,
            entry_id: entry,
            db_guid: db_guid as u64,
            inventory_type: None,
        },
    );
    item_guid
}

fn player_money(canonical: &SharedCanonicalMapManager, map_id: u32, guid: ObjectGuid) -> u64 {
    canonical
        .lock()
        .unwrap()
        .find_map(map_id, 0)
        .unwrap()
        .map()
        .get_typed_player(guid)
        .unwrap()
        .money()
}

async fn dispatch(session: &mut WorldSession, op: ClientOpcodes, mut pkt: WorldPacket) {
    pkt.reset_read();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == op)
        .unwrap_or_else(|| panic!("missing handler for {op:?}"));
    let hc = SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &hc, pkt).await;
}

fn drain(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn seed(low: i64, name: &str) -> GuildMemberSeed {
    GuildMemberSeed {
        guid: ObjectGuid::create_player(1, low),
        account_id: low as u32,
        name: name.to_owned(),
        level: 80,
        class_id: 1,
        race_id: 1,
        gender: 0,
        area_id: 4395,
        online: true,
        now_unix: 1_700_000_000,
    }
}

#[tokio::test]
async fn p2_209_guild_bank_tabs_money_items_swaps_logs_commit_fences_and_daily_reset() {
    const MAP_ID: u16 = 571;
    const ITEM_SARONITE: u32 = 36_909;
    const ITEM_FLASK: u32 = 46_377;
    const ITEM_SOULBOUND_SWORD: u32 = 49_623;

    let canonical = shared_map_manager();
    let player_reg = Arc::new(PlayerRegistry::default());
    let guild_reg = Arc::new(GuildRegistry::new());
    let guild_port = Arc::new(RecordingGuildPort::default());

    let item_store = Arc::new(ItemStore::from_records([
        ItemRecord {
            id: ITEM_SARONITE,
            class_id: 7,
            subclass_id: 7,
            material: 0,
            inventory_type: 0,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
        ItemRecord {
            id: ITEM_FLASK,
            class_id: 0,
            subclass_id: 5,
            material: 0,
            inventory_type: 0,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
        ItemRecord {
            id: ITEM_SOULBOUND_SWORD,
            class_id: 2,
            subclass_id: 8,
            material: 1,
            inventory_type: 17,
            sheathe_type: 1,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
    ]));
    let item_stats = Arc::new(ItemStatsStore::from_sparse_templates([
        (ITEM_SARONITE, sparse_template(20)),
        (ITEM_FLASK, sparse_template(20)),
        (ITEM_SOULBOUND_SWORD, sparse_template(1)),
    ]));

    let banker =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, MAP_ID, 0, 187_299, 209_001);
    let pos = Position::new(5800.0, 620.0, 650.0, 0.0);
    spawn_guild_bank_go(&canonical, u32::from(MAP_ID), banker, pos);

    let gm_guid = ObjectGuid::create_player(1, 209_101);
    let member_guid = ObjectGuid::create_player(1, 209_102);

    let guild = guild_reg
        .create_guild(
            "Silver Covenant",
            seed(209_101, "GuildMaster"),
            1_700_000_000,
        )
        .unwrap();
    guild_reg
        .invite_member(gm_guid, member_guid, "Initiate", true, 1_700_000_001)
        .unwrap();
    guild_reg.accept_invite(seed(209_102, "Initiate")).unwrap();
    // Grant rank 4 limited vault rights: VIEW + DEPOSIT + 1 withdraw/day on tab 0, 50g/day gold.
    {
        let mut tabs = [GuildBankTabRight::default(); GUILD_BANK_MAX_TABS];
        tabs[0] = GuildBankTabRight {
            flags: bank_rights::VIEW_TAB | bank_rights::DEPOSIT_ITEM,
            withdraw_item_limit: 1,
        };
        let _ = guild_reg.set_rank_permissions(
            gm_guid,
            4,
            "Initiate",
            rank_rights::GCHAT_LISTEN | rank_rights::GCHAT_SPEAK | rank_rights::WITHDRAW_GOLD,
            50_0000,
            tabs,
        );
    }

    let (mut gm, gm_send_rx, gm_realm_rx) = spawn_player_session(
        &canonical,
        &player_reg,
        &guild_reg,
        &guild_port,
        &item_store,
        &item_stats,
        MAP_ID,
        gm_guid,
        "GuildMaster",
        guild.id,
        5_000_000, // 500g
        pos,
    );
    let (mut member, member_send_rx, member_realm_rx) = spawn_player_session(
        &canonical,
        &player_reg,
        &guild_reg,
        &guild_port,
        &item_store,
        &item_stats,
        MAP_ID,
        member_guid,
        "Initiate",
        guild.id,
        100_000,
        pos,
    );

    // 1. COMMIT fence on GuildBankBuyTab: rollback must NOT deduct money or unlock tab!
    guild_port.set_outcome(GuildPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
        reason: "simulated db error".into(),
    });
    let mut buy0 = WorldPacket::new_empty();
    buy0.write_packed_guid(&banker);
    buy0.write_uint8(0);
    dispatch(&mut gm, ClientOpcodes::GuildBankBuyTab, buy0).await;
    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_tabs_count, 0);
    assert_eq!(
        player_money(&canonical, u32::from(MAP_ID), gm_guid),
        5_000_000
    );

    // Now commit buying tab 0 (100g) and tab 1 (250g).
    guild_port.set_outcome(GuildPersistenceOutcomeLikeCpp::Committed);
    for tab in [0u8, 1u8] {
        let mut p = WorldPacket::new_empty();
        p.write_packed_guid(&banker);
        p.write_uint8(tab);
        dispatch(&mut gm, ClientOpcodes::GuildBankBuyTab, p).await;
    }
    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_tabs_count, 2);
    // 500g - 100g - 250g = 150g (1_500_000 copper).
    assert_eq!(
        player_money(&canonical, u32::from(MAP_ID), gm_guid),
        1_500_000
    );
    let gm_realm_after_buy = drain(&gm_realm_rx);
    assert!(
        gm_realm_after_buy
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventTabAdded as u16),
        "buying bank tab must broadcast SMSG_GUILD_EVENT_TAB_ADDED"
    );
    let _ = drain(&gm_send_rx);
    let _ = drain(&member_realm_rx);

    // 2. GuildBankUpdateTab + GuildBankSetTabText + GuildBankTextQuery.
    let mut upd = WorldPacket::new_empty();
    upd.write_packed_guid(&banker);
    upd.write_uint8(0);
    upd.write_bits(9, 7);
    upd.write_bits(13, 9);
    upd.flush_bits();
    upd.write_string("Materials");
    upd.write_string("INV_Ore_01_IC");
    dispatch(&mut gm, ClientOpcodes::GuildBankUpdateTab, upd).await;
    let member_realm = drain(&member_realm_rx);
    assert!(
        member_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventTabModified as u16),
        "updating tab info must broadcast SMSG_GUILD_EVENT_TAB_MODIFIED to guildmates"
    );
    let _ = drain(&gm_realm_rx);

    let mut set_txt = WorldPacket::new_empty();
    set_txt.write_int32(0);
    set_txt.write_bits(13, 14);
    set_txt.flush_bits();
    set_txt.write_string("Raid reagents");
    dispatch(&mut gm, ClientOpcodes::GuildBankSetTabText, set_txt).await;
    let gm_txt_pkts = drain(&gm_realm_rx);
    assert!(
        gm_txt_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventTabTextChanged as u16)
    );
    assert!(
        gm_txt_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildBankTextQueryResult as u16)
    );
    let _ = drain(&member_realm_rx);

    let mut qry_txt = WorldPacket::new_empty();
    qry_txt.write_int32(0);
    dispatch(&mut member, ClientOpcodes::GuildBankTextQuery, qry_txt).await;
    let txt_res = drain(&member_realm_rx);
    assert!(
        txt_res
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildBankTextQueryResult as u16)
    );

    // 3. COMMIT-fenced Gold Deposit + Withdraw + Daily Cap + Rollback.
    let mut dep_money = WorldPacket::new_empty();
    dep_money.write_packed_guid(&banker);
    dep_money.write_uint64(1_000_000); // 100g
    dispatch(&mut gm, ClientOpcodes::GuildBankDepositMoney, dep_money).await;
    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_money, 1_000_000);
    assert_eq!(
        player_money(&canonical, u32::from(MAP_ID), gm_guid),
        500_000
    );
    assert!(
        drain(&member_realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventBankMoneyChanged as u16)
    );
    let _ = drain(&gm_realm_rx);
    let _ = drain(&gm_send_rx);

    // Member withdraws 40g (within 50g daily limit) -> succeeds + sends RemainingWithdrawMoney.
    let mut w_ok = WorldPacket::new_empty();
    w_ok.write_packed_guid(&banker);
    w_ok.write_uint64(400_000);
    dispatch(&mut member, ClientOpcodes::GuildBankWithdrawMoney, w_ok).await;
    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_money, 600_000);
    assert_eq!(
        player_money(&canonical, u32::from(MAP_ID), member_guid),
        500_000
    );
    let w_pkts = drain(&member_realm_rx);
    assert!(
        w_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildBankRemainingWithdrawMoney as u16)
    );
    // Second withdraw of 20g exceeds remaining 10g daily cap -> blocked!
    let mut w_over = WorldPacket::new_empty();
    w_over.write_packed_guid(&banker);
    w_over.write_uint64(200_000);
    dispatch(&mut member, ClientOpcodes::GuildBankWithdrawMoney, w_over).await;
    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_money, 600_000);
    let _ = drain(&gm_realm_rx);
    let _ = drain(&member_send_rx);

    // 4. Item Transfers: Soulbound rejection + Enchanted/Gemmed Deposit + Query Results.
    let bp0 = INVENTORY_SLOT_ITEM_START;
    let bp1 = INVENTORY_SLOT_ITEM_START + 1;
    let bp2 = INVENTORY_SLOT_ITEM_START + 2;
    add_backpack_item(
        &canonical,
        u32::from(MAP_ID),
        gm_guid,
        bp0,
        90_001,
        ITEM_SOULBOUND_SWORD,
        1,
        true,
        0,
        0,
    );
    let mut dep_sb = WorldPacket::new_empty();
    dep_sb.write_packed_guid(&banker);
    dep_sb.write_uint8(0);
    dep_sb.write_uint8(NULL_SLOT);
    dep_sb.write_uint8(bp0);
    dep_sb.write_bit(false);
    dep_sb.flush_bits();
    dispatch(&mut gm, ClientOpcodes::AutoGuildBankItem, dep_sb).await;
    assert!(
        drain(&gm_realm_rx).iter().any(|(op, body)| {
            *op == ServerOpcodes::InventoryChangeFailure as u16
                && body.first().copied()
                    == Some(wow_constants::InventoryResult::DropBoundItem as u8)
        }),
        "soulbound items must be rejected from Guild Bank deposit with DropBoundItem"
    );
    assert!(
        guild_reg.get_by_id(guild.id).unwrap().bank_tabs[0]
            .slots
            .is_empty()
    );

    // Deposit stack of 10 Saronite Ore (enchant 3789, gem 40111) into tab 0 slot 0.
    add_backpack_item(
        &canonical,
        u32::from(MAP_ID),
        gm_guid,
        bp1,
        90_002,
        ITEM_SARONITE,
        10,
        false,
        3789,
        40_111,
    );
    let mut dep_ore = WorldPacket::new_empty();
    dep_ore.write_packed_guid(&banker);
    dep_ore.write_uint8(0);
    dep_ore.write_uint8(NULL_SLOT);
    dep_ore.write_uint8(bp1);
    dep_ore.write_bit(false);
    dep_ore.flush_bits();
    dispatch(&mut gm, ClientOpcodes::AutoGuildBankItem, dep_ore).await;
    {
        let g = guild_reg.get_by_id(guild.id).unwrap();
        let vaulted = g.bank_tabs[0]
            .slots
            .get(&0)
            .expect("ore deposited in slot 0");
        assert_eq!(vaulted.item_entry, ITEM_SARONITE);
        assert_eq!(vaulted.count, 10);
        let meta = &g.bank_tabs[0].slot_metadata[&0];
        assert_eq!(meta.enchantment_id, 3789);
        assert_eq!(meta.gems, vec![(0, 40_111)]);
    }
    let after_dep = drain(&gm_realm_rx);
    assert!(
        after_dep
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildBankQueryResults as u16)
    );
    assert!(
        after_dep
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventBankContentsChanged as u16)
    );
    let _ = drain(&member_realm_rx);
    let _ = drain(&gm_send_rx);

    // 5. Vault <-> Vault: Split 4 from tab 0 slot 0 -> tab 1 slot 3, COMMIT-fenced!
    guild_port.set_outcome(GuildPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
        reason: "lost connection on commit".into(),
    });
    let mut split_fail = WorldPacket::new_empty();
    split_fail.write_packed_guid(&banker);
    split_fail.write_uint8(0);
    split_fail.write_uint8(0);
    split_fail.write_uint8(1);
    split_fail.write_uint8(3);
    split_fail.write_uint32(4);
    dispatch(&mut gm, ClientOpcodes::SplitGuildBankItem, split_fail).await;
    assert_eq!(
        guild_reg.get_by_id(guild.id).unwrap().bank_tabs[0].slots[&0].count,
        10
    );
    assert!(
        guild_reg.get_by_id(guild.id).unwrap().bank_tabs[1]
            .slots
            .is_empty()
    );

    guild_port.set_outcome(GuildPersistenceOutcomeLikeCpp::Committed);
    let mut split_ok = WorldPacket::new_empty();
    split_ok.write_packed_guid(&banker);
    split_ok.write_uint8(0);
    split_ok.write_uint8(0);
    split_ok.write_uint8(1);
    split_ok.write_uint8(3);
    split_ok.write_uint32(4);
    dispatch(&mut gm, ClientOpcodes::SplitGuildBankItem, split_ok).await;
    {
        let g = guild_reg.get_by_id(guild.id).unwrap();
        assert_eq!(g.bank_tabs[0].slots[&0].count, 6);
        assert_eq!(g.bank_tabs[1].slots[&3].count, 4);
        assert_eq!(g.bank_tabs[1].slot_metadata[&3].enchantment_id, 3789);
    }
    let _ = drain(&gm_realm_rx);
    let _ = drain(&member_realm_rx);

    // 6. 2-way SwapItemWithGuildBankItem: swap tab 0 slot 0 (6 Saronite) with backpack slot bp2 (2 Flasks).
    add_backpack_item(
        &canonical,
        u32::from(MAP_ID),
        gm_guid,
        bp2,
        90_003,
        ITEM_FLASK,
        2,
        false,
        0,
        0,
    );
    let mut swap_pkt = WorldPacket::new_empty();
    swap_pkt.write_packed_guid(&banker);
    swap_pkt.write_uint8(0);
    swap_pkt.write_uint8(0);
    swap_pkt.write_uint8(bp2);
    swap_pkt.write_bit(false);
    swap_pkt.flush_bits();
    dispatch(&mut gm, ClientOpcodes::SwapItemWithGuildBankItem, swap_pkt).await;
    {
        let g = guild_reg.get_by_id(guild.id).unwrap();
        assert_eq!(g.bank_tabs[0].slots[&0].item_entry, ITEM_FLASK);
        assert_eq!(g.bank_tabs[0].slots[&0].count, 2);
    }
    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(u32::from(MAP_ID), 0)
            .unwrap()
            .map()
            .get_typed_player(gm_guid)
            .unwrap();
        let inv = p.inventory_runtime_like_cpp();
        let rec = inv.inventory_items().get(&bp2).expect("swapped ore in bp2");
        assert_eq!(rec.entry_id, ITEM_SARONITE);
        let obj = inv.item_objects().get(&rec.guid).unwrap();
        assert_eq!(obj.count(), 6);
        assert_eq!(
            obj.data().enchantments[EnchantmentSlot::EnhancementPermanent as usize].id,
            3789
        );
        assert_eq!(obj.data().gems[0].item_id, 40_111);
    }
    let _ = drain(&gm_send_rx);
    let _ = drain(&gm_realm_rx);
    let _ = drain(&member_realm_rx);

    // 7. Member withdraws 1 item via AutoStoreGuildBankItem -> enforces 1/day limit!
    let mut w_item = WorldPacket::new_empty();
    w_item.write_packed_guid(&banker);
    w_item.write_uint8(0);
    w_item.write_uint8(0);
    dispatch(&mut member, ClientOpcodes::AutoStoreGuildBankItem, w_item).await;
    assert!(
        guild_reg.get_by_id(guild.id).unwrap().bank_tabs[0]
            .slots
            .is_empty()
    );
    assert_eq!(
        guild_reg
            .get_by_id(guild.id)
            .unwrap()
            .member_remaining_tab_slots_like_cpp(&member_guid, 0),
        0
    );
    let _ = drain(&member_realm_rx);
    let _ = drain(&member_send_rx);

    // 8. GuildBankActivate + GuildBankLogQuery (tab 0 items & tab 8 money).
    let mut act = WorldPacket::new_empty();
    act.write_packed_guid(&banker);
    act.write_bit(true);
    act.flush_bits();
    dispatch(&mut gm, ClientOpcodes::GuildBankActivate, act).await;
    assert!(
        drain(&gm_realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildBankQueryResults as u16)
    );

    for tab in [0i32, GUILD_BANK_MAX_TABS as i32] {
        let mut lq = WorldPacket::new_empty();
        lq.write_int32(tab);
        dispatch(&mut gm, ClientOpcodes::GuildBankLogQuery, lq).await;
    }
    let log_pkts: Vec<_> = drain(&gm_realm_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::GuildBankLogQueryResults as u16)
        .collect();
    assert_eq!(
        log_pkts.len(),
        2,
        "must emit log query results for tab 0 and money tab 8"
    );

    // 9. Periodic daily reset hook persists reset_guild_member_withdrawals_like_cpp,
    //    resets daily counters, and emits SMSG_GUILD_MEMBER_DAILY_RESET (0x29E5).
    let mut hook = build_periodic_quest_reset_hook_with_guild_persistence_like_cpp(
        Arc::clone(&canonical),
        Arc::new(NoopQuestResetPort),
        3,
        3,
        Some(Arc::clone(&guild_reg)),
        Some(Arc::clone(&guild_port) as Arc<dyn GuildPersistencePortLikeCpp>),
        None,
        None,
    );
    let far_future = wow_core::GameTime::now().as_secs() as i64 + 200_000;
    let delivered = hook(far_future, vec![gm_guid, member_guid]).await;
    assert_eq!(guild_port.daily_resets.load(Ordering::SeqCst), 1);
    assert_eq!(
        guild_reg
            .get_by_id(guild.id)
            .unwrap()
            .member_remaining_tab_slots_like_cpp(&member_guid, 0),
        1,
        "daily reset must restore member tab withdrawal allowance"
    );
    assert_eq!(
        guild_reg
            .get_by_id(guild.id)
            .unwrap()
            .member_remaining_money_like_cpp(&member_guid),
        50_0000,
        "daily reset must restore member daily gold withdrawal allowance"
    );
    let reset_pkts_count = delivered
        .iter()
        .filter(|(_, raw)| {
            raw.len() >= 2
                && u16::from_le_bytes([raw[0], raw[1]])
                    == ServerOpcodes::GuildMemberDailyReset as u16
        })
        .count();
    assert_eq!(
        reset_pkts_count, 2,
        "daily reset must emit SMSG_GUILD_MEMBER_DAILY_RESET to both online guild members"
    );
}
