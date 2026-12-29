// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.222 integration tests:
//! 1. Multi-level city guard direction flow (`CMSG_TALK_TO_GOSSIP` -> Level 1 `ActionMenuID`
//!    -> Level 2 `ActionPoiID` + leaf `ActionMenuID`) verifying `SMSG_GOSSIP_POI` (`0x2798`)
//!    on `CONNECTION_TYPE_REALM` (exact 3D XYZ + 6-bit localized name in `enUS` and `esES`)
//!    followed by `SMSG_GOSSIP_MESSAGE` on the instance connection.
//! 2. `BoxMoney` affordability gate (`Player.cpp:13690-13696`): insufficient copper emits
//!    realm `SMSG_BUY_FAILED(NotEnoughtMoney)` + instance `SMSG_GOSSIP_COMPLETE` and blocks
//!    POI/submenu delivery; sufficient copper proceeds normally.
//! 3. Extended `GossipOptionNpc` actions (`Player.cpp:13735-13845`):
//!    - `7`  (`PetitionVendor`): `GossipComplete` + realm `SMSG_PETITION_SHOW_LIST`
//!    - `11` (`TalentMaster`) & `13` (`PetSpecializationMaster`): `GossipComplete` +
//!      `SMSG_RESPEC_WIPE_CONFIRM` (honoring `no_reset_talent_cost`)
//!    - `14` (`GuildBanker`) & `18` (`Mailbox`): `SMSG_NPC_INTERACTION_OPEN_RESULT` (`10` / `17`)
//!    - `16` (`DisableXPGain`) & `17` (`EnableXPGain`): `GossipComplete` + canonical
//!      `PLAYER_FLAGS_NO_XP_GAIN` toggle + `UpdateObject` VALUES packet.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::unit::NPCFlags1;
use wow_constants::{BuyResult, ClientOpcodes, CreatureTypeFlags, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::{
    PointOfInterestCatalogLikeCpp, PointOfInterestLocaleRowLikeCpp,
    PointOfInterestLocaleStoreLikeCpp, PointOfInterestRowLikeCpp, PointOfInterestStoreLikeCpp,
    install_global_poi_catalog_like_cpp,
};
use wow_entities::{Creature, MapObjectRecord, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::talent::{SPEC_RESET_PET_TALENTS_LIKE_CPP, SPEC_RESET_TALENTS_LIKE_CPP};
use wow_persistence::{
    GossipBroadcastTextLocaleRequestLikeCpp, GossipCatalogPersistencePortLikeCpp,
    GossipCatalogReadOutcomeLikeCpp, GossipCreatureMenuRequestLikeCpp,
    GossipMenuCatalogRequestLikeCpp, GossipMenuOptionCatalogRowLikeCpp,
    GossipNpcTextCatalogRequestLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_character::{
    CharacterLoginHostLikeCpp, DEFAULT_GUILD_CHARTER_COST_COPPER_LIKE_CPP,
    PLAYER_INTERACTION_TYPE_GUILD_BANKER_LIKE_CPP, PLAYER_INTERACTION_TYPE_MAIL_INFO_LIKE_CPP,
    PLAYER_INTERACTION_TYPE_SPIRIT_HEALER_LIKE_CPP,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{
    PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP, SessionHubHostLikeCpp, SessionState,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

const GUARD_ENTRY: u32 = 68;
const MENU_GUARD_ROOT: u32 = 70_001;
const MENU_GUARD_TRAINERS: u32 = 70_002;
const MENU_GUARD_WARRIOR_LEAF: u32 = 70_003;
const MENU_PAID_SERVICE: u32 = 70_010;
const MENU_EXTENDED_NPCS: u32 = 70_020;

const POI_WARRIOR_TRAINER: u32 = 701;
const POI_PAID_VIP: u32 = 702;

struct InMemoryGossipPort {
    creature_menus: HashMap<u32, u32>,
    menu_texts: HashMap<u32, u32>,
    menu_options: HashMap<u32, Vec<GossipMenuOptionCatalogRowLikeCpp>>,
}

impl GossipCatalogPersistencePortLikeCpp for InMemoryGossipPort {
    fn load_creature_gossip_menu_id_like_cpp<'a>(
        &'a self,
        request: GossipCreatureMenuRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<u32>> {
        let res = match self.creature_menus.get(&request.creature_entry).copied() {
            Some(id) => GossipCatalogReadOutcomeLikeCpp::Found(id),
            None => GossipCatalogReadOutcomeLikeCpp::Missing,
        };
        Box::pin(async move { res })
    }

    fn load_gossip_menu_text_ids_like_cpp<'a>(
        &'a self,
        request: GossipMenuCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<Vec<u32>>> {
        let tid = self.menu_texts.get(&request.menu_id).copied().unwrap_or(1);
        Box::pin(async move { GossipCatalogReadOutcomeLikeCpp::Found(vec![tid]) })
    }

    fn load_npc_text_broadcast_id_like_cpp<'a>(
        &'a self,
        request: GossipNpcTextCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<i32>> {
        let tid = request.npc_text_id as i32;
        Box::pin(async move { GossipCatalogReadOutcomeLikeCpp::Found(tid) })
    }

    fn load_gossip_menu_options_like_cpp<'a>(
        &'a self,
        request: GossipMenuCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        'a,
        GossipCatalogReadOutcomeLikeCpp<Vec<GossipMenuOptionCatalogRowLikeCpp>>,
    > {
        let res = match self.menu_options.get(&request.menu_id).cloned() {
            Some(rows) => GossipCatalogReadOutcomeLikeCpp::Found(rows),
            None => GossipCatalogReadOutcomeLikeCpp::Found(Vec::new()),
        };
        Box::pin(async move { res })
    }

    fn load_broadcast_text_locale_like_cpp<'a>(
        &'a self,
        _request: GossipBroadcastTextLocaleRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<String>> {
        Box::pin(async { GossipCatalogReadOutcomeLikeCpp::Missing })
    }
}

fn opt_row(
    menu_id: u32,
    gossip_option_id: i32,
    option_id: u32,
    option_npc: u8,
    text: &str,
    action_menu_id: u32,
    action_poi_id: u32,
    box_money: u32,
) -> GossipMenuOptionCatalogRowLikeCpp {
    GossipMenuOptionCatalogRowLikeCpp {
        menu_id,
        gossip_option_id,
        option_id,
        option_npc,
        option_text: text.to_owned(),
        option_broadcast_text_id: 0,
        language: 0,
        flags: 0,
        action_menu_id,
        action_poi_id,
        gossip_npc_option_id: None,
        box_coded: false,
        box_money,
        box_text: String::new(),
        box_broadcast_text_id: 0,
        spell_id: None,
        override_icon_id: None,
    }
}

fn install_test_poi_catalog() {
    let outcome = PointOfInterestStoreLikeCpp::from_rows_like_cpp([
        PointOfInterestRowLikeCpp {
            id: POI_WARRIOR_TRAINER,
            position_x: -8691.5,
            position_y: 332.25,
            position_z: 109.75,
            icon: 7,
            flags: 99,
            importance: 1,
            name: "Command Center".to_owned(),
            wmo_group_id: -1,
        },
        PointOfInterestRowLikeCpp {
            id: POI_PAID_VIP,
            position_x: -8800.0,
            position_y: 650.0,
            position_z: 96.0,
            icon: 6,
            flags: 99,
            importance: 0,
            name: "VIP Lounge".to_owned(),
            wmo_group_id: 12,
        },
    ]);
    let locales =
        PointOfInterestLocaleStoreLikeCpp::from_rows_like_cpp([PointOfInterestLocaleRowLikeCpp {
            id: POI_WARRIOR_TRAINER,
            locale: "esES".to_owned(),
            name: "Centro de Mando".to_owned(),
        }]);
    install_global_poi_catalog_like_cpp(Arc::new(PointOfInterestCatalogLikeCpp {
        points: outcome.store,
        locales,
    }));
}

fn setup_session(
    account_id: u32,
    locale: &str,
    copper: u64,
    visible_guids: &[ObjectGuid],
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    Arc<Mutex<MapManager>>,
) {
    let player_guid = ObjectGuid::create_player(1, i64::from(account_id));
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let mut session = WorldSession::new(
        account_id,
        format!("P2222Tester{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        locale.to_owned(),
        packet_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(u64::from(account_id)), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_class(1);
        player.unit_mut().set_race(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_faction(1);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.set_money(copper);
        player.clear_data_changes();
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    let registry = Arc::new(PlayerRegistry::new());
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        &format!("Hero{account_id}"),
        account_id,
        0,
        0,
        1,
        1,
        0,
        2,
        locale,
        Some(handle),
    );
    let visible = SharedClientVisibleGuidsLikeCpp::default();
    for &g in visible_guids {
        visible.insert(g);
    }
    let _ = registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: visible,
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);

    session.set_faction_template_store(Arc::new(FactionTemplateStore::from_entries([
        FactionTemplateEntry {
            id: 1,
            faction: 1,
            flags: 0,
            faction_group: 2,
            friend_group: 2,
            enemy_group: 4,
            enemies: [0; 8],
            friend: [0; 8],
        },
        FactionTemplateEntry {
            id: 35,
            faction: 35,
            flags: 0,
            faction_group: 1,
            friend_group: 7,
            enemy_group: 0,
            enemies: [0; 8],
            friend: [0; 8],
        },
    ])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));

    (session, send_rx, realm_rx, manager)
}

fn spawn_guard(manager: &Arc<Mutex<MapManager>>, guid: ObjectGuid, entry: u32) {
    let mut mgr = manager.lock().unwrap();
    let map = mgr.find_map_mut(0, 0).unwrap();
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.unit_mut().set_max_health(5_000);
    creature.unit_mut().set_health(5_000);
    creature.unit_mut().set_faction(35);
    creature
        .unit_mut()
        .set_npc_flags_like_cpp(NPCFlags1::GOSSIP.bits());
    creature.set_ai_identity_runtime(entry, 35, NPCFlags1::GOSSIP.bits(), 0);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    map.map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("handler for {opcode:?} registered"));
    (entry.handler)(session, catalogs, pkt).await;
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
        }
    }
    out
}

fn gossip_hello_pkt(unit: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&unit);
    pkt
}

fn gossip_select_pkt(unit: ObjectGuid, menu_id: u32, option_id: i32) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&unit);
    pkt.write_int32(menu_id as i32);
    pkt.write_int32(option_id);
    pkt.write_bits(0, 8);
    pkt.flush_bits();
    pkt
}

