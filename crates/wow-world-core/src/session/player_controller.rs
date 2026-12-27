// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Lightweight session-bound player identity/location snapshot controller.

use wow_core::{ObjectGuid, Position};

#[derive(Debug, Clone)]
pub struct SessionPlayerController {
    pub guid: ObjectGuid,
    pub name: String,
    pub position: Position,
    pub map_id: u16,
    pub race: u8,
    pub class: u8,
    pub level: u8,
    pub gender: u8,
}

impl SessionPlayerController {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        guid: ObjectGuid,
        name: String,
        position: Position,
        map_id: u16,
        race: u8,
        class: u8,
        level: u8,
        gender: u8,
    ) -> Self {
        Self {
            guid,
            name,
            position,
            map_id,
            race,
            class,
            level,
            gender,
        }
    }

    pub fn guid(&self) -> ObjectGuid {
        self.guid
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn position(&self) -> Position {
        self.position
    }

    pub fn map_id(&self) -> u16 {
        self.map_id
    }

    pub fn race(&self) -> u8 {
        self.race
    }

    pub fn class(&self) -> u8 {
        self.class
    }

    pub fn level(&self) -> u8 {
        self.level
    }

    pub fn gender(&self) -> u8 {
        self.gender
    }
}
