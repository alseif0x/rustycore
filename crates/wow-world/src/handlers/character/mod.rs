// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character handlers, organised by feature.
//!
//! Issue #224 split the former 20,272-line `handlers/character.rs` into
//! private feature modules. The logical owner, every registration, opcode and
//! dispatcher arm are unchanged; this module keeps the shared constants,
//! helper types and free functions the features build on.

mod account;
mod bank;
mod character_handler_host;
// The production-linked rename contract in `tests/` compiles without cfg(test),
// so these entry points are also visible under the test-fixtures feature.
#[cfg(any(test, feature = "test-fixtures"))]
mod character_handler_shims;
mod condition_objects;
mod continue_login_host;
// Test-only: its production readers moved to `wow-world-character` (#1263 F5, #1363 A5).
#[cfg(test)]
mod enumeration_support;
mod items;
mod login_transport_support;
mod query;
mod stats;
#[cfg(test)]
#[path = "../../../unit_tests/handlers/character/stats_queries/test_only.rs"]
mod stats_queries;
mod stats_update;
mod vendor;
mod visibility;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rand::Rng;
// Test-only: its production caller moved to `wow-world-character` (#1263 F5, #1363 A5).
#[cfg(test)]
pub(crate) use stats::RepresentedPlayerGearStatsLikeCpp;
use tracing::{info, trace, warn};
// Test-only: their production readers moved to `wow-world-entities` (#1363 slice 8a).
use wow_constants::unit::NPCFlags1;
use wow_constants::{InventoryResult, ItemContext, TypeId, TypeMask, UnitStandStateType};
// Test-only: their production readers moved to `wow-world-inventory` (#1363 slice 8b)
// and `wow-world-character` (#1363 slice 8d).
#[cfg(test)]
use wow_constants::{InventoryType, ItemFieldFlags, ItemVendorType, PowerType};
// Test-only: its production readers were the character/account registrations that
// moved to `wow-world-application` under #1263 F5; the character scenarios still
// reach these three names through `super::*`.
#[cfg(test)]
use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;
use wow_crypto::rsa_sign::rsa_sign_connect_to;
#[cfg(test)]
use wow_data::{PlayerCreateInfoLikeCpp, PlayerCreatePositionLikeCpp};
// Test-only: its production caller moved to `wow-world-character` (#1263 F5, #1363 A5).
#[cfg(test)]
use wow_data::{CurrencyTypesStore, ItemExtendedCostStore, PlayerStatSystemProjectionLikeCpp};
pub(crate) use wow_world_inventory::ExtendedCostItemTurninChange;
// Test-only types whose production users moved to `wow-world-inventory`.
#[cfg(test)]
pub(crate) use wow_constants::{EnchantmentSlot, ItemBondingType};
// Test-only: its production readers moved to `wow-world-entities` (#1363 slice 8a).
use wow_entities::{GAMEOBJECT_TYPE_QUESTGIVER, SendNewItemPlan, WorldObject};
// Test-only: their production readers moved to `wow-world-inventory` (#1363 slice 8b)
// and `wow-world-character` (#1363 slice 8d).
#[cfg(test)]
use wow_entities::{INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_START};
// Test-only: the production registration source that used these two moved to the
// application crate's character/account area registrar under #1263 F5.
#[cfg(test)]
use wow_handler::{PacketProcessing, SessionStatus};
#[cfg(test)]
pub(crate) use wow_world_lifecycle::login_transport::player_visibility_create_update_from_snapshot_like_cpp;

// The character/account packet registrations that used to reach
// `crate::session::registry::PacketHandlerEntry` from here moved to the
// application crate's explicit area registrar under #1263 F5, so this module no
// longer needs the entry type in scope.
use wow_packet::packets::auth::{ConnectTo, ConnectToAddress, ConnectToKey, ConnectToSerial};
use wow_packet::packets::quest::QuestGiverStatusMultiple;
// Explicit provenance for child modules that reach these names through `super::{}`:
// a glob import leaves the ownership checker without a defining source.
use wow_packet::WorldPacket;

use crate::handlers::quest::RepresentedQuestGiverStatusSourceLikeCpp;
use crate::session::{
    CreatureSpawnCatalogsLikeCpp, PlayerBootstrapCatalogsLikeCpp, RepresentedBankItemMoveLikeCpp,
    RepresentedGameObjectUseState, RepresentedQuestObjectiveProgressEventLikeCpp,
    SupportFeaturePolicyLikeCpp,
};
// Test-only: its production caller moved to `wow-world-character` (#1263 F5, #1363 A5).
#[cfg(test)]
use crate::session::{RepresentedAlterAppearanceLikeCpp, RepresentedConfirmBarbersChoiceLikeCpp};
#[cfg(test)]
use wow_entities::GAMEOBJECT_TYPE_GOOBER;

