// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#1412`:
//! `CMSG_REPAIR_ITEM { use_guild_bank: true }` -> `Player::DurabilityRepairAll(guildBank=true)`
//! -> `Guild::HandleMemberWithdrawMoney(repair=true)` compiled WITHOUT `cfg(test)` or
//! `feature = "test-fixtures"`, proving the real production path runs without any test fixture.

use std::sync::{Arc, Mutex};

use wow_constants::{
    DeathState, InventoryType, ItemBondingType, ItemClass, ItemContext, ItemQuality,
    ItemSubClassArmor, NPCFlags1, ServerOpcodes,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::{
    DurabilityCostsEntry, DurabilityCostsStore, DurabilityQualityEntry, DurabilityQualityStore,
    ItemRandomPropertyTemplateEntry, ItemRecord, ItemSparseTemplateEntry, ItemStatsStore,
    ItemStore,
};
use wow_entities::{
    Creature, EQUIPMENT_SLOT_CHEST, EQUIPMENT_SLOT_OFFHAND, Item, ItemCreateInfo, MapObjectRecord,
    Player, PlayerInventoryItem,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::RepairItem;
use wow_persistence::{
    AccountCollectionLoadOutcomeLikeCpp, AccountCollectionLoadRequestLikeCpp,
    AccountCollectionSaveLikeCpp, GUILD_RANK_GUILD_MASTER_LIKE_CPP,
    GUILD_RANK_RIGHT_WITHDRAW_GOLD_LIKE_CPP, GUILD_RANK_RIGHT_WITHDRAW_REPAIR_LIKE_CPP,
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerBankSlotPurchaseRequestLikeCpp,
    PlayerBuybackClearRequestLikeCpp, PlayerCharacterBaseLoadOutcomeLikeCpp,
    PlayerCharacterBaseLoadRequestLikeCpp, PlayerCharacterSaveRequestLikeCpp,
    PlayerCharacterSaveResultLikeCpp, PlayerCurrencySaveRequestLikeCpp,
    PlayerDurabilityRepairSaveLikeCpp, PlayerGuildBankRepairAllowanceLikeCpp,
    PlayerGuildBankRepairAllowanceOutcomeLikeCpp, PlayerGuildBankRepairPersistenceOutcomeLikeCpp,
    PlayerGuildBankRepairPersistenceRequestLikeCpp, PlayerHomebindPersistenceRequestLikeCpp,
    PlayerInitialWorldStatesLoadOutcomeLikeCpp, PlayerLifecyclePortLikeCpp,
    PlayerLoginAdmissionLoadOutcomeLikeCpp, PlayerLoginAdmissionLoadRequestLikeCpp,
    PlayerLoginAuxiliaryLoadOutcomeLikeCpp, PlayerLoginAuxiliaryLoadRequestLikeCpp,
    PlayerLoginItemRepairRequestLikeCpp, PlayerLoginPetTalentResetOutcomeLikeCpp,
    PlayerLoginTransportLoadOutcomeLikeCpp, PlayerLoginTransportLoadRequestLikeCpp,
    PlayerMoneyTransactionOutcomeLikeCpp, PlayerMoneyTransactionRequestLikeCpp,
    PlayerMoneyWriteRequestLikeCpp, PlayerOfflineMarkLikeCpp, PlayerOnlineMarkRequestLikeCpp,
    PlayerRealmCharacterCountRefreshRequestLikeCpp, PlayerTalentResetPersistenceRequestLikeCpp,
    PlayerUncageItemStateLoadOutcomeLikeCpp, PlayerUncageItemStateRequestLikeCpp,
    PlayerXpPersistenceRequestLikeCpp,
};
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_inventory::handle_repair_item_with_generator_like_cpp;

#[derive(Debug, Clone)]
enum PersistBehavior {
    RealChecks,
    ForceUnknown,
}

struct GuildRepairPort {
    allowance: Mutex<Option<PlayerGuildBankRepairAllowanceLikeCpp>>,
    behavior: Mutex<PersistBehavior>,
    recorded_requests: Mutex<Vec<PlayerGuildBankRepairPersistenceRequestLikeCpp>>,
}

impl GuildRepairPort {
    fn new(allowance: Option<PlayerGuildBankRepairAllowanceLikeCpp>) -> Arc<Self> {
        Arc::new(Self {
            allowance: Mutex::new(allowance),
            behavior: Mutex::new(PersistBehavior::RealChecks),
            recorded_requests: Mutex::new(Vec::new()),
        })
    }

    fn allowance_snapshot(&self) -> Option<PlayerGuildBankRepairAllowanceLikeCpp> {
        *self.allowance.lock().unwrap()
    }
}

impl PlayerLifecyclePortLikeCpp for GuildRepairPort {
    fn load_guild_bank_repair_allowance_like_cpp<'a>(
        &'a self,
        _player_guid: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerGuildBankRepairAllowanceOutcomeLikeCpp> {
        let outcome = match *self.allowance.lock().unwrap() {
            Some(allowance) => PlayerGuildBankRepairAllowanceOutcomeLikeCpp::Allowance(allowance),
            None => PlayerGuildBankRepairAllowanceOutcomeLikeCpp::NotInGuild,
        };
        Box::pin(async move { outcome })
    }

    fn persist_guild_bank_repair_like_cpp<'a>(
        &'a self,
        request: PlayerGuildBankRepairPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerGuildBankRepairPersistenceOutcomeLikeCpp> {
        self.recorded_requests.lock().unwrap().push(request.clone());
        let behavior = self.behavior.lock().unwrap().clone();
        if matches!(behavior, PersistBehavior::ForceUnknown) {
            return Box::pin(async {
                PlayerGuildBankRepairPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                    reason: "simulated lost connection on COMMIT".to_owned(),
                }
            });
        }

        let mut guard = self.allowance.lock().unwrap();
        let Some(state) = guard.as_mut() else {
            return Box::pin(async {
                PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
                    reason: "not in guild".to_owned(),
                }
            });
        };
        if state.guild_id != request.guild_id {
            return Box::pin(async {
                PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
                    reason: "guild mismatch".to_owned(),
                }
            });
        }
        if state.bank_money < request.amount {
            return Box::pin(async {
                PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
                    reason: "insufficient guild bank money".to_owned(),
                }
            });
        }
        if !state.has_repair_right_like_cpp() {
            return Box::pin(async {
                PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
                    reason: "rank lacks GR_RIGHT_WITHDRAW_REPAIR".to_owned(),
                }
            });
        }
        if state.remaining_money_like_cpp() < request.amount {
            return Box::pin(async {
                PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Rejected {
                    reason: "insufficient remaining daily allowance".to_owned(),
                }
            });
        }
        state.bank_money -= request.amount;
        state.withdrawn_money = state.withdrawn_money.saturating_add(request.amount);
        let new_bank_money = state.bank_money;
        Box::pin(async move {
            PlayerGuildBankRepairPersistenceOutcomeLikeCpp::Committed { new_bank_money }
        })
    }

    fn mark_offline_like_cpp<'a>(
        &'a self,
        _: PlayerOfflineMarkLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected mark_offline_like_cpp")
    }
    fn persist_homebind_like_cpp<'a>(
        &'a self,
        _: PlayerHomebindPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected persist_homebind_like_cpp")
    }
    fn clear_buyback_like_cpp<'a>(
        &'a self,
        _: PlayerBuybackClearRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected clear_buyback_like_cpp")
    }
    fn persist_money_transaction_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyTransactionRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        panic!("unexpected persist_money_transaction_like_cpp")
    }
    fn persist_bank_slot_purchase_like_cpp<'a>(
        &'a self,
        _: PlayerBankSlotPurchaseRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerMoneyTransactionOutcomeLikeCpp> {
        panic!("unexpected persist_bank_slot_purchase_like_cpp")
    }
    fn load_uncage_item_state_like_cpp<'a>(
        &'a self,
        _: PlayerUncageItemStateRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerUncageItemStateLoadOutcomeLikeCpp> {
        panic!("unexpected load_uncage_item_state_like_cpp")
    }
    fn persist_durability_repair_like_cpp<'a>(
        &'a self,
        _: PlayerDurabilityRepairSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected persist_durability_repair_like_cpp")
    }
    fn persist_money_write_like_cpp<'a>(
        &'a self,
        _: PlayerMoneyWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected persist_money_write_like_cpp")
    }
    fn persist_currency_save_like_cpp<'a>(
        &'a self,
        _: PlayerCurrencySaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected persist_currency_save_like_cpp")
    }
    fn persist_talent_reset_like_cpp<'a>(
        &'a self,
        _: PlayerTalentResetPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected persist_talent_reset_like_cpp")
    }
    fn persist_xp_like_cpp<'a>(
        &'a self,
        _: PlayerXpPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected persist_xp_like_cpp")
    }
    fn refresh_realm_character_count_like_cpp<'a>(
        &'a self,
        _: PlayerRealmCharacterCountRefreshRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected refresh_realm_character_count_like_cpp")
    }
    fn load_initial_world_states_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PlayerInitialWorldStatesLoadOutcomeLikeCpp> {
        panic!("unexpected load_initial_world_states_like_cpp")
    }
    fn load_login_transports_like_cpp<'a>(
        &'a self,
        _: PlayerLoginTransportLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginTransportLoadOutcomeLikeCpp> {
        panic!("unexpected load_login_transports_like_cpp")
    }
    fn load_character_base_like_cpp<'a>(
        &'a self,
        _: PlayerCharacterBaseLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterBaseLoadOutcomeLikeCpp> {
        panic!("unexpected load_character_base_like_cpp")
    }
    fn load_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, AccountCollectionLoadOutcomeLikeCpp> {
        panic!("unexpected load_account_collection_like_cpp")
    }
    fn load_login_admission_like_cpp<'a>(
        &'a self,
        _: PlayerLoginAdmissionLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAdmissionLoadOutcomeLikeCpp> {
        panic!("unexpected load_login_admission_like_cpp")
    }
    fn load_login_auxiliary_like_cpp<'a>(
        &'a self,
        _: PlayerLoginAuxiliaryLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginAuxiliaryLoadOutcomeLikeCpp> {
        panic!("unexpected load_login_auxiliary_like_cpp")
    }
    fn persist_login_item_repairs_like_cpp<'a>(
        &'a self,
        _: PlayerLoginItemRepairRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected persist_login_item_repairs_like_cpp")
    }
    fn reset_login_pet_talents_like_cpp<'a>(
        &'a self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'a, PlayerLoginPetTalentResetOutcomeLikeCpp> {
        panic!("unexpected reset_login_pet_talents_like_cpp")
    }
    fn mark_player_online_like_cpp<'a>(
        &'a self,
        _: PlayerOnlineMarkRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected mark_player_online_like_cpp")
    }
    fn save_account_collection_like_cpp<'a>(
        &'a self,
        _: AccountCollectionSaveLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        panic!("unexpected save_account_collection_like_cpp")
    }
    fn save_character_like_cpp<'a>(
        &'a self,
        _: PlayerCharacterSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PlayerCharacterSaveResultLikeCpp> {
        panic!("unexpected save_character_like_cpp")
    }
}

