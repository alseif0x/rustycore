// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Lock-free side-effect flushers for [`ScriptActionLikeCpp`] emitted by
//! `SpellScript` and `AuraScript` hooks:
//! - [`flush_script_actions_for_player_host_like_cpp`]: full async flusher over
//!   [`SpellExecutionHostLikeCpp`] with hard recursion cap
//!   `PROC_CHAIN_HARD_LIMIT_LIKE_CPP`.
//! - [`flush_sync_script_actions_for_player_host_like_cpp`]: synchronous flusher
//!   for non-async hook sites (defers async-only actions cleanly to the delayed
//!   event queue with `delay_ms: 0`).
//! - [`flush_script_actions_for_creature_map_like_cpp`] /
//!   [`flush_script_actions_on_map_like_cpp`]: session-free map flushers.
//! - [`drain_and_execute_delayed_script_events_for_host_like_cpp`]: drains and
//!   executes due [`DelayedScriptEventLikeCpp`] timers outside all map locks.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, Ordering};

use wow_core::{ObjectGuid, Position};
use wow_entities::{SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData, TargetLocation};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;
use crate::aura_session::PROC_CHAIN_HARD_LIMIT_LIKE_CPP;
use crate::effect_session::{apply_heal_from_caster_like_cpp, apply_kill_credit_effect_like_cpp};

use super::delayed_events::{
    DelayedScriptEventLikeCpp, drain_due_delayed_script_events_like_cpp,
    schedule_delayed_script_event_like_cpp,
};
pub use super::executor_map::{
    flush_script_actions_for_creature_map_like_cpp, flush_script_actions_on_map_like_cpp,
};
use super::executor_sync::apply_sync_action_for_player_host;
use super::hooks::ScriptActionLikeCpp;

static NEXT_SCRIPT_CAST_COUNTER: AtomicI64 = AtomicI64::new(0x4100_0000);

fn next_script_cast_guid<H: SpellExecutionHostLikeCpp>(host: &H, spell_id: i32) -> ObjectGuid {
    host.next_represented_spell_cast_guid_like_cpp(spell_id)
        .unwrap_or_else(|| {
            let counter = NEXT_SCRIPT_CAST_COUNTER.fetch_add(1, Ordering::Relaxed);
            crate::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp(
                0,
                host.core().player_map_id_like_cpp(),
                spell_id,
                counter,
            )
        })
}

/// Flush synchronous script actions immediately on `host` and defer async-only
/// actions (`CastSpell`, etc.) to the zero-delay event queue for immediate pickup.
pub fn flush_sync_script_actions_for_player_host_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    actions: Vec<ScriptActionLikeCpp>,
) -> usize {
    if actions.is_empty() {
        return 0;
    }
    let Some(player_guid) = host.player_guid() else {
        return 0;
    };
    let mut executed = 0usize;
    for action in actions {
        match apply_sync_action_for_player_host(host, player_guid, action) {
            Ok(true) => executed += 1,
            Ok(false) => {}
            Err(ScriptActionLikeCpp::CastSpell {
                caster,
                target,
                spell_id,
                dest,
                triggered_flags,
                bp,
                ..
            }) => {
                let owner = if caster.is_empty() {
                    player_guid
                } else {
                    caster
                };
                schedule_delayed_script_event_like_cpp(
                    owner,
                    0,
                    DelayedScriptEventLikeCpp::CastSpellAfterDelay {
                        caster_guid: owner,
                        target_guid: target,
                        spell_id,
                        dest,
                        triggered_flags,
                        bp,
                    },
                );
                executed += 1;
            }
            Err(ScriptActionLikeCpp::ModifyHealth { target, delta }) => {
                let eff_target = if target.is_empty() {
                    player_guid
                } else {
                    target
                };
                if eff_target == player_guid && delta != 0 {
                    let after = host.core().mutate_canonical_player_like_cpp(|p| {
                        let cur = p.unit().data().health as i128;
                        let max_hp = p.unit().data().max_health as i128;
                        let next = (cur + i128::from(delta)).clamp(1, max_hp.max(1)) as u64;
                        p.unit_mut().set_health(next);
                        next
                    });
                    if let Some(hp) = after {
                        host.core()
                            .send_player_health_update_like_cpp(player_guid, hp);
                        executed += 1;
                    }
                }
            }
            Err(_) => {}
        }
    }
    executed
}

