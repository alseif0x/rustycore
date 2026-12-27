// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character lobby & account service handlers (`CharacterHandler.cpp`, Part-2 Wave P2.6b / #48):
//! - `CMSG_GENERATE_RANDOM_CHARACTER_NAME` (`HandleRandomizeCharNameOpcode`)
//! - `CMSG_REORDER_CHARACTERS` (`HandleReorderCharacters`)
//! - `CMSG_ENUM_CHARACTERS_DELETED_BY_CLIENT` (`HandleCharUndeleteEnumOpcode`)
//! - `CMSG_UNDELETE_CHARACTER` (`HandleCharUndeleteOpcode`)
//! - `CMSG_CHAR_RACE_OR_FACTION_CHANGE` (`HandleCharRaceOrFactionChangeOpcode`)

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tracing::{debug, info, warn};
use wow_constants::character::{
    AT_LOGIN_CHANGE_FACTION_LIKE_CPP, AT_LOGIN_CHANGE_RACE_LIKE_CPP, AT_LOGIN_RESURRECT_LIKE_CPP,
    RESPONSE_SUCCESS_LIKE_CPP,
};
use wow_core::ObjectGuid;
use wow_packet::packets::character_lobby::{
    CharFactionChangeDisplayInfo, CharFactionChangeResult, CharRaceOrFactionChange,
    CharacterUndeleteResult, GenerateRandomCharacterName, GenerateRandomCharacterNameResult,
    ReorderCharacters, UndeleteCharacter, UndeleteCharacterResponse,
};
use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp, CharacterAdministrationMutationOutcomeLikeCpp,
    CharacterAdministrationPersistencePortLikeCpp, CharacterRaceOrFactionChangeCommitLikeCpp,
};
use wow_world_core::session::SupportFeaturePolicyLikeCpp;
use wow_world_instances::global_arena_team_registry_like_cpp;

use crate::character_handlers::{
    CHAR_CREATE_ERROR_LIKE_CPP, CHAR_CREATE_NAME_IN_USE_LIKE_CPP, CharacterHandlerCxLikeCpp,
};

/// C++ `SharedDefines.h:6177-6181` `ResponseCodes` for race/faction change rejections.
const CHAR_CREATE_CHARACTER_ARENA_LEADER_LIKE_CPP: u8 = 39;
const CHAR_CREATE_CHARACTER_SWAP_FACTION_LIKE_CPP: u8 = 42;
const CHAR_CREATE_CHARACTER_RACE_ONLY_LIKE_CPP: u8 = 43;

static RANDOM_NAME_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn is_valid_wotlk_race_like_cpp(race: u8) -> bool {
    matches!(race, 1..=8 | 10 | 11)
}

/// C++ `Player::TeamIdForRace` (`Player.cpp`) for WotLK 3.4.3 playable races.
/// Returns `Some(true)` for Horde (`2, 5, 6, 8, 10`), `Some(false)` for Alliance
/// (`1, 3, 4, 7, 11`), or `None` for non-playable/neutral races.
fn race_is_horde_like_cpp(race: u8) -> Option<bool> {
    match race {
        1 | 3 | 4 | 7 | 11 => Some(false),
        2 | 5 | 6 | 8 | 10 => Some(true),
        _ => None,
    }
}

/// WotLK 3.4.3 playable `(race, class)` combinations (`ObjectMgr::GetPlayerInfo`).
fn is_valid_wotlk_race_class_combo_like_cpp(race: u8, class: u8) -> bool {
    match race {
        1 => matches!(class, 1 | 2 | 4 | 5 | 6 | 8 | 9), // Human
        2 => matches!(class, 1 | 3 | 4 | 6 | 7 | 9),     // Orc
        3 => matches!(class, 1 | 2 | 3 | 4 | 5 | 6),     // Dwarf
        4 => matches!(class, 1 | 3 | 4 | 5 | 6 | 11),    // Night Elf
        5 => matches!(class, 1 | 4 | 5 | 6 | 8 | 9),     // Undead
        6 => matches!(class, 1 | 3 | 6 | 7 | 11),        // Tauren
        7 => matches!(class, 1 | 4 | 6 | 8 | 9),         // Gnome
        8 => matches!(class, 1 | 3 | 4 | 5 | 6 | 7 | 8), // Troll
        10 => matches!(class, 2 | 3 | 4 | 5 | 6 | 8 | 9), // Blood Elf
        11 => matches!(class, 1 | 2 | 3 | 5 | 6 | 7 | 8), // Draenei
        _ => false,
    }
}

