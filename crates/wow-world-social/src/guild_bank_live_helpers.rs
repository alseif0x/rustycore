// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure guild bank vault serialization, metadata conversion, deposit eligibility,
//! and backpack/equipped-bag placement helpers shared by `guild_bank_live` and
//! `guild_bank_live_transfers`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex as StdMutex, Weak};

use wow_constants::item::{EnchantmentSlot, ItemFieldFlags};
use wow_constants::{
    InventoryResult, InventoryType, ItemBondingType, ItemClass, ItemFlags,
    SpellItemEnchantmentFlags,
};
use wow_core::ObjectGuid;
use wow_entities::{
    INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END, INVENTORY_SLOT_BAG_START,
    INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START, Item, Player, PlayerInventoryItem,
    SocketedGem, is_bag_pos, item_can_go_into_bag, make_item_pos,
};
use wow_packet::packets::update::{
    ItemCreateData, ItemEnchantmentValuesUpdate, SocketedGemValuesUpdate,
};
use wow_social::guild::GuildBankItemMetadataLikeCpp;
use wow_world_core::session::SessionCatalogs;

static GUILD_BANK_VAULT_LOCKS: LazyLock<StdMutex<HashMap<u64, Weak<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

/// Return the per-guild async mutex serializing vault money, tab, and item
/// mutations across `.await` COMMIT fences. The table mutex is strictly dropped
/// before any caller `.await`s the returned `tokio::sync::Mutex`.
pub(crate) fn guild_bank_vault_lock_like_cpp(guild_id: u64) -> Arc<tokio::sync::Mutex<()>> {
    let mut locks = GUILD_BANK_VAULT_LOCKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = locks.get(&guild_id).and_then(Weak::upgrade) {
        return existing;
    }
    if locks.len() >= 256 {
        locks.retain(|_, weak| weak.strong_count() > 0);
    }
    let lock = Arc::new(tokio::sync::Mutex::new(()));
    locks.insert(guild_id, Arc::downgrade(&lock));
    lock
}

pub(crate) fn extract_item_metadata_like_cpp(item: &Item) -> GuildBankItemMetadataLikeCpp {
    let data = item.data();
    let enchantment_id = data.enchantments[EnchantmentSlot::EnhancementPermanent as usize].id;
    let on_use_enchantment_id = data.enchantments[EnchantmentSlot::EnhancementUse as usize].id;
    let charges = data.spell_charges[0].abs();
    let gems = data
        .gems
        .iter()
        .enumerate()
        .filter(|(_, g)| g.item_id > 0)
        .map(|(idx, g)| (idx as u8, g.item_id as u32))
        .collect();
    GuildBankItemMetadataLikeCpp {
        enchantment_id,
        on_use_enchantment_id,
        charges,
        dynamic_flags: data.dynamic_flags as i32,
        random_properties_id: data.random_properties_id,
        random_properties_seed: data.property_seed,
        gems,
    }
}

pub(crate) fn apply_item_metadata_like_cpp(item: &mut Item, meta: &GuildBankItemMetadataLikeCpp) {
    if meta.enchantment_id != 0 {
        item.set_enchantment(
            EnchantmentSlot::EnhancementPermanent,
            meta.enchantment_id,
            0,
            0,
        );
    }
    if meta.on_use_enchantment_id != 0 {
        item.set_enchantment(
            EnchantmentSlot::EnhancementUse,
            meta.on_use_enchantment_id,
            0,
            0,
        );
    }
    if meta.charges != 0 {
        item.set_spell_charges(0, meta.charges);
    }
    if meta.dynamic_flags != 0 {
        item.replace_all_item_flags(ItemFieldFlags::from_bits_retain(meta.dynamic_flags as u32));
    }
    if meta.random_properties_id != 0 {
        item.set_random_properties_id(meta.random_properties_id);
    }
    if meta.random_properties_seed != 0 {
        item.set_property_seed(meta.random_properties_seed);
    }
    if !meta.gems.is_empty() {
        let mut gems = vec![SocketedGem::default(); 3];
        for &(slot, gem_id) in &meta.gems {
            if let Some(entry) = gems.get_mut(usize::from(slot)) {
                entry.item_id = gem_id as i32;
            }
        }
        item.set_gems(gems);
    }
}

