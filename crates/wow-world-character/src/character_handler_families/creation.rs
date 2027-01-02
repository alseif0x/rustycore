// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character handler family: character creation (`HandleCharCreateOpcode`).

use std::sync::Arc;

use num_traits::FromPrimitive;
use tracing::{info, warn};
use wow_constants::item::InventoryType;
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::PlayerStatSystemProjectionLikeCpp;
use wow_entities::{
    EQUIPMENT_SLOT_RANGED, INVENTORY_DEFAULT_SIZE, INVENTORY_SLOT_BAG_END,
    INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_START,
};
use wow_packet::packets::character::{CreateChar, CreateCharacter, response_codes};
use wow_persistence::CharacterAdministrationPersistencePortLikeCpp;
use wow_world_core::session::state::hub_support::RepresentedPlayerGearStatsLikeCpp;

use crate::character_creation::{
    CLASS_DEATH_KNIGHT_LIKE_CPP, HEARTHSTONE_ITEM_ID_LIKE_CPP, default_character_power1_like_cpp,
    default_health_mana, is_valid_race_class_combination_like_cpp, max_health_u32_like_cpp,
    start_level_for_class_like_cpp, start_position_for_race_class_like_cpp,
    start_zone_for_race_class_like_cpp,
};

use crate::character_handlers::{
    CharacterHandlerCxLikeCpp, CreateCharacterStepLikeCpp, MAX_CHARACTERS_PER_ACCOUNT,
    initial_character_rest_state_like_cpp,
};

