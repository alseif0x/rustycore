// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.145 live `PlayerChoice` registry, script hooks, localization,
//! and `Player::SendPlayerChoice` wire delivery (`Player.cpp:28124-28248`,
//! `ScriptMgr.cpp:2107-2110`, `Opcodes.cpp:1346`, `L2` / `L3` / `L20` / `#48`).
//!
//! **Lock discipline:** `PlayerChoiceRegistryLikeCpp` clones matching handlers and
//! `Arc<PlayerChoiceStoreLikeCpp>` out of its `RwLock` before executing callbacks or
//! acquiring `MapManager`, and packet delivery always happens strictly outside `MapManager`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use wow_constants::shared::Locale;
use wow_core::ObjectGuid;
use wow_data::{
    PlayerChoiceLikeCpp, PlayerChoiceLocaleLikeCpp, PlayerChoiceStoreLikeCpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::item::{ItemBonuses, ItemInstance};
use wow_packet::packets::player_choice::{
    DisplayPlayerChoice, PlayerChoiceResponse, PlayerChoiceResponseMawPower,
    PlayerChoiceResponseReward, PlayerChoiceResponseRewardEntry,
};

use super::directory::send_realm_packet_to_guids_from_core_like_cpp;
use super::{HubRef, SessionCatalogs};

/// Immutable snapshot delivered to `PlayerScript::OnPlayerChoiceResponse`
/// (`ScriptMgr.h:800`, `QuestHandler.cpp:811`) strictly outside `MapManager`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerChoiceResponseEventLikeCpp {
    pub player_guid: ObjectGuid,
    pub choice_id: u32,
    pub response_identifier: u32,
    pub response_id: i32,
    pub is_reroll: bool,
}

/// Callback registered for `ScriptMgr::OnPlayerChoiceResponse`.
pub type PlayerChoiceResponseCallbackLikeCpp =
    Arc<dyn Fn(&PlayerChoiceResponseEventLikeCpp) + Send + Sync>;

/// Process-wide registry owning the startup-loaded `PlayerChoiceStoreLikeCpp` and
/// `PlayerScript::OnPlayerChoiceResponse` callbacks.
#[derive(Default)]
pub struct PlayerChoiceRegistryLikeCpp {
    store: RwLock<Option<Arc<PlayerChoiceStoreLikeCpp>>>,
    response_callbacks: RwLock<HashMap<String, PlayerChoiceResponseCallbackLikeCpp>>,
}

static GLOBAL_PLAYER_CHOICE_REGISTRY: LazyLock<PlayerChoiceRegistryLikeCpp> =
    LazyLock::new(PlayerChoiceRegistryLikeCpp::new);

/// Access the process-wide [`PlayerChoiceRegistryLikeCpp`].
#[must_use]
pub fn global_player_choice_registry_like_cpp() -> &'static PlayerChoiceRegistryLikeCpp {
    &GLOBAL_PLAYER_CHOICE_REGISTRY
}

impl PlayerChoiceRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_player_choice_store_like_cpp(&self, store: Option<Arc<PlayerChoiceStoreLikeCpp>>) {
        if let Ok(mut guard) = self.store.write() {
            *guard = store;
        }
    }

    #[must_use]
    pub fn player_choice_store_like_cpp(&self) -> Option<Arc<PlayerChoiceStoreLikeCpp>> {
        self.store.read().ok().and_then(|guard| guard.clone())
    }

    pub fn register_response_callback_like_cpp(
        &self,
        script_name: impl Into<String>,
        callback: PlayerChoiceResponseCallbackLikeCpp,
    ) {
        let name = script_name.into();
        if name.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.response_callbacks.write() {
            guard.insert(name, callback);
        }
    }

    pub fn unregister_response_callback_like_cpp(&self, script_name: &str) {
        if let Ok(mut guard) = self.response_callbacks.write() {
            guard.remove(script_name);
        }
    }

    /// Invoke all registered `OnPlayerChoiceResponse` callbacks strictly outside locks.
    /// Returns the number of callbacks invoked.
    pub fn dispatch_response_like_cpp(&self, event: &PlayerChoiceResponseEventLikeCpp) -> usize {
        let callbacks: Vec<PlayerChoiceResponseCallbackLikeCpp> = self
            .response_callbacks
            .read()
            .ok()
            .map(|guard| guard.values().cloned().collect())
            .unwrap_or_default();
        for cb in &callbacks {
            cb(event);
        }
        callbacks.len()
    }
}