/// Async lock-free flusher for all [`ScriptActionLikeCpp`] variants on a session
/// host, guarded by `PROC_CHAIN_HARD_LIMIT_LIKE_CPP`.
pub fn flush_script_actions_for_player_host_like_cpp<'a, H: SpellExecutionHostLikeCpp>(
    host: &'a mut H,
    item_guid_generator: &'a wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &'a CreatureSpawnCatalogsLikeCpp,
    actions: Vec<ScriptActionLikeCpp>,
    recursion_depth: i32,
) -> Pin<Box<dyn Future<Output = usize> + Send + 'a>> {
    Box::pin(async move {
        if actions.is_empty() || recursion_depth >= PROC_CHAIN_HARD_LIMIT_LIKE_CPP {
            return 0;
        }
        let Some(player_guid) = host.player_guid() else {
            return 0;
        };
        let mut executed = 0usize;
        for action in actions {
            match apply_sync_action_for_player_host(host, player_guid, action) {
                Ok(true) => executed += 1,
                Ok(false) => {}
                Err(ScriptActionLikeCpp::CastSpell {
                    caster,
                    target,
                    spell_id,
                    dest,
                    triggered_flags,
                    bp,
                    original_caster,
                    triggering_aura_spell_id,
                    cast_item_guid,
                }) => {
                    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
                        continue;
                    };
                    let exists = host
                        .hub_ref()
                        .catalogs
                        .spell_store()
                        .is_some_and(|s| s.get(spell_id_i32).is_some());
                    if !exists {
                        continue;
                    }
                    let eff_caster = if caster.is_empty() {
                        player_guid
                    } else {
                        caster
                    };
                    let mut target_data = SpellTargetData {
                        unit: target,
                        ..Default::default()
                    };
                    if let Some((x, y, z)) = dest {
                        target_data.flags |= 0x0000_0040;
                        target_data.dst_location = Some(TargetLocation {
                            transport: ObjectGuid::EMPTY,
                            position: Position::new(x, y, z, 0.0),
                        });
                    }
                    let mut metadata = SpellCastMetadata::default();
                    metadata.caster_guid_override = Some(eff_caster);
                    metadata.original_caster_guid = original_caster;
                    metadata.cast_item_guid = cast_item_guid;
                    metadata.trigger_cast_flags_like_cpp = if triggered_flags != 0 {
                        triggered_flags
                    } else {
                        TRIGGERED_FULL_MASK_LIKE_CPP
                    };
                    metadata.triggered_effect_base_points_override_like_cpp = bp[0];
                    metadata.triggering_aura_spell_id_like_cpp =
                        triggering_aura_spell_id.and_then(|id| i32::try_from(id).ok());
                    metadata.proc_chain_length_like_cpp = recursion_depth.saturating_add(1);
                    metadata.trigger_depth_like_cpp =
                        (recursion_depth.saturating_add(1)).clamp(0, i32::from(u8::MAX)) as u8;
                    let cast_id = next_script_cast_guid(host, spell_id_i32);
                    if crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                        host,
                        item_guid_generator,
                        creature_spawn_catalogs,
                        spell_id_i32,
                        target,
                        cast_id,
                        SpellCastVisual::default(),
                        target_data,
                        metadata,
                    )
                    .await
                    .is_ok()
                    {
                        executed += 1;
                    }
                }
                Err(ScriptActionLikeCpp::RemoveAurasByDispelMask {
                    target,
                    dispel_mask,
                    max_count,
                }) => {
                    let eff_target = if target.is_empty() {
                        player_guid
                    } else {
                        target
                    };
                    let diff = host.core().current_map_difficulty_id_like_cpp();
                    let mut remaining = max_count.max(1) as i32;
                    for dt in 1u32..=9 {
                        if remaining <= 0 {
                            break;
                        }
                        if (dispel_mask & (1u32 << dt)) == 0 {
                            continue;
                        }
                        let removed = crate::apply_dispel_effect_like_cpp(
                            host,
                            item_guid_generator,
                            creature_spawn_catalogs,
                            0,
                            player_guid,
                            eff_target,
                            dt,
                            remaining,
                            diff,
                            false,
                        )
                        .await;
                        remaining = remaining.saturating_sub(removed as i32);
                        if removed > 0 {
                            executed += 1;
                        }
                    }
                }
                Err(ScriptActionLikeCpp::ModifyHealth { target, delta }) => {
                    let eff_target = if target.is_empty() {
                        player_guid
                    } else {
                        target
                    };
                    if delta > 0 {
                        let amt = delta.min(i64::from(u32::MAX)) as u32;
                        if apply_heal_from_caster_like_cpp(host, None, player_guid, eff_target, amt)
                            .await
                            .is_ok()
                        {
                            executed += 1;
                        }
                    } else if delta < 0 {
                        let dmg = delta.unsigned_abs().min(u64::from(u32::MAX)) as u32;
                        if eff_target == player_guid {
                            let ctx =
                                wow_entities::PlayerDeathOperationContext::new(player_guid, false);
                            if crate::SpellClickHostLikeCpp::apply_native_player_damage_like_cpp(
                                host,
                                dmg,
                                ctx,
                                creature_spawn_catalogs,
                                item_guid_generator,
                            )
                            .await
                            .is_ok()
                            {
                                executed += 1;
                            }
                        } else if host
                            .apply_damage_from_caster_like_cpp(
                                item_guid_generator,
                                None,
                                player_guid,
                                eff_target,
                                dmg,
                                ObjectGuid::EMPTY,
                                0,
                            )
                            .await
                            .is_ok()
                        {
                            executed += 1;
                        }
                    }
                }
                Err(ScriptActionLikeCpp::KillCredit {
                    player,
                    creature_entry,
                }) => {
                    let eff_player = if player.is_empty() {
                        player_guid
                    } else {
                        player
                    };
                    if apply_kill_credit_effect_like_cpp(
                        host,
                        item_guid_generator,
                        eff_player,
                        creature_entry as i32,
                        false,
                    )
                    .await
                    .is_ok()
                    {
                        executed += 1;
                    }
                }
                Err(ScriptActionLikeCpp::Teleport {
                    target,
                    map_id,
                    x,
                    y,
                    z,
                    o,
                }) => {
                    let eff_target = if target.is_empty() {
                        player_guid
                    } else {
                        target
                    };
                    if eff_target == player_guid {
                        host.teleport_to(u32::from(map_id), Position::new(x, y, z, o))
                            .await;
                        executed += 1;
                    }
                }
                Err(_) => {}
            }
        }
        executed
    })
}

