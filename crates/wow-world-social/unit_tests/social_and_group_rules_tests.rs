//! Session-free social, chat, and group rule tests moved from `wow-world`
//! (`handlers/{social,chat,group_tests}/*`) under #1441 T1.

use std::sync::{Arc, Mutex};

use crate::chat_handlers::{
    JoinChannelPrecheckLikeCpp, join_channel_custom_precheck_like_cpp,
    secs_to_full_time_string_like_cpp,
};
use crate::group_fanout::{
    current_group_guid_like_cpp, party_player_info_like_cpp, send_party_update,
    sender_can_start_ready_check_like_cpp, target_social_ignores_inviter_like_cpp,
};
use crate::social_contacts_handlers::normalize_player_name_like_cpp;
use wow_core::ObjectGuid;
use wow_packet::packets::chat::{JoinChannel, MAX_CHANNEL_PASS_STR_LIKE_CPP};
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, SocialAddCandidateLoadOutcomeLikeCpp,
    SocialContactListLoadOutcomeLikeCpp, SocialPartyInviteLookupOutcomeLikeCpp,
    SocialPersistencePortLikeCpp, SocialRelationshipKindLikeCpp, SocialRelationshipStateLikeCpp,
};
use wow_social::group::{GroupInfo, GroupRegistry};

struct PartyInviteSocialPortLikeCpp {
    ignore: SocialPartyInviteLookupOutcomeLikeCpp,
    friend: SocialPartyInviteLookupOutcomeLikeCpp,
    calls: Mutex<Vec<String>>,
}