impl CharacterHandlerCxLikeCpp<'_> {
    /// Handle CMSG_CREATE_CHARACTER — create a new character.
    ///
    /// C++ `HandleCharCreateOpcode` resolves the character-administration port,
    /// gates the requested name and the account character count, mints the new
    /// GUID, projects the level-1 health/mana and rest state, persists the
    /// character, refreshes the login-DB `realmcharacters` count and answers.
    /// The port, the GUID generator and the refresh belong to the World
    /// session's shell state, so the thunk lends them and runs the refresh
    /// where [`CreateCharacterStepLikeCpp`] names it.
    pub async fn handle_create_character_with_generator_like_cpp(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        generator: &ObjectGuidGenerator,
        item_generator: &ObjectGuidGenerator,
        pkt: CreateCharacter,
    ) -> CreateCharacterStepLikeCpp {
        let port = match port {
            Some(port) => port,
            None => {
                self.hub.core.send_packet(&CreateChar {
                    code: response_codes::CHAR_CREATE_ERROR,
                    guid: ObjectGuid::EMPTY,
                });
                return CreateCharacterStepLikeCpp::Complete;
            }
        };

        // Validate (race, class) against `playercreateinfo`-backed catalogs / WotLK allowlist
        // (C++ `HandleCharCreateOpcode` `CharacterHandler.cpp:580-650`, `Player::Create` `Player.cpp:395-401`).
        let race_class_valid = {
            let catalogs = &self.hub.shared().catalogs;
            let race_ok = catalogs
                .chr
                .races_store
                .as_ref()
                .is_none_or(|races| races.get(u32::from(pkt.race)).is_some());
            let class_ok = catalogs
                .chr
                .classes_store
                .as_ref()
                .is_none_or(|classes| classes.get(u32::from(pkt.class)).is_some());
            let pair_ok = match catalogs.player_stats.as_ref() {
                Some(stats) if !stats.is_empty() => stats.get(pkt.race, pkt.class, 1).is_some(),
                _ => is_valid_race_class_combination_like_cpp(pkt.race, pkt.class),
            };
            race_ok && class_ok && pair_ok
        };
        if !race_class_valid {
            warn!(
                account = self.hub.shared().core.account_id,
                race = pkt.race,
                class = pkt.class,
                "CreateCharacter rejected: illegal (race, class) combination"
            );
            self.hub.core.send_packet(&CreateChar {
                code: response_codes::CHAR_CREATE_ERROR,
                guid: ObjectGuid::EMPTY,
            });
            return CreateCharacterStepLikeCpp::Complete;
        }

        // Validate name length
        if pkt.name.len() < 2 || pkt.name.len() > 12 {
            self.hub.core.send_packet(&CreateChar {
                code: response_codes::CHAR_CREATE_ERROR,
                guid: ObjectGuid::EMPTY,
            });
            return CreateCharacterStepLikeCpp::Complete;
        }

        // Validate name characters (alphanumeric only)
        if !pkt.name.chars().all(|c| c.is_ascii_alphabetic()) {
            self.hub.core.send_packet(&CreateChar {
                code: response_codes::CHAR_CREATE_ERROR,
                guid: ObjectGuid::EMPTY,
            });
            return CreateCharacterStepLikeCpp::Complete;
        }

        if matches!(
            port.find_character_name_like_cpp(&pkt.name).await,
            wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::Loaded(())
        ) {
            self.hub.core.send_packet(&CreateChar {
                code: response_codes::CHAR_CREATE_NAME_IN_USE,
                guid: ObjectGuid::EMPTY,
            });
            return CreateCharacterStepLikeCpp::Complete;
        }

        if matches!(
            port.load_account_character_count_like_cpp(self.hub.shared().core.account_id)
                .await,
            wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::Loaded(count)
                if count >= u64::from(MAX_CHARACTERS_PER_ACCOUNT)
        ) {
            self.hub.core.send_packet(&CreateChar {
                code: response_codes::CHAR_CREATE_ACCOUNT_LIMIT,
                guid: ObjectGuid::EMPTY,
            });
            return CreateCharacterStepLikeCpp::Complete;
        }

        // Generate new GUID
        let new_guid_counter = generator.generate();

        // C++ `Player::Create` (`Player.cpp:421-482`, `GetStartLevel` `Player.cpp:22993-23027`):
        // Death Knights (`class == 6`) start at level 55 in Acherus (Map 609, Zone 4298).
        let start_level = start_level_for_class_like_cpp(pkt.class);
        let (map_id, x, y, z, o) = start_position_for_race_class_like_cpp(pkt.race, pkt.class);
        let start_zone_id = start_zone_for_race_class_like_cpp(pkt.race, pkt.class);
        let sex = if pkt.sex < 0 { 0u8 } else { pkt.sex as u8 };

        // C++ `Player::Create` calls `InitStatsForLevel`, then
        // `UpdateMaxHealth`/`SetFullHealth` and `SetFullPower(POWER_MANA)`.
        // At this point create mana is the GtBaseMP value; the intellect
        // bonus is applied later by `UpdateAllStats`.
        let empty_gear = RepresentedPlayerGearStatsLikeCpp::default();
        let (health, mana) = self
            .player_stat_system_projection_like_cpp(pkt.race, pkt.class, start_level, &empty_gear)
            .map(|projection| {
                (
                    max_health_u32_like_cpp(projection.max_health),
                    projection.base_mana.max(0) as u32,
                )
            })
            .unwrap_or_else(|| default_health_mana(pkt.class));
        let power1 = default_character_power1_like_cpp(pkt.class, mana);

        let create_time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        // C++ `Player::Create` equips the new-character loadout
        // (`ObjectMgr::LoadPlayerCreateInfo`: CharacterLoadout Purpose == 9),
        // persists the equipped `item_instance` + `character_inventory` rows,
        // and writes `characters.equipmentCache` for the character select screen.
        let (equipment_cache, starting_items) = self
            .hub
            .catalogs
            .character_creation
            .as_ref()
            .map(|creation| {
                let cache = build_starting_equipment_cache_like_cpp(creation, pkt.race, pkt.class);
                let items =
                    build_starting_items_like_cpp(creation, pkt.race, pkt.class, item_generator);
                (cache, items)
            })
            .unwrap_or_default();

        let request = wow_persistence::CharacterCreatePersistenceRequestLikeCpp {
            guid: new_guid_counter as u64,
            account_id: self.hub.shared().core.account_id,
            name: pkt.name.clone(),
            race: pkt.race,
            class: pkt.class,
            sex,
            rest_state: initial_character_rest_state_like_cpp(
                self.hub.shared().core.is_a_recruiter_like_cpp(),
                self.hub.shared().core.recruiter_id_like_cpp(),
            ),
            map_id,
            zone: start_zone_id.max(0) as u32,
            position: [x, y, z, o],
            create_time,
            health,
            power1,
            last_login_build: self.hub.shared().core.build,
            customizations: pkt
                .customizations
                .iter()
                .map(
                    |choice| wow_persistence::CharacterCustomizationPersistenceLikeCpp {
                        option_id: choice.option_id,
                        choice_id: choice.choice_id,
                    },
                )
                .collect(),
            equipment_cache,
            starting_items,
        };

        match port.create_character_like_cpp(request).await {
            wow_persistence::CharacterAdministrationMutationOutcomeLikeCpp::Applied => {
                let guid =
                    ObjectGuid::create_player(self.hub.shared().core.realm_id(), new_guid_counter);
                info!(
                    "Character '{}' created (guid={}, {} customizations) for account {}",
                    pkt.name,
                    new_guid_counter,
                    pkt.customizations.len(),
                    self.hub.shared().core.account_id
                );

                // Update realmcharacters count in login DB
                CreateCharacterStepLikeCpp::RefreshRealmCharacters { guid }
            }
            wow_persistence::CharacterAdministrationMutationOutcomeLikeCpp::Failed { reason } => {
                warn!("Failed to create character: {reason}");
                self.hub.core.send_packet(&CreateChar {
                    code: response_codes::CHAR_CREATE_ERROR,
                    guid: ObjectGuid::EMPTY,
                });
                CreateCharacterStepLikeCpp::Complete
            }
        }
    }

    /// C++ `HandleCharCreateOpcode` tail: the host refreshed the login-DB
    /// `realmcharacters` count, so the success result may be published.
    pub fn publish_create_character_success_like_cpp(&mut self, guid: ObjectGuid) {
        self.hub.core.send_packet(&CreateChar {
            code: response_codes::CHAR_CREATE_SUCCESS,
            guid,
        });
    }

    /// C++ `Player::Create` -> `InitStatsForLevel`/`UpdateMaxHealth`: the World
    /// session assembles the stat-system access from its catalogs, config and
    /// stat fixtures, which the handler context reaches through its hub.
    fn player_stat_system_projection_like_cpp(
        &mut self,
        race: u8,
        class: u8,
        level: u8,
        gear: &RepresentedPlayerGearStatsLikeCpp,
    ) -> Option<PlayerStatSystemProjectionLikeCpp> {
        wow_world_inventory::stats_application_cx_from_hub_like_cpp(
            self.hub.reborrow_like_cpp(),
            self.inventory,
        )
        .player_stat_system_projection_like_cpp(race, class, level, gear)
    }
}

