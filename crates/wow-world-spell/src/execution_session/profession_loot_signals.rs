// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.208 deferred profession loot signals and live crafting /
//! lock-opening helpers (`SpellEffects.cpp:1556-1670`, `2200-2235`, `3448-3462`,
//! `3794-3865`, `4518-4570`).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use tracing::debug;
use wow_constants::item::ItemFieldFlags;
use wow_constants::{ItemFlags, ItemUpdateState};
use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::spell::spell_effect_types as effect_types;
use wow_entities::{
    ACTIVE_PLAYER_DATA_BITS, ACTIVE_PLAYER_DATA_INV_SLOTS_FIRST_BIT,
    ACTIVE_PLAYER_DATA_INV_SLOTS_PARENT_BIT, ActivePlayerDataUpdate, ActivePlayerDataValues,
    BagValuesUpdate, CONTAINER_DATA_BITS, CONTAINER_DATA_SLOTS_FIRST_BIT,
    CONTAINER_DATA_SLOTS_PARENT_BIT, ContainerDataUpdate, ContainerDataValues,
    GAMEOBJECT_TYPE_TRAP, INVENTORY_DEFAULT_SIZE, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END,
    INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START, Item, LootState,
    MAX_BAG_SIZE, Player, PlayerInventoryItem, PlayerValuesUpdate, TYPEID_ACTIVE_PLAYER,
    TYPEID_CONTAINER, UpdateMask,
};
use wow_packet::packets::spell::SpellTargetData;
use wow_packet::packets::update::{ItemCreateData, ItemEnchantmentValuesUpdate, UpdateObject};
use wow_world_core::session::{
    OpenLockCheckLikeCpp, can_open_lock_like_cpp, gameobject_skillup_recorded_like_cpp,
    record_gameobject_skillup_like_cpp,
};

use super::SpellExecutionHostLikeCpp;

/// C++ Rogue `Disarm Trap` spell ID (`SpellEffects.cpp:1603`).
const SPELL_ROGUE_DISARM_TRAP_LIKE_CPP: i32 = 1842;

/// Active 3.4.3 backpack upper bound (`Player.h:681-685`, `INVENTORY_SLOT_ITEM_START = 35`).
/// Falls back to `INVENTORY_DEFAULT_SIZE` (16 -> `35..51`) when a bare unit-test `Player::new`
/// leaves `num_backpack_slots == 0`.
pub(super) fn player_backpack_slot_end_like_cpp(player: &Player) -> u8 {
    let slot_count = match player.inventory_slot_count() {
        0 => INVENTORY_DEFAULT_SIZE,
        count => count,
    };
    INVENTORY_SLOT_ITEM_START
        .saturating_add(slot_count)
        .min(INVENTORY_SLOT_ITEM_END)
}

/// Deferred profession/gathering loot signal queued during spell hit and drained
/// strictly outside `MapManager` locks in `wow-world-application::post_cast_signals`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingProfessionLootSignalLikeCpp {
    Disenchant {
        item_guid: ObjectGuid,
        item_entry: u32,
        spell_id: i32,
    },
    Prospecting {
        item_guid: ObjectGuid,
        item_entry: u32,
    },
    Milling {
        item_guid: ObjectGuid,
        item_entry: u32,
    },
    Skinning {
        creature_guid: ObjectGuid,
        creature_entry: u32,
        creature_level: i32,
        is_elite: bool,
        spell_id: i32,
    },
    Pickpocket {
        creature_guid: ObjectGuid,
        creature_entry: u32,
        creature_level: i32,
    },
}

fn pending_profession_loot_queue()
-> &'static Mutex<HashMap<ObjectGuid, Vec<PendingProfessionLootSignalLikeCpp>>> {
    static QUEUE: OnceLock<Mutex<HashMap<ObjectGuid, Vec<PendingProfessionLootSignalLikeCpp>>>> =
        OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Queue a deferred profession loot signal for `player_guid`.
