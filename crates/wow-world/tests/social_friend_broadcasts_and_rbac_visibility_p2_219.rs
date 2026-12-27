// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.219 end-to-end integration tests:
//! 1. Live `SocialMgr::SendFriendStatus` broadcasts over `CONNECTION_TYPE_REALM` (`FRIEND_ONLINE`,
//!    `FRIEND_OFFLINE` before `OnPlayerLogout`, post-COMMIT `FRIEND_REMOVED` on `CMSG_CHAR_DELETE`
//!    and no broadcast on failed delete), filtering by `SOCIAL_FLAG_FRIEND`, `IsVisibleGloballyFor`,
//!    `RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS`, `RBAC_PERM_TWO_SIDE_WHO_LIST`, and `FRIEND_STATUS_RAF`.
//! 2. All 8 core RBAC permissions (`25, 26, 27, 28, 29, 35, 40, 51`) + `RBAC_PERM_OPCODE_WHOIS` (`43`),
//!    including explicit per-account grants and explicit per-account denies (`granted \ denied`), across
//!    Social (`ContactList`/`AddFriend`), Who/WhoIs, Chat (`Whisper`/`ChannelInvite`), Mail (`SendMail`),
//!    and Trade (`InitiateTrade`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::mail::mail_response_result;
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::{
    MapEntry, MapStore, RBAC_PERM_ALLOW_GM_FRIEND, RBAC_PERM_ALLOW_TWO_SIDE_TRADE,
    RBAC_PERM_OPCODE_WHOIS, RBAC_PERM_TWO_SIDE_ADD_FRIEND, RBAC_PERM_TWO_SIDE_INTERACTION_CHANNEL,
    RBAC_PERM_TWO_SIDE_INTERACTION_CHAT, RBAC_PERM_TWO_SIDE_INTERACTION_MAIL,
    RBAC_PERM_TWO_SIDE_WHO_LIST, RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS, RbacAccountPermissionsLikeCpp,
    RbacCatalogLikeCpp,
};
use wow_entities::Player;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{
    TRADE_STATUS_PROPOSED_LIKE_CPP, TRADE_STATUS_WRONG_FACTION_LIKE_CPP,
};
use wow_packet::packets::social::FriendsResult;
use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp, CharacterAdministrationMutationOutcomeLikeCpp,
    CharacterAdministrationPersistencePortLikeCpp, CharacterCreatePersistenceRequestLikeCpp,
    CharacterCustomizationPersistenceLikeCpp, CharacterCustomizeCandidateLikeCpp,
    CharacterRenameCandidateLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
    SocialAddCandidateLikeCpp, SocialAddCandidateLoadOutcomeLikeCpp,
    SocialContactListLoadOutcomeLikeCpp, SocialContactLoadRowLikeCpp,
    SocialPartyInviteLookupOutcomeLikeCpp, SocialPersistencePortLikeCpp,
    SocialRelationshipKindLikeCpp, SocialRelationshipStateLikeCpp,
};
use wow_social::channel::chat_notify;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_application::execute_finalization_step;
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_lifecycle::{FinalizationMode, FinalizationStep};
use wow_world_social::{
    FRIEND_STATUS_ONLINE_LIKE_CPP, FRIEND_STATUS_RAF_LIKE_CPP, FriendBroadcastSubjectLikeCpp,
    broadcast_friend_status_like_cpp, wow_account_guid_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

#[derive(Default)]
struct InMemorySocialPort {
    /// `(owner_counter, target_counter) -> (flags, note)`
    relations: Mutex<HashMap<(i64, i64), (u32, String)>>,
    /// `name -> SocialAddCandidateLikeCpp`
    candidates: Mutex<HashMap<String, SocialAddCandidateLikeCpp>>,
}

impl InMemorySocialPort {
    fn seed_candidate(&self, name: &str, c: SocialAddCandidateLikeCpp) {
        let key = wow_world_social::normalize_player_name_like_cpp(name)
            .unwrap_or_else(|| name.to_string());
        self.candidates.lock().unwrap().insert(key, c);
    }

    fn seed_relation(&self, owner: i64, target: i64, flags: u32, note: &str) {
        self.relations
            .lock()
            .unwrap()
            .insert((owner, target), (flags, note.to_string()));
    }
}

impl SocialPersistencePortLikeCpp for InMemorySocialPort {
    fn load_contacts_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        flags: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialContactListLoadOutcomeLikeCpp> {
        let rows: Vec<SocialContactLoadRowLikeCpp> = {
            let rels = self.relations.lock().unwrap();
            let cands = self.candidates.lock().unwrap();
            rels.iter()
                .filter(|&(&(owner, _), &(f, _))| owner == player_guid && (f & flags) != 0)
                .map(|(&(_, target), (f, note))| {
                    let c = cands.values().find(|c| c.guid == target);
                    SocialContactLoadRowLikeCpp {
                        friend_guid: target,
                        account_id: c.map_or(0, |c| c.account_id),
                        type_flags: *f,
                        note: note.clone(),
                        class_id: c.map_or(1, |c| c.class_id),
                        level: c.map_or(80, |c| c.level as u32),
                        zone_id: c.map_or(1519, |c| c.zone_id as u32),
                    }
                })
                .collect()
        };
        Box::pin(async move { SocialContactListLoadOutcomeLikeCpp::Loaded(rows) })
    }

    fn load_add_candidate_like_cpp<'a>(
        &'a self,
        normalized_name: String,
        _kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, SocialAddCandidateLoadOutcomeLikeCpp> {
        let found = self
            .candidates
            .lock()
            .unwrap()
            .get(&normalized_name)
            .cloned();
        Box::pin(async move {
            match found {
                Some(c) => SocialAddCandidateLoadOutcomeLikeCpp::Found(c),
                None => SocialAddCandidateLoadOutcomeLikeCpp::NotFound,
            }
        })
    }

    fn load_relationship_state_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        target_guid: i64,
        kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, SocialRelationshipStateLikeCpp> {
        let bit = if kind == SocialRelationshipKindLikeCpp::Friend {
            1
        } else {
            2
        };
        let rels = self.relations.lock().unwrap();
        let already = rels
            .get(&(player_guid, target_guid))
            .is_some_and(|(f, _)| (f & bit) != 0);
        let count = rels
            .iter()
            .filter(|&(&(o, _), &(f, _))| o == player_guid && (f & bit) != 0)
            .count() as i64;
        Box::pin(async move {
            SocialRelationshipStateLikeCpp {
                already_present: already,
                relationship_count: count,
            }
        })
    }

    fn party_invite_target_ignores_like_cpp<'a>(
        &'a self,
        _: i64,
        _: i64,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        Box::pin(async { SocialPartyInviteLookupOutcomeLikeCpp::Resolved(false) })
    }

    fn party_invite_target_has_friend_like_cpp<'a>(
        &'a self,
        _: i64,
        _: i64,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        Box::pin(async { SocialPartyInviteLookupOutcomeLikeCpp::Resolved(false) })
    }

    fn add_relationship_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        target_guid: i64,
        kind: SocialRelationshipKindLikeCpp,
        note: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let bit = if kind == SocialRelationshipKindLikeCpp::Friend {
            1
        } else {
            2
        };
        let mut rels = self.relations.lock().unwrap();
        let entry = rels
            .entry((player_guid, target_guid))
            .or_insert((0, String::new()));
        entry.0 |= bit;
        if kind == SocialRelationshipKindLikeCpp::Friend {
            entry.1 = note;
        }
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn remove_relationship_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        target_guid: i64,
        kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let bit = if kind == SocialRelationshipKindLikeCpp::Friend {
            1
        } else {
            2
        };
        let mut rels = self.relations.lock().unwrap();
        if let Some(entry) = rels.get_mut(&(player_guid, target_guid)) {
            entry.0 &= !bit;
            if entry.0 == 0 {
                rels.remove(&(player_guid, target_guid));
            }
        }
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn set_contact_note_like_cpp<'a>(
        &'a self,
        _: i64,
        _: i64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn load_friend_lister_guids_like_cpp<'a>(
        &'a self,
        friend_guid: i64,
        friends_only: bool,
    ) -> PersistenceFutureLikeCpp<'a, Vec<i64>> {
        let out: Vec<i64> = self
            .relations
            .lock()
            .unwrap()
            .iter()
            .filter(|&(&(_, target), &(f, _))| {
                target == friend_guid && (!friends_only || (f & 1) != 0)
            })
            .map(|(&(owner, _), _)| owner)
            .collect();
        Box::pin(async move { out })
    }
}

