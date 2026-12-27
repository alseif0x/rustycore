// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.161 end-to-end integration tests:
//! 1. `CMSG_GENERATE_RANDOM_CHARACTER_NAME` backed by `NameGen.db2` on `ChrRacesStore`.
//! 2. `CMSG_REORDER_CHARACTERS` persisted through `CharacterAdministrationPersistencePortLikeCpp`.
//! 3. `CMSG_ENUM_CHARACTERS_DELETED_BY_CLIENT` returning `SMSG_ENUM_CHARACTERS_RESULT` with
//!    `IsDeletedCharacters = true` without overwriting `legit_characters`.
//! 4. `CMSG_GET_UNDELETE_CHARACTER_COOLDOWN_STATUS` and `CMSG_UNDELETE_CHARACTER` enforcing all
//!    6 C++ `CharacterHandler.cpp:2612-2735` gates (disabled, cooldown, not-found, wrong-account,
//!    name-taken, max-chars-per-realm, and restore commit).
//! 5. `CMSG_QUERY_CORPSE_TRANSPORT` (`QueryHandler.cpp:235-250`) enforcing `IsInSameRaidWith` and
//!    resolving canonical `Corpse::transport_guid()` + `Corpse::transport_offset()`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::character_progression::ChrRacesStore;
use wow_entities::{Corpse, CorpseType, Player, PlayerGroupState};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::character_lobby::CharacterUndeleteResult;
use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp as AdminLoad,
    CharacterAdministrationMutationOutcomeLikeCpp as AdminMut,
    CharacterAdministrationPersistencePortLikeCpp, CharacterCreatePersistenceRequestLikeCpp,
    CharacterCustomizationPersistenceLikeCpp, CharacterCustomizeCandidateLikeCpp,
    CharacterDeletedInfoLikeCpp, CharacterEnumerationLoadOutcomeLikeCpp,
    CharacterEnumerationPersistencePortLikeCpp, CharacterEnumerationRequestLikeCpp,
    CharacterEnumerationRowLikeCpp, CharacterRenameCandidateLikeCpp, PersistenceFutureLikeCpp,
};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionAdmissionPersistenceLikeCpp, SessionHandlerCatalogsLikeCpp,
    SessionPersistencePortsLikeCpp, SupportFeaturePolicyLikeCpp, WorldSession,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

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
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

#[derive(Default)]
struct LobbyAdminPortFixture {
    reorders: Mutex<Vec<(u32, Vec<(u64, u8)>)>>,
    last_undelete: Mutex<Option<u32>>,
    deleted_info: Mutex<Option<CharacterDeletedInfoLikeCpp>>,
    name_taken: Mutex<bool>,
    char_count: Mutex<u64>,
    restored: Mutex<Vec<(u64, u32, u32, String)>>,
}