pub fn push_pending_profession_loot_signal_like_cpp(
    player_guid: ObjectGuid,
    signal: PendingProfessionLootSignalLikeCpp,
) {
    if player_guid.is_empty() {
        return;
    }
    if let Ok(mut guard) = pending_profession_loot_queue().lock() {
        guard.entry(player_guid).or_default().push(signal);
    }
}

/// Drain all pending profession loot signals queued for `player_guid`.
#[must_use]
pub fn take_pending_profession_loot_signals_like_cpp(
    player_guid: ObjectGuid,
) -> Vec<PendingProfessionLootSignalLikeCpp> {
    pending_profession_loot_queue()
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(&player_guid))
        .unwrap_or_default()
}

/// Outcome of `create_item_in_player_inventory_like_cpp` describing where the
/// crafted/created item landed and what `UpdateObject` publication is required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CreatedItemPlacementLikeCpp {
    pub bag_slot: u8,
    pub bag_num_slots: u8,
    pub slot_in_bag: u8,
    pub item_guid: ObjectGuid,
    pub contained_in: ObjectGuid,
    pub new_stack_count: u32,
    pub created_new_object: bool,
    pub total_in_inventory: i32,
}

/// Core C++ `Spell::DoCreateItem` inventory mutation searching 3.4.3 backpack
/// (`INVENTORY_SLOT_ITEM_START..backpack_end`, default `35..51`) and then
/// equipped bags (`INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END`, `30..34`).
#[allow(clippy::too_many_arguments)]
pub(super) fn create_item_in_player_inventory_like_cpp(
    player: &mut Player,
    item_guid_generator: &ObjectGuidGenerator,
    player_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    entry: u32,
    count: u32,
    max_stack: u32,
    inventory_type: Option<u8>,
    bag_slot_counts: &[(u8, u8)],
) -> Option<CreatedItemPlacementLikeCpp> {
    let add_count = count.max(1);
    let max_stack = max_stack.max(1);
    let backpack_end = player_backpack_slot_end_like_cpp(player);
    let in_world = player.unit().world().object().is_in_world();

    // 1. Try merging into an existing backpack stack first.
    let existing_backpack = (INVENTORY_SLOT_ITEM_START..backpack_end).find_map(|slot| {
        let inv = player.inventory_runtime_like_cpp();
        let guid = player
            .get_item_by_pos(INVENTORY_SLOT_BAG_0, slot)
            .or_else(|| inv.inventory_items().get(&slot).map(|rec| rec.guid))?;
        let item_obj = inv.item_objects().get(&guid)?;
        if item_obj.object().entry() != entry || item_obj.update_state() == ItemUpdateState::Removed
        {
            return None;
        }
        let new_count = item_obj.count().checked_add(add_count)?;
        (new_count <= max_stack).then_some((slot, guid, new_count))
    });

    let existing_bag = if existing_backpack.is_none() {
        find_existing_equipped_bag_stack(
            player.inventory_runtime_like_cpp(),
            bag_slot_counts,
            entry,
            add_count,
            max_stack,
        )
    } else {
        None
    };

    let free_backpack_slot = if existing_backpack.is_none() && existing_bag.is_none() {
        (INVENTORY_SLOT_ITEM_START..backpack_end).find(|&slot| {
            player.get_item_by_pos(INVENTORY_SLOT_BAG_0, slot).is_none()
                && !player
                    .inventory_runtime_like_cpp()
                    .inventory_items()
                    .contains_key(&slot)
        })
    } else {
        None
    };

    let free_bag_slot =
        if existing_backpack.is_none() && existing_bag.is_none() && free_backpack_slot.is_none() {
            find_free_equipped_bag_slot(player.inventory_runtime_like_cpp(), bag_slot_counts)
        } else {
            None
        };

    let (
        bag_slot,
        bag_num_slots,
        slot_in_bag,
        item_guid,
        contained_in,
        new_stack_count,
        created_new_object,
    ) = if let Some((slot, guid, new_count)) = existing_backpack {
        if let Some(item_obj) = player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&guid)
        {
            item_obj.set_count(new_count);
            if item_obj.update_state() != ItemUpdateState::New {
                item_obj.set_state(ItemUpdateState::Changed);
            }
        }
        (
            INVENTORY_SLOT_BAG_0,
            0,
            slot,
            guid,
            player_guid,
            new_count,
            false,
        )
    } else if let Some((bag_slot, num_slots, slot_in_bag, guid, bag_guid, new_count)) = existing_bag
    {
        if let Some(item_obj) = player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&guid)
        {
            item_obj.set_count(new_count);
            if item_obj.update_state() != ItemUpdateState::New {
                item_obj.set_state(ItemUpdateState::Changed);
            }
        }
        (
            bag_slot,
            num_slots,
            slot_in_bag,
            guid,
            bag_guid,
            new_count,
            false,
        )
    } else if let Some(free_slot) = free_backpack_slot {
        let db_guid = item_guid_generator.generate();
        let guid = ObjectGuid::create_item(player_guid.realm_id(), db_guid);
        let stored_count = add_count.min(max_stack);
        let mut item = Item::new(0);
        item.object_mut().create(guid);
        item.object_mut().set_entry(entry);
        item.set_owner_guid(player_guid);
        item.set_contained_in(player_guid);
        item.set_creator(caster_guid);
        item.set_slot(free_slot);
        item.set_count(stored_count);
        if in_world {
            item.object_mut().add_to_world();
        }

        let inv = player.inventory_runtime_mut_like_cpp();
        inv.store_item_object_like_cpp(item);
        inv.store_item_in_slot_like_cpp(
            free_slot,
            PlayerInventoryItem {
                guid,
                entry_id: entry,
                db_guid: u64::try_from(db_guid).unwrap_or(0),
                inventory_type,
            },
        );
        // Keep canonical `Player` slot storage and `ActivePlayerData::InvSlots` in sync
        // so `GetItemCount`, `TakeReagents`, `SwapItem`, `SaveToDB`, and client updates
        // all observe the crafted item immediately.
        let _ = player.store_top_level_item(free_slot, guid);
        (
            INVENTORY_SLOT_BAG_0,
            0,
            free_slot,
            guid,
            player_guid,
            stored_count,
            true,
        )
    } else if let Some((bag_slot, num_slots, bag_guid, free_slot)) = free_bag_slot {
        let db_guid = item_guid_generator.generate();
        let guid = ObjectGuid::create_item(player_guid.realm_id(), db_guid);
        let stored_count = add_count.min(max_stack);
        let mut item = Item::new(0);
        item.object_mut().create(guid);
        item.object_mut().set_entry(entry);
        item.set_owner_guid(player_guid);
        item.set_contained_in(bag_guid);
        item.set_container_guid_and_slot(bag_guid, bag_slot);
        item.set_creator(caster_guid);
        item.set_slot(free_slot);
        item.set_count(stored_count);
        if in_world {
            item.object_mut().add_to_world();
        }

        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(item);
        let _ = player.store_bag_item(bag_slot, free_slot, guid);
        (
            bag_slot,
            num_slots,
            free_slot,
            guid,
            bag_guid,
            stored_count,
            true,
        )
    } else {
        return None;
    };

    let total_in_inventory: i32 = player
        .inventory_runtime_like_cpp()
        .item_objects()
        .values()
        .filter(|obj| {
            obj.object().entry() == entry && obj.update_state() != ItemUpdateState::Removed
        })
        .map(Item::count)
        .fold(0u32, u32::saturating_add)
        .min(i32::MAX as u32) as i32;

    Some(CreatedItemPlacementLikeCpp {
        bag_slot,
        bag_num_slots,
        slot_in_bag,
        item_guid,
        contained_in,
        new_stack_count,
        created_new_object,
        total_in_inventory,
    })
}

