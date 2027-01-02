// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.166 integration tests:
//! 1. `GameObject::ParentRotation` canonical entity, `UpdateMask` bit 12,
//!    entity update bridge (`GameObjectDataValuesUpdate`), and canonical
//!    visibility CREATE block projection (`#NEXT.R8.ENTITIES.1216`).
//! 2. Far-teleport `Map::SendInitSelf` (`prepare_player_self_create_for_teleport_like_cpp`):
//!    re-sends live canonical `PlayerEffectiveCombatStatsLikeCpp`, live `display_id`,
//!    live `visible_items` (including transmog `item_appearance_mod_id` & enchant
//!    `item_visual`), and physical `Item` CREATE blocks (`Player.cpp:3586-3608`).
//! 3. `CMSG_SET_PLAYER_DECLINED_NAMES`: full C++ 3.4.3 Cyrillic validation
//!    (`CharacterHandler.cpp:1611-1669`, `ObjectMgr::CheckDeclinedNames`,
//!    `GetMainPartOfName`), normalization, live session update, atomic persistence
//!    port invocation, and negative rejection paths.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, Gender, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    GAME_OBJECT_DATA_PARENT_ROTATION_BIT, GameObject, Item, MapObjectRecord, Player,
    PlayerEffectiveCombatStatsLikeCpp, PlayerInventoryItem, VisibleItemValues,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::character::{
    DECLINED_NAMES_RESULT_ERROR_LIKE_CPP, DECLINED_NAMES_RESULT_SUCCESS_LIKE_CPP,
};
use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp as AdminLoad,
    CharacterAdministrationMutationOutcomeLikeCpp as AdminMut,
    CharacterAdministrationPersistencePortLikeCpp, CharacterCreatePersistenceRequestLikeCpp,
    CharacterCustomizationPersistenceLikeCpp, CharacterCustomizeCandidateLikeCpp,
    CharacterRenameCandidateLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionAdmissionPersistenceLikeCpp, SessionHandlerCatalogsLikeCpp,
    SessionPersistencePortsLikeCpp, WorldSession,
};
use wow_world_character::prepare_player_self_create_for_teleport_like_cpp;
use wow_world_core::entity_update_bridge::game_object_values_update_to_packet;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::visible_gameobjects_from_canonical_map_like_cpp;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    payload: Vec<u8>,
) {
    let mut body = Vec::with_capacity(2 + payload.len());
    body.extend_from_slice(&(opcode as u16).to_le_bytes());
    body.extend_from_slice(&payload);
    let mut pkt = WorldPacket::from_bytes(&body);
    let _ = pkt.read_uint16().unwrap();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("registered opcode");
    (entry.handler)(session, catalogs, pkt).await;
}

struct MockDeclinedNamesPort {
    names: Mutex<std::collections::HashMap<u64, String>>,
    saved: Mutex<Vec<(u64, [String; 5])>>,
    fail_save: bool,
}