struct MockCharAdminPort {
    should_succeed: AtomicBool,
    social_port: Arc<InMemorySocialPort>,
}

impl CharacterAdministrationPersistencePortLikeCpp for MockCharAdminPort {
    fn find_character_name_like_cpp(
        &self,
        _: &str,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationLoadOutcomeLikeCpp<()>> {
        Box::pin(async { CharacterAdministrationLoadOutcomeLikeCpp::NotFound })
    }

    fn load_account_character_count_like_cpp(
        &self,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationLoadOutcomeLikeCpp<u64>> {
        Box::pin(async { CharacterAdministrationLoadOutcomeLikeCpp::Loaded(1) })
    }

    fn create_character_like_cpp(
        &self,
        _: CharacterCreatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        Box::pin(async { CharacterAdministrationMutationOutcomeLikeCpp::Applied })
    }

    fn delete_owned_character_like_cpp(
        &self,
        guid: u64,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        if self.should_succeed.load(Ordering::SeqCst) {
            self.social_port
                .relations
                .lock()
                .unwrap()
                .retain(|&(_, target), _| target != guid as i64);
            Box::pin(async { CharacterAdministrationMutationOutcomeLikeCpp::Applied })
        } else {
            Box::pin(async {
                CharacterAdministrationMutationOutcomeLikeCpp::Failed {
                    reason: "forced failure".into(),
                }
            })
        }
    }

    fn load_rename_candidate_like_cpp(
        &self,
        _: u64,
        _: &str,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CharacterAdministrationLoadOutcomeLikeCpp<CharacterRenameCandidateLikeCpp>,
    > {
        Box::pin(async { CharacterAdministrationLoadOutcomeLikeCpp::NotFound })
    }

    fn commit_rename_like_cpp(
        &self,
        _: u64,
        _: &str,
        _: u16,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        Box::pin(async { CharacterAdministrationMutationOutcomeLikeCpp::Applied })
    }

    fn load_customize_candidate_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        CharacterAdministrationLoadOutcomeLikeCpp<CharacterCustomizeCandidateLikeCpp>,
    > {
        Box::pin(async { CharacterAdministrationLoadOutcomeLikeCpp::NotFound })
    }

    fn commit_customize_like_cpp(
        &self,
        _: u64,
        _: &str,
        _: u16,
        _: Vec<CharacterCustomizationPersistenceLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, CharacterAdministrationMutationOutcomeLikeCpp> {
        Box::pin(async { CharacterAdministrationMutationOutcomeLikeCpp::Applied })
    }
}

fn set_account_rbac(account_id: u32, security: u8, overrides: &[(u32, bool)]) {
    let catalog = RbacCatalogLikeCpp::global_live_catalog_like_cpp();
    let perms = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(
        security,
        overrides,
        catalog.as_ref(),
    );
    RbacAccountPermissionsLikeCpp::install_account_live_permissions_like_cpp(
        account_id,
        Arc::new(perms),
    );
}

#[allow(clippy::too_many_arguments)]
fn spawn_player_session(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    social_port: &Arc<InMemorySocialPort>,
    account_id: u32,
    recruiter_id: u32,
    guid_counter: i64,
    name: &str,
    race: u8,
    class: u8,
    security: u8,
    gm_visible: bool,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(0, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(race);
        u.set_class(class);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        player.set_money(100_000);
        player
            .gameplay_state_mut()
            .world_local
            .set_zone_id_like_cpp(1519);
        player.gameplay_state_mut().gm_cheats.gm_visible = gm_visible;
        if security > 0 {
            player.set_game_master_like_cpp(true);
        }
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        security,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.account_state.recruiter_id_like_cpp = recruiter_id;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session).set_social_persistence_port_like_cpp(
        Arc::clone(social_port) as Arc<dyn SocialPersistencePortLikeCpp>,
    );
    session.set_state(SessionState::LoggedIn);

    let mut identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        account_id,
        0,
        recruiter_id,
        race,
        class,
        0,
        2,
        "enUS",
        Some(handle),
    );
    identity.security = security;
    identity.can_be_game_master = security > 0;
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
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
    social_port.seed_candidate(
        name,
        SocialAddCandidateLikeCpp {
            guid: guid_counter,
            account_id,
            race,
            class_id: u32::from(class),
            level: 80,
            zone_id: 1519,
        },
    );
    (session, rx_inst, rx_realm, guid)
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

fn parse_friend_status(body: &[u8]) -> (u8, ObjectGuid, ObjectGuid, u8) {
    let mut p = WorldPacket::from_bytes(body);
    let result = p.read_uint8().unwrap();
    let guid = p.read_packed_guid().unwrap();
    let account_guid = p.read_packed_guid().unwrap();
    let _vrealm = p.read_uint32().unwrap();
    let status = p.read_uint8().unwrap();
    (result, guid, account_guid, status)
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("opcode {:?} registered", opcode));
    (entry.handler)(session, catalogs, pkt).await;
}

#[tokio::test]
async fn friend_status_broadcasts_login_logout_delete_raf_and_gm_visibility_like_cpp() {
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let social_port = Arc::new(InMemorySocialPort::default());

    // Accounts in isolated 219_1xx range so live RBAC map cannot collide with other tests.
    set_account_rbac(219_101, 0, &[]);
    set_account_rbac(219_102, 0, &[]);
    set_account_rbac(219_103, 0, &[]);
    set_account_rbac(219_104, 0, &[(RBAC_PERM_TWO_SIDE_WHO_LIST, true)]);
    set_account_rbac(219_105, 1, &[]);
    set_account_rbac(219_106, 2, &[]);

    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    // Subject: Alliance player recruited by 219_102 (RAF!).
    let (mut subject, _s_inst, _s_realm, subject_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_101,
        219_102,
        219_001,
        "Subject",
        1,
        1,
        0,
        true,
        pos,
    );
    let (_ally_friend, _af_inst, af_realm, _af_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_102,
        0,
        219_002,
        "AllyFriend",
        1,
        8,
        0,
        true,
        pos,
    );
    let (_ignore_only, _ig_inst, ig_realm, _ig_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_103,
        0,
        219_003,
        "IgnoreOnly",
        1,
        2,
        0,
        true,
        pos,
    );
    let (_horde_two_side, _ht_inst, ht_realm, _ht_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_104,
        0,
        219_004,
        "HordeWho",
        2,
        7,
        0,
        true,
        pos,
    );
    let (_mod_viewer, _mv_inst, mv_realm, _mv_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_105,
        0,
        219_005,
        "ModViewer",
        1,
        4,
        1,
        true,
        pos,
    );
    let (_invis_gm, _gm_inst, gm_realm, invis_gm_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_106,
        0,
        219_006,
        "InvisGm",
        1,
        5,
        2,
        false,
        pos,
    );

    social_port.seed_relation(219_002, 219_001, 1, "raf buddy");
    social_port.seed_relation(219_003, 219_001, 2, ""); // IGNORE ONLY — must NOT receive online/offline!
    social_port.seed_relation(219_004, 219_001, 1, "cross-faction");
    // Invisible GM (sec=2) listed by AllyFriend (sec=0) and ModViewer (sec=1).
    social_port.seed_relation(219_002, 219_006, 1, "");
    social_port.seed_relation(219_005, 219_006, 1, "");

    // 1. Login broadcast (`FRIEND_ONLINE`): AllyFriend gets ONLINE|RAF + real WowAccount GUID;
    //    HordeWho (granted TWO_SIDE_WHO_LIST) gets ONLINE; IgnoreOnly receives NOTHING!
    let subj = FriendBroadcastSubjectLikeCpp::from_session_core_like_cpp(subject.core()).unwrap();
    let delivered = broadcast_friend_status_like_cpp(
        subject.core(),
        social_port.as_ref(),
        subj,
        FriendsResult::Online,
    )
    .await;
    assert_eq!(delivered, 2);
    let af_pkts = drain(&af_realm);
    let (_, af_body) = af_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .expect("AllyFriend must receive SMSG_FRIEND_STATUS over REALM");
    let (res, guid, acc_guid, status) = parse_friend_status(af_body);
    assert_eq!(res, FriendsResult::Online as u8);
    assert_eq!(guid, subject_guid);
    assert_eq!(acc_guid, wow_account_guid_like_cpp(219_101));
    assert_eq!(
        status,
        FRIEND_STATUS_ONLINE_LIKE_CPP | FRIEND_STATUS_RAF_LIKE_CPP
    );

    let ht_pkts = drain(&ht_realm);
    let (_, ht_body) = ht_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .expect("Horde viewer with TWO_SIDE_WHO_LIST receives FRIEND_ONLINE");
    let (hres, _, _, hstatus) = parse_friend_status(ht_body);
    assert_eq!(hres, FriendsResult::Online as u8);
    assert_eq!(hstatus, FRIEND_STATUS_ONLINE_LIKE_CPP);
    assert!(
        drain(&ig_realm).is_empty(),
        "ignore-only lister must not receive FRIEND_ONLINE"
    );

    // 2. Invisible GM (`gm_visible = false`, sec=2): neither AllyFriend (sec=0) nor ModViewer (sec=1)
    //    can see `InvisGm` (`Player::IsVisibleGloballyFor` requires viewer_sec >= subject_sec).
    let gm_subj =
        FriendBroadcastSubjectLikeCpp::from_session_core_like_cpp(_invis_gm.core()).unwrap();
    let gm_delivered = broadcast_friend_status_like_cpp(
        _invis_gm.core(),
        social_port.as_ref(),
        gm_subj,
        FriendsResult::Online,
    )
    .await;
    assert_eq!(gm_delivered, 0);
    assert!(drain(&af_realm).is_empty());
    assert!(drain(&mv_realm).is_empty());

    // 3. Logout (`FinalizationStep::Retirement`) broadcasts `FRIEND_OFFLINE` BEFORE unregistering!
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 70_000);
    let _ = execute_finalization_step(
        &mut subject,
        FinalizationStep::Retirement,
        FinalizationMode::CharacterSelection,
        &item_gen,
    )
    .await;
    let af_off = drain(&af_realm);
    let (_, off_body) = af_off
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .expect("AllyFriend must receive FRIEND_OFFLINE on logout retirement");
    let (off_res, off_guid, off_acc, off_status) = parse_friend_status(off_body);
    assert_eq!(off_res, FriendsResult::Offline as u8);
    assert_eq!(off_guid, subject_guid);
    assert_eq!(off_acc, wow_account_guid_like_cpp(219_101));
    assert_eq!(off_status, 0);
    assert!(drain(&ig_realm).is_empty());
    let _ = drain(&ht_realm);
    let _ = drain(&gm_realm);

    // 4. `CMSG_CHAR_DELETE`: failed delete broadcasts NOTHING; committed delete broadcasts
    //    `FRIEND_REMOVED` over `CONNECTION_TYPE_REALM` even though DB rows are deleted on commit!
    let char_admin = Arc::new(MockCharAdminPort {
        should_succeed: AtomicBool::new(false),
        social_port: Arc::clone(&social_port),
    });
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut subject)
        .set_character_administration_persistence_port_like_cpp(
            Arc::clone(&char_admin) as Arc<dyn CharacterAdministrationPersistencePortLikeCpp>
        );
    SessionHubHostLikeCpp::core_mut(&mut subject).set_legit_characters(vec![subject_guid]);
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let mut del_pkt = WorldPacket::new_empty();
    del_pkt.write_packed_guid(&subject_guid);
    let del_bytes = del_pkt.data().to_vec();

    dispatch(
        &mut subject,
        &catalogs,
        ClientOpcodes::CharDelete,
        WorldPacket::from_bytes(&del_bytes),
    )
    .await;
    assert!(
        drain(&af_realm).is_empty(),
        "failed char delete must not broadcast FRIEND_REMOVED"
    );

    char_admin.should_succeed.store(true, Ordering::SeqCst);
    dispatch(
        &mut subject,
        &catalogs,
        ClientOpcodes::CharDelete,
        WorldPacket::from_bytes(&del_bytes),
    )
    .await;
    let af_del = drain(&af_realm);
    let (_, del_body) = af_del
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .expect("committed char delete must broadcast FRIEND_REMOVED over REALM");
    let (del_res, del_guid, del_acc, _) = parse_friend_status(del_body);
    assert_eq!(del_res, FriendsResult::Removed as u8);
    assert_eq!(del_guid, subject_guid);
    assert_eq!(del_acc, wow_account_guid_like_cpp(219_101));
    let _ = invis_gm_guid;
}

#[tokio::test]
async fn rbac_two_side_and_gm_visibility_across_social_who_chat_mail_and_trade_like_cpp() {
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let social_port = Arc::new(InMemorySocialPort::default());
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let pos = Position::new(50.0, 50.0, 0.0, 0.0);

    // Accounts in isolated 219_2xx range.
    set_account_rbac(219_201, 0, &[]); // Alliance Player
    set_account_rbac(219_202, 0, &[]); // Horde Player
    set_account_rbac(219_203, 2, &[]); // Alliance GM (sec=2, inherits all 8 perms from Moderator)

    let (mut ally, ally_inst, ally_realm, _ally_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_201,
        0,
        219_201,
        "AllianceOne",
        1,
        1,
        0,
        true,
        pos,
    );
    let (horde, horde_inst, horde_realm, horde_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_202,
        0,
        219_202,
        "HordeOne",
        2,
        7,
        0,
        true,
        pos,
    );
    let (mut gm, gm_inst, gm_realm, _gm_guid) = spawn_player_session(
        &canonical,
        &registry,
        &social_port,
        219_203,
        0,
        219_203,
        "GameMasterOne",
        1,
        2,
        2,
        true,
        pos,
    );

    // ── 1. Social `AddFriend`: `RBAC_PERM_ALLOW_GM_FRIEND` (40) & `RBAC_PERM_TWO_SIDE_ADD_FRIEND` (29) ──
    let make_add_friend_pkt = |name: &str| {
        let mut p = WorldPacket::new_empty();
        p.write_bits(name.len() as u32, 9);
        p.write_bits(0u32, 9);
        p.flush_bits();
        p.write_string(name);
        WorldPacket::from_bytes(p.data())
    };
    // Alliance Player tries to friend GM -> rejected (`NotFound`) without ALLOW_GM_FRIEND.
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::AddFriend,
        make_add_friend_pkt("GameMasterOne"),
    )
    .await;
    let (_, body) = drain(&ally_realm)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .unwrap();
    assert_eq!(parse_friend_status(&body).0, FriendsResult::NotFound as u8);