/// Equipment-slot projection for the character-select cache, based on
/// `InventoryType` (`ItemTemplate.h:360-386`) and `Player::FindEquipSlot`
/// (`Player.cpp:8830-8920`).
fn equip_slot_for_inventory_type_like_cpp(inventory_type: i8, taken: &[bool; 34]) -> Option<u8> {
    let first_free = |candidates: &[u8]| candidates.iter().copied().find(|s| !taken[*s as usize]);
    let fixed = |slot: u8| (!taken[slot as usize]).then_some(slot);
    let inventory_type = InventoryType::from_i8(inventory_type)?;
    match inventory_type {
        InventoryType::Head => fixed(0),
        InventoryType::Neck => fixed(1),
        InventoryType::Shoulders => fixed(2),
        InventoryType::Body => fixed(3),
        InventoryType::Chest | InventoryType::Robe => fixed(4),
        InventoryType::Waist => fixed(5),
        InventoryType::Legs => fixed(6),
        InventoryType::Feet => fixed(7),
        InventoryType::Wrists => fixed(8),
        InventoryType::Hands => fixed(9),
        InventoryType::Finger => first_free(&[10, 11]),
        InventoryType::Trinket => first_free(&[12, 13]),
        // This visual projection does not model CanEquipItem. Preserve the
        // bounded one-hand cache behavior, but never allocate two-hand weapons
        // to the off-hand slot.
        InventoryType::Weapon => first_free(&[15, 16]),
        InventoryType::Weapon2Hand | InventoryType::WeaponMainhand => fixed(15),
        InventoryType::Shield | InventoryType::WeaponOffhand | InventoryType::Holdable => fixed(16),
        InventoryType::Ranged | InventoryType::RangedRight | InventoryType::Thrown => fixed(15),
        InventoryType::Cloak => fixed(14),
        InventoryType::Tabard => fixed(18),
        _ => None,
    }
}

