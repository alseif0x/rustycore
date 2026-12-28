// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for WotLK 3.4.3.54261 overworld
//! `GROUP_LOOT` party kills, `SMSG_START_LOOT_ROLL (0x261D)` 3-slot
//! `LootRollIneligibleReason` encoding, `CMSG_LOOT_ROLL` after
//! `CMSG_LOOT_RELEASE` / cache eviction, duplicate-vote guarding, and local &
//! remote winner backpack storage (`SMSG_LOOT_ROLL_WON` + `UpdateObject` +
//! `SMSG_ITEM_PUSH_RESULT`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{
    ClientOpcodes, DeathState, InventoryType, ItemBondingType, ItemClass, ItemQuality,
    ServerOpcodes,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    ItemRandomPropertyTemplateEntry, ItemRecord, ItemSparseTemplateEntry, ItemStatsStore,
    ItemStore, MapEntry, MapStore,
};
use wow_entities::{Creature, INVENTORY_SLOT_ITEM_START, MapObjectRecord, Player};
use wow_loot::{
    LOOT_METHOD_GROUP_LIKE_CPP, LootStore, LootStoreItem, LootStoreKind, LootStores,
    LootTemplateRow, ROLL_VOTE_GREED_LIKE_CPP, ROLL_VOTE_NEED_LIKE_CPP, ROLL_VOTE_PASS_LIKE_CPP,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerInventoryPersistencePortLikeCpp,
    PlayerInventoryPersistenceRequestLikeCpp,
};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{OwnedLootAuthorityLookupOutcomeLikeCpp, SessionHubHostLikeCpp};
use wow_world_loot_ops::{
    LootSessionHostLikeCpp, ensure_represented_creature_kill_loot_like_cpp,
    represented_owned_loot_authority_outcome_like_cpp,
};

const LOOT_MODE_DEFAULT: u16 = 1;
const COMMON_ITEM_ID: u32 = 85_101;
const UNCOMMON_ITEM_ID: u32 = 85_102;

struct AcceptInventoryPersistencePort;

impl PlayerInventoryPersistencePortLikeCpp for AcceptInventoryPersistencePort {
    fn persist_inventory_mutation_like_cpp(
        &self,
        _request: PlayerInventoryPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

fn item_record(id: u32) -> ItemRecord {
    ItemRecord {
        id,
        class_id: ItemClass::Armor as u8,
        subclass_id: 0,
        material: 0,
        inventory_type: InventoryType::Chest as i8,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn sparse_template() -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0, 0, 0, 0],
        bag_family: 0,
        start_quest_id: 0,
        stackable: 1,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 10,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 1.0,
        price_random_value: 1.0,
        max_durability: 0,
        other_faction_item_id: 0,
        content_tuning_id: 0,
        player_level_to_item_level_curve_id: 0,
        limit_category: 0,
        instance_bound: 0,
        zone_bound: [0, 0],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: ItemBondingType::None as u8,
        container_slots: 0,
        inventory_type: InventoryType::Chest as i8,
    }
}

fn loot_unit_packet(unit: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&unit);
    pkt.reset_read();
    pkt
}

fn loot_release_packet(unit: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&unit);
    pkt.reset_read();
    pkt
}

fn loot_roll_packet(loot_obj: ObjectGuid, loot_list_id: u8, roll_type: u8) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&loot_obj);
    pkt.write_uint8(loot_list_id);
    pkt.write_uint8(roll_type);
    pkt.reset_read();
    pkt
}

async fn dispatch_opcode(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .unwrap_or_else(|| panic!("{opcode:?} must be registered"));
    (entry.handler)(session, catalogs, pkt).await;
}

fn recv_packet_with_opcode(rx: &flume::Receiver<Vec<u8>>, expected: ServerOpcodes) -> WorldPacket {
    while let Ok(raw) = rx.try_recv() {
        let mut pkt = WorldPacket::from_bytes(&raw);
        if pkt.server_opcode() == Some(expected) {
            pkt.skip_opcode();
            return pkt;
        }
    }
    panic!("expected {expected:?} packet");
}

