// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-hosted C++ 3.4.3 `SPELL_EFFECT_DISPEL` (`38`),
//! `SPELL_EFFECT_STEAL_BENEFICIAL_BUFF` (`126`), and `SPELL_EFFECT_DISPEL_MECHANIC` (`108`).
//!
//! All `MapManager` locks are released before publishing packets or executing
//! `AfterDispel` backlash (`dispel_backlash.rs`). Remote player broadcasts go
//! exclusively through sanctioned `PacketPublicationAccessLikeCpp`.

use std::time::Instant;

use wow_core::{ObjectGuid, Position};
use wow_data::spell::dispel_types;
use wow_data::{DifficultyStore, SpellAuraOptionsStore, SpellClassOptionsStore, SpellStore};
use wow_entities::{AuraCastProvenanceLikeCpp, AuraPersistenceMetadata, SpellCastMetadata, Unit};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::{DispelFailedPkt, SpellDispellData, SpellDispellLogPkt};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::dispel_backlash::execute_dispel_backlash_on_host_like_cpp;
use super::dispel_core::{
    AFLAG_CANCELABLE_LIKE_CPP, AFLAG_DURATION_LIKE_CPP, AFLAG_POSITIVE_LIKE_CPP,
    DispelBacklashEventLikeCpp, DispelModeLikeCpp, DispelSuccessEntryLikeCpp,
    apply_dispel_removals_on_unit_like_cpp, build_aura_update_for_dispel_mutations_like_cpp,
    calc_dispel_chance_on_unit_like_cpp, cap_stolen_aura_duration_ms_like_cpp,
    collect_dispellable_auras_on_unit_like_cpp, dispel_mechanic_auras_on_unit_like_cpp,
    execute_dispel_rolls_like_cpp, maybe_backlash_event_like_cpp,
    resolve_aura_charges_for_dispel_like_cpp, roll_dispel_chance_like_cpp,
    units_are_friendly_like_cpp,
};
use super::periodic_and_cc::sync_player_cc_unit_flags_like_cpp;
use crate::SpellExecutionHostLikeCpp;
use crate::execution_session::publish_player_cast_frame_like_cpp;

fn lookup_unit_faction_on_map(map: &wow_map::Map, guid: ObjectGuid) -> u32 {
    if guid.is_player() {
        map.get_typed_player(guid)
            .map_or(0, |p| p.unit().data().faction_template as u32)
    } else if guid.is_any_type_creature() {
        map.get_typed_creature(guid)
            .map_or(0, |c| c.unit().data().faction_template as u32)
    } else {
        0
    }
}

fn lookup_unit_ref_on_map(map: &wow_map::Map, guid: ObjectGuid) -> Option<&Unit> {
    if guid.is_player() {
        map.get_typed_player(guid).map(|p| p.unit())
    } else if guid.is_any_type_creature() {
        map.get_typed_creature(guid).map(|c| c.unit())
    } else {
        None
    }
}

fn frame_metadata_with_current_revision<H: SpellExecutionHostLikeCpp>(
    host: &H,
) -> SpellCastMetadata {
    let revision = host.core().player_handle_like_cpp.and_then(|handle| {
        let manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
        manager
            .player_active_residence_revision_like_cpp(handle)
            .map(|(_, rev)| rev)
    });
    SpellCastMetadata {
        prepared_residence_revision: revision,
        ..Default::default()
    }
}