/// Resolve the active `PlayerChoiceStoreLikeCpp`: session override first (for tests),
/// otherwise the startup-installed global store.
#[must_use]
pub fn resolve_player_choice_store_like_cpp(
    catalogs: &SessionCatalogs,
) -> Option<Arc<PlayerChoiceStoreLikeCpp>> {
    catalogs
        .player_choice_store
        .clone()
        .or_else(|| global_player_choice_registry_like_cpp().player_choice_store_like_cpp())
}

/// Parse a session locale name (e.g. `"esES"`) into `wow_constants::shared::Locale`.
#[must_use]
pub fn parse_session_locale_like_cpp(name: &str) -> Locale {
    match name {
        "enUS" => Locale::EnUS,
        "koKR" => Locale::KoKR,
        "frFR" => Locale::FrFR,
        "deDE" => Locale::DeDE,
        "zhCN" => Locale::ZhCN,
        "zhTW" => Locale::ZhTW,
        "esES" => Locale::EsES,
        "esMX" => Locale::EsMX,
        "ruRU" => Locale::RuRU,
        "ptBR" => Locale::PtBR,
        "itIT" => Locale::ItIT,
        _ => Locale::EnUS,
    }
}

fn apply_locale_override_like_cpp(
    localized: &HashMap<Locale, String>,
    locale: Locale,
    default_value: &str,
) -> String {
    if locale != Locale::EnUS
        && let Some(text) = localized.get(&locale)
        && !text.is_empty()
    {
        return text.clone();
    }
    default_value.to_string()
}