struct RepairHarness {
    session: WorldSession,
    send_rx: flume::Receiver<Vec<u8>>,
    manager: Arc<Mutex<MapManager>>,
    port: Arc<GuildRepairPort>,
    player_guid: ObjectGuid,
    npc_guid: ObjectGuid,
    cheap_item_guid: ObjectGuid,
    expensive_item_guid: ObjectGuid,
    item_guid_gen: ObjectGuidGenerator,
}

fn make_damaged_item(
    guid: ObjectGuid,
    entry: u32,
    owner: ObjectGuid,
    slot: u8,
    durability: u32,
    max_durability: u32,
) -> Item {
    let mut item = Item::new(0);
    item.initialize_created_state(ItemCreateInfo {
        guid,
        item_id: entry,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability,
        expiration: 0,
        spell_charges: [0; 5],
    });
    item.set_count(1);
    item.set_durability(durability);
    item.set_max_durability(max_durability);
    item.set_slot(slot);
    item
}

impl RepairHarness {
    fn new(allowance: Option<PlayerGuildBankRepairAllowanceLikeCpp>) -> Self {
        let (_, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            1,
            "GuildRepairTester".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            packet_rx,
            send_tx,
            build_dispatch_table(),
        );
        let port = GuildRepairPort::new(allowance);
        session.set_player_lifecycle_port_like_cpp(port.clone());

        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let player_guid = ObjectGuid::create_player(1, 5001);
        let npc_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1234, 9001);
        let cheap_item_guid = ObjectGuid::create_item(1, 7001);
        let expensive_item_guid = ObjectGuid::create_item(1, 7002);

        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);

            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(0, 0).unwrap();
            player
                .unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 20.0, 0.0, 0.0));
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_max_health(100);
            player.unit_mut().set_health(100);
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player.unit_mut().set_faction(1);
            player.set_money(500);
            player.set_inventory_slot_count(16);
            player
                .inventory_runtime_mut_like_cpp()
                .set_equipment_inventory_authority_complete_like_cpp(true);

            // Cheap damaged item: entry 101 (Chest, armor subclass 4, cost factor 5, missing 3 dur -> 3 * 5 * 1.25 = 18.75 -> 18c)
            let cheap = make_damaged_item(
                cheap_item_guid,
                101,
                player_guid,
                EQUIPMENT_SLOT_CHEST,
                10,
                13,
            );
            player
                .store_top_level_item(EQUIPMENT_SLOT_CHEST, cheap_item_guid)
                .unwrap();
            player
                .inventory_runtime_mut_like_cpp()
                .inventory_items_mut()
                .insert(
                    EQUIPMENT_SLOT_CHEST,
                    PlayerInventoryItem {
                        guid: cheap_item_guid,
                        entry_id: 101,
                        db_guid: cheap_item_guid.counter() as u64,
                        inventory_type: Some(InventoryType::Chest as u8),
                    },
                );
            player
                .inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .insert(cheap_item_guid, cheap);

            // Expensive damaged item: entry 100 (Shield, armor subclass Shield, cost factor 13, missing 40 dur -> 40 * 13 * 1.25 = 650c)
            let expensive = make_damaged_item(
                expensive_item_guid,
                100,
                player_guid,
                EQUIPMENT_SLOT_OFFHAND,
                10,
                50,
            );
            player
                .store_top_level_item(EQUIPMENT_SLOT_OFFHAND, expensive_item_guid)
                .unwrap();
            player
                .inventory_runtime_mut_like_cpp()
                .inventory_items_mut()
                .insert(
                    EQUIPMENT_SLOT_OFFHAND,
                    PlayerInventoryItem {
                        guid: expensive_item_guid,
                        entry_id: 100,
                        db_guid: expensive_item_guid.counter() as u64,
                        inventory_type: Some(InventoryType::Shield as u8),
                    },
                );
            player
                .inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .insert(expensive_item_guid, expensive);

            let mut npc = Creature::new(false);
            npc.unit_mut().world_mut().object_mut().create(npc_guid);
            npc.unit_mut().world_mut().object_mut().set_entry(1234);
            let _ = npc.unit_mut().world_mut().set_map(0, 0);
            npc.unit_mut()
                .world_mut()
                .relocate(Position::new(11.0, 20.0, 0.0, 0.0));
            npc.unit_mut().world_mut().object_mut().add_to_world();
            npc.unit_mut().set_death_state(DeathState::Alive);
            npc.unit_mut().set_max_health(100);
            npc.unit_mut().set_health(100);
            npc.unit_mut()
                .set_npc_flags_like_cpp(NPCFlags1::REPAIR.bits());
            npc.unit_mut().set_faction(35);
            npc.set_ai_identity_runtime(1234, 35, NPCFlags1::REPAIR.bits(), 0);

            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_creature(npc).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
        }
        session.set_state(SessionState::LoggedIn);

        let sparse = |inventory_type: InventoryType, max_durability: u32| ItemSparseTemplateEntry {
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
            price_variance: 0.0,
            price_random_value: 0.0,
            max_durability,
            other_faction_item_id: 0,
            content_tuning_id: 0,
            player_level_to_item_level_curve_id: 0,
            limit_category: 0,
            instance_bound: 0,
            zone_bound: [0, 0],
            required_reputation_faction: 0,
            allowable_class: -1,
            required_expansion: 0,
            bonding: ItemBondingType::None as u8,
            container_slots: 0,
            inventory_type: inventory_type as i8,
        };
        session.set_item_store(Arc::new(ItemStore::from_records([
            ItemRecord {
                id: 100,
                class_id: ItemClass::Armor as u8,
                subclass_id: ItemSubClassArmor::Shield as u8,
                material: 0,
                inventory_type: InventoryType::Shield as i8,
                sheathe_type: 0,
                random_select: 0,
                random_suffix_group_id: 0,
                scaling_stat_distribution_id: 0,
                scaling_stat_value: 0,
            },
            ItemRecord {
                id: 101,
                class_id: ItemClass::Armor as u8,
                subclass_id: 4,
                material: 0,
                inventory_type: InventoryType::Chest as i8,
                sheathe_type: 0,
                random_select: 0,
                random_suffix_group_id: 0,
                scaling_stat_distribution_id: 0,
                scaling_stat_value: 0,
            },
        ])));
        session.set_item_stats_store(Arc::new(
            ItemStatsStore::from_stats_sparse_and_random_property_templates(
                [],
                [
                    (100, sparse(InventoryType::Shield, 50)),
                    (101, sparse(InventoryType::Chest, 13)),
                ],
                [
                    (
                        100,
                        ItemRandomPropertyTemplateEntry {
                            item_level: 57,
                            quality: ItemQuality::Rare as i8,
                            inventory_type: InventoryType::Shield as i8,
                        },
                    ),
                    (
                        101,
                        ItemRandomPropertyTemplateEntry {
                            item_level: 57,
                            quality: ItemQuality::Rare as i8,
                            inventory_type: InventoryType::Chest as i8,
                        },
                    ),
                ],
            ),
        ));
        session.set_durability_costs_store(Arc::new(DurabilityCostsStore::from_entries([
            DurabilityCostsEntry {
                id: 57,
                weapon_sub_class_cost: [0; 21],
                armor_sub_class_cost: std::array::from_fn(|i| {
                    if i == ItemSubClassArmor::Shield as usize {
                        13
                    } else if i == 4 {
                        5
                    } else {
                        0
                    }
                }),
            },
        ])));
        session.set_durability_quality_store(Arc::new(DurabilityQualityStore::from_entries([
            DurabilityQualityEntry {
                id: (ItemQuality::Rare as u32 + 1) * 2,
                data: 1.25,
            },
        ])));
        session.set_faction_template_store(Arc::new(FactionTemplateStore::from_entries([
            FactionTemplateEntry {
                id: 1,
                faction: 0,
                flags: 0,
                faction_group: 2,
                friend_group: 2,
                enemy_group: 0,
                enemies: [0; 8],
                friend: [0; 8],
            },
            FactionTemplateEntry {
                id: 35,
                faction: 0,
                flags: 0,
                faction_group: 2,
                friend_group: 2,
                enemy_group: 0,
                enemies: [0; 8],
                friend: [0; 8],
            },
        ])));

        assert!(
            SessionHubHostLikeCpp::hub_ref(&session)
                .represented_npc_can_interact_with_like_cpp(npc_guid, NPCFlags1::REPAIR.bits(), 0)
                .is_some(),
            "repair blacksmith must be interactable"
        );

        Self {
            session,
            send_rx,
            manager,
            port,
            player_guid,
            npc_guid,
            cheap_item_guid,
            expensive_item_guid,
            item_guid_gen: ObjectGuidGenerator::new(HighGuid::Item, 9000),
        }
    }

    fn item_durability(&self, item_guid: ObjectGuid) -> u32 {
        let mgr = self.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap();
        let player = map.map().get_typed_player(self.player_guid).unwrap();
        player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&item_guid)
            .unwrap()
            .data()
            .durability
    }

    fn player_money(&self) -> u64 {
        let mgr = self.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap();
        map.map()
            .get_typed_player(self.player_guid)
            .unwrap()
            .money()
    }

    async fn repair_all_with_guild_bank(&mut self) {
        handle_repair_item_with_generator_like_cpp(
            &mut self.session,
            &self.item_guid_gen,
            RepairItem {
                npc_guid: self.npc_guid,
                item_guid: ObjectGuid::EMPTY,
                use_guild_bank: true,
            },
        )
        .await;
    }
}

