//! Represented aura and spell-state responsibility, separated from the
//! Session root under #601. Each submodule owns one complete operation
//! group; the canonical owners keep authority over the state they touch.

use super::*;

mod acquisition;
mod aura;
mod aura_application;
mod aura_host;
mod aura_publication;
mod cast;
mod catalog;
mod cooldown;

mod spell;
mod spell_click_host;
mod spell_publication;
mod spellbook;
mod spellbook_host;