fn find_existing_equipped_bag_stack(
    inv: &wow_entities::PlayerInventoryRuntime,
    bag_slot_counts: &[(u8, u8)],
    entry: u32,
    add_count: u32,
    max_stack: u32,
) -> Option<(u8, u8, u8, ObjectGuid, ObjectGuid, u32)> {
    for &(bag_slot, num_slots) in bag_slot_counts {
        if !(INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&bag_slot) || num_slots == 0
        {
            continue;
        }
        let Some(bag_rec) = inv.inventory_items().get(&bag_slot) else {
            continue;
        };
        let bag_guid = bag_rec.guid;
        for slot in 0..num_slots {
            let found = inv.item_objects().values().find(|item| {
                item.update_state() != ItemUpdateState::Removed
                    && item.data().contained_in == bag_guid
                    && item.slot() == slot
                    && item.object().entry() == entry
            });
            if let Some(item_obj) = found
                && let Some(new_count) = item_obj.count().checked_add(add_count)
                && new_count <= max_stack
            {
                return Some((
                    bag_slot,
                    num_slots,
                    slot,
                    item_obj.object().guid(),
                    bag_guid,
                    new_count,
                ));
            }
        }
    }
    None
}

fn find_free_equipped_bag_slot(
    inv: &wow_entities::PlayerInventoryRuntime,
    bag_slot_counts: &[(u8, u8)],
) -> Option<(u8, u8, ObjectGuid, u8)> {
    for &(bag_slot, num_slots) in bag_slot_counts {
        if !(INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&bag_slot) || num_slots == 0
        {
            continue;
        }
        let Some(bag_rec) = inv.inventory_items().get(&bag_slot) else {
            continue;
        };
        let bag_guid = bag_rec.guid;
        for slot in 0..num_slots {
            let occupied = inv.item_objects().values().any(|item| {
                item.update_state() != ItemUpdateState::Removed
                    && item.data().contained_in == bag_guid
                    && item.slot() == slot
            });
            if !occupied {
                return Some((bag_slot, num_slots, bag_guid, slot));
            }
        }
    }
    None
}

