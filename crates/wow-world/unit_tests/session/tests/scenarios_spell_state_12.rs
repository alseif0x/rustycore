//! Session scenarios exercising spell-state and effect responsibilities.
//!
//! Split out of `session_tests.rs` under #626. Focused children group player
//! power effects, extra attacks, inebriation, reputation, and creature powers.
//! Session-free spell positivity test moved to `wow-world-spell` under #1441 T1.

use super::*;

#[path = "scenarios_spell_state_12/creature_power_effects.rs"]
mod creature_power_effects;
#[path = "scenarios_spell_state_12/extra_attacks.rs"]
mod extra_attacks;
#[path = "scenarios_spell_state_12/inebriate.rs"]
mod inebriate;
#[path = "scenarios_spell_state_12/player_power_effects.rs"]
mod player_power_effects;
#[path = "scenarios_spell_state_12/reputation.rs"]
mod reputation;