/// Drain and execute due delayed script events for `owner_guid` on a session host.
pub async fn drain_and_execute_delayed_script_events_for_host_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    owner_guid: ObjectGuid,
    diff_ms: u32,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) -> usize {
    let due = drain_due_delayed_script_events_like_cpp(owner_guid, diff_ms);
    if due.is_empty() {
        return 0;
    }
    let mut actions = Vec::with_capacity(due.len());
    for event in due {
        match event {
            DelayedScriptEventLikeCpp::CastSpellAfterDelay {
                caster_guid,
                target_guid,
                spell_id,
                dest,
                triggered_flags,
                bp,
            } => actions.push(ScriptActionLikeCpp::CastSpell {
                caster: caster_guid,
                target: target_guid,
                spell_id,
                dest,
                triggered_flags,
                bp,
                original_caster: None,
                triggering_aura_spell_id: None,
                cast_item_guid: None,
            }),
            DelayedScriptEventLikeCpp::RecastSpiritHealChannel {
                caster_guid,
                spell_id,
            }
            | DelayedScriptEventLikeCpp::InitializeEclipseCounters {
                caster_guid,
                spell_id,
            } => actions.push(ScriptActionLikeCpp::CastSpell {
                caster: caster_guid,
                target: caster_guid,
                spell_id,
                dest: None,
                triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                bp: [None; 3],
                original_caster: None,
                triggering_aura_spell_id: None,
                cast_item_guid: None,
            }),
            DelayedScriptEventLikeCpp::CometStorm {
                caster_guid,
                target_guid,
                dest,
                remaining_comets,
                interval_ms,
                spell_id,
            } => {
                actions.push(ScriptActionLikeCpp::CastSpell {
                    caster: caster_guid,
                    target: target_guid,
                    spell_id,
                    dest: Some(dest),
                    triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                    bp: [None; 3],
                    original_caster: None,
                    triggering_aura_spell_id: None,
                    cast_item_guid: None,
                });
                if remaining_comets > 1 {
                    schedule_delayed_script_event_like_cpp(
                        owner_guid,
                        interval_ms,
                        DelayedScriptEventLikeCpp::CometStorm {
                            caster_guid,
                            target_guid,
                            dest,
                            remaining_comets: remaining_comets - 1,
                            interval_ms,
                            spell_id,
                        },
                    );
                }
            }
            DelayedScriptEventLikeCpp::Flurry {
                caster_guid,
                target_guid,
                remaining_bolts,
                interval_ms,
                spell_id,
            } => {
                actions.push(ScriptActionLikeCpp::CastSpell {
                    caster: caster_guid,
                    target: target_guid,
                    spell_id,
                    dest: None,
                    triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                    bp: [None; 3],
                    original_caster: None,
                    triggering_aura_spell_id: None,
                    cast_item_guid: None,
                });
                if remaining_bolts > 1 {
                    schedule_delayed_script_event_like_cpp(
                        owner_guid,
                        interval_ms,
                        DelayedScriptEventLikeCpp::Flurry {
                            caster_guid,
                            target_guid,
                            remaining_bolts: remaining_bolts - 1,
                            interval_ms,
                            spell_id,
                        },
                    );
                }
            }
            DelayedScriptEventLikeCpp::PartyTimeEmote {
                target_guid,
                emote_id,
                remaining_ticks,
                interval_ms,
            } => {
                let _ = (target_guid, emote_id);
                if remaining_ticks > 1 {
                    schedule_delayed_script_event_like_cpp(
                        owner_guid,
                        interval_ms,
                        DelayedScriptEventLikeCpp::PartyTimeEmote {
                            target_guid,
                            emote_id,
                            remaining_ticks: remaining_ticks - 1,
                            interval_ms,
                        },
                    );
                }
            }
        }
    }
    flush_script_actions_for_player_host_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        actions,
        1,
    )
    .await
}
