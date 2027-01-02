//! Session-independent world owners shared by `wow-world` and its tests.

pub mod account_mute_registry;
#[cfg(test)]
#[path = "../unit_tests/admission_and_mmap_tests.rs"]
mod admission_and_mmap_tests;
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
pub mod game_event_db_writer;
pub mod game_event_runtime_bridge;
pub mod loot_persistence;
pub mod pathfinder;
pub mod phasing;
mod player;
#[path = "session/directory.rs"]
pub mod player_directory;
#[cfg(test)]
#[path = "../unit_tests/player_registry_tests.rs"]
mod player_registry_tests;
pub mod runtime_plan;
pub mod session;
pub mod session_policy;
pub mod support_mgr;
pub mod terrain;
pub mod terrain_full_status;
pub mod world_ops_runtime;

pub use world_ops_runtime::{
    RESTART_EXIT_CODE_LIKE_CPP, SERVER_MSG_RESTART_CANCELLED_LIKE_CPP,
    SERVER_MSG_RESTART_TIME_LIKE_CPP, SERVER_MSG_SHUTDOWN_CANCELLED_LIKE_CPP,
    SERVER_MSG_SHUTDOWN_TIME_LIKE_CPP, SERVER_MSG_STRING_LIKE_CPP, SHUTDOWN_EXIT_CODE_LIKE_CPP,
    SHUTDOWN_MASK_FORCE_LIKE_CPP, SHUTDOWN_MASK_IDLE_LIKE_CPP, SHUTDOWN_MASK_RESTART_LIKE_CPP,
    ShutdownAnnouncementLikeCpp, ShutdownTickOutcomeLikeCpp, WorldOperationsControlLikeCpp,
    WorldOpsScheduleConfigLikeCpp, WorldOpsStatusSnapshotLikeCpp, format_shutdown_time_like_cpp,
    global_world_ops_control_like_cpp, should_announce_shutdown_timer_like_cpp,
};
