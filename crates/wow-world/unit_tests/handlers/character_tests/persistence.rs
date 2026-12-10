//! Persistence scenarios for [`super`].
//!
//! Split out of character_tests.rs under #628; assertions and
//! registrations are unchanged and shared fixtures stay in the parent module.

use super::*;

#[test]
fn continue_login_has_no_concrete_persistence_after_remaining_writes_move() {
    let handler = concat!(
        include_str!("../../../../wow-world-application/src/continue_login/login.rs"),
        include_str!("../../../../wow-world-character/src/login_session/action_buttons.rs"),
        include_str!("../../../../wow-world-character/src/login_session/aura_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/cuf_profiles.rs"),
        include_str!("../../../../wow-world-character/src/login_session/currency_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/default_skills.rs"),
        include_str!("../../../../wow-world-character/src/login_session/glyph_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/group_loading.rs"),
        include_str!("../../../../wow-world-lifecycle/src/pet_session/login_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/reputation_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/skill_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/spell_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/spell_map_finalization.rs"),
        include_str!("../../../../wow-world-character/src/login_session/talent_loading.rs"),
        include_str!("../../../../wow-world-character/src/login_session/transport_restore.rs"),
    );

    assert!(handler.contains("reset_login_pet_talents_like_cpp"));
    assert!(handler.contains("mark_player_online_like_cpp"));
    for concrete in [
        "char_db()",
        "CharStatements::",
        "SqlTransaction::",
        ".prepare(",
        ".execute(",
        ".commit_transaction(",
    ] {
        assert!(
            !handler.contains(concrete),
            "continue-login still contains concrete persistence: {concrete}"
        );
    }
}

#[tokio::test]
async fn account_collection_loads_cross_the_typed_port_in_login_order_like_cpp() {
    let port = CollectionLoadPortLikeCpp::new([
        AccountCollectionLoadOutcomeLikeCpp::Loaded(AccountCollectionLoadedLikeCpp::Toys(vec![
            AccountToyLoadRowLikeCpp {
                item_id: -1,
                is_favorite: true,
                has_fanfare: true,
            },
            AccountToyLoadRowLikeCpp {
                item_id: 42,
                is_favorite: true,
                has_fanfare: false,
            },
        ])),
        AccountCollectionLoadOutcomeLikeCpp::Loaded(AccountCollectionLoadedLikeCpp::Heirlooms(
            vec![
                AccountHeirloomLoadRowLikeCpp {
                    item_id: -1,
                    flags: 1,
                },
                AccountHeirloomLoadRowLikeCpp {
                    item_id: 43,
                    flags: 2,
                },
            ],
        )),
        AccountCollectionLoadOutcomeLikeCpp::Loaded(
            AccountCollectionLoadedLikeCpp::ItemAppearances {
                appearance_blocks: AccountCollectionRowsLikeCpp::Loaded(vec![
                    AccountMaskBlockLikeCpp {
                        block_index: 1,
                        mask: 2,
                    },
                ]),
                favorite_appearance_ids: AccountCollectionRowsLikeCpp::Loaded(vec![9]),
            },
        ),
        AccountCollectionLoadOutcomeLikeCpp::Loaded(
            AccountCollectionLoadedLikeCpp::TransmogIllusions {
                illusion_blocks: vec![AccountMaskBlockLikeCpp {
                    block_index: 2,
                    mask: 4,
                }],
            },
        ),
        AccountCollectionLoadOutcomeLikeCpp::Loaded(AccountCollectionLoadedLikeCpp::Mounts(vec![
            AccountMountLoadRowLikeCpp {
                mount_spell_id: -1,
                flags: 1,
            },
            AccountMountLoadRowLikeCpp {
                mount_spell_id: 123,
                flags: 2,
            },
        ])),
    ]);
    let (mut session, _) = make_session_with_send_capacity(1);
    session.set_battlenet_account_id(77);
    session.set_player_lifecycle_port_like_cpp(port.clone());

    session.load_account_toys_like_cpp().await;
    session.load_account_heirlooms_like_cpp().await;
    wow_world_inventory::load_account_item_appearances_like_cpp(&mut session).await;
    wow_world_inventory::load_account_transmog_illusions_like_cpp(&mut session).await;
    assert!(wow_world_spell::load_account_mounts_like_cpp(&mut session).await);

    assert_eq!(session.account_toy_rows_like_cpp(), vec![(42, true, false)]);
    assert_eq!(session.account_heirloom_rows_like_cpp(), vec![(43, 2)]);
    assert_eq!(
        session.account_transmog_active_player_rows_like_cpp(),
        vec![0, 2]
    );
    assert!(!session.set_appearance_is_favorite_like_cpp(9, true));
    assert!(session.has_transmog_illusion_like_cpp(66));
    assert_eq!(
        session.account_mount_rows_like_cpp(),
        vec![AccountMount {
            spell_id: 123,
            flags: 2,
        }]
    );
    assert_eq!(
        port.requests(),
        vec![
            AccountCollectionLoadRequestLikeCpp::Toys {
                bnet_account_id: 77
            },
            AccountCollectionLoadRequestLikeCpp::Heirlooms {
                bnet_account_id: 77
            },
            AccountCollectionLoadRequestLikeCpp::ItemAppearances {
                bnet_account_id: 77
            },
            AccountCollectionLoadRequestLikeCpp::TransmogIllusions {
                bnet_account_id: 77
            },
            AccountCollectionLoadRequestLikeCpp::Mounts {
                bnet_account_id: 77
            },
        ]
    );
}