/// Publish `UpdateObject` for a crafted/created item (CREATE + parent `InvSlots`/`ContainerData`
/// VALUES delta for new stack, VALUES count delta for merged stack) right before `SMSG_ITEM_PUSH_RESULT`.
pub(super) fn publish_created_item_update_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    entry: u32,
    max_durability: u32,
    placement: CreatedItemPlacementLikeCpp,
) {
    let map_id = host.core().player_map_id_like_cpp();
    if placement.created_new_object {
        host.send_packet(&UpdateObject::create_stored_items(
            vec![ItemCreateData {
                item_guid: placement.item_guid,
                entry_id: entry as i32,
                owner_guid: player_guid,
                contained_in: placement.contained_in,
                stack_count: placement.new_stack_count,
                dynamic_flags: 0,
                durability: max_durability,
                max_durability,
                random_properties_seed: 0,
                random_properties_id: 0,
                enchantments: [ItemEnchantmentValuesUpdate::default(); 13],
                gems: Vec::new(),
                context: 0,
                container_slots: 0,
                container_item_guids: [ObjectGuid::EMPTY; 36],
            }],
            map_id,
        ));
        if placement.bag_slot == INVENTORY_SLOT_BAG_0 {
            let mut values = ActivePlayerDataValues::default();
            if let Some(slot_ref) = values.inv_slots.get_mut(usize::from(placement.slot_in_bag)) {
                *slot_ref = placement.item_guid;
                let mut mask = UpdateMask::new(ACTIVE_PLAYER_DATA_BITS);
                mask.set(ACTIVE_PLAYER_DATA_INV_SLOTS_PARENT_BIT);
                mask.set(
                    ACTIVE_PLAYER_DATA_INV_SLOTS_FIRST_BIT + usize::from(placement.slot_in_bag),
                );
                host.core()
                    .send_player_values_update_like_cpp(&PlayerValuesUpdate {
                        changed_object_type_mask: 1 << TYPEID_ACTIVE_PLAYER,
                        object_data: None,
                        unit_data: None,
                        player_data: None,
                        active_player_data: Some(ActivePlayerDataUpdate {
                            mask,
                            values,
                            local_flags: 0,
                            transport_server_time: 0,
                            rest_info_change_masks: [0; 2],
                        }),
                        derived_stats: None,
                    });
            }
        } else if usize::from(placement.slot_in_bag) < MAX_BAG_SIZE {
            let mut slots = [ObjectGuid::EMPTY; MAX_BAG_SIZE];
            slots[usize::from(placement.slot_in_bag)] = placement.item_guid;
            let mut container_data_mask = UpdateMask::new(CONTAINER_DATA_BITS);
            container_data_mask.set(CONTAINER_DATA_SLOTS_PARENT_BIT);
            container_data_mask
                .set(CONTAINER_DATA_SLOTS_FIRST_BIT + usize::from(placement.slot_in_bag));
            let update = BagValuesUpdate {
                changed_object_type_mask: 1 << TYPEID_CONTAINER,
                object_data: None,
                item_data: None,
                container_data: Some(ContainerDataUpdate {
                    mask: container_data_mask,
                    values: ContainerDataValues {
                        num_slots: u32::from(placement.bag_num_slots),
                        slots,
                    },
                }),
            };
            let _ = host
                .core()
                .packet_publication_access_like_cpp()
                .publish_bag_values_update_like_cpp(placement.contained_in, &update);
        }
    } else {
        host.send_packet(&UpdateObject::item_stack_count_update(
            placement.item_guid,
            map_id,
            placement.new_stack_count,
        ));
    }
}

