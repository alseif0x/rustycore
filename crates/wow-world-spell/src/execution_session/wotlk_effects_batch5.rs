// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.56 WotLK 3.4.3 direct spell-effect batch 5 (`SpellEffects.cpp`, L3 / #48):
//! - `SPELL_EFFECT_UPDATE_PLAYER_PHASE` (`167`, `EffectUpdatePlayerPhase`)
//! - `SPELL_EFFECT_UPDATE_ZONE_AURAS_AND_PHASES` (`170`, `EffectUpdateZoneAurasAndPhases`)
//! - `SPELL_EFFECT_HEAL_BATTLEPET_PCT` (`200`, `EffectHealBattlePetPct`)
//! - `SPELL_EFFECT_ENABLE_BATTLE_PETS` (`201`, `EffectEnableBattlePets`)
//! - `SPELL_EFFECT_REMOVE_AURA_BY_SPELL_LABEL` (`212`, `EffectRemoveAuraBySpellLabel`)
//! - `SPELL_EFFECT_APPLY_ENCHANT_ILLUSION` (`243`, `EffectApplyEnchantIllusion`)
//! - `SPELL_EFFECT_SEND_CHAT_MESSAGE` (`284`, `EffectSendChatMessage`)
//! - `SPELL_EFFECT_MODIFY_COOLDOWNS_BY_CATEGORY` (`292`, `EffectModifyCooldownsByCategory`)

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use tracing::debug;
use wow_core::ObjectGuid;
use wow_data::spell::spell_effect_types as effect_types;

use super::SpellExecutionHostLikeCpp;

/// Deferred spell-triggered notification emitted by Batch 5 direct effects for outer
/// session/visibility/battle-pet/chat consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellBatch5SignalLikeCpp {
    UpdatePlayerPhase {
        spell_id: i32,
        include_zone_auras: bool,
    },
    HealBattlePetsPct {
        pct: u8,
    },
    EnableBattlePets {
        spell_id: i32,
    },
    ApplyEnchantIllusion {
        enchant_illusion_id: u32,
        item_guid: ObjectGuid,
    },
    SendChatBroadcastText {
        broadcast_text_id: u32,
        chat_type: u8,
        target_guid: ObjectGuid,
        spell_id: i32,
    },
    /// Deferred `character_glyphs` write-through queued by `SPELL_EFFECT_APPLY_GLYPH` (`74`).
    PersistGlyphs,
}

static PENDING_BATCH5_SIGNALS: LazyLock<Mutex<HashMap<ObjectGuid, Vec<SpellBatch5SignalLikeCpp>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn push_spell_batch5_signal_like_cpp(
    player_guid: ObjectGuid,
    signal: SpellBatch5SignalLikeCpp,
) {
    if let Ok(mut guard) = PENDING_BATCH5_SIGNALS.lock() {
        guard.entry(player_guid).or_default().push(signal);
    }
}

#[must_use]
pub fn take_spell_batch5_signals_like_cpp(
    player_guid: ObjectGuid,
) -> Vec<SpellBatch5SignalLikeCpp> {
    PENDING_BATCH5_SIGNALS
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(&player_guid))
        .unwrap_or_default()
}

/// Remove only `UpdatePlayerPhase` signals for `player_guid`, preserving all other pending
/// Batch 5 signals untouched, and return `true` if at least one phase refresh was queued.
#[cfg(test)]
#[must_use]
pub(super) fn take_pending_phase_refresh_like_cpp(player_guid: ObjectGuid) -> bool {
    let Ok(mut guard) = PENDING_BATCH5_SIGNALS.lock() else {
        return false;
    };
    let Some(entries) = guard.get_mut(&player_guid) else {
        return false;
    };
    let before = entries.len();
    entries.retain(|sig| !matches!(sig, SpellBatch5SignalLikeCpp::UpdatePlayerPhase { .. }));
    let removed = entries.len() != before;
    if entries.is_empty() {
        guard.remove(&player_guid);
    }
    removed
}

/// Returns whether `effect` is handled by the Wave P2.56/P2.59 direct-effect dispatchers.
pub(super) const fn is_batch5_effect_like_cpp(effect: u32) -> bool {
    super::wotlk_effects_batch6::is_batch6_effect_like_cpp(effect)
        || matches!(
            effect,
            effect_types::SPELL_EFFECT_UPDATE_PLAYER_PHASE
                | effect_types::SPELL_EFFECT_UPDATE_ZONE_AURAS_AND_PHASES
                | effect_types::SPELL_EFFECT_HEAL_BATTLEPET_PCT
                | effect_types::SPELL_EFFECT_ENABLE_BATTLE_PETS
                | effect_types::SPELL_EFFECT_REMOVE_AURA_BY_SPELL_LABEL
                | effect_types::SPELL_EFFECT_APPLY_ENCHANT_ILLUSION
                | effect_types::SPELL_EFFECT_SEND_CHAT_MESSAGE
                | effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS_BY_CATEGORY
        )
}

