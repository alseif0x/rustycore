// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `AfterDispel` backlash execution for Warlock *Unstable Affliction* (`31117`,
//! `spell_warlock.cpp:944-977`) and Priest *Vampiric Touch* (`64085`,
//! `spell_priest.cpp:2692-2738`), strictly outside `MapManager` locks.

use std::time::Instant;

use wow_constants::{DeathState, PowerType, UnitFlags};
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_data::{DifficultyStore, SpellClassOptionsStore, SpellDurationStore, SpellStore};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraCastProvenanceLikeCpp, AuraRef,
    PlayerDeathOperationContext, RepresentedAuraEffectAmountLikeCpp, SpellCastMetadata, Unit,
    legacy_aura_duration_pair,
};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{HealthUpdate, SpellNonMeleeDamageLog};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::damage_break::sync_unit_cc_flags_and_states_from_auras_like_cpp;
use super::dispel_core::{
    AFLAG_DURATION_LIKE_CPP, AFLAG_NEGATIVE_LIKE_CPP, AFLAG_NOCASTER_LIKE_CPP,
    DispelBacklashEventLikeCpp, DispelBacklashKindLikeCpp,
    SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP, SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
    UNSTABLE_AFFLICTION_SILENCE_FALLBACK_MS_LIKE_CPP,
};
use super::periodic_and_cc::sync_player_cc_unit_flags_like_cpp;
use crate::SpellExecutionHostLikeCpp;
use crate::execution_session::publish_player_cast_frame_like_cpp;

fn resolve_silence_effect_mask(
    spell_store: &SpellStore,
    spell_id: i32,
    difficulty_id: u8,
    difficulties: Option<&DifficultyStore>,
) -> u32 {
    let effects = spell_store
        .effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
        .filter(|s| !s.is_empty())
        .or_else(|| spell_store.get(spell_id).map(wow_data::SpellInfo::effects));
    let Some(effects) = effects else {
        return 0x02;
    };
    let mut mask = 0u32;
    for eff in effects {
        if eff.effect_aura == aura_types::SPELL_AURA_MOD_SILENCE && eff.effect_index < 32 {
            mask |= 1u32 << eff.effect_index;
        }
    }
    if mask == 0 { 0x02 } else { mask }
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

/// Apply the Unstable Affliction silence aura (`31117`) directly onto a canonical `Unit`.
pub fn apply_silence_aura_directly_on_unit_like_cpp(
    unit: &mut Unit,
    target_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    duration_ms: u32,
    now: Instant,
) -> Option<AuraUpdate> {
    apply_silence_aura_with_mask_directly_on_unit_like_cpp(
        unit,
        target_guid,
        caster_guid,
        spell_id,
        difficulty_id,
        duration_ms,
        0x02,
        now,
    )
}

#[allow(clippy::too_many_arguments)]
fn apply_silence_aura_with_mask_directly_on_unit_like_cpp(
    unit: &mut Unit,
    target_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    duration_ms: u32,
    effect_mask: u32,
    now: Instant,
) -> Option<AuraUpdate> {
    let (duration_total, duration_remaining) = legacy_aura_duration_pair(duration_ms, duration_ms)?;
    let auras = &mut unit.subsystems_mut().auras;
    let slot = (0u8..=254).find(|s| {
        !auras.runtime_applications_like_cpp().contains_key(s)
            && !auras.visible_auras.contains_key(s)
    })?;
    let mut flags = AFLAG_NEGATIVE_LIKE_CPP | AFLAG_DURATION_LIKE_CPP;
    if target_guid == caster_guid {
        flags |= AFLAG_NOCASTER_LIKE_CPP;
    }
    let eff_mask = effect_mask.max(1);
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id,
        difficulty_id,
        caster_guid,
        slot,
        duration_total,
        duration_remaining,
        stack_count: 1,
        aura_flags: flags,
        effect_mask: eff_mask,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
            effect_index: eff_mask.trailing_zeros() as u8,
            amount: 0,
        }],
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: now,
    });
    let applied = AppliedAuraRef::new(spell_id as u32, caster_guid, slot, eff_mask);
    auras.register_applied_aura(applied, None, 0, 0);
    auras
        .applied_aura_types
        .entry(aura_types::SPELL_AURA_MOD_SILENCE)
        .or_default()
        .push(applied);
    auras.applied_aura_amounts.insert(applied, 0);
    auras.set_visible(slot, AuraRef::new(spell_id as u32, caster_guid));
    let uflags = unit.unit_flags_like_cpp();
    unit.set_unit_flags_like_cpp(uflags | UnitFlags::SILENCED);
    Some(AuraUpdate {
        unit_guid: target_guid,
        update_all: false,
        auras: vec![AuraInfoLikeCpp {
            slot,
            aura_data: Some(AuraDataInfoLikeCpp {
                cast_id: ObjectGuid::EMPTY,
                spell_id,
                spell_visual_id: 0,
                flags: flags as u16,
                active_flags: eff_mask,
                caster_guid,
                cast_level: 1,
                applications: 1,
                duration_ms: Some(duration_total),
                remaining_ms: Some(duration_remaining),
                points: Vec::new(),
            }),
        }],
    })
}