impl CharacterAdministrationPersistencePortLikeCpp for LobbyAdminPortFixture {
    fn find_character_name_like_cpp(
        &self,
        _name: &str,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<()>> {
        let taken = *self.name_taken.lock().unwrap();
        Box::pin(async move {
            if taken {
                AdminLoad::Loaded(())
            } else {
                AdminLoad::NotFound
            }
        })
    }

    fn load_account_character_count_like_cpp(
        &self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<u64>> {
        let count = *self.char_count.lock().unwrap();
        Box::pin(async move { AdminLoad::Loaded(count) })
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

    fn reorder_characters_like_cpp(
        &self,
        account_id: u32,
        entries: Vec<(u64, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        self.reorders.lock().unwrap().push((account_id, entries));
        Box::pin(async { AdminMut::Applied })
    }

    fn load_last_char_undelete_like_cpp(
        &self,
        _battlenet_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<u32>> {
        let last = *self.last_undelete.lock().unwrap();
        Box::pin(async move {
            match last {
                Some(ts) => AdminLoad::Loaded(ts),
                None => AdminLoad::NotFound,
            }
        })
    }

    fn load_deleted_character_info_like_cpp(
        &self,
        guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<CharacterDeletedInfoLikeCpp>> {
        let found = self
            .deleted_info
            .lock()
            .unwrap()
            .clone()
            .filter(|info| info.guid == guid);
        Box::pin(async move {
            match found {
                Some(info) => AdminLoad::Loaded(info),
                None => AdminLoad::NotFound,
            }
        })
    }

    fn restore_deleted_character_like_cpp(
        &self,
        guid: u64,
        account_id: u32,
        battlenet_account_id: u32,
        name: &str,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        self.restored.lock().unwrap().push((
            guid,
            account_id,
            battlenet_account_id,
            name.to_owned(),
        ));
        Box::pin(async { AdminMut::Applied })
    }
}

struct DeletedEnumPortFixture {
    deleted_rows: Vec<CharacterEnumerationRowLikeCpp>,
}

impl CharacterEnumerationPersistencePortLikeCpp for DeletedEnumPortFixture {
    fn load_character_enumeration_like_cpp<'a>(
        &'a self,
        _request: CharacterEnumerationRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, CharacterEnumerationLoadOutcomeLikeCpp> {
        Box::pin(async {
            CharacterEnumerationLoadOutcomeLikeCpp::Loaded {
                rows: Vec::new(),
                expired_ban_cleanup_error: None,
            }
        })
    }

    fn load_deleted_character_enumeration_like_cpp<'a>(
        &'a self,
        _request: CharacterEnumerationRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, CharacterEnumerationLoadOutcomeLikeCpp> {
        let rows = self.deleted_rows.clone();
        Box::pin(async move {
            CharacterEnumerationLoadOutcomeLikeCpp::Loaded {
                rows,
                expired_ban_cleanup_error: None,
            }
        })
    }
}

#[tokio::test]
async fn lobby_services_wire_namegen_reorder_deleted_enum_and_undelete_flow() {
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        701,
        "P2161_LOBBY".into(),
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
    session.set_battlenet_account_id(9_701);
    session.set_state(SessionState::Authed);

    // 1. NameGen.db2 lookup through ChrRacesStore.
    let mut races = ChrRacesStore::from_entries([]);
    races.insert_name_gen_entry_like_cpp(1, 0, "Arthas");
    races.insert_name_gen_entry_like_cpp(1, 1, "Jaina");
    session.set_chr_races_store(Arc::new(races));

    let admin_port = Arc::new(LobbyAdminPortFixture::default());

    let live_guid = ObjectGuid::create_player(1, 100);
    let del_guid = ObjectGuid::create_player(1, 200);
    SessionHubHostLikeCpp::core_mut(&mut session).set_legit_characters(vec![live_guid]);

    let enum_port = Arc::new(DeletedEnumPortFixture {
        deleted_rows: vec![CharacterEnumerationRowLikeCpp {
            guid_low: 200,
            name: "FallenHero".into(),
            race: 1,
            class: 1,
            gender: 0,
            level: 80,
            zone: 12,
            map: 0,
            position_x: 1.0,
            position_y: 2.0,
            position_z: 3.0,
            guild_id: 0,
            player_flags: 0,
            at_login_flags: 0,
            pet_entry: 0,
            pet_display_id: 0,
            pet_level: 0,
            equipment_cache: String::new(),
            banned_guid: 0,
            list_slot: 0,
            last_played_time: 1000,
            active_talent_group: 0,
            last_login_build: 54261,
            declined_genitive: String::new(),
            customizations: vec![],
        }],
    });
    session.set_required_persistence_capabilities_like_cpp(
        SessionPersistencePortsLikeCpp::required_like_cpp(
            SessionAdmissionPersistenceLikeCpp::default()
                .with_character_administration_like_cpp(Arc::clone(&admin_port) as _)
                .with_character_enumeration_like_cpp(enum_port),
            Default::default(),
            Default::default(),
            Default::default(),
        ),
    );

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.support_feature_policy = Arc::new(SupportFeaturePolicyLikeCpp {
        character_undelete_enabled: false,
        character_undelete_cooldown_secs: 3_600,
        max_characters_per_realm: 2,
        ..Default::default()
    });

    // 1a. Random name (male Human -> "Arthas", female Human -> "Jaina", invalid race -> silent).
    let make_rand = |race: u8, sex: u8| {
        let mut w = WorldPacket::new_empty();
        w.write_uint8(race);
        w.write_uint8(sex);
        WorldPacket::from_bytes(w.data())
    };
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GenerateRandomCharacterName,
        make_rand(1, 0),
    )
    .await;
    let ops = drain_opcodes(&srx);
    assert_eq!(ops.len(), 1);
    assert_eq!(
        ops[0].0,
        ServerOpcodes::GenerateRandomCharacterNameResult as u16
    );
    let mut r = WorldPacket::from_bytes(&ops[0].1[2..]);
    assert!(r.read_bit().unwrap());
    let len = r.read_bits(6).unwrap() as usize;
    assert_eq!(r.read_string(len).unwrap(), "Arthas");

    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GenerateRandomCharacterName,
        make_rand(99, 0),
    )
    .await;
    assert!(
        drain_opcodes(&srx).is_empty(),
        "invalid race must not reply"
    );

    // 2. ReorderCharacters persists slot changes via CharacterAdministrationPersistencePortLikeCpp.
    let mut reorder_pkt = WorldPacket::new_empty();
    reorder_pkt.write_bits(2, 9);
    reorder_pkt.flush_bits();
    reorder_pkt.write_packed_guid(&live_guid);
    reorder_pkt.write_uint8(1);
    reorder_pkt.write_packed_guid(&ObjectGuid::create_player(1, 101));
    reorder_pkt.write_uint8(0);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::ReorderCharacters,
        WorldPacket::from_bytes(reorder_pkt.data()),
    )
    .await;
    assert_eq!(
        *admin_port.reorders.lock().unwrap(),
        vec![(701, vec![(100, 1), (101, 0)])]
    );

    // 3. EnumCharactersDeletedByClient returns SMSG_ENUM_CHARACTERS_RESULT with IsDeletedCharacters=true
    //    and preserves existing legit_characters.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::EnumCharactersDeletedByClient,
        WorldPacket::new_empty(),
    )
    .await;
    let enum_ops = drain_opcodes(&srx);
    assert_eq!(enum_ops.len(), 1);
    assert_eq!(enum_ops[0].0, ServerOpcodes::EnumCharactersResult as u16);
    let mut er = WorldPacket::from_bytes(&enum_ops[0].1[2..]);
    assert!(er.read_bit().unwrap(), "Success bit must be true");
    assert!(
        er.read_bit().unwrap(),
        "IsDeletedCharacters bit must be true"
    );
    assert_eq!(er.read_int32().unwrap(), 1, "1 deleted character row");
    assert!(
        SessionHubHostLikeCpp::core(&session).is_legit_character(&live_guid),
        "deleted enum must preserve live legit_characters"
    );
    assert!(
        !SessionHubHostLikeCpp::core(&session).is_legit_character(&del_guid),
        "deleted enum must not insert deleted GUID into live legit_characters"
    );

    // 4. GetUndeleteCharacterCooldownStatus: recent undelete -> on_cooldown=true.
    let now = wow_world_core::session::connection_identity::unix_now() as u32;
    *admin_port.last_undelete.lock().unwrap() = Some(now.saturating_sub(100));
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GetUndeleteCharacterCooldownStatus,
        WorldPacket::new_empty(),
    )
    .await;
    let cd_ops = drain_opcodes(&srx);
    assert_eq!(
        cd_ops[0].0,
        ServerOpcodes::UndeleteCooldownStatusResponse as u16
    );
    let mut cdr = WorldPacket::from_bytes(&cd_ops[0].1[2..]);
    let on_cd = cdr.read_bit().unwrap();
    let max_cd = cdr.read_int32().unwrap();
    let cur_cd = cdr.read_int32().unwrap();
    assert!(on_cd);
    assert_eq!(max_cd, 3_600);
    assert!(cur_cd > 3_400 && cur_cd <= 3_500);

    // 5. UndeleteCharacter: test all 6 C++ gates!
    let make_undelete = |token: i32, guid: ObjectGuid| {
        let mut w = WorldPacket::new_empty();
        w.write_int32(token);
        w.write_packed_guid(&guid);
        WorldPacket::from_bytes(w.data())
    };
    let read_undelete_result = |rx: &flume::Receiver<Vec<u8>>| -> u32 {
        let ops = drain_opcodes(rx);
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].0, ServerOpcodes::UndeleteCharacterResponse as u16);
        let mut r = WorldPacket::from_bytes(&ops[0].1[2..]);
        let _token = r.read_int32().unwrap();
        r.read_uint32().unwrap()
    };

    // 5a. Disabled
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UndeleteCharacter,
        make_undelete(1, del_guid),
    )
    .await;
    assert_eq!(
        read_undelete_result(&srx),
        CharacterUndeleteResult::Disabled as u32
    );

    // Enable feature for remaining checks.
    catalogs.support_feature_policy = Arc::new(SupportFeaturePolicyLikeCpp {
        character_undelete_enabled: true,
        character_undelete_cooldown_secs: 3_600,
        max_characters_per_realm: 2,
        ..Default::default()
    });

    // 5b. Active cooldown
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UndeleteCharacter,
        make_undelete(2, del_guid),
    )
    .await;
    assert_eq!(
        read_undelete_result(&srx),
        CharacterUndeleteResult::Cooldown as u32
    );

    // Clear cooldown.
    *admin_port.last_undelete.lock().unwrap() = Some(1);

    // 5c. Missing deleted character -> CharCreate
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UndeleteCharacter,
        make_undelete(3, del_guid),
    )
    .await;
    assert_eq!(
        read_undelete_result(&srx),
        CharacterUndeleteResult::CharCreate as u32
    );

    // 5d. Wrong account -> Unknown
    *admin_port.deleted_info.lock().unwrap() = Some(CharacterDeletedInfoLikeCpp {
        guid: 200,
        name: "FallenHero".into(),
        account_id: 999,
        delete_date: 100,
    });
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UndeleteCharacter,
        make_undelete(4, del_guid),
    )
    .await;
    assert_eq!(
        read_undelete_result(&srx),
        CharacterUndeleteResult::Unknown as u32
    );

    // 5e. Name taken -> NameTakenByThisAccount
    *admin_port.deleted_info.lock().unwrap() = Some(CharacterDeletedInfoLikeCpp {
        guid: 200,
        name: "FallenHero".into(),
        account_id: 701,
        delete_date: 100,
    });
    *admin_port.name_taken.lock().unwrap() = true;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UndeleteCharacter,
        make_undelete(5, del_guid),
    )
    .await;
    assert_eq!(
        read_undelete_result(&srx),
        CharacterUndeleteResult::NameTakenByThisAccount as u32
    );
    *admin_port.name_taken.lock().unwrap() = false;

    // 5f. Realm character cap reached -> CharCreate
    *admin_port.char_count.lock().unwrap() = 2;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UndeleteCharacter,
        make_undelete(6, del_guid),
    )
    .await;
    assert_eq!(
        read_undelete_result(&srx),
        CharacterUndeleteResult::CharCreate as u32
    );

    // 5g. Valid undelete -> Ok + restore persisted!
    *admin_port.char_count.lock().unwrap() = 1;
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UndeleteCharacter,
        make_undelete(7, del_guid),
    )
    .await;
    assert_eq!(
        read_undelete_result(&srx),
        CharacterUndeleteResult::Ok as u32
    );
    assert_eq!(
        *admin_port.restored.lock().unwrap(),
        vec![(200, 701, 9_701, "FallenHero".to_string())]
    );
}