/// Build the 34-slot `equipmentCache` string for the select screen from the
/// new-character CharacterLoadout chain; slots left empty write zeros.
fn build_starting_equipment_cache_like_cpp(
    creation: &wow_world_core::session::CharacterCreationCatalogsLikeCpp,
    race: u8,
    class: u8,
) -> String {
    let mut taken = [false; 34];
    // (inv_type, display_id, subclass) per equipment slot
    let mut visual = [(0u32, 0u32, 0u32); 34];

    for loadout in creation.loadouts.new_character_loadouts_for(race, class) {
        for item_id in creation.loadout_items.items_for_loadout(loadout.id) {
            // C++ ObjectMgr.cpp:3249-3264 requires Item.db2 when building ItemTemplate.
            let item = match creation.items.get(item_id) {
                Some(item) => item,
                None => continue,
            };
            let sparse = creation.item_stats.sparse_template(item_id);
            let inventory_type = sparse.map(|s| s.inventory_type).unwrap_or(0);
            let slot = match equip_slot_for_inventory_type_like_cpp(inventory_type, &taken) {
                Some(slot) => slot,
                None => continue,
            };
            let display_id = creation
                .modified_appearances
                .get_default_for_item(item_id)
                .and_then(|appearance| {
                    creation
                        .appearances
                        .item_display_info_id(appearance.item_appearance_id as u32)
                })
                .unwrap_or(0);
            taken[slot as usize] = true;
            visual[slot as usize] = (
                u32::from(inventory_type.unsigned_abs()),
                display_id,
                // ItemTemplate.h:759 sources Subclass from Item.db2; CharacterPackets.cpp:175-197
                // parses the fourth cache field (index 3) and serializes it as u8.
                u32::from(item.subclass_id),
            );
        }
    }

    let mut cache = String::new();
    for slot in 0..34 {
        if slot > 0 {
            cache.push(' ');
        }
        let (inv_type, display_id, subclass) = visual[slot];
        // invType displayId enchant subclass secondaryModifiedAppearance
        cache.push_str(&format!("{inv_type} {display_id} 0 {subclass} 0"));
    }
    cache
}

