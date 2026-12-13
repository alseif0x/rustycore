//! A populated production inventory load must preserve known durability at normal save.

use super::*;
use crate::handlers::test_support::session_helpers::creature_spawn_catalogs;
use std::sync::Arc;
use wow_constants::{InventoryType, ItemFieldFlags, ItemUpdateState};
use wow_persistence::{
    PersistenceOutcomeLikeCpp, PlayerEquipmentInventoryLoadRowLikeCpp,
    PlayerInventoryItemLoadRowLikeCpp, PlayerLifecyclePortLikeCpp,
    PlayerLoginAuxiliaryLoadOutcomeLikeCpp, PlayerLoginAuxiliaryLoadedLikeCpp,
    PlayerLoginItemRepairActionLikeCpp, PlayerLoginItemRepairRequestLikeCpp,
};

#[tokio::test]
async fn populated_login_loss_map_drain_and_partial_save_preserve_unrepresented_item_fields() {
    let operations = [
        wow_entities::PlayerResurrectionOperation::ReclaimCorpse {
            restore_percent: 0.5,
        },
        wow_entities::PlayerResurrectionOperation::RequestData(
            wow_entities::PlayerResurrectionRequestLikeCpp {
                resurrecter: ObjectGuid::create_player(1, 77),
                map_id: 571,
                position: wow_core::Position::ZERO,
                health: 100,
                mana: 0,
                aura: 0,
            },
        ),
    ];
    for (operation, outcome, concurrent) in operations.into_iter().flat_map(|operation| {
        [
            (PersistenceOutcomeLikeCpp::Applied { rows: 1 }, false),
            (PersistenceOutcomeLikeCpp::Applied { rows: 1 }, true),
            (
                PersistenceOutcomeLikeCpp::Failed {
                    reason: "controlled rollback".into(),
                },
                true,
            ),
        ]
        .map(|(outcome, concurrent)| (operation, outcome, concurrent))
    }) {
        let (mut session, _, output) = make_session();
        let owner = install_canonical_player_owner_for_test(&mut session, 571, 0);
        session.set_item_store(Arc::new(wow_data::ItemStore::from_records([
            wow_data::ItemRecord {
                id: 2121,
                class_id: 4,
                subclass_id: 1,
                material: 0,
                inventory_type: 5,
                sheathe_type: 0,
                random_select: 0,
                random_suffix_group_id: 0,
                scaling_stat_distribution_id: 0,
                scaling_stat_value: 0,
            },
        ])));
        session.set_item_stats_store(Arc::new(
            wow_data::ItemStatsStore::from_sparse_and_random_property_templates(
                [(
                    2121,
                    wow_data::ItemSparseTemplateEntry {
                        flags: [0; 4],
                        bag_family: 0,
                        start_quest_id: 0,
                        stackable: 1,
                        max_count: 0,
                        lock_id: 0,
                        required_reputation_rank: 0,
                        sell_price: 0,
                        buy_price: 0,
                        vendor_stack_count: 1,
                        price_variance: 1.0,
                        price_random_value: 0.0,
                        max_durability: 40,
                        other_faction_item_id: 0,
                        content_tuning_id: 0,
                        player_level_to_item_level_curve_id: 0,
                        limit_category: 0,
                        instance_bound: 0,
                        zone_bound: [0; 2],
                        required_reputation_faction: 0,
                        allowable_class: 0,
                        required_expansion: 0,
                        bonding: 0,
                        container_slots: 0,
                        inventory_type: 5,
                    },
                )],
                [(
                    2121,
                    wow_data::ItemRandomPropertyTemplateEntry {
                        item_level: 5,
                        quality: 1,
                        inventory_type: 5,
                    },
                )],
            ),
        ));
        let loaded = |id| PlayerInventoryItemLoadRowLikeCpp {
            item_entry: 2121,
            item_db_guid: id,
            count: 1,
            durability: 40,
            context: 0,
            flags: 0,
            played_time: 0,
            enchantments: String::new(),
            random_properties_id: 0,
            random_properties_seed: 0,
            gems: std::array::from_fn(|_| (0, String::new(), 0)),
            paid_money: None,
            paid_extended_cost: None,
            expiration: 0,
            spell_charges: String::new(),
            complete_payload: None,
        };
        let load_port: Arc<dyn PlayerLifecyclePortLikeCpp> = AuxiliaryLoadPortLikeCpp::new([
            PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                PlayerLoginAuxiliaryLoadedLikeCpp::EquipmentInventory(vec![
                    PlayerEquipmentInventoryLoadRowLikeCpp {
                        slot: wow_entities::EQUIPMENT_SLOT_CHEST,
                        item: loaded(9121),
                    },
                    PlayerEquipmentInventoryLoadRowLikeCpp {
                        slot: wow_entities::INVENTORY_SLOT_ITEM_START,
                        item: loaded(9122),
                    },
                ]),
            ),
            PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                PlayerLoginAuxiliaryLoadedLikeCpp::BagInventory(vec![]),
            ),
            PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                PlayerLoginAuxiliaryLoadedLikeCpp::EquipmentSets(vec![]),
            ),
            PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
                PlayerLoginAuxiliaryLoadedLikeCpp::TransmogOutfits(vec![]),
            ),
        ]);
        wow_world_character::load_inventory_for_login_like_cpp(&mut session, &load_port, owner, 1)
            .await
            .expect("populated production inventory load");
        session.set_item_effect_store(Arc::new(wow_data::ItemEffectStore::from_entries([])));
        session
            .core
            .with_owned_player_mut_like_cpp(|player| {
                assert!(
                    player
                        .inventory_runtime_like_cpp()
                        .carried_inventory_loaded_like_cpp()
                );
                player.set_inventory_slot_count(16);
                assert_eq!(
                    player.get_item_by_pos(
                        wow_entities::INVENTORY_SLOT_BAG_0,
                        wow_entities::INVENTORY_SLOT_ITEM_START
                    ),
                    Some(ObjectGuid::create_item(1, 9122))
                );
            })
            .unwrap();
        let generators = s12::id_gens(&session);
        let creatures = creature_spawn_catalogs(&session);
        wow_world_spell::cast_all_obtain_spells_like_cpp(
            &mut session,
            generators.item.as_ref(),
            &creatures,
        )
        .await
        .expect("loaded carried 2121 has no obtain effects without full Item save authority");
        let item_guid = ObjectGuid::create_item(1, 9121);
        let backpack_guid = ObjectGuid::create_item(1, 9122);
        session
            .core
            .with_owned_player_mut_like_cpp(|player| {
                assert!(
                    !player
                        .inventory_runtime_like_cpp()
                        .equipment_inventory_authority_complete_like_cpp()
                );
                for guid in [item_guid, backpack_guid] {
                    let item = &player.inventory_runtime_like_cpp().item_objects()[&guid];
                    assert_eq!(item.update_state(), ItemUpdateState::Unchanged);
                    assert_eq!(item.owner_guid(), owner);
                    assert_eq!(item.data().max_durability, 60);
                }
                player.set_player_aura_authority_complete_like_cpp(true);
                player.clear_data_changes();
            })
            .unwrap();
        assert_eq!(apply_durability_loss_all(&mut session, 0.1, false), 1);
        let canonical = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
        canonical.lock().unwrap().update(1);
        {
            let (visibility, mut hub) = crate::session::split_visibility_mut(&mut session);
            assert_eq!(visibility.send_represented_player_unit_values_updates_from_last_map_send_object_updates_like_cpp(&mut hub), 1);
        }
        assert_eq!(
            drain_server_opcodes(&output),
            vec![ServerOpcodes::UpdateObject]
        );

        let save_port = crate::session::RecordingPlayerLifecyclePort::new(outcome.clone());
        session.set_player_lifecycle_port_like_cpp(save_port.clone());
        crate::player_inventory_test_fixture::complete_known_empty_player_currencies_like_cpp(
            &mut session,
        );
        session
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player
                    .resurrection_state_mut_like_cpp()
                    .delayed_after_teleport = Some(wow_entities::PlayerResurrectionContinuation {
                    operation,
                    phase: wow_entities::PlayerResurrectionPhase::SavingPlayer,
                });
            })
            .unwrap();
        session
            .core
            .owned_inventory_access_like_cpp()
            .with_inventory_runtime_mut_like_cpp(|runtime| {
                runtime
                    .item_objects_mut()
                    .get_mut(&item_guid)
                    .unwrap()
                    .set_count(7);
            })
            .unwrap();
        save_port.hold_character_save();
        let mut save = Box::pin(s14::save_player(&mut session));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(std::future::Future::poll(save.as_mut(), &mut context).is_pending());
        let requests = save_port.character_save_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0].item_durability,
            Some(vec![wow_persistence::PlayerItemDurabilitySave {
                item_guid: 9121,
                durability: 34
            }])
        );
        assert_eq!(requests[0].inventory_items, None);
        assert!(!requests[0].committed_groups_like_cpp().inventory_items);
        // The save future owns Session; mutate only through the established Map owner.
        if concurrent {
            let mut manager = canonical.lock().unwrap();
            let player = manager
                .find_map_mut(571, 0)
                .unwrap()
                .map_mut()
                .get_typed_player_mut(owner)
                .unwrap();
            let item = player
                .inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&item_guid)
                .unwrap();
            item.set_durability(19);
            item.set_count(8);
        }
        save_port.release_character_save();
        save.await;
        session
            .core
            .with_owned_player_like_cpp(|player| {
                assert!(
                    !player
                        .inventory_runtime_like_cpp()
                        .equipment_inventory_authority_complete_like_cpp()
                );
                assert_eq!(
                    player
                        .resurrection_state_like_cpp()
                        .delayed_after_teleport
                        .unwrap()
                        .phase,
                    if matches!(outcome, PersistenceOutcomeLikeCpp::Applied { .. }) {
                        wow_entities::PlayerResurrectionPhase::PlayerSaveApplied
                    } else {
                        wow_entities::PlayerResurrectionPhase::SavingPlayer
                    }
                );
                let item = &player.inventory_runtime_like_cpp().item_objects()[&item_guid];
                assert_eq!(item.data().durability, if concurrent { 19 } else { 34 });
                assert_eq!(item.count(), if concurrent { 8 } else { 7 });
                assert_eq!(item.update_state(), ItemUpdateState::Changed);
                assert!(
                    item.item_data_changes_mask()
                        .is_set(wow_entities::ITEM_DATA_STACK_COUNT_BIT)
                );
                assert_eq!(
                    player.inventory_runtime_like_cpp().item_objects()[&backpack_guid]
                        .data()
                        .durability,
                    40
                );
            })
            .unwrap();
        if matches!(outcome, PersistenceOutcomeLikeCpp::Applied { .. }) {
            session
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    player
                        .resurrection_state_mut_like_cpp()
                        .delayed_after_teleport = None;
                })
                .unwrap();
            s14::save_player(&mut session).await;
            assert_eq!(
                save_port.character_save_requests()[1].item_durability,
                Some(vec![wow_persistence::PlayerItemDurabilitySave {
                    item_guid: 9121,
                    durability: if concurrent { 19 } else { 34 }
                }])
            );
        }
    }
}