/// Live C++ `Spell::EffectDisEnchant` (`99`), `EffectProspecting` (`127`), and
/// `EffectMilling` (`158`): validate item count & prospectable/millable flags and
/// queue the deferred loot signal (without premature item destruction; C++ destroys
/// the source item on `CMSG_LOOT_RELEASE`).
pub(super) fn apply_salvage_signal_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    effect: u32,
    target_item_guid: ObjectGuid,
    required_count: u32,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    if caster_guid != player_guid || target_item_guid.is_empty() || required_count == 0 {
        return;
    }

    let item_info = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let item = player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&target_item_guid)?;
            Some((item.object().entry(), item.count()))
        })
        .flatten();
    let Some((item_entry, count)) = item_info else {
        return;
    };
    if count < required_count {
        return;
    }

    let sparse_flags = host
        .hub_ref()
        .catalogs
        .items
        .stats_store
        .as_deref()
        .and_then(|store| store.sparse_template(item_entry))
        .map(|tpl| tpl.item_flags());

    let signal = match effect {
        effect_types::SPELL_EFFECT_DISENCHANT => PendingProfessionLootSignalLikeCpp::Disenchant {
            item_guid: target_item_guid,
            item_entry,
            spell_id,
        },
        effect_types::SPELL_EFFECT_PROSPECTING => {
            if let Some(flags) = sparse_flags
                && !flags.contains(ItemFlags::IS_PROSPECTABLE)
            {
                return;
            }
            PendingProfessionLootSignalLikeCpp::Prospecting {
                item_guid: target_item_guid,
                item_entry,
            }
        }
        effect_types::SPELL_EFFECT_MILLING => {
            if let Some(flags) = sparse_flags
                && !flags.contains(ItemFlags::IS_MILLABLE)
            {
                return;
            }
            PendingProfessionLootSignalLikeCpp::Milling {
                item_guid: target_item_guid,
                item_entry,
            }
        }
        _ => return,
    };

    push_pending_profession_loot_signal_like_cpp(player_guid, signal);
    debug!(
        account = host.core().account_id,
        spell_id,
        effect,
        item_guid = %target_item_guid,
        item_entry,
        required_count,
        "Queued deferred salvage loot signal"
    );
}