impl PartyInviteSocialPortLikeCpp {
    fn new(
        ignore: SocialPartyInviteLookupOutcomeLikeCpp,
        friend: SocialPartyInviteLookupOutcomeLikeCpp,
    ) -> Arc<Self> {
        Arc::new(Self {
            ignore,
            friend,
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl SocialPersistencePortLikeCpp for PartyInviteSocialPortLikeCpp {
    fn load_contacts_like_cpp<'a>(
        &'a self,
        _player_guid: i64,
        _flags: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialContactListLoadOutcomeLikeCpp> {
        Box::pin(async { SocialContactListLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    fn load_add_candidate_like_cpp<'a>(
        &'a self,
        _normalized_name: String,
        _kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, SocialAddCandidateLoadOutcomeLikeCpp> {
        Box::pin(async { SocialAddCandidateLoadOutcomeLikeCpp::NotFound })
    }

    fn load_relationship_state_like_cpp<'a>(
        &'a self,
        _player_guid: i64,
        _target_guid: i64,
        _kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, SocialRelationshipStateLikeCpp> {
        Box::pin(async {
            SocialRelationshipStateLikeCpp {
                already_present: false,
                relationship_count: 0,
            }
        })
    }

    fn party_invite_target_ignores_like_cpp<'a>(
        &'a self,
        target_guid: i64,
        inviter_guid: i64,
        inviter_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        self.calls.lock().unwrap().push(format!(
            "ignore:{target_guid}:{inviter_guid}:{inviter_account_id}"
        ));
        let outcome = self.ignore.clone();
        Box::pin(async move { outcome })
    }

    fn party_invite_target_has_friend_like_cpp<'a>(
        &'a self,
        target_guid: i64,
        inviter_guid: i64,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("friend:{target_guid}:{inviter_guid}"));
        let outcome = self.friend.clone();
        Box::pin(async move { outcome })
    }

    fn add_relationship_like_cpp<'a>(
        &'a self,
        _player_guid: i64,
        _target_guid: i64,
        _kind: SocialRelationshipKindLikeCpp,
        _note: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }

    fn remove_relationship_like_cpp<'a>(
        &'a self,
        _player_guid: i64,
        _target_guid: i64,
        _kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }

    fn set_contact_note_like_cpp<'a>(
        &'a self,
        _player_guid: i64,
        _target_guid: i64,
        _note: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
    }
}

#[test]
fn normalize_player_name_empty_rejects_like_cpp() {
    assert_eq!(normalize_player_name_like_cpp(""), None);
}

#[test]
fn normalize_player_name_capitalizes_first_and_lowers_rest_like_cpp() {
    assert_eq!(
        normalize_player_name_like_cpp("tHrAlL").as_deref(),
        Some("Thrall")
    );
    assert_eq!(
        normalize_player_name_like_cpp("jaina").as_deref(),
        Some("Jaina")
    );
}

#[test]
fn normalize_player_name_handles_unicode_case_like_cpp_wide_string_path() {
    assert_eq!(
        normalize_player_name_like_cpp("éLUNE").as_deref(),
        Some("Élune")
    );
}

#[test]
fn chat_join_channel_precheck_rejects_too_long_password_like_cpp() {
    let request = JoinChannel {
        chat_channel_id: 0,
        create_voice_session: false,
        internal: false,
        channel_name: "Valid".to_string(),
        password: "p".repeat(MAX_CHANNEL_PASS_STR_LIKE_CPP + 1),
    };

    assert_eq!(
        join_channel_custom_precheck_like_cpp(&request),
        JoinChannelPrecheckLikeCpp::PasswordTooLong
    );
}

#[test]
fn secs_to_full_time_string_matches_cpp_full_text_shape() {
    assert_eq!(secs_to_full_time_string_like_cpp(0), "0 Second.");
    assert_eq!(secs_to_full_time_string_like_cpp(1), "1 Second.");
    assert_eq!(secs_to_full_time_string_like_cpp(65), "1 Minute 5 Seconds.");
    assert_eq!(
        secs_to_full_time_string_like_cpp(90_061),
        "1 Day 1 Hour 1 Minute 1 Second."
    );
}

#[tokio::test]
async fn failed_party_invite_social_lookup_retains_the_existing_fail_open_result() {
    let inviter = ObjectGuid::create_player(1, 42);
    let target = ObjectGuid::create_player(1, 77);
    let port = PartyInviteSocialPortLikeCpp::new(
        SocialPartyInviteLookupOutcomeLikeCpp::Failed {
            reason: "database unavailable".to_owned(),
        },
        SocialPartyInviteLookupOutcomeLikeCpp::Resolved(false),
    );

    assert!(!target_social_ignores_inviter_like_cpp(Some(port.clone()), target, inviter, 1).await);
    assert_eq!(port.calls(), vec!["ignore:77:42:1"]);
}

#[test]
fn current_group_guid_accepts_valid_cached_group() {
    let sender = ObjectGuid::create_player(1, 42);
    let other = ObjectGuid::create_player(1, 43);
    let group_registry = GroupRegistry::default();
    let mut group = GroupInfo::new(sender);
    group.add_member(other);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    let result = current_group_guid_like_cpp(&group_registry, Some(group_guid), sender, None);
    assert_eq!(result, Some(group_guid), "valid cache must be accepted");
}

#[test]
fn current_group_guid_ignores_stale_cache_and_finds_real_group() {
    let sender = ObjectGuid::create_player(1, 42);
    let other = ObjectGuid::create_player(1, 43);
    let stale_leader = ObjectGuid::create_player(1, 99);

    let group_registry = GroupRegistry::default();

    // Stale group: sender is NOT a member.
    let mut stale_group = GroupInfo::new(stale_leader);
    stale_group.add_member(other);
    let stale_guid = stale_group.group_guid;
    group_registry.register_group_like_cpp(stale_guid, stale_group);

    // Real group: sender IS a member.
    let mut real_group = GroupInfo::new(sender);
    real_group.add_member(other);
    let real_guid = real_group.group_guid;
    group_registry.register_group_like_cpp(real_guid, real_group);

    // Cache points to stale group.
    let result = current_group_guid_like_cpp(&group_registry, Some(stale_guid), sender, None);
    assert_eq!(
        result,
        Some(real_guid),
        "stale cache must be bypassed; real group found by scan"
    );
}

#[test]
fn current_group_guid_returns_none_when_sender_not_in_any_group() {
    let sender = ObjectGuid::create_player(1, 42);
    let other = ObjectGuid::create_player(1, 43);

    let group_registry = GroupRegistry::default();
    let group = GroupInfo::new(other);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    let result = current_group_guid_like_cpp(&group_registry, Some(group_guid), sender, None);
    assert_eq!(result, None, "sender not in any group must return None");

    let result_no_cache = current_group_guid_like_cpp(&group_registry, None, sender, None);
    assert_eq!(
        result_no_cache, None,
        "no cache + no membership must return None"
    );
}

#[test]
fn current_group_guid_respects_party_index_category_like_cpp() {
    let sender = ObjectGuid::create_player(1, 42);
    let home_member = ObjectGuid::create_player(1, 43);
    let instance_member = ObjectGuid::create_player(1, 44);
    let stale_leader = ObjectGuid::create_player(1, 99);

    let group_registry = GroupRegistry::default();

    let mut home_group = GroupInfo::new(sender);
    home_group.add_member(home_member);
    let home_guid = home_group.group_guid;
    group_registry.register_group_like_cpp(home_guid, home_group);

    let mut stale_group = GroupInfo::new(stale_leader);
    stale_group.add_member(instance_member);
    let stale_guid = stale_group.group_guid;
    group_registry.register_group_like_cpp(stale_guid, stale_group);

    assert_eq!(
        current_group_guid_like_cpp(&group_registry, Some(home_guid), sender, None),
        Some(home_guid),
        "PartyIndex=None keeps represented #791 current-group semantics"
    );
    assert_eq!(
        current_group_guid_like_cpp(&group_registry, Some(home_guid), sender, Some(0)),
        Some(home_guid),
        "PartyIndex HOME resolves represented HOME group"
    );
    assert_eq!(
        current_group_guid_like_cpp(&group_registry, Some(home_guid), sender, Some(1)),
        None,
        "PartyIndex INSTANCE must not fall back to represented HOME group"
    );
    assert_eq!(
        current_group_guid_like_cpp(&group_registry, Some(home_guid), sender, Some(2)),
        None,
        "PartyIndex >= MAX_GROUP_CATEGORY returns None"
    );
    assert_eq!(
        current_group_guid_like_cpp(&group_registry, Some(stale_guid), sender, Some(0)),
        Some(home_guid),
        "stale cache cannot authorize, fallback membership still respects HOME category"
    );
    assert_eq!(
        current_group_guid_like_cpp(&group_registry, Some(stale_guid), sender, Some(1)),
        None,
        "stale cache fallback must not resolve HOME for requested INSTANCE"
    );
}

#[test]
fn ready_check_start_gate_allows_leader_or_assistant_only_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let assistant = ObjectGuid::create_player(1, 43);
    let member = ObjectGuid::create_player(1, 44);
    let mut group = GroupInfo::new(leader);
    group.add_member(assistant);
    group.add_member(member);
    group.convert_to_raid_like_cpp();
    group
        .set_assistant_leader_flag_like_cpp(assistant, true)
        .unwrap();

