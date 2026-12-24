// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.200 live weapon/item enchantment duration expiry, VALUES
//! publication, and `SMSG_ENCHANTMENT_LOG` (`0x2713`) emission.
//!
//! C++ 3.4.3 oracle:
//! - `Player::UpdateEnchantTime` (`Player.cpp:13068-13101`)
//! - `Item::SetEnchantment` / `Item::ClearEnchantment` (`Item.cpp:1100-1152`)
//! - `WorldSession::SendEnchantmentLog` (`ItemHandler.cpp`, `Opcodes.cpp:1369` -> `INSTANCE`).

use wow_constants::SpellItemEnchantmentFlags;
use wow_constants::item::EnchantmentSlot;
use wow_core::ObjectGuid;
use wow_entities::{
    ApplyEnchantmentArgs, ITEM_DATA_BITS, ITEM_DATA_ENCHANTMENT_FIRST_BIT,
    ITEM_DATA_ENCHANTMENT_PARENT_BIT, Item, ItemDataUpdate, ItemValuesUpdate,
    PlayerEnchantDurationItemRef, TYPEID_ITEM, UpdateEnchantTimeAction, UpdateMask,
};
use wow_packet::packets::item::EnchantmentLog;
use wow_world_core::session::{SessionCatalogs, SessionCore};

/// Build an `ItemValuesUpdate` marking `ItemData::Enchantment[slot]` dirty for
/// `UpdateObject` VALUES delivery.
#[must_use]
pub fn build_item_enchantment_values_update_like_cpp(
    item: &Item,
    slot: EnchantmentSlot,
) -> ItemValuesUpdate {
    let mut mask = UpdateMask::new(ITEM_DATA_BITS);
    mask.set(ITEM_DATA_ENCHANTMENT_PARENT_BIT);
    mask.set(ITEM_DATA_ENCHANTMENT_FIRST_BIT + slot as usize);
    ItemValuesUpdate {
        changed_object_type_mask: 1 << TYPEID_ITEM,
        object_data: None,
        item_data: Some(ItemDataUpdate {
            mask,
            values: item.data().clone(),
        }),
    }
}

/// Emit `SMSG_ENCHANTMENT_LOG` (`0x2713`, `CONNECTION_TYPE_INSTANCE`) unless
/// `SpellItemEnchantmentFlags::DO_NOT_LOG` (`0x02`) is set (`Item.cpp:1108-1113`).
pub fn send_enchantment_log_if_allowed_like_cpp(
    core: &SessionCore,
    catalogs: &SessionCatalogs,
    owner_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    item_guid: ObjectGuid,
    item_id: u32,
    enchant_id: i32,
    slot: EnchantmentSlot,
) {
    if enchant_id <= 0 {
        return;
    }
    if let Ok(id_u32) = u32::try_from(enchant_id)
        && let Some(entry) = catalogs
            .spell_catalogs
            .spell_item_enchantment_store
            .as_deref()
            .and_then(|store| store.get(id_u32))
        && entry.flags.contains(SpellItemEnchantmentFlags::DO_NOT_LOG)
    {
        return;
    }
    core.send_packet(&EnchantmentLog {
        owner: owner_guid,
        caster: caster_guid,
        item_guid,
        item_id: item_id.min(i32::MAX as u32) as i32,
        enchantment: enchant_id,
        enchant_slot: slot as i32,
    });
}

/// C++ `Player::UpdateEnchantTime(uint32 time)` (`Player.cpp:13068-13101`).
///
/// Advances canonical `Player::enchant_durations` by `diff_ms`. For every expired
/// temporary/timed enchantment: removes applied modifiers on equipped items
/// (`ApplyEnchantment(item, slot, false)`), clears the item's enchantment slot
/// (`Item::ClearEnchantment`), emits the `ItemData::Enchantment[slot]`
/// `UpdateObject` VALUES packet, and refreshes player stats when an equipped
/// item expired. Returns the number of expired enchantments cleared.
pub fn tick_player_enchant_time_like_cpp<H: crate::VendorSessionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let actions = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            if player.enchant_durations().is_empty() {
                return Vec::new();
            }
            let refs: Vec<PlayerEnchantDurationItemRef> = player
                .enchant_durations()
                .iter()
                .filter_map(|duration| {
                    let item = player
                        .inventory_runtime_like_cpp()
                        .item_objects()
                        .get(&duration.item_guid)?;
                    Some(PlayerEnchantDurationItemRef {
                        item_guid: duration.item_guid,
                        slot: duration.slot,
                        enchantment_id: item.data().enchantments[duration.slot as usize].id,
                    })
                })
                .collect();
            player.update_enchant_time(&refs, diff_ms)
        })
        .unwrap_or_default();

    if actions.is_empty() {
        return 0;
    }

    let mut expired_count = 0usize;
    let mut equipped_changed = false;
    for action in actions {
        let UpdateEnchantTimeAction::ClearExpired { item_guid, slot } = action else {
            continue;
        };
        let is_equipped = host
            .core()
            .with_owned_player_like_cpp(|player| {
                player
                    .inventory_runtime_like_cpp()
                    .item_objects()
                    .get(&item_guid)
                    .is_some_and(Item::is_equipped)
            })
            .unwrap_or(false);
        if is_equipped {
            let (inv_state, mut hub) = host.split_inventory_mut();
            let _ = inv_state.apply_current_player_item_enchantment_plan_like_cpp(
                &mut hub,
                item_guid,
                slot,
                ApplyEnchantmentArgs::remove(),
            );
            equipped_changed = true;
        }
        let updated_values = host
            .core()
            .with_owned_player_mut_like_cpp(|player| {
                let item = player
                    .inventory_runtime_mut_like_cpp()
                    .item_objects_mut()
                    .get_mut(&item_guid)?;
                if item.data().enchantments[slot as usize].id == 0 {
                    return None;
                }
                item.clear_enchantment(slot);
                Some(build_item_enchantment_values_update_like_cpp(item, slot))
            })
            .flatten();
        if let Some(values) = updated_values {
            let _ = host
                .core()
                .packet_publication_access_like_cpp()
                .publish_item_values_update_like_cpp(item_guid, &values);
            expired_count += 1;
        }
    }

    if equipped_changed {
        crate::send_represented_item_bonus_player_stat_update_like_cpp(host);
    }
    expired_count
}
