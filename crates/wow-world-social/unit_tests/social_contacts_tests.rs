// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Social contact and social-contract handler regression tests migrated from
//! `wow-world` under `#1441` T2 onto [`SocialTestHost`].

use std::sync::{Arc, Mutex};

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_packet::packets::social::{
    AcceptSocialContract, AccountNotificationAcknowledged, DelIgnore,
};
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, SocialAddCandidateLoadOutcomeLikeCpp,
    SocialContactListLoadOutcomeLikeCpp, SocialContactLoadRowLikeCpp,
    SocialPartyInviteLookupOutcomeLikeCpp, SocialPersistencePortLikeCpp,
    SocialRelationshipKindLikeCpp, SocialRelationshipStateLikeCpp,
};

use crate::test_host_support::SocialTestHost;

struct RecordingSocialPort {
    contacts: SocialContactListLoadOutcomeLikeCpp,
    mutation: PersistenceOutcomeLikeCpp,
    calls: Mutex<Vec<String>>,
}

impl SocialPersistencePortLikeCpp for RecordingSocialPort {
    fn load_contacts_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        flags: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialContactListLoadOutcomeLikeCpp> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("load:{player_guid}:{flags}"));
        let outcome = self.contacts.clone();
        Box::pin(async move { outcome })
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
        _target_guid: i64,
        _inviter_guid: i64,
        _inviter_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        Box::pin(async { SocialPartyInviteLookupOutcomeLikeCpp::Resolved(false) })
    }

    fn party_invite_target_has_friend_like_cpp<'a>(
        &'a self,
        _target_guid: i64,
        _inviter_guid: i64,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        Box::pin(async { SocialPartyInviteLookupOutcomeLikeCpp::Resolved(false) })
    }

    fn add_relationship_like_cpp<'a>(
        &'a self,
        _player_guid: i64,
        _target_guid: i64,
        _kind: SocialRelationshipKindLikeCpp,
        _note: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let outcome = self.mutation.clone();
        Box::pin(async move { outcome })
    }

    fn remove_relationship_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        target_guid: i64,
        kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("remove:{player_guid}:{target_guid}:{kind:?}"));
        let outcome = self.mutation.clone();
        Box::pin(async move { outcome })
    }

    fn set_contact_note_like_cpp<'a>(
        &'a self,
        _player_guid: i64,
        _target_guid: i64,
        _note: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let outcome = self.mutation.clone();
        Box::pin(async move { outcome })
    }
}

fn recording_port(
    contacts: SocialContactListLoadOutcomeLikeCpp,
    mutation: PersistenceOutcomeLikeCpp,
) -> Arc<RecordingSocialPort> {
    Arc::new(RecordingSocialPort {
        contacts,
        mutation,
        calls: Mutex::new(Vec::new()),
    })
}

fn opcode(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

#[tokio::test]
async fn social_contract_request_sends_false_response_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.social_contacts_cx()
        .handle_social_contract_request()
        .await;

    let bytes = send_rx.try_recv().expect("social contract response");
    assert_eq!(
        opcode(&bytes),
        ServerOpcodes::SocialContractRequestResponse as u16
    );
    assert_eq!(bytes.last().copied(), Some(0));
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn accept_social_contract_is_no_response_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.social_contacts_cx()
        .handle_accept_social_contract(AcceptSocialContract)
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn account_notification_acknowledged_is_no_response_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();

    host.social_contacts_cx()
        .handle_account_notification_acknowledged(AccountNotificationAcknowledged {
            notification_id: 42,
        })
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn empty_contact_list_sends_only_contact_list_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.core.player_guid = Some(ObjectGuid::create_player(1, 42));

    host.social_contacts_cx()
        .send_contact_list_like_cpp(7)
        .await;

    let bytes = send_rx.try_recv().expect("empty contact list");
    assert_eq!(opcode(&bytes), ServerOpcodes::ContactList as u16);
    let mut body = wow_packet::WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(body.read_uint32().unwrap(), 7);
    assert_eq!(body.read_bits(8).unwrap(), 0);
    assert_eq!(body.remaining(), 0);
    assert!(
        send_rx.try_recv().is_err(),
        "C++ PlayerSocial::SendSocialList does not inject QueryPlayerNamesResponse"
    );
}

#[tokio::test]
async fn contact_list_uses_the_sqlx_free_port_and_projects_loaded_rows() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.core.player_guid = Some(ObjectGuid::create_player(1, 42));
    let port = recording_port(
        SocialContactListLoadOutcomeLikeCpp::Loaded(vec![SocialContactLoadRowLikeCpp {
            friend_guid: 77,
            account_id: 0,
            type_flags: 1,
            note: "raid".into(),
            class_id: 8,
            level: 80,
            zone_id: 1519,
        }]),
        PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    );
    host.social_persistence = Some(port.clone());

    host.social_contacts_cx()
        .send_contact_list_like_cpp(1)
        .await;

    let bytes = send_rx.try_recv().expect("contact list");
    assert_eq!(opcode(&bytes), ServerOpcodes::ContactList as u16);
    assert_eq!(port.calls.lock().unwrap().as_slice(), ["load:42:1"]);
}

#[tokio::test]
async fn failed_remove_does_not_publish_the_friend_status_packet() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.core.player_guid = Some(ObjectGuid::create_player(1, 42));
    let port = recording_port(
        SocialContactListLoadOutcomeLikeCpp::Loaded(Vec::new()),
        PersistenceOutcomeLikeCpp::Failed {
            reason: "write failed".into(),
        },
    );
    host.social_persistence = Some(port.clone());

    host.social_contacts_cx()
        .handle_del_ignore(DelIgnore {
            player_guid: ObjectGuid::create_player(1, 77),
            virtual_realm_address: 0,
        })
        .await;

    assert!(send_rx.try_recv().is_err());
    assert_eq!(
        port.calls.lock().unwrap().as_slice(),
        ["remove:42:77:Ignored"]
    );
}

#[tokio::test]
async fn committed_remove_publishes_after_the_port_returns() {
    let (mut host, send_rx) = SocialTestHost::new();
    host.core.player_guid = Some(ObjectGuid::create_player(1, 42));
    let port = recording_port(
        SocialContactListLoadOutcomeLikeCpp::Loaded(Vec::new()),
        PersistenceOutcomeLikeCpp::Applied { rows: 2 },
    );
    host.social_persistence = Some(port);

    host.social_contacts_cx()
        .handle_del_ignore(DelIgnore {
            player_guid: ObjectGuid::create_player(1, 77),
            virtual_realm_address: 0,
        })
        .await;

    let bytes = send_rx.try_recv().expect("remove status");
    assert_eq!(opcode(&bytes), ServerOpcodes::FriendStatus as u16);
}