fn opcode(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

#[tokio::test]
async fn guild_bank_repair_repairs_cheapest_items_within_daily_allowance_and_emits_bank_money_event()
 {
    // Cheap item costs 18c; expensive item costs 650c.
    // Daily allowance left: 200c -> repairs cheap item ONLY, debits 18c from guild bank.
    let mut h = RepairHarness::new(Some(PlayerGuildBankRepairAllowanceLikeCpp {
        guild_id: 77,
        rank_id: 2,
        bank_money: 10_000,
        rank_rights: GUILD_RANK_RIGHT_WITHDRAW_REPAIR_LIKE_CPP,
        bank_money_per_day: 500,
        withdrawn_money: 300,
    }));

    h.repair_all_with_guild_bank().await;

    assert_eq!(h.item_durability(h.cheap_item_guid), 13);
    assert_eq!(h.item_durability(h.expensive_item_guid), 10);
    assert_eq!(
        h.player_money(),
        500,
        "player personal gold must not change"
    );

    let reqs = h.port.recorded_requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].guild_id, 77);
    assert_eq!(reqs[0].amount, 19);
    assert_eq!(
        reqs[0].durability_repairs,
        vec![PlayerDurabilityRepairSaveLikeCpp {
            item_db_guid: h.cheap_item_guid.counter() as u64,
            durability: 13,
        }]
    );
    let after = h.port.allowance_snapshot().unwrap();
    assert_eq!(after.bank_money, 9_981);
    assert_eq!(after.withdrawn_money, 319);

    let pkts: Vec<Vec<u8>> = h.send_rx.try_iter().collect();
    assert!(
        pkts.iter()
            .any(|p| opcode(p) == ServerOpcodes::UpdateObject as u16)
    );
    let money_event = pkts
        .iter()
        .find(|p| opcode(p) == ServerOpcodes::GuildEventBankMoneyChanged as u16)
        .expect("SMSG_GUILD_EVENT_BANK_MONEY_CHANGED must be emitted");
    let mut reader = WorldPacket::from_bytes(&money_event[2..]);
    assert_eq!(reader.read_uint64().unwrap(), 9_981);
}