    assert!(sender_can_start_ready_check_like_cpp(&group, leader));
    assert!(sender_can_start_ready_check_like_cpp(&group, assistant));
    assert!(!sender_can_start_ready_check_like_cpp(&group, member));
}

#[test]
fn party_player_info_serializes_offline_member_slot_and_cpp_faction_groups() {
    use wow_social::group::GroupMemberCharacterLikeCpp;
    use wow_world_core::player_directory::PlayerRegistry;

    let leader = ObjectGuid::create_player(1, 100);
    let mut group = GroupInfo::loaded_from_db_like_cpp(
        10,
        1,
        leader,
        0,
        leader,
        2,
        0,
        1,
        14,
        3,
        ObjectGuid::EMPTY,
    );
    let cases = [
        (100_u64, "OfflineOrc", 2_u8, 1_u8, 5_u8),
        (101_u64, "OfflineUndead", 5_u8, 8_u8, 5_u8),
        (102_u64, "OfflineGnome", 7_u8, 8_u8, 3_u8),
        (103_u64, "OfflineDraenei", 11_u8, 2_u8, 3_u8),
        (104_u64, "OfflineUnknown", 99_u8, 1_u8, 1_u8),
    ];
    for &(low, name, race, class, _) in &cases {
        assert!(group.load_member_from_db_like_cpp(
            low,
            0x02,
            1,
            4,
            Some(GroupMemberCharacterLikeCpp {
                name: name.to_string(),
                race,
                class,
            }),
        ));
    }

    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    for (low, name, _, class, expected_faction_group) in cases {
        let guid = ObjectGuid::create_player(1, low as i64);
        let info = party_player_info_like_cpp(&group, &registry, guid)
            .expect("offline member slot must serialize into PartyPlayerInfo");
        assert_eq!(info.guid, guid);
        assert_eq!(info.name, name);
        assert_eq!(info.class, class);
        assert_eq!(info.subgroup, 1);
        assert_eq!(info.flags, 0x02);
        assert_eq!(info.roles_assigned, 4);
        assert_eq!(info.faction_group, expected_faction_group);
        assert!(!info.connected);
    }
}