#[tokio::test]
async fn typed_map_corpse_empty_load_marks_the_map_once_like_cpp() {
    let (session, manager, port) =
        map_corpse_session_with_port_like_cpp(PersistedMapCorpseLoadOutcomeLikeCpp::Loaded {
            corpses: Vec::new(),
            phases: MapCorpseAuxiliaryLoadOutcomeLikeCpp::Loaded(Vec::new()),
            customizations: MapCorpseAuxiliaryLoadOutcomeLikeCpp::Loaded(Vec::new()),
        });

    let outcome = wow_world_character::load_map_corpse_data_like_cpp(&session, 571, 9).await;

    assert_eq!(outcome, MapCorpseLoadOutcomeLikeCpp::default());
    assert_eq!(
        port.requests(),
        vec![MapCorpseLoadRequestLikeCpp {
            map_id: 571,
            instance_id: 9,
        }]
    );
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(571, 9)
            .unwrap()
            .map()
            .corpse_data_loaded_like_cpp()
    );
}

#[tokio::test]
async fn initial_world_state_port_applies_saved_overlay_after_templates_like_cpp() {
    let port = CollectionLoadPortLikeCpp::for_initial_world_states([
        PlayerInitialWorldStatesLoadOutcomeLikeCpp {
            templates: PlayerInitialWorldStateRowsLikeCpp::Loaded(vec![
                PlayerInitialWorldStateTemplateRowLikeCpp {
                    id: 10,
                    default_value: 1,
                    map_ids_csv: String::new(),
                    area_ids_csv: String::new(),
                },
            ]),
            saved_values: PlayerInitialWorldStateRowsLikeCpp::Loaded(vec![
                PlayerInitialWorldStateValueRowLikeCpp { id: 10, value: 22 },
            ]),
        },
    ]);
    let (mut session, _) = make_session_with_send_capacity(1);
    session.set_player_lifecycle_port_like_cpp(port);

    let states =
        wow_world_character::load_initial_world_states_for_login_like_cpp(&session, 571, 0).await;

    assert!(states.contains(&(10, 22)));
    assert!(!states.contains(&(10, 1)));
}

#[test]
fn homebind_retry_refreshes_zone_when_saved_coordinates_already_match_like_cpp() {
    run_login_grid_cleanup_test(|| {
        let (mut session, _send_rx) = make_session_with_send_capacity(1);
        let guid = ObjectGuid::create_player(1, 46);
        let homebind_position = Position::new(10.0, 20.0, 30.0, 1.0);
        let canonical: crate::session::SharedCanonicalMapManager =
            Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
            wow_data::MapEntry {
                id: 1,
                instance_type: wow_data::map::MAP_COMMON,
                expansion_id: 0,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
        ])));
        assert!(session.ensure_login_player_controller_like_cpp(
            guid,
            "MatchingHomebind".to_string(),
            homebind_position,
            1,
            1,
            1,
            10,
            0,
        ));

        let mut map_id = 1;
        let mut zone_id = 999;
        let mut position = homebind_position;
        assert!(session.retry_login_at_homebind_like_cpp(
            &mut map_id,
            &mut zone_id,
            &mut position,
            CharacterLoginLocationLikeCpp {
                map_id: 1,
                bind_area_id: Some(12),
                position: homebind_position,
            },
        ));

        assert_eq!(map_id, 1);
        assert_eq!(zone_id, 12);
        assert_eq!(position, homebind_position);
        assert_eq!(
            crate::session::hub_ref(&session).player_zone_area_like_cpp(),
            Some((12, 12))
        );
        assert_eq!(
            session.current_canonical_player_map_key_like_cpp(),
            Some(wow_map::MapKey::new(1, 0))
        );
    });
}