/// C++ `Spell::EffectDispel` (`SpellEffects.cpp:2071-2168`).
#[allow(clippy::too_many_arguments)]
pub async fn apply_dispel_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    dispel_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    dispel_type: u32,
    max_count: i32,
    difficulty_id: u8,
    is_reflect: bool,
) -> usize {
    let dispel_mask = dispel_types::dispel_mask_for_type_like_cpp(dispel_type);
    if dispel_mask == 0 || target_guid.is_empty() {
        return 0;
    }
    let count_limit = usize::try_from(max_count.max(1)).unwrap_or(1);
    let (
        spell_store,
        difficulties,
        class_options,
        aura_options,
        faction_templates,
        spell_durations,
    ) = {
        let hub = host.hub_ref();
        (
            hub.catalogs.spell_store().cloned(),
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
            hub.catalogs.spell_catalogs.spell_aura_options_store.clone(),
            hub.catalogs.faction_template_store().cloned(),
            hub.catalogs.spell_catalogs.spell_duration_store.clone(),
        )
    };
    let Some(spell_store) = spell_store else {
        return 0;
    };
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let (map_id, instance_id) = host.core().current_runtime_map_key_like_cpp();
    let now = Instant::now();
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();

    let (candidates, target_pos) = {
        let Ok(mgr) = manager.lock() else {
            return 0;
        };
        let Some(managed) = mgr.find_map(u32::from(map_id), instance_id) else {
            return 0;
        };
        let map = managed.map();
        let Some(target_unit) = lookup_unit_ref_on_map(map, target_guid) else {
            return 0;
        };
        let target_pos = target_unit.world().position();
        let is_friendly = units_are_friendly_like_cpp(
            target_guid,
            caster_guid,
            lookup_unit_faction_on_map(map, target_guid),
            lookup_unit_faction_on_map(map, caster_guid),
            faction_templates.as_deref(),
        );
        let list = collect_dispellable_auras_on_unit_like_cpp(
            target_unit,
            dispel_mask,
            DispelModeLikeCpp::Dispel {
                is_friendly,
                is_reflect,
            },
            difficulty_id,
            &spell_store,
            difficulties.as_deref(),
            aura_options.as_deref(),
            now,
            |aura_spell_id, aura_caster_guid| {
                calc_dispel_chance_on_unit_like_cpp(
                    lookup_unit_ref_on_map(map, aura_caster_guid),
                    aura_spell_id,
                    &spell_store,
                    class_options.as_deref(),
                )
            },
        );
        (list, target_pos)
    };
    if candidates.is_empty() {
        return 0;
    }

    let roll_outcome = execute_dispel_rolls_like_cpp(candidates, count_limit);
    if !roll_outcome.failed_spells.is_empty() {
        let failed_pkt = DispelFailedPkt {
            caster_guid,
            victim_guid: target_guid,
            spell_id: dispel_spell_id.max(0) as u32,
            failed_spells: roll_outcome.failed_spells.clone(),
        };
        let meta = frame_metadata_with_current_revision(host);
        publish_player_cast_frame_like_cpp(host, meta, failed_pkt.to_bytes());
    }
    if roll_outcome.succeeded.is_empty() {
        return 0;
    }

    let backlash_events = apply_dispel_mutations_on_host_target(
        host,
        &manager,
        map_id,
        instance_id,
        target_guid,
        target_pos,
        caster_guid,
        &roll_outcome.succeeded,
        false,
        &spell_store,
        difficulties.as_deref(),
        class_options.as_deref(),
        aura_options.as_deref(),
        now,
        now_ms,
    );

    let count = roll_outcome.succeeded.len();
    let log_pkt = SpellDispellLogPkt {
        is_steal: false,
        is_break: false,
        target_guid,
        caster_guid,
        dispelled_by_spell_id: dispel_spell_id,
        data: roll_outcome
            .succeeded
            .iter()
            .map(|e| SpellDispellData {
                spell_id: e.spell_id,
                harmful: e.harmful,
                rolled: None,
                needed: None,
            })
            .collect(),
    };
    let meta = frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, log_pkt.to_bytes());

    let script_names_store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    for event in backlash_events {
        if !should_run_legacy_dispel_backlash_like_cpp(
            script_names_store.as_deref(),
            event.aura_spell_id,
        ) {
            continue;
        }
        execute_dispel_backlash_on_host_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            &manager,
            map_id,
            instance_id,
            event,
            &spell_store,
            difficulties.as_deref(),
            class_options.as_deref(),
            spell_durations.as_deref(),
        )
        .await;
    }
    super::dispel_backlash::dispatch_dispel_script_hooks_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        dispel_spell_id,
        caster_guid,
        target_guid,
        &roll_outcome.succeeded,
    )
    .await;
    count
}