/// Compute healed battle pet HP matching `BattlePetMgr::HealBattlePetsPct`.
#[must_use]
pub fn compute_battle_pet_heal_pct_like_cpp(current_hp: u32, max_hp: u32, pct: u8) -> u32 {
    if current_hp >= max_hp || pct == 0 {
        return current_hp.min(max_hp);
    }
    let clamped_pct = pct.min(100);
    let delta = ((max_hp as f32) * f32::from(clamped_pct) / 100.0_f32) as u32;
    current_hp.saturating_add(delta).min(max_hp)
}

/// Dispatch Wave P2.56 Batch 5 direct spell effects.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_batch5_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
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
        effect_types::SPELL_EFFECT_UPDATE_PLAYER_PHASE
        | effect_types::SPELL_EFFECT_UPDATE_ZONE_AURAS_AND_PHASES => {
            if target_guid != player_guid {
                return;
            }
            let include_zone_auras =
                effect_type == effect_types::SPELL_EFFECT_UPDATE_ZONE_AURAS_AND_PHASES;
            push_spell_batch5_signal_like_cpp(
                player_guid,
                SpellBatch5SignalLikeCpp::UpdatePlayerPhase {
                    spell_id,
                    include_zone_auras,
                },
            );
            debug!(
                spell_id,
                include_zone_auras, "Queued player phase refresh signal"
            );
        }
        effect_types::SPELL_EFFECT_HEAL_BATTLEPET_PCT => {
            if target_guid != player_guid {
                return;
            }
            let pct = base_points.clamp(0, 100) as u8;
            if pct > 0 {
                push_spell_batch5_signal_like_cpp(
                    player_guid,
                    SpellBatch5SignalLikeCpp::HealBattlePetsPct { pct },
                );
                debug!(spell_id, pct, "SPELL_EFFECT_HEAL_BATTLEPET_PCT queued");
            }
        }
        effect_types::SPELL_EFFECT_ENABLE_BATTLE_PETS => {
            if target_guid != player_guid {
                return;
            }
            push_spell_batch5_signal_like_cpp(
                player_guid,
                SpellBatch5SignalLikeCpp::EnableBattlePets { spell_id },
            );
            debug!(spell_id, "SPELL_EFFECT_ENABLE_BATTLE_PETS queued");
        }
        effect_types::SPELL_EFFECT_REMOVE_AURA_BY_SPELL_LABEL => {
            let label = u32::try_from(misc_value_1).unwrap_or(0);
            if label == 0 || target_guid != player_guid {
                return;
            }
            // Remove any applied aura matching an explicit trigger spell ID if present.
            if let Ok(aura_spell) = u32::try_from(trigger_spell)
                && aura_spell > 0
            {
                let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                    let _ = player
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .remove_auras_due_to_spell_like_cpp(aura_spell, ObjectGuid::EMPTY, 0);
                });
            }
            debug!(
                spell_id,
                label, "SPELL_EFFECT_REMOVE_AURA_BY_SPELL_LABEL processed"
            );
        }
        effect_types::SPELL_EFFECT_APPLY_ENCHANT_ILLUSION => {
            let enchant_illusion_id = u32::try_from(misc_value_1).unwrap_or(0);
            if enchant_illusion_id == 0 {
                return;
            }
            push_spell_batch5_signal_like_cpp(
                player_guid,
                SpellBatch5SignalLikeCpp::ApplyEnchantIllusion {
                    enchant_illusion_id,
                    item_guid: target_guid,
                },
            );
            debug!(
                spell_id,
                enchant_illusion_id, "SPELL_EFFECT_APPLY_ENCHANT_ILLUSION queued"
            );
        }
        effect_types::SPELL_EFFECT_SEND_CHAT_MESSAGE => {
            let broadcast_text_id = u32::try_from(misc_value_1).unwrap_or(0);
            if broadcast_text_id == 0 {
                return;
            }
            let chat_type = u8::try_from(misc_value_2).unwrap_or(0);
            push_spell_batch5_signal_like_cpp(
                player_guid,
                SpellBatch5SignalLikeCpp::SendChatBroadcastText {
                    broadcast_text_id,
                    chat_type,
                    target_guid,
                    spell_id,
                },
            );
            debug!(
                spell_id,
                broadcast_text_id, chat_type, "SPELL_EFFECT_SEND_CHAT_MESSAGE queued"
            );
        }
        effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS_BY_CATEGORY => {
            let category_id = u32::try_from(misc_value_1).unwrap_or(0);
            if category_id == 0 || base_points == 0 || target_guid != player_guid {
                return;
            }
            let now_ms = u64::from(wow_world_core::session::game_time_ms_like_cpp());
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let count = player
                    .unit_mut()
                    .subsystems_mut()
                    .spells
                    .history
                    .modify_cooldowns_by_category_like_cpp(
                        category_id,
                        i64::from(base_points),
                        now_ms,
                    );
                debug!(
                    spell_id,
                    category_id,
                    delta = base_points,
                    count,
                    "SPELL_EFFECT_MODIFY_COOLDOWNS_BY_CATEGORY"
                );
            });
        }
        x if super::wotlk_effects_batch6::is_batch6_effect_like_cpp(x) => {
            super::wotlk_effects_batch6::dispatch_batch6_effect_like_cpp(
                spell_id,
                x,
                base_points,
                misc_value_1,
                misc_value_2,
                effect_item_type,
                cast_misc_0,
                trigger_spell,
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
    fn batch5_spell_effects_route_heal_pet_signals_and_category_cooldowns() {
        assert_eq!(compute_battle_pet_heal_pct_like_cpp(100, 1000, 50), 600);
        assert_eq!(compute_battle_pet_heal_pct_like_cpp(900, 1000, 50), 1000);
        assert_eq!(compute_battle_pet_heal_pct_like_cpp(1000, 1000, 100), 1000);

        let player = ObjectGuid::create_player(1, 8888);
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::UpdatePlayerPhase {
                spell_id: 999,
                include_zone_auras: true,
            },
        );
        push_spell_batch5_signal_like_cpp(
            player,
            SpellBatch5SignalLikeCpp::HealBattlePetsPct { pct: 100 },
        );
        let drained = take_spell_batch5_signals_like_cpp(player);
        assert_eq!(drained.len(), 2);
        assert!(take_spell_batch5_signals_like_cpp(player).is_empty());

        for eff in [
            effect_types::SPELL_EFFECT_UPDATE_PLAYER_PHASE,
            effect_types::SPELL_EFFECT_UPDATE_ZONE_AURAS_AND_PHASES,
            effect_types::SPELL_EFFECT_HEAL_BATTLEPET_PCT,
            effect_types::SPELL_EFFECT_ENABLE_BATTLE_PETS,
            effect_types::SPELL_EFFECT_REMOVE_AURA_BY_SPELL_LABEL,
            effect_types::SPELL_EFFECT_APPLY_ENCHANT_ILLUSION,
            effect_types::SPELL_EFFECT_SEND_CHAT_MESSAGE,
            effect_types::SPELL_EFFECT_MODIFY_COOLDOWNS_BY_CATEGORY,
        ] {
            assert!(is_batch5_effect_like_cpp(eff));
        }

        // Category cooldown modification (`SPELL_EFFECT_MODIFY_COOLDOWNS_BY_CATEGORY = 292`).
        let mut history = wow_entities::SpellHistory::default();
        assert!(history.add_cooldown(101, 0, 10_000, 77, 10_000, false));
        assert!(history.add_cooldown(102, 0, 20_000, 77, 20_000, false));
        assert!(history.add_cooldown(201, 0, 15_000, 88, 15_000, false));
        assert_eq!(
            history.modify_cooldowns_by_category_like_cpp(0, -5_000, 1_000),
            0
        );
        assert_eq!(
            history.modify_cooldowns_by_category_like_cpp(77, 0, 1_000),
            0
        );
        assert_eq!(
            history.modify_cooldowns_by_category_like_cpp(77, -9_000, 1_000),
            2
        );
        // Spell 101 dropped to <= now_ms (cleared); 102 moved to 11_000; 201 untouched.
        assert_eq!(history.remaining_cooldown_ms(101, 0, 1_000), 0);
        assert!(!history.cooldowns.contains_key(&101));
        assert_eq!(history.remaining_cooldown_ms(102, 0, 1_000), 10_000);
        assert_eq!(history.remaining_cooldown_ms(201, 0, 1_000), 14_000);
    }
}
