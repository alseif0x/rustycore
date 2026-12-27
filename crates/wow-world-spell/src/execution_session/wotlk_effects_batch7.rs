// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.62 WotLK 3.4.3 direct spell-effect batch 7 (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_SUMMON_CHANGE_ITEM` (`34`, `EffectSummonChangeItem`)
//! - `SPELL_EFFECT_TRANS_DOOR` (`50`, `EffectTransmitted`)
//! - `SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE` (`195`, `EffectPlaySceneScriptPackage`)
//! - `SPELL_EFFECT_CREATE_SCENE_OBJECT` (`196`, `EffectCreateSceneObject`)
//! - `SPELL_EFFECT_PLAY_SCENE` (`198`, `EffectPlayScene`)
//! - `SPELL_EFFECT_CREATE_CONVERSATION` (`219`, `EffectCreateConversation`)
//! - `SPELL_EFFECT_JUMP_CHARGE` (`254`, `EffectJumpCharge`)
//! - `SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION` (`267`, `EffectCreatePrivateConversation`)
//!
//! Extended in Wave P2.65 with the final 3 active non-scripted C++ `SpellEffectHandlers` entries:
//! - `SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT` (`197`, `EffectCreatePrivateSceneObject`)
//! - `SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG` (`303`, `EffectCreateTraitTreeConfig`)
//! - `SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG` (`304`, `EffectChangeActiveCombatTraitConfig`)
//! plus the unified deferred-signal drain/classification helper across Batches 5–7.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use tracing::debug;
use wow_core::ObjectGuid;
use wow_data::spell::spell_effect_types as effect_types;

use super::wotlk_effects_batch5::{SpellBatch5SignalLikeCpp, take_spell_batch5_signals_like_cpp};
use super::wotlk_effects_batch6::{SpellBatch6SignalLikeCpp, take_spell_batch6_signals_like_cpp};

/// Deferred spell-triggered notification emitted by Batch 7 direct effects for outer
/// inventory/gameobject/scene/conversation/movement consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellBatch7SignalLikeCpp {
    SummonChangeItem {
        spell_id: i32,
        item_entry: u32,
    },
    SummonTransDoor {
        spell_id: i32,
        gameobject_entry: u32,
    },
    PlaySceneScriptPackage {
        spell_id: i32,
        package_id: u32,
    },
    CreateSceneObject {
        spell_id: i32,
        scene_id: u32,
    },
    PlayScene {
        spell_id: i32,
        scene_id: u32,
    },
    CreateConversation {
        spell_id: i32,
        conversation_id: u32,
        private_owner: Option<ObjectGuid>,
    },
    JumpCharge {
        spell_id: i32,
        target_guid: ObjectGuid,
        speed_xy: i32,
    },
    CreatePersonalSceneObject {
        spell_id: i32,
        scene_id: u32,
        private_owner: ObjectGuid,
    },
    CreateTraitTreeConfig {
        spell_id: i32,
        trait_tree_id: u32,
        target_guid: ObjectGuid,
    },
    ChangeActiveCombatTraitConfig {
        spell_id: i32,
        target_guid: ObjectGuid,
        damage_arg: i32,
    },
}

static PENDING_BATCH7_SIGNALS: LazyLock<Mutex<HashMap<ObjectGuid, Vec<SpellBatch7SignalLikeCpp>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn push_spell_batch7_signal_like_cpp(
    player_guid: ObjectGuid,
    signal: SpellBatch7SignalLikeCpp,
) {
    if let Ok(mut guard) = PENDING_BATCH7_SIGNALS.lock() {
        guard.entry(player_guid).or_default().push(signal);
    }
}

#[must_use]
pub fn take_spell_batch7_signals_like_cpp(
    player_guid: ObjectGuid,
) -> Vec<SpellBatch7SignalLikeCpp> {
    PENDING_BATCH7_SIGNALS
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(&player_guid))
        .unwrap_or_default()
}