/// Build an exact C++ 3.4.3 `DisplayPlayerChoice` packet (`Player.cpp:28137-28245`).
///
/// **Explicit behavior contract (intentional repair of C++ `Player.cpp:28206-28219`):**
/// C++ `QuestPackets.cpp:710-725` serializes four distinct reward vectors (`Items`,
/// `Currencies`, `Factions`, `ItemChoices`), but C++ `Player.cpp:28208, 28215` had a
/// copy-paste bug pushing `Reward->Currency` and `Reward->Faction` into `Reward->Items`
/// while leaving `Reward->Currencies` and `Reward->Factions` empty. Here we populate
/// `currencies` and `factions` into their intended wire vectors so the 3.4.3 client
/// receives exact currency and faction rewards alongside `items` and `item_choices`.
#[must_use]
pub fn build_display_player_choice_packet_like_cpp(
    choice: &PlayerChoiceLikeCpp,
    choice_locale: Option<&PlayerChoiceLocaleLikeCpp>,
    session_locale: Locale,
    sender_guid: ObjectGuid,
) -> DisplayPlayerChoice {
    let question = choice_locale.map_or_else(
        || choice.question.clone(),
        |loc| apply_locale_override_like_cpp(&loc.question, session_locale, &choice.question),
    );

    let mut responses = Vec::with_capacity(choice.responses.len());
    for tmpl in &choice.responses {
        let resp_locale = choice_locale.and_then(|loc| loc.responses.get(&tmpl.response_id));
        let answer = resp_locale.map_or_else(
            || tmpl.answer.clone(),
            |loc| apply_locale_override_like_cpp(&loc.answer, session_locale, &tmpl.answer),
        );
        let header = resp_locale.map_or_else(
            || tmpl.header.clone(),
            |loc| apply_locale_override_like_cpp(&loc.header, session_locale, &tmpl.header),
        );
        let sub_header = resp_locale.map_or_else(
            || tmpl.sub_header.clone(),
            |loc| apply_locale_override_like_cpp(&loc.sub_header, session_locale, &tmpl.sub_header),
        );
        let button_tooltip = resp_locale.map_or_else(
            || tmpl.button_tooltip.clone(),
            |loc| {
                apply_locale_override_like_cpp(
                    &loc.button_tooltip,
                    session_locale,
                    &tmpl.button_tooltip,
                )
            },
        );
        let description = resp_locale.map_or_else(
            || tmpl.description.clone(),
            |loc| {
                apply_locale_override_like_cpp(&loc.description, session_locale, &tmpl.description)
            },
        );
        let confirmation = resp_locale.map_or_else(
            || tmpl.confirmation.clone(),
            |loc| {
                apply_locale_override_like_cpp(
                    &loc.confirmation,
                    session_locale,
                    &tmpl.confirmation,
                )
            },
        );

        let reward = tmpl.reward.as_ref().map(|r| PlayerChoiceResponseReward {
            title_id: r.title_id,
            package_id: r.package_id,
            skill_line_id: r.skill_line_id,
            skill_point_count: r.skill_point_count,
            arena_point_count: r.arena_point_count,
            honor_point_count: r.honor_point_count,
            money: r.money,
            xp: r.xp,
            items: r
                .items
                .iter()
                .map(|item| PlayerChoiceResponseRewardEntry {
                    item: ItemInstance {
                        item_id: item.id as i32,
                        item_bonus: (!item.bonus_list_ids.is_empty()).then(|| ItemBonuses {
                            context: 0,
                            bonus_list_ids: item.bonus_list_ids.clone(),
                        }),
                        ..ItemInstance::default()
                    },
                    quantity: item.quantity,
                })
                .collect(),
            currencies: r
                .currency
                .iter()
                .map(|cur| PlayerChoiceResponseRewardEntry {
                    item: ItemInstance {
                        item_id: cur.id as i32,
                        ..ItemInstance::default()
                    },
                    quantity: cur.quantity,
                })
                .collect(),
            factions: r
                .faction
                .iter()
                .map(|fac| PlayerChoiceResponseRewardEntry {
                    item: ItemInstance {
                        item_id: fac.id as i32,
                        ..ItemInstance::default()
                    },
                    quantity: fac.quantity,
                })
                .collect(),
            item_choices: r
                .item_choices
                .iter()
                .map(|item| PlayerChoiceResponseRewardEntry {
                    item: ItemInstance {
                        item_id: item.id as i32,
                        item_bonus: (!item.bonus_list_ids.is_empty()).then(|| ItemBonuses {
                            context: 0,
                            bonus_list_ids: item.bonus_list_ids.clone(),
                        }),
                        ..ItemInstance::default()
                    },
                    quantity: item.quantity,
                })
                .collect(),
        });

        let maw_power = tmpl
            .maw_power
            .as_ref()
            .map(|mp| PlayerChoiceResponseMawPower {
                unused_901_1: 0,
                type_art_file_id: mp.type_art_file_id,
                rarity: mp.rarity,
                rarity_color: mp.rarity_color,
                unused_901_2: 0,
                spell_id: mp.spell_id,
                max_stacks: mp.max_stacks,
            });

        responses.push(PlayerChoiceResponse {
            response_id: tmpl.response_id,
            response_identifier: tmpl.response_identifier,
            choice_art_file_id: tmpl.choice_art_file_id,
            flags: tmpl.flags,
            widget_set_id: tmpl.widget_set_id,
            ui_texture_atlas_element_id: tmpl.ui_texture_atlas_element_id,
            sound_kit_id: tmpl.sound_kit_id,
            group_id: tmpl.group_id,
            ui_texture_kit_id: tmpl.ui_texture_kit_id,
            answer,
            header,
            sub_header,
            button_tooltip,
            description,
            confirmation,
            reward,
            reward_quest_id: tmpl.reward_quest_id,
            maw_power,
        });
    }

    DisplayPlayerChoice {
        sender_guid,
        choice_id: choice.choice_id,
        ui_texture_kit_id: choice.ui_texture_kit_id,
        sound_kit_id: choice.sound_kit_id,
        close_ui_sound_kit_id: choice.close_sound_kit_id,
        num_rerolls: 0,
        duration_secs: choice.duration,
        question,
        pending_choice_text: choice.pending_choice_text.clone(),
        responses,
        close_choice_frame: false,
        hide_warboard_header: choice.hide_warboard_header,
        keep_open_after_choice: choice.keep_open_after_choice,
    }
}