#[allow(clippy::too_many_arguments)]
fn spawn_party_session(
    manager: &SharedCanonicalMapManager,
    player_registry: &Arc<PlayerRegistry>,
    group_registry: &Arc<GroupRegistry>,
    pending_invites: &Arc<PendingInvites>,
    map_store: &Arc<MapStore>,
    item_store: &Arc<ItemStore>,
    item_stats_store: &Arc<ItemStatsStore>,
    loot_stores: &Arc<LootStores>,
    account_id: u32,
    guid: ObjectGuid,
    name: &str,
    pos: Position,
    group_guid: u64,
    install_inventory_persistence: bool,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let mut player = Player::new(Some(guid.counter() as u64), false);
    {
        let unit = player.unit_mut();
        unit.world_mut().object_mut().create(guid);
        unit.world_mut().set_name(name);
        unit.world_mut().set_map(0, 0).unwrap();
        unit.world_mut().relocate(pos);
        unit.set_race(1);
        unit.set_class(1);
        unit.set_level(10);
        unit.set_max_health(100);
        unit.set_health(100);
        unit.set_death_state(DeathState::Alive);
        unit.world_mut().object_mut().add_to_world();
    }
    player.set_inventory_slot_count(16);
    player
        .inventory_runtime_mut_like_cpp()
        .set_equipment_inventory_authority_complete_like_cpp(true);
    player.set_currencies_loaded_like_cpp(true);

    let handle = {
        let mut mgr = manager.lock().unwrap();
        let handle = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
            .unwrap();
        handle
    };

    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        account_id,
        name.to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(manager));
    session.set_player_registry(Arc::clone(player_registry));
    session.set_group_registry(Arc::clone(group_registry), Arc::clone(pending_invites));
    session.set_map_store(Arc::clone(map_store));
    session.set_item_store(Arc::clone(item_store));
    session.set_item_stats_store(Arc::clone(item_stats_store));
    session.set_loot_stores(Arc::clone(loot_stores));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    if install_inventory_persistence {
        CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
            .set_player_inventory_persistence_port_like_cpp(Arc::new(
                AcceptInventoryPersistencePort,
            ));
    }
    session.set_state(SessionState::LoggedIn);
    assert!(CharacterLoginHostLikeCpp::set_owned_player_group_like_cpp(
        &mut session,
        Some((group_guid, 0)),
    ));

    player_registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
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
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 10,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: send_tx.clone(),
            realm_send_tx: send_tx,
            command_tx: session.session_command_tx(),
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

    (session, send_rx)
}

struct PartyLootRollFixture {
    manager: SharedCanonicalMapManager,
    catalogs: SessionHandlerCatalogsLikeCpp,
    leader: ObjectGuid,
    member: ObjectGuid,
    owner_guid: ObjectGuid,
    leader_session: WorldSession,
    leader_rx: flume::Receiver<Vec<u8>>,
    member_session: WorldSession,
    member_rx: flume::Receiver<Vec<u8>>,
}

impl PartyLootRollFixture {
    fn new(install_inventory_persistence: bool) -> Self {
        let leader = ObjectGuid::create_player(1, 542);
        let member = ObjectGuid::create_player(1, 577);
        let owner_guid =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9_501, 19_599);
        let loot_id = 95_001;