#[tokio::test]
async fn guard_multi_level_submenus_emit_localized_gossip_poi_and_leaf_menu_like_cpp() {
    install_test_poi_catalog();

    let guard_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, GUARD_ENTRY, 1);
    let (mut session, inst_rx, realm_rx, manager) =
        setup_session(92_222, "esES", 5_000, &[guard_guid]);
    spawn_guard(&manager, guard_guid, GUARD_ENTRY);

    let mut creature_menus = HashMap::new();
    creature_menus.insert(GUARD_ENTRY, MENU_GUARD_ROOT);
    let mut menu_texts = HashMap::new();
    menu_texts.insert(MENU_GUARD_ROOT, 9001);
    menu_texts.insert(MENU_GUARD_TRAINERS, 9002);
    menu_texts.insert(MENU_GUARD_WARRIOR_LEAF, 9003);
    let mut menu_options = HashMap::new();
    menu_options.insert(
        MENU_GUARD_ROOT,
        vec![opt_row(
            MENU_GUARD_ROOT,
            100,
            0,
            0,
            "Class Trainer",
            MENU_GUARD_TRAINERS,
            0,
            0,
        )],
    );
    menu_options.insert(
        MENU_GUARD_TRAINERS,
        vec![opt_row(
            MENU_GUARD_TRAINERS,
            101,
            0,
            0,
            "Warrior",
            MENU_GUARD_WARRIOR_LEAF,
            POI_WARRIOR_TRAINER,
            0,
        )],
    );
    menu_options.insert(MENU_GUARD_WARRIOR_LEAF, Vec::new());

    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_gossip_catalog_persistence_port_like_cpp(Arc::new(InMemoryGossipPort {
            creature_menus,
            menu_texts,
            menu_options,
        }));

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // Step 1: TalkToGossip opens Root menu (70001) on CONNECTION_TYPE_REALM.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::TalkToGossip,
        gossip_hello_pkt(guard_guid),
    )
    .await;
    let realm1 = drain_packets(&realm_rx);
    assert!(
        realm1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipMessage as u16)
    );
    assert!(drain_packets(&inst_rx).is_empty());

    // Step 2: Select "Class Trainer" -> traverses to Sub-Menu 70002 (no POI yet).
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(guard_guid, MENU_GUARD_ROOT, 100),
    )
    .await;
    let realm2 = drain_packets(&realm_rx);
    assert_eq!(realm2.len(), 1);
    assert_eq!(realm2[0].0, ServerOpcodes::GossipMessage as u16);
    assert!(drain_packets(&inst_rx).is_empty());

    // Step 3: Select "Warrior" -> emits localized SMSG_GOSSIP_POI + leaf menu 70003 on REALM.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(guard_guid, MENU_GUARD_TRAINERS, 101),
    )
    .await;
    let realm3 = drain_packets(&realm_rx);
    let (_, poi_bytes) = realm3
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::GossipPoi as u16)
        .expect("SMSG_GOSSIP_POI must be delivered on CONNECTION_TYPE_REALM");
    let mut pkt = WorldPacket::from_bytes(poi_bytes);
    pkt.skip_opcode();
    assert_eq!(pkt.read_int32().unwrap(), POI_WARRIOR_TRAINER as i32);
    assert_eq!(pkt.read_uint32().unwrap(), 99);
    assert_eq!(pkt.read_float().unwrap(), -8691.5);
    assert_eq!(pkt.read_float().unwrap(), 332.25);
    assert_eq!(pkt.read_float().unwrap(), 109.75);
    assert_eq!(pkt.read_int32().unwrap(), 7);
    assert_eq!(pkt.read_int32().unwrap(), 1);
    assert_eq!(pkt.read_int32().unwrap(), -1);
    let name_len = pkt.read_bits(6).unwrap() as usize;
    assert_eq!(pkt.read_string(name_len).unwrap(), "Centro de Mando");
    assert_eq!(pkt.remaining(), 0);

    let (_, leaf_bytes) = realm3
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::GossipMessage as u16)
        .expect("leaf ActionMenuID GossipMessage must be sent even with 0 options");
    let mut leaf_pkt = WorldPacket::from_bytes(leaf_bytes);
    leaf_pkt.skip_opcode();
    assert_eq!(leaf_pkt.read_packed_guid().unwrap(), guard_guid);
    assert_eq!(
        leaf_pkt.read_int32().unwrap(),
        MENU_GUARD_WARRIOR_LEAF as i32
    );
}