/// C++ `Player::SendPlayerChoice` (`Player.cpp:28124-28248`).
///
/// Updates the target player's canonical `PlayerInteractionDataLikeCpp` (`Reset()`,
/// `source_guid`, `player_choice_id`) and sends `SMSG_DISPLAY_PLAYER_CHOICE` (`0x2FFC`)
/// on `CONNECTION_TYPE_REALM` strictly outside `MapManager`.
pub fn send_player_choice_for_hub_like_cpp(
    hub: HubRef<'_>,
    sender_guid: ObjectGuid,
    target_player_guid: ObjectGuid,
    choice_id: i32,
) -> bool {
    let Some(store) = resolve_player_choice_store_like_cpp(hub.catalogs) else {
        return false;
    };
    let Some(choice) = store.get_player_choice_like_cpp(choice_id) else {
        return false;
    };
    let Ok(choice_id_u32) = u32::try_from(choice_id) else {
        return false;
    };

    let self_guid = hub.core.player_guid();
    let is_self = target_player_guid.is_empty() || Some(target_player_guid) == self_guid;
    if is_self {
        let updated = hub
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.reset_interaction_data_like_cpp();
                let interaction = player.interaction_data_mut_like_cpp();
                interaction.source_guid = sender_guid;
                interaction.player_choice_id = choice_id_u32;
            })
            .is_some();
        if !updated {
            return false;
        }
        let session_locale =
            parse_session_locale_like_cpp(hub.core.session_locale_name_like_cpp());
        let choice_locale = (session_locale != Locale::EnUS)
            .then(|| store.get_player_choice_locale_like_cpp(choice_id))
            .flatten();
        let pkt = build_display_player_choice_packet_like_cpp(
            choice,
            choice_locale,
            session_locale,
            sender_guid,
        );
        hub.core.send_packet_realm(&pkt);
        return true;
    }

    // Remote player on the same map: short MapManager lock to mutate canonical InteractionData,
    // then deliver SMSG_DISPLAY_PLAYER_CHOICE on CONNECTION_TYPE_REALM outside the lock.
    let updated = if let (Some(handle), Some(mgr_lock)) = (
        hub.core.player_handle_like_cpp,
        hub.core.canonical_map_manager.as_ref(),
    ) {
        if let Ok(mut mgr) = mgr_lock.lock() {
            if let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                mgr.player_residence_like_cpp(handle)
                && let Some(map_entry) = mgr.find_map_mut(key.map_id, key.instance_id)
                && let Some(target_player) =
                    map_entry.map_mut().get_typed_player_mut(target_player_guid)
            {
                target_player.reset_interaction_data_like_cpp();
                let interaction = target_player.interaction_data_mut_like_cpp();
                interaction.source_guid = sender_guid;
                interaction.player_choice_id = choice_id_u32;
                true
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    };
    if !updated {
        return false;
    }

    let pkt = build_display_player_choice_packet_like_cpp(choice, None, Locale::EnUS, sender_guid);
    let bytes = pkt.to_bytes();
    send_realm_packet_to_guids_from_core_like_cpp(hub.core, &[target_player_guid], &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use wow_data::{
        PlayerChoiceLocaleRowLikeCpp, PlayerChoiceResponseLocaleRowLikeCpp,
        PlayerChoiceResponseRowLikeCpp, PlayerChoiceRowLikeCpp,
    };

    #[test]
    fn player_choice_registry_dispatches_callbacks_and_applies_locales() {
        let reg = PlayerChoiceRegistryLikeCpp::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_c = Arc::clone(&seen);
        reg.register_response_callback_like_cpp(
            "choice_test_script",
            Arc::new(move |ev| {
                seen_c
                    .lock()
                    .unwrap()
                    .push((ev.choice_id, ev.response_identifier, ev.response_id));
            }),
        );
        let guid = ObjectGuid::create_player(1, 77);
        assert_eq!(
            reg.dispatch_response_like_cpp(&PlayerChoiceResponseEventLikeCpp {
                player_guid: guid,
                choice_id: 500,
                response_identifier: 2,
                response_id: 9002,
                is_reroll: false,
            }),
            1
        );
        assert_eq!(*seen.lock().unwrap(), vec![(500, 2, 9002)]);
        reg.unregister_response_callback_like_cpp("choice_test_script");
        assert_eq!(
            reg.dispatch_response_like_cpp(&PlayerChoiceResponseEventLikeCpp {
                player_guid: guid,
                choice_id: 500,
                response_identifier: 2,
                response_id: 9002,
                is_reroll: false,
            }),
            0
        );

        let mut outcome = PlayerChoiceStoreLikeCpp::from_rows_like_cpp(
            [PlayerChoiceRowLikeCpp {
                choice_id: 500,
                ui_texture_kit_id: 1,
                sound_kit_id: 2,
                close_sound_kit_id: 3,
                duration: 120,
                question: "Pick one".into(),
                pending_choice_text: "Wait".into(),
                hide_warboard_header: 1,
                keep_open_after_choice: 0,
            }],
            [PlayerChoiceResponseRowLikeCpp {
                choice_id: 500,
                response_id: 9002,
                response_identifier: 2,
                choice_art_file_id: 10,
                flags: 0,
                widget_set_id: 0,
                ui_texture_atlas_element_id: 0,
                sound_kit_id: 0,
                group_id: 0,
                ui_texture_kit_id: 0,
                answer: "Yes".into(),
                header: "H".into(),
                sub_header: "S".into(),
                button_tooltip: "T".into(),
                description: "D".into(),
                confirmation: "C".into(),
                reward_quest_id: None,
            }],
        );
        outcome.store.load_locale_rows_like_cpp(
            [PlayerChoiceLocaleRowLikeCpp {
                choice_id: 500,
                locale: "esES".into(),
                question: "Elige una".into(),
            }],
            [PlayerChoiceResponseLocaleRowLikeCpp {
                choice_id: 500,
                response_id: 9002,
                locale: "esES".into(),
                answer: "Si".into(),
                header: "".into(),
                sub_header: "SubES".into(),
                button_tooltip: "".into(),
                description: "DescES".into(),
                confirmation: "".into(),
            }],
        );

        let choice = outcome.store.get_player_choice_like_cpp(500).unwrap();
        let locale = outcome.store.get_player_choice_locale_like_cpp(500);
        let pkt = build_display_player_choice_packet_like_cpp(choice, locale, Locale::EsES, guid);
        assert_eq!(pkt.question, "Elige una");
        assert_eq!(pkt.responses[0].answer, "Si");
        assert_eq!(pkt.responses[0].header, "H"); // empty locale keeps default
        assert_eq!(pkt.responses[0].sub_header, "SubES");
        assert_eq!(pkt.responses[0].description, "DescES");
        assert_eq!(pkt.duration_secs, 120);
        assert!(pkt.hide_warboard_header);
    }
}
