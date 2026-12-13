//! Represented world-entity (creature and gameobject) responsibility, separated from the
//! Session root under #599. Each submodule owns one complete operation
//! group; the canonical owners keep authority over the state they touch.

use super::*;
mod aggro;
mod creature_kill;
mod creature_publication;
mod creature_query;
mod gameobject;
mod gameobject_query;
mod gameobject_state;
mod spell_click;