/// Live C++ `Spell::EffectOpenLock` (`33`, `SpellEffects.cpp:1556-1668`):
/// supports BOTH GameObject targets (including Rogue `Disarm Trap` `1842` ->
/// `LootState::JustDeactivated` and per-GO gathering skill-ups) AND locked
/// inventory item targets (`ItemFieldFlags::UNLOCKED` + item `UpdateObject` +
/// lockpicking gather skill-up).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_open_lock_full_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    base_points: i32,
    misc_value_1: i32,
    target_item_guid: ObjectGuid,
    target_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    player_guid: ObjectGuid,
    direct_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
) {
    if caster_guid != player_guid {
        return;
    }

    let go_guid = if target_guid.is_game_object() {
        target_guid
    } else if direct_target_data.unit.is_game_object() {
        direct_target_data.unit
    } else if fallback_target_data.unit.is_game_object() {
        fallback_target_data.unit
    } else {
        ObjectGuid::EMPTY
    };

    let player_level = host.hub_ref().player_level_like_cpp();

    if go_guid.is_game_object() {
        // Resolve canonical map GameObject entry, type, and owner.
        let go_info = read_canonical_gameobject_open_lock_info_like_cpp(host, go_guid);
        let Some((go_entry, go_type, go_owner)) = go_info else {
            return;
        };

        // C++ `SpellEffects.cpp:1603-1607`: Rogue Disarm Trap (`1842`) on an owned trap GO.
        if spell_id == SPELL_ROGUE_DISARM_TRAP_LIKE_CPP
            && u32::from(go_type) == GAMEOBJECT_TYPE_TRAP
            && !go_owner.is_empty()
        {
            let _ = host
                .core()
                .loot_release_access_like_cpp()
                .set_canonical_gameobject_loot_state_like_cpp(
                    go_guid,
                    LootState::JustDeactivated,
                    None,
                    0,
                    false,
                );
            debug!(
                account = host.core().account_id,
                go_guid = %go_guid,
                "EffectOpenLock Disarm Trap (1842) deactivated trap GameObject"
            );
            return;
        }

        let (lock_id, trivial_low, trivial_high) = host
            .hub_ref()
            .catalogs
            .gameobject_template_lifecycle_store()
            .and_then(|store| store.get(go_entry))
            .map(gameobject_template_lock_and_trivial_like_cpp)
            .unwrap_or((0, 0, 0));

        let check = {
            let hub = host.hub_ref();
            can_open_lock_like_cpp(
                hub.catalogs.lock_store().map(AsRef::as_ref),
                lock_id,
                spell_id,
                misc_value_1,
                base_points,
                None,
                player_level,
                |sid| hub.resolved_player_skill_value_like_cpp(sid).unwrap_or(0),
            )
        };
        let OpenLockCheckLikeCpp::Allowed {
            skill_id,
            req_skill_value,
        } = check
        else {
            return;
        };

        let _ = host
            .core()
            .loot_release_access_like_cpp()
            .set_canonical_gameobject_loot_state_like_cpp(
                go_guid,
                LootState::Activated,
                Some(player_guid),
                0,
                false,
            );

        if skill_id != 0 && !gameobject_skillup_recorded_like_cpp(go_guid, player_guid) {
            let pure_skill = host
                .hub_ref()
                .resolved_player_skill_value_like_cpp(skill_id)
                .unwrap_or(0);
            if pure_skill > 0 {
                let trivial =
                    (trivial_low > 0 || trivial_high > 0).then_some((trivial_low, trivial_high));
                let _ = host.hub_ref().update_gather_skill_like_cpp(
                    skill_id,
                    u32::from(pure_skill),
                    req_skill_value,
                    1,
                    trivial,
                );
                record_gameobject_skillup_like_cpp(go_guid, player_guid);
            }
        }
        return;
    }

    if target_item_guid.is_empty() {
        return;
    }

    let item_entry = host
        .core()
        .with_owned_player_like_cpp(|player| {
            player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&target_item_guid)
                .map(|item| item.object().entry())
        })
        .flatten();
    let Some(item_entry) = item_entry else {
        return;
    };

    let lock_id = host
        .hub_ref()
        .catalogs
        .items
        .stats_store
        .as_deref()
        .and_then(|store| store.sparse_template(item_entry))
        .map(|tpl| u32::from(tpl.lock_id))
        .unwrap_or(0);

    let check = {
        let hub = host.hub_ref();
        can_open_lock_like_cpp(
            hub.catalogs.lock_store().map(AsRef::as_ref),
            lock_id,
            spell_id,
            misc_value_1,
            base_points,
            None,
            player_level,
            |sid| hub.resolved_player_skill_value_like_cpp(sid).unwrap_or(0),
        )
    };
    let OpenLockCheckLikeCpp::Allowed {
        skill_id,
        req_skill_value,
    } = check
    else {
        return;
    };

    let unlocked = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            let item = player
                .inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .get_mut(&target_item_guid)?;
            item.set_item_flag(ItemFieldFlags::UNLOCKED);
            Some((item.count(), item.data().dynamic_flags))
        })
        .flatten();

    if let Some((count, dynamic_flags)) = unlocked {
        let map_id = host.core().player_map_id_like_cpp();
        host.send_packet(&UpdateObject::item_stack_count_and_flags_update(
            target_item_guid,
            map_id,
            count,
            dynamic_flags,
        ));
        if skill_id != 0 {
            let pure_skill = host
                .hub_ref()
                .resolved_player_skill_value_like_cpp(skill_id)
                .unwrap_or(0);
            if pure_skill > 0 {
                let _ = host.hub_ref().update_gather_skill_like_cpp(
                    skill_id,
                    u32::from(pure_skill),
                    req_skill_value,
                    1,
                    None,
                );
            }
        }
    }
}

