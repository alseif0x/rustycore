// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Composition boundary for the effective `BroadcastText.db2` + `hotfixes.broadcast_text`
//! and `hotfixes.broadcast_text_locale` authorities (`DB2Stores.cpp:660`,
//! `HotfixDatabase.cpp:274-279`).

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Result, bail};
use tracing::info;
use wow_persistence::{
    BroadcastTextHotfixLoadOutcomeLikeCpp, BroadcastTextHotfixPersistencePortLikeCpp,
    BroadcastTextHotfixRowLikeCpp, BroadcastTextLocaleHotfixLoadOutcomeLikeCpp,
};

fn broadcast_text_entry_like_cpp(
    row: BroadcastTextHotfixRowLikeCpp,
) -> wow_data::BroadcastTextEntry {
    wow_data::BroadcastTextEntry {
        id: row.id,
        text: row.text,
        text1: row.text1,
        language_id: row.language_id,
        condition_id: row.condition_id,
        emotes_id: row.emotes_id,
        flags: row.flags,
        chat_bubble_duration_ms: row.chat_bubble_duration_ms,
        voice_over_priority_id: row.voice_over_priority_id,
        sound_kit_id: row.sound_kit_id,
        emote_id: row.emote_id,
        emote_delay: row.emote_delay,
    }
}

fn discover_sibling_locales_like_cpp(data_dir: &str, default_locale: &str) -> Vec<String> {
    let mut locales = BTreeSet::new();
    for subdir in ["dbc", "db2"] {
        let root = Path::new(data_dir).join(subdir);
        let Ok(read_dir) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(loc_name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if loc_name.eq_ignore_ascii_case(default_locale) {
                continue;
            }
            locales.insert(loc_name.to_owned());
        }
    }
    locales.into_iter().collect()
}

/// Load `BroadcastText.db2` and overlay `hotfixes.broadcast_text` (`HOTFIX_SEL_BROADCAST_TEXT`).
pub async fn load_broadcast_text_like_cpp(
    data_dir: &str,
    locale: &str,
    persistence: &dyn BroadcastTextHotfixPersistencePortLikeCpp,
) -> Result<wow_data::BroadcastTextStore> {
    let mut store = wow_data::BroadcastTextStore::load(data_dir, locale)
        .unwrap_or_else(|_| wow_data::BroadcastTextStore::from_entries([]));
    let rows = match persistence.load_broadcast_text_hotfix_rows_like_cpp().await {
        BroadcastTextHotfixLoadOutcomeLikeCpp::Loaded(rows) => rows,
        BroadcastTextHotfixLoadOutcomeLikeCpp::Failed { reason } => bail!(reason),
    };
    let count =
        store.apply_hotfix_entries_like_cpp(rows.into_iter().map(broadcast_text_entry_like_cpp));
    if count != 0 {
        info!(
            "Loaded {count} BroadcastText hotfix rows (effective store size: {})",
            store.len()
        );
    }
    Ok(store)
}

/// Load sibling-locale `BroadcastText.db2` entries and overlay `hotfixes.broadcast_text_locale`
/// for each installed non-default locale directory (matching C++ `availableDbcLocales`).
pub async fn load_broadcast_text_locales_like_cpp(
    data_dir: &str,
    default_locale: &str,
    persistence: &dyn BroadcastTextHotfixPersistencePortLikeCpp,
) -> Result<wow_data::BroadcastTextLocaleStoreLikeCpp> {
    let mut store = wow_data::BroadcastTextLocaleStoreLikeCpp::load_from_data_dir_like_cpp(
        data_dir,
        default_locale,
    );
    let locales = discover_sibling_locales_like_cpp(data_dir, default_locale);
    let mut total = 0usize;
    for loc in locales {
        let rows = match persistence
            .load_broadcast_text_locale_hotfix_rows_like_cpp(&loc)
            .await
        {
            BroadcastTextLocaleHotfixLoadOutcomeLikeCpp::Loaded(rows) => rows,
            BroadcastTextLocaleHotfixLoadOutcomeLikeCpp::Failed { reason } => bail!(reason),
        };
        for row in rows {
            store.insert_entry_like_cpp(row.id, &loc, row.text_lang, row.text1_lang);
            total += 1;
        }
    }
    if total != 0 {
        info!("Loaded {total} BroadcastText locale hotfix rows");
    }
    Ok(store)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_persistence::{BroadcastTextLocaleHotfixRowLikeCpp, PersistenceFutureLikeCpp};

    struct StubPort {
        base: BroadcastTextHotfixLoadOutcomeLikeCpp,
        locales: Vec<BroadcastTextLocaleHotfixRowLikeCpp>,
    }

    impl BroadcastTextHotfixPersistencePortLikeCpp for StubPort {
        fn load_broadcast_text_hotfix_rows_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, BroadcastTextHotfixLoadOutcomeLikeCpp> {
            Box::pin(async { self.base.clone() })
        }

        fn load_broadcast_text_locale_hotfix_rows_like_cpp<'a>(
            &'a self,
            _locale: &'a str,
        ) -> PersistenceFutureLikeCpp<'a, BroadcastTextLocaleHotfixLoadOutcomeLikeCpp> {
            Box::pin(async {
                BroadcastTextLocaleHotfixLoadOutcomeLikeCpp::Loaded(self.locales.clone())
            })
        }
    }

    #[tokio::test]
    async fn hotfix_rows_overlay_empty_db2_store_like_cpp() {
        let port = StubPort {
            base: BroadcastTextHotfixLoadOutcomeLikeCpp::Loaded(vec![
                BroadcastTextHotfixRowLikeCpp {
                    id: 30361,
                    text: "Greetings, $c.".into(),
                    text1: "Greetings, $c.".into(),
                    language_id: 0,
                    condition_id: 0,
                    emotes_id: 0,
                    flags: 0,
                    chat_bubble_duration_ms: 0,
                    voice_over_priority_id: 0,
                    sound_kit_id: [0, 0],
                    emote_id: [0, 0, 0],
                    emote_delay: [0, 0, 0],
                },
            ]),
            locales: Vec::new(),
        };
        let store = load_broadcast_text_like_cpp("/nonexistent", "enUS", &port)
            .await
            .expect("hotfix overlay succeeds even without DB2 file");
        let entry = store.get(30361).expect("row 30361 present");
        assert_eq!(entry.text, "Greetings, $c.");
    }
}
