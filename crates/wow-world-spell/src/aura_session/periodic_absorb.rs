// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Damage and heal absorb shield consumption during periodic aura ticks.

use wow_core::ObjectGuid;

use crate::SpellExecutionHostLikeCpp;

pub(super) fn apply_periodic_damage_absorb_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
    raw_damage: u32,
) -> (u32, u32) {
    if raw_damage == 0 {
        return (0, 0);
    }
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return (raw_damage, 0);
    };
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    if target_is_player {
        let Some(auras) = host.core().canonical_player_snapshot_like_cpp(|player| {
            player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .clone()
        }) else {
            return (raw_damage, 0);
        };
        let shields = crate::aura_effects::player_absorb_shields_like_cpp(
            &auras,
            spell_store.as_ref(),
            difficulty_id,
            difficulty_store.as_deref(),
            school_mask,
        );
        let script_store = host
            .hub_ref()
            .catalogs
            .spell_catalogs
            .spell_script_names_store_like_cpp()
            .cloned();
        let (absorb, script_actions) = if let Some(store) = script_store.as_deref() {
            let owner_snap =
                crate::spell_scripts::UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(
                    host.core(),
                    target_guid,
                );
            crate::melee_rules::represented_melee_absorb_with_scripts_like_cpp(
                &shields,
                raw_damage,
                0.0,
                Some(store),
                &owner_snap,
                None,
            )
        } else {
            (
                crate::melee_rules::represented_melee_absorb_like_cpp(&shields, raw_damage, 0.0),
                Vec::new(),
            )
        };
        let _ = crate::spell_scripts::flush_sync_script_actions_for_player_host_like_cpp(
            host,
            script_actions,
        );
        if absorb.absorbed == 0 {
            return (absorb.damage, 0);
        }
        for consumption in &absorb.consumed {
            let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                crate::aura_effects::write_absorbed_shield_amount_like_cpp(
                    player,
                    consumption.slot,
                    consumption.effect_index,
                    consumption.remaining,
                );
            });
            if consumption.removed {
                let _ = host.remove_aura(consumption.slot);
            }
        }
        (absorb.damage, absorb.absorbed)
    } else {
        let Some(shields) =
            host.core()
                .with_represented_creature_like_cpp(target_guid, |creature| {
                    crate::aura_effects::creature_absorb_shields_like_cpp(
                        &creature.unit().subsystems().auras,
                        spell_store.as_ref(),
                        difficulty_id,
                        difficulty_store.as_deref(),
                        school_mask,
                    )
                })
        else {
            return (raw_damage, 0);
        };
        let script_store = host
            .hub_ref()
            .catalogs
            .spell_catalogs
            .spell_script_names_store_like_cpp()
            .cloned();
        let (absorb, script_actions) = if let Some(store) = script_store.as_deref() {
            let owner_snap =
                crate::spell_scripts::UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(
                    host.core(),
                    target_guid,
                );
            crate::melee_rules::represented_melee_absorb_with_scripts_like_cpp(
                &shields,
                raw_damage,
                0.0,
                Some(store),
                &owner_snap,
                None,
            )
        } else {
            (
                crate::melee_rules::represented_melee_absorb_like_cpp(&shields, raw_damage, 0.0),
                Vec::new(),
            )
        };
        let _ = crate::spell_scripts::flush_sync_script_actions_for_player_host_like_cpp(
            host,
            script_actions,
        );
        if absorb.absorbed == 0 {
            return (absorb.damage, 0);
        }
        let mut removed_slots = Vec::new();
        for consumption in &absorb.consumed {
            let _ = host.core_mut().mutate_canonical_creature_by_guid_like_cpp(
                target_guid,
                |creature| {
                    crate::aura_effects::write_creature_absorbed_shield_amount_like_cpp(
                        creature,
                        consumption.slot,
                        consumption.effect_index,
                        consumption.remaining,
                        consumption.removed,
                    )
                },
            );
            if consumption.removed {
                removed_slots.push(consumption.slot);
            }
        }
        for slot in removed_slots {
            host.core()
                .send_packet(&wow_packet::packets::misc::AuraUpdate {
                    unit_guid: target_guid,
                    update_all: false,
                    auras: vec![wow_packet::packets::misc::AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    }],
                });
        }
        (absorb.damage, absorb.absorbed)
    }
}