/// Resolve the concrete starting item rows from `CharacterLoadout`
/// (`Purpose == 9`) so `Player::Create` (`Player.cpp:520-595`,
/// `ObjectMgr.cpp:3856-3911`) persists equipment (`0..19`), equipped bags &
/// quivers (`30..34`), and backpack items (`35..51`: Hearthstone, food/water,
/// ammo/arrows) into `item_instance` and `character_inventory`.
pub(crate) fn build_starting_items_like_cpp(
    creation: &wow_world_core::session::CharacterCreationCatalogsLikeCpp,
    race: u8,
    class: u8,
    item_generator: &ObjectGuidGenerator,
) -> Vec<wow_persistence::CharacterStartingItemPersistenceLikeCpp> {
    let mut taken = [false; 34];
    let mut next_backpack_slot = INVENTORY_SLOT_ITEM_START;
    let backpack_end = INVENTORY_SLOT_ITEM_START.saturating_add(INVENTORY_DEFAULT_SIZE);
    let mut items = Vec::new();
    let mut has_hearthstone = false;

    for loadout in creation.loadouts.new_character_loadouts_for(race, class) {
        for item_id in creation.loadout_items.items_for_loadout(loadout.id) {
            let Some(basic) = creation.items.get(item_id) else {
                continue;
            };
            let sparse = creation.item_stats.sparse_template(item_id);
            let inventory_type = sparse
                .map(|s| s.inventory_type)
                .unwrap_or(basic.inventory_type);
            let slot = starting_item_slot_like_cpp(
                inventory_type,
                &mut taken,
                &mut next_backpack_slot,
                backpack_end,
            );
            let Some(slot) = slot else {
                continue;
            };
            let count = starting_item_stack_count_like_cpp(basic, sparse, class);
            let durability = creation
                .item_stats
                .random_property_template(item_id)
                .map(|random| {
                    wow_data::item::fill_max_durability_like_cpp(
                        u32::from(basic.class_id),
                        u32::from(basic.subclass_id),
                        u32::from(inventory_type as u8),
                        u32::from(random.quality as u8),
                        u32::from(random.item_level),
                    )
                })
                .unwrap_or_else(|| sparse.map_or(0, |s| s.max_durability));
            if item_id == HEARTHSTONE_ITEM_ID_LIKE_CPP {
                has_hearthstone = true;
            }
            items.push(wow_persistence::CharacterStartingItemPersistenceLikeCpp {
                guid: item_generator.generate() as u64,
                item_entry: item_id,
                slot,
                count,
                durability,
            });
        }
    }

    // Ensure every newly created character receives a Hearthstone (`6948`) when
    // the item catalog defines it and the loadout omitted it.
    if !has_hearthstone
        && creation.items.get(HEARTHSTONE_ITEM_ID_LIKE_CPP).is_some()
        && next_backpack_slot < backpack_end
    {
        items.push(wow_persistence::CharacterStartingItemPersistenceLikeCpp {
            guid: item_generator.generate() as u64,
            item_entry: HEARTHSTONE_ITEM_ID_LIKE_CPP,
            slot: next_backpack_slot,
            count: 1,
            durability: 0,
        });
    }

    items
}

fn starting_item_slot_like_cpp(
    inventory_type: i8,
    taken: &mut [bool; 34],
    next_backpack_slot: &mut u8,
    backpack_end: u8,
) -> Option<u8> {
    let inv = InventoryType::from_i8(inventory_type);
    // 1. Bags and Quivers equip into carried bag slots (`30..34`).
    if matches!(inv, Some(InventoryType::Bag | InventoryType::Quiver)) {
        if let Some(bag_slot) =
            (INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).find(|&s| !taken[s as usize])
        {
            taken[bag_slot as usize] = true;
            return Some(bag_slot);
        }
    } else if matches!(inv, Some(InventoryType::Relic)) && !taken[EQUIPMENT_SLOT_RANGED as usize] {
        taken[EQUIPMENT_SLOT_RANGED as usize] = true;
        return Some(EQUIPMENT_SLOT_RANGED);
    } else if let Some(equip_slot) = equip_slot_for_inventory_type_like_cpp(inventory_type, taken) {
        taken[equip_slot as usize] = true;
        return Some(equip_slot);
    } else if matches!(
        inv,
        Some(InventoryType::Ranged | InventoryType::RangedRight | InventoryType::Thrown)
    ) && !taken[EQUIPMENT_SLOT_RANGED as usize]
    {
        // Hunters start with both a melee weapon (mainhand 15) and a bow/gun (ranged 17).
        taken[EQUIPMENT_SLOT_RANGED as usize] = true;
        return Some(EQUIPMENT_SLOT_RANGED);
    }

    // 2. NonEquip (Hearthstone, food/water), Ammo (arrows/bullets), and overflow
    // items store in the backpack (`INVENTORY_SLOT_ITEM_START..backpack_end`),
    // matching C++ `Player::StoreNewItemInBestSlots` (`Player.cpp:581-589`).
    if *next_backpack_slot < backpack_end {
        let slot = *next_backpack_slot;
        *next_backpack_slot += 1;
        return Some(slot);
    }
    None
}