/// Returns `true` when the legacy hardcoded `AfterDispel` backlash fallback
/// (`31117` Unstable Affliction / `64085` Vampiric Touch) should run because
/// `spell_script_names` has NOT bound a registered `AfterDispel` `AuraScript`
/// for `aura_spell_id` (prevents double-backlash in production when
/// `spell_warl_unstable_affliction` / `spell_pri_vampiric_touch` are loaded,
/// while preserving synthetic unit tests that omit `spell_script_names`).
#[must_use]
pub(crate) fn should_run_legacy_dispel_backlash_like_cpp(
    store: Option<&wow_data::SpellScriptNamesStoreLikeCpp>,
    aura_spell_id: i32,
) -> bool {
    let Ok(spell_id) = u32::try_from(aura_spell_id) else {
        return true;
    };
    !crate::spell_scripts::has_aura_hook_like_cpp(
        store,
        spell_id,
        crate::spell_scripts::AuraHookKindLikeCpp::AfterDispel,
    )
}

/// C++ `Spell::EffectStealBeneficialBuff` (`SpellEffects.cpp:4652-4764`) +
/// `Unit::RemoveAurasDueToSpellBySteal` (`Unit.cpp:3867-3945`).
#[allow(clippy::too_many_arguments)]
pub fn apply_steal_beneficial_buff_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    steal_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
    dispel_type_raw: i32,
    max_count: i32,
    difficulty_id: u8,
) -> usize {
    if target_guid.is_empty() || target_guid == caster_guid {
        return 0;
    }
    let Ok(dispel_type) = u32::try_from(dispel_type_raw) else {
        return 0;
    };
    let dispel_mask = dispel_types::dispel_mask_for_type_like_cpp(dispel_type);
    if dispel_mask == 0 {
        return 0;
    }
    let count_limit = usize::try_from(max_count.max(1)).unwrap_or(1);
    let (spell_store, difficulties, class_options, aura_options) = {
        let hub = host.hub_ref();
        (
            hub.catalogs.spell_store().cloned(),
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
            hub.catalogs.spell_catalogs.spell_aura_options_store.clone(),
        )
    };
    let Some(spell_store) = spell_store else {
        return 0;
    };
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let (map_id, instance_id) = host.core().current_runtime_map_key_like_cpp();
    let now = Instant::now();
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();

    let (candidates, target_pos) = {
        let Ok(mgr) = manager.lock() else {
            return 0;
        };
        let Some(managed) = mgr.find_map(u32::from(map_id), instance_id) else {
            return 0;
        };
        let map = managed.map();
        let Some(target_unit) = lookup_unit_ref_on_map(map, target_guid) else {
            return 0;
        };
        let target_pos = target_unit.world().position();
        let list = collect_dispellable_auras_on_unit_like_cpp(
            target_unit,
            dispel_mask,
            DispelModeLikeCpp::Steal,
            difficulty_id,
            &spell_store,
            difficulties.as_deref(),
            aura_options.as_deref(),
            now,
            |aura_spell_id, aura_caster_guid| {
                calc_dispel_chance_on_unit_like_cpp(
                    lookup_unit_ref_on_map(map, aura_caster_guid),
                    aura_spell_id,
                    &spell_store,
                    class_options.as_deref(),
                )
            },
        );
        (list, target_pos)
    };
    if candidates.is_empty() {
        return 0;
    }

    let roll_outcome = execute_dispel_rolls_like_cpp(candidates, count_limit);
    if !roll_outcome.failed_spells.is_empty() {
        let failed_pkt = DispelFailedPkt {
            caster_guid,
            victim_guid: target_guid,
            spell_id: steal_spell_id.max(0) as u32,
            failed_spells: roll_outcome.failed_spells.clone(),
        };
        let meta = frame_metadata_with_current_revision(host);
        publish_player_cast_frame_like_cpp(host, meta, failed_pkt.to_bytes());
    }
    if roll_outcome.succeeded.is_empty() {
        return 0;
    }

    if caster_guid == player_guid {
        for entry in &roll_outcome.succeeded {
            transfer_stolen_aura_to_session_player(
                host,
                player_guid,
                entry,
                aura_options.as_deref(),
                now,
            );
        }
    }
    let _ = apply_dispel_mutations_on_host_target(
        host,
        &manager,
        map_id,
        instance_id,
        target_guid,
        target_pos,
        caster_guid,
        &roll_outcome.succeeded,
        true,
        &spell_store,
        difficulties.as_deref(),
        class_options.as_deref(),
        aura_options.as_deref(),
        now,
        now_ms,
    );

    let count = roll_outcome.succeeded.len();
    let pkt = SpellDispellLogPkt {
        is_steal: true,
        is_break: false,
        target_guid,
        caster_guid,
        dispelled_by_spell_id: steal_spell_id,
        data: roll_outcome
            .succeeded
            .iter()
            .map(|e| SpellDispellData {
                spell_id: e.spell_id,
                harmful: false,
                rolled: None,
                needed: None,
            })
            .collect(),
    };
    let meta = frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, pkt.to_bytes());
    count
}

