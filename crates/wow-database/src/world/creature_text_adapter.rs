// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB world loader for `creature_text`, `creature_text_locale`, and
//! creature `smart_scripts` `SMART_ACTION_TALK` bindings (#27).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Texts/CreatureTextMgr.cpp:43-171` (`LoadCreatureTexts`, `LoadCreatureTextLocales`)
//! - `AI/SmartScripts/SmartScriptMgr.cpp` (`WORLD_SEL_SMART_SCRIPTS`)

use anyhow::Result;

use crate::field_like_cpp::FieldRowLikeCpp;
use crate::result::collect_rows_like_cpp;
use crate::{WorldDatabase, WorldStatements};

/// Raw decoded row from `world.creature_text`.
#[derive(Debug, Clone, PartialEq)]
pub struct CreatureTextDbRowLikeCpp {
    pub creature_id: u32,
    pub group_id: u8,
    pub id: u8,
    pub text: String,
    pub chat_type: u8,
    pub language: i8,
    pub probability: f32,
    pub emote: u32,
    pub duration: u32,
    pub sound: u32,
    pub sound_play_type: u8,
    pub broadcast_text_id: i32,
    pub text_range: u8,
}

/// Raw decoded row from `world.creature_text_locale`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatureTextLocaleDbRowLikeCpp {
    pub creature_id: u32,
    pub group_id: u8,
    pub id: u8,
    pub locale: String,
    pub text: String,
}

/// Raw decoded creature `SMART_ACTION_TALK` row from `world.smart_scripts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartTalkDbRowLikeCpp {
    pub entry_or_guid: i64,
    pub event_type: u8,
    pub event_chance: u8,
    pub event_flags: u32,
    pub text_group: u8,
    pub use_talk_target: bool,
}

/// Execute C++ `WORLD_SEL_CREATURE_TEXT` (`CreatureTextMgr::LoadCreatureTexts`)
/// and `creature_text_locale` (`CreatureTextMgr::LoadCreatureTextLocales`).
pub async fn load_creature_text_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<(
    Vec<CreatureTextDbRowLikeCpp>,
    Vec<CreatureTextLocaleDbRowLikeCpp>,
)> {
    let stmt = world_db.prepare(WorldStatements::SEL_CREATURE_TEXT);
    let result = world_db.query(&stmt).await?;
    let rows = collect_rows_like_cpp(result, "creature_text", |row| {
        Ok(CreatureTextDbRowLikeCpp {
            creature_id: row.get_like_cpp(0, "creature_text.CreatureID")?,
            group_id: row.get_like_cpp(1, "creature_text.GroupID")?,
            id: row.get_like_cpp(2, "creature_text.ID")?,
            text: row
                .get_string_like_cpp(3, "creature_text.Text")
                .unwrap_or_default(),
            chat_type: row.get_like_cpp(4, "creature_text.Type")?,
            language: row.get_like_cpp(5, "creature_text.Language")?,
            probability: row.get_like_cpp(6, "creature_text.Probability")?,
            emote: row.get_like_cpp(7, "creature_text.Emote")?,
            duration: row.get_like_cpp(8, "creature_text.Duration")?,
            sound: row.get_like_cpp(9, "creature_text.Sound")?,
            sound_play_type: row.get_like_cpp(10, "creature_text.SoundPlayType")?,
            broadcast_text_id: row.get_like_cpp(11, "creature_text.BroadcastTextId")?,
            text_range: row.get_like_cpp(12, "creature_text.TextRange")?,
        })
    })?;

    let locale_rows = match world_db
        .direct_query("SELECT CreatureID, GroupID, ID, Locale, Text FROM creature_text_locale")
        .await
    {
        Ok(res) => collect_rows_like_cpp(res, "creature_text_locale", |row| {
            Ok(CreatureTextLocaleDbRowLikeCpp {
                creature_id: row.get_like_cpp(0, "creature_text_locale.CreatureID")?,
                group_id: row.get_like_cpp(1, "creature_text_locale.GroupID")?,
                id: row.get_like_cpp(2, "creature_text_locale.ID")?,
                locale: row
                    .get_string_like_cpp(3, "creature_text_locale.Locale")
                    .unwrap_or_default(),
                text: row
                    .get_string_like_cpp(4, "creature_text_locale.Text")
                    .unwrap_or_default(),
            })
        })
        .unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    Ok((rows, locale_rows))
}

/// Execute C++ `WORLD_SEL_SMART_SCRIPTS` and extract creature `SMART_ACTION_TALK`
/// rows (`source_type == 0`, `action_type == 1`).
pub async fn load_smart_talk_rows_like_cpp(
    world_db: &WorldDatabase,
) -> Result<Vec<SmartTalkDbRowLikeCpp>> {
    const SMART_SCRIPT_TYPE_CREATURE: u8 = 0;
    const SMART_ACTION_TALK: u8 = 1;

    let stmt = world_db.prepare(WorldStatements::SEL_SMART_SCRIPTS);
    let result = world_db.query(&stmt).await?;
    let bindings = collect_rows_like_cpp(result, "smart_scripts", |row| {
        let source_type: u8 = row.get_like_cpp(1, "smart_scripts.source_type")?;
        let action_type: u8 = row.get_like_cpp(15, "smart_scripts.action_type")?;
        if source_type != SMART_SCRIPT_TYPE_CREATURE || action_type != SMART_ACTION_TALK {
            return Ok(None);
        }
        let text_group: u32 = row.get_like_cpp(16, "smart_scripts.action_param1")?;
        let use_talk_target: u32 = row.get_like_cpp(18, "smart_scripts.action_param3")?;
        Ok(Some(SmartTalkDbRowLikeCpp {
            entry_or_guid: row.get_like_cpp(0, "smart_scripts.entryorguid")?,
            event_type: row.get_like_cpp(5, "smart_scripts.event_type")?,
            event_chance: row.get_like_cpp(7, "smart_scripts.event_chance")?,
            event_flags: row.get_like_cpp(8, "smart_scripts.event_flags")?,
            text_group: text_group.min(u32::from(u8::MAX)) as u8,
            use_talk_target: use_talk_target != 0,
        }))
    })?;

    Ok(bindings.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use crate::{StatementDef, WorldStatements};

    #[test]
    fn creature_text_and_smart_scripts_statements_match_cpp_columns() {
        let sql = WorldStatements::SEL_CREATURE_TEXT.sql();
        assert!(sql.contains("CreatureID"));
        assert!(sql.contains("BroadcastTextId"));
        assert!(sql.contains("TextRange"));
        let smart_sql = WorldStatements::SEL_SMART_SCRIPTS.sql();
        assert!(smart_sql.contains("smart_scripts"));
        assert!(smart_sql.contains("action_param1"));
    }
}