        let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);
            let mut creature = Creature::new(false);
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(owner_guid);
            creature.unit_mut().world_mut().set_map(0, 0).unwrap();
            creature
                .unit_mut()
                .world_mut()
                .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
            creature.unit_mut().world_mut().object_mut().add_to_world();
            creature.set_ai_identity_runtime(9_501, 10, 0, 0);
            creature.ai_ownership_mut().loot_id = loot_id;
            creature.ai_ownership_mut().gold_min = 5;
            creature.ai_ownership_mut().gold_max = 5;
            creature.set_tapped_by_player(leader, &[member]);
            creature.unit_mut().set_health(0);
            let _ = creature.set_death_state_runtime(DeathState::JustDied, 0);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
                .unwrap();
        }

        let player_registry = Arc::new(PlayerRegistry::new());
        assert!(player_registry.bind_canonical_map_manager(Arc::clone(&manager)));

        // Default GroupInfo::new uses WotLK 3.4.3 GROUP_LOOT (3) and threshold Uncommon (2).
        let group_registry = Arc::new(GroupRegistry::default());
        let pending_invites = Arc::new(PendingInvites::default());
        let mut group = GroupInfo::new(leader);
        assert_eq!(group.loot_method, LOOT_METHOD_GROUP_LIKE_CPP);
        assert_eq!(group.loot_threshold, 2);
        group.add_member(member);
        let group_guid = group.group_guid;
        group_registry.register_group_like_cpp(group_guid, group);

        let map_store = Arc::new(MapStore::from_entries([MapEntry {
            id: 0,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }]));
        let item_store = Arc::new(ItemStore::from_records([
            item_record(COMMON_ITEM_ID),
            item_record(UNCOMMON_ITEM_ID),
        ]));
        let item_stats_store = Arc::new(ItemStatsStore::from_sparse_and_random_property_templates(
            [
                (COMMON_ITEM_ID, sparse_template()),
                (UNCOMMON_ITEM_ID, sparse_template()),
            ],
            [
                (
                    COMMON_ITEM_ID,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 10,
                        quality: ItemQuality::Normal as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
                (
                    UNCOMMON_ITEM_ID,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 15,
                        quality: ItemQuality::Uncommon as i8,
                        inventory_type: InventoryType::Chest as i8,
                    },
                ),
            ],
        ));
        let mut creature_store = LootStore::for_kind_like_cpp(LootStoreKind::Creature);
        creature_store
            .load_rows_like_cpp(
                [COMMON_ITEM_ID, UNCOMMON_ITEM_ID].map(|item_id| LootTemplateRow {
                    entry: loot_id,
                    item: LootStoreItem {
                        item_id,
                        reference: 0,
                        chance: 100.0,
                        needs_quest: false,
                        loot_mode: LOOT_MODE_DEFAULT,
                        group_id: 0,
                        min_count: 1,
                        max_count: 1,
                    },
                }),
                |_| true,
            )
            .unwrap();
        let mut stores = LootStores::new();
        stores.insert(LootStoreKind::Creature, creature_store);
        let loot_stores = Arc::new(stores);

        let (leader_session, leader_rx) = spawn_party_session(
            &manager,
            &player_registry,
            &group_registry,
            &pending_invites,
            &map_store,
            &item_store,
            &item_stats_store,
            &loot_stores,
            101,
            leader,
            "Leader",
            Position::new(10.0, 10.0, 0.0, 0.0),
            group_guid,
            install_inventory_persistence,
        );
        let (member_session, member_rx) = spawn_party_session(
            &manager,
            &player_registry,
            &group_registry,
            &pending_invites,
            &map_store,
            &item_store,
            &item_stats_store,
            &loot_stores,
            102,
            member,
            "Member",
            Position::new(12.0, 10.0, 0.0, 0.0),
            group_guid,
            install_inventory_persistence,
        );

        Self {
            manager,
            catalogs: SessionHandlerCatalogsLikeCpp::default(),
            leader,
            member,
            owner_guid,
            leader_session,
            leader_rx,
            member_session,
            member_rx,
        }
    }

    async fn generate_kill_loot_and_start_roll(&mut self) -> (ObjectGuid, u8) {
        ensure_represented_creature_kill_loot_like_cpp(&mut self.leader_session, self.owner_guid)
            .await;

        let authority = match represented_owned_loot_authority_outcome_like_cpp(
            &mut self.leader_session,
            self.owner_guid,
        ) {
            OwnedLootAuthorityLookupOutcomeLikeCpp::Found(authority) => authority,
            other => panic!("expected canonical loot authority for creature, got {other:?}"),
        };
        assert!(authority.personal_snapshots_like_cpp().is_empty());
        let shared = authority
            .shared_snapshot_like_cpp()
            .expect("overworld classic GROUP_LOOT party kill must produce shared loot");
        assert_eq!(shared.loot.loot_method, LOOT_METHOD_GROUP_LIKE_CPP);
        assert_eq!(shared.loot.allowed_looters, vec![self.leader, self.member]);

        let common_entry = shared
            .loot
            .items
            .iter()
            .find(|entry| entry.item_id == COMMON_ITEM_ID)
            .expect("common item");
        assert!(common_entry.flags.under_threshold);
        assert!(!common_entry.flags.blocked);
        assert_eq!(common_entry.allowed_looters, vec![self.leader, self.member]);

        let uncommon_entry = shared
            .loot
            .items
            .iter()
            .find(|entry| entry.item_id == UNCOMMON_ITEM_ID)
            .expect("uncommon item");
        assert!(!uncommon_entry.flags.under_threshold);
        assert!(uncommon_entry.flags.blocked);
        assert_eq!(
            uncommon_entry.allowed_looters,
            vec![self.leader, self.member]
        );
        let loot_obj = shared.loot.loot_guid;
        let uncommon_list_id = uncommon_entry.loot_list_id;

        dispatch_opcode(
            &mut self.leader_session,
            &self.catalogs,
            ClientOpcodes::LootUnit,
            loot_unit_packet(self.owner_guid),
        )
        .await;

        (loot_obj, uncommon_list_id)
    }

    fn backpack_slot_and_count(&self, player_guid: ObjectGuid, item_id: u32) -> Option<(u8, u32)> {
        let mgr = self.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap();
        let player = map.map().get_typed_player(player_guid).unwrap();
        player
            .inventory_runtime_like_cpp()
            .item_objects()
            .values()
            .find(|item| item.object().entry() == item_id)
            .map(|item| (item.slot(), item.count()))
    }
}