#[test]
fn send_party_update_includes_offline_members_and_preserves_my_index_and_leader_faction_group() {
    use wow_social::group::GroupMemberCharacterLikeCpp;
    use wow_world_core::player_directory::{
        PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
        PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
    };
    use wow_world_core::session::mailbox::SessionCommand;

    let leader = ObjectGuid::create_player(1, 200);
    let online_member = ObjectGuid::create_player(1, 201);
    let offline_member = ObjectGuid::create_player(1, 202);
    let mut group = GroupInfo::loaded_from_db_like_cpp(
        20,
        2,
        leader,
        0,
        leader,
        2,
        0,
        1,
        14,
        3,
        ObjectGuid::EMPTY,
    );
    assert!(group.load_member_from_db_like_cpp(
        200,
        0,
        0,
        2,
        Some(GroupMemberCharacterLikeCpp {
            name: "GnomeLeader".to_string(),
            race: 7,
            class: 8,
        }),
    ));
    assert!(group.load_member_from_db_like_cpp(
        201,
        0x01,
        0,
        4,
        Some(GroupMemberCharacterLikeCpp {
            name: "DraeneiOnline".to_string(),
            race: 11,
            class: 2,
        }),
    ));
    assert!(group.load_member_from_db_like_cpp(
        202,
        0,
        1,
        8,
        Some(GroupMemberCharacterLikeCpp {
            name: "OrcOffline".to_string(),
            race: 2,
            class: 1,
        }),
    ));

    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let (send_tx, _send_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::bounded(4);
    let registration = PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
            "DraeneiOnline".to_string(),
            201,
            0,
            0,
            11,
            2,
            0,
            2,
            "enUS",
            None,
        ),
        placement: PlayerDirectoryPlacementLikeCpp {
            map_id: 0,
            instance_id: 0,
            position: wow_core::Position::ZERO,
            is_in_world: true,
            level: 80,
            is_alive: true,
        },
        active_loot_rolls: Vec::new(),
        realm_send_tx: send_tx.clone(),
        send_tx,
        command_tx,
        session_phase_tx: detached_session_phase_rail_like_cpp(),
        durable_creature_runtime_commands_like_cpp: Default::default(),
        client_visible_guids_like_cpp: Default::default(),
        client_visible_transports_like_cpp: Default::default(),
        advanced_combat_logging_enabled_like_cpp: Default::default(),
        visibility_refresh_pending_like_cpp: Default::default(),
    };
    registry.register_or_replace(online_member, registration, Default::default());

    send_party_update(&group, &registry, 0);

    let command = command_rx
        .try_recv()
        .expect("online member must receive SendPartyUpdateLikeCpp command");
    let SessionCommand::SendPartyUpdateLikeCpp(payload) = command else {
        panic!("expected SendPartyUpdateLikeCpp command");
    };
    assert_eq!(payload.recipient, online_member);
    assert_eq!(payload.party_update.my_index, 1);
    assert_eq!(payload.party_update.leader_faction_group, 3);
    assert!(
        payload.member_full_state_packets.is_empty(),
        "offline members must not emit PartyMemberFullState packets"
    );
    assert_eq!(payload.party_update.player_list.len(), 3);
    assert_eq!(payload.party_update.player_list[0].guid, leader);
    assert!(!payload.party_update.player_list[0].connected);
    assert_eq!(payload.party_update.player_list[0].faction_group, 3);
    assert_eq!(payload.party_update.player_list[1].guid, online_member);
    assert!(payload.party_update.player_list[1].connected);
    assert_eq!(payload.party_update.player_list[1].faction_group, 3);
    assert_eq!(payload.party_update.player_list[2].guid, offline_member);
    assert!(!payload.party_update.player_list[2].connected);
    assert_eq!(payload.party_update.player_list[2].faction_group, 5);
}

