use super::*;

#[test]
fn recent_instance_defaults_to_leader_and_zero_instance_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let group = GroupInfo::new(leader);

    assert_eq!(group.recent_instance_owner_like_cpp(631), leader);
    assert_eq!(group.recent_instance_id_like_cpp(631), 0);
}

#[test]
fn set_recent_instance_tracks_owner_and_instance_by_map_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let owner = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(leader);

    group.set_recent_instance_like_cpp(631, owner, 9001);

    assert_eq!(group.recent_instance_owner_like_cpp(631), owner);
    assert_eq!(group.recent_instance_id_like_cpp(631), 9001);
    assert_eq!(
        group.recent_instance_owner_like_cpp(533),
        leader,
        "other maps still fall back to C++ leader guid"
    );
    assert_eq!(group.recent_instance_id_like_cpp(533), 0);
}

#[test]
fn set_recent_instance_replaces_same_map_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let first_owner = ObjectGuid::create_player(1, 77);
    let second_owner = ObjectGuid::create_player(1, 88);
    let mut group = GroupInfo::new(leader);

    group.set_recent_instance_like_cpp(631, first_owner, 9001);
    group.set_recent_instance_like_cpp(631, second_owner, 9002);

    assert_eq!(group.recent_instance_owner_like_cpp(631), second_owner);
    assert_eq!(group.recent_instance_id_like_cpp(631), 9002);
}

#[test]
fn forget_recent_instance_erases_map_binding_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let owner = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(leader);

    group.set_recent_instance_like_cpp(631, owner, 9001);

    assert!(group.forget_recent_instance_like_cpp(631));
    assert!(!group.forget_recent_instance_like_cpp(631));
    assert_eq!(group.recent_instance_owner_like_cpp(631), leader);
    assert_eq!(group.recent_instance_id_like_cpp(631), 0);
}

#[test]
fn link_owned_instance_tracks_unique_instance_map_references_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let mut group = GroupInfo::new(leader);

    assert!(group.link_owned_instance_like_cpp(631, 9001));
    assert!(!group.link_owned_instance_like_cpp(631, 9001));
    assert!(group.link_owned_instance_like_cpp(631, 9002));

    let owned: Vec<_> = group.owned_instances_like_cpp().collect();
    assert_eq!(
        owned,
        vec![
            GroupOwnedInstanceLikeCpp {
                map_id: 631,
                instance_id: 9001,
            },
            GroupOwnedInstanceLikeCpp {
                map_id: 631,
                instance_id: 9002,
            },
        ]
    );
}

#[test]
fn unlink_owned_instance_removes_reference_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let mut group = GroupInfo::new(leader);

    group.link_owned_instance_like_cpp(631, 9001);

    assert!(group.unlink_owned_instance_like_cpp(631, 9001));
    assert!(!group.unlink_owned_instance_like_cpp(631, 9001));
    assert_eq!(group.owned_instances_like_cpp().count(), 0);
}

#[test]
fn reset_success_and_cannot_reset_forget_recent_instance_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let owner = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(leader);

    group.set_recent_instance_like_cpp(631, owner, 9001);
    assert!(group.apply_owned_instance_reset_result_like_cpp(
        631,
        GroupInstanceResetResultLikeCpp::Success,
        GroupInstanceResetMethodLikeCpp::Manual,
    ));
    assert_eq!(group.recent_instance_id_like_cpp(631), 0);

    group.set_recent_instance_like_cpp(631, owner, 9002);
    assert!(group.apply_owned_instance_reset_result_like_cpp(
        631,
        GroupInstanceResetResultLikeCpp::CannotReset,
        GroupInstanceResetMethodLikeCpp::Manual,
    ));
    assert_eq!(group.recent_instance_id_like_cpp(631), 0);
}

#[test]
fn reset_not_empty_forgets_only_on_change_difficulty_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let owner = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(leader);

    group.set_recent_instance_like_cpp(631, owner, 9001);
    assert!(!group.apply_owned_instance_reset_result_like_cpp(
        631,
        GroupInstanceResetResultLikeCpp::NotEmpty,
        GroupInstanceResetMethodLikeCpp::Manual,
    ));
    assert_eq!(group.recent_instance_id_like_cpp(631), 9001);

    assert!(group.apply_owned_instance_reset_result_like_cpp(
        631,
        GroupInstanceResetResultLikeCpp::NotEmpty,
        GroupInstanceResetMethodLikeCpp::OnChangeDifficulty,
    ));
    assert_eq!(group.recent_instance_id_like_cpp(631), 0);
}

#[test]
fn reset_other_result_keeps_recent_instance_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let owner = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(leader);

    group.set_recent_instance_like_cpp(631, owner, 9001);
    assert!(!group.apply_owned_instance_reset_result_like_cpp(
        631,
        GroupInstanceResetResultLikeCpp::Other,
        GroupInstanceResetMethodLikeCpp::Manual,
    ));
    assert_eq!(group.recent_instance_id_like_cpp(631), 9001);
}

#[test]
fn target_icon_list_returns_all_eight_symbols_in_cpp_order() {
    let target = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(ObjectGuid::create_player(1, 42));
    group.target_icons[3] = target.to_raw_bytes();

    let icons = group.target_icon_list_like_cpp();

    assert_eq!(icons.len(), TARGET_ICONS_COUNT_LIKE_CPP);
    assert_eq!(icons[0], (0, ObjectGuid::EMPTY));
    assert_eq!(icons[3], (3, target));
    assert_eq!(icons[7], (7, ObjectGuid::EMPTY));
}

