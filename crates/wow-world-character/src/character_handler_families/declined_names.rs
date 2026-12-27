// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character handler family: declined names (`HandleSetPlayerDeclinedNames`).
//!
//! C++ anchors:
//! - `WorldSession::HandleSetPlayerDeclinedNames` (`CharacterHandler.cpp:1611-1669`)
//! - `ObjectMgr::CheckDeclinedNames` (`ObjectMgr.cpp:8941-8963`)
//! - `normalizePlayerName` (`ObjectMgr.cpp:155-172`)
//! - `isCyrillicCharacter` (`Util.h:154-161`) & `GetMainPartOfName` (`Util.cpp:669-716`)

use std::sync::Arc;

use tracing::warn;
use wow_packet::packets::character::{
    DECLINED_NAMES_RESULT_ERROR_LIKE_CPP, DECLINED_NAMES_RESULT_SUCCESS_LIKE_CPP,
    SetPlayerDeclinedNames, SetPlayerDeclinedNamesResult,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp, CharacterAdministrationMutationOutcomeLikeCpp,
    CharacterAdministrationPersistencePortLikeCpp,
};

use crate::character_handlers::CharacterHandlerCxLikeCpp;

/// C++ `isCyrillicCharacter` (`Util.h:154-161`).
#[must_use]
pub fn is_cyrillic_char_like_cpp(ch: char) -> bool {
    matches!(ch, '\u{0410}'..='\u{044F}' | '\u{0401}' | '\u{0451}')
}

/// C++ `normalizePlayerName` (`ObjectMgr.cpp:155-172`): lowercase all characters
/// and uppercase the first character; rejects empty strings.
#[must_use]
pub fn normalize_player_name_like_cpp(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let mut chars = name.chars();
    let first = chars.next()?;
    let mut out = String::with_capacity(name.len());
    for upper in first.to_uppercase() {
        out.push(upper);
    }
    for ch in chars {
        for lower in ch.to_lowercase() {
            out.push(lower);
        }
    }
    Some(out)
}

/// C++ `GetMainPartOfName` (`Util.cpp:669-716`): strips the first matching
/// Russian Cyrillic case ending for `declension` in `0..=5`.
#[must_use]
pub fn get_main_part_of_name_like_cpp(chars: &[char], declension: usize) -> &[char] {
    if chars.is_empty() || !is_cyrillic_char_like_cpp(chars[0]) || declension > 5 {
        return chars;
    }

    const A_END: &[char] = &['\u{0430}'];
    const O_END: &[char] = &['\u{043E}'];
    const YA_END: &[char] = &['\u{044F}'];
    const IE_END: &[char] = &['\u{0435}'];
    const I_END: &[char] = &['\u{0438}'];
    const YERU_END: &[char] = &['\u{044B}'];
    const U_END: &[char] = &['\u{0443}'];
    const YU_END: &[char] = &['\u{044E}'];
    const OJ_END: &[char] = &['\u{043E}', '\u{0439}'];
    const IE_J_END: &[char] = &['\u{0435}', '\u{0439}'];
    const IO_J_END: &[char] = &['\u{0451}', '\u{0439}'];
    const O_M_END: &[char] = &['\u{043E}', '\u{043C}'];
    const IO_M_END: &[char] = &['\u{0451}', '\u{043C}'];
    const IE_M_END: &[char] = &['\u{0435}', '\u{043C}'];
    const SOFT_END: &[char] = &['\u{044C}'];
    const J_END: &[char] = &['\u{0439}'];

    const DROP_ENDS: [&[&[char]]; 6] = [
        &[A_END, O_END, YA_END, IE_END, SOFT_END, J_END],
        &[A_END, YA_END, YERU_END, I_END],
        &[IE_END, U_END, YU_END, I_END],
        &[U_END, YU_END, O_END, IE_END, SOFT_END, YA_END, A_END],
        &[
            OJ_END, IO_J_END, IE_J_END, O_M_END, IO_M_END, IE_M_END, YU_END,
        ],
        &[IE_END, I_END],
    ];

    for ending in DROP_ENDS[declension] {
        if chars.len() >= ending.len() && &chars[chars.len() - ending.len()..] == *ending {
            return &chars[..chars.len() - ending.len()];
        }
    }
    chars
}

