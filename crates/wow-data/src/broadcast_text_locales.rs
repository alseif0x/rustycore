// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Per-locale `BroadcastText.db2` overlay and exact C++ 3.4.3
//! `DB2Manager::GetBroadcastTextValue` (`DB2Stores.cpp:1812-1826`) resolver (`L15`/`L18`/`#48`).

use std::collections::HashMap;
use std::path::Path;

use crate::BroadcastTextStore;

/// C++ `Gender` (`SharedDefines.h:62-67`).
const GENDER_FEMALE_LIKE_CPP: u8 = 1;
const GENDER_NONE_LIKE_CPP: u8 = 2;

/// Multi-locale `BroadcastText.db2` text table keyed by `(broadcast_text_id, ascii_lower_locale)`.
#[derive(Debug, Clone, Default)]
pub struct BroadcastTextLocaleStoreLikeCpp {
    entries: HashMap<(u32, String), (String, String)>,
}

impl BroadcastTextLocaleStoreLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_entry_like_cpp(
        &mut self,
        broadcast_text_id: u32,
        locale: &str,
        text: String,
        text1: String,
    ) {
        if text.is_empty() && text1.is_empty() {
            return;
        }
        self.entries.insert(
            (broadcast_text_id, locale.to_ascii_lowercase()),
            (text, text1),
        );
    }

    #[must_use]
    pub fn get_like_cpp(&self, broadcast_text_id: u32, locale: &str) -> Option<(&str, &str)> {
        self.entries
            .get(&(broadcast_text_id, locale.to_ascii_lowercase()))
            .map(|(t, t1)| (t.as_str(), t1.as_str()))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Scan `data_dir/{dbc,db2}/<locale>/BroadcastText.db2` sibling directories (skipping
    /// `default_locale`) to populate localized `BroadcastText` strings at startup without
    /// duplicating DB2 parsing.
    #[must_use]
    pub fn load_from_data_dir_like_cpp(data_dir: &str, default_locale: &str) -> Self {
        let mut store = Self::new();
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
                if !path.join("BroadcastText.db2").is_file() {
                    continue;
                }
                if let Ok(loaded) = BroadcastTextStore::load(data_dir, loc_name) {
                    let loc_lower = loc_name.to_ascii_lowercase();
                    for row in loaded.entries() {
                        if !row.text.is_empty() || !row.text1.is_empty() {
                            store
                                .entries
                                .entry((row.id, loc_lower.clone()))
                                .or_insert_with(|| (row.text.clone(), row.text1.clone()));
                        }
                    }
                }
            }
        }
        store
    }
}

/// Exact C++ 3.4.3 `DB2Manager::GetBroadcastTextValue` (`DB2Stores.cpp:1812-1826`):
/// - When `(gender == GENDER_FEMALE || gender == GENDER_NONE)` and default `text1` is non-empty,
///   returns localized `text1` if non-empty, else default `text1`.
/// - Otherwise returns localized `text` if non-empty, else default `text` (falling back to
///   default `text1` only when default `text` is empty and no localized `text` matched).
#[must_use]
pub fn resolve_broadcast_text_value_like_cpp(
    broadcast_text_id: u32,
    locale: &str,
    gender: u8,
    base_store: Option<&BroadcastTextStore>,
    locales: Option<&BroadcastTextLocaleStoreLikeCpp>,
) -> String {
    let base = base_store.and_then(|s| s.get(broadcast_text_id));
    let default_text = base.map_or("", |e| e.text.as_str());
    let default_text1 = base.map_or("", |e| e.text1.as_str());
    let localized = if !locale.is_empty() {
        locales.and_then(|l| l.get_like_cpp(broadcast_text_id, locale))
    } else {
        None
    };

    if matches!(gender, GENDER_FEMALE_LIKE_CPP | GENDER_NONE_LIKE_CPP) && !default_text1.is_empty()
    {
        if let Some((_, loc_text1)) = localized
            && !loc_text1.is_empty()
        {
            return loc_text1.to_owned();
        }
        return default_text1.to_owned();
    }

    if let Some((loc_text, _)) = localized
        && !loc_text.is_empty()
    {
        return loc_text.to_owned();
    }
    if !default_text.is_empty() {
        return default_text.to_owned();
    }
    default_text1.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BroadcastTextEntry;

    #[test]
    fn resolves_broadcast_text_value_matching_cpp_gender_and_locale_fallback() {
        let base = BroadcastTextStore::from_entries([BroadcastTextEntry {
            id: 29_245,
            text: "has earned (en)".into(),
            text1: "has earned fem (en)".into(),
            language_id: 0,
            condition_id: 0,
            emotes_id: 0,
            flags: 0,
            chat_bubble_duration_ms: 0,
            voice_over_priority_id: 0,
            sound_kit_id: [0, 0],
            emote_id: [0; 3],
            emote_delay: [0; 3],
        }]);
        let mut locs = BroadcastTextLocaleStoreLikeCpp::new();
        locs.insert_entry_like_cpp(
            29_245,
            "esES",
            "ha conseguido (es)".into(),
            "ha conseguido fem (es)".into(),
        );
        locs.insert_entry_like_cpp(29_245, "deDE", "hat errungen (de)".into(), String::new());

        assert_eq!(
            resolve_broadcast_text_value_like_cpp(29_245, "esES", 0, Some(&base), Some(&locs)),
            "ha conseguido (es)"
        );
        assert_eq!(
            resolve_broadcast_text_value_like_cpp(29_245, "esES", 1, Some(&base), Some(&locs)),
            "ha conseguido fem (es)"
        );
        // C++ DB2Stores.cpp:1814: GENDER_NONE (2) selects Text1 when default Text1 is non-empty.
        assert_eq!(
            resolve_broadcast_text_value_like_cpp(29_245, "esES", 2, Some(&base), Some(&locs)),
            "ha conseguido fem (es)"
        );
        // Missing localized Text1 falls back to default Text1 (not localized Text).
        assert_eq!(
            resolve_broadcast_text_value_like_cpp(29_245, "deDE", 1, Some(&base), Some(&locs)),
            "has earned fem (en)"
        );
        assert_eq!(
            resolve_broadcast_text_value_like_cpp(29_245, "frFR", 0, Some(&base), Some(&locs)),
            "has earned (en)"
        );
    }
}