#[test]
fn login_stat_update_derives_and_syncs_loaded_enchantment_bonuses_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send_capacity(4);
    let player_guid = ObjectGuid::create_player(1, 81);
    let item_guid = ObjectGuid::create_item(1, 82);
    session.set_player_guid(Some(player_guid));
    session.set_loaded_player_identity_like_cpp(571, 1, 5, 80, 0);
    set_priest_level80_stats(&mut session, 1000, 40);
    attach_stat_update_player_with_mana_and_health(&mut session, player_guid, 777, 1320, 77, 110);
    session
        .mutate_canonical_player_like_cpp(|player| player.unit_mut().set_level(80))
        .unwrap();
    session.set_spell_item_enchantment_store(Arc::new(
        wow_data::SpellItemEnchantmentStore::from_entries([
            wow_data::SpellItemEnchantmentEntry {
                id: 920,
                effect_arg: [
                    wow_constants::ItemModType::Stamina as u32,
                    wow_constants::ItemModType::Mana as u32,
                    wow_constants::ItemModType::Strength as u32,
                ],
                effect_points_min: [3, 4, 2],
                effect_scaling_points: [0.0; 3],
                item_visual: 0,
                flags: wow_constants::SpellItemEnchantmentFlags::empty(),
                required_skill_id: 0,
                required_skill_rank: 0,
                item_level: 1,
                charges: 0,
                effect: [wow_constants::ItemEnchantmentType::Stat as u8; 3],
                condition_id: 0,
                min_level: 1,
                max_level: 0,
            },
            wow_data::SpellItemEnchantmentEntry {
                id: 921,
                effect_arg: [
                    wow_constants::ItemModType::ManaRegeneration as u32,
                    wow_constants::spell::SpellSchools::Fire as u32,
                    0,
                ],
                effect_points_min: [25, 9, 0],
                effect_scaling_points: [0.0; 3],
                item_visual: 0,
                flags: wow_constants::SpellItemEnchantmentFlags::empty(),
                required_skill_id: 0,
                required_skill_rank: 0,
                item_level: 1,
                charges: 0,
                effect: [
                    wow_constants::ItemEnchantmentType::Stat as u8,
                    wow_constants::ItemEnchantmentType::Resistance as u8,
                    wow_constants::ItemEnchantmentType::None as u8,
                ],
                condition_id: 0,
                min_level: 1,
                max_level: 0,
            },
        ]),
    ));
    let mut item = session.make_inventory_item_object(
        item_guid,
        700,
        player_guid,
        1,
        0,
        ItemContext::None,
        wow_entities::EQUIPMENT_SLOT_CHEST,
    );
    item.set_enchantment(EnchantmentSlot::EnhancementPermanent, 920, 0, 0);
    item.set_enchantment(EnchantmentSlot::EnhancementTemporary, 921, 0, 0);
    session.insert_inventory_item_object(item);

    let outcome = session.apply_loaded_equipped_item_enchantments_like_cpp(item_guid);
    assert!(outcome.send_stat_update);
    assert_eq!(
        session.represented_item_bonus_state_like_cpp().stats_base,
        [2, 0, 3, 0, 0]
    );
    assert_eq!(session.represented_item_bonus_state_like_cpp().mana_base, 4);
    assert_eq!(
        session
            .represented_item_bonus_state_like_cpp()
            .mana_regen_bonus,
        25
    );
    let (_, changes) = session
        .player_stat_changes_with_represented_item_bonuses_like_cpp(true)
        .expect("login stat changes with loaded enchantments");

    assert_eq!(changes.health, 13, "current health clamps to the new max");
    assert_eq!(
        changes.max_health, 13,
        "CreateHealth is zero and stamina supplies max HP"
    );
    assert_eq!(changes.power0, 777, "current mana remains authoritative");
    assert_eq!(
        changes.max_power0, 1324,
        "flat mana is derived before max power"
    );
    assert_eq!(changes.stats, [12, 10, 13, 40, 30]);
    assert_eq!(
        changes.attack_power, -20,
        "ChrClasses priest AP coefficients"
    );
    assert_eq!(changes.mana_regen_combat, 5.0);
    assert_eq!(changes.mana_regen_mp5, 0.0);
    let expected_spirit_regen = 40.0_f32.sqrt() * 30.0 * 0.003345;
    assert!((changes.mana_regen - (5.0 + expected_spirit_regen)).abs() < 0.0001);
    assert_eq!(
        session.canonical_player_health_snapshot_like_cpp(),
        Some((13, 13))
    );
    assert_eq!(
        session.canonical_player_power_snapshot_like_cpp(PowerType::Mana),
        Some((777, 1324))
    );
    let effective = session
        .canonical_player_effective_combat_stats_like_cpp()
        .expect("effective combat stats are owned by the canonical Player");
    assert_eq!(effective.stats, [12, 10, 13, 40, 30]);
    assert_eq!(effective.max_mana, 1324);
    assert_eq!(effective.combat_ratings, [0; 32]);
    assert_eq!(effective.resistances, [20, 0, 9, 0, 0, 0, 0]);

    let spell_id = 90_084;
    session.set_spell_store(Arc::new(total_stat_percentage_spell_store_like_cpp(
        spell_id, false,
    )));
    session.set_state(crate::session::SessionState::LoggedIn);
    session
        .apply_aura(spell_id, player_guid, 30_000, 1)
        .expect("apply total-stat aura over loaded enchantments");
    assert_eq!(
        session.canonical_player_health_snapshot_like_cpp(),
        Some((13, 80)),
        "absolute aura recalc keeps the loaded +3 stamina enchant before doubling stamina"
    );

    let slot = session
        .visible_aura_slot_for_spell_like_cpp(spell_id)
        .expect("total-stat aura slot");
    session.remove_aura(slot).expect("remove total-stat aura");
    assert_eq!(
        session.canonical_player_health_snapshot_like_cpp(),
        Some((13, 13)),
        "absolute aura removal keeps the loaded enchantment bonus"
    );
}