fn read_canonical_gameobject_open_lock_info_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    go_guid: ObjectGuid,
) -> Option<(u32, u8, ObjectGuid)> {
    let core = host.core();
    let map_key =
        core.canonical_object_lookup_map_key_like_cpp(u32::from(core.player_map_id_like_cpp()))?;
    let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
    let managed = manager.find_map(map_key.map_id, map_key.instance_id)?;
    let go = managed.map().get_typed_game_object(go_guid)?;
    Some((
        go.world().object().entry(),
        u8::try_from(go.data().type_id).unwrap_or(0),
        go.owner_guid(),
    ))
}

/// Exact C++ `GameObjectTemplate::GetLockId`, `GetTrivialSkillLow`, and `GetTrivialSkillHigh`
/// (`GameObjectData.h:972-996, 1176-1191`).
fn gameobject_template_lock_and_trivial_like_cpp(
    tpl: &wow_data::GameObjectTemplateLifecycleRecordLikeCpp,
) -> (u32, u32, u32) {
    let lock_id = match tpl.go_type {
        // GAMEOBJECT_TYPE_DOOR (0): data[0] = startOpen, data[1] = open
        0 => tpl.data[1],
        // BUTTON(1), QUESTGIVER(2), CHEST(3), TRAP(6), GOOBER(10), AREADAMAGE(12),
        // CAMERA(13), FLAGSTAND(24), FISHINGHOLE(25), FLAGDROP(26), CAPTURE_POINT(29),
        // NEW_FLAG(36), NEW_FLAG_DROP(37), GATHERING_NODE(50)
        1 | 2 | 3 | 6 | 10 | 12 | 13 | 24 | 25 | 26 | 29 | 36 | 37 | 50 => tpl.data[0],
        _ => 0,
    };
    let (trivial_low, trivial_high) = match tpl.go_type {
        // GAMEOBJECT_TYPE_CHEST (3)
        3 => (tpl.data[23], tpl.data[24]),
        // GAMEOBJECT_TYPE_GATHERING_NODE (50)
        50 => (tpl.data[4], tpl.data[5]),
        _ => (0, 0),
    };
    (lock_id, trivial_low, trivial_high)
}