/// C++ `ObjectMgr::LoadPlayerInfo` starting stack count (`ObjectMgr.cpp:3884-3905`).
fn starting_item_stack_count_like_cpp(
    basic: &wow_data::item::ItemRecord,
    sparse: Option<&wow_data::item::stats::ItemSparseTemplateEntry>,
    class: u8,
) -> u32 {
    const ITEM_CLASS_CONSUMABLE: u8 = 0;
    const ITEM_SUBCLASS_FOOD_DRINK: u8 = 5;
    let max_stack = sparse.map(|s| s.stackable.max(1) as u32).unwrap_or(1);
    let mut count = sparse.map(|s| s.vendor_stack_count).unwrap_or(1).max(1);
    if basic.class_id == ITEM_CLASS_CONSUMABLE && basic.subclass_id == ITEM_SUBCLASS_FOOD_DRINK {
        let default_food_drink = if class == CLASS_DEATH_KNIGHT_LIKE_CPP {
            10
        } else {
            4
        };
        count = count.max(default_food_drink);
    }
    count.min(max_stack)
}

#[cfg(test)]
mod tests {
    use super::equip_slot_for_inventory_type_like_cpp;

    use std::sync::Arc;

    use wow_data::character_progression::{
        CharacterLoadoutEntry, CharacterLoadoutItemEntry, CharacterLoadoutItemStore,
        CharacterLoadoutStore,
    };
    use wow_data::item::appearance::{ItemAppearanceEntry, ItemAppearanceStore};
    use wow_data::item::modified_appearance::{
        ItemModifiedAppearanceEntry, ItemModifiedAppearanceStore,
    };
    use wow_data::item::stats::{ItemSparseTemplateEntry, ItemStatsStore};
    use wow_data::item::{ItemRecord, ItemStore};
    use wow_world_core::session::CharacterCreationCatalogsLikeCpp;

    fn starting_gear_catalog(
        rows: &[(u32, u8, i8, u32)],
        item_record_ids: &[u32],
    ) -> CharacterCreationCatalogsLikeCpp {
        let items = ItemStore::from_records(rows.iter().filter_map(
            |&(item_id, subclass_id, inventory_type, _)| {
                item_record_ids.contains(&item_id).then_some(ItemRecord {
                    id: item_id,
                    class_id: 2,
                    subclass_id,
                    material: 0,
                    inventory_type,
                    sheathe_type: 0,
                    random_select: 0,
                    random_suffix_group_id: 0,
                    scaling_stat_distribution_id: 0,
                    scaling_stat_value: 0,
                })
            },
        ));
        let item_stats = ItemStatsStore::from_sparse_templates(rows.iter().map(
            |&(item_id, _, inventory_type, _)| {
                (
                    item_id,
                    ItemSparseTemplateEntry {
                        flags: [0; 4],
                        bag_family: 0,
                        start_quest_id: 0,
                        stackable: 1,
                        max_count: 0,
                        lock_id: 0,
                        required_reputation_rank: 0,
                        sell_price: 0,
                        buy_price: 0,
                        vendor_stack_count: 0,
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
                        inventory_type,
                    },
                )
            },
        ));
        let modified_appearances =
            ItemModifiedAppearanceStore::from_entries(rows.iter().enumerate().map(
                |(index, &(item_id, _, _, _))| ItemModifiedAppearanceEntry {
                    id: index as u32 + 1,
                    item_id: item_id as i32,
                    item_appearance_modifier_id: 0,
                    item_appearance_id: index as i32 + 100,
                    order_index: 0,
                    transmog_source_type_enum: 0,
                },
            ));
        let appearances = ItemAppearanceStore::from_entries(rows.iter().enumerate().map(
            |(index, &(_, _, _, display_id))| ItemAppearanceEntry {
                id: index as u32 + 100,
                display_type: 0,
                item_display_info_id: display_id as i32,
                default_icon_file_data_id: 0,
                ui_order: 0,
            },
        ));

        CharacterCreationCatalogsLikeCpp {
            loadouts: Arc::new(CharacterLoadoutStore::from_entries([
                CharacterLoadoutEntry {
                    id: 1,
                    race_mask: 1,
                    chr_class_id: 1,
                    purpose: 9,
                    item_context: 0,
                },
            ])),
            loadout_items: Arc::new(CharacterLoadoutItemStore::from_entries(
                rows.iter().enumerate().map(|(index, &(item_id, _, _, _))| {
                    CharacterLoadoutItemEntry {
                        id: index as u32 + 1,
                        character_loadout_id: 1,
                        item_id,
                    }
                }),
            )),
            items: Arc::new(items),
            item_stats: Arc::new(item_stats),
            modified_appearances: Arc::new(modified_appearances),
            appearances: Arc::new(appearances),
        }
    }