#[tokio::test]
async fn login_refund_repair_and_refundable_before_bop_precedence_apply_to_bag_children() {
    let (mut session, _, _) = make_session();
    let owner = install_canonical_player_owner_for_test(&mut session, 571, 0);
    super::complete_item_save::install_catalogs(
        &mut session,
        &[
            (43_001, InventoryType::NonEquip as i8, 0, 1, 40),
            (43_002, InventoryType::Bag as i8, 4, 1, 40),
            (43_003, InventoryType::NonEquip as i8, 0, 1, 40),
        ],
        true,
    );
    let refundable_trade_flags =
        ItemFieldFlags::SOULBOUND | ItemFieldFlags::REFUNDABLE | ItemFieldFlags::BOP_TRADEABLE;
    let mut valid_refund = super::complete_item_save::row(43_001, 73_001, 1);
    valid_refund.flags = super::complete_item_save::item_flags(refundable_trade_flags);
    valid_refund.played_time = 3;
    valid_refund.paid_money = Some(700);
    valid_refund.paid_extended_cost = Some(8);
    let bag_item = super::complete_item_save::row(43_002, 73_002, 1);
    let mut expired_child = super::complete_item_save::row(43_003, 73_003, 1);
    expired_child.flags = super::complete_item_save::item_flags(refundable_trade_flags);
    expired_child.played_time = 7_201;
    expired_child
        .complete_payload
        .as_mut()
        .unwrap()
        .soulbound_trade_allowed_players = Some("80 81".to_owned());
    let (snapshot, port) = super::complete_item_save::load_rows(
        &mut session,
        owner,
        vec![
            super::complete_item_save::equipment(35, valid_refund),
            super::complete_item_save::equipment(wow_entities::INVENTORY_SLOT_BAG_START, bag_item),
        ],
        vec![super::complete_item_save::bag(
            wow_entities::INVENTORY_SLOT_BAG_START,
            1,
            expired_child,
        )],
        PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    )
    .await;
    let refund_guid = wow_core::ObjectGuid::create_item(1, 73_001);
    let child_guid = wow_core::ObjectGuid::create_item(1, 73_003);
    session
        .core
        .with_owned_player_like_cpp(|player| {
            let items = player.inventory_runtime_like_cpp().item_objects();
            let valid = &items[&refund_guid];
            assert!(valid.is_refundable());
            assert_eq!(valid.refund_recipient(), owner);
            assert_eq!((valid.paid_money(), valid.paid_extended_cost()), (700, 8));
            assert!(valid.soulbound_trade_allowed_guids().is_empty());
            assert!(!player.soulbound_tradeable_items().contains(&refund_guid));

            let expired = &items[&child_guid];
            assert!(!expired.has_item_flag(ItemFieldFlags::REFUNDABLE));
            assert!(expired.has_item_flag(ItemFieldFlags::BOP_TRADEABLE));
            assert!(expired.soulbound_trade_allowed_guids().is_empty());
            assert!(!player.soulbound_tradeable_items().contains(&child_guid));
            assert!(
                player
                    .inventory_runtime_like_cpp()
                    .equipment_inventory_authority_complete_like_cpp()
            );
        })
        .unwrap();
    assert_eq!(
        port.repair_requests(),
        vec![PlayerLoginItemRepairRequestLikeCpp {
            actions: vec![PlayerLoginItemRepairActionLikeCpp::ClearRefundable {
                item_guid: 73_003,
                new_flags: super::complete_item_save::item_flags(
                    ItemFieldFlags::SOULBOUND | ItemFieldFlags::BOP_TRADEABLE
                ),
            }],
        }]
    );
    assert!(
        snapshot
            .item_creates
            .iter()
            .any(|item| item.item_guid == child_guid
                && item.dynamic_flags
                    == super::complete_item_save::item_flags(
                        ItemFieldFlags::SOULBOUND | ItemFieldFlags::BOP_TRADEABLE
                    ))
    );
}

