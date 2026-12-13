//! Unit tests for native creature combat phases.

use super::*;
use wow_world_core::runtime_plan::{RecipientRule, RuntimeEvent, RuntimePlan};
use wow_world_test_support::canonical_creatures::shared_canonical_map_manager;
use wow_world_test_support::map_objects::{add_canonical_test_creature_on_map, test_creature_guid};

#[test]
fn split_log_runtime_event_keeps_the_secondary_source_guid_like_cpp() {
    let secondary_caster = test_creature_guid(98_000);
    let event = split_log_event_like_cpp(secondary_caster, 7, 3, vec![1, 2, 3]);
    assert_eq!(event.source_guid, secondary_caster);
    assert!(matches!(
        event.recipients,
        RecipientRule::MapBroadcastVisible {
            map_id: 7,
            instance_id: 3,
        }
    ));
    assert_eq!(event.packet_bytes, vec![1, 2, 3]);
}

#[test]
fn committed_attack_start_moves_its_ordered_source_prelude_before_the_hit_like_cpp() {
    use wow_packet::ServerPacket as _;

    let attacker_guid = test_creature_guid(98_001);
    let victim_guid = test_creature_guid(98_002);
    let other_victim_guid = test_creature_guid(98_003);
    let other_source_guid = test_creature_guid(98_004);
    let matching = wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand {
        attacker_guid,
        victim_guid,
        previous_victim_guid: None,
        map_id: 0,
        instance_id: 0,
        packet_already_broadcast: true,
    };
    let unmatched = wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand {
        attacker_guid,
        victim_guid: other_victim_guid,
        previous_victim_guid: None,
        map_id: 0,
        instance_id: 0,
        packet_already_broadcast: true,
    };
    let attack_start_bytes = wow_packet::packets::combat::AttackStart {
        attacker: attacker_guid,
        victim: victim_guid,
    }
    .to_bytes();
    let unrelated_bytes = wow_packet::packets::combat::AttackStart {
        attacker: attacker_guid,
        victim: other_victim_guid,
    }
    .to_bytes();
    let reaction_bytes = wow_packet::packets::combat::AIReaction {
        unit_guid: attacker_guid,
        reaction: wow_constants::creature::AiReaction::Hostile,
    }
    .to_bytes();
    let stop_bytes = wow_packet::packets::combat::SAttackStop {
        attacker: attacker_guid,
        victim: other_victim_guid,
        now_dead: false,
    }
    .to_bytes();
    let other_source_bytes = wow_packet::packets::combat::AttackStart {
        attacker: other_source_guid,
        victim: victim_guid,
    }
    .to_bytes();
    let mut starts = vec![matching, unmatched];
    let mut plan = RuntimePlan {
        events: vec![
            RuntimeEvent {
                source_guid: other_source_guid,
                recipients: RecipientRule::SelfOnly,
                packet_bytes: other_source_bytes.clone(),
            },
            RuntimeEvent {
                source_guid: attacker_guid,
                recipients: RecipientRule::SelfOnly,
                packet_bytes: reaction_bytes.clone(),
            },
            RuntimeEvent {
                source_guid: other_source_guid,
                recipients: RecipientRule::SelfOnly,
                packet_bytes: vec![9],
            },
            RuntimeEvent {
                source_guid: attacker_guid,
                recipients: RecipientRule::SelfOnly,
                packet_bytes: stop_bytes.clone(),
            },
            RuntimeEvent {
                source_guid: attacker_guid,
                recipients: RecipientRule::SelfOnly,
                packet_bytes: attack_start_bytes.clone(),
            },
            RuntimeEvent {
                source_guid: attacker_guid,
                recipients: RecipientRule::SelfOnly,
                packet_bytes: unrelated_bytes.clone(),
            },
        ],
    };

    let (attached, events) = take_committed_attack_start_like_cpp(
        &mut starts,
        &mut plan,
        attacker_guid,
        victim_guid,
        0,
        0,
    )
    .expect("the admitted hit has a matching committed attack start");

    assert_eq!(attached.attacker_guid, attacker_guid);
    assert_eq!(attached.victim_guid, victim_guid);
    assert!(attached.packet_already_broadcast);
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].packet_bytes, reaction_bytes);
    assert_eq!(events[1].packet_bytes, stop_bytes);
    assert_eq!(events[2].packet_bytes, attack_start_bytes);
    assert_eq!(starts.len(), 1, "the unmatched start remains deferred");
    assert_eq!(starts[0].victim_guid, other_victim_guid);
    assert_eq!(plan.events.len(), 3, "later and other-source events remain");
    assert_eq!(plan.events[0].packet_bytes, other_source_bytes);
    assert_eq!(plan.events[1].packet_bytes, vec![9]);
    assert_eq!(plan.events[2].packet_bytes, unrelated_bytes);

    let mut fallback = vec![
        wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand {
            attacker_guid,
            victim_guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: true,
        },
    ];
    let (fallback_start, fallback_events) = take_committed_attack_start_like_cpp(
        &mut fallback,
        &mut RuntimePlan::default(),
        attacker_guid,
        victim_guid,
        0,
        0,
    )
    .expect("the committed start remains available for fallback delivery");
    assert!(!fallback_start.packet_already_broadcast);
    assert!(fallback_events.is_empty());
}

#[test]
fn selected_respawn_identity_is_bound_then_rejects_a_replaced_record_like_cpp() {
    let canonical = shared_canonical_map_manager();
    let attacker_guid = test_creature_guid(98_011);
    add_canonical_test_creature_on_map(
        &canonical,
        attacker_guid,
        9001,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    let mut selection = vec![AdmittedCreatureExecutionObjectLikeCpp {
        map_id: 0,
        instance_id: 0,
        incarnation: 0,
        creature_guid: attacker_guid,
        record_identity: 0,
    }];
    {
        let manager = canonical
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        selection[0].incarnation = manager
            .map_incarnation_like_cpp(wow_map::MapKey::new(0, 0))
            .expect("the fixture map has a canonical incarnation");
        capture_new_selection_record_identities_like_cpp(&manager, &mut selection)
            .expect("the newly selected record is live");
        assert_ne!(selection[0].record_identity, 0);
        assert!(selected_creature_record_is_current_like_cpp(
            &manager,
            &selection,
            0,
            0,
            attacker_guid,
        ));
    }

    // Replacing the same GUID inside the same map incarnation must not
    // make a pending swing resolve to the new record.
    add_canonical_test_creature_on_map(
        &canonical,
        attacker_guid,
        9001,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    let manager = canonical
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(!selected_creature_record_is_current_like_cpp(
        &manager,
        &selection,
        0,
        0,
        attacker_guid,
    ));
}

#[test]
fn awaited_creature_primary_rejects_same_guid_record_replacement_like_cpp() {
    let canonical = shared_canonical_map_manager();
    let victim_guid = test_creature_guid(98_021);
    add_canonical_test_creature_on_map(
        &canonical,
        victim_guid,
        9001,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    let old_identity = {
        let manager = canonical
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .with_creature_like_cpp(
                victim_guid,
                super::super::admission::canonical_creature_record_identity_like_cpp,
            )
            .unwrap()
    };
    {
        let manager = canonical
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(primary_creature_record_identity_is_current_like_cpp(
            &manager,
            0,
            0,
            victim_guid,
            old_identity,
        ));
    }
    add_canonical_test_creature_on_map(
        &canonical,
        victim_guid,
        9001,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    let manager = canonical
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert!(!primary_creature_record_identity_is_current_like_cpp(
        &manager,
        0,
        0,
        victim_guid,
        old_identity,
    ));
}