/// Execute `AfterDispel` backlash (`31117` onto dispeller, `64085` onto aura owner)
/// strictly outside `MapManager` locks.
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_dispel_backlash_on_host_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    manager: &wow_world_core::session::SharedCanonicalMapManager,
    map_id: u16,
    instance_id: u32,
    event: DispelBacklashEventLikeCpp,
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    spell_durations: Option<&SpellDurationStore>,
) {
    let (backlash_spell_id, victim_guid, base_dot, mult, apply_silence) = match event.kind {
        DispelBacklashKindLikeCpp::UnstableAffliction { dot_amount } => (
            SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
            event.dispeller_guid,
            dot_amount,
            9_i32,
            true,
        ),
        DispelBacklashKindLikeCpp::VampiricTouch { dot_amount } => (
            SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP,
            event.aura_owner_guid,
            dot_amount,
            8_i32,
            false,
        ),
    };
    if victim_guid.is_empty() {
        return;
    }
    let backlash_caster = if event.aura_caster_guid.is_empty() {
        event.aura_owner_guid
    } else {
        event.aura_caster_guid
    };
    const SHADOW_SCHOOL_MASK: u32 = 0x20;

    let taken_mult = {
        let Ok(mgr) = manager.lock() else {
            return;
        };
        mgr.find_map(u32::from(map_id), instance_id)
            .and_then(|m| lookup_unit_ref_on_map(m.map(), victim_guid))
            .map(|u| {
                super::spell_damage_auras::victim_spell_damage_taken_multiplier_like_cpp(
                    &u.subsystems().auras,
                    Some(spell_store),
                    difficulties,
                    class_options,
                    backlash_caster,
                    SHADOW_SCHOOL_MASK,
                    event.aura_spell_id,
                    event.difficulty_id,
                    0,
                    false,
                    true,
                    &[],
                )
            })
            .unwrap_or(1.0)
    };
    let scaled_dot = ((base_dot.max(0) as f32) * taken_mult).clamp(0.0, i32::MAX as f32) as i32;
    let raw_damage = scaled_dot.saturating_mul(mult).max(0) as u32;
    let silence_duration_ms = if apply_silence {
        spell_store
            .duration_index_for_difficulty_like_cpp(
                backlash_spell_id,
                event.difficulty_id,
                difficulties,
            )
            .filter(|&idx| idx != 0)
            .and_then(|idx| spell_durations.and_then(|ds| ds.get(u32::from(idx))))
            .filter(|d| d.duration > 0)
            .map_or(UNSTABLE_AFFLICTION_SILENCE_FALLBACK_MS_LIKE_CPP, |d| {
                d.duration as u32
            })
    } else {
        0
    };

    if Some(victim_guid) == host.player_guid() {
        if raw_damage > 0 {
            let (final_dmg, absorbed) = host
                .core()
                .mutate_canonical_player_like_cpp(|player| {
                    let mut mana = player.unit().get_power(PowerType::Mana).max(0) as u32;
                    let mana_before = mana;
                    let (final_d, abs, _) = player
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                            SHADOW_SCHOOL_MASK,
                            raw_damage,
                            &mut mana,
                        );
                    if mana != mana_before {
                        player
                            .unit_mut()
                            .set_power(PowerType::Mana, mana.min(i32::MAX as u32) as i32);
                    }
                    (final_d, abs)
                })
                .unwrap_or((raw_damage, 0));

            let mut overkill = -1_i32;
            if final_dmg > 0 {
                let ctx = PlayerDeathOperationContext::new(
                    backlash_caster,
                    backlash_caster != victim_guid,
                );
                if let Ok(res) = crate::SpellClickHostLikeCpp::apply_native_player_damage_like_cpp(
                    host,
                    final_dmg,
                    ctx,
                    creature_spawn_catalogs,
                    item_guid_generator,
                )
                .await
                    && u64::from(final_dmg) > res.health_before
                {
                    overkill =
                        (u64::from(final_dmg) - res.health_before).min(i32::MAX as u64) as i32;
                }
            }
            let dmg_pkt = SpellNonMeleeDamageLog {
                target: victim_guid,
                caster: backlash_caster,
                cast_id: ObjectGuid::EMPTY,
                spell_id: backlash_spell_id,
                visual_id: 0,
                damage: final_dmg.min(i32::MAX as u32) as i32,
                original_damage: raw_damage.min(i32::MAX as u32) as i32,
                overkill,
                school_mask: SHADOW_SCHOOL_MASK as u8,
                absorbed: absorbed.min(i32::MAX as u32) as i32,
                resisted: 0,
                shield_block: 0,
                periodic: false,
                flags: 0,
            };
            let meta = frame_metadata_with_current_revision(host);
            publish_player_cast_frame_like_cpp(host, meta, dmg_pkt.to_bytes());
        }

        if apply_silence && silence_duration_ms > 0 {
            let alive = host
                .core()
                .canonical_player_snapshot_like_cpp(|p| p.unit().is_alive())
                .unwrap_or(false);
            if alive {
                let silence_mask = resolve_silence_effect_mask(
                    spell_store,
                    backlash_spell_id,
                    event.difficulty_id,
                    difficulties,
                );
                let _ = host.apply_aura_with_effect_mask_and_provenance_like_cpp(
                    backlash_spell_id,
                    backlash_caster,
                    silence_duration_ms,
                    AFLAG_NEGATIVE_LIKE_CPP | AFLAG_DURATION_LIKE_CPP,
                    silence_mask,
                    AuraCastProvenanceLikeCpp::default(),
                    true,
                );
                let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                    let auras = &mut player.unit_mut().subsystems_mut().auras;
                    if let Some((&slot, _)) =
                        auras.runtime_applications_like_cpp().iter().find(|(_, a)| {
                            a.spell_id == backlash_spell_id && a.caster_guid == backlash_caster
                        })
                    {
                        let applied = AppliedAuraRef::new(
                            backlash_spell_id as u32,
                            backlash_caster,
                            slot,
                            silence_mask,
                        );
                        auras.register_applied_aura(applied, None, 0, 0);
                        auras
                            .applied_aura_types
                            .entry(aura_types::SPELL_AURA_MOD_SILENCE)
                            .or_default()
                            .push(applied);
                        auras.applied_aura_amounts.insert(applied, 0);
                    }
                    let flags = player.unit().unit_flags_like_cpp();
                    player
                        .unit_mut()
                        .set_unit_flags_like_cpp(flags | UnitFlags::SILENCED);
                });
                sync_player_cc_unit_flags_like_cpp(host);
            }
        }
        return;
    }

    let now = Instant::now();
    let outcome = {
        let Ok(mut mgr) = manager.lock() else {
            return;
        };
        let Some(managed) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return;
        };
        let unit = if victim_guid.is_player() {
            managed
                .map_mut()
                .get_typed_player_mut(victim_guid)
                .map(|p| p.unit_mut())
        } else if victim_guid.is_any_type_creature() {
            managed
                .map_mut()
                .get_typed_creature_mut(victim_guid)
                .map(|c| c.unit_mut())
        } else {
            None
        };
        let Some(unit) = unit else {
            return;
        };
        if !unit.is_alive() {
            return;
        }
        let pos = unit.world().position();
        let (mut final_dmg, mut absorbed, mut overkill, mut hp_after) = (0u32, 0u32, -1_i32, None);
        if raw_damage > 0 {
            let mut mana = unit.get_power(PowerType::Mana).max(0) as u32;
            let mana_before = mana;
            let (fd, abs, _) = unit
                .subsystems_mut()
                .auras
                .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                    SHADOW_SCHOOL_MASK,
                    raw_damage,
                    &mut mana,
                );
            if mana != mana_before {
                unit.set_power(PowerType::Mana, mana.min(i32::MAX as u32) as i32);
            }
            final_dmg = fd;
            absorbed = abs;
            let cur_hp = unit.data().health;
            if u64::from(final_dmg) >= cur_hp && cur_hp > 0 {
                overkill = (u64::from(final_dmg) - cur_hp).min(i32::MAX as u64) as i32;
                unit.set_health(0);
                unit.set_death_state(DeathState::JustDied);
                hp_after = Some(0);
            } else if final_dmg > 0 {
                let next = cur_hp.saturating_sub(u64::from(final_dmg));
                unit.set_health(next);
                hp_after = Some(next);
            }
        }
        let mut silence_pkt = None;
        if apply_silence && silence_duration_ms > 0 && unit.is_alive() {
            let silence_mask = resolve_silence_effect_mask(
                spell_store,
                backlash_spell_id,
                event.difficulty_id,
                difficulties,
            );
            silence_pkt = apply_silence_aura_with_mask_directly_on_unit_like_cpp(
                unit,
                victim_guid,
                backlash_caster,
                backlash_spell_id,
                event.difficulty_id,
                silence_duration_ms,
                silence_mask,
                now,
            );
            sync_unit_cc_flags_and_states_from_auras_like_cpp(
                unit,
                Some(spell_store),
                difficulties,
                event.difficulty_id,
            );
        }
        let values_update = if victim_guid.is_any_type_creature() && hp_after.is_some() {
            unit_values_update_to_update_object(victim_guid, map_id, &unit.values_update())
                .map(|p| p.to_bytes())
        } else {
            None
        };
        (
            pos,
            final_dmg,
            absorbed,
            overkill,
            hp_after,
            silence_pkt,
            values_update,
        )
    };

    let (pos, final_dmg, absorbed, overkill, hp_after, silence_pkt, values_update) = outcome;
    if raw_damage > 0 {
        let dmg_pkt = SpellNonMeleeDamageLog {
            target: victim_guid,
            caster: backlash_caster,
            cast_id: ObjectGuid::EMPTY,
            spell_id: backlash_spell_id,
            visual_id: 0,
            damage: final_dmg.min(i32::MAX as u32) as i32,
            original_damage: raw_damage.min(i32::MAX as u32) as i32,
            overkill,
            school_mask: SHADOW_SCHOOL_MASK as u8,
            absorbed: absorbed.min(i32::MAX as u32) as i32,
            resisted: 0,
            shield_block: 0,
            periodic: false,
            flags: 0,
        };
        let bytes = dmg_pkt.to_bytes();
        host.send_packet(&dmg_pkt);
        if victim_guid.is_any_type_creature() {
            host.broadcast_creature_packet_to_visible_set_like_cpp(victim_guid, bytes);
        } else {
            host.core()
                .packet_publication_access_like_cpp()
                .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                    victim_guid,
                    pos,
                    bytes,
                    false,
                );
        }
    }
    if let Some(hp) = hp_after
        && victim_guid.is_player()
    {
        let hp_pkt = HealthUpdate {
            guid: victim_guid,
            health: hp.min(i64::MAX as u64) as i64,
        };
        let bytes = hp_pkt.to_bytes();
        host.send_packet(&hp_pkt);
        host.core()
            .packet_publication_access_like_cpp()
            .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                victim_guid,
                pos,
                bytes,
                false,
            );
    }
    if let Some(bytes) = values_update {
        host.core().send_raw_packet(&bytes);
        host.broadcast_creature_packet_to_visible_set_like_cpp(victim_guid, bytes);
    }
    if let Some(pkt) = silence_pkt {
        let bytes = pkt.to_bytes();
        host.send_packet(&pkt);
        if victim_guid.is_any_type_creature() {
            host.broadcast_creature_packet_to_visible_set_like_cpp(victim_guid, bytes);
        } else {
            host.core()
                .packet_publication_access_like_cpp()
                .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                    victim_guid,
                    pos,
                    bytes,
                    false,
                );
        }
    }
}