#[tokio::test]
async fn overworld_party_kill_starts_group_loot_roll_and_resolves_winner_like_cpp() {
    let mut fx = PartyLootRollFixture::new(false);
    let (loot_obj, uncommon_list_id) = fx.generate_kill_loot_and_start_roll().await;

    let mut leader_start_roll =
        recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::StartLootRoll);
    assert_eq!(leader_start_roll.read_packed_guid().unwrap(), loot_obj);
    assert_eq!(leader_start_roll.read_int32().unwrap(), 0);
    assert_eq!(leader_start_roll.read_uint32().unwrap(), 60_000);
    assert_eq!(leader_start_roll.read_uint8().unwrap(), 0x07);
    assert_eq!(leader_start_roll.read_uint32().unwrap(), 0);
    assert_eq!(leader_start_roll.read_uint32().unwrap(), 0);
    assert_eq!(leader_start_roll.read_uint32().unwrap(), 0);
    assert_eq!(
        leader_start_roll.read_uint8().unwrap(),
        LOOT_METHOD_GROUP_LIKE_CPP
    );
    assert_eq!(leader_start_roll.read_int32().unwrap(), 0);
    assert_eq!(leader_start_roll.read_bits(2).unwrap(), 0);
    assert_eq!(leader_start_roll.read_bits(3).unwrap(), 1);
    assert!(leader_start_roll.read_bit().unwrap());
    assert_eq!(
        leader_start_roll.read_int32().unwrap(),
        UNCOMMON_ITEM_ID as i32
    );

    let mut member_start_roll =
        recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::StartLootRoll);
    assert_eq!(member_start_roll.read_packed_guid().unwrap(), loot_obj);

    // Leader votes Need; duplicate Need vote is ignored.
    dispatch_opcode(
        &mut fx.leader_session,
        &fx.catalogs,
        ClientOpcodes::LootRoll,
        loot_roll_packet(loot_obj, uncommon_list_id, ROLL_VOTE_NEED_LIKE_CPP),
    )
    .await;
    let _leader_need = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::LootRoll);
    let _member_need = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::LootRoll);
    dispatch_opcode(
        &mut fx.leader_session,
        &fx.catalogs,
        ClientOpcodes::LootRoll,
        loot_roll_packet(loot_obj, uncommon_list_id, ROLL_VOTE_NEED_LIKE_CPP),
    )
    .await;
    assert!(fx.leader_rx.try_recv().is_err());

    // Member remote Greed vote routes via PlayerRegistry and awards leader.
    dispatch_opcode(
        &mut fx.member_session,
        &fx.catalogs,
        ClientOpcodes::LootRoll,
        loot_roll_packet(loot_obj, uncommon_list_id, ROLL_VOTE_GREED_LIKE_CPP),
    )
    .await;
    fx.leader_session
        .process_pending_with_catalogs_like_cpp(&fx.catalogs)
        .await;

    let mut leader_won = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::LootRollWon);
    assert_eq!(leader_won.read_packed_guid().unwrap(), loot_obj);
    assert_eq!(leader_won.read_packed_guid().unwrap(), fx.leader);
    assert!((1..=100).contains(&leader_won.read_int32().unwrap()));
    assert_eq!(leader_won.read_uint8().unwrap(), ROLL_VOTE_NEED_LIKE_CPP);

    let mut member_won = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::LootRollWon);
    assert_eq!(member_won.read_packed_guid().unwrap(), loot_obj);
    assert_eq!(member_won.read_packed_guid().unwrap(), fx.leader);

    let loot_state = LootSessionHostLikeCpp::loot(&fx.leader_session);
    let finished_entry = loot_state
        .cached_loot_for_owner_like_cpp(fx.owner_guid)
        .unwrap()
        .items
        .iter()
        .find(|entry| entry.loot_list_id == uncommon_list_id)
        .unwrap();
    assert!(!finished_entry.flags.blocked);
    assert_eq!(finished_entry.roll_winner, fx.leader);
    assert!(
        loot_state
            .represented_loot_roll_like_cpp(loot_obj, uncommon_list_id)
            .is_none()
    );
}

