// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.59 WotLK 3.4.3 direct spell-effect batch 6 (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_CREATE_RANDOM_ITEM` (`59`, `EffectCreateRandomItem`)
//! - `SPELL_EFFECT_RECHARGE_ITEM` (`66`, `EffectRechargeItem`)
//! - `SPELL_EFFECT_CAST_BUTTON` (`97`, `EffectCastButtons`)
//! - `SPELL_EFFECT_SKIN_PLAYER_CORPSE` (`116`, `EffectSkinPlayerCorpse`)
//! - `SPELL_EFFECT_SUMMON_RAF_FRIEND` (`152`, `EffectSummonRaFFriend`)
//! - `SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB` (`173`, `EffectUnlockGuildVaultTab`)
//! - `SPELL_EFFECT_LAUNCH_QUEST_CHOICE` (`205`, `EffectLaunchQuestChoice`)
//! - `SPELL_EFFECT_CREATE_HEIRLOOM_ITEM` (`222`, `EffectCreateHeirloomItem`)

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use tracing::debug;
use wow_core::ObjectGuid;
use wow_data::spell::spell_effect_types as effect_types;

/// C++ `Spell::EffectCastButtons` action-button base offset (`SpellEffects.cpp:5158`).
pub const ACTION_BUTTON_CAST_OFFSET_LIKE_CPP: u32 = 132;
/// C++ `GUILD_BANK_MAX_TABS` (`Guild.h`).
pub const GUILD_VAULT_MAX_TABS_LIKE_CPP: u8 = 8;

/// Deferred spell-triggered notification emitted by Batch 6 direct effects for outer
/// inventory/loot/guild/quest-choice/action-bar/summon consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellBatch6SignalLikeCpp {
    CreateRandomItem {
        spell_id: i32,
        target_guid: ObjectGuid,
    },
    RechargeItem {
        spell_id: i32,
        item_entry: u32,
        target_guid: ObjectGuid,
    },
    CastActionButton {
        start_button: u32,
        count: u8,
    },
    SkinPlayerCorpse {
        spell_id: i32,
        target_guid: ObjectGuid,
    },
    SummonRafFriend {
        spell_id: i32,
        trigger_spell: i32,
        target_guid: ObjectGuid,
    },
    UnlockGuildVaultTab {
        tab_index: u8,
    },
    LaunchQuestChoice {
        choice_id: u32,
        sender_guid: ObjectGuid,
    },
    CreateHeirloomItem {
        item_entry: u32,
    },
}

static PENDING_BATCH6_SIGNALS: LazyLock<Mutex<HashMap<ObjectGuid, Vec<SpellBatch6SignalLikeCpp>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn push_spell_batch6_signal_like_cpp(
    player_guid: ObjectGuid,
    signal: SpellBatch6SignalLikeCpp,
) {
    if let Ok(mut guard) = PENDING_BATCH6_SIGNALS.lock() {
        guard.entry(player_guid).or_default().push(signal);
    }
}

#[must_use]
pub fn take_spell_batch6_signals_like_cpp(
    player_guid: ObjectGuid,
) -> Vec<SpellBatch6SignalLikeCpp> {
    PENDING_BATCH6_SIGNALS
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(&player_guid))
        .unwrap_or_default()
}

/// Convert 1-based spell effect damage into a 0-based guild vault tab index
/// matching C++ `Spell::EffectUnlockGuildVaultTab` (`damage - 1`, `SpellEffects.cpp:5273`).
#[must_use]
pub fn unlock_guild_vault_tab_index_like_cpp(base_points: i32) -> Option<u8> {
    let tab = u8::try_from(base_points.checked_sub(1)?).ok()?;
    (tab < GUILD_VAULT_MAX_TABS_LIKE_CPP).then_some(tab)
}

/// Returns whether `effect` is handled by the Wave P2.59/P2.62 direct-effect dispatchers.
pub(super) const fn is_batch6_effect_like_cpp(effect: u32) -> bool {
    super::wotlk_effects_batch7::is_batch7_effect_like_cpp(effect)
        || matches!(
            effect,
            effect_types::SPELL_EFFECT_CREATE_RANDOM_ITEM
                | effect_types::SPELL_EFFECT_RECHARGE_ITEM
                | effect_types::SPELL_EFFECT_CAST_BUTTON
                | effect_types::SPELL_EFFECT_SKIN_PLAYER_CORPSE
                | effect_types::SPELL_EFFECT_SUMMON_RAF_FRIEND
                | effect_types::SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB
                | effect_types::SPELL_EFFECT_LAUNCH_QUEST_CHOICE
                | effect_types::SPELL_EFFECT_CREATE_HEIRLOOM_ITEM
        )
}

