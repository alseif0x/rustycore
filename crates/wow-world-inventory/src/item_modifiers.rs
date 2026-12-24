// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item-effect event contracts retained by Session inventory.

use wow_core::ObjectGuid;
use wow_entities::ApplyEnchantmentEffectAction;

#[derive(Debug, Clone, Default)]
pub struct EquippedItemAuraSnapshotLikeCpp {
    /// Currently equipped `(slot, item_guid, is_broken, pre_transition_item_if_enchanted)`
    /// tuples captured prior to an inventory mutation, repair, or durability wear.
    pub equipped: Vec<(u8, ObjectGuid, bool, Option<wow_entities::Item>)>,
    /// Active `ItemSet` bonus spell IDs tracked in `PlayerItemModifierRuntimeState`
    /// prior to the operation (`Player.cpp:8234`).
    pub active_item_set_spells: Vec<i32>,
}

#[cfg(any(test, feature = "test-fixtures"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepresentedItemModsReapplyEventLikeCpp {
    pub item_guid: ObjectGuid,
    pub slot: u8,
    pub apply: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepresentedItemBonusActionLikeCpp {
    pub item_guid: ObjectGuid,
    pub slot: u8,
    pub action: ApplyEnchantmentEffectAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepresentedItemSetSpellEventLikeCpp {
    pub item_set_id: u32,
    pub spell_entry_id: u32,
    pub spell_id: u32,
    pub threshold: u8,
    pub apply: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepresentedItemSetAuraRefreshEventLikeCpp {
    pub item_set_id: u32,
    pub spell_entry_id: u32,
    pub spell_id: u32,
    pub apply: bool,
    pub form_change: bool,
}

#[cfg(any(test, feature = "test-fixtures"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepresentedCombatStatRecalculationLikeCpp {
    Expertise {
        attack: wow_constants::WeaponAttackType,
    },
    Rating {
        combat_rating: u8,
    },
}