fn transfer_stolen_aura_to_session_player<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    entry: &DispelSuccessEntryLikeCpp,
    aura_options: Option<&SpellAuraOptionsStore>,
    now: Instant,
) {
    let capped_ms = cap_stolen_aura_duration_ms_like_cpp(entry.remaining_ms);
    let existing_slot = host
        .hub_ref()
        .resolved_player_visible_auras_like_cpp()
        .and_then(|auras| {
            auras
                .values()
                .find(|a| a.spell_id == entry.spell_id && a.caster_guid == entry.caster_guid)
                .map(|a| a.slot)
        });
    if let Some(slot) = existing_slot {
        let updated = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let mut charge_override = None;
                if entry.dispel_charges_attr {
                    let cur = resolve_aura_charges_for_dispel_like_cpp(
                        auras,
                        slot,
                        entry.spell_id,
                        entry.difficulty_id,
                        1,
                        aura_options,
                    );
                    let next = cur.saturating_add(entry.removed_charges);
                    let p = auras.aura_proc_state_mut_or_init_like_cpp(slot, next, now);
                    p.using_charges = true;
                    p.remain_charges = next;
                    let mut meta = auras.aura_persistence_metadata(slot).cloned().unwrap_or(
                        AuraPersistenceMetadata {
                            item_guid: ObjectGuid::EMPTY,
                            cast_item_id: 0,
                            cast_item_level: 0,
                            recalculate_mask: 0,
                            charges: next,
                            base_amounts: Vec::new(),
                        },
                    );
                    meta.charges = next;
                    let _ = auras.set_aura_persistence_metadata(slot, meta);
                    charge_override = Some(next);
                } else if let Some(app) = auras.runtime_application_mut_like_cpp(slot) {
                    app.stack_count = app.stack_count.saturating_add(entry.removed_charges);
                }
                let dur_i32 = capped_ms.min(i32::MAX as u32) as i32;
                if let Some(app) = auras.runtime_application_mut_like_cpp(slot) {
                    app.duration_remaining = dur_i32;
                    app.duration_total = app.duration_total.max(dur_i32);
                    app.applied_at = now;
                    return Some((
                        app.clone(),
                        charge_override,
                        player.unit().world().position(),
                    ));
                }
                None
            })
            .flatten();
        if let Some((app, charge_override, pos)) = updated
            && let Some(pkt) = build_aura_update_for_dispel_mutations_like_cpp(
                player_guid,
                &[],
                &[(slot, app, charge_override)],
                now,
            )
        {
            let bytes = pkt.to_bytes();
            host.send_packet(&pkt);
            host.core()
                .packet_publication_access_like_cpp()
                .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                    player_guid,
                    pos,
                    bytes,
                    false,
                );
        }
        return;
    }

    let aura_flags = AFLAG_POSITIVE_LIKE_CPP | AFLAG_CANCELABLE_LIKE_CPP | AFLAG_DURATION_LIKE_CPP;
    if host
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            entry.spell_id,
            entry.caster_guid,
            capped_ms,
            aura_flags,
            entry.effect_mask,
            AuraCastProvenanceLikeCpp::default(),
            true,
        )
        .is_ok()
    {
        let needs_extra = entry.removed_charges > 1
            || entry.dispel_charges_attr
            || !entry.represented_effect_amounts.is_empty();
        if needs_extra {
            let synced = host
                .core()
                .mutate_canonical_player_like_cpp(|player| {
                    let auras = &mut player.unit_mut().subsystems_mut().auras;
                    let slot = auras
                        .runtime_applications_like_cpp()
                        .iter()
                        .find(|(_, a)| {
                            a.spell_id == entry.spell_id && a.caster_guid == entry.caster_guid
                        })
                        .map(|(&s, _)| s)?;
                    if let Some(app) = auras.runtime_application_mut_like_cpp(slot) {
                        if !entry.dispel_charges_attr {
                            app.stack_count = entry.removed_charges.max(1);
                        }
                        if !entry.represented_effect_amounts.is_empty() {
                            app.represented_effect_amounts =
                                entry.represented_effect_amounts.clone();
                        }
                    }
                    let mut charge_override = None;
                    if entry.dispel_charges_attr {
                        let p = auras.aura_proc_state_mut_or_init_like_cpp(
                            slot,
                            entry.removed_charges,
                            now,
                        );
                        p.using_charges = true;
                        p.remain_charges = entry.removed_charges;
                        let _ = auras.set_aura_persistence_metadata(
                            slot,
                            AuraPersistenceMetadata {
                                item_guid: ObjectGuid::EMPTY,
                                cast_item_id: 0,
                                cast_item_level: 0,
                                recalculate_mask: 0,
                                charges: entry.removed_charges,
                                base_amounts: Vec::new(),
                            },
                        );
                        charge_override = Some(entry.removed_charges);
                    }
                    auras
                        .runtime_applications_like_cpp()
                        .get(&slot)
                        .cloned()
                        .map(|app| (slot, app, charge_override, player.unit().world().position()))
                })
                .flatten();
            if let Some((slot, app, charge_override, pos)) = synced
                && let Some(pkt) = build_aura_update_for_dispel_mutations_like_cpp(
                    player_guid,
                    &[],
                    &[(slot, app, charge_override)],
                    now,
                )
            {
                let bytes = pkt.to_bytes();
                host.send_packet(&pkt);
                host.core()
                    .packet_publication_access_like_cpp()
                    .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                        player_guid,
                        pos,
                        bytes,
                        false,
                    );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_dispel_mutations_on_host_target<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    manager: &wow_world_core::session::SharedCanonicalMapManager,
    map_id: u16,
    instance_id: u32,
    target_guid: ObjectGuid,
    target_pos: Position,
    dispeller_guid: ObjectGuid,
    succeeded: &[DispelSuccessEntryLikeCpp],
    is_steal: bool,
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    aura_options: Option<&SpellAuraOptionsStore>,
    now: Instant,
    now_ms: u64,
) -> Vec<DispelBacklashEventLikeCpp> {
    if Some(target_guid) == host.player_guid() {
        let mut backlash = Vec::new();
        let mut updated_slots = Vec::new();
        let mut any_removed = false;
        for entry in succeeded {
            let (full_remove, updated) = host
                .core()
                .mutate_canonical_player_like_cpp(|player| {
                    let auras = &mut player.unit_mut().subsystems_mut().auras;
                    if entry.dispel_charges_attr {
                        let cur = resolve_aura_charges_for_dispel_like_cpp(
                            auras,
                            entry.slot,
                            entry.spell_id,
                            entry.difficulty_id,
                            auras
                                .runtime_applications_like_cpp()
                                .get(&entry.slot)
                                .map_or(1, |a| a.stack_count),
                            aura_options,
                        );
                        let next = cur.saturating_sub(entry.removed_charges);
                        if next == 0 {
                            return (true, None);
                        }
                        let p = auras.aura_proc_state_mut_or_init_like_cpp(entry.slot, cur, now);
                        p.using_charges = true;
                        p.remain_charges = next;
                        let mut meta = auras
                            .aura_persistence_metadata(entry.slot)
                            .cloned()
                            .unwrap_or(AuraPersistenceMetadata {
                                item_guid: ObjectGuid::EMPTY,
                                cast_item_id: 0,
                                cast_item_level: 0,
                                recalculate_mask: 0,
                                charges: next,
                                base_amounts: Vec::new(),
                            });
                        meta.charges = next;
                        let _ = auras.set_aura_persistence_metadata(entry.slot, meta);
                        (
                            false,
                            auras
                                .runtime_applications_like_cpp()
                                .get(&entry.slot)
                                .cloned()
                                .map(|a| (entry.slot, a, Some(next))),
                        )
                    } else if let Some(app) = auras.runtime_application_mut_like_cpp(entry.slot) {
                        let next = app.stack_count.saturating_sub(entry.removed_charges);
                        if next == 0 {
                            (true, None)
                        } else {
                            app.stack_count = next;
                            (false, Some((entry.slot, app.clone(), None)))
                        }
                    } else {
                        (true, None)
                    }
                })
                .unwrap_or((true, None));

            if full_remove {
                if host.remove_aura(entry.slot).is_ok() {
                    any_removed = true;
                }
            } else if let Some(upd) = updated {
                updated_slots.push(upd);
            }
            if !is_steal
                && let Some(ev) = maybe_backlash_event_like_cpp(
                    entry,
                    target_guid,
                    dispeller_guid,
                    spell_store,
                    difficulties,
                )
            {
                backlash.push(ev);
            }
        }
        if any_removed {
            sync_player_cc_unit_flags_like_cpp(host);
        }
        if let Some(pkt) =
            build_aura_update_for_dispel_mutations_like_cpp(target_guid, &[], &updated_slots, now)
        {
            let bytes = pkt.to_bytes();
            host.send_packet(&pkt);
            host.core()
                .packet_publication_access_like_cpp()
                .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                    target_guid,
                    target_pos,
                    bytes,
                    false,
                );
        }
        return backlash;
    }

    let mutation = {
        let Ok(mut mgr) = manager.lock() else {
            return Vec::new();
        };
        let Some(managed) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return Vec::new();
        };
        let unit = if target_guid.is_player() {
            managed
                .map_mut()
                .get_typed_player_mut(target_guid)
                .map(|p| p.unit_mut())
        } else if target_guid.is_any_type_creature() {
            managed
                .map_mut()
                .get_typed_creature_mut(target_guid)
                .map(|c| c.unit_mut())
        } else {
            None
        };
        let Some(unit) = unit else {
            return Vec::new();
        };
        apply_dispel_removals_on_unit_like_cpp(
            unit,
            target_guid,
            dispeller_guid,
            succeeded,
            is_steal,
            spell_store,
            difficulties,
            class_options,
            aura_options,
            now,
            now_ms,
        )
    };
    if target_guid.is_any_type_creature() {
        for &slot in &mutation.removed_slots {
            host.split_world_entities_mut()
                .0
                .remove_represented_creature_aura_slot_like_cpp(target_guid, slot);
        }
    }
    if let Some(pkt) = build_aura_update_for_dispel_mutations_like_cpp(
        target_guid,
        &mutation.removed_slots,
        &mutation.updated_slots,
        now,
    ) {
        let bytes = pkt.to_bytes();
        host.send_packet(&pkt);
        if target_guid.is_any_type_creature() {
            host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, bytes);
        } else {
            host.core()
                .packet_publication_access_like_cpp()
                .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                    target_guid,
                    target_pos,
                    bytes,
                    false,
                );
        }
    }
    mutation.backlash_events
}

