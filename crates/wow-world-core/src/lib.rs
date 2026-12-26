//! Session-independent world owners shared by `wow-world` and its tests.

pub mod account_mute_registry;
pub mod auction;
pub mod auction_expiry;
pub mod battle_pet_account;
pub mod canonical_player_access;
pub mod catalogs;
pub mod channel_persistence;
pub mod combat_res_probe;
pub mod corpse_load;
pub mod creature_movement;
pub mod creature_projection;
pub mod creature_respawn;
#[cfg(test)]
#[path = "../unit_tests/creature_runtime_tests.rs"]
mod creature_runtime_tests;
pub mod entity_update_bridge;
pub mod game_event_runtime_bridge;
pub mod loot_persistence;
pub mod pathfinder;
pub mod phasing;
mod player;
#[path = "session/directory.rs"]
pub mod player_directory;
#[cfg(test)]
#[path = "../unit_tests/admission_and_mmap_tests.rs"]
mod admission_and_mmap_tests;
#[cfg(test)]
#[path = "../unit_tests/player_registry_tests.rs"]
mod player_registry_tests;
pub mod runtime_plan;
pub mod session;
pub mod session_policy;
pub mod support_mgr;
pub mod terrain;
pub mod terrain_full_status;