    fn assert_only_mainhand_visual(
        cache: &str,
        expected_inv_type: u8,
        expected_display: u32,
        expected_subclass: u8,
    ) {
        let equipment = crate::character_handlers::parse_equipment_cache(cache);
        for (slot, visual) in equipment.iter().enumerate() {
            if slot == 15 {
                assert_eq!(visual.inv_type, expected_inv_type);
                assert_eq!(visual.display_id, expected_display);
                assert_eq!(visual.display_enchant_id, 0);
                assert_eq!(visual.subclass, expected_subclass);
                assert_eq!(visual.secondary_item_modified_appearance_id, 0);
            } else {
                assert_eq!(visual.inv_type, 0, "unexpected item in slot {slot}");
                assert_eq!(visual.display_id, 0, "unexpected item in slot {slot}");
                assert_eq!(
                    visual.display_enchant_id, 0,
                    "unexpected item in slot {slot}"
                );
                assert_eq!(visual.subclass, 0, "unexpected item in slot {slot}");
                assert_eq!(visual.secondary_item_modified_appearance_id, 0);
            }
        }
    }

    #[test]
    fn starting_equipment_cache_uses_item_entry_subclass_for_weapon_visuals() {
        for (item_id, subclass, inventory_type, display_id) in [
            (101, 0, 21, 12001),
            (102, 7, 21, 12002),
            (103, 10, 17, 12003),
        ] {
            let catalogs = starting_gear_catalog(
                &[(item_id, subclass, inventory_type, display_id)],
                &[item_id],
            );
            let cache = super::build_starting_equipment_cache_like_cpp(&catalogs, 1, 1);

            assert_only_mainhand_visual(&cache, inventory_type as u8, display_id, subclass);
        }
    }

    #[test]
    fn missing_item_entry_does_not_claim_the_slot_before_valid_starting_gear() {
        let catalogs = starting_gear_catalog(&[(200, 0, 21, 13000), (201, 7, 21, 13001)], &[201]);
        let cache = super::build_starting_equipment_cache_like_cpp(&catalogs, 1, 1);

        assert_only_mainhand_visual(&cache, 21, 13001, 7);
    }

    #[test]
    fn inventory_types_map_to_cpp_create_slots() {
        let empty = [false; 34];

        for (inventory_type, slot) in [
            (20, 4),  // robe -> chest
            (19, 18), // tabard
            (21, 15), // weapon main-hand
            (22, 16), // weapon off-hand
            (14, 16), // shield
            (23, 16), // holdable
            (15, 15), // ranged -> main-hand
            (26, 15), // ranged right -> main-hand
            (25, 15), // thrown -> main-hand
        ] {
            assert_eq!(
                equip_slot_for_inventory_type_like_cpp(inventory_type, &empty),
                Some(slot),
                "inventory type {inventory_type}"
            );
        }
    }

