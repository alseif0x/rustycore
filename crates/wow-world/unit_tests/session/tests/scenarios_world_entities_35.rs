//! `SPELL_AURA_SHARE_DAMAGE_PCT` creature-melee regressions under #29.

use super::*;
use crate::handlers::test_support::session_helpers::set_player_level;

#[path = "scenarios_world_entities_35/shared_damage_scenarios.rs"]
mod shared_damage_scenarios;
#[path = "scenarios_world_entities_35/unkillable_scenario.rs"]
mod unkillable_scenario;

#[test]
fn gameobject_use_meeting_stone_requires_selected_raid_target_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    let target_guid = ObjectGuid::create_player(1, 100);
    let gameobject_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 23);
    let source = wow_entities::MeetingStoneUseSource {
        area_id: 456,
        prevent_unfriendly_outside_instances: true,
        content_tuning_id: 0,
    };

    assert!(
        !wow_world_entities::use_represented_gameobject_meeting_stone_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            194097,
            source,
        )
    );
    assert_eq!(
        session
            .world_entities
            .represented_gameobject_use_effects_since_like_cpp(0),
        vec![RepresentedGameObjectUseEffect::MeetingStoneTargetRejected {
            gameobject_guid,
            player_guid,
            target_guid: None,
        }]
    );
    session
        .world_entities
        .clear_represented_gameobject_use_effects_for_test_like_cpp();
    crate::session::hub_mut(&mut session).set_selection_guid_like_cpp(Some(player_guid));

    assert!(
        !wow_world_entities::use_represented_gameobject_meeting_stone_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            194097,
            source,
        )
    );
    assert_eq!(
        session
            .world_entities
            .represented_gameobject_use_effects_since_like_cpp(0),
        vec![RepresentedGameObjectUseEffect::MeetingStoneTargetRejected {
            gameobject_guid,
            player_guid,
            target_guid: Some(player_guid),
        }]
    );
    session
        .world_entities
        .clear_represented_gameobject_use_effects_for_test_like_cpp();
    crate::session::hub_mut(&mut session).set_selection_guid_like_cpp(Some(target_guid));

    assert!(
        !wow_world_entities::use_represented_gameobject_meeting_stone_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            194097,
            source,
        )
    );
    assert_eq!(
        session
            .world_entities
            .represented_gameobject_use_effects_since_like_cpp(0),
        vec![RepresentedGameObjectUseEffect::MeetingStoneTargetRejected {
            gameobject_guid,
            player_guid,
            target_guid: Some(target_guid),
        }]
    );
}
#[test]
fn gameobject_use_meeting_stone_checks_content_tuning_levels_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 99);
    let target_guid = ObjectGuid::create_player(1, 100);
    let gameobject_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 777, 23);
    session.set_player_guid(Some(player_guid));
    set_player_level(&mut session, 19);
    crate::session::hub_mut(&mut session).set_selection_guid_like_cpp(Some(target_guid));
    session.set_content_tuning_store(Arc::new(ContentTuningStore::from_entries([
        wow_data::progression_rewards::ContentTuningEntry {
            id: 55,
            min_level: 1,
            max_level: 20,
            flags: 0,
            expected_stat_mod_id: 0,
            difficulty_esm_id: 0,
        },
    ])));

    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(player_guid);
    group.add_member(target_guid);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let (target_tx, _target_rx) = flume::bounded(1);
    let mut target_info = broadcast_info(target_guid, target_tx);
    target_info.placement.level = 20;
    player_registry.register_or_replace(target_guid, target_info, Default::default());
    session.set_player_registry(player_registry);
    let source = wow_entities::MeetingStoneUseSource {
        area_id: 456,
        prevent_unfriendly_outside_instances: true,
        content_tuning_id: 55,
    };

    assert!(
        !wow_world_entities::use_represented_gameobject_meeting_stone_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            194097,
            source,
        )
    );
    assert_eq!(
        session
            .world_entities
            .represented_gameobject_use_effects_since_like_cpp(0),
        vec![RepresentedGameObjectUseEffect::MeetingStoneLevelRejected {
            gameobject_guid,
            player_guid,
            target_guid,
            player_level: 19,
            target_level: 20,
            required_level: 20,
        }]
    );

    session
        .world_entities
        .clear_represented_gameobject_use_effects_for_test_like_cpp();
    set_player_level(&mut session, 20);
    assert!(
        wow_world_entities::use_represented_gameobject_meeting_stone_like_cpp(
            &mut session,
            gameobject_guid,
            player_guid,
            194097,
            source,
        )
    );
}
