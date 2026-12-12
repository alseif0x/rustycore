//! Item scenarios for [`super`].
//!
//! Split out of character_tests.rs under #628; assertions and
//! registrations are unchanged and shared fixtures stay in the parent module.

use super::*;

#[tokio::test]
async fn account_item_appearance_load_preserves_independent_query_failure_like_cpp() {
    let port = CollectionLoadPortLikeCpp::new([AccountCollectionLoadOutcomeLikeCpp::Loaded(
        AccountCollectionLoadedLikeCpp::ItemAppearances {
            appearance_blocks: AccountCollectionRowsLikeCpp::Failed {
                reason: "appearance read failed".to_owned(),
            },
            favorite_appearance_ids: AccountCollectionRowsLikeCpp::Loaded(vec![91]),
        },
    )]);
    let (mut session, _) = make_session_with_send_capacity(1);
    session.set_battlenet_account_id(77);
    session.set_player_lifecycle_port_like_cpp(port);

    wow_world_inventory::load_account_item_appearances_like_cpp(&mut session).await;

    assert!(
        session
            .account_transmog_active_player_rows_like_cpp()
            .is_empty()
    );
    assert!(!session.set_appearance_is_favorite_like_cpp(91, true));
}
#[tokio::test]
async fn save_equipment_set_new_equipment_normalizes_and_sends_id_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    let item_guid = ObjectGuid::create_item(1, 55);
    insert_inv_item(
        &mut session,
        0,
        InventoryItem {
            guid: item_guid,
            entry_id: 100,
            db_guid: 55,
            inventory_type: Some(InventoryType::Head as u8),
        },
    );
    let mut pieces = [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP];
    pieces[0] = item_guid;
    let appearances = [77; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP];

    save_equipment_set(
        &mut session,
        save_equipment_set_packet(
            0,
            0,
            7,
            0,
            pieces,
            appearances,
            [12, 34],
            Some(2),
            "Tank",
            "INV_Helmet_01",
        ),
    )
    .await;

    let (generated_guid, set_type, set_id) = read_equipment_set_id(send_rx.try_recv().unwrap());
    assert_eq!((generated_guid, set_type, set_id), (1, 0, 7));
    let saved = session
        .represented_equipment_set_like_cpp(generated_guid)
        .unwrap();
    assert_eq!(saved.guid, generated_guid);
    assert_eq!(saved.set_id, 7);
    assert_eq!(saved.set_name, "Tank");
    assert_eq!(saved.set_icon, "INV_Helmet_01");
    assert_eq!(saved.pieces[0], item_guid);
    assert_eq!(saved.appearances[0], 0);
    assert_eq!(saved.appearances[1], 0);
    assert_eq!(saved.enchants, [0, 0]);
    assert_eq!(saved.assigned_spec_index, 2);
    assert_eq!(
        saved.state,
        crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::New
    );
    assert_ne!(saved.ignore_mask & (1 << 1), 0);
}
#[tokio::test]
async fn save_equipment_set_requires_process_wide_guid_allocator() {
    let (_pkt_tx, pkt_rx) = flume::bounded::<WorldPacket>(1);
    let (send_tx, send_rx) = flume::bounded::<Vec<u8>>(1);
    let mut session = WorldSession::new(
        1,
        "TestAccount".into(),
        0,
        2,
        9,
        54261,
        vec![0u8; 40],
        "esES".into(),
        pkt_rx,
        send_tx,
        crate::session::registry::build_dispatch_table(),
    );
    let ignore_mask = (1_u32 << wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP) - 1;

    save_equipment_set(
        &mut session,
        save_equipment_set_packet(
            0,
            0,
            7,
            ignore_mask,
            [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
            [0; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
            [0, 0],
            None,
            "No allocator",
            "INV_Misc_QuestionMark",
        ),
    )
    .await;

    assert!(send_rx.try_recv().is_err());
    assert!(session.represented_equipment_set_like_cpp(1).is_none());
}
#[tokio::test]
async fn concurrent_sessions_share_equipment_and_transmog_set_guid_namespace_like_cpp() {
    let (mut equipment_session, equipment_rx) = make_session_with_send_capacity(1);
    let (mut transmog_session, transmog_rx) = make_session_with_send_capacity(1);
    let generator = Arc::new(EquipmentSetGuidGeneratorLikeCpp::new(400));
    equipment_session.set_equipment_set_guid_generator_like_cpp(Arc::clone(&generator));
    transmog_session.set_equipment_set_guid_generator_like_cpp(Arc::clone(&generator));
    let ignore_mask = (1_u32 << wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP) - 1;

    tokio::join!(
        save_equipment_set(
            &mut equipment_session,
            save_equipment_set_packet(
                0,
                0,
                7,
                ignore_mask,
                [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
                [0; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
                [0, 0],
                None,
                "Equipment",
                "INV_Sword_01",
            )
        ),
        save_equipment_set(
            &mut transmog_session,
            save_equipment_set_packet(
                1,
                0,
                8,
                ignore_mask,
                [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
                [0; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
                [0, 0],
                None,
                "Transmog",
                "INV_Chest_Cloth_01",
            )
        ),
    );

    let equipment = read_equipment_set_id(equipment_rx.try_recv().unwrap());
    let transmog = read_equipment_set_id(transmog_rx.try_recv().unwrap());
    let mut guids = [equipment.0, transmog.0];
    guids.sort_unstable();
    assert_eq!(guids, [400, 401]);
    assert_eq!(equipment.1, 0);
    assert_eq!(transmog.1, 1);
    assert_eq!(generator.next_after_max_used(), 402);
}
#[tokio::test]
async fn save_equipment_set_existing_marks_changed_without_id_packet_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    session.insert_represented_equipment_set_like_cpp(
        100,
        crate::session::RepresentedEquipmentSetLikeCpp::equipment(
            7,
            -1,
            crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Unchanged,
        ),
    );
    let ignore_mask = (1_u32 << wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP) - 1;

    save_equipment_set(
        &mut session,
        save_equipment_set_packet(
            0,
            100,
            7,
            ignore_mask,
            [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
            [0; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
            [0, 0],
            None,
            "Dps",
            "INV_Sword_01",
        ),
    )
    .await;

    assert!(send_rx.try_recv().is_err());
    let saved = session.represented_equipment_set_like_cpp(100).unwrap();
    assert_eq!(saved.set_name, "Dps");
    assert_eq!(saved.assigned_spec_index, -1);
    assert_eq!(
        saved.state,
        crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Changed
    );
}
#[tokio::test]
async fn save_equipment_set_negative_type_follows_cpp_non_equipment_branch() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    let ignore_mask = (1_u32 << wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP) - 1;

    save_equipment_set(
        &mut session,
        save_equipment_set_packet(
            -1,
            0,
            7,
            ignore_mask,
            [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
            [0; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
            [0, 0],
            None,
            "Odd",
            "INV_Odd",
        ),
    )
    .await;

    let (generated_guid, set_type, set_id) = read_equipment_set_id(send_rx.try_recv().unwrap());
    assert_eq!((generated_guid, set_type, set_id), (1, -1, 7));
    let saved = session
        .represented_equipment_set_like_cpp(generated_guid)
        .unwrap();
    assert_eq!(saved.raw_set_type, -1);
    assert_eq!(
        saved.set_type,
        crate::session::RepresentedEquipmentSetTypeLikeCpp::Transmog
    );
}
#[tokio::test]
async fn save_equipment_set_rejects_equipment_guid_mismatch_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    insert_inv_item(
        &mut session,
        0,
        InventoryItem {
            guid: ObjectGuid::create_item(1, 55),
            entry_id: 100,
            db_guid: 55,
            inventory_type: Some(InventoryType::Head as u8),
        },
    );
    let mut pieces = [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP];
    pieces[0] = ObjectGuid::create_item(1, 99);

    save_equipment_set(
        &mut session,
        save_equipment_set_packet(
            0,
            0,
            7,
            0,
            pieces,
            [0; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
            [0, 0],
            None,
            "Bad",
            "INV_Bad",
        ),
    )
    .await;

    assert!(send_rx.try_recv().is_err());
    assert!(session.represented_equipment_set_like_cpp(1).is_none());
}
#[tokio::test]
async fn assign_equipment_set_spec_updates_matching_equipment_set_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    session.insert_represented_equipment_set_like_cpp(
        100,
        crate::session::RepresentedEquipmentSetLikeCpp::equipment(
            7,
            -1,
            crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Unchanged,
        ),
    );

    session
        .handle_assign_equipment_set_spec(assign_equipment_set_spec_packet(7, 2))
        .await;

    let equipment_set = session.represented_equipment_set_like_cpp(100).unwrap();
    assert_eq!(equipment_set.assigned_spec_index, 2);
    assert_eq!(
        equipment_set.state,
        crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Changed
    );
    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn assign_equipment_set_spec_preserves_new_state_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send_capacity(1);
    session.insert_represented_equipment_set_like_cpp(
        100,
        crate::session::RepresentedEquipmentSetLikeCpp::equipment(
            7,
            -1,
            crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::New,
        ),
    );

    session
        .handle_assign_equipment_set_spec(assign_equipment_set_spec_packet(7, 3))
        .await;

    let equipment_set = session.represented_equipment_set_like_cpp(100).unwrap();
    assert_eq!(equipment_set.assigned_spec_index, 3);
    assert_eq!(
        equipment_set.state,
        crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::New
    );
}
#[tokio::test]
async fn assign_equipment_set_spec_ignores_transmog_missing_and_out_of_range_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send_capacity(1);
    session.insert_represented_equipment_set_like_cpp(
        100,
        crate::session::RepresentedEquipmentSetLikeCpp::transmog(
            7,
            -1,
            crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Unchanged,
        ),
    );
    session.insert_represented_equipment_set_like_cpp(
        200,
        crate::session::RepresentedEquipmentSetLikeCpp::equipment(
            8,
            -1,
            crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Unchanged,
        ),
    );

    session
        .handle_assign_equipment_set_spec(assign_equipment_set_spec_packet(7, 4))
        .await;
    session
        .handle_assign_equipment_set_spec(assign_equipment_set_spec_packet(99, 4))
        .await;
    session
        .handle_assign_equipment_set_spec(assign_equipment_set_spec_packet(
            crate::session::MAX_EQUIPMENT_SET_INDEX_LIKE_CPP,
            4,
        ))
        .await;

    assert_eq!(
        session
            .represented_equipment_set_like_cpp(100)
            .unwrap()
            .assigned_spec_index,
        -1
    );
    assert_eq!(
        session
            .represented_equipment_set_like_cpp(200)
            .unwrap()
            .assigned_spec_index,
        -1
    );
}
#[tokio::test]
async fn delete_equipment_set_marks_existing_set_deleted_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    session.insert_represented_equipment_set_like_cpp(
        100,
        crate::session::RepresentedEquipmentSetLikeCpp::equipment(
            7,
            -1,
            crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Unchanged,
        ),
    );

    session
        .handle_delete_equipment_set(delete_equipment_set_packet(100))
        .await;

    let equipment_set = session.represented_equipment_set_like_cpp(100).unwrap();
    assert_eq!(
        equipment_set.state,
        crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::Deleted
    );
    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn delete_equipment_set_removes_new_set_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    session.insert_represented_equipment_set_like_cpp(
        100,
        crate::session::RepresentedEquipmentSetLikeCpp::equipment(
            7,
            -1,
            crate::session::RepresentedEquipmentSetUpdateStateLikeCpp::New,
        ),
    );

    session
        .handle_delete_equipment_set(delete_equipment_set_packet(100))
        .await;

    assert!(session.represented_equipment_set_like_cpp(100).is_none());
    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn delete_equipment_set_missing_id_is_silent_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);

    session
        .handle_delete_equipment_set(delete_equipment_set_packet(404))
        .await;

    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn use_equipment_set_moves_direct_inventory_item_and_sends_result_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    let item_guid = ObjectGuid::create_item(1, 55);
    insert_inv_item(
        &mut session,
        INVENTORY_SLOT_ITEM_START,
        InventoryItem {
            guid: item_guid,
            entry_id: 100,
            db_guid: 55,
            inventory_type: Some(InventoryType::Head as u8),
        },
    );
    let mut items = [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP];
    items[0] = item_guid;

    session
        .handle_use_equipment_set(use_equipment_set_packet(0x0102_0304_0506_0708, items))
        .await;

    assert_eq!(
        read_use_equipment_set_result(send_rx.try_recv().unwrap()),
        (0x0102_0304_0506_0708, 0)
    );
    assert_eq!(
        get_inv_item_by_pos(&session, INVENTORY_SLOT_BAG_0, 0)
            .unwrap()
            .guid,
        item_guid
    );
    assert!(
        get_inv_item_by_pos(&session, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START).is_none()
    );
}
#[tokio::test]
async fn use_equipment_set_applies_represented_item_mods_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(4);
    let player_guid = ObjectGuid::create_player(1, 42);
    let item_guid = ObjectGuid::create_item(1, 66);
    let entry_id = 111;
    session.set_player_guid(Some(player_guid));
    session.set_item_stats_store(Arc::new(strength_item_stats_store(entry_id, 11)));
    insert_inv_item(
        &mut session,
        INVENTORY_SLOT_ITEM_START,
        InventoryItem {
            guid: item_guid,
            entry_id,
            db_guid: 66,
            inventory_type: Some(InventoryType::Weapon as u8),
        },
    );
    let item = session.make_inventory_item_object(
        item_guid,
        entry_id,
        player_guid,
        1,
        0,
        ItemContext::None,
        INVENTORY_SLOT_ITEM_START,
    );
    insert_inv_item_obj(&mut session, item);
    let mut items = [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP];
    items[EQUIPMENT_SLOT_MAINHAND as usize] = item_guid;

    session
        .handle_use_equipment_set(use_equipment_set_packet(0x0203, items))
        .await;

    assert_eq!(
        session.represented_item_bonus_state_like_cpp().stats_base[0],
        11,
        "C++ HandleUseEquipmentSet reaches SwapItem -> EquipItem -> _ApplyItemMods"
    );
    assert_eq!(
        drain_server_opcodes(&send_rx),
        vec![
            ServerOpcodes::UpdateObject,
            ServerOpcodes::UseEquipmentSetResult
        ]
    );
}
#[tokio::test]
async fn use_equipment_set_empty_slot_unequips_to_backpack_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    let item_guid = ObjectGuid::create_item(1, 56);
    insert_inv_item(
        &mut session,
        1,
        InventoryItem {
            guid: item_guid,
            entry_id: 101,
            db_guid: 56,
            inventory_type: Some(InventoryType::Neck as u8),
        },
    );

    session
        .handle_use_equipment_set(use_equipment_set_packet(
            0x0102_0304_0506_0709,
            [ObjectGuid::EMPTY; wow_packet::packets::misc::EQUIPMENT_SET_SLOTS_LIKE_CPP],
        ))
        .await;

    assert_eq!(
        read_use_equipment_set_result(send_rx.try_recv().unwrap()),
        (0x0102_0304_0506_0709, 0)
    );
    assert!(get_inv_item_by_pos(&session, INVENTORY_SLOT_BAG_0, 1).is_none());
    assert_eq!(
        get_inv_item_by_pos(&session, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START)
            .unwrap()
            .guid,
        item_guid
    );
}
