// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Lock-free delayed script event queue mirroring C++ `BasicEvent` subclasses
//! scheduled from `SpellScript` / `AuraScript` hooks (`EventProcessor::AddEvent`).
//!
//! The internal `Mutex` is ONLY held while pushing, draining, or clearing entries
//! and is NEVER held across `MapManager` locks, `.await`, I/O, or packet delivery.

use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;

/// Delayed script events covering the 5 C++ `BasicEvent` subclasses across
/// `Spells/*.cpp` plus generic delayed triggered casts.
#[derive(Debug, Clone, PartialEq)]
pub enum DelayedScriptEventLikeCpp {
    /// Druid `InitializeEclipseCounters` (`spell_druid.cpp`): initializes
    /// solar/lunar eclipse energy counters after aura application.
    InitializeEclipseCounters {
        caster_guid: ObjectGuid,
        spell_id: u32,
    },
    /// Spirit Healer `RecastSpiritHealChannel` (`spell_generic.cpp`): re-casts
    /// the spirit heal channel spell after a short delay.
    RecastSpiritHealChannel {
        caster_guid: ObjectGuid,
        spell_id: u32,
    },
    /// Holiday `PartyTimeEmote` (`spell_holiday.cpp`): fires periodic dance /
    /// cheer emote ticks on the target.
    PartyTimeEmote {
        target_guid: ObjectGuid,
        emote_id: u32,
        remaining_ticks: u8,
        interval_ms: u32,
    },
    /// Mage `CometStorm` (`spell_mage.cpp`): fires successive comet impacts at
    /// `dest` separated by `interval_ms`.
    CometStorm {
        caster_guid: ObjectGuid,
        target_guid: ObjectGuid,
        dest: (f32, f32, f32),
        remaining_comets: u8,
        interval_ms: u32,
        spell_id: u32,
    },
    /// Mage `Flurry` (`spell_mage.cpp`): fires successive frost bolts at
    /// `target_guid` separated by `interval_ms`.
    Flurry {
        caster_guid: ObjectGuid,
        target_guid: ObjectGuid,
        remaining_bolts: u8,
        interval_ms: u32,
        spell_id: u32,
    },
    /// Generic delayed triggered spell cast (`BasicEvent` / `ScheduleDelayedEvent`).
    CastSpellAfterDelay {
        caster_guid: ObjectGuid,
        target_guid: ObjectGuid,
        spell_id: u32,
        dest: Option<(f32, f32, f32)>,
        triggered_flags: u32,
        bp: [Option<i32>; 3],
    },
}

/// One scheduled entry waiting in [`DelayedScriptEventQueueLikeCpp`].
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledScriptEventLikeCpp {
    pub owner_guid: ObjectGuid,
    pub remaining_ms: u32,
    pub event: DelayedScriptEventLikeCpp,
}

/// Process-wide (or test-local) queue of delayed script events keyed by owner GUID.
#[derive(Debug, Default)]
pub struct DelayedScriptEventQueueLikeCpp {
    entries: Mutex<Vec<ScheduledScriptEventLikeCpp>>,
}

impl DelayedScriptEventQueueLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    /// Schedule `event` for `owner_guid` to fire after `delay_ms` milliseconds.
    pub fn schedule(
        &self,
        owner_guid: ObjectGuid,
        delay_ms: u32,
        event: DelayedScriptEventLikeCpp,
    ) {
        if owner_guid.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.entries.lock() {
            guard.push(ScheduledScriptEventLikeCpp {
                owner_guid,
                remaining_ms: delay_ms,
                event,
            });
        }
    }

    /// Advance timers for `owner_guid` by `diff_ms` and drain all due events in
    /// FIFO insertion order.
    #[must_use]
    pub fn drain_due(
        &self,
        owner_guid: ObjectGuid,
        diff_ms: u32,
    ) -> Vec<DelayedScriptEventLikeCpp> {
        if owner_guid.is_empty() {
            return Vec::new();
        }
        let Ok(mut guard) = self.entries.lock() else {
            return Vec::new();
        };
        let mut due = Vec::new();
        let mut retained = Vec::with_capacity(guard.len());
        for mut entry in guard.drain(..) {
            if entry.owner_guid == owner_guid {
                entry.remaining_ms = entry.remaining_ms.saturating_sub(diff_ms);
                if entry.remaining_ms == 0 {
                    due.push(entry.event);
                    continue;
                }
            }
            retained.push(entry);
        }
        *guard = retained;
        due
    }

    /// Advance timers for all owners matching `predicate` by `diff_ms` and drain
    /// all due `(owner_guid, event)` pairs.
    #[must_use]
    pub fn drain_due_matching(
        &self,
        diff_ms: u32,
        mut predicate: impl FnMut(ObjectGuid) -> bool,
    ) -> Vec<(ObjectGuid, DelayedScriptEventLikeCpp)> {
        let Ok(mut guard) = self.entries.lock() else {
            return Vec::new();
        };
        if guard.is_empty() {
            return Vec::new();
        }
        let mut due = Vec::new();
        let mut retained = Vec::with_capacity(guard.len());
        for mut entry in guard.drain(..) {
            if predicate(entry.owner_guid) {
                entry.remaining_ms = entry.remaining_ms.saturating_sub(diff_ms);
                if entry.remaining_ms == 0 {
                    due.push((entry.owner_guid, entry.event));
                    continue;
                }
            }
            retained.push(entry);
        }
        *guard = retained;
        due
    }

    /// Remove every pending delayed event owned by `owner_guid` (logout/death/despawn).
    pub fn clear_for_owner(&self, owner_guid: ObjectGuid) -> usize {
        if owner_guid.is_empty() {
            return 0;
        }
        let Ok(mut guard) = self.entries.lock() else {
            return 0;
        };
        let before = guard.len();
        guard.retain(|entry| entry.owner_guid != owner_guid);
        before.saturating_sub(guard.len())
    }

    /// Count pending events owned by `owner_guid` (tests & diagnostics).
    #[must_use]
    pub fn pending_count_for_owner(&self, owner_guid: ObjectGuid) -> usize {
        let Ok(guard) = self.entries.lock() else {
            return 0;
        };
        guard
            .iter()
            .filter(|entry| entry.owner_guid == owner_guid)
            .count()
    }
}

static GLOBAL_DELAYED_SCRIPT_EVENTS: LazyLock<DelayedScriptEventQueueLikeCpp> =
    LazyLock::new(DelayedScriptEventQueueLikeCpp::new);

/// Access the process-wide delayed script event queue.
#[must_use]
pub fn global_delayed_script_event_queue_like_cpp() -> &'static DelayedScriptEventQueueLikeCpp {
    &GLOBAL_DELAYED_SCRIPT_EVENTS
}

/// Schedule a delayed script event on the process-wide queue.
pub fn schedule_delayed_script_event_like_cpp(
    owner_guid: ObjectGuid,
    delay_ms: u32,
    event: DelayedScriptEventLikeCpp,
) {
    GLOBAL_DELAYED_SCRIPT_EVENTS.schedule(owner_guid, delay_ms, event);
}

/// Advance and drain due delayed script events for `owner_guid`.
#[must_use]
pub fn drain_due_delayed_script_events_like_cpp(
    owner_guid: ObjectGuid,
    diff_ms: u32,
) -> Vec<DelayedScriptEventLikeCpp> {
    GLOBAL_DELAYED_SCRIPT_EVENTS.drain_due(owner_guid, diff_ms)
}

/// Clear all delayed script events owned by `owner_guid`.
pub fn clear_delayed_script_events_for_owner_like_cpp(owner_guid: ObjectGuid) -> usize {
    GLOBAL_DELAYED_SCRIPT_EVENTS.clear_for_owner(owner_guid)
}

/// Queue `CastSpell` or `ScheduleDelayedEvent` actions emitted from a non-host
/// aura hook (`apply.rs` / `remove.rs`) onto the lock-free delayed event queue
/// for immediate pickup outside all map locks.
pub fn queue_deferred_script_actions_like_cpp(
    owner_guid: ObjectGuid,
    actions: Vec<super::hooks::ScriptActionLikeCpp>,
) {
    use super::hooks::ScriptActionLikeCpp;
    for action in actions {
        match action {
            ScriptActionLikeCpp::ScheduleDelayedEvent {
                owner_guid: explicit_owner,
                delay_ms,
                event,
            } => {
                let target_owner = if explicit_owner.is_empty() {
                    owner_guid
                } else {
                    explicit_owner
                };
                schedule_delayed_script_event_like_cpp(target_owner, delay_ms, event);
            }
            ScriptActionLikeCpp::CastSpell {
                caster,
                target,
                spell_id,
                dest,
                triggered_flags,
                bp,
                ..
            } => {
                let eff_caster = if caster.is_empty() {
                    owner_guid
                } else {
                    caster
                };
                schedule_delayed_script_event_like_cpp(
                    eff_caster,
                    0,
                    DelayedScriptEventLikeCpp::CastSpellAfterDelay {
                        caster_guid: eff_caster,
                        target_guid: target,
                        spell_id,
                        dest,
                        triggered_flags,
                        bp,
                    },
                );
            }
            _ => {}
        }
    }
}
