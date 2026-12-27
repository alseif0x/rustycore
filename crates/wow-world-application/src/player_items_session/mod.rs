// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Player-item operations moved from the World `session/player_items/**` and
//! `handlers/character/items/host.rs` (#1363 slice 12b1b).
//!
//! C++ anchors stay on each body. The context builders and the operations that
//! run them take the World session's disjoint fields through
//! [`crate::TrainerSessionHostLikeCpp::split_trainer_mut`] (the general field
//! split slice 12a introduced; the same borrows the World bodies took), and
//! the former World `cfg!(test)` argument is
//! [`crate::TrainerSessionHostLikeCpp::world_test_consumer_like_cpp`]. The
//! planning functions read the session's condition projection through
//! [`wow_world_quest::QuestSessionHostLikeCpp::player_condition_projection_cx_like_cpp`],
//! the same World construction the bodies called before the move.

mod builders;
mod committed;
mod live_item_auras;
mod loaded_item_mods;
mod planning;

pub use builders::{
    apply_inventory_item_remove_side_effects_like_cpp,
    apply_inventory_item_store_side_effects_like_cpp,
    execute_inventory_equip_to_empty_raw_like_cpp, publish_inventory_position_changes_like_cpp,
};
pub use committed::{
    apply_committed_inventory_item_relocation_like_cpp,
    apply_committed_inventory_item_removal_like_cpp, apply_committed_inventory_item_swap_like_cpp,
};
pub use live_item_auras::{
    apply_combat_durability_wear_for_slot_like_cpp, handle_auto_equip_item_and_sync_auras_like_cpp,
    handle_auto_equip_item_slot_and_sync_auras_like_cpp,
    handle_auto_store_bag_item_and_sync_auras_like_cpp,
    handle_autobank_item_and_sync_auras_like_cpp,
    handle_autostore_bank_item_and_sync_auras_like_cpp,
    handle_destroy_item_and_sync_auras_like_cpp, handle_repair_item_and_sync_auras_like_cpp,
    handle_swap_inv_item_and_sync_auras_like_cpp, handle_swap_item_and_sync_auras_like_cpp,
    on_player_direct_damage_taken_like_cpp, roll_combat_durability_wear_like_cpp,
    snapshot_equipped_items_like_cpp, strip_removed_or_broken_equipped_item_auras_like_cpp,
    sync_live_equipped_item_auras_and_sets_like_cpp,
};
pub(crate) use loaded_item_mods::session_aura_application_cx_like_cpp;
pub use loaded_item_mods::{
    LoadedItemModsHostLikeCpp, apply_initial_loaded_item_mods_like_cpp,
    apply_loaded_equipped_item_enchantments_like_cpp,
    apply_represented_item_bonus_action_state_like_cpp,
};
pub use planning::{
    plan_bank_existing_inventory_item_at_like_cpp, plan_equip_existing_inventory_item_like_cpp,
    plan_store_existing_inventory_item_at_like_cpp, plan_store_new_direct_inventory_item,
    plan_store_new_direct_inventory_item_at,
    plan_store_new_direct_inventory_item_with_overlays_like_cpp,
    validate_inventory_swap_target_like_cpp,
};
