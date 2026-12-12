//! Player modules.
//!
//! Grouped from the player_* siblings under #697; each module keeps its
//! items and its re-exported names.

#[cfg(test)]
#[path = "../../unit_tests/player/inventory_persistence_test_fixture.rs"]
pub mod inventory_persistence_test_fixture;
#[cfg(test)]
pub mod lifecycle_contract;
pub mod quest_persistence_projection;
#[cfg(test)]
#[path = "../../unit_tests/player/quest_persistence_test_fixture.rs"]
pub mod quest_persistence_test_fixture;