#[tokio::test]
async fn guild_master_ignores_daily_limit_and_repairs_all_items_from_guild_bank() {
    let mut h = RepairHarness::new(Some(PlayerGuildBankRepairAllowanceLikeCpp {
        guild_id: 77,
        rank_id: GUILD_RANK_GUILD_MASTER_LIKE_CPP,
        bank_money: 5_000,
        rank_rights: 0,
        bank_money_per_day: 0,
        withdrawn_money: 100_000,
    }));

    h.repair_all_with_guild_bank().await;

    assert_eq!(h.item_durability(h.cheap_item_guid), 13);
    assert_eq!(h.item_durability(h.expensive_item_guid), 50);
    let reqs = h.port.recorded_requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].amount, 669);
    assert_eq!(reqs[0].durability_repairs.len(), 2);
    assert_eq!(h.port.allowance_snapshot().unwrap().bank_money, 4_331);
}

#[tokio::test]
async fn guild_bank_repair_rejected_without_repair_right_leaves_items_unchanged() {
    // Rank has GR_RIGHT_WITHDRAW_GOLD but NOT GR_RIGHT_WITHDRAW_REPAIR:
    // HandleMemberWithdrawMoney(repair=true) rejects under row lock, so nothing is repaired.
    let mut h = RepairHarness::new(Some(PlayerGuildBankRepairAllowanceLikeCpp {
        guild_id: 77,
        rank_id: 3,
        bank_money: 5_000,
        rank_rights: GUILD_RANK_RIGHT_WITHDRAW_GOLD_LIKE_CPP,
        bank_money_per_day: 2_000,
        withdrawn_money: 0,
    }));

    h.repair_all_with_guild_bank().await;

    assert_eq!(h.item_durability(h.cheap_item_guid), 10);
    assert_eq!(h.item_durability(h.expensive_item_guid), 10);
    assert_eq!(h.port.allowance_snapshot().unwrap().bank_money, 5_000);
    let pkts: Vec<Vec<u8>> = h.send_rx.try_iter().collect();
    assert!(
        !pkts
            .iter()
            .any(|p| opcode(p) == ServerOpcodes::GuildEventBankMoneyChanged as u16)
    );
}

#[tokio::test]
async fn guild_bank_repair_not_in_guild_returns_silently_without_persisting() {
    let mut h = RepairHarness::new(None);
    h.repair_all_with_guild_bank().await;

    assert_eq!(h.item_durability(h.cheap_item_guid), 10);
    assert_eq!(h.item_durability(h.expensive_item_guid), 10);
    assert!(h.port.recorded_requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn guild_bank_repair_unknown_commit_quarantines_session_without_mutating_runtime() {
    let mut h = RepairHarness::new(Some(PlayerGuildBankRepairAllowanceLikeCpp {
        guild_id: 77,
        rank_id: 1,
        bank_money: 5_000,
        rank_rights: GUILD_RANK_RIGHT_WITHDRAW_REPAIR_LIKE_CPP,
        bank_money_per_day: 2_000,
        withdrawn_money: 0,
    }));
    *h.port.behavior.lock().unwrap() = PersistBehavior::ForceUnknown;

    h.repair_all_with_guild_bank().await;

    assert_eq!(h.item_durability(h.cheap_item_guid), 10);
    assert_eq!(h.item_durability(h.expensive_item_guid), 10);
    assert_eq!(h.session.state(), SessionState::Disconnecting);
}
