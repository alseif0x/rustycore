// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for `hotfixes.broadcast_text` and `hotfixes.broadcast_text_locale`
//! (`HotfixDatabase.cpp:274-279`).

use std::sync::Arc;

use anyhow::{Context, Result};
use wow_persistence::{
    BroadcastTextHotfixLoadOutcomeLikeCpp, BroadcastTextHotfixPersistencePortLikeCpp,
    BroadcastTextHotfixRowLikeCpp, BroadcastTextLocaleHotfixLoadOutcomeLikeCpp,
    BroadcastTextLocaleHotfixRowLikeCpp, PersistenceFutureLikeCpp,
};

use crate::{HotfixDatabase, HotfixStatements, SqlResult};

fn read_integer_checked_like_cpp(
    result: &SqlResult,
    column: usize,
    field: &'static str,
) -> Result<i128> {
    result
        .try_read::<i64>(column)
        .map(i128::from)
        .or_else(|| result.try_read::<u64>(column).map(i128::from))
        .or_else(|| result.try_read::<i32>(column).map(i128::from))
        .or_else(|| result.try_read::<u32>(column).map(i128::from))
        .or_else(|| result.try_read::<i16>(column).map(i128::from))
        .or_else(|| result.try_read::<u16>(column).map(i128::from))
        .or_else(|| result.try_read::<i8>(column).map(i128::from))
        .or_else(|| result.try_read::<u8>(column).map(i128::from))
        .with_context(|| format!("missing or non-integer {field} SQL column {column}"))
}

fn integer_field_like_cpp<T>(value: i128, field: &'static str) -> Result<T>
where
    T: TryFrom<i128>,
{
    T::try_from(value).map_err(|_| anyhow::anyhow!("{field} SQL value {value} is out of range"))
}

fn string_field_like_cpp(result: &SqlResult, column: usize, field: &'static str) -> Result<String> {
    result
        .try_read::<Option<String>>(column)
        .with_context(|| format!("missing or non-string {field} SQL column {column}"))
        .map(Option::unwrap_or_default)
}

fn broadcast_text_row_like_cpp(result: &SqlResult) -> Result<BroadcastTextHotfixRowLikeCpp> {
    Ok(BroadcastTextHotfixRowLikeCpp {
        text: string_field_like_cpp(result, 0, "BroadcastText.Text")?,
        text1: string_field_like_cpp(result, 1, "BroadcastText.Text1")?,
        id: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 2, "BroadcastText.ID")?,
            "BroadcastText.ID",
        )?,
        language_id: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 3, "BroadcastText.LanguageID")?,
            "BroadcastText.LanguageID",
        )?,
        condition_id: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 4, "BroadcastText.ConditionID")?,
            "BroadcastText.ConditionID",
        )?,
        emotes_id: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 5, "BroadcastText.EmotesID")?,
            "BroadcastText.EmotesID",
        )?,
        flags: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 6, "BroadcastText.Flags")?,
            "BroadcastText.Flags",
        )?,
        chat_bubble_duration_ms: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 7, "BroadcastText.ChatBubbleDurationMs")?,
            "BroadcastText.ChatBubbleDurationMs",
        )?,
        voice_over_priority_id: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 8, "BroadcastText.VoiceOverPriorityID")?,
            "BroadcastText.VoiceOverPriorityID",
        )?,
        sound_kit_id: [
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 9, "BroadcastText.SoundKitID1")?,
                "BroadcastText.SoundKitID1",
            )?,
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 10, "BroadcastText.SoundKitID2")?,
                "BroadcastText.SoundKitID2",
            )?,
        ],
        emote_id: [
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 11, "BroadcastText.EmoteID1")?,
                "BroadcastText.EmoteID1",
            )?,
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 12, "BroadcastText.EmoteID2")?,
                "BroadcastText.EmoteID2",
            )?,
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 13, "BroadcastText.EmoteID3")?,
                "BroadcastText.EmoteID3",
            )?,
        ],
        emote_delay: [
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 14, "BroadcastText.EmoteDelay1")?,
                "BroadcastText.EmoteDelay1",
            )?,
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 15, "BroadcastText.EmoteDelay2")?,
                "BroadcastText.EmoteDelay2",
            )?,
            integer_field_like_cpp(
                read_integer_checked_like_cpp(result, 16, "BroadcastText.EmoteDelay3")?,
                "BroadcastText.EmoteDelay3",
            )?,
        ],
    })
}

fn broadcast_text_locale_row_like_cpp(
    result: &SqlResult,
) -> Result<BroadcastTextLocaleHotfixRowLikeCpp> {
    Ok(BroadcastTextLocaleHotfixRowLikeCpp {
        id: integer_field_like_cpp(
            read_integer_checked_like_cpp(result, 0, "BroadcastTextLocale.ID")?,
            "BroadcastTextLocale.ID",
        )?,
        text_lang: string_field_like_cpp(result, 1, "BroadcastTextLocale.Text_lang")?,
        text1_lang: string_field_like_cpp(result, 2, "BroadcastTextLocale.Text1_lang")?,
    })
}

pub struct MariaDbBroadcastTextHotfixPersistenceAdapterLikeCpp {
    hotfix_db: Arc<HotfixDatabase>,
}

impl MariaDbBroadcastTextHotfixPersistenceAdapterLikeCpp {
    pub fn new(hotfix_db: Arc<HotfixDatabase>) -> Self {
        Self { hotfix_db }
    }
}

impl BroadcastTextHotfixPersistencePortLikeCpp
    for MariaDbBroadcastTextHotfixPersistenceAdapterLikeCpp
{
    fn load_broadcast_text_hotfix_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, BroadcastTextHotfixLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let result = async {
                let mut rows = self
                    .hotfix_db
                    .query(&self.hotfix_db.prepare(HotfixStatements::SEL_BROADCAST_TEXT))
                    .await?;
                let mut decoded = Vec::with_capacity(rows.count());
                if rows.is_empty() {
                    return Ok::<_, anyhow::Error>(decoded);
                }
                loop {
                    decoded.push(broadcast_text_row_like_cpp(&rows)?);
                    if !rows.next_row() {
                        break;
                    }
                }
                Ok(decoded)
            }
            .await;

            match result {
                Ok(rows) => BroadcastTextHotfixLoadOutcomeLikeCpp::Loaded(rows),
                Err(error) => BroadcastTextHotfixLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_broadcast_text_locale_hotfix_rows_like_cpp<'a>(
        &'a self,
        locale: &'a str,
    ) -> PersistenceFutureLikeCpp<'a, BroadcastTextLocaleHotfixLoadOutcomeLikeCpp> {
        Box::pin(async move {
            let result = async {
                let mut stmt = self
                    .hotfix_db
                    .prepare(HotfixStatements::SEL_BROADCAST_TEXT_LOCALE);
                stmt.set_string(0, locale);
                let mut rows = self.hotfix_db.query(&stmt).await?;
                let mut decoded = Vec::with_capacity(rows.count());
                if rows.is_empty() {
                    return Ok::<_, anyhow::Error>(decoded);
                }
                loop {
                    decoded.push(broadcast_text_locale_row_like_cpp(&rows)?);
                    if !rows.next_row() {
                        break;
                    }
                }
                Ok(decoded)
            }
            .await;

            match result {
                Ok(rows) => BroadcastTextLocaleHotfixLoadOutcomeLikeCpp::Loaded(rows),
                Err(error) => BroadcastTextLocaleHotfixLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }
}