pub(crate) fn item_create_data_with_metadata_like_cpp(
    item_guid: ObjectGuid,
    item_entry: u32,
    owner_guid: ObjectGuid,
    contained_in: ObjectGuid,
    stack_count: u32,
    meta: &GuildBankItemMetadataLikeCpp,
) -> ItemCreateData {
    let mut enchantments = [ItemEnchantmentValuesUpdate::default(); 13];
    if meta.enchantment_id != 0 {
        enchantments[EnchantmentSlot::EnhancementPermanent as usize].id = meta.enchantment_id;
    }
    if meta.on_use_enchantment_id != 0 {
        enchantments[EnchantmentSlot::EnhancementUse as usize].id = meta.on_use_enchantment_id;
    }
    let gems = meta
        .gems
        .iter()
        .map(|&(_slot, gem_id)| SocketedGemValuesUpdate {
            socketed_gem_mask: 0,
            item_id: gem_id as i32,
            context: 0,
            bonus_list_ids: [0u16; 16],
        })
        .collect();
    ItemCreateData {
        item_guid,
        entry_id: item_entry as i32,
        owner_guid,
        contained_in,
        stack_count,
        dynamic_flags: meta.dynamic_flags as u32,
        durability: 0,
        max_durability: 0,
        random_properties_seed: meta.random_properties_seed,
        random_properties_id: meta.random_properties_id,
        enchantments,
        gems,
        context: 0,
        container_slots: 0,
        container_item_guids: [ObjectGuid::EMPTY; 36],
    }
}

pub(crate) struct DepositItemSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub count: u32,
    pub is_soulbound: bool,
    pub is_quest_bonding: bool,
    pub loot_generated: bool,
    pub has_contained_items: bool,
    pub is_equipped_bag_pos: bool,
    pub enchantment_ids: [i32; 13],
    pub meta: GuildBankItemMetadataLikeCpp,
    pub source_bag_guid: Option<ObjectGuid>,
}

pub(crate) fn equipped_bag_info_like_cpp(
    player: &Player,
    catalogs: &SessionCatalogs,
    bag: u8,
) -> Option<(ObjectGuid, u32, u8)> {
    if !(INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&bag) {
        return None;
    }
    let bag_rec = player
        .inventory_runtime_like_cpp()
        .inventory_items()
        .get(&bag)?;
    let bag_slots = player
        .inventory()
        .bags
        .get(usize::from(bag))
        .and_then(Option::as_ref)
        .map(|b| b.bag_size)
        .or_else(|| {
            catalogs
                .item_storage_template(bag_rec.entry_id)
                .map(|t| t.container_slots)
        })
        .unwrap_or(0);
    (bag_slots > 0).then_some((bag_rec.guid, bag_rec.entry_id, bag_slots))
}

pub(crate) fn item_allowed_in_bag_like_cpp(
    catalogs: &SessionCatalogs,
    item_entry: u32,
    bag_entry: u32,
) -> bool {
    match (
        catalogs.item_storage_template(item_entry),
        catalogs.item_storage_template(bag_entry),
    ) {
        (Some(item_proto), Some(bag_proto)) => item_can_go_into_bag(&item_proto, &bag_proto),
        _ => true,
    }
}

pub(crate) fn find_bag_child_item_like_cpp(
    player: &Player,
    bag_guid: ObjectGuid,
    slot: u8,
) -> Option<&Item> {
    player
        .inventory_runtime_like_cpp()
        .item_objects()
        .values()
        .find(|item| {
            (item.container_guid() == bag_guid || item.data().contained_in == bag_guid)
                && item.slot() == slot
        })
}