/// Unified, deduplicated consumer plan drained from deferred Batch 5–7 spell signal queues
/// for one player.
///
/// Outer session/world consumers inspect the structured flags (`refresh_player_phase`,
/// `refresh_zone_auras`, `unlock_guild_vault_tabs`, `heal_battle_pet_pcts`,
/// `enable_battle_pets`) and handle remaining signals in order without touching individual
/// queue locks or skipping authoritative checks (e.g., copper deduction and permission checks
/// in `Guild::HandleBuyBankTab` for `unlock_guild_vault_tabs`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpellDeferredSignalPlanLikeCpp {
    pub refresh_player_phase: bool,
    pub refresh_zone_auras: bool,
    pub unlock_guild_vault_tabs: Vec<u8>,
    pub heal_battle_pet_pcts: Vec<u8>,
    pub enable_battle_pets: bool,
    pub remaining_batch5: Vec<SpellBatch5SignalLikeCpp>,
    pub remaining_batch6: Vec<SpellBatch6SignalLikeCpp>,
    pub remaining_batch7: Vec<SpellBatch7SignalLikeCpp>,
}

impl SpellDeferredSignalPlanLikeCpp {
    /// Returns `true` when no deferred signals or actions were pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.refresh_player_phase
            && !self.refresh_zone_auras
            && self.unlock_guild_vault_tabs.is_empty()
            && self.heal_battle_pet_pcts.is_empty()
            && !self.enable_battle_pets
            && self.remaining_batch5.is_empty()
            && self.remaining_batch6.is_empty()
            && self.remaining_batch7.is_empty()
    }
}

/// Drain all pending Batch 5–7 deferred spell signals for `player_guid` and classify them into
/// a single [`SpellDeferredSignalPlanLikeCpp`]. Acquires each batch queue lock strictly once in
/// ascending order (`5 -> 6 -> 7`) with no overlap.
#[must_use]
pub fn take_and_classify_spell_batch_signals_like_cpp(
    player_guid: ObjectGuid,
) -> SpellDeferredSignalPlanLikeCpp {
    let mut plan = SpellDeferredSignalPlanLikeCpp::default();
    for sig in take_spell_batch5_signals_like_cpp(player_guid) {
        match sig {
            SpellBatch5SignalLikeCpp::UpdatePlayerPhase {
                include_zone_auras, ..
            } => {
                plan.refresh_player_phase = true;
                plan.refresh_zone_auras |= include_zone_auras;
            }
            SpellBatch5SignalLikeCpp::HealBattlePetsPct { pct } => {
                plan.heal_battle_pet_pcts.push(pct);
            }
            SpellBatch5SignalLikeCpp::EnableBattlePets { .. } => {
                plan.enable_battle_pets = true;
            }
            other => plan.remaining_batch5.push(other),
        }
    }
    for sig in take_spell_batch6_signals_like_cpp(player_guid) {
        match sig {
            SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index } => {
                if !plan.unlock_guild_vault_tabs.contains(&tab_index) {
                    plan.unlock_guild_vault_tabs.push(tab_index);
                }
            }
            other => plan.remaining_batch6.push(other),
        }
    }
    plan.remaining_batch7 = take_spell_batch7_signals_like_cpp(player_guid);
    plan
}

/// Discard all pending Batch 5–7 deferred spell signals for `player_guid` (e.g. on logout).
pub fn clear_all_spell_batch_signals_like_cpp(player_guid: ObjectGuid) {
    let _ = take_spell_batch5_signals_like_cpp(player_guid);
    let _ = take_spell_batch6_signals_like_cpp(player_guid);
    let _ = take_spell_batch7_signals_like_cpp(player_guid);
}

/// Drain and classify pending Batch 5–7 deferred spell signals for `player_guid`, immediately
/// refreshing peer visibility when `UpdatePlayerPhase` or `UpdateZoneAurasAndPhases` was queued
/// (`PhasingHandler::OnConditionChange`), with zero queue lock held during notification.
#[must_use]
pub fn drain_and_apply_deferred_spell_phase_signals_like_cpp<H: crate::SpellEffectHostLikeCpp>(
    host: &H,
    player_guid: ObjectGuid,
) -> SpellDeferredSignalPlanLikeCpp {
    let plan = take_and_classify_spell_batch_signals_like_cpp(player_guid);
    if plan.refresh_player_phase {
        crate::effect_session::notify_other_players_visibility_changed_like_cpp(host);
    }
    plan
}

/// Returns whether `effect` is handled by the Wave P2.62 Batch 7 direct-effect dispatcher.
pub(super) const fn is_batch7_effect_like_cpp(effect: u32) -> bool {
    matches!(
        effect,
        effect_types::SPELL_EFFECT_SUMMON_CHANGE_ITEM
            | effect_types::SPELL_EFFECT_TRANS_DOOR
            | effect_types::SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE
            | effect_types::SPELL_EFFECT_CREATE_SCENE_OBJECT
            | effect_types::SPELL_EFFECT_PLAY_SCENE
            | effect_types::SPELL_EFFECT_CREATE_CONVERSATION
            | effect_types::SPELL_EFFECT_JUMP_CHARGE
            | effect_types::SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION
            | effect_types::SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT
            | effect_types::SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG
            | effect_types::SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG
    )
}

