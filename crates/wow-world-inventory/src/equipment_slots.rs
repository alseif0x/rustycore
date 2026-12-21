// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use num_traits::FromPrimitive;
use wow_constants::InventoryType;
use wow_data::SpellEquippedItemsEntry;
use wow_world_core::session::HubRef;

impl crate::InventoryState {
    /// C++ `Player::HasItemFitToSpellRequirements` (`Player.cpp:24641-24708`)
    /// through `Player::GetUseableItemByPos` (`Player.cpp:9199-9209`), honoring
    /// item durability (`!is_broken`) and attack-type disarm flags
    /// (`UNIT_FLAG_DISARMED`, `UNIT_FLAG2_DISARM_OFFHAND`,
    /// `UNIT_FLAG2_DISARM_RANGED`).
    pub(crate) fn represented_equipped_item_in_slot_fits_spell_requirements_like_cpp(
        &self,
        hub: HubRef<'_>,
        slot: u8,
        equipped: &SpellEquippedItemsEntry,
    ) -> bool {
        let access = hub.core.owned_inventory_access_like_cpp();
        let Some(item) = self
            .resolved_inventory_item_with_access_like_cpp(&access, slot)
            .and_then(|item| {
                self.resolved_inventory_item_object_with_access_like_cpp(&access, item.guid)
            })
        else {
            return false;
        };
        if item.is_broken() || !item.container_guid().is_empty() || item.slot() != slot {
            return false;
        }
        let inv_type = hub
            .item_template_inventory_type(item.object().entry())
            .and_then(InventoryType::from_u8);
        if self.represented_can_use_attack_type_like_cpp(hub, slot, inv_type) == Some(false) {
            return false;
        }
        hub.catalogs
            .represented_item_fits_spell_requirements_like_cpp(item.object().entry(), equipped)
    }
}