#[tokio::test]
async fn box_money_affordability_gate_and_extended_gossip_option_npcs_match_cpp() {
    install_test_poi_catalog();

    let npc_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, GUARD_ENTRY, 2);
    let (mut session, inst_rx, realm_rx, manager) = setup_session(92_223, "enUS", 500, &[npc_guid]);
    spawn_guard(&manager, npc_guid, GUARD_ENTRY);

    let mut creature_menus = HashMap::new();
    creature_menus.insert(GUARD_ENTRY, MENU_PAID_SERVICE);
    let mut menu_texts = HashMap::new();
    menu_texts.insert(MENU_PAID_SERVICE, 9101);
    menu_texts.insert(MENU_EXTENDED_NPCS, 9102);
    let mut menu_options = HashMap::new();
    menu_options.insert(
        MENU_PAID_SERVICE,
        vec![opt_row(
            MENU_PAID_SERVICE,
            200,
            0,
            0,
            "Pay 10 silver for VIP map pin",
            MENU_EXTENDED_NPCS,
            POI_PAID_VIP,
            1_000,
        )],
    );
    menu_options.insert(
        MENU_EXTENDED_NPCS,
        vec![
            opt_row(MENU_EXTENDED_NPCS, 307, 0, 7, "Guild Charter", 0, 0, 0),
            opt_row(MENU_EXTENDED_NPCS, 311, 1, 11, "Reset Talents", 0, 0, 0),
            opt_row(MENU_EXTENDED_NPCS, 313, 2, 13, "Reset Pet Talents", 0, 0, 0),
            opt_row(MENU_EXTENDED_NPCS, 314, 3, 14, "Guild Bank", 0, 0, 0),
            opt_row(MENU_EXTENDED_NPCS, 316, 4, 16, "Stop XP Gain", 0, 0, 0),
            opt_row(MENU_EXTENDED_NPCS, 317, 5, 17, "Resume XP Gain", 0, 0, 0),
            opt_row(MENU_EXTENDED_NPCS, 318, 6, 18, "Open Mailbox", 0, 0, 0),
            opt_row(MENU_EXTENDED_NPCS, 304, 7, 4, "Return me to life.", 0, 0, 0),
        ],
    );
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_gossip_catalog_persistence_port_like_cpp(Arc::new(InMemoryGossipPort {
            creature_menus,
            menu_texts,
            menu_options,
        }));

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // 1. Poor player (500c < 1000c): rejected with BuyFailed(NotEnoughtMoney) + GossipComplete, no POI.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::TalkToGossip,
        gossip_hello_pkt(npc_guid),
    )
    .await;
    let _ = drain_packets(&inst_rx);
    let _ = drain_packets(&realm_rx);

    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_PAID_SERVICE, 200),
    )
    .await;
    let realm_poor = drain_packets(&realm_rx);
    let (_, buy_failed_bytes) = realm_poor
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BuyFailed as u16)
        .expect("BoxMoney failure must emit SMSG_BUY_FAILED on CONNECTION_TYPE_REALM");
    assert!(
        !realm_poor
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipPoi as u16)
    );
    let mut bf = WorldPacket::from_bytes(buy_failed_bytes);
    bf.skip_opcode();
    assert_eq!(bf.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
    assert_eq!(bf.read_int32().unwrap(), 0);
    assert_eq!(bf.read_uint8().unwrap(), BuyResult::NotEnoughtMoney as u8);
    assert!(
        realm_poor
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipComplete as u16)
    );

    // 2. Give player 2000c, re-open menu, select paid option -> POI + submenu MENU_EXTENDED_NPCS!
    SessionHubHostLikeCpp::core(&session)
        .with_owned_player_mut_like_cpp(|p| p.set_money(2_000))
        .expect("player exists");
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::TalkToGossip,
        gossip_hello_pkt(npc_guid),
    )
    .await;
    let _ = drain_packets(&inst_rx);
    let _ = drain_packets(&realm_rx);

    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_PAID_SERVICE, 200),
    )
    .await;
    let realm_rich = drain_packets(&realm_rx);
    assert!(
        realm_rich
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipPoi as u16)
    );
    assert!(
        realm_rich
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipMessage as u16)
    );

    // Helper to re-populate MENU_EXTENDED_NPCS after options that close gossip.
    let reopen_extended = async |s: &mut WorldSession| {
        dispatch(
            s,
            &catalogs,
            ClientOpcodes::TalkToGossip,
            gossip_hello_pkt(npc_guid),
        )
        .await;
        dispatch(
            s,
            &catalogs,
            ClientOpcodes::GossipSelectOption,
            gossip_select_pkt(npc_guid, MENU_PAID_SERVICE, 200),
        )
        .await;
        let _ = drain_packets(&inst_rx);
        let _ = drain_packets(&realm_rx);
    };

    // 3. OptionNpc 7 (PetitionVendor) -> GossipComplete + realm ServerPetitionShowList(1000).
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 307),
    )
    .await;
    let realm_pet = drain_packets(&realm_rx);
    assert!(
        realm_pet
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipComplete as u16)
    );
    let (_, pet_bytes) = realm_pet
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PetitionShowList as u16)
        .expect("PetitionVendor must send SMSG_PETITION_SHOW_LIST on realm");
    let mut pet_pkt = WorldPacket::from_bytes(pet_bytes);
    pet_pkt.skip_opcode();
    assert_eq!(pet_pkt.read_packed_guid().unwrap(), npc_guid);
    assert_eq!(
        pet_pkt.read_uint32().unwrap(),
        DEFAULT_GUILD_CHARTER_COST_COPPER_LIKE_CPP
    );

    // 4. OptionNpc 11 (TalentMaster) & 13 (PetSpecializationMaster) -> RespecWipeConfirm.
    reopen_extended(&mut session).await;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 311),
    )
    .await;
    let realm_t = drain_packets(&realm_rx);
    assert!(
        realm_t
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipComplete as u16)
    );
    let inst_t = drain_packets(&inst_rx);
    let (_, respec_bytes) = inst_t
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::RespecWipeConfirm as u16)
        .expect("TalentMaster must emit SMSG_RESPEC_WIPE_CONFIRM");
    let mut rp = WorldPacket::from_bytes(respec_bytes);
    rp.skip_opcode();
    assert_eq!(rp.read_int8().unwrap(), SPEC_RESET_TALENTS_LIKE_CPP as i8);

    reopen_extended(&mut session).await;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 313),
    )
    .await;
    let inst_pt = drain_packets(&inst_rx);
    let (_, pet_respec_bytes) = inst_pt
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::RespecWipeConfirm as u16)
        .expect("PetSpecializationMaster must emit SMSG_RESPEC_WIPE_CONFIRM");
    let mut prp = WorldPacket::from_bytes(pet_respec_bytes);
    prp.skip_opcode();
    assert_eq!(
        prp.read_int8().unwrap(),
        SPEC_RESET_PET_TALENTS_LIKE_CPP as i8
    );

    // 5. OptionNpc 14 (GuildBanker) & 18 (Mailbox) -> NpcInteractionOpenResult(10 / 17).
    reopen_extended(&mut session).await;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 314),
    )
    .await;
    let realm_gb = drain_packets(&realm_rx);
    let (_, gb_bytes) = realm_gb
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::NpcInteractionOpenResult as u16)
        .expect("GuildBanker must send NpcInteractionOpenResult");
    let mut gbp = WorldPacket::from_bytes(gb_bytes);
    gbp.skip_opcode();
    assert_eq!(gbp.read_packed_guid().unwrap(), npc_guid);
    assert_eq!(
        gbp.read_int32().unwrap(),
        PLAYER_INTERACTION_TYPE_GUILD_BANKER_LIKE_CPP
    );

    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 318),
    )
    .await;
    let realm_mail = drain_packets(&realm_rx);
    let (_, mail_bytes) = realm_mail
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::NpcInteractionOpenResult as u16)
        .expect("Mailbox must send NpcInteractionOpenResult(MailInfo)");
    let mut mp = WorldPacket::from_bytes(mail_bytes);
    mp.skip_opcode();
    assert_eq!(mp.read_packed_guid().unwrap(), npc_guid);
    assert_eq!(
        mp.read_int32().unwrap(),
        PLAYER_INTERACTION_TYPE_MAIL_INFO_LIKE_CPP
    );

    // 6. OptionNpc 16 (DisableXPGain) & 17 (EnableXPGain) -> toggle PLAYER_FLAGS_NO_XP_GAIN + UpdateObject.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 316),
    )
    .await;
    let inst_dis = drain_packets(&inst_rx);
    let realm_dis = drain_packets(&realm_rx);
    assert!(
        realm_dis
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipComplete as u16)
    );
    assert!(
        inst_dis
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
    let xp_disabled = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| p.has_player_flag(PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP))
        .expect("player");
    assert!(xp_disabled);

    reopen_extended(&mut session).await;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 317),
    )
    .await;
    let inst_en = drain_packets(&inst_rx);
    let realm_en = drain_packets(&realm_rx);
    assert!(
        realm_en
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GossipComplete as u16)
    );
    assert!(
        inst_en
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
    let xp_still_disabled = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| p.has_player_flag(PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP))
        .expect("player");
    assert!(!xp_still_disabled);

    // 7. OptionNpc 4 (SpiritHealer): ignored while alive, sends NpcInteractionOpenResult(18) when dead.
    reopen_extended(&mut session).await;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 304),
    )
    .await;
    let realm_alive_sh = drain_packets(&realm_rx);
    assert!(
        !realm_alive_sh
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::NpcInteractionOpenResult as u16),
        "alive player must not open SpiritHealer confirmation"
    );

    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(npc_guid)
            .unwrap()
            .set_type_flags_runtime_like_cpp(CreatureTypeFlags::VISIBLE_TO_GHOSTS.bits());
    }
    SessionHubHostLikeCpp::core(&session)
        .with_owned_player_mut_like_cpp(|p| {
            p.unit_mut().set_death_state(DeathState::Corpse);
            p.unit_mut().set_health(0);
        })
        .expect("player");
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        gossip_select_pkt(npc_guid, MENU_EXTENDED_NPCS, 304),
    )
    .await;
    let realm_dead_sh = drain_packets(&realm_rx);
    let (_, sh_bytes) = realm_dead_sh
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::NpcInteractionOpenResult as u16)
        .expect("dead player SpiritHealer OptionNpc=4 must send NpcInteractionOpenResult(18)");
    let mut shp = WorldPacket::from_bytes(sh_bytes);
    shp.skip_opcode();
    assert_eq!(shp.read_packed_guid().unwrap(), npc_guid);
    assert_eq!(
        shp.read_int32().unwrap(),
        PLAYER_INTERACTION_TYPE_SPIRIT_HEALER_LIKE_CPP
    );
}
