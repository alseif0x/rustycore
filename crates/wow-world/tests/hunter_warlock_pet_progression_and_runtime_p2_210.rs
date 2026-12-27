// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.210 end-to-end integration tests:
//! Live Hunter & Warlock Pet Progression & Runtime Parity (`Pet.cpp`, `SpellEffects.cpp`,
//! `Player.cpp:2531-2533, 28317-28402`, `KillRewarder.cpp:166-168`):
//! - Warlock `Summon Pet (56)` with `Guardian::InitStatsForLevel` (Mana, SP bonus,
//!   weapon damage bounds), `InitPetCreateSpells`, async `character_pet`/`pet_spell` save,
//!   and `SMSG_PET_SPELLS_MESSAGE`.
//! - Hunter `Tame Beast (55)` + `Call Pet (883)` (`entry == 0`) async DB hydration.
//! - Hunter `Feed Pet (101)` `Pet::HaveInDiet` enforcement (`CreatureFamily.PetFoodMask`
//!   + `ItemStatsStore` / `item_template_addon.FoodType`) + triggered aura `1539`.
//! - Weapon-damage melee scaling, pet killing-blow creature death finalization + pet XP,
//!   owner level synchronization (`Pet::SynchronizeLevelWithOwner`), and `Pet::Update`
//!   corpse / lost-owner removal.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::unit::{DeathState, PowerType, UnitDynFlags};
use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::spell_effect_types;
use wow_data::{
    CreatureBaseStatsRecordLikeCpp, CreatureBaseStatsStoreLikeCpp,
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp,
    ItemRandomPropertyTemplateEntry, ItemRecord, ItemSparseTemplateEntry, ItemStatsStore,
    ItemStore, PetFamilySpellStoreLikeCpp, SpellEffectInfo, SpellInfo, SpellStore,
};
use wow_entities::{
    Creature, INVENTORY_SLOT_ITEM_START, Item, MapObjectRecord, PetType, Player,
    PlayerInventoryItem, ReactState, SpellCastMetadata,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_persistence::{
    ArenaPetPersistenceOutcomeLikeCpp, CharacterPetPersistRowLikeCpp,
    ItemTemplateAddonCatalogPersistencePortLikeCpp, ItemTemplateAddonCatalogRequestLikeCpp,
    ItemTemplateAddonLootMetadataOutcomeLikeCpp, ItemTemplateAddonMoneyOutcomeLikeCpp,
    PersistenceFutureLikeCpp, PetAuraPersistRowLikeCpp, PetSpellPersistRowLikeCpp,
    PetStablePersistencePortLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_application::drain_outer_post_cast_signals_like_cpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{CreatureTextCatalogsLikeCpp, tick_live_pets_on_maps_at_ms_like_cpp};
use wow_world_spell::{
    SPELL_FEED_PET_EFFECT_LIKE_CPP,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

#[derive(Default)]
struct RecordingPetStablePort {
    pets: Mutex<Vec<CharacterPetPersistRowLikeCpp>>,
    spells: Mutex<Vec<(u32, Vec<PetSpellPersistRowLikeCpp>)>>,
}

impl PetStablePersistencePortLikeCpp for RecordingPetStablePort {
    fn load_owner_pets_like_cpp(
        &self,
        owner_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterPetPersistRowLikeCpp>, String>> {
        let rows = self
            .pets
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.owner_guid_low == owner_guid_low)
            .cloned()
            .collect();
        Box::pin(async move { Ok(rows) })
    }
    fn save_pet_like_cpp(
        &self,
        pet: CharacterPetPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        let mut pets = self.pets.lock().unwrap();
        pets.retain(|r| r.pet_number != pet.pet_number);
        pets.push(pet);
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn rename_pet_like_cpp(
        &self,
        _: u64,
        _: u32,
        _: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn update_pet_slot_like_cpp(
        &self,
        _: u64,
        _: u32,
        _: u8,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn swap_pet_slots_like_cpp(
        &self,
        _: u64,
        _: u32,
        _: u8,
        _: u32,
        _: u8,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn delete_pet_like_cpp(
        &self,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn load_pet_spells_like_cpp(
        &self,
        pet_number: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetSpellPersistRowLikeCpp>, String>> {
        let rows = self
            .spells
            .lock()
            .unwrap()
            .iter()
            .find(|(num, _)| *num == pet_number)
            .map(|(_, s)| s.clone())
            .unwrap_or_default();
        Box::pin(async move { Ok(rows) })
    }
    fn save_pet_spells_like_cpp(
        &self,
        pet_number: u32,
        spells: Vec<PetSpellPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        let mut list = self.spells.lock().unwrap();
        list.retain(|(num, _)| *num != pet_number);
        list.push((pet_number, spells));
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
    fn load_pet_auras_like_cpp(
        &self,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetAuraPersistRowLikeCpp>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn save_pet_auras_like_cpp(
        &self,
        _: u32,
        _: Vec<PetAuraPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        Box::pin(async { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
}

struct MockFoodAddonPort {
    meat_item_id: u32,
}

impl ItemTemplateAddonCatalogPersistencePortLikeCpp for MockFoodAddonPort {
    fn load_item_template_addon_money_like_cpp<'a>(
        &'a self,
        _: ItemTemplateAddonCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, ItemTemplateAddonMoneyOutcomeLikeCpp> {
        Box::pin(async { ItemTemplateAddonMoneyOutcomeLikeCpp::Missing })
    }
    fn load_item_template_addon_loot_metadata_like_cpp<'a>(
        &'a self,
        _: ItemTemplateAddonCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, ItemTemplateAddonLootMetadataOutcomeLikeCpp> {
        Box::pin(async { ItemTemplateAddonLootMetadataOutcomeLikeCpp::Missing })
    }
    fn load_item_template_addon_food_type_like_cpp<'a>(
        &'a self,
        request: ItemTemplateAddonCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, Result<Option<u8>, String>> {
        let val = (request.item_entry == self.meat_item_id).then_some(1u8); // FoodType 1 = Meat
        Box::pin(async move { Ok(val) })
    }
}

fn sparse_tpl(max_stack: i32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable: max_stack,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 0.0,
        price_random_value: 0.0,
        max_durability: 0,
        other_faction_item_id: 0,
        content_tuning_id: 0,
        player_level_to_item_level_curve_id: 0,
        limit_category: 0,
        instance_bound: 0,
        zone_bound: [0; 2],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: 0,
        container_slots: 0,
        inventory_type: 0,
    }
}

fn make_spell(spell_id: i32, effect: u32, bp: i32, m1: i32, target_a: u32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_base_points: bp,
            effect_misc_value_1: m1,
            implicit_target_1: target_a,
            ..Default::default()
        }],
    }
}

fn creature_tpl(entry: u32, name: &str, family: u32) -> CreatureTemplateLifecycleRecordLikeCpp {
    CreatureTemplateLifecycleRecordLikeCpp {
        entry,
        name: name.to_owned(),
        faction: 35,
        speed_walk: 2.5,
        speed_run: 7.0,
        scale: 1.0,
        creature_type: 1,
        family,
        unit_class: 1,
        swim_allowed: true,
        ..Default::default()
    }
}

fn drain(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn add_item(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    player_guid: ObjectGuid,
    slot: u8,
    db_guid: i64,
    entry: u32,
    count: u32,
) -> ObjectGuid {
    let item_guid = ObjectGuid::create_item(1, db_guid);
    let mut item = Item::new(0);
    item.object_mut().create(item_guid);
    item.object_mut().set_entry(entry);
    item.set_owner_guid(player_guid);
    item.set_contained_in(player_guid);
    item.set_slot(slot);
    item.set_count(count);
    let mut guard = canonical.lock().unwrap();
    let p = guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(player_guid)
        .unwrap();
    let inv = p.inventory_runtime_mut_like_cpp();
    inv.store_item_object_like_cpp(item);
    inv.store_item_in_slot_like_cpp(
        slot,
        PlayerInventoryItem {
            guid: item_guid,
            entry_id: entry,
            db_guid: db_guid as u64,
            inventory_type: None,
        },
    );
    item_guid
}

#[tokio::test]
async fn p2_210_hunter_and_warlock_pet_tame_call_feed_combat_xp_and_lifecycle_parity() {
    const SPELL_SUMMON_IMP: i32 = 688;
    const SPELL_TAME_BEAST: i32 = 1515;
    const SPELL_CALL_PET: i32 = 883;
    const SPELL_FEED_PET: i32 = 6991;
    const NPC_IMP: u32 = 416;
    const NPC_TIMBER_WOLF: u32 = 299;
    const FAMILY_WOLF: u32 = 1;
    const FAMILY_IMP: u32 = 23;
    const ITEM_MEAT: u32 = 117; // FoodType 1 (via MariaDB addon port!)
    const ITEM_BREAD: u32 = 4540; // FoodType 4 (Bread — rejected by Wolf!)

    let mut spell_store = SpellStore::new();
    spell_store.insert(
        SPELL_SUMMON_IMP,
        make_spell(
            SPELL_SUMMON_IMP,
            spell_effect_types::SPELL_EFFECT_SUMMON_PET,
            0,
            NPC_IMP as i32,
            1,
        ),
    );
    spell_store.insert(
        SPELL_TAME_BEAST,
        make_spell(
            SPELL_TAME_BEAST,
            spell_effect_types::SPELL_EFFECT_TAME_CREATURE,
            0,
            0,
            6,
        ),
    );
    spell_store.insert(
        SPELL_CALL_PET,
        make_spell(
            SPELL_CALL_PET,
            spell_effect_types::SPELL_EFFECT_SUMMON_PET,
            0,
            0,
            1,
        ),
    );
    spell_store.insert(
        SPELL_FEED_PET,
        make_spell(
            SPELL_FEED_PET,
            spell_effect_types::SPELL_EFFECT_FEED_PET,
            0,
            0,
            1,
        ),
    );
    let spell_store = Arc::new(spell_store);

    let tpl_store = Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
        creature_tpl(NPC_IMP, "Imp", FAMILY_IMP),
        creature_tpl(NPC_TIMBER_WOLF, "Timber Wolf", FAMILY_WOLF),
    ]));
    let base_stats = Arc::new(CreatureBaseStatsStoreLikeCpp::from_records([
        (
            20,
            1,
            CreatureBaseStatsRecordLikeCpp {
                base_health: [1_400; 3],
                base_mana: 600,
                base_armor: 1_000,
                attack_power: 100,
                ranged_attack_power: 0,
                base_damage: [20.0; 3],
            },
        ),
        (
            21,
            1,
            CreatureBaseStatsRecordLikeCpp {
                base_health: [1_600; 3],
                base_mana: 650,
                base_armor: 1_050,
                attack_power: 110,
                ranged_attack_power: 0,
                base_damage: [22.0; 3],
            },
        ),
    ]));
    // Wolf eats Meat (bit 0 = mask 0x1).
    let family_store = Arc::new(
        PetFamilySpellStoreLikeCpp::default().with_pet_food_masks_like_cpp([(FAMILY_WOLF, 0x0001)]),
    );
    let item_store = Arc::new(ItemStore::from_records([
        ItemRecord {
            id: ITEM_MEAT,
            class_id: 0,
            subclass_id: 5,
            material: 0,
            inventory_type: 0,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
        ItemRecord {
            id: ITEM_BREAD,
            class_id: 0,
            subclass_id: 5,
            material: 0,
            inventory_type: 0,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
    ]));
    // Bread has FoodType=4 in ItemStatsStore; Meat intentionally has 0 in ItemStatsStore so
    // it tests the live MariaDB `item_template_addon.FoodType` fallback port!
    let item_stats = Arc::new(
        ItemStatsStore::from_sparse_and_random_property_templates(
            [(ITEM_MEAT, sparse_tpl(20)), (ITEM_BREAD, sparse_tpl(20))],
            [
                (
                    ITEM_MEAT,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 20,
                        quality: 1,
                        inventory_type: 0,
                    },
                ),
                (
                    ITEM_BREAD,
                    ItemRandomPropertyTemplateEntry {
                        item_level: 20,
                        quality: 1,
                        inventory_type: 0,
                    },
                ),
            ],
        )
        .with_food_types_like_cpp([(ITEM_BREAD, 4)]),
    );

    let canonical = shared_map_manager();
    let player_reg = Arc::new(PlayerRegistry::default());
    let pet_port = Arc::new(RecordingPetStablePort::default());
    let pos = Position::new(100.0, 100.0, 10.0, 0.0);

    let hunter_guid = ObjectGuid::create_player(1, 210_001);
    let warlock_guid = ObjectGuid::create_player(1, 210_002);
    let wild_wolf_guid = ObjectGuid::create_creature_like_cpp(0, 0, NPC_TIMBER_WOLF, 210_100);
    let mob_guid = ObjectGuid::create_creature_like_cpp(0, 0, 55_001, 210_200);

    let (hunter_handle, warlock_handle) = {
        let mut guard = canonical.lock().unwrap();
        guard.create_map_entry(0, 0, 0, ManagedMapKind::World);
        let mut h = Box::new(Player::new(Some(210_001), false));
        h.unit_mut().world_mut().object_mut().create(hunter_guid);
        h.unit_mut().set_class(3); // CLASS_HUNTER
        h.unit_mut().set_level(20);
        h.unit_mut().set_death_state(DeathState::Alive);
        let hh = guard.install_detached_player_like_cpp(h).unwrap();
        guard
            .attach_player_like_cpp(hh, MapKey::new(0, 0), pos)
            .unwrap();

        let mut w = Box::new(Player::new(Some(210_002), false));
        w.unit_mut().world_mut().object_mut().create(warlock_guid);
        w.unit_mut().set_class(9); // CLASS_WARLOCK
        w.unit_mut().set_level(20);
        w.unit_mut().set_death_state(DeathState::Alive);
        let wh = guard.install_detached_player_like_cpp(w).unwrap();
        guard
            .attach_player_like_cpp(wh, MapKey::new(0, 0), pos)
            .unwrap();

        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let mut wolf = Creature::new(false);
        wolf.unit_mut()
            .world_mut()
            .object_mut()
            .create(wild_wolf_guid);
        wolf.unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(NPC_TIMBER_WOLF);
        wolf.unit_mut().world_mut().set_map(0, 0).unwrap();
        wolf.unit_mut()
            .world_mut()
            .relocate(Position::new(103.0, 100.0, 10.0, 0.0));
        wolf.unit_mut().set_level(19);
        wolf.unit_mut().set_max_health(500);
        wolf.unit_mut().set_health(500);
        wolf.unit_mut().set_death_state(DeathState::Alive);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(wolf).unwrap())
            .unwrap();

        let mut mob = Creature::new(false);
        mob.unit_mut().world_mut().object_mut().create(mob_guid);
        mob.unit_mut().world_mut().object_mut().set_entry(55_001);
        mob.unit_mut().world_mut().set_map(0, 0).unwrap();
        mob.unit_mut()
            .world_mut()
            .relocate(Position::new(102.0, 100.0, 10.0, 0.0));
        mob.unit_mut().set_level(19);
        mob.unit_mut().set_max_health(20);
        mob.unit_mut().set_health(20);
        mob.unit_mut().set_death_state(DeathState::Alive);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(mob).unwrap())
            .unwrap();
        (hh, wh)
    };

    let build_sess = |guid: ObjectGuid, handle: wow_map::PlayerHandle, class: u8, name: &str| {
        let (_ptx, prx) = flume::bounded(8);
        let (stx, srx) = flume::unbounded();
        let (rtx, _rrx) = flume::unbounded();
        let mut s = WorldSession::new(
            guid.counter() as u32,
            name.to_owned(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            prx,
            stx.clone(),
            build_dispatch_table(),
        );
        s.set_canonical_map_manager(Arc::clone(&canonical));
        s.set_player_registry(Arc::clone(&player_reg));
        s.set_item_store(Arc::clone(&item_store));
        s.set_item_stats_store(Arc::clone(&item_stats));
        s.set_creature_template_lifecycle_store_like_cpp(Arc::clone(&tpl_store));
        wow_world_character::CharacterLoginHostLikeCpp::lifecycle_mut(&mut s)
            .set_item_template_addon_catalog_persistence_port_like_cpp(Arc::new(
                MockFoodAddonPort {
                    meat_item_id: ITEM_MEAT,
                },
            ));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut s);
            core.install_realm_send_channel_for_test(rtx.clone());
            core.player_guid = Some(guid);
            core.player_handle_like_cpp = Some(handle);
            core.current_map_id = 0;
            core.directory.pet_stable_persistence =
                Some(Arc::clone(&pet_port) as Arc<dyn PetStablePersistencePortLikeCpp>);
        }
        {
            let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut s);
            cat.spell_catalogs.spell_store = Some(Arc::clone(&spell_store));
            cat.spell_catalogs.pet_family_spell_store = Some(Arc::clone(&family_store));
            cat.creature_base_stats_store_like_cpp = Some(Arc::clone(&base_stats));
        }
        s.set_state(SessionState::LoggedIn);
        player_reg.register_or_replace(
            guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                    name,
                    guid.counter() as u32,
                    0,
                    0,
                    1,
                    class,
                    0,
                    0,
                    "enUS",
                    Some(handle),
                ),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: 0,
                    instance_id: 0,
                    position: pos,
                    is_in_world: true,
                    level: 20,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx: stx,
                realm_send_tx: rtx,
                command_tx: s.session_command_tx(),
                session_phase_tx: detached_session_phase_rail_like_cpp(),
                durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                    DurableCreatureRuntimeCommandsLikeCpp::default(),
                )),
                client_visible_guids_like_cpp: Default::default(),
                client_visible_transports_like_cpp: Default::default(),
                advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
                visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
            },
            Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
        );
        (s, srx)
    };

    let (mut hunter, hunter_rx) = build_sess(hunter_guid, hunter_handle, 3, "Rexxar");
    let (mut warlock, warlock_rx) = build_sess(warlock_guid, warlock_handle, 9, "Guldan");
    let hc = SessionHandlerCatalogsLikeCpp::default();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);

    // 1. Warlock Summon Imp (56): Guardian::InitStatsForLevel + character_pet save + SMSG_PET_SPELLS_MESSAGE.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut warlock,
        &item_gen,
        &hc.creature_spawns,
        SPELL_SUMMON_IMP,
        warlock_guid,
        warlock_guid,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .expect("Summon Imp cast succeeds");
    drain_outer_post_cast_signals_like_cpp(&mut warlock).await;
    let imp_guid = SessionHubHostLikeCpp::hub_ref(&warlock)
        .represented_pet_guid_like_cpp()
        .expect("warlock imp summoned");
    {
        let guard = canonical.lock().unwrap();
        let imp = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_pet(imp_guid)
            .unwrap();
        assert_eq!(imp.pet_type(), PetType::Summon);
        assert_eq!(
            imp.creature().max_health(),
            1_400,
            "Imp must use CreatureBaseStats, not 1000"
        );
        assert_eq!(imp.creature().unit().get_max_power(PowerType::Mana), 600);
        assert_eq!(imp.creature().ai_ownership().min_damage, 15);
        assert_eq!(imp.creature().ai_ownership().max_damage, 25);
    }
    assert!(
        drain(&warlock_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetSpellsMessage as u16),
        "Summon Imp must send SMSG_PET_SPELLS_MESSAGE"
    );
    assert_eq!(
        pet_port.pets.lock().unwrap().len(),
        1,
        "Summon Imp must save character_pet row"
    );

    // 2. Hunter Tame Beast (55) on level-19 Timber Wolf -> saves character_pet, Focus=100, SMSG_PET_SPELLS_MESSAGE.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut hunter,
        &item_gen,
        &hc.creature_spawns,
        SPELL_TAME_BEAST,
        wild_wolf_guid,
        hunter_guid,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: wild_wolf_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("Tame Beast cast succeeds");
    drain_outer_post_cast_signals_like_cpp(&mut hunter).await;
    let wolf_guid = SessionHubHostLikeCpp::hub_ref(&hunter)
        .represented_pet_guid_like_cpp()
        .expect("hunter wolf tamed");
    {
        let guard = canonical.lock().unwrap();
        let wolf = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_pet(wolf_guid)
            .unwrap();
        assert_eq!(wolf.pet_type(), PetType::Hunter);
        assert_eq!(wolf.creature().level(), 19);
        assert_eq!(wolf.creature().unit().get_max_power(PowerType::Focus), 100);
        assert!(wolf.pet_next_level_experience() > 0);
    }
    assert!(
        drain(&hunter_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetSpellsMessage as u16),
        "Tame Beast must emit SMSG_PET_SPELLS_MESSAGE"
    );

    // 3. Dismiss Wolf from map, then cast Hunter Call Pet (883, entry == 0) -> loads from character_pet!
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let _ = map.remove_map_object(wolf_guid);
        if let Some(p) = map.get_typed_player_mut(hunter_guid) {
            p.set_pet_guid_like_cpp(None);
            p.unit_mut()
                .subsystems_mut()
                .control
                .set_pet_guid(ObjectGuid::EMPTY);
        }
    }
    SessionHubHostLikeCpp::hub_mut(&mut hunter).set_player_pet_guid_like_cpp(None);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut hunter,
        &item_gen,
        &hc.creature_spawns,
        SPELL_CALL_PET,
        hunter_guid,
        hunter_guid,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .expect("Call Pet cast succeeds");
    drain_outer_post_cast_signals_like_cpp(&mut hunter).await;
    let recalled_guid = SessionHubHostLikeCpp::hub_ref(&hunter)
        .represented_pet_guid_like_cpp()
        .expect(
            "Call Pet (883, entry == 0) must load and spawn saved Hunter pet from character_pet",
        );
    assert!(
        drain(&hunter_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetSpellsMessage as u16)
    );

    // 3b. CMSG_REQUEST_PET_INFO returns real CreatureFamily (FAMILY_WOLF = 1) on the wire.
    let req_pet_info_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::RequestPetInfo)
        .expect("RequestPetInfo handler registered");
    (req_pet_info_entry.handler)(&mut hunter, &hc, WorldPacket::from_bytes(&[])).await;
    let pet_info_payload = drain(&hunter_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::PetSpellsMessage as u16)
        .map(|(_, body)| body)
        .expect("CMSG_REQUEST_PET_INFO must emit SMSG_PET_SPELLS_MESSAGE");
    let mut pet_info_pkt = WorldPacket::from_bytes(&pet_info_payload);
    assert_eq!(pet_info_pkt.read_packed_guid().unwrap(), recalled_guid);
    assert_eq!(
        pet_info_pkt.read_uint16().unwrap(),
        FAMILY_WOLF as u16,
        "CMSG_REQUEST_PET_INFO must populate real CreatureFamily instead of 0"
    );

    // 4. Feed Pet (101): Bread (FoodType=4) rejected for Wolf; Meat (FoodType=1 via DB addon port) accepted + aura 1539!
    let bread_guid = add_item(
        &canonical,
        hunter_guid,
        INVENTORY_SLOT_ITEM_START,
        210_501,
        ITEM_BREAD,
        2,
    );
    let meat_guid = add_item(
        &canonical,
        hunter_guid,
        INVENTORY_SLOT_ITEM_START + 1,
        210_502,
        ITEM_MEAT,
        2,
    );
    {
        let mut guard = canonical.lock().unwrap();
        let wolf = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(recalled_guid)
            .unwrap();
        wolf.creature_mut().unit_mut().set_health(500);
    }
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut hunter,
        &item_gen,
        &hc.creature_spawns,
        SPELL_FEED_PET,
        recalled_guid,
        hunter_guid,
        SpellCastVisual::default(),
        SpellTargetData {
            item: bread_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await;
    drain_outer_post_cast_signals_like_cpp(&mut hunter).await;
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let bread_cnt = map
            .get_typed_player(hunter_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&bread_guid)
            .unwrap()
            .count();
        assert_eq!(
            bread_cnt, 2,
            "Wolf must reject Bread (HaveInDiet = false) without consuming it"
        );
        let wolf = map.get_typed_pet(recalled_guid).unwrap();
        assert!(
            !wolf
                .creature()
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_FEED_PET_EFFECT_LIKE_CPP)
        );
    }

    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut hunter,
        &item_gen,
        &hc.creature_spawns,
        SPELL_FEED_PET,
        recalled_guid,
        hunter_guid,
        SpellCastVisual::default(),
        SpellTargetData {
            item: meat_guid,
            ..Default::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("Feed Pet (Meat) cast succeeds");
    drain_outer_post_cast_signals_like_cpp(&mut hunter).await;
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let meat_cnt = map
            .get_typed_player(hunter_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&meat_guid)
            .unwrap()
            .count();
        assert_eq!(meat_cnt, 1, "Wolf must consume 1 Meat");
        let wolf = map.get_typed_pet(recalled_guid).unwrap();
        assert!(
            wolf.creature()
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_FEED_PET_EFFECT_LIKE_CPP),
            "Feed Pet must apply triggered aura 1539 (Feed Pet Effect)"
        );
        assert!(
            wolf.creature().current_health() > 500,
            "Feed Pet must heal pet"
        );
    }

    // 5. Pet killing-blow finalization (DeathState::Corpse + LOOTABLE + owner tap + pet XP) & owner level sync.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let wolf = map.get_typed_pet_mut(recalled_guid).unwrap();
        wolf.creature_mut().set_react_state(ReactState::Aggressive);
        wolf.creature_mut().unit_mut().set_attacking(Some(mob_guid));
        wolf.creature_mut().ai_ownership_mut().swing_timer_ms = 0;
        wolf.creature_mut().ai_ownership_mut().min_damage = 25;
        wolf.creature_mut().ai_ownership_mut().max_damage = 35;
    }
    let mut dirty = Vec::new();
    let world_cats = CreatureTextCatalogsLikeCpp::default();
    let _ = tick_live_pets_on_maps_at_ms_like_cpp(
        &world_cats,
        &canonical,
        &player_reg,
        &|_| None,
        500,
        1_700_000_000_000,
        &mut dirty,
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let mob = map.get_typed_creature(mob_guid).unwrap();
        assert_eq!(
            mob.unit().death_state(),
            DeathState::Corpse,
            "pet killing blow must transition victim to Corpse"
        );
        assert_ne!(
            mob.unit().world().object().dynamic_flags() & (UnitDynFlags::Lootable as u32),
            0,
            "pet killing blow must mark victim LOOTABLE"
        );
        let wolf = map.get_typed_pet(recalled_guid).unwrap();
        assert!(
            wolf.pet_experience() > 0 || wolf.creature().level() >= 20,
            "pet killing blow must award Hunter pet XP"
        );
    }

    // 6. Owner level-up -> SynchronizeLevelWithOwner scales Hunter pet to level 21!
    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(hunter_guid)
            .unwrap();
        p.unit_mut().set_level(21);
    }
    SessionHubHostLikeCpp::hub_mut(&mut hunter)
        .sync_represented_xp_level_to_canonical_and_client_like_cpp(true, 0);
    {
        let guard = canonical.lock().unwrap();
        let wolf = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_pet(recalled_guid)
            .unwrap();
        assert_eq!(
            wolf.creature().level(),
            21,
            "owner level-up must synchronize Hunter pet to level 21"
        );
    }

    // 7. Pet::Update corpse lifecycle: Warlock Summon corpse is removed immediately (`Pet.cpp:632-635`).
    {
        let mut guard = canonical.lock().unwrap();
        let imp = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(imp_guid)
            .unwrap();
        imp.creature_mut()
            .set_death_state_runtime(DeathState::Corpse, 1_700_000_000);
    }
    let _ = tick_live_pets_on_maps_at_ms_like_cpp(
        &world_cats,
        &canonical,
        &player_reg,
        &|_| None,
        500,
        1_700_000_001_000,
        &mut dirty,
    );
    {
        let guard = canonical.lock().unwrap();
        assert!(
            guard
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_pet(imp_guid)
                .is_none(),
            "non-Hunter corpse pet must be removed immediately by Pet::Update"
        );
    }
}
