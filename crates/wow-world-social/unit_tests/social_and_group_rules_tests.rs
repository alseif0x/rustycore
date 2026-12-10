//! Session-free social, chat, and group rule tests moved from `wow-world`
//! (`handlers/{social,chat,group_tests}/*`) under #1441 T1.

use std::sync::{Arc, Mutex};

use crate::chat_handlers::{
    JoinChannelPrecheckLikeCpp, join_channel_custom_precheck_like_cpp,
    secs_to_full_time_string_like_cpp,
};
use crate::group_fanout::{
    current_group_guid_like_cpp, sender_can_start_ready_check_like_cpp,
    target_social_ignores_inviter_like_cpp,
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