    #[test]
    fn fixed_slots_reject_occupied_items_and_unknown_types_are_skipped() {
        let mut taken = [false; 34];
        taken[4] = true;
        taken[15] = true;
        taken[16] = true;

        assert_eq!(equip_slot_for_inventory_type_like_cpp(20, &taken), None);
        assert_eq!(equip_slot_for_inventory_type_like_cpp(22, &taken), None);
        assert_eq!(equip_slot_for_inventory_type_like_cpp(15, &taken), None);
        assert_eq!(equip_slot_for_inventory_type_like_cpp(35, &taken), None);
        assert_eq!(equip_slot_for_inventory_type_like_cpp(-1, &taken), None);
    }

    #[test]
    fn weapon_fallback_keeps_one_hand_behavior_without_spilling_two_hand() {
        let mut taken = [false; 34];
        taken[15] = true;

        assert_eq!(equip_slot_for_inventory_type_like_cpp(13, &taken), Some(16));
        assert_eq!(equip_slot_for_inventory_type_like_cpp(17, &taken), None);
    }

    #[test]
    fn rings_and_trinkets_keep_first_free_slot_behavior() {
        let mut taken = [false; 34];
        taken[10] = true;
        taken[12] = true;

        assert_eq!(equip_slot_for_inventory_type_like_cpp(11, &taken), Some(11));
        assert_eq!(equip_slot_for_inventory_type_like_cpp(12, &taken), Some(13));
    }

    #[test]
    fn starting_items_persist_equip_slots_and_cpp_fill_max_durability() {
        use wow_core::ObjectGuidGenerator;
        use wow_core::guid::HighGuid;
        use wow_data::item::stats::ItemRandomPropertyTemplateEntry;

        // Starter Mage boots (item 55): Armor class=4, Cloth subclass=1, Feet inv_type=8,
        // quality=1, ilvl=1, raw sparse max_durability=0 -> C++ FillMaxDurability = 25.
        let items = ItemStore::from_records([ItemRecord {
            id: 55,
            class_id: 4,
            subclass_id: 1,
            material: 7,
            inventory_type: 8,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        }]);
        let item_stats = ItemStatsStore::from_sparse_and_random_property_templates(
            [(
                55,
                ItemSparseTemplateEntry {
                    flags: [0; 4],
                    bag_family: 0,
                    start_quest_id: 0,
                    stackable: 1,
                    max_count: 0,
                    lock_id: 0,
                    required_reputation_rank: 0,
                    sell_price: 0,
                    buy_price: 0,
                    vendor_stack_count: 0,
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
                    inventory_type: 8,
                },
            )],
            [(
                55,
                ItemRandomPropertyTemplateEntry {
                    item_level: 1,
                    quality: 1,
                    inventory_type: 8,
                },
            )],
        );
        let catalogs = CharacterCreationCatalogsLikeCpp {
            loadouts: Arc::new(CharacterLoadoutStore::from_entries([
                CharacterLoadoutEntry {
                    id: 10,
                    race_mask: 1i64 << 0,
                    chr_class_id: 8,
                    purpose: 9,
                    item_context: 0,
                },
            ])),
            loadout_items: Arc::new(CharacterLoadoutItemStore::from_entries([
                CharacterLoadoutItemEntry {
                    id: 1,
                    character_loadout_id: 10,
                    item_id: 55,
                },
            ])),
            items: Arc::new(items),
            item_stats: Arc::new(item_stats),
            modified_appearances: Arc::new(ItemModifiedAppearanceStore::from_entries([])),
            appearances: Arc::new(ItemAppearanceStore::from_entries([])),
        };
        let item_generator = ObjectGuidGenerator::new(HighGuid::Item, 2_000_000);
        let starting = super::build_starting_items_like_cpp(&catalogs, 1, 8, &item_generator);

        assert_eq!(starting.len(), 1);
        assert_eq!(starting[0].item_entry, 55);
        assert_eq!(starting[0].slot, 7);
        assert_eq!(starting[0].count, 1);
        assert_eq!(starting[0].durability, 25);
    }
}