/// Dispatch Wave P2.62 Batch 7 direct spell effects.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_batch7_effect_like_cpp(
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    misc_value_1: i32,
    effect_item_type: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    match effect_type {
        effect_types::SPELL_EFFECT_SUMMON_CHANGE_ITEM => {
            // C++ `Spell::EffectSummonChangeItem` (`SpellEffects.cpp:1689`): `effectInfo->ItemType`.
            let item_entry = u32::try_from(effect_item_type)
                .ok()
                .filter(|&v| v > 0)
                .or_else(|| u32::try_from(misc_value_1).ok().filter(|&v| v > 0))
                .unwrap_or(0);
            if item_entry == 0 {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::SummonChangeItem {
                    spell_id,
                    item_entry,
                },
            );
            debug!(
                spell_id,
                item_entry, "SPELL_EFFECT_SUMMON_CHANGE_ITEM queued"
            );
        }
        effect_types::SPELL_EFFECT_TRANS_DOOR => {
            let gameobject_entry = u32::try_from(misc_value_1).unwrap_or(0);
            if gameobject_entry == 0 {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::SummonTransDoor {
                    spell_id,
                    gameobject_entry,
                },
            );
            debug!(spell_id, gameobject_entry, "SPELL_EFFECT_TRANS_DOOR queued");
        }
        effect_types::SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE => {
            let package_id = u32::try_from(misc_value_1).unwrap_or(0);
            if package_id == 0 {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::PlaySceneScriptPackage {
                    spell_id,
                    package_id,
                },
            );
            debug!(
                spell_id,
                package_id, "SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE queued"
            );
        }
        effect_types::SPELL_EFFECT_CREATE_SCENE_OBJECT => {
            let scene_id = u32::try_from(misc_value_1).unwrap_or(0);
            if scene_id == 0 {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::CreateSceneObject { spell_id, scene_id },
            );
            debug!(
                spell_id,
                scene_id, "SPELL_EFFECT_CREATE_SCENE_OBJECT queued"
            );
        }
        effect_types::SPELL_EFFECT_PLAY_SCENE => {
            let scene_id = u32::try_from(misc_value_1).unwrap_or(0);
            if scene_id == 0 {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::PlayScene { spell_id, scene_id },
            );
            debug!(spell_id, scene_id, "SPELL_EFFECT_PLAY_SCENE queued");
        }
        effect_types::SPELL_EFFECT_CREATE_CONVERSATION
        | effect_types::SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION => {
            let conversation_id = u32::try_from(misc_value_1).unwrap_or(0);
            if conversation_id == 0 {
                return;
            }
            let private_owner = (effect_type
                == effect_types::SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION)
                .then_some(if target_guid.is_empty() {
                    player_guid
                } else {
                    target_guid
                });
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::CreateConversation {
                    spell_id,
                    conversation_id,
                    private_owner,
                },
            );
            debug!(
                spell_id,
                conversation_id,
                ?private_owner,
                "Conversation spell effect queued"
            );
        }
        effect_types::SPELL_EFFECT_JUMP_CHARGE => {
            if target_guid.is_empty() || target_guid == player_guid {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::JumpCharge {
                    spell_id,
                    target_guid,
                    speed_xy: base_points.max(0),
                },
            );
            debug!(spell_id, "SPELL_EFFECT_JUMP_CHARGE queued");
        }
        effect_types::SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT => {
            // C++ `Spell::EffectCreatePrivateSceneObject` (`SpellEffects.cpp:5681-5700`):
            // passes `unitCaster->GetGUID()` as the private owner.
            let scene_id = u32::try_from(misc_value_1).unwrap_or(0);
            if scene_id == 0 || player_guid.is_empty() {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::CreatePersonalSceneObject {
                    spell_id,
                    scene_id,
                    private_owner: player_guid,
                },
            );
            debug!(
                spell_id,
                scene_id, "SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT queued"
            );
        }
        effect_types::SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG => {
            // C++ `Spell::EffectCreateTraitTreeConfig` (`SpellEffects.cpp:5905-5928`):
            // requires a player target and a positive `TraitTree` ID in `MiscValue`.
            let trait_tree_id = u32::try_from(misc_value_1).unwrap_or(0);
            if trait_tree_id == 0 || !target_guid.is_player() {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::CreateTraitTreeConfig {
                    spell_id,
                    trait_tree_id,
                    target_guid,
                },
            );
            debug!(
                spell_id,
                trait_tree_id, "SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG queued"
            );
        }
        effect_types::SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG => {
            // C++ `Spell::EffectChangeActiveCombatTraitConfig` (`SpellEffects.cpp:5930-5944`):
            // requires a player target and forwards `damage` to `Player::UpdateTraitConfig`.
            if !target_guid.is_player() {
                return;
            }
            push_spell_batch7_signal_like_cpp(
                player_guid,
                SpellBatch7SignalLikeCpp::ChangeActiveCombatTraitConfig {
                    spell_id,
                    target_guid,
                    damage_arg: base_points,
                },
            );
            debug!(
                spell_id,
                base_points, "SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG queued"
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch7_spell_effects_route_signals_and_reject_invalid_inputs() {
        for eff in [
            effect_types::SPELL_EFFECT_SUMMON_CHANGE_ITEM,
            effect_types::SPELL_EFFECT_TRANS_DOOR,
            effect_types::SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE,
            effect_types::SPELL_EFFECT_CREATE_SCENE_OBJECT,
            effect_types::SPELL_EFFECT_PLAY_SCENE,
            effect_types::SPELL_EFFECT_CREATE_CONVERSATION,
            effect_types::SPELL_EFFECT_JUMP_CHARGE,
            effect_types::SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION,
            effect_types::SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT,
            effect_types::SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG,
            effect_types::SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG,
        ] {
            assert!(is_batch7_effect_like_cpp(eff));
        }

        let player = ObjectGuid::create_player(1, 62_001);
        let target = ObjectGuid::create_player(1, 62_002);
        dispatch_batch7_effect_like_cpp(
            1,
            effect_types::SPELL_EFFECT_TRANS_DOOR,
            0,
            0,
            0,
            player,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            2,
            effect_types::SPELL_EFFECT_JUMP_CHARGE,
            0,
            0,
            0,
            player,
            player,
        );
        assert!(take_spell_batch7_signals_like_cpp(player).is_empty());

        dispatch_batch7_effect_like_cpp(
            10,
            effect_types::SPELL_EFFECT_SUMMON_CHANGE_ITEM,
            0,
            999,
            5507,
            player,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            11,
            effect_types::SPELL_EFFECT_TRANS_DOOR,
            0,
            180_000,
            0,
            player,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            12,
            effect_types::SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE,
            0,
            900,
            0,
            player,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            13,
            effect_types::SPELL_EFFECT_CREATE_SCENE_OBJECT,
            0,
            901,
            0,
            player,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            14,
            effect_types::SPELL_EFFECT_PLAY_SCENE,
            0,
            902,
            0,
            player,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            15,
            effect_types::SPELL_EFFECT_CREATE_CONVERSATION,
            0,
            300,
            0,
            target,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            16,
            effect_types::SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION,
            0,
            301,
            0,
            target,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            17,
            effect_types::SPELL_EFFECT_JUMP_CHARGE,
            42,
            0,
            0,
            target,
            player,
        );

        let drained = take_spell_batch7_signals_like_cpp(player);
        assert_eq!(drained.len(), 8);
        assert_eq!(
            drained[0],
            SpellBatch7SignalLikeCpp::SummonChangeItem {
                spell_id: 10,
                item_entry: 5507,
            }
        );
        assert_eq!(
            drained[5],
            SpellBatch7SignalLikeCpp::CreateConversation {
                spell_id: 15,
                conversation_id: 300,
                private_owner: None,
            }
        );
        assert_eq!(
            drained[6],
            SpellBatch7SignalLikeCpp::CreateConversation {
                spell_id: 16,
                conversation_id: 301,
                private_owner: Some(target),
            }
        );
        assert_eq!(
            drained[7],
            SpellBatch7SignalLikeCpp::JumpCharge {
                spell_id: 17,
                target_guid: target,
                speed_xy: 42,
            }
        );

        // Wave P2.65 final 3 active non-scripted C++ `SpellEffectHandlers` entries.
        let creature = ObjectGuid::create_creature_like_cpp(1, 0, 100, 1);
        dispatch_batch7_effect_like_cpp(
            18,
            effect_types::SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT,
            0,
            0,
            0,
            target,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            19,
            effect_types::SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG,
            0,
            0,
            0,
            target,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            20,
            effect_types::SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG,
            0,
            77,
            0,
            creature,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            21,
            effect_types::SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG,
            5,
            0,
            0,
            creature,
            player,
        );
        assert!(take_spell_batch7_signals_like_cpp(player).is_empty());

        dispatch_batch7_effect_like_cpp(
            22,
            effect_types::SPELL_EFFECT_CREATE_PERSONAL_SCENE_OBJECT,
            0,
            903,
            0,
            target,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            23,
            effect_types::SPELL_EFFECT_CREATE_TRAIT_TREE_CONFIG,
            0,
            77,
            0,
            target,
            player,
        );
        dispatch_batch7_effect_like_cpp(
            24,
            effect_types::SPELL_EFFECT_CHANGE_ACTIVE_COMBAT_TRAIT_CONFIG,
            12,
            0,
            0,
            target,
            player,
        );

        // Unified Batch 5–7 deferred signal consumer plan.
        use super::super::wotlk_effects_batch5::push_spell_batch5_signal_like_cpp;
        use super::super::wotlk_effects_batch6::push_spell_batch6_signal_like_cpp;
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::UpdatePlayerPhase {
                spell_id: 1,
                include_zone_auras: false,
            },
        );
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::UpdatePlayerPhase {
                spell_id: 2,
                include_zone_auras: true,
            },
        );
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::HealBattlePetsPct { pct: 50 },
        );
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::EnableBattlePets { spell_id: 3 },
        );
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::SendChatBroadcastText {
                broadcast_text_id: 42,
                chat_type: 12,
                target_guid: target,
                spell_id: 4,
            },
        );
        push_spell_batch6_signal_like_cpp(
            player,
            SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index: 6 },
        );
        push_spell_batch6_signal_like_cpp(
            player,
            SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index: 6 },
        );
        push_spell_batch6_signal_like_cpp(
            player,
            SpellBatch6SignalLikeCpp::UnlockGuildVaultTab { tab_index: 7 },
        );
        push_spell_batch6_signal_like_cpp(
            player,
            SpellBatch6SignalLikeCpp::CreateHeirloomItem { item_entry: 1234 },
        );

        let plan = take_and_classify_spell_batch_signals_like_cpp(player);
        assert!(!plan.is_empty());
        assert!(plan.refresh_player_phase && plan.refresh_zone_auras);
        assert_eq!(plan.heal_battle_pet_pcts, vec![50]);
        assert!(plan.enable_battle_pets);
        assert_eq!(plan.unlock_guild_vault_tabs, vec![6, 7]);
        assert_eq!(plan.remaining_batch5.len(), 1);
        assert_eq!(plan.remaining_batch6.len(), 1);
        assert_eq!(
            plan.remaining_batch7,
            vec![
                SpellBatch7SignalLikeCpp::CreatePersonalSceneObject {
                    spell_id: 22,
                    scene_id: 903,
                    private_owner: player,
                },
                SpellBatch7SignalLikeCpp::CreateTraitTreeConfig {
                    spell_id: 23,
                    trait_tree_id: 77,
                    target_guid: target,
                },
                SpellBatch7SignalLikeCpp::ChangeActiveCombatTraitConfig {
                    spell_id: 24,
                    target_guid: target,
                    damage_arg: 12,
                },
            ]
        );
        assert!(take_and_classify_spell_batch_signals_like_cpp(player).is_empty());

        push_spell_batch7_signal_like_cpp(
            player,
            SpellBatch7SignalLikeCpp::PlayScene {
                spell_id: 99,
                scene_id: 1,
            },
        );
        clear_all_spell_batch_signals_like_cpp(player);
        assert!(take_and_classify_spell_batch_signals_like_cpp(player).is_empty());

        // Selective phase-only drain pops UpdatePlayerPhase while keeping non-phase signals intact.
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::UpdatePlayerPhase {
                spell_id: 10,
                include_zone_auras: false,
            },
        );
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::HealBattlePetsPct { pct: 25 },
        );
        assert!(super::super::wotlk_effects_batch5::take_pending_phase_refresh_like_cpp(player));
        assert!(!super::super::wotlk_effects_batch5::take_pending_phase_refresh_like_cpp(player));
        assert_eq!(
            take_spell_batch5_signals_like_cpp(player),
            vec![SpellBatch5SignalLikeCpp::HealBattlePetsPct { pct: 25 }]
        );
    }
}
