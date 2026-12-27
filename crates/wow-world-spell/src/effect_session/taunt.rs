// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! The represented taunt effect (#1363 slice 9d), from the World
//! `session/spell_effects/effect_combat/damage_and_combat_application.rs`.

use super::{SpellEffectHostLikeCpp, sync_represented_creature_threat_to_canonical_like_cpp};
use std::time::Instant;
use wow_core::ObjectGuid;
use wow_data::spell_duration_ms_like_cpp;
use wow_entities::{AuraApplicationLikeCpp as AuraApplication, legacy_aura_duration_pair};

/// Paladin Hand of Reckoning taunt spell (`SpellEffects.cpp:2716`).
pub const SPELL_HAND_OF_RECKONING_LIKE_CPP: i32 = 62_124;
/// Triggered Holy damage spell cast by Hand of Reckoning (`SpellEffects.cpp:2718`).
pub const SPELL_HAND_OF_RECKONING_DAMAGE_LIKE_CPP: i32 = 67_485;

/// C++ `Spell::EffectTaunt` Hand of Reckoning (`62124` -> `67485`) pre-check
/// (`SpellEffects.cpp:2709-2719`): triggers on non-player, non-totem targets
/// (including targets without a threat list such as players' pets) whose
/// current target is not the caster.
pub fn should_trigger_hand_of_reckoning_damage_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    target_guid: ObjectGuid,
) -> bool {
    if spell_id != SPELL_HAND_OF_RECKONING_LIKE_CPP
        || target_guid.is_empty()
        || target_guid.is_player()
    {
        return false;
    }
    let Some(caster_guid) = host.player_guid() else {
        return false;
    };
    if let Some(triggers) =
        host.core()
            .with_represented_creature_like_cpp(target_guid, |creature| {
                !creature.is_totem_unit_type_like_cpp()
                    && creature.unit().data().target != caster_guid
                    && creature.unit().subsystems().combat.current_victim_guid != Some(caster_guid)
            })
    {
        return triggers;
    }
    if target_guid.is_pet()
        && let Some(key) = host.core().current_canonical_player_map_key_like_cpp()
        && let Some(manager) = host.core().canonical_map_manager.as_ref()
        && let Ok(guard) = manager.lock()
        && let Some(managed) = guard.find_map(key.map_id, key.instance_id)
        && let Some(pet) = managed.map().get_typed_pet(target_guid)
    {
        let creature = pet.creature();
        return !creature.is_totem_unit_type_like_cpp()
            && creature.unit().data().target != caster_guid
            && creature.unit().subsystems().combat.current_victim_guid != Some(caster_guid);
    }
    false
}