/// C++ `SPELL_EFFECT_DISPEL_MECHANIC` (`108`, `SpellEffects.cpp:4171-4199`).
pub fn apply_dispel_mechanic_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    mechanic: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) -> usize {
    let Ok(mechanic_u32) = u32::try_from(mechanic) else {
        return 0;
    };
    if mechanic_u32 == 0 || mechanic_u32 >= 64 || target_guid.is_empty() {
        return 0;
    }
    let (spell_store, difficulties, class_options) = {
        let hub = host.hub_ref();
        (
            hub.catalogs.spell_store().cloned(),
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
        )
    };
    let Some(spell_store) = spell_store else {
        return 0;
    };
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let (map_id, instance_id) = host.core().current_runtime_map_key_like_cpp();

    if target_guid == player_guid {
        let mechanic_bit = 1u64 << mechanic_u32;
        let slots: Vec<u8> = {
            let Ok(mgr) = manager.lock() else {
                return 0;
            };
            let Some(managed) = mgr.find_map(u32::from(map_id), instance_id) else {
                return 0;
            };
            let map = managed.map();
            let Some(player) = map.get_typed_player(player_guid) else {
                return 0;
            };
            let mut matching = Vec::new();
            for app in player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
            {
                let Some(info) = spell_store.get(app.spell_id) else {
                    continue;
                };
                let eff_match = spell_store
                    .effects_for_difficulty_like_cpp(
                        app.spell_id,
                        app.difficulty_id,
                        difficulties.as_deref(),
                    )
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| info.effects())
                    .iter()
                    .any(|eff| {
                        u32::try_from(eff.effect_mechanic)
                            .ok()
                            .is_some_and(|m| m < 64 && ((1u64 << m) & mechanic_bit) != 0)
                    });
                if eff_match {
                    let chance = calc_dispel_chance_on_unit_like_cpp(
                        lookup_unit_ref_on_map(map, app.caster_guid),
                        app.spell_id,
                        &spell_store,
                        class_options.as_deref(),
                    );
                    if roll_dispel_chance_like_cpp(chance) {
                        matching.push(app.slot);
                    }
                }
            }
            matching.sort_unstable();
            matching
        };
        let mut removed = 0;
        for slot in slots {
            if host.remove_aura(slot).is_ok() {
                removed += 1;
            }
        }
        if removed > 0 {
            sync_player_cc_unit_flags_like_cpp(host);
        }
        return removed;
    }

    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let (removed_slots, target_pos) = {
        let Ok(mut mgr) = manager.lock() else {
            return 0;
        };
        let Some(managed) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return 0;
        };
        let map = managed.map();
        let chance_map: Vec<((i32, ObjectGuid), i32)> = {
            let Some(u) = lookup_unit_ref_on_map(map, target_guid) else {
                return 0;
            };
            let mut entries = Vec::new();
            for app in u
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
            {
                let key = (app.spell_id, app.caster_guid);
                if !entries.iter().any(|(k, _)| *k == key) {
                    entries.push((
                        key,
                        calc_dispel_chance_on_unit_like_cpp(
                            lookup_unit_ref_on_map(map, app.caster_guid),
                            app.spell_id,
                            &spell_store,
                            class_options.as_deref(),
                        ),
                    ));
                }
            }
            for applied in &u.subsystems().auras.applied_auras {
                let key = (applied.spell_id as i32, applied.caster_guid);
                if !entries.iter().any(|(k, _)| *k == key) {
                    entries.push((
                        key,
                        calc_dispel_chance_on_unit_like_cpp(
                            lookup_unit_ref_on_map(map, applied.caster_guid),
                            key.0,
                            &spell_store,
                            class_options.as_deref(),
                        ),
                    ));
                }
            }
            entries
        };
        let unit = if target_guid.is_player() {
            managed
                .map_mut()
                .get_typed_player_mut(target_guid)
                .map(|p| p.unit_mut())
        } else if target_guid.is_any_type_creature() {
            managed
                .map_mut()
                .get_typed_creature_mut(target_guid)
                .map(|c| c.unit_mut())
        } else {
            None
        };
        let Some(unit) = unit else {
            return 0;
        };
        let pos = unit.world().position();
        let slots = dispel_mechanic_auras_on_unit_like_cpp(
            unit,
            mechanic_u32,
            difficulty_id,
            &spell_store,
            difficulties.as_deref(),
            class_options.as_deref(),
            now_ms,
            |sid, cg| {
                chance_map
                    .iter()
                    .find(|(k, _)| *k == (sid, cg))
                    .map_or(100, |(_, c)| *c)
            },
        );
        (slots, pos)
    };
    if removed_slots.is_empty() {
        return 0;
    }
    if target_guid.is_any_type_creature() {
        for &slot in &removed_slots {
            host.split_world_entities_mut()
                .0
                .remove_represented_creature_aura_slot_like_cpp(target_guid, slot);
        }
    }
    let pkt = AuraUpdate {
        unit_guid: target_guid,
        update_all: false,
        auras: removed_slots
            .iter()
            .map(|&slot| AuraInfoLikeCpp {
                slot,
                aura_data: None,
            })
            .collect(),
    };
    let bytes = pkt.to_bytes();
    host.send_packet(&pkt);
    if target_guid.is_any_type_creature() {
        host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, bytes);
    } else {
        host.core()
            .packet_publication_access_like_cpp()
            .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                target_guid,
                target_pos,
                bytes,
                false,
            );
    }
    removed_slots.len()
}