#[tokio::test]
async fn update_raid_target_routes_all_and_single_updates_over_realm_socket() {
    use crate::SocialGroupHandlerCxLikeCpp;
    use crate::test_host_support::SocialTestHost;
    use wow_constants::ServerOpcodes;
    use wow_packet::WorldPacket;
    use wow_world_core::player_directory::{
        PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
        PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
    };

    let leader = ObjectGuid::create_player(1, 300);
    let member = ObjectGuid::create_player(1, 301);
    let target =
        ObjectGuid::create_world_object(wow_core::guid::HighGuid::Creature, 0, 1, 571, 0, 1234, 1);

    let (mut host, leader_instance_rx) = SocialTestHost::new();
    let (leader_realm_tx, leader_realm_rx) = flume::unbounded();
    host.core
        .install_realm_send_channel_for_test(leader_realm_tx.clone());
    host.core.player_guid = Some(leader);

    let (member_instance_tx, member_instance_rx) = flume::unbounded();
    let (member_realm_tx, member_realm_rx) = flume::unbounded();
    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    for (guid, name, send_tx, realm_send_tx) in [
        (
            leader,
            "Leader300",
            host.core.transport.connection.send_tx().clone(),
            leader_realm_tx,
        ),
        (member, "Member301", member_instance_tx, member_realm_tx),
    ] {
        let (command_tx, _command_rx) = flume::bounded(4);
        player_registry.register_or_replace(
            guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                    name.to_string(),
                    guid.counter() as u32,
                    0,
                    0,
                    1,
                    1,
                    0,
                    2,
                    "enUS",
                    None,
                ),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: 571,
                    instance_id: 0,
                    position: wow_core::Position::ZERO,
                    is_in_world: true,
                    level: 80,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                realm_send_tx,
                send_tx,
                command_tx,
                session_phase_tx: detached_session_phase_rail_like_cpp(),
                durable_creature_runtime_commands_like_cpp: Default::default(),
                client_visible_guids_like_cpp: Default::default(),
                client_visible_transports_like_cpp: Default::default(),
                advanced_combat_logging_enabled_like_cpp: Default::default(),
                visibility_refresh_pending_like_cpp: Default::default(),
            },
            Default::default(),
        );
    }

    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    let group_guid = group.group_guid;
    group.members.push(member);
    group_registry.register_group_like_cpp(group_guid, group);

    host.core.player_registry = Some(Arc::clone(&player_registry));
    host.core.directory.group_registry = Some(group_registry);

    // Request full icon list (symbol == -1) -> SMSG_SEND_RAID_TARGET_UPDATE_ALL over REALM.
    let mut req_all = WorldPacket::new_empty();
    req_all.write_bit(false);
    req_all.write_packed_guid(&ObjectGuid::EMPTY);
    req_all.write_int8(-1);
    req_all.reset_read();
    let hub = wow_world_core::session::HubMut {
        core: &mut host.core,
        catalogs: &mut host.catalogs,
        config: &mut host.config,
        fixtures: &mut host.fixtures,
    };
    SocialGroupHandlerCxLikeCpp::new(&mut host.social, hub)
        .handle_update_raid_target(req_all)
        .await;

    let all_pkt = leader_realm_rx
        .try_recv()
        .expect("SMSG_SEND_RAID_TARGET_UPDATE_ALL must route over REALM socket");
    assert_eq!(
        u16::from_le_bytes([all_pkt[0], all_pkt[1]]),
        ServerOpcodes::SendRaidTargetUpdateAll as u16
    );
    assert!(
        leader_instance_rx.try_recv().is_err(),
        "SMSG_SEND_RAID_TARGET_UPDATE_ALL must not route over INSTANCE socket"
    );

    // Assign single raid icon (symbol == 0) -> SMSG_SEND_RAID_TARGET_UPDATE_SINGLE over REALM.
    let mut req_single = WorldPacket::new_empty();
    req_single.write_bit(false);
    req_single.write_packed_guid(&target);
    req_single.write_int8(0);
    req_single.reset_read();
    let hub = wow_world_core::session::HubMut {
        core: &mut host.core,
        catalogs: &mut host.catalogs,
        config: &mut host.config,
        fixtures: &mut host.fixtures,
    };
    SocialGroupHandlerCxLikeCpp::new(&mut host.social, hub)
        .handle_update_raid_target(req_single)
        .await;

    for (who, realm_rx, instance_rx) in [
        ("leader", &leader_realm_rx, &leader_instance_rx),
        ("member", &member_realm_rx, &member_instance_rx),
    ] {
        let single_pkt = realm_rx.try_recv().unwrap_or_else(|_| {
            panic!("{who} must receive SMSG_SEND_RAID_TARGET_UPDATE_SINGLE over REALM socket")
        });
        assert_eq!(
            u16::from_le_bytes([single_pkt[0], single_pkt[1]]),
            ServerOpcodes::SendRaidTargetUpdateSingle as u16
        );
        assert!(
            instance_rx.try_recv().is_err(),
            "{who} must not receive SMSG_SEND_RAID_TARGET_UPDATE_SINGLE over INSTANCE socket"
        );
    }
}