#[tokio::test]
async fn login_bop_allowlist_registers_only_with_known_template_and_complete_owner() {
    let (mut session, _, _) = make_session();
    let owner = install_canonical_player_owner_for_test(&mut session, 571, 0);
    super::complete_item_save::install_catalogs(
        &mut session,
        &[(44_001, InventoryType::NonEquip as i8, 0, 1, 40)],
        true,
    );
    let flags = super::complete_item_save::item_flags(
        ItemFieldFlags::SOULBOUND | ItemFieldFlags::BOP_TRADEABLE,
    );
    let mut valid = super::complete_item_save::row(44_001, 74_001, 1);
    valid.flags = flags;
    valid
        .complete_payload
        .as_mut()
        .unwrap()
        .soulbound_trade_allowed_players = Some("5001 5002 5001".to_owned());
    let mut unknown = super::complete_item_save::row(44_002, 74_002, 1);
    unknown.flags = flags;
    unknown
        .complete_payload
        .as_mut()
        .unwrap()
        .soulbound_trade_allowed_players = Some("6001 6002".to_owned());
    let (snapshot, port) = super::complete_item_save::load_rows(
        &mut session,
        owner,
        vec![
            super::complete_item_save::equipment(35, valid),
            super::complete_item_save::equipment(36, unknown),
        ],
        vec![],
        PersistenceOutcomeLikeCpp::Applied { rows: 0 },
    )
    .await;
    let valid_guid = wow_core::ObjectGuid::create_item(1, 74_001);
    let unknown_guid = wow_core::ObjectGuid::create_item(1, 74_002);
    session
        .core
        .with_owned_player_like_cpp(|player| {
            let items = player.inventory_runtime_like_cpp().item_objects();
            assert!(items[&valid_guid].is_bop_tradeable());
            assert_eq!(
                items[&valid_guid].soulbound_trade_allowed_guids(),
                &std::collections::HashSet::from([
                    wow_core::ObjectGuid::create_player(1, 5_001),
                    wow_core::ObjectGuid::create_player(1, 5_002),
                ])
            );
            assert!(player.soulbound_tradeable_items().contains(&valid_guid));
            assert!(
                items[&unknown_guid].is_bop_tradeable(),
                "unknown template preserves the persisted flag"
            );
            assert!(
                items[&unknown_guid]
                    .soulbound_trade_allowed_guids()
                    .is_empty()
            );
            assert!(!player.soulbound_tradeable_items().contains(&unknown_guid));
            assert!(
                player
                    .inventory_runtime_like_cpp()
                    .carried_inventory_loaded_like_cpp()
            );
            assert!(
                !player
                    .inventory_runtime_like_cpp()
                    .equipment_inventory_authority_complete_like_cpp()
            );
        })
        .unwrap();
    assert!(
        snapshot
            .item_creates
            .iter()
            .any(|item| item.item_guid == valid_guid && item.dynamic_flags & flags == flags)
    );
    assert!(
        snapshot
            .item_creates
            .iter()
            .any(|item| item.item_guid == unknown_guid && item.dynamic_flags & flags == flags)
    );
    assert!(port.repair_requests().is_empty());
}