#[tokio::test]
async fn query_corpse_transport_enforces_raid_and_returns_corpse_transport_offset() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);

    let owner_guid = ObjectGuid::create_player(1, 61_501);
    let ally_guid = ObjectGuid::create_player(1, 61_502);
    let stranger_guid = ObjectGuid::create_player(1, 61_503);
    let transport_guid = ObjectGuid::create_transport(HighGuid::Transport, 9_001);
    let other_transport_guid = ObjectGuid::create_transport(HighGuid::Transport, 9_002);
    let corpse_guid = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 0, 0, 0, 501);
    let expected_offset = Position::new(3.5, -2.0, 1.25, 0.75);

    {
        let mut corpse = Corpse::new(CorpseType::ResurrectablePve);
        corpse.world_mut().object_mut().create(corpse_guid);
        corpse.world_mut().set_map(0, 0).unwrap();
        corpse
            .world_mut()
            .relocate(Position::new(10.0, 20.0, 5.0, 0.0));
        corpse.set_owner_guid(owner_guid);
        corpse.set_transport_guid(transport_guid);
        corpse.set_transport_offset(expected_offset);
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        map.add_corpse_to_map_like_cpp(corpse).unwrap();
    }

    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let group_registry = Arc::new(GroupRegistry::new());
    let pending_invites = Arc::new(PendingInvites::new());
    let mut group = GroupInfo::new(owner_guid);
    assert!(group.add_member(ally_guid));
    let gid = group.group_guid;
    group_registry.register_group_like_cpp(gid, group);
    let group_obj_guid = ObjectGuid::create_group(gid);

    let make_player_session = |guid: ObjectGuid, name: &str, in_group: bool| {
        let (_ptx, prx) = flume::bounded(8);
        let (stx, srx) = flume::unbounded();
        let (rtx, _rrx) = flume::unbounded();
        let (cmd_tx, _cmd_rx) = flume::unbounded();
        let (phase_tx, _phase_rx) = flume::unbounded();
        let pos = Position::new(10.0, 20.0, 5.0, 0.0);
        let handle = {
            let mut g = canonical.lock().unwrap();
            let mut p = Player::new(Some(guid.counter() as u64), false);
            p.unit_mut().world_mut().object_mut().create(guid);
            p.unit_mut().set_death_state(DeathState::Alive);
            if in_group {
                p.set_group_like_cpp(Some(PlayerGroupState {
                    group_guid: group_obj_guid,
                    leader_guid: owner_guid,
                    role_mask: 0,
                    subgroup: 0,
                }));
            }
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
                    1,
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
        let mut s = WorldSession::new(
            guid.counter() as u32,
            format!("P2161_{name}"),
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
        s.set_canonical_map_manager(Arc::clone(&canonical));
        s.set_player_registry(Arc::clone(&registry));
        s.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut s);
            core.player_guid = Some(guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = 0;
            core.install_realm_send_channel_for_test(rtx);
        }
        s.set_state(SessionState::LoggedIn);
        (s, srx)
    };

    let (mut owner_session, owner_rx) = make_player_session(owner_guid, "Owner", true);
    let (mut ally_session, ally_rx) = make_player_session(ally_guid, "Ally", true);
    let (mut stranger_session, stranger_rx) = make_player_session(stranger_guid, "Stranger", false);
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let make_query = |player: ObjectGuid, transport: ObjectGuid| {
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&player);
        w.write_packed_guid(&transport);
        WorldPacket::from_bytes(w.data())
    };
    let read_resp = |rx: &flume::Receiver<Vec<u8>>| -> (ObjectGuid, f32, f32, f32, f32) {
        let ops = drain_opcodes(rx);
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].0, ServerOpcodes::CorpseTransportQuery as u16);
        let mut r = WorldPacket::from_bytes(&ops[0].1[2..]);
        let p = r.read_packed_guid().unwrap();
        let x = r.read_float().unwrap();
        let y = r.read_float().unwrap();
        let z = r.read_float().unwrap();
        let o = r.read_float().unwrap();
        (p, x, y, z, o)
    };

    // 1. Self query with matching transport returns exact offset & facing.
    dispatch(
        &mut owner_session,
        &catalogs,
        ClientOpcodes::QueryCorpseTransport,
        make_query(owner_guid, transport_guid),
    )
    .await;
    assert_eq!(read_resp(&owner_rx), (owner_guid, 3.5, -2.0, 1.25, 0.75));

    // 2. Self query with wrong transport returns zeroed offset.
    dispatch(
        &mut owner_session,
        &catalogs,
        ClientOpcodes::QueryCorpseTransport,
        make_query(owner_guid, other_transport_guid),
    )
    .await;
    assert_eq!(read_resp(&owner_rx), (owner_guid, 0.0, 0.0, 0.0, 0.0));

    // 3. Same-group ally query with matching transport returns exact offset & facing.
    dispatch(
        &mut ally_session,
        &catalogs,
        ClientOpcodes::QueryCorpseTransport,
        make_query(owner_guid, transport_guid),
    )
    .await;
    assert_eq!(read_resp(&ally_rx), (owner_guid, 3.5, -2.0, 1.25, 0.75));

    // 4. Non-group stranger query returns zeroed offset even with matching transport.
    dispatch(
        &mut stranger_session,
        &catalogs,
        ClientOpcodes::QueryCorpseTransport,
        make_query(owner_guid, transport_guid),
    )
    .await;
    assert_eq!(read_resp(&stranger_rx), (owner_guid, 0.0, 0.0, 0.0, 0.0));
}
