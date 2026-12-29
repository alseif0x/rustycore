// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Aura-focused synchronous player-host actions split out of `executor_sync.rs`
//! so every module in `spell_scripts/` stays strictly `<= 800L`.

use wow_core::ObjectGuid;
use wow_entities::{
    AppliedAuraRef, AuraCastProvenanceLikeCpp, RepresentedAuraEffectAmountLikeCpp,
    VisibleAuraEffectAmountLikeCpp,
};
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};

use crate::SpellExecutionHostLikeCpp;

use super::context::cleanup_aura_state_like_cpp;

fn resolve_aura_effect_mask<H: SpellExecutionHostLikeCpp>(host: &H, spell_id: i32) -> u32 {
    let mask = host
        .hub_ref()
        .catalogs
        .spell_store()
        .and_then(|store| store.get(spell_id))
        .map_or(0, |info| {
            info.effects()
                .iter()
                .filter(|eff| {
                    eff.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                        && eff.effect_index < 32
                })
                .fold(0u32, |acc, eff| acc | (1u32 << eff.effect_index))
        });
    mask.max(1)
}

pub(super) fn apply_add_aura<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    duration_ms: Option<i32>,
    stacks: Option<u8>,
) -> bool {
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return false;
    };
    let eff_mask = resolve_aura_effect_mask(host, spell_id_i32);
    let dur_u32 = duration_ms.unwrap_or(30_000).max(1) as u32;
    let eff_target = if target.is_empty() {
        player_guid
    } else {
        target
    };
    let eff_caster = if caster.is_empty() {
        player_guid
    } else {
        caster
    };
    if eff_target == player_guid {
        let _ = host.apply_aura_with_effect_mask_and_provenance_like_cpp(
            spell_id_i32,
            eff_caster,
            dur_u32,
            0x0000_0001,
            eff_mask,
            AuraCastProvenanceLikeCpp::default(),
            true,
        );
        if let Some(target_stacks) = stacks.filter(|&s| s > 1) {
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let slot = auras
                    .runtime_applications_like_cpp()
                    .iter()
                    .find(|(_, a)| a.spell_id == spell_id_i32 && a.caster_guid == eff_caster)
                    .map(|(&s, _)| s);
                if let Some(slot) = slot
                    && let Some(app) = auras.runtime_application_mut_like_cpp(slot)
                {
                    app.stack_count = target_stacks;
                }
            });
        }
        return true;
    }
    if eff_target.is_creature_or_vehicle() {
        let _ = host.apply_creature_aura_with_provenance_like_cpp(
            spell_id_i32,
            eff_caster,
            eff_target,
            eff_mask,
            dur_u32,
            AuraCastProvenanceLikeCpp::default(),
        );
        return true;
    }
    false
}

pub(super) fn apply_remove_aura<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    caster_filter: Option<ObjectGuid>,
) -> bool {
    let eff_target = if target.is_empty() {
        player_guid
    } else {
        target
    };
    cleanup_aura_state_like_cpp(
        eff_target,
        spell_id,
        caster_filter.unwrap_or(ObjectGuid::EMPTY),
    );
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return false;
    };
    if eff_target == player_guid {
        let slots: Vec<u8> = host
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .map(|auras| {
                auras
                    .values()
                    .filter(|a| {
                        a.spell_id == spell_id_i32
                            && caster_filter.is_none_or(|c| a.caster_guid == c)
                    })
                    .map(|a| a.slot)
                    .collect()
            })
            .unwrap_or_default();
        for slot in &slots {
            let _ = host.remove_aura(*slot);
        }
        return !slots.is_empty();
    }
    let removed_slots: Vec<u8> = host
        .core_mut()
        .mutate_canonical_creature_by_guid_like_cpp(eff_target, |creature| {
            let auras = &mut creature.unit_mut().subsystems_mut().auras;
            let slots: Vec<u8> = auras
                .runtime_applications_like_cpp()
                .values()
                .filter(|a| {
                    a.spell_id == spell_id_i32 && caster_filter.is_none_or(|c| a.caster_guid == c)
                })
                .map(|a| a.slot)
                .collect();
            for &slot in &slots {
                let _ = auras.remove_runtime_application_like_cpp(slot);
            }
            let _ = auras.remove_auras_due_to_spell_like_cpp(
                spell_id,
                caster_filter.unwrap_or(ObjectGuid::EMPTY),
                0,
            );
            slots
        })
        .unwrap_or_default();
    if !removed_slots.is_empty() {
        host.send_packet(&AuraUpdate {
            unit_guid: eff_target,
            update_all: false,
            auras: removed_slots
                .into_iter()
                .map(|slot| AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                })
                .collect(),
        });
        return true;
    }
    false
}