pub(crate) fn snapshot_player_slot_item_like_cpp(
    player: &Player,
    bag: u8,
    slot: u8,
) -> Option<DepositItemSnapshotLikeCpp> {
    let inv = player.inventory_runtime_like_cpp();
    let (item, source_bag_guid) = if bag == INVENTORY_SLOT_BAG_0 {
        let rec = inv.inventory_items().get(&slot)?;
        (inv.item_objects().get(&rec.guid)?, None)
    } else {
        let bag_guid = inv.inventory_items().get(&bag)?.guid;
        (
            find_bag_child_item_like_cpp(player, bag_guid, slot)?,
            Some(bag_guid),
        )
    };
    let item_guid = item.object().guid();
    let has_contained_items = inv.item_objects().values().any(|child| {
        child.object().guid() != item_guid
            && (child.container_guid() == item_guid || child.data().contained_in == item_guid)
    }) || player
        .inventory()
        .bags
        .iter()
        .flatten()
        .any(|b| b.bag_guid == item_guid && b.slots.iter().any(Option::is_some));
    let mut enchantment_ids = [0i32; 13];
    for (dst, src) in enchantment_ids
        .iter_mut()
        .zip(item.data().enchantments.iter())
    {
        *dst = src.id;
    }
    Some(DepositItemSnapshotLikeCpp {
        guid: item_guid,
        entry: item.object().entry(),
        count: item.count(),
        is_soulbound: item.has_item_flag(ItemFieldFlags::SOULBOUND),
        is_quest_bonding: item.bonding() == ItemBondingType::Quest,
        loot_generated: item.loot_generated(),
        has_contained_items,
        is_equipped_bag_pos: is_bag_pos(make_item_pos(bag, slot)),
        enchantment_ids,
        meta: extract_item_metadata_like_cpp(item),
        source_bag_guid,
    })
}

