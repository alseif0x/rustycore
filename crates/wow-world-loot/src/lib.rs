//! Loot state and value contracts owned by the world-session application boundary.

mod contracts;
mod hub_access;
mod random_properties;
mod response;
mod roll_values;
mod state;
pub mod storage_plans;
#[cfg(test)]
#[path = "../unit_tests/loot_response_and_roll_tests.rs"]
mod loot_response_and_roll_tests;

#[cfg(any(test, feature = "test-fixtures"))]
pub use contracts::RepresentedLootRollCriteriaEvent;
pub use hub_access::{LootHubAccessLikeCpp, LootHubRefArgLikeCpp};
pub use contracts::{
    GUILD_NEWS_ITEM_LOOTED_LIKE_CPP, ITEM_QUALITY_EPIC_LIKE_CPP,
    LOOT_SLOT_TYPE_ALLOW_LOOT_LIKE_CPP, LOOT_SLOT_TYPE_LOCKED_LIKE_CPP,
    LOOT_SLOT_TYPE_ROLL_ONGOING_LIKE_CPP, LootStoreRandomProperties, MIN_NEWS_ITEM_LEVEL_LIKE_CPP,
    RepresentedCreatureLootStateLikeCpp, RepresentedGuildNewsItemLootedEvent,
    RepresentedLootRollState, RepresentedStoreLootItemCriteriaEvent,
    loot_roll_broadcast_item_like_cpp, should_emit_guild_news_item_looted_like_cpp,
};
pub use random_properties::loot_store_data_can_stack_with_item;
pub use response::{loot_type_for_client_like_cpp, represented_loot_response_items_like_cpp};
pub use roll_values::{
    LOOT_ROLL_TIMEOUT_MS_LIKE_CPP, connected_roll_looters_like_cpp, loot_item_context,
    represented_max_enchanting_skill_like_cpp, start_loot_roll_packet_like_cpp,
};
pub use state::LootState;
