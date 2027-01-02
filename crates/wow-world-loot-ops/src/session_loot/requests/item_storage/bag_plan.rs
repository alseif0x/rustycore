// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Equipped-bag (`INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END` = `30..34`)
//! destination resolution, planning, and `ItemPushResult` publication for direct
//! loot storage (`Player::CanStoreNewItem` / `Player::StoreNewItem`).

use wow_core::ObjectGuid;
use wow_entities::{
    INVENTORY_DEFAULT_SIZE, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END, INVENTORY_SLOT_BAG_START,
    INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START, ItemPosCount, item_can_go_into_bag,
    make_item_pos,
};
use wow_loot::LootEntry;
use wow_packet::packets::item::{
    ItemInstance, ItemModList, ItemPushResult, ItemPushResultDisplayType,
};

use super::*;

#[derive(Debug, Clone)]
pub(super) struct PlannedBagExistingStackLikeCpp {
    pub bag: u8,
    pub slot: u8,
    pub item_guid: ObjectGuid,
    pub db_guid: u64,
    pub new_count: u32,
    pub added_count: u32,
    pub dynamic_flags: u32,
    pub flags_changed: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedBagNewStackLikeCpp {
    pub bag: u8,
    pub bag_db_guid: u64,
    pub contained_in: ObjectGuid,
    pub slot: u8,
    pub entry_id: u32,
    pub count: u32,
    pub max_durability: u32,
    pub dynamic_flags: u32,
    pub random_properties_id: i32,
    pub random_properties_seed: i32,
    pub item_context: u8,
}

/// Validate a loot destination `(bag, slot)` against `INVENTORY_SLOT_BAG_0` or
/// equipped bags (`30..34`), checking container slot bounds and
/// `wow_entities::item_can_go_into_bag`. Returns `(bag_db_guid, contained_in)`.
pub(super) fn resolve_loot_bag_destination_like_cpp<H: LootSessionHostLikeCpp>(
    host: &H,
    player_guid: ObjectGuid,
    item_id: u32,
    bag: u8,
    slot: u8,
) -> Option<(u64, ObjectGuid)> {
    if bag == INVENTORY_SLOT_BAG_0 {
        return Some((0, player_guid));
    }
    if !(INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&bag) {
        return None;
    }
    let bag_item = host.resolved_inventory_item_like_cpp(bag)?;
    let bag_template = host.item_storage_template(bag_item.entry_id)?;
    if slot >= bag_template.container_slots {
        return None;
    }
    if let Some(item_template) = host.item_storage_template(item_id)
        && !item_can_go_into_bag(&item_template, &bag_template)
    {
        return None;
    }
    Some((bag_item.db_guid, bag_item.guid))
}

/// Publish `SMSG_ITEM_PUSH_RESULT` for either the backpack (`INVENTORY_SLOT_BAG_0`)
/// or an equipped bag slot (`30..34`).
#[allow(clippy::too_many_arguments)]
pub(super) fn send_loot_item_push_result_in_bag_like_cpp<H: LootSessionHostLikeCpp>(
    host: &H,
    player_guid: ObjectGuid,
    item_guid: ObjectGuid,
    loot_entry: &LootEntry,
    random_properties_id: i32,
    random_properties_seed: i32,
    bag: u8,
    slot: u8,
    quantity: u32,
    quantity_in_inventory: u32,
    created: bool,
    dungeon_encounter_id: u32,
) {
    if bag == INVENTORY_SLOT_BAG_0 {
        send_loot_item_push_result(
            host,
            player_guid,
            item_guid,
            loot_entry,
            random_properties_id,
            random_properties_seed,
            slot,
            quantity,
            quantity_in_inventory,
            created,
            dungeon_encounter_id,
        );
        return;
    }
    let is_encounter_loot = dungeon_encounter_id != 0;
    host.core().send_packet_realm(&ItemPushResult {
        player_guid,
        slot: bag,
        slot_in_bag: i32::from(slot),
        item: ItemInstance {
            item_id: loot_entry.item_id as i32,
            random_properties_seed,
            random_properties_id,
            item_bonus: None,
            modifications: ItemModList { values: Vec::new() },
        },
        quest_log_item_id: 0,
        quantity: quantity as i32,
        quantity_in_inventory: quantity_in_inventory as i32,
        dungeon_encounter_id: dungeon_encounter_id as i32,
        battle_pet_species_id: 0,
        battle_pet_breed_id: 0,
        battle_pet_breed_quality: 0,
        battle_pet_level: 0,
        item_guid,
        pushed: false,
        display_text: if is_encounter_loot {
            ItemPushResultDisplayType::EncounterLoot
        } else {
            ItemPushResultDisplayType::Normal
        },
        created,
        is_bonus_roll: false,
        is_encounter_loot,
    });
}

/// Re-plan a looted item across backpack (`INVENTORY_SLOT_BAG_0`) and equipped
/// bags (`30..34`) when an initial stack destination had incompatible random
/// properties or item context (`Player::CanStoreNewItem`, `Player.cpp:10985+`).
pub(super) fn plan_direct_loot_item_preserving_cpp_store_metadata<H: LootSessionHostLikeCpp>(
    host: &H,
    loot_entry: &LootEntry,
    random_properties: LootStoreRandomProperties,
) -> Option<Vec<ItemPosCount>> {
    let item_template = host
        .hub_ref()
        .catalogs
        .item_storage_template(loot_entry.item_id);
    let max_stack = item_template
        .as_ref()
        .map(|template| template.max_stack_size)
        .unwrap_or(1)
        .max(1);
    let mut remaining = loot_entry.quantity;
    let mut dest = Vec::new();
    let (inventory, hub) = host.split_inventory_ref();

    // 1. Existing compatible partial stacks in backpack (`INVENTORY_SLOT_BAG_0`).
    let mut existing_slots: Vec<u8> = inventory
        .resolved_inventory_items_like_cpp(hub)?
        .keys()
        .copied()
        .collect();
    existing_slots.sort_unstable();
    for slot in existing_slots {
        if remaining == 0 {
            break;
        }
        let Some(existing) = inventory.resolved_inventory_item_like_cpp(hub, slot) else {
            continue;
        };
        let Some(existing_object) =
            inventory.resolved_inventory_item_object_like_cpp(hub, existing.guid)
        else {
            continue;
        };
        if existing.entry_id != loot_entry.item_id
            || !loot_store_data_can_stack_with_item(loot_entry, random_properties, &existing_object)
            || existing_object.count() >= max_stack
        {
            continue;
        }
        let can_add = max_stack
            .saturating_sub(existing_object.count())
            .min(remaining);
        if can_add > 0 {
            dest.push(ItemPosCount::new(
                make_item_pos(INVENTORY_SLOT_BAG_0, slot),
                can_add,
            ));
            remaining = remaining.saturating_sub(can_add);
        }
    }

    // 2. Existing compatible partial stacks in equipped bags (`30..34`).
    for bag in INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END {
        if remaining == 0 {
            break;
        }
        let Some(bag_item) = inventory.resolved_inventory_item_like_cpp(hub, bag) else {
            continue;
        };
        let Some(bag_template) = hub.catalogs.item_storage_template(bag_item.entry_id) else {
            continue;
        };
        if let Some(proto) = item_template.as_ref()
            && !item_can_go_into_bag(proto, &bag_template)
        {
            continue;
        }
        for slot in 0..bag_template.container_slots {
            if remaining == 0 {
                break;
            }
            let Some(existing) = inventory.get_inventory_item_by_pos(hub, bag, slot) else {
                continue;
            };
            let Some(existing_object) =
                inventory.resolved_inventory_item_object_like_cpp(hub, existing.guid)
            else {
                continue;
            };
            if existing.entry_id != loot_entry.item_id
                || !loot_store_data_can_stack_with_item(
                    loot_entry,
                    random_properties,
                    &existing_object,
                )
                || existing_object.count() >= max_stack
            {
                continue;
            }
            let can_add = max_stack
                .saturating_sub(existing_object.count())
                .min(remaining);
            if can_add > 0 {
                dest.push(ItemPosCount::new(make_item_pos(bag, slot), can_add));
                remaining = remaining.saturating_sub(can_add);
            }
        }
    }

    // 3. Empty backpack slots (`INVENTORY_SLOT_BAG_0`).
    let backpack_end = INVENTORY_SLOT_ITEM_START
        .saturating_add(INVENTORY_DEFAULT_SIZE)
        .min(INVENTORY_SLOT_ITEM_END);
    for slot in INVENTORY_SLOT_ITEM_START..backpack_end {
        if remaining == 0 {
            break;
        }
        if inventory
            .resolved_inventory_items_like_cpp(hub)
            .is_none_or(|items| items.contains_key(&slot))
        {
            continue;
        }
        let quantity = max_stack.min(remaining);
        dest.push(ItemPosCount::new(
            make_item_pos(INVENTORY_SLOT_BAG_0, slot),
            quantity,
        ));
        remaining = remaining.saturating_sub(quantity);
    }

    // 4. Empty slots in equipped bags (`30..34`) respecting container size & bag family.
    for bag in INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END {
        if remaining == 0 {
            break;
        }
        let Some(bag_item) = inventory.resolved_inventory_item_like_cpp(hub, bag) else {
            continue;
        };
        let Some(bag_template) = hub.catalogs.item_storage_template(bag_item.entry_id) else {
            continue;
        };
        if let Some(proto) = item_template.as_ref()
            && !item_can_go_into_bag(proto, &bag_template)
        {
            continue;
        }
        for slot in 0..bag_template.container_slots {
            if remaining == 0 {
                break;
            }
            if inventory
                .get_inventory_item_by_pos(hub, bag, slot)
                .is_some()
            {
                continue;
            }
            let quantity = max_stack.min(remaining);
            dest.push(ItemPosCount::new(make_item_pos(bag, slot), quantity));
            remaining = remaining.saturating_sub(quantity);
        }
    }

    (remaining == 0).then_some(dest)
}

#[cfg(test)]
mod tests {
    use wow_constants::{BagFamilyMask, ItemClass, ItemSubClassContainer};
    use wow_entities::{ItemStorageTemplate, item_can_go_into_bag};

    #[test]
    fn loot_bag_compatibility_enforces_bag_family_like_cpp() {
        let regular_bag = ItemStorageTemplate {
            class_id: ItemClass::Container,
            subclass_id: ItemSubClassContainer::Container as u32,
            container_slots: 16,
            ..ItemStorageTemplate::regular_item(4496, 1)
        };
        let herb_bag = ItemStorageTemplate {
            class_id: ItemClass::Container,
            subclass_id: ItemSubClassContainer::HerbContainer as u32,
            container_slots: 20,
            ..ItemStorageTemplate::regular_item(22250, 1)
        };
        let peacebloom = ItemStorageTemplate {
            bag_family: BagFamilyMask::HERBS,
            ..ItemStorageTemplate::regular_item(2447, 20)
        };
        let linen_cloth = ItemStorageTemplate::regular_item(2589, 20);

        assert!(item_can_go_into_bag(&linen_cloth, &regular_bag));
        assert!(item_can_go_into_bag(&peacebloom, &regular_bag));
        assert!(item_can_go_into_bag(&peacebloom, &herb_bag));
        assert!(!item_can_go_into_bag(&linen_cloth, &herb_bag));
    }
}