pub(crate) fn validate_deposit_item_eligible_like_cpp(
    catalogs: &SessionCatalogs,
    snap: &DepositItemSnapshotLikeCpp,
) -> Result<(), InventoryResult> {
    let template = catalogs.item_storage_template(snap.entry);
    let is_container = template.is_some_and(|t| {
        t.container_slots > 0
            || t.inventory_type == InventoryType::Bag
            || matches!(t.class_id, ItemClass::Container | ItemClass::Quiver)
    });
    if snap.has_contained_items || (is_container && snap.is_equipped_bag_pos) {
        return Err(InventoryResult::DestroyNonemptyBag);
    }
    if snap.is_soulbound {
        return Err(InventoryResult::DropBoundItem);
    }
    let is_conjured = template.is_some_and(|t| t.flags.contains(ItemFlags::CONJURED));
    let starts_quest = catalogs
        .items
        .stats_store
        .as_ref()
        .and_then(|s| s.sparse_template(snap.entry))
        .is_some_and(|s| s.start_quest_id != 0);
    let is_quest = snap.is_quest_bonding
        || starts_quest
        || template
            .is_some_and(|t| t.class_id == ItemClass::Quest || t.bonding == ItemBondingType::Quest);
    let bound_by_enchant = catalogs
        .spell_catalogs
        .spell_item_enchantment_store
        .as_ref()
        .is_some_and(|store| {
            snap.enchantment_ids.iter().any(|&id| {
                u32::try_from(id)
                    .ok()
                    .filter(|v| *v != 0)
                    .and_then(|v| store.get(v))
                    .is_some_and(|e| e.flags.contains(SpellItemEnchantmentFlags::SOULBOUND))
            })
        });
    if is_conjured || is_quest || snap.loot_generated || bound_by_enchant {
        return Err(InventoryResult::CantSwap);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_withdraw_destination_like_cpp(
    player: &Player,
    catalogs: &SessionCatalogs,
    item_entry: u32,
    take_count: u32,
    max_stack: u32,
    player_bag: u8,
    player_slot: u8,
    auto_store_to_char_slot: bool,
) -> Option<(u8, u8, Option<ObjectGuid>)> {
    let inv = player.inventory_runtime_like_cpp();
    let cap = max_stack.max(1);
    if auto_store_to_char_slot {
        if let Some(s) = (INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END).find(|s| {
            inv.inventory_items().get(s).is_some_and(|rec| {
                rec.entry_id == item_entry
                    && inv
                        .item_objects()
                        .get(&rec.guid)
                        .is_some_and(|obj| obj.count().saturating_add(take_count) <= cap)
            })
        }) {
            return Some((INVENTORY_SLOT_BAG_0, s, None));
        }
        for bag in INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END {
            let Some((bag_guid, bag_entry, bag_slots)) =
                equipped_bag_info_like_cpp(player, catalogs, bag)
            else {
                continue;
            };
            if !item_allowed_in_bag_like_cpp(catalogs, item_entry, bag_entry) {
                continue;
            }
            if let Some(s) = (0..bag_slots).find(|&s| {
                find_bag_child_item_like_cpp(player, bag_guid, s).is_some_and(|obj| {
                    obj.object().entry() == item_entry
                        && obj.count().saturating_add(take_count) <= cap
                })
            }) {
                return Some((bag, s, Some(bag_guid)));
            }
        }
        if let Some(s) = (INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END)
            .find(|s| !inv.inventory_items().contains_key(s))
        {
            return Some((INVENTORY_SLOT_BAG_0, s, None));
        }
        for bag in INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END {
            let Some((bag_guid, bag_entry, bag_slots)) =
                equipped_bag_info_like_cpp(player, catalogs, bag)
            else {
                continue;
            };
            if !item_allowed_in_bag_like_cpp(catalogs, item_entry, bag_entry) {
                continue;
            }
            if let Some(s) = (0..bag_slots)
                .find(|&s| find_bag_child_item_like_cpp(player, bag_guid, s).is_none())
            {
                return Some((bag, s, Some(bag_guid)));
            }
        }
        return None;
    }

    if player_bag == INVENTORY_SLOT_BAG_0 {
        let compat = inv.inventory_items().get(&player_slot).is_none_or(|rec| {
            rec.entry_id == item_entry
                && inv
                    .item_objects()
                    .get(&rec.guid)
                    .is_some_and(|obj| obj.count().saturating_add(take_count) <= cap)
        });
        return compat.then_some((INVENTORY_SLOT_BAG_0, player_slot, None));
    }

    let (bag_guid, bag_entry, bag_slots) =
        equipped_bag_info_like_cpp(player, catalogs, player_bag)?;
    if player_slot >= bag_slots || !item_allowed_in_bag_like_cpp(catalogs, item_entry, bag_entry) {
        return None;
    }
    let compat = find_bag_child_item_like_cpp(player, bag_guid, player_slot).is_none_or(|obj| {
        obj.object().entry() == item_entry && obj.count().saturating_add(take_count) <= cap
    });
    compat.then_some((player_bag, player_slot, Some(bag_guid)))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_withdrawn_item_on_player_like_cpp(
    player: &mut Player,
    player_guid: ObjectGuid,
    dest_bag: u8,
    dest_slot: u8,
    dest_bag_guid: Option<ObjectGuid>,
    new_item_guid: ObjectGuid,
    item_entry: u32,
    count: u32,
    meta: &GuildBankItemMetadataLikeCpp,
) {
    let mut item = Item::new(0);
    item.object_mut().create(new_item_guid);
    item.object_mut().set_entry(item_entry);
    item.set_owner_guid(player_guid);
    item.set_slot(dest_slot);
    item.set_count(count);
    apply_item_metadata_like_cpp(&mut item, meta);
    if let Some(bag_guid) = dest_bag_guid {
        item.set_contained_in(bag_guid);
        item.set_container_guid_and_slot(bag_guid, dest_bag);
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(item);
        let _ = player.store_bag_item(dest_bag, dest_slot, new_item_guid);
    } else {
        item.set_contained_in(player_guid);
        let inv = player.inventory_runtime_mut_like_cpp();
        inv.store_item_object_like_cpp(item);
        inv.store_item_in_slot_like_cpp(
            dest_slot,
            PlayerInventoryItem {
                guid: new_item_guid,
                entry_id: item_entry,
                db_guid: new_item_guid.counter() as u64,
                inventory_type: None,
            },
        );
        let _ = player.store_top_level_item(dest_slot, new_item_guid);
    }
}