#[test]
fn set_target_icon_out_of_range_does_not_mutate_like_cpp() {
    let target = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(ObjectGuid::create_player(1, 42));

    assert_eq!(group.set_target_icon_like_cpp(8, target), None);
    assert!(
        group
            .target_icons
            .iter()
            .all(|raw| *raw == EMPTY_TARGET_ICON_RAW_LIKE_CPP)
    );
}

#[test]
fn set_target_icon_clears_duplicate_target_before_assignment_like_cpp() {
    let target = ObjectGuid::create_player(1, 77);
    let mut group = GroupInfo::new(ObjectGuid::create_player(1, 42));
    group.set_target_icon_like_cpp(2, target).unwrap();

    let updates = group.set_target_icon_like_cpp(5, target).unwrap();

    assert_eq!(updates, vec![(2, ObjectGuid::EMPTY), (5, target)]);
    assert_eq!(group.target_icons[2], EMPTY_TARGET_ICON_RAW_LIKE_CPP);
    assert_eq!(group.target_icons[5], target.to_raw_bytes());
    assert_eq!(
        group
            .target_icon_list_like_cpp()
            .into_iter()
            .filter(|(_, icon_target)| *icon_target == target)
            .count(),
        1
    );
}

#[test]
fn add_raid_marker_preserves_cpp_slots_mask_and_duplicate_rejection() {
    let transport = ObjectGuid::create_transport(wow_core::guid::HighGuid::Transport, 0x55AA);
    let mut group = GroupInfo::new(ObjectGuid::create_player(1, 42));
    let sequence_before = group.sequence_num;
    let position = Position::xyz(12.25, -34.5, 6.75);

    assert!(group.add_raid_marker_like_cpp(3, 571, position, transport));
    assert_eq!(group.active_raid_markers_mask_like_cpp(), 1 << 3);
    assert_eq!(
        group.raid_marker_list_like_cpp(),
        vec![RaidMarkerLikeCpp {
            map_id: 571,
            position,
            transport_guid: transport,
        }]
    );
    assert_eq!(
        group.sequence_num, sequence_before,
        "C++ Group::AddRaidMarker sends RaidMarkersChanged and does not advance PartyUpdate sequence"
    );

    assert!(!group.add_raid_marker_like_cpp(3, 1, Position::ZERO, ObjectGuid::EMPTY));
    assert!(!group.add_raid_marker_like_cpp(8, 1, Position::ZERO, ObjectGuid::EMPTY));
    assert_eq!(group.active_raid_markers_mask_like_cpp(), 1 << 3);
    assert_eq!(group.raid_marker_list_like_cpp().len(), 1);
}

#[test]
fn delete_raid_marker_preserves_cpp_single_all_and_out_of_range_semantics() {
    let mut group = GroupInfo::new(ObjectGuid::create_player(1, 42));
    group.add_raid_marker_like_cpp(1, 571, Position::xyz(1.0, 2.0, 3.0), ObjectGuid::EMPTY);
    group.add_raid_marker_like_cpp(3, 571, Position::xyz(4.0, 5.0, 6.0), ObjectGuid::EMPTY);

    assert!(group.delete_raid_marker_like_cpp(1));
    assert_eq!(group.active_raid_markers_mask_like_cpp(), 1 << 3);
    assert!(!group.delete_raid_marker_like_cpp(1));
    assert_eq!(group.active_raid_markers_mask_like_cpp(), 1 << 3);

    assert!(!group.delete_raid_marker_like_cpp(9));
    assert_eq!(group.active_raid_markers_mask_like_cpp(), 1 << 3);

    assert!(group.delete_raid_marker_like_cpp(RAID_MARKERS_COUNT_LIKE_CPP as u8));
    assert_eq!(group.active_raid_markers_mask_like_cpp(), 0);
    assert!(group.raid_marker_list_like_cpp().is_empty());
}

#[test]
fn instance_transition_outcomes_are_owned_and_do_not_hold_group_guard() {
    let registry = GroupRegistry::new();
    let leader = ObjectGuid::create_player(1, 121);
    let group = GroupInfo::new(leader);
    let group_guid = group.group_guid;
    registry.register_group_like_cpp(group_guid, group);

    let recent = registry
        .set_recent_instance_transition_like_cpp(group_guid, 631, leader, 9001)
        .unwrap();
    let linked = registry
        .link_owned_instance_transition_like_cpp(group_guid, 631, 9001)
        .unwrap();
    let reset = registry
        .apply_instance_reset_transition_like_cpp(
            group_guid,
            631,
            GroupInstanceResetResultLikeCpp::Success,
            GroupInstanceResetMethodLikeCpp::Manual,
        )
        .unwrap();

    assert_eq!(recent.group.recent_instance_id_like_cpp(631), 9001);
    assert!(linked.facts);
    assert!(reset.facts);
    assert_eq!(reset.group.recent_instance_id_like_cpp(631), 0);
    assert!(
        reset
            .group
            .owned_instances_like_cpp()
            .any(|instance| instance.instance_id == 9001)
    );
}