pub(super) fn apply_periodic_heal_absorb_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    healer_guid: ObjectGuid,
    spell_id: i32,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
    raw_heal: u32,
) -> (u32, u32) {
    if raw_heal == 0 {
        return (0, 0);
    }
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return (raw_heal, 0);
    };
    let original_heal = i32::try_from(raw_heal).unwrap_or(i32::MAX);
    if target_is_player {
        let Some(auras) = host.core().canonical_player_snapshot_like_cpp(|player| {
            player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .clone()
        }) else {
            return (raw_heal, 0);
        };
        let shields = crate::aura_effects::player_heal_absorb_shields_like_cpp(
            &auras,
            spell_store.as_ref(),
            school_mask,
        );
        let absorb = crate::melee_rules::represented_heal_absorb_like_cpp(&shields, raw_heal);
        if absorb.absorbed == 0 {
            return (absorb.heal, 0);
        }
        for consumption in &absorb.consumed {
            let shield = host
                .core()
                .canonical_player_snapshot_like_cpp(|player| {
                    player
                        .unit()
                        .subsystems()
                        .auras
                        .runtime_application_like_cpp(consumption.slot)
                        .map(|aura| (aura.caster_guid, aura.spell_id))
                })
                .flatten();
            if let Some((absorb_caster, absorb_spell_id)) = shield
                && consumption.consumed > 0
            {
                host.send_packet(&wow_packet::packets::combat::SpellHealAbsorbLog {
                    target: target_guid,
                    absorb_caster,
                    healer: healer_guid,
                    absorb_spell_id,
                    absorbed_spell_id: spell_id,
                    absorbed: consumption.consumed,
                    original_heal,
                });
            }
            let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                crate::aura_effects::write_absorbed_shield_amount_like_cpp(
                    player,
                    consumption.slot,
                    consumption.effect_index,
                    consumption.remaining,
                );
            });
            if consumption.removed {
                let _ = host.remove_aura(consumption.slot);
            }
        }
        (absorb.heal, absorb.absorbed)
    } else {
        let Some(shields) =
            host.core()
                .with_represented_creature_like_cpp(target_guid, |creature| {
                    crate::aura_effects::creature_heal_absorb_shields_like_cpp(
                        &creature.unit().subsystems().auras,
                        spell_store.as_ref(),
                        school_mask,
                    )
                })
        else {
            return (raw_heal, 0);
        };
        let absorb = crate::melee_rules::represented_heal_absorb_like_cpp(&shields, raw_heal);
        if absorb.absorbed == 0 {
            return (absorb.heal, 0);
        }
        let mut removed_slots = Vec::new();
        for consumption in &absorb.consumed {
            let shield = host
                .core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                    crate::aura_effects::write_creature_absorbed_shield_amount_like_cpp(
                        creature,
                        consumption.slot,
                        consumption.effect_index,
                        consumption.remaining,
                        consumption.removed,
                    )
                })
                .flatten();
            if let Some((absorb_caster, absorb_spell_id)) = shield
                && consumption.consumed > 0
            {
                host.send_packet(&wow_packet::packets::combat::SpellHealAbsorbLog {
                    target: target_guid,
                    absorb_caster,
                    healer: healer_guid,
                    absorb_spell_id,
                    absorbed_spell_id: spell_id,
                    absorbed: consumption.consumed,
                    original_heal,
                });
            }
            if consumption.removed {
                removed_slots.push(consumption.slot);
            }
        }
        for slot in removed_slots {
            host.core()
                .send_packet(&wow_packet::packets::misc::AuraUpdate {
                    unit_guid: target_guid,
                    update_all: false,
                    auras: vec![wow_packet::packets::misc::AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    }],
                });
        }
        (absorb.heal, absorb.absorbed)
    }
}
