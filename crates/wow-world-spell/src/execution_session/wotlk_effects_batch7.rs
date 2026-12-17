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

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use tracing::debug;
use wow_core::ObjectGuid;
use wow_data::spell::spell_effect_types as effect_types;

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
    )
}

/// Dispatch Wave P2.62 Batch 7 direct spell effects.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_batch7_effect_like_cpp(
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    misc_value_1: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    match effect_type {
        effect_types::SPELL_EFFECT_SUMMON_CHANGE_ITEM => {
            let item_entry = u32::try_from(misc_value_1).unwrap_or(0);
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
            debug!(spell_id, item_entry, "SPELL_EFFECT_SUMMON_CHANGE_ITEM queued");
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
            debug!(spell_id, package_id, "SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE queued");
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
            debug!(spell_id, scene_id, "SPELL_EFFECT_CREATE_SCENE_OBJECT queued");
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
            debug!(spell_id, conversation_id, ?private_owner, "Conversation spell effect queued");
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
        ] {
            assert!(is_batch7_effect_like_cpp(eff));
        }

        let player = ObjectGuid::create_player(1, 62_001);
        let target = ObjectGuid::create_player(1, 62_002);
        dispatch_batch7_effect_like_cpp(1, effect_types::SPELL_EFFECT_TRANS_DOOR, 0, 0, player, player);
        dispatch_batch7_effect_like_cpp(2, effect_types::SPELL_EFFECT_JUMP_CHARGE, 0, 0, player, player);
        assert!(take_spell_batch7_signals_like_cpp(player).is_empty());

        dispatch_batch7_effect_like_cpp(10, effect_types::SPELL_EFFECT_SUMMON_CHANGE_ITEM, 0, 5507, player, player);
        dispatch_batch7_effect_like_cpp(11, effect_types::SPELL_EFFECT_TRANS_DOOR, 0, 180_000, player, player);
        dispatch_batch7_effect_like_cpp(12, effect_types::SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE, 0, 900, player, player);
        dispatch_batch7_effect_like_cpp(13, effect_types::SPELL_EFFECT_CREATE_SCENE_OBJECT, 0, 901, player, player);
        dispatch_batch7_effect_like_cpp(14, effect_types::SPELL_EFFECT_PLAY_SCENE, 0, 902, player, player);
        dispatch_batch7_effect_like_cpp(15, effect_types::SPELL_EFFECT_CREATE_CONVERSATION, 0, 300, target, player);
        dispatch_batch7_effect_like_cpp(16, effect_types::SPELL_EFFECT_CREATE_PRIVATE_CONVERSATION, 0, 301, target, player);
        dispatch_batch7_effect_like_cpp(17, effect_types::SPELL_EFFECT_JUMP_CHARGE, 42, 0, target, player);

        let drained = take_spell_batch7_signals_like_cpp(player);
        assert_eq!(drained.len(), 8);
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
    }
}