pub(super) fn apply_mod_aura_stack<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    caster_filter: Option<ObjectGuid>,
    delta: i32,
) -> bool {
    if delta == 0 {
        return false;
    }
    let eff_target = if target.is_empty() {
        player_guid
    } else {
        target
    };
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return false;
    };
    let delta_i8 = delta.clamp(i32::from(i8::MIN), i32::from(i8::MAX)) as i8;
    if eff_target == player_guid {
        let outcome = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let slot = auras
                    .runtime_applications_like_cpp()
                    .values()
                    .find(|a| {
                        a.spell_id == spell_id_i32
                            && caster_filter.is_none_or(|c| a.caster_guid == c)
                    })
                    .map(|a| a.slot)?;
                let next = auras.mod_runtime_aura_stack_count_like_cpp(slot, delta_i8)?;
                Some((slot, next))
            })
            .flatten();
        if let Some((slot, next)) = outcome {
            if next == 0 {
                let _ = host.remove_aura(slot);
            }
            return true;
        }
        return false;
    }
    let removed_slot = host
        .core_mut()
        .mutate_canonical_creature_by_guid_like_cpp(eff_target, |creature| {
            let auras = &mut creature.unit_mut().subsystems_mut().auras;
            let slot = auras
                .runtime_applications_like_cpp()
                .values()
                .find(|a| {
                    a.spell_id == spell_id_i32 && caster_filter.is_none_or(|c| a.caster_guid == c)
                })
                .map(|a| a.slot)?;
            let next = auras.mod_runtime_aura_stack_count_like_cpp(slot, delta_i8)?;
            if next == 0 {
                let _ = auras.remove_runtime_application_like_cpp(slot);
                Some(slot)
            } else {
                None
            }
        })
        .flatten();
    if let Some(slot) = removed_slot {
        host.send_packet(&AuraUpdate {
            unit_guid: eff_target,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: None,
            }],
        });
    }
    true
}

pub(super) fn apply_change_aura_effect_amount<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    effect_index: u8,
    new_amount: i32,
) -> bool {
    let eff_target = if target.is_empty() {
        player_guid
    } else {
        target
    };
    let Ok(spell_id_i32) = i32::try_from(spell_id) else {
        return false;
    };
    if eff_target == player_guid {
        return host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                let slot = auras
                    .runtime_applications_like_cpp()
                    .values()
                    .find(|a| a.spell_id == spell_id_i32)
                    .map(|a| a.slot)?;
                let app = auras.runtime_application_mut_like_cpp(slot)?;
                if let Some(row) = app
                    .represented_effect_amounts
                    .iter_mut()
                    .find(|r| r.effect_index == effect_index)
                {
                    row.amount = new_amount;
                } else {
                    app.represented_effect_amounts
                        .push(RepresentedAuraEffectAmountLikeCpp {
                            effect_index,
                            amount: new_amount,
                        });
                }
                Some(())
            })
            .flatten()
            .is_some();
    }
    host.core_mut()
        .mutate_canonical_creature_by_guid_like_cpp(eff_target, |creature| {
            let auras = &mut creature.unit_mut().subsystems_mut().auras;
            let (slot, caster_guid) = auras
                .applied_auras
                .iter()
                .find(|a| a.spell_id == spell_id)
                .map(|a| (a.slot, a.caster_guid))?;
            let eff_ref =
                AppliedAuraRef::new(spell_id, caster_guid, slot, 1u32 << u32::from(effect_index));
            auras.applied_aura_amounts.insert(eff_ref, new_amount);
            if let Some(vis) = auras.visible_aura_applications_like_cpp.get_mut(&slot) {
                if let Some(row) = vis
                    .effect_amounts
                    .iter_mut()
                    .find(|r| r.effect_index == effect_index)
                {
                    row.amount = new_amount;
                } else {
                    vis.effect_amounts.push(VisibleAuraEffectAmountLikeCpp {
                        effect_index,
                        amount: new_amount,
                    });
                }
            }
            Some(())
        })
        .flatten()
        .is_some()
}