/// Dispatch `SpellScript::EffectSuccessfulDispel` and `AuraScript::AfterDispel`
/// hooks plus aura-state cleanup for dispelled entries strictly outside map locks.
#[allow(clippy::too_many_arguments)]
pub(super) async fn dispatch_dispel_script_hooks_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    dispel_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    succeeded: &[super::dispel_core::DispelSuccessEntryLikeCpp],
) {
    let store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    let mut actions = crate::spell_scripts::run_session_effect_dispel_hook_like_cpp(
        host.core(),
        store.as_deref(),
        dispel_spell_id,
        caster_guid,
        target_guid,
    );
    for entry in succeeded {
        let out = crate::spell_scripts::run_session_aura_lifecycle_hook_like_cpp(
            host.core(),
            store.as_deref(),
            crate::spell_scripts::AuraHookKindLikeCpp::AfterDispel,
            entry.spell_id,
            0,
            entry.caster_guid,
            target_guid,
            entry
                .represented_effect_amounts
                .first()
                .map_or(0, |r| r.amount),
            entry.removed_charges.max(1),
            3,
            Some(caster_guid),
        );
        actions.extend(out.actions);
        if let Ok(sid) = u32::try_from(entry.spell_id) {
            crate::spell_scripts::cleanup_aura_state_like_cpp(target_guid, sid, entry.caster_guid);
        }
    }
    if !actions.is_empty() {
        let _ = crate::spell_scripts::flush_script_actions_for_player_host_like_cpp(
            host,
            item_guid_generator,
            creature_spawn_catalogs,
            actions,
            1,
        )
        .await;
    }
}