impl CharacterAdministrationPersistencePortLikeCpp for MockDeclinedNamesPort {
    fn find_character_name_like_cpp(
        &self,
        _name: &str,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<()>> {
        Box::pin(async { AdminLoad::NotFound })
    }
    fn load_account_character_count_like_cpp(
        &self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<u64>> {
        Box::pin(async { AdminLoad::Loaded(1) })
    }
    fn create_character_like_cpp(
        &self,
        _request: CharacterCreatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
    fn delete_owned_character_like_cpp(
        &self,
        _guid: u64,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
    fn load_rename_candidate_like_cpp(
        &self,
        _guid: u64,
        _new_name: &str,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<CharacterRenameCandidateLikeCpp>> {
        Box::pin(async { AdminLoad::NotFound })
    }
    fn commit_rename_like_cpp(
        &self,
        _guid: u64,
        _new_name: &str,
        _at_login_flags: u16,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
    fn load_customize_candidate_like_cpp(
        &self,
        _guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<CharacterCustomizeCandidateLikeCpp>> {
        Box::pin(async { AdminLoad::NotFound })
    }
    fn commit_customize_like_cpp(
        &self,
        _guid: u64,
        _name: &str,
        _at_login_flags: u16,
        _customizations: Vec<CharacterCustomizationPersistenceLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }
    fn load_character_name_by_guid_like_cpp(
        &self,
        guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<String>> {
        let name = self.names.lock().unwrap().get(&guid).cloned();
        Box::pin(async move {
            match name {
                Some(name) => AdminLoad::Loaded(name),
                None => AdminLoad::NotFound,
            }
        })
    }
    fn save_player_declined_names_like_cpp(
        &self,
        guid: u64,
        declined_names: [String; 5],
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        if self.fail_save {
            return Box::pin(async {
                AdminMut::Failed {
                    reason: "injected db failure".into(),
                }
            });
        }
        self.saved.lock().unwrap().push((guid, declined_names));
        Box::pin(async { AdminMut::Applied })
    }
}

fn spawn_world_session(
    canonical: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    guid: ObjectGuid,
    name: &str,
    pos: Position,
    configure: impl FnOnce(&mut Player),
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let handle = {
        let mut g = canonical.lock().unwrap();
        let mut p = Player::new(Some(guid.counter() as u64), false);
        p.unit_mut().world_mut().object_mut().create(guid);
        p.set_race_class_gender(1, 2, Gender::Male);
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_faction(1);
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(20_000);
        p.unit_mut().set_health(15_000);
        configure(&mut p);
        let h = g.install_detached_player_like_cpp(Box::new(p)).unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };

    let _ = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                1,
                2,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx.clone(),
            realm_send_tx: rtx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("P2166_{name}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.realm_id = 1;
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    session.set_state(SessionState::LoggedIn);
    (session, srx, rrx)
}

#[test]
fn canonical_gameobject_parent_rotation_flows_through_values_update_and_visibility() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let go_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 1, 180_000, 9_101);
    let expected_parent_rot = [0.25_f32, -0.5_f32, 0.75_f32, 0.3535534_f32];
    let pos = Position::new(100.0, 200.0, 10.0, 0.0);

    {
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(go_guid);
        go.world_mut().object_mut().set_entry(180_000);
        go.world_mut().set_map(0, 0).unwrap();
        go.world_mut().relocate(pos);
        go.set_display_id(6_001);
        go.set_go_type(5);
        go.set_parent_rotation(expected_parent_rot);

        // Verify bit 12 dirty mark and entity update bridge projection.
        let update = go.values_update();
        let go_data = update
            .game_object_data
            .as_ref()
            .expect("GameObjectData dirty");
        assert!(go_data.mask.is_set(GAME_OBJECT_DATA_PARENT_ROTATION_BIT));
        let pkt_update = game_object_values_update_to_packet(&update)
            .expect("GameObjectDataValuesUpdate projected");
        assert_eq!(pkt_update.parent_rotation, expected_parent_rot);
        assert_ne!(pkt_update.game_object_data_mask & (1 << 12), 0);

        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        map.add_to_map_like_cpp(
            wow_entities::AccessorObjectKind::GameObject,
            go.world().clone(),
        )
        .unwrap();
        go.world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
    }

    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let viewer_guid = ObjectGuid::create_player(1, 63_101);
    let (session, _rx, _rrx) =
        spawn_world_session(&canonical, &registry, viewer_guid, "Viewer", pos, |_| {});

    let nearby = visible_gameobjects_from_canonical_map_like_cpp(&session, 0, &pos, 90.0)
        .expect("canonical nearby gameobjects");
    let created = nearby
        .iter()
        .find(|entry| entry.guid == go_guid)
        .expect("canonical GO in visibility set");
    assert_eq!(created.parent_rotation, expected_parent_rot);
}

#[test]
fn worldport_send_init_self_projects_live_combat_stats_display_id_visible_items_and_item_creates() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));

    let player_guid = ObjectGuid::create_player(1, 63_201);
    let item_guid = ObjectGuid::create_item(1, 88_201);
    let pos = Position::new(50.0, 60.0, 10.0, 1.5);

    let (session, _rx, _rrx) = spawn_world_session(
        &canonical,
        &registry,
        player_guid,
        "Teleporter",
        pos,
        |player| {
            player
                .gameplay_state_mut()
                .spells
                .mark_trait_authority_complete_like_cpp(true);
            player.unit_mut().set_display_id(29_999, false);
            player.unit_mut().set_max_health(28_400);
            player.unit_mut().set_health(19_200);
            player.set_visible_item_slot(
                15,
                Some(VisibleItemValues {
                    item_id: 49_623,
                    item_appearance_mod_id: 3,
                    item_visual: 42,
                }),
            );
            let mut stats = PlayerEffectiveCombatStatsLikeCpp::default();
            stats.max_health = 28_400;
            stats.base_mana = 4_500;
            stats.max_mana = 12_345;
            stats.armor = 14_200;
            stats.attack_power = 3_600;
            stats.stats = [1_200, 300, 1_800, 250, 210];
            stats.mod_damage_done_percent = [1.0; 7];
            stats.mod_healing_done_percent = 1.0;
            player.replace_effective_combat_stats_like_cpp(stats);

            let mut item = Item::new(0);
            item.object_mut().create(item_guid);
            item.object_mut().set_entry(49_623);
            item.set_slot(15);
            let rt = player.inventory_runtime_mut_like_cpp();
            rt.store_item_in_slot_like_cpp(
                15,
                PlayerInventoryItem {
                    guid: item_guid,
                    entry_id: 49_623,
                    db_guid: 88_201,
                    inventory_type: Some(17),
                },
            );
            rt.item_objects_mut().insert(item_guid, item);
        },
    );

    let pkt = prepare_player_self_create_for_teleport_like_cpp(&session)
        .expect("SendInitSelf UpdateObject constructed");

    // 1. Live physical Item CREATE block re-sent before/alongside ActivePlayer block.
    assert_eq!(
        pkt.blocks.len(),
        2,
        "expected Item CREATE + Player CREATE blocks"
    );
    let player_block = pkt
        .blocks
        .iter()
        .find_map(|b| match b {
            wow_packet::packets::update::UpdateBlock::CreateObject { create_data, .. } => {
                Some(create_data)
            }
            _ => None,
        })
        .expect("ActivePlayer create block present");

    assert_eq!(player_block.display_id, 29_999);
    assert_eq!(player_block.visible_items[15], (49_623, 3, 42));
    assert_eq!(player_block.inv_slots[15], item_guid);
    assert_eq!(player_block.health, 19_200);
    assert_eq!(player_block.max_health, 28_400);
    assert_eq!(player_block.base_mana, 4_500);
    assert_eq!(player_block.max_mana, 12_345);
    assert_eq!(player_block.base_armor, 14_200);
    assert_eq!(player_block.attack_power, 3_600);
    assert_eq!(player_block.stats, [1_200, 300, 1_800, 250, 210]);
}

#[tokio::test]
async fn set_player_declined_names_validates_cyrillic_persists_and_rejects_invalid_cases() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));

    let cyrillic_guid = ObjectGuid::create_player(1, 63_301);
    let latin_guid = ObjectGuid::create_player(1, 63_302);
    let missing_guid = ObjectGuid::create_player(1, 63_399);

    let (mut session, _srx, rrx) = spawn_world_session(
        &canonical,
        &registry,
        cyrillic_guid,
        "Артас",
        Position::new(10.0, 20.0, 5.0, 0.0),
        |_| {},
    );

    let mut names_map = std::collections::HashMap::new();
    names_map.insert(63_301, "Артас".to_string());
    names_map.insert(63_302, "Arthas".to_string());
    let port = Arc::new(MockDeclinedNamesPort {
        names: Mutex::new(names_map),
        saved: Mutex::new(Vec::new()),
        fail_save: false,
    });
    session.set_required_persistence_capabilities_like_cpp(
        SessionPersistencePortsLikeCpp::required_like_cpp(
            SessionAdmissionPersistenceLikeCpp::default()
                .with_character_administration_like_cpp(Arc::clone(&port) as _),
            Default::default(),
            Default::default(),
            Default::default(),
        ),
    );

    let build_pkt = |player: ObjectGuid, cases: [&str; 5]| {
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&player);
        for case in cases {
            w.write_bits(case.len() as u32, 7);
        }
        for case in cases {
            w.write_string(case);
        }
        w.into_data()
    };