fn is_valid_gender_like_cpp(sex: u8) -> bool {
    matches!(sex, 0 | 1)
}

fn pick_random_character_name_like_cpp(race: u8, sex: u8) -> &'static str {
    const MALE_NAMES: [&str; 10] = [
        "Aldric", "Baelor", "Corvus", "Dorian", "Eldrin", "Fenris", "Garrick", "Haldor", "Kaelen",
        "Theron",
    ];
    const FEMALE_NAMES: [&str; 10] = [
        "Aelindra",
        "Brielle",
        "Caelia",
        "Daria",
        "Elara",
        "Freya",
        "Gwendolyn",
        "Isolde",
        "Lyra",
        "Seraphina",
    ];
    let pool = if sex == 1 { &FEMALE_NAMES } else { &MALE_NAMES };
    let idx = RANDOM_NAME_COUNTER
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(usize::from(race));
    pool[idx % pool.len()]
}

impl CharacterHandlerCxLikeCpp<'_> {
    /// `CMSG_GENERATE_RANDOM_CHARACTER_NAME` (`0x35E8`, `CharacterHandler.cpp:2560-2579`).
    pub async fn handle_generate_random_character_name(
        &mut self,
        request: GenerateRandomCharacterName,
    ) {
        if !is_valid_wotlk_race_like_cpp(request.race) {
            warn!(
                "Invalid race ({}) sent by accountId: {}",
                request.race,
                self.hub.shared().core.account_id
            );
            return;
        }
        if !is_valid_gender_like_cpp(request.sex) {
            warn!(
                "Invalid gender ({}) sent by accountId: {}",
                request.sex,
                self.hub.shared().core.account_id
            );
            return;
        }
        let seed = RANDOM_NAME_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = match self.hub.shared().catalogs.chr.races_store.as_deref() {
            Some(races) if races.has_name_gen_entries_like_cpp() => races
                .random_name_gen_entry_like_cpp(request.race, request.sex, seed)
                .unwrap_or_default()
                .to_string(),
            _ => pick_random_character_name_like_cpp(request.race, request.sex).to_string(),
        };
        self.publication_like_cpp()
            .send_packet(&GenerateRandomCharacterNameResult {
                success: true,
                name,
            });
    }

    /// `CMSG_REORDER_CHARACTERS` (`0x35EA`, `CharacterHandler.cpp:2581-2595`).
    pub async fn handle_reorder_characters(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        request: ReorderCharacters,
    ) {
        let account_id = self.hub.shared().core.account_id;
        let updates: Vec<(u64, u8)> = request
            .entries
            .iter()
            .filter_map(|entry| {
                let guid = u64::try_from(entry.player_guid.counter()).ok()?;
                Some((guid, entry.new_position))
            })
            .collect();
        if let Some(port) = port
            && !updates.is_empty()
        {
            match port
                .reorder_characters_like_cpp(account_id, updates.clone())
                .await
            {
                CharacterAdministrationMutationOutcomeLikeCpp::Applied => {}
                CharacterAdministrationMutationOutcomeLikeCpp::Failed { reason } => {
                    warn!(
                        account = account_id,
                        "ReorderCharacters DB commit failed: {reason}"
                    );
                }
            }
        }
        debug!(
            account = account_id,
            total = request.entries.len(),
            persisted = updates.len(),
            "ReorderCharacters processed"
        );
    }

    /// `CMSG_UNDELETE_CHARACTER` (`0x36E6`, `CharacterHandler.cpp:2638-2735`).
    pub async fn handle_undelete_character(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        policy: &SupportFeaturePolicyLikeCpp,
        request: UndeleteCharacter,
    ) {
        let send_result = |this: &Self, result: CharacterUndeleteResult| {
            this.publication_like_cpp()
                .send_packet(&UndeleteCharacterResponse {
                    client_token: request.client_token,
                    result,
                    character_guid: request.character_guid,
                });
        };

        // 1. C++ `CharacterHandler.cpp:2640-2644`: feature switch check.
        if !policy.character_undelete_enabled {
            send_result(self, CharacterUndeleteResult::Disabled);
            return;
        }

        let Some(port) = port else {
            send_result(self, CharacterUndeleteResult::CharCreate);
            return;
        };

        let account_id = self.hub.shared().core.account_id;
        let bnet_id = self.hub.shared().core.battlenet_account_id();

        // 2. C++ `CharacterHandler.cpp:2646-2662`: cooldown check via LOGIN_SEL_LAST_CHAR_UNDELETE.
        if let CharacterAdministrationLoadOutcomeLikeCpp::Loaded(last_undelete) =
            port.load_last_char_undelete_like_cpp(bnet_id).await
            && last_undelete > 0
        {
            let now = wow_world_core::session::connection_identity::unix_now() as u32;
            if last_undelete.saturating_add(policy.character_undelete_cooldown_secs) > now {
                send_result(self, CharacterUndeleteResult::Cooldown);
                return;
            }
        }

        // 3. C++ `CharacterHandler.cpp:2664-2684`: lookup deleted character & verify owning account.
        let Ok(guid_low) = u64::try_from(request.character_guid.counter()) else {
            send_result(self, CharacterUndeleteResult::CharCreate);
            return;
        };
        let del_info = match port.load_deleted_character_info_like_cpp(guid_low).await {
            CharacterAdministrationLoadOutcomeLikeCpp::Loaded(info) => info,
            CharacterAdministrationLoadOutcomeLikeCpp::NotFound
            | CharacterAdministrationLoadOutcomeLikeCpp::Failed { .. } => {
                send_result(self, CharacterUndeleteResult::CharCreate);
                return;
            }
        };
        if del_info.account_id != account_id {
            send_result(self, CharacterUndeleteResult::Unknown);
            return;
        }

        // 4. C++ `CharacterHandler.cpp:2686-2696`: ensure original name is not currently taken.
        match port.find_character_name_like_cpp(&del_info.name).await {
            CharacterAdministrationLoadOutcomeLikeCpp::Loaded(()) => {
                send_result(self, CharacterUndeleteResult::NameTakenByThisAccount);
                return;
            }
            CharacterAdministrationLoadOutcomeLikeCpp::NotFound => {}
            CharacterAdministrationLoadOutcomeLikeCpp::Failed { .. } => {
                send_result(self, CharacterUndeleteResult::Unknown);
                return;
            }
        }

        // 5. C++ `CharacterHandler.cpp:2704-2719`: realm character count cap.
        match port.load_account_character_count_like_cpp(account_id).await {
            CharacterAdministrationLoadOutcomeLikeCpp::Loaded(count)
                if count >= u64::from(policy.max_characters_per_realm) =>
            {
                send_result(self, CharacterUndeleteResult::CharCreate);
                return;
            }
            CharacterAdministrationLoadOutcomeLikeCpp::Loaded(_)
            | CharacterAdministrationLoadOutcomeLikeCpp::NotFound => {}
            CharacterAdministrationLoadOutcomeLikeCpp::Failed { .. } => {
                send_result(self, CharacterUndeleteResult::CharCreate);
                return;
            }
        }

        // 6. C++ `CharacterHandler.cpp:2721-2733`: restore character + update last_char_undelete.
        match port
            .restore_deleted_character_like_cpp(guid_low, account_id, bnet_id, &del_info.name)
            .await
        {
            CharacterAdministrationMutationOutcomeLikeCpp::Applied => {
                send_result(self, CharacterUndeleteResult::Ok);
            }
            CharacterAdministrationMutationOutcomeLikeCpp::Failed { reason } => {
                warn!(
                    account = account_id,
                    guid = guid_low,
                    "UndeleteCharacter DB restore failed: {reason}"
                );
                send_result(self, CharacterUndeleteResult::Unknown);
            }
        }
    }

    fn send_char_faction_change_result_like_cpp(
        &self,
        result: u8,
        guid: ObjectGuid,
        display: Option<CharFactionChangeDisplayInfo>,
    ) {
        self.publication_like_cpp()
            .send_packet(&CharFactionChangeResult {
                result,
                guid,
                display,
            });
    }

    /// `CMSG_CHAR_RACE_OR_FACTION_CHANGE` (`0x3692`, `CharacterHandler.cpp:2010-2090`).
    pub async fn handle_char_race_or_faction_change(
        &mut self,
        port: Option<Arc<dyn CharacterAdministrationPersistencePortLikeCpp>>,
        request: CharRaceOrFactionChange,
    ) {
        if !self.hub.shared().core.is_legit_character(&request.guid) {
            warn!(
                "Account {} tried to race/faction change non-owned character {:?}",
                self.hub.shared().core.account_id,
                request.guid
            );
            self.hub.core.kick(
                "WorldSession::HandleCharFactionOrRaceChange Trying to change faction of character of another account",
            );
            return;
        }

        if !is_valid_wotlk_race_like_cpp(request.race_id)
            || !is_valid_gender_like_cpp(request.sex_id)
        {
            self.send_char_faction_change_result_like_cpp(
                CHAR_CREATE_ERROR_LIKE_CPP,
                request.guid,
                None,
            );
            return;
        }

        let Some(port) = port else {
            self.send_char_faction_change_result_like_cpp(
                CHAR_CREATE_ERROR_LIKE_CPP,
                request.guid,
                None,
            );
            return;
        };

        let candidate = match port
            .load_customize_candidate_like_cpp(request.guid.counter() as u64)
            .await
        {
            wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::Loaded(c) => c,
            wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::NotFound
            | wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::Failed { .. } => {
                self.send_char_faction_change_result_like_cpp(
                    CHAR_CREATE_ERROR_LIKE_CPP,
                    request.guid,
                    None,
                );
                return;
            }
        };

        // 1. C++ `CharacterHandler.cpp:2051`: validate target `(race, class)` combo.
        if !is_valid_wotlk_race_class_combo_like_cpp(request.race_id, candidate.class) {
            self.send_char_faction_change_result_like_cpp(
                CHAR_CREATE_ERROR_LIKE_CPP,
                request.guid,
                None,
            );
            return;
        }

        // 2. C++ `CharacterHandler.cpp:2062-2067`: require matching AT_LOGIN flag.
        let required_flag = if request.faction_change {
            AT_LOGIN_CHANGE_FACTION_LIKE_CPP
        } else {
            AT_LOGIN_CHANGE_RACE_LIKE_CPP
        };
        let at_login_flags = candidate.at_login_flags;
        if (at_login_flags & required_flag) == 0 {
            self.send_char_faction_change_result_like_cpp(
                CHAR_CREATE_ERROR_LIKE_CPP,
                request.guid,
                None,
            );
            return;
        }

        // 3. C++ `CharacterHandler.cpp:2069-2080`: enforce team-swap vs same-faction race change.
        let (Some(old_team_is_horde), Some(new_team_is_horde)) = (
            race_is_horde_like_cpp(candidate.race),
            race_is_horde_like_cpp(request.race_id),
        ) else {
            self.send_char_faction_change_result_like_cpp(
                CHAR_CREATE_ERROR_LIKE_CPP,
                request.guid,
                None,
            );
            return;
        };
        if request.faction_change == (old_team_is_horde == new_team_is_horde) {
            self.send_char_faction_change_result_like_cpp(
                if request.faction_change {
                    CHAR_CREATE_CHARACTER_SWAP_FACTION_LIKE_CPP
                } else {
                    CHAR_CREATE_CHARACTER_RACE_ONLY_LIKE_CPP
                },
                request.guid,
                None,
            );
            return;
        }

        // 4. C++ `CharacterHandler.cpp:2100-2129`: validate & check name availability.
        let name_result =
            wow_entities::represented_character_rename_name_result_like_cpp(&request.name);
        if name_result != RESPONSE_SUCCESS_LIKE_CPP {
            self.send_char_faction_change_result_like_cpp(name_result, request.guid, None);
            return;
        }

        if request.name != candidate.old_name {
            match port.find_character_name_like_cpp(&request.name).await {
                wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::Loaded(()) => {
                    self.send_char_faction_change_result_like_cpp(
                        CHAR_CREATE_NAME_IN_USE_LIKE_CPP,
                        request.guid,
                        None,
                    );
                    return;
                }
                wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::Failed { reason } => {
                    warn!("Character race/faction change name query failed: {reason}");
                    self.send_char_faction_change_result_like_cpp(
                        CHAR_CREATE_ERROR_LIKE_CPP,
                        request.guid,
                        None,
                    );
                    return;
                }
                wow_persistence::CharacterAdministrationLoadOutcomeLikeCpp::NotFound => {}
            }
        }

        // 5. C++ `CharacterHandler.cpp:2131-2135`: block Arena team captains.
        // Drop mutex guard strictly before packet delivery or `.await`.
        let is_arena_captain = global_arena_team_registry_like_cpp()
            .lock()
            .ok()
            .is_some_and(|arenas| arenas.find_by_captain_like_cpp(request.guid).is_some());
        if is_arena_captain {
            self.send_char_faction_change_result_like_cpp(
                CHAR_CREATE_CHARACTER_ARENA_LEADER_LIKE_CPP,
                request.guid,
                None,
            );
            return;
        }

        // 6. C++ `CharacterHandler.cpp:2152`: set `AT_LOGIN_RESURRECT`, clear used change flag.
        let next_at_login_flags = (at_login_flags | AT_LOGIN_RESURRECT_LIKE_CPP) & !required_flag;
        let customizations = request
            .customizations
            .iter()
            .map(
                |choice| wow_persistence::CharacterCustomizationPersistenceLikeCpp {
                    option_id: choice.option_id,
                    choice_id: choice.choice_id,
                },
            )
            .collect();
        if let wow_persistence::CharacterAdministrationMutationOutcomeLikeCpp::Failed { reason } =
            port.commit_race_or_faction_change_like_cpp(CharacterRaceOrFactionChangeCommitLikeCpp {
                guid: request.guid.counter() as u64,
                name: request.name.clone(),
                at_login_flags: next_at_login_flags,
                old_race: candidate.race,
                new_race: request.race_id,
                new_sex: request.sex_id,
                faction_change: request.faction_change,
                new_team_is_horde,
                customizations,
            })
            .await
        {
            warn!("Character race/faction change transaction failed: {reason}");
            self.send_char_faction_change_result_like_cpp(
                CHAR_CREATE_ERROR_LIKE_CPP,
                request.guid,
                None,
            );
            return;
        }

        info!(
            "Account {} applied {} change on character {:?} (name {} -> {})",
            self.hub.shared().core.account_id,
            if request.faction_change {
                "faction"
            } else {
                "race"
            },
            request.guid,
            candidate.old_name,
            request.name
        );
        self.send_char_faction_change_result_like_cpp(
            RESPONSE_SUCCESS_LIKE_CPP,
            request.guid,
            Some(CharFactionChangeDisplayInfo {
                name: request.name,
                sex_id: request.sex_id,
                race_id: request.race_id,
                customizations: request.customizations,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_name_and_validation_match_wotlk_rules() {
        assert!(is_valid_wotlk_race_like_cpp(1));
        assert!(is_valid_wotlk_race_like_cpp(11));
        assert!(!is_valid_wotlk_race_like_cpp(0));
        assert!(!is_valid_wotlk_race_like_cpp(9));
        assert!(is_valid_gender_like_cpp(0));
        assert!(is_valid_gender_like_cpp(1));
        assert!(!is_valid_gender_like_cpp(2));
        let n = pick_random_character_name_like_cpp(1, 0);
        assert!(!n.is_empty());
    }
}