// Test-only: the scenarios reach these through `super::*`; their production
// readers moved to `wow-world-character` (#1363 slices 8d and 8e) and `-application` (13c).
#[cfg(test)]
use {
    wow_constants::character::RESPONSE_SUCCESS_LIKE_CPP,
    wow_core::{Position, guid::HighGuid},
    wow_packet::packets::update::*,
    wow_packet::packets::character::*,
    wow_world_character::GOSSIP_OPTION_NPC_TRAINER_LIKE_CPP,
    wow_world_character::character_login_support::*,
    wow_world_core::corpse_load::MapCorpseLoadOutcomeLikeCpp,
};
// Test-only: its production reader moved to `wow-world-application` (#1363 slice 13c).
#[cfg(test)]
pub(crate) use wow_world_character::character_creation::default_display_id;

// ── Handler registration ────────────────────────────────────────────

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirectInventoryPositionUpdateLikeCpp {
    slot: u8,
    item_db_guid: u64,
}

use wow_world_application::{self as application, InventorySwapTargetLikeCpp};
// The StorageMove vocabulary moved to its application owner (#1263 F4); these
// re-exports keep the handler tree's existing paths resolving unchanged.
pub(crate) use wow_world_application::{
    InventoryStorageQuestChecksLikeCpp, InventoryStorageTargetLikeCpp,
};
// Test-only: the StorageMove free helpers moved to `wow-world-application`
// (#1263 F4) and their production callers are that owner's own body.
#[cfg(test)]
pub(crate) use wow_world_application::bank_store_item_added_quest_count_like_cpp;

#[cfg(test)]
fn plan_direct_inventory_swap_persistence_like_cpp(
    src: u8,
    dst: u8,
    src_item: Option<&InventoryItem>,
    dst_item: Option<&InventoryItem>,
) -> Vec<DirectInventoryPositionUpdateLikeCpp> {
    let mut updates = Vec::with_capacity(2);
    if let Some(item) = src_item {
        updates.push(DirectInventoryPositionUpdateLikeCpp {
            slot: dst,
            item_db_guid: item.db_guid,
        });
    }
    if let Some(item) = dst_item {
        updates.push(DirectInventoryPositionUpdateLikeCpp {
            slot: src,
            item_db_guid: item.db_guid,
        });
    }
    updates
}

const QUEST_GIVER_STATUS_TRACKED_QUERY_MAX_GUIDS_LIKE_CPP: u32 = 1000;
// Test-only since #1363 slice 8d (the rename result uses the character crate's own).
#[cfg(test)]
const CHAR_CREATE_ERROR_LIKE_CPP: u8 = 25;
// Test-only: their production readers moved to `wow-world-character` (#1263 F5, #1363 A5).
#[cfg(test)]
pub(crate) use wow_constants::character::{
    CHAR_NAME_INVALID_CHARACTER_LIKE_CPP, CHAR_NAME_NO_NAME_LIKE_CPP, CHAR_NAME_TOO_LONG_LIKE_CPP,
    CHAR_NAME_TOO_SHORT_LIKE_CPP,
};

#[cfg(test)]
use wow_packet::packets::{gossip::*, misc::*, query::*, spell::SpellCastVisual};

use crate::session::{InventoryItem, WorldSession};

// Test-only (#1363 slice 8c): the production readers of these names moved to
// `wow-world-inventory` with the item handler bodies; the scenarios still use them.
#[cfg(test)]
use wow_entities::{INVENTORY_SLOT_BAG_0, NULL_BAG, NULL_SLOT, SwapItemPreflightResult};
#[cfg(test)]
use wow_packet::packets::item::*;
#[cfg(test)]
use wow_world_inventory::{
    DestroyQuestItemLikeCpp, InventoryEquipChildPlanLikeCpp,
    autostore_bank_target_like_cpp,
};

#[cfg(test)]
#[path = "../../../unit_tests/handlers/character_vendor_atomicity_tests.rs"]
mod vendor_atomicity_tests;

#[cfg(test)]
#[path = "../../../unit_tests/handlers/character_tests.rs"]
pub(crate) mod tests;