    let read_result = |rx: &flume::Receiver<Vec<u8>>| -> (i32, ObjectGuid) {
        let packets = drain_opcodes(rx);
        let (_, raw) = packets
            .iter()
            .find(|(op, _)| *op == ServerOpcodes::SetPlayerDeclinedNamesResult as u16)
            .expect("SMSG_SET_PLAYER_DECLINED_NAMES_RESULT emitted");
        let mut p = WorldPacket::from_bytes(raw);
        assert_eq!(
            p.read_uint16().unwrap(),
            ServerOpcodes::SetPlayerDeclinedNamesResult as u16
        );
        let code = p.read_int32().unwrap();
        let guid = p.read_packed_guid().unwrap();
        (code, guid)
    };

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let _ = drain_opcodes(&rrx);

    // 1. Valid Russian Cyrillic declensions (mixed-case input normalized to Capitalized).
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::SetPlayerDeclinedNames,
        build_pkt(
            cyrillic_guid,
            ["аРтАсА", "артасу", "артаса", "артасом", "артасе"],
        ),
    )
    .await;
    assert_eq!(
        read_result(&rrx),
        (DECLINED_NAMES_RESULT_SUCCESS_LIKE_CPP, cyrillic_guid)
    );
    assert_eq!(
        *port.saved.lock().unwrap(),
        vec![(
            63_301,
            [
                "Артаса".to_string(),
                "Артасу".to_string(),
                "Артаса".to_string(),
                "Артасом".to_string(),
                "Артасе".to_string(),
            ]
        )]
    );

    // 2. Negative: Latin base name rejected (isCyrillicCharacter false).
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::SetPlayerDeclinedNames,
        build_pkt(
            latin_guid,
            ["Arthas", "Arthas", "Arthas", "Arthas", "Arthas"],
        ),
    )
    .await;
    assert_eq!(
        read_result(&rrx),
        (DECLINED_NAMES_RESULT_ERROR_LIKE_CPP, latin_guid)
    );

    // 3. Negative: Unknown character GUID rejected.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::SetPlayerDeclinedNames,
        build_pkt(
            missing_guid,
            ["Артаса", "Артасу", "Артаса", "Артасом", "Артасе"],
        ),
    )
    .await;
    assert_eq!(
        read_result(&rrx),
        (DECLINED_NAMES_RESULT_ERROR_LIKE_CPP, missing_guid)
    );

    // 4. Negative: Mismatched stem rejected without DB write.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::SetPlayerDeclinedNames,
        build_pkt(
            cyrillic_guid,
            ["Другого", "Артасу", "Артаса", "Артасом", "Артасе"],
        ),
    )
    .await;
    assert_eq!(
        read_result(&rrx),
        (DECLINED_NAMES_RESULT_ERROR_LIKE_CPP, cyrillic_guid)
    );
    assert_eq!(port.saved.lock().unwrap().len(), 1);
}
