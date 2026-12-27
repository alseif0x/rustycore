// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Persistence port for the C++ `HOTFIX_SEL_BROADCAST_TEXT` and
//! `HOTFIX_SEL_BROADCAST_TEXT_LOCALE` hotfix tables (`HotfixDatabase.cpp:274-279`).

use crate::PersistenceFutureLikeCpp;

/// One row from `hotfixes.broadcast_text` (`HOTFIX_SEL_BROADCAST_TEXT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastTextHotfixRowLikeCpp {
    pub id: u32,
    pub text: String,
    pub text1: String,
    pub language_id: i32,
    pub condition_id: i32,
    pub emotes_id: u16,
    pub flags: u8,
    pub chat_bubble_duration_ms: u32,
    pub voice_over_priority_id: i32,
    pub sound_kit_id: [u32; 2],
    pub emote_id: [u16; 3],
    pub emote_delay: [u16; 3],
}

/// One row from `hotfixes.broadcast_text_locale` for a single locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastTextLocaleHotfixRowLikeCpp {
    pub id: u32,
    pub text_lang: String,
    pub text1_lang: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BroadcastTextHotfixLoadOutcomeLikeCpp {
    Loaded(Vec<BroadcastTextHotfixRowLikeCpp>),
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BroadcastTextLocaleHotfixLoadOutcomeLikeCpp {
    Loaded(Vec<BroadcastTextLocaleHotfixRowLikeCpp>),
    Failed { reason: String },
}

pub trait BroadcastTextHotfixPersistencePortLikeCpp: Send + Sync {
    fn load_broadcast_text_hotfix_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, BroadcastTextHotfixLoadOutcomeLikeCpp>;

    fn load_broadcast_text_locale_hotfix_rows_like_cpp<'a>(
        &'a self,
        locale: &'a str,
    ) -> PersistenceFutureLikeCpp<'a, BroadcastTextLocaleHotfixLoadOutcomeLikeCpp>;
}