#[test]
fn committed_swap_updates_top_level_and_nested_container_positions_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send_capacity(1);
    let player_guid = ObjectGuid::create_player(1, 42);
    let bag_guid = ObjectGuid::create_item(1, 80);
    let nested_guid = ObjectGuid::create_item(1, 81);
    let backpack_guid = ObjectGuid::create_item(1, 82);
    session.set_player_guid(Some(player_guid));
    session.insert_inventory_item_like_cpp(
        INVENTORY_SLOT_BAG_START,
        InventoryItem {
            guid: bag_guid,
            entry_id: 600,
            db_guid: 80,
            inventory_type: Some(InventoryType::Bag as u8),
        },
    );
    session.insert_inventory_item_like_cpp(
        INVENTORY_SLOT_ITEM_START,
        InventoryItem {
            guid: backpack_guid,
            entry_id: 701,
            db_guid: 82,
            inventory_type: Some(InventoryType::NonEquip as u8),
        },
    );
    let bag = session.make_inventory_item_object(
        bag_guid,
        600,
        player_guid,
        1,
        0,
        ItemContext::None,
        INVENTORY_SLOT_BAG_START,
    );
    session.insert_inventory_item_object(bag);
    let mut nested = session.make_inventory_item_object(
        nested_guid,
        700,
        player_guid,
        1,
        0,
        ItemContext::None,
        0,
    );
    nested.set_container_guid_and_slot(bag_guid, INVENTORY_SLOT_BAG_START);
    session.insert_inventory_item_object(nested);
    let backpack = session.make_inventory_item_object(
        backpack_guid,
        701,
        player_guid,
        1,
        0,
        ItemContext::None,
        INVENTORY_SLOT_ITEM_START,
    );
    session.insert_inventory_item_object(backpack);

    assert!(session.apply_committed_inventory_item_swap_like_cpp(
        INVENTORY_SLOT_BAG_START,
        0,
        INVENTORY_SLOT_BAG_0,
        INVENTORY_SLOT_ITEM_START,
    ));
    assert_eq!(
        session
            .get_inventory_item_by_pos(INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START)
            .map(|item| item.guid),
        Some(nested_guid)
    );
    assert_eq!(
        session
            .get_inventory_item_by_pos(INVENTORY_SLOT_BAG_START, 0)
            .map(|item| item.guid),
        Some(backpack_guid)
    );
}

#[path = "persistence/resource_regeneration.rs"]
mod resource_regeneration;