#[tokio::test]
async fn loot_roll_after_loot_release_awards_item_to_winner_backpack_like_cpp() {
    let mut fx = PartyLootRollFixture::new(true);
    let (loot_obj, uncommon_list_id) = fx.generate_kill_loot_and_start_roll().await;

    let _leader_start = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::StartLootRoll);
    let _member_start = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::StartLootRoll);

    // Opener closes the corpse loot window while the 60s roll popup is still open.
    dispatch_opcode(
        &mut fx.leader_session,
        &fx.catalogs,
        ClientOpcodes::LootRelease,
        loot_release_packet(fx.owner_guid),
    )
    .await;
    let _leader_release = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::LootRelease);

    // Opener votes Need after closing the loot window; remote member (who never
    // opened CMSG_LOOT_UNIT) votes Pass.
    dispatch_opcode(
        &mut fx.leader_session,
        &fx.catalogs,
        ClientOpcodes::LootRoll,
        loot_roll_packet(loot_obj, uncommon_list_id, ROLL_VOTE_NEED_LIKE_CPP),
    )
    .await;
    let _leader_need = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::LootRoll);
    let _member_need = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::LootRoll);

    dispatch_opcode(
        &mut fx.member_session,
        &fx.catalogs,
        ClientOpcodes::LootRoll,
        loot_roll_packet(loot_obj, uncommon_list_id, ROLL_VOTE_PASS_LIKE_CPP),
    )
    .await;
    fx.leader_session
        .process_pending_with_catalogs_like_cpp(&fx.catalogs)
        .await;

    let mut leader_won = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::LootRollWon);
    assert_eq!(leader_won.read_packed_guid().unwrap(), loot_obj);
    assert_eq!(leader_won.read_packed_guid().unwrap(), fx.leader);
    assert!((1..=100).contains(&leader_won.read_int32().unwrap()));
    assert_eq!(leader_won.read_uint8().unwrap(), ROLL_VOTE_NEED_LIKE_CPP);

    let _leader_create = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::UpdateObject);
    let _leader_push = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::ItemPushResult);
    let _leader_inv_slot = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::UpdateObject);
    let mut member_won = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::LootRollWon);
    assert_eq!(member_won.read_packed_guid().unwrap(), loot_obj);
    assert_eq!(member_won.read_packed_guid().unwrap(), fx.leader);
    assert_eq!(fx.leader_session.state(), SessionState::LoggedIn);

    assert_eq!(
        fx.backpack_slot_and_count(fx.leader, UNCOMMON_ITEM_ID),
        Some((INVENTORY_SLOT_ITEM_START, 1))
    );
    assert_eq!(
        fx.backpack_slot_and_count(fx.member, UNCOMMON_ITEM_ID),
        None
    );
}