/// C++ `Spell::EffectTaunt` / `SPELL_EFFECT_ATTACK_ME`.
pub fn apply_taunt_effect_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    target_guid: ObjectGuid,
    enforce_effect_taunt_current_victim_gate: bool,
    provenance: wow_entities::AuraCastProvenanceLikeCpp,
) -> Result<(), &'static str> {
    let player_guid = host.player_guid().ok_or("No player GUID")?;
    let difficulty = host.core().current_map_difficulty_id_like_cpp();
    let taunt_effect_mask = host.hub_ref().catalogs.spell_store().and_then(|store| {
        store
            .effects_for_difficulty_like_cpp(
                spell_id,
                difficulty,
                host.hub_ref()
                    .catalogs
                    .difficulty_store()
                    .map(AsRef::as_ref),
            )
            .and_then(|effects| {
                effects.iter().find_map(|effect| {
                    (effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                        && effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_MOD_TAUNT)
                        .then(|| 1u32.checked_shl(effect.effect_index))
                        .flatten()
                })
            })
    });
    let base_duration_ms = {
        let duration_index = host
            .hub_ref()
            .catalogs
            .spell_catalogs
            .spell_misc_store
            .as_deref()
            .and_then(|store| {
                store.entry_for_spell_difficulty_like_cpp(
                    u32::try_from(spell_id).unwrap_or(0),
                    host.core().current_map_difficulty_id_like_cpp(),
                )
            })
            .map(|entry| u32::from(entry.duration_index))
            .unwrap_or(0);
        spell_duration_ms_like_cpp(
            duration_index,
            host.hub_ref()
                .catalogs
                .spell_catalogs
                .spell_duration_store
                .as_deref(),
        )
    };
    // C++ `Unit::ApplyDiminishingToDuration` for `DIMINISHING_TAUNT` (`Unit.cpp:8698-8714`):
    // creatures with `CREATURE_FLAG_EXTRA_OBEYS_TAUNT_DIMINISHING_RETURNS` diminish
    // `100% -> 65% -> 42.25% -> 27.4625% -> Immune` (`SMSG_SPELL_MISS_LOG(Immune)`).
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let (spell_info_opt, difficulties, class_options) = {
        let hub = host.hub_ref();
        (
            hub.catalogs
                .spell_store()
                .and_then(|s| s.get(spell_id))
                .cloned(),
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
        )
    };
    let dr_outcome = if let Some(ref spell_info) = spell_info_opt
        && base_duration_ms > 0
    {
        host.core_mut()
            .mutate_world_creature(target_guid, |creature| {
                let flags_extra = creature.lifecycle_metadata().flags_extra;
                crate::resolve_and_advance_diminishing_on_unit_like_cpp(
                    &mut creature.unit_mut().subsystems_mut().auras,
                    false,
                    flags_extra,
                    true,
                    spell_info,
                    base_duration_ms,
                    now_ms,
                    difficulty,
                    difficulties.as_deref(),
                    class_options.as_deref(),
                )
            })
    } else {
        None
    };
    if let Some(dr) = dr_outcome
        && dr.duration_ms == 0
    {
        host.send_packet(&wow_packet::packets::combat::SpellMissLog {
            spell_id,
            caster: player_guid,
            entries: vec![wow_packet::packets::combat::SpellMissLogEntry {
                victim: target_guid,
                miss_reason: 4, // SPELL_MISS_IMMUNE
            }],
        });
        return Ok(());
    }
    let duration_ms = dr_outcome.map_or(base_duration_ms, |dr| dr.duration_ms);
    let dr_group = dr_outcome.map_or(wow_entities::DIMINISHING_NONE, |dr| dr.group);
    let visible_duration = if duration_ms == -1 {
        Some((-1, -1))
    } else {
        u32::try_from(duration_ms)
            .ok()
            .and_then(|duration| legacy_aura_duration_pair(duration, duration))
    };
    let Some((visible_duration_total, visible_duration_remaining)) = visible_duration else {
        return Err("Taunt aura duration exceeds the signed application range");
    };

    let Some((threat_value, taunt_slot)) = host
        .core_mut()
        .mutate_world_creature(target_guid, |creature| {
            if creature.is_totem_unit_type_like_cpp() {
                return None;
            }
            let combat = &mut creature.unit_mut().subsystems_mut().combat;
            if !combat.owner_can_have_threat_list
                || (enforce_effect_taunt_current_victim_gate
                    && combat.current_victim_guid == Some(player_guid))
            {
                return None;
            }
            let threat = (!combat.is_threat_list_empty(false))
                .then(|| combat.match_unit_threat_to_highest_threat_like_cpp(player_guid))
                .flatten();
            if taunt_effect_mask.is_none() {
                combat
                    .set_threat_taunt_state(player_guid, wow_entities::ThreatTauntState::Taunt(1));
                combat.current_victim_guid = Some(player_guid);
            }
            let taunt_slot = taunt_effect_mask.filter(|_| duration_ms != 0).and_then(
                |effect_mask| {
                    let slot = wow_world_core::creature_projection::apply_taunt_aura_with_provenance_like_cpp(
                        creature,
                        player_guid,
                        u32::try_from(spell_id).ok()?,
                        effect_mask,
                        duration_ms,
                        provenance,
                    )?;
                    if dr_group != wow_entities::DIMINISHING_NONE {
                        creature
                            .unit_mut()
                            .subsystems_mut()
                            .auras
                            .apply_diminishing_aura(dr_group, true, now_ms);
                    }
                    Some(slot)
                },
            );
            Some((threat, taunt_slot))
        })
        .flatten()
    else {
        return Ok(());
    };

    if let Some(threat_value) = threat_value {
        sync_represented_creature_threat_to_canonical_like_cpp(
            host,
            target_guid,
            player_guid,
            threat_value,
        );
    }
    if let (Some(slot), Some(effect_mask)) = (taunt_slot, taunt_effect_mask) {
        use wow_packet::ServerPacket;

        let aura = AuraApplication {
            spell_id,
            difficulty_id: host.core().current_map_difficulty_id_like_cpp(),
            caster_guid: player_guid,
            slot,
            duration_total: visible_duration_total,
            duration_remaining: visible_duration_remaining,
            stack_count: 1,
            aura_flags: 0,
            effect_mask,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        };
        let mut aura_info = crate::session::player_aura_info_like_cpp(
            &aura,
            host.hub_ref().player_level_like_cpp(),
            host.core().player_map_id_like_cpp(),
        );
        if duration_ms == -1 {
            // Preserve this Taunt packet's legacy optional -1 duration fields;
            // canonical AuraApplication state remains signed at -1/-1.
            let data = aura_info
                .aura_data
                .as_mut()
                .expect("Taunt AuraInfo carries aura data");
            data.duration_ms = Some(-1);
            data.remaining_ms = Some(-1);
        }
        let packet = wow_packet::packets::misc::AuraUpdate {
            unit_guid: target_guid,
            update_all: false,
            auras: vec![aura_info],
        };
        host.send_packet(&packet);
        host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, packet.to_bytes());
    }

    Ok(())
}