/// C++ `ObjectMgr::CheckDeclinedNames` (`ObjectMgr.cpp:8941-8963`).
#[must_use]
pub fn check_declined_names_like_cpp(own_name: &str, declined: &[String; 5]) -> bool {
    let own_chars: Vec<char> = own_name.chars().collect();
    let main_part = get_main_part_of_name_like_cpp(&own_chars, 0);
    let mut stems_match = true;
    let mut exact_match = true;

    for (idx, form) in declined.iter().enumerate() {
        let form_chars: Vec<char> = form.chars().collect();
        if main_part != get_main_part_of_name_like_cpp(&form_chars, idx + 1) {
            stems_match = false;
        }
        if own_chars != form_chars {
            exact_match = false;
        }
    }
    stems_match || exact_match
}

impl CharacterHandlerCxLikeCpp<'_> {
    /// Handle `CMSG_SET_PLAYER_DECLINED_NAMES` (`CharacterHandler.cpp:1611-1669`).
    pub async fn handle_set_player_declined_names(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        mut pkt: WorldPacket,
    ) {
        let request = match SetPlayerDeclinedNames::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!("Bad SetPlayerDeclinedNames: {error}");
                return;
            }
        };

        let send_error = |this: &Self| {
            this.publication_like_cpp()
                .send_packet(&SetPlayerDeclinedNamesResult {
                    player: request.player,
                    result_code: DECLINED_NAMES_RESULT_ERROR_LIKE_CPP,
                });
        };

        let Some(port) = port else {
            send_error(self);
            return;
        };

        let guid_low = request.player.counter() as u64;
        let base_name = match port.load_character_name_by_guid_like_cpp(guid_low).await {
            CharacterAdministrationLoadOutcomeLikeCpp::Loaded(name) => name,
            CharacterAdministrationLoadOutcomeLikeCpp::NotFound
            | CharacterAdministrationLoadOutcomeLikeCpp::Failed { .. } => {
                send_error(self);
                return;
            }
        };

        if !base_name
            .chars()
            .next()
            .is_some_and(is_cyrillic_char_like_cpp)
        {
            send_error(self);
            return;
        }

        let mut normalized: [String; 5] = Default::default();
        for (slot, raw) in request.declined_names.names.iter().enumerate() {
            let Some(norm) = normalize_player_name_like_cpp(raw) else {
                send_error(self);
                return;
            };
            normalized[slot] = norm;
        }

        if !check_declined_names_like_cpp(&base_name, &normalized) {
            send_error(self);
            return;
        }

        match port
            .save_player_declined_names_like_cpp(guid_low, normalized.clone())
            .await
        {
            CharacterAdministrationMutationOutcomeLikeCpp::Applied => {
                if self.hub.shared().core.player_guid() == Some(request.player) {
                    self.hub
                        .set_player_declined_names_like_cpp(Some(normalized));
                }
                self.publication_like_cpp()
                    .send_packet(&SetPlayerDeclinedNamesResult {
                        player: request.player,
                        result_code: DECLINED_NAMES_RESULT_SUCCESS_LIKE_CPP,
                    });
            }
            CharacterAdministrationMutationOutcomeLikeCpp::Failed { reason } => {
                warn!(
                    guid = guid_low,
                    %reason,
                    "SetPlayerDeclinedNames failed to persist declined names"
                );
                send_error(self);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyrillic_normalization_and_declension_match_cpp() {
        assert!(is_cyrillic_char_like_cpp('А'));
        assert!(is_cyrillic_char_like_cpp('ё'));
        assert!(!is_cyrillic_char_like_cpp('A'));

        assert_eq!(
            normalize_player_name_like_cpp("аРтАс").as_deref(),
            Some("Артас")
        );
        assert_eq!(normalize_player_name_like_cpp(""), None);

        // Russian masculine declension of "Артас" (consonant stem) -> valid.
        let valid = [
            "Артаса".to_string(),
            "Артасу".to_string(),
            "Артаса".to_string(),
            "Артасом".to_string(),
            "Артасе".to_string(),
        ];
        assert!(check_declined_names_like_cpp("Артас", &valid));

        // Identical forms (exact match fallback y == true) -> valid.
        let identical = [
            "Артас".to_string(),
            "Артас".to_string(),
            "Артас".to_string(),
            "Артас".to_string(),
            "Артас".to_string(),
        ];
        assert!(check_declined_names_like_cpp("Артас", &identical));

        // Mismatched stem -> rejected.
        let invalid = [
            "Другого".to_string(),
            "Артасу".to_string(),
            "Артаса".to_string(),
            "Артасом".to_string(),
            "Артасе".to_string(),
        ];
        assert!(!check_declined_names_like_cpp("Артас", &invalid));
    }
}
