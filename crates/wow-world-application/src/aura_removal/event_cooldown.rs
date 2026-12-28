// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Event-start cooldown lifecycle (`SPELL_ATTR0_COOLDOWN_ON_EVENT = 0x0200_0000`,
//! `SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT = 0x04`):
//! - `Aura::_ApplyForTarget` (`SpellAuras.cpp:559-566`): starts caster `on_hold`
//!   cooldown on initial player-cast aura application (no `SpellCooldown` packet).
//! - `Aura::_UnapplyForTarget` (`SpellAuras.cpp:592-594`): triggers caster
//!   `SpellHistory::SendCooldownEvent` (`SpellHistory.cpp:529-552`), publishing
//!   `SMSG_COOLDOWN_EVENT` for player owners and starting the real countdown.

use wow_core::ObjectGuid;
use wow_packet::packets::spell::CooldownEvent;

use super::AuraRemovalCxLikeCpp;

const SPELL_ATTR0_COOLDOWN_ON_EVENT_LIKE_CPP: u32 = 0x0200_0000;
const SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT_LIKE_CPP: i32 = 0x04;

impl AuraRemovalCxLikeCpp<'_> {
    fn is_cooldown_started_on_event_like_cpp(&self, spell_id: i32, difficulty_id: u8) -> bool {
        let Some(spell_store) = self.spell_store.map(|store| store.as_ref()) else {
            return false;
        };
        if spell_store.has_attribute_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            self.difficulty_store,
            0,
            SPELL_ATTR0_COOLDOWN_ON_EVENT_LIKE_CPP,
        ) {
            return true;
        }
        let Ok(spell_u32) = u32::try_from(spell_id) else {
            return false;
        };
        let category_id = spell_store
            .category_id_at_difficulty(spell_u32, difficulty_id, self.difficulty_store)
            .unwrap_or(0);
        if category_id == 0 {
            return false;
        }
        self.spell_category_store
            .and_then(|store| store.get(category_id))
            .is_some_and(|cat| {
                cat.flags & SPELL_CATEGORY_FLAG_COOLDOWN_STARTS_ON_EVENT_LIKE_CPP != 0
            })
    }

    fn resolve_event_cooldown_tuple_like_cpp(
        &self,
        spell_id: u32,
        difficulty_id: u8,
    ) -> (u64, u32, u64) {
        let Some(spell_store) = self.spell_store.map(|store| store.as_ref()) else {
            return (0, 0, 0);
        };
        let Ok(signed_id) = i32::try_from(spell_id) else {
            return (0, 0, 0);
        };
        let (_, recovery_ms, category_recovery_ms) = spell_store
            .cooldown_components_at_difficulty_like_cpp(
                signed_id,
                difficulty_id,
                self.difficulty_store,
            )
            .unwrap_or_else(|_| {
                spell_store.get(signed_id).map_or((0, 0, 0), |info| {
                    (info.cooldown_ms, info.recovery_time_ms, 0)
                })
            });
        let category_id = spell_store
            .category_id_at_difficulty(spell_id, difficulty_id, self.difficulty_store)
            .unwrap_or(0);
        (
            u64::from(recovery_ms),
            category_id,
            u64::from(category_recovery_ms),
        )
    }

    /// C++ `Aura::_ApplyForTarget` (`SpellAuras.cpp:559-566`): put a player caster's
    /// `IsCooldownStartedOnEvent()` spell cooldown on hold (`on_hold = true`) when
    /// the aura is initially applied (not on stack/duration refresh).
    pub(super) fn apply_event_start_cooldown_phase_like_cpp(
        &self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        difficulty_id: u8,
        item_id: u32,
    ) {
        let Ok(spell_u32) = u32::try_from(spell_id) else {
            return;
        };
        if self.player.player_guid_like_cpp() != Some(caster_guid) {
            return;
        }
        if !self.is_cooldown_started_on_event_like_cpp(spell_id, difficulty_id) {
            return;
        }
        let (recovery_ms, category_id, category_recovery_ms) =
            self.resolve_event_cooldown_tuple_like_cpp(spell_u32, difficulty_id);
        let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
        let _ = self.player.mutate_player_spell_history_like_cpp(|history| {
            history.start_cooldown(
                now_ms,
                spell_u32,
                item_id,
                recovery_ms,
                category_id,
                category_recovery_ms,
                true,
            )
        });
    }

    /// C++ `Aura::_UnapplyForTarget` (`SpellAuras.cpp:592-594`): release an
    /// `IsCooldownStartedOnEvent()` spell from `on_hold`, start its real cooldown
    /// (and any differing spell holding the same category), and publish
    /// `SMSG_COOLDOWN_EVENT` for player owners.
    pub(super) fn unapply_event_start_cooldown_phase_like_cpp(
        &self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        difficulty_id: u8,
    ) {
        let Ok(spell_u32) = u32::try_from(spell_id) else {
            return;
        };
        if !self.is_cooldown_started_on_event_like_cpp(spell_id, difficulty_id) {
            return;
        }
        let (recovery_ms, category_id, category_recovery_ms) =
            self.resolve_event_cooldown_tuple_like_cpp(spell_u32, difficulty_id);
        let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
        if self.player.player_guid_like_cpp() == Some(caster_guid) {
            let emitted = self
                .player
                .mutate_player_spell_history_like_cpp(|history| {
                    history.send_cooldown_event_like_cpp(
                        now_ms,
                        spell_u32,
                        0,
                        recovery_ms,
                        category_id,
                        category_recovery_ms,
                        true,
                        true,
                        |other_id| {
                            self.resolve_event_cooldown_tuple_like_cpp(other_id, difficulty_id)
                        },
                    )
                })
                .unwrap_or_default();
            if self.player.is_logged_in_like_cpp() {
                let pub_cx = self.player.packet_publication_like_cpp();
                for emitted_spell_id in emitted {
                    if let Ok(signed) = i32::try_from(emitted_spell_id) {
                        pub_cx.send_packet(&CooldownEvent {
                            spell_id: signed,
                            is_pet: false,
                        });
                    }
                }
            }
        } else if caster_guid.is_creature_or_vehicle() {
            let _ = self
                .player
                .mutate_creature_spell_history_like_cpp(caster_guid, |history| {
                    history.send_cooldown_event_like_cpp(
                        now_ms,
                        spell_u32,
                        0,
                        recovery_ms,
                        category_id,
                        category_recovery_ms,
                        true,
                        false,
                        |other_id| {
                            self.resolve_event_cooldown_tuple_like_cpp(other_id, difficulty_id)
                        },
                    )
                });
        }
    }
}