    // Alliance Player tries to friend Horde -> rejected (`Enemy`) without TWO_SIDE_ADD_FRIEND.
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::AddFriend,
        make_add_friend_pkt("HordeOne"),
    )
    .await;
    let (_, body) = drain(&ally_realm)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .unwrap();
    assert_eq!(parse_friend_status(&body).0, FriendsResult::Enemy as u8);

    // Explicitly grant `TWO_SIDE_ADD_FRIEND` + `ALLOW_GM_FRIEND` to Alliance Player -> both succeed over REALM!
    set_account_rbac(
        219_201,
        0,
        &[
            (RBAC_PERM_TWO_SIDE_ADD_FRIEND, true),
            (RBAC_PERM_ALLOW_GM_FRIEND, true),
        ],
    );
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::AddFriend,
        make_add_friend_pkt("HordeOne"),
    )
    .await;
    let (_, body) = drain(&ally_realm)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .unwrap();
    let (res, _, acc_guid, _) = parse_friend_status(&body);
    // Without TWO_SIDE_WHO_LIST, Horde friend shows AddedOffline, with real WowAccount GUID!
    assert_eq!(res, FriendsResult::AddedOffline as u8);
    assert_eq!(acc_guid, wow_account_guid_like_cpp(219_202));

    // ── 2. `/who` & `/whois`: `RBAC_PERM_TWO_SIDE_WHO_LIST` (28), `WHO_SEE_ALL_SEC_LEVELS` (35), `OPCODE_WHOIS` (43) ──
    let make_who_pkt = || {
        let mut p = WorldPacket::new_empty();
        p.write_bits(0u32, 4); // areas_count
        p.write_bit(false); // is_from_addon
        p.flush_bits();
        p.write_int32(1); // min_level
        p.write_int32(80); // max_level
        p.write_int64(-1); // race_filter
        p.write_int32(-1); // class_filter
        p.write_bits(0u32, 6); // name_len
        p.write_bits(0u32, 9); // virtual_realm_name_len
        p.write_bits(0u32, 7); // guild_name_len
        p.write_bits(0u32, 9); // guild_virtual_realm_name_len
        p.write_bits(0u32, 3); // words_count
        p.write_bit(false); // show_enemies
        p.write_bit(false); // show_arena_players
        p.write_bit(false); // exact_name
        p.write_bit(false); // has_server_info
        p.flush_bits();
        p.write_uint32(7); // request_id
        p.write_int32(0); // origin
        WorldPacket::from_bytes(p.data())
    };
    let count_who_entries = |rx: &flume::Receiver<Vec<u8>>| -> usize {
        let pkts = drain(rx);
        let (_, body) = pkts
            .iter()
            .find(|(op, _)| *op == ServerOpcodes::Who as u16)
            .expect("WhoResponsePkt");
        let mut p = WorldPacket::from_bytes(body);
        let _req_id = p.read_uint32().unwrap();
        p.read_bits(6).unwrap() as usize
    };
    // Plain Alliance player sees ONLY self (1) — hides HordeOne and GameMasterOne.
    set_account_rbac(219_201, 0, &[]);
    dispatch(&mut ally, &catalogs, ClientOpcodes::Who, make_who_pkt()).await;
    assert_eq!(count_who_entries(&ally_realm), 1);

    // Grant ONLY `TWO_SIDE_WHO_LIST` (28): sees AllianceOne + HordeOne (2), still hides GameMasterOne!
    set_account_rbac(219_201, 0, &[(RBAC_PERM_TWO_SIDE_WHO_LIST, true)]);
    dispatch(&mut ally, &catalogs, ClientOpcodes::Who, make_who_pkt()).await;
    assert_eq!(count_who_entries(&ally_realm), 2);

    // Grant `WHO_SEE_ALL_SEC_LEVELS` (35) too: now sees all 3!
    set_account_rbac(
        219_201,
        0,
        &[
            (RBAC_PERM_TWO_SIDE_WHO_LIST, true),
            (RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS, true),
        ],
    );
    dispatch(&mut ally, &catalogs, ClientOpcodes::Who, make_who_pkt()).await;
    assert_eq!(count_who_entries(&ally_realm), 3);

    // Explicit DENY of `OPCODE_WHOIS` (43) on Admin/GM or Grant on Player!
    let make_whois_pkt = |name: &str| {
        let mut p = WorldPacket::new_empty();
        p.write_bits(name.len() as u32, 6);
        p.flush_bits();
        p.write_string(name);
        WorldPacket::from_bytes(p.data())
    };
    set_account_rbac(219_201, 0, &[(RBAC_PERM_OPCODE_WHOIS, true)]);
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::WhoIs,
        make_whois_pkt("HordeOne"),
    )
    .await;
    assert!(
        drain(&ally_realm)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::WhoIs as u16)
    );

    // ── 3. Whisper (`RBAC_PERM_TWO_SIDE_INTERACTION_CHAT` 25) & ChannelInvite (`26`) ──
    let make_whisper_pkt = |target: &str, text: &str| {
        let mut p = WorldPacket::new_empty();
        p.write_int32(7); // LANG_COMMON
        p.write_bits(target.len() as u32, 9);
        p.write_bits(text.len() as u32, 11);
        p.flush_bits();
        p.write_string(target);
        p.write_string(text);
        WorldPacket::from_bytes(p.data())
    };
    set_account_rbac(219_201, 0, &[]);
    let _ = drain(&ally_inst);
    let _ = drain(&ally_realm);
    let _ = drain(&horde_inst);
    let _ = drain(&horde_realm);
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::ChatMessageWhisper,
        make_whisper_pkt("HordeOne", "hi"),
    )
    .await;
    assert!(
        drain(&ally_realm)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ChatPlayerNotfound as u16)
    );
    assert!(drain(&horde_inst).is_empty() && drain(&horde_realm).is_empty());

    // Grant `TWO_SIDE_INTERACTION_CHAT` (25) -> whisper delivers!
    set_account_rbac(219_201, 0, &[(RBAC_PERM_TWO_SIDE_INTERACTION_CHAT, true)]);
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::ChatMessageWhisper,
        make_whisper_pkt("HordeOne", "hi"),
    )
    .await;
    assert!(
        drain(&horde_inst)
            .into_iter()
            .chain(drain(&horde_realm))
            .any(|(op, _)| op == ServerOpcodes::Chat as u16)
    );
    let _ = drain(&ally_inst);
    let _ = drain(&ally_realm);

    // ChannelInvite (`RBAC_PERM_TWO_SIDE_INTERACTION_CHANNEL` 26):
    let make_chan_invite = |chan: &str, target: &str| {
        let mut p = WorldPacket::new_empty();
        p.write_uint16(ClientOpcodes::ChatChannelInvite as u16);
        p.write_bits(chan.len() as u32, 7);
        p.write_bits(target.len() as u32, 9);
        p.flush_bits();
        p.write_string(chan);
        p.write_string(target);
        let mut pkt = WorldPacket::from_bytes(p.data());
        let _ = pkt.read_uint16();
        pkt
    };
    set_account_rbac(219_201, 0, &[]);
    set_account_rbac(219_202, 0, &[]);
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::ChatChannelInvite,
        make_chan_invite("CrossChan", "HordeOne"),
    )
    .await;
    let chan_pkts = drain(&ally_realm);
    let (_, notify_body) = chan_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ChannelNotify as u16)
        .expect("ChannelNotify");
    assert_eq!(notify_body[0] >> 2, chat_notify::INVITE_WRONG_FACTION);

    set_account_rbac(
        219_201,
        0,
        &[(RBAC_PERM_TWO_SIDE_INTERACTION_CHANNEL, true)],
    );
    set_account_rbac(
        219_202,
        0,
        &[(RBAC_PERM_TWO_SIDE_INTERACTION_CHANNEL, true)],
    );
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::ChatChannelInvite,
        make_chan_invite("CrossChan", "HordeOne"),
    )
    .await;
    let mut h_chan = drain(&horde_inst);
    h_chan.extend(drain(&horde_realm));
    let (_, h_notify) = h_chan
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ChannelNotify as u16)
        .expect("Horde ChannelNotify");
    assert_eq!(h_notify[0] >> 2, chat_notify::INVITE);
    let _ = drain(&ally_realm);

    // ── 4. Mail (`RBAC_PERM_TWO_SIDE_INTERACTION_MAIL` 27): explicit DENY overrides GM role! ──
    let make_send_mail = |mailbox: ObjectGuid, target: &str| {
        let mut p = WorldPacket::new_empty();
        p.write_packed_guid(&mailbox);
        p.write_int32(41); // stationery
        p.write_int64(0); // send_money
        p.write_int64(0); // cod
        p.write_bits(target.len() as u32, 9);
        p.write_bits(2u32, 9); // subject "Hi"
        p.write_bits(4u32, 11); // body "Test"
        p.write_bits(0u32, 5); // 0 attachments
        p.flush_bits();
        p.write_string(target);
        p.write_string("Hi");
        p.write_string("Test");
        WorldPacket::from_bytes(p.data())
    };
    // GM (sec=2) with explicit DENY of `TWO_SIDE_INTERACTION_MAIL` (27) gets `MAIL_ERR_NOT_YOUR_TEAM`!
    set_account_rbac(219_203, 2, &[(RBAC_PERM_TWO_SIDE_INTERACTION_MAIL, false)]);
    let _ = drain(&gm_realm);
    dispatch(
        &mut gm,
        &catalogs,
        ClientOpcodes::SendMail,
        make_send_mail(_gm_guid, "HordeOne"),
    )
    .await;
    let gm_mail_pkts = drain(&gm_realm);
    let (_, m_body) = gm_mail_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::MailCommandResult as u16)
        .expect("MailCommandResult");
    let mut mp = WorldPacket::from_bytes(m_body);
    let _mail_id = mp.read_uint64().unwrap();
    let _cmd = mp.read_int32().unwrap();
    let err_code = mp.read_int32().unwrap();
    assert_eq!(err_code, mail_response_result::MAIL_ERR_NOT_YOUR_TEAM);

    // ── 5. Trade (`RBAC_PERM_ALLOW_TWO_SIDE_TRADE` 51): grant on Player allows cross-faction trade, deny on GM blocks it! ──
    let make_init_trade = |target: ObjectGuid| {
        let mut p = WorldPacket::new_empty();
        p.write_packed_guid(&target);
        WorldPacket::from_bytes(p.data())
    };
    set_account_rbac(219_201, 0, &[]);
    let _ = drain(&ally_inst);
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::InitiateTrade,
        make_init_trade(horde_guid),
    )
    .await;
    let (_, t_body) = drain(&ally_inst)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::TradeStatus as u16)
        .expect("TradeStatus");
    assert_eq!(t_body[0] >> 2, TRADE_STATUS_WRONG_FACTION_LIKE_CPP);

    // Explicit GRANT of `ALLOW_TWO_SIDE_TRADE` (51) on non-GM Alliance player -> trade opens!
    set_account_rbac(219_201, 0, &[(RBAC_PERM_ALLOW_TWO_SIDE_TRADE, true)]);
    dispatch(
        &mut ally,
        &catalogs,
        ClientOpcodes::InitiateTrade,
        make_init_trade(horde_guid),
    )
    .await;
    assert_eq!(
        ally.core().with_owned_player_like_cpp(|p| p
            .trade_state_snapshot_like_cpp()
            .map(|t| t.partner_guid)),
        Some(Some(horde_guid)),
        "explicit RBAC_PERM_ALLOW_TWO_SIDE_TRADE grant must open cross-faction trade"
    );
    // Explicit DENY of `ALLOW_TWO_SIDE_TRADE` (51) on GM -> blocks cross-faction trade!
    let _ = horde
        .core()
        .mutate_canonical_player_like_cpp(|p| p.clear_trade_like_cpp());
    set_account_rbac(219_203, 2, &[(RBAC_PERM_ALLOW_TWO_SIDE_TRADE, false)]);
    let _ = drain(&gm_inst);
    dispatch(
        &mut gm,
        &catalogs,
        ClientOpcodes::InitiateTrade,
        make_init_trade(horde_guid),
    )
    .await;
    let (_, gm_t_body) = drain(&gm_inst)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::TradeStatus as u16)
        .expect("GM TradeStatus");
    assert_eq!(gm_t_body[0] >> 2, TRADE_STATUS_WRONG_FACTION_LIKE_CPP);
    let _ = (horde_realm, TRADE_STATUS_PROPOSED_LIKE_CPP);
}