/// Dispatch Wave P2.59 Batch 6 direct spell effects.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_batch6_effect_like_cpp(
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    misc_value_1: i32,
    misc_value_2: i32,
    effect_item_type: i32,
    cast_misc_0: i32,
    trigger_spell: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    match effect_type {
        effect_types::SPELL_EFFECT_CREATE_RANDOM_ITEM => {
            if spell_id <= 0 {
                return;
            }
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::CreateRandomItem {
                    spell_id,
                    target_guid,
                },
            );
            debug!(spell_id, "SPELL_EFFECT_CREATE_RANDOM_ITEM queued");
        }
        effect_types::SPELL_EFFECT_RECHARGE_ITEM => {
            // C++ `Spell::EffectRechargeItem` (`SpellEffects.cpp:5203`): `effectInfo->ItemType`.
            let item_entry = u32::try_from(effect_item_type)
                .ok()
                .filter(|&v| v > 0)
                .or_else(|| u32::try_from(misc_value_1).ok().filter(|&v| v > 0))
                .unwrap_or(0);
            if item_entry == 0 {
                return;
            }
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::RechargeItem {
                    spell_id,
                    item_entry,
                    target_guid,
                },
            );
            debug!(spell_id, item_entry, "SPELL_EFFECT_RECHARGE_ITEM queued");
        }
        effect_types::SPELL_EFFECT_CAST_BUTTON => {
            let Ok(offset) = u32::try_from(misc_value_1) else {
                return;
            };
            let start_button = offset.saturating_add(ACTION_BUTTON_CAST_OFFSET_LIKE_CPP);
            // C++ `Spell::EffectCastButtons` (`SpellEffects.cpp:5159`): `n_buttons = effectInfo->MiscValueB`.
            let Ok(count) = u8::try_from(misc_value_2) else {
                return;
            };
            if count == 0 {
                return;
            }
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::CastActionButton {
                    start_button,
                    count,
                },
            );
            debug!(
                spell_id,
                start_button, count, "SPELL_EFFECT_CAST_BUTTON queued"
            );
        }
        effect_types::SPELL_EFFECT_SKIN_PLAYER_CORPSE => {
            if target_guid.is_empty() || target_guid == player_guid {
                return;
            }
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::SkinPlayerCorpse {
                    spell_id,
                    target_guid,
                },
            );
            debug!(spell_id, "SPELL_EFFECT_SKIN_PLAYER_CORPSE queued");
        }
        effect_types::SPELL_EFFECT_SUMMON_RAF_FRIEND => {
            if trigger_spell <= 0 || target_guid.is_empty() || target_guid == player_guid {
                return;
            }
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::SummonRafFriend {
                    spell_id,
                    trigger_spell,
                    target_guid,
                },
            );
            debug!(
                spell_id,
                trigger_spell, "SPELL_EFFECT_SUMMON_RAF_FRIEND queued"
            );
        }
        effect_types::SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB => {
            let Some(tab_index) = unlock_guild_vault_tab_index_like_cpp(base_points) else {
                return;
            };
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index },
            );
            debug!(
                spell_id,
                tab_index, "SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB queued"
            );
        }
        effect_types::SPELL_EFFECT_LAUNCH_QUEST_CHOICE => {
            let choice_id = u32::try_from(misc_value_1).unwrap_or(0);
            if choice_id == 0 {
                return;
            }
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::LaunchQuestChoice {
                    choice_id,
                    sender_guid: player_guid,
                },
            );
            debug!(
                spell_id,
                choice_id, "SPELL_EFFECT_LAUNCH_QUEST_CHOICE queued"
            );
        }
        effect_types::SPELL_EFFECT_CREATE_HEIRLOOM_ITEM => {
            // C++ `Spell::EffectCreateHeirloomItem` (`SpellEffects.cpp:5444`): `m_misc.Raw.Data[0]`.
            let item_entry = u32::try_from(cast_misc_0)
                .ok()
                .filter(|&v| v > 0)
                .or_else(|| u32::try_from(misc_value_1).ok().filter(|&v| v > 0))
                .unwrap_or(0);
            if item_entry == 0 {
                return;
            }
            push_spell_batch6_signal_like_cpp(
                player_guid,
                SpellBatch6SignalLikeCpp::CreateHeirloomItem { item_entry },
            );
            debug!(
                spell_id,
                item_entry, "SPELL_EFFECT_CREATE_HEIRLOOM_ITEM queued"
            );
        }
        x if super::wotlk_effects_batch7::is_batch7_effect_like_cpp(x) => {
            super::wotlk_effects_batch7::dispatch_batch7_effect_like_cpp(
                spell_id,
                x,
                base_points,
                misc_value_1,
                effect_item_type,
                target_guid,
                player_guid,
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch6_spell_effects_route_signals_and_validate_bounds_like_cpp() {
        assert_eq!(unlock_guild_vault_tab_index_like_cpp(0), None);
        assert_eq!(unlock_guild_vault_tab_index_like_cpp(-1), None);
        assert_eq!(unlock_guild_vault_tab_index_like_cpp(1), Some(0));
        assert_eq!(unlock_guild_vault_tab_index_like_cpp(8), Some(7));
        assert_eq!(unlock_guild_vault_tab_index_like_cpp(9), None);

        for eff in [
            effect_types::SPELL_EFFECT_CREATE_RANDOM_ITEM,
            effect_types::SPELL_EFFECT_RECHARGE_ITEM,
            effect_types::SPELL_EFFECT_CAST_BUTTON,
            effect_types::SPELL_EFFECT_SKIN_PLAYER_CORPSE,
            effect_types::SPELL_EFFECT_SUMMON_RAF_FRIEND,
            effect_types::SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
            effect_types::SPELL_EFFECT_LAUNCH_QUEST_CHOICE,
            effect_types::SPELL_EFFECT_CREATE_HEIRLOOM_ITEM,
        ] {
            assert!(is_batch6_effect_like_cpp(eff));
        }

        let player = ObjectGuid::create_player(1, 59_001);
        let friend = ObjectGuid::create_player(1, 59_002);
        // Self-target or invalid inputs are silently rejected.
        dispatch_batch6_effect_like_cpp(
            48_955,
            effect_types::SPELL_EFFECT_SUMMON_RAF_FRIEND,
            0,
            0,
            0,
            0,
            0,
            48_955,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            20_000,
            effect_types::SPELL_EFFECT_SKIN_PLAYER_CORPSE,
            0,
            0,
            0,
            0,
            0,
            0,
            ObjectGuid::EMPTY,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            83_966,
            effect_types::SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
            9,
            0,
            0,
            0,
            0,
            0,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            55_001,
            effect_types::SPELL_EFFECT_CAST_BUTTON,
            2,
            4,
            0,
            0,
            0,
            0,
            player,
            player,
        );
        assert!(take_spell_batch6_signals_like_cpp(player).is_empty());

        // Valid dispatches queue expected signals, preferring C++ `cast_misc_0` (222) and `effect_item_type` (66).
        dispatch_batch6_effect_like_cpp(
            48_955,
            effect_types::SPELL_EFFECT_SUMMON_RAF_FRIEND,
            0,
            0,
            0,
            0,
            0,
            48_956,
            friend,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            83_966,
            effect_types::SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
            7,
            0,
            0,
            0,
            0,
            0,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            55_001,
            effect_types::SPELL_EFFECT_CAST_BUTTON,
            0,
            4,
            2,
            0,
            0,
            0,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            55_002,
            effect_types::SPELL_EFFECT_CREATE_HEIRLOOM_ITEM,
            0,
            999,
            0,
            0,
            42_943,
            0,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            55_003,
            effect_types::SPELL_EFFECT_LAUNCH_QUEST_CHOICE,
            0,
            101,
            0,
            0,
            0,
            0,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            55_004,
            effect_types::SPELL_EFFECT_CREATE_RANDOM_ITEM,
            0,
            0,
            0,
            0,
            0,
            0,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            55_005,
            effect_types::SPELL_EFFECT_RECHARGE_ITEM,
            0,
            888,
            0,
            12_345,
            0,
            0,
            player,
            player,
        );
        dispatch_batch6_effect_like_cpp(
            55_006,
            effect_types::SPELL_EFFECT_SKIN_PLAYER_CORPSE,
            0,
            0,
            0,
            0,
            0,
            0,
            friend,
            player,
        );

        let drained = take_spell_batch6_signals_like_cpp(player);
        assert_eq!(drained.len(), 8);
        assert_eq!(
            drained[3],
            SpellBatch6SignalLikeCpp::CreateHeirloomItem { item_entry: 42_943 }
        );
        assert_eq!(
            drained[6],
            SpellBatch6SignalLikeCpp::RechargeItem {
                spell_id: 55_005,
                item_entry: 12_345,
                target_guid: player,
            }
        );
        assert_eq!(
            drained[0],
            SpellBatch6SignalLikeCpp::SummonRafFriend {
                spell_id: 48_955,
                trigger_spell: 48_956,
                target_guid: friend,
            }
        );
        assert_eq!(
            drained[1],
            SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index: 6 }
        );
        assert_eq!(
            drained[2],
            SpellBatch6SignalLikeCpp::CastActionButton {
                start_button: 136,
                count: 2,
            }
        );
        assert!(take_spell_batch6_signals_like_cpp(player).is_empty());
    }
}