#[tokio::test]
async fn loot_roll_resolves_from_canonical_authority_even_when_cache_discarded_like_cpp() {
    let mut fx = PartyLootRollFixture::new(true);
    let (loot_obj, uncommon_list_id) = fx.generate_kill_loot_and_start_roll().await;

    let _leader_start = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::StartLootRoll);
    let _member_start = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::StartLootRoll);

    // Explicitly evict the opener's session-local loot cache to verify CMSG_LOOT_ROLL
    // resolves directly from canonical OwnedLootAuthority and awards a remote winner
    // who never called CMSG_LOOT_UNIT.
    LootSessionHostLikeCpp::loot_mut(&mut fx.leader_session)
        .discard_represented_personal_loot_cache_for_player_like_cpp(fx.owner_guid, fx.leader);
    assert!(
        LootSessionHostLikeCpp::loot(&fx.leader_session)
            .cached_loot_for_owner_like_cpp(fx.owner_guid)
            .is_none()
    );

    dispatch_opcode(
        &mut fx.leader_session,
        &fx.catalogs,
        ClientOpcodes::LootRoll,
        loot_roll_packet(loot_obj, uncommon_list_id, ROLL_VOTE_PASS_LIKE_CPP),
    )
    .await;
    let _leader_pass = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::LootRoll);
    let _member_pass = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::LootRoll);

    dispatch_opcode(
        &mut fx.member_session,
        &fx.catalogs,
        ClientOpcodes::LootRoll,
        loot_roll_packet(loot_obj, uncommon_list_id, ROLL_VOTE_NEED_LIKE_CPP),
    )
    .await;

    let manager = Arc::clone(&fx.manager);
    let member = fx.member;
    let catalogs = &fx.catalogs;
    let leader_session = &mut fx.leader_session;
    let member_session = &mut fx.member_session;
    let leader_pump = leader_session.process_pending_with_catalogs_like_cpp(catalogs);
    let member_pump = async {
        for _ in 0..32 {
            member_session
                .process_pending_with_catalogs_like_cpp(catalogs)
                .await;
            let stored = {
                let mgr = manager.lock().unwrap();
                mgr.find_map(0, 0)
                    .unwrap()
                    .map()
                    .get_typed_player(member)
                    .unwrap()
                    .inventory_runtime_like_cpp()
                    .item_objects()
                    .values()
                    .any(|item| item.object().entry() == UNCOMMON_ITEM_ID)
            };
            if stored {
                break;
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::join!(leader_pump, member_pump);

    let mut leader_won = recv_packet_with_opcode(&fx.leader_rx, ServerOpcodes::LootRollWon);
    assert_eq!(leader_won.read_packed_guid().unwrap(), loot_obj);
    assert_eq!(leader_won.read_packed_guid().unwrap(), fx.member);
    assert!((1..=100).contains(&leader_won.read_int32().unwrap()));
    assert_eq!(leader_won.read_uint8().unwrap(), ROLL_VOTE_NEED_LIKE_CPP);

    let mut member_won = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::LootRollWon);
    assert_eq!(member_won.read_packed_guid().unwrap(), loot_obj);
    assert_eq!(member_won.read_packed_guid().unwrap(), fx.member);

    let _member_create = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::UpdateObject);
    let _member_push = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::ItemPushResult);
    let _member_inv_slot = recv_packet_with_opcode(&fx.member_rx, ServerOpcodes::UpdateObject);
    assert_eq!(fx.member_session.state(), SessionState::LoggedIn);
    assert_eq!(
        fx.backpack_slot_and_count(fx.member, UNCOMMON_ITEM_ID),
        Some((INVENTORY_SLOT_ITEM_START, 1))
    );
    assert_eq!(
        fx.backpack_slot_and_count(fx.leader, UNCOMMON_ITEM_ID),
        None
    );
}
