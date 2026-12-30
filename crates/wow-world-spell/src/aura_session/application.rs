// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Applying, removing and expiring represented auras, moved from the World
//! `session/spell_state/aura_application.rs` (#1363 slice 9b).

use std::time::Instant;

use tracing::debug;
use wow_core::ObjectGuid;
use wow_entities::{AuraApplicationLikeCpp as AuraApplication, RepresentedAuraEffectLikeCpp};
use wow_world_entities::SPELL_AURA_INTERRUPT_FLAG_TURNING_LIKE_CPP;

use super::{
    AuraHostLikeCpp, insert_player_visible_aura_like_cpp, next_player_visible_aura_slot_like_cpp,
    send_aura_update_applied,
};
use crate::represented_aura_effect_amounts_like_cpp;

pub const SPELL_AURA_INTERRUPT_FLAG_MOVING_LIKE_CPP: u32 = 0x0000_0008;
pub(crate) const SPELL_AURA_INTERRUPT_FLAG_MOVING_OR_TURNING_LIKE_CPP: u32 =
    SPELL_AURA_INTERRUPT_FLAG_MOVING_LIKE_CPP | SPELL_AURA_INTERRUPT_FLAG_TURNING_LIKE_CPP;

pub fn remove_indoor_outdoor_auras_for_current_position_represented_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
) -> usize {
    if !host.hub_ref().config.vmap_indoor_check_like_cpp {
        return 0;
    }

    let Some(is_outdoors) = host
        .hub_ref()
        .player_world_local_state_like_cpp()
        .and_then(|state| state.is_outdoors_like_cpp())
    else {
        return 0;
    };

    let attribute = if is_outdoors {
        wow_data::spell::attributes::SPELL_ATTR0_ONLY_INDOORS
    } else {
        wow_data::spell::attributes::SPELL_ATTR0_ONLY_OUTDOORS
    };
    remove_represented_auras_with_attribute0_like_cpp(host, attribute)
}

pub fn remove_represented_auras_due_to_spell_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
) -> usize {
    let Some(visible_auras) = host.hub_ref().resolved_player_visible_auras_like_cpp() else {
        return 0;
    };
    let slots = visible_auras
        .values()
        .filter_map(|aura| (aura.spell_id == spell_id).then_some(aura.slot))
        .collect::<Vec<_>>();
    let removed = slots.len();
    for slot in slots {
        let _ = host.remove_aura(slot);
    }
    removed
}

/// Remove only self-cast auras matching `spell_id` (`caster_guid == player_guid`),
/// matching C++ `Unit::RemoveOwnedAura(spell_id, GetGUID())` (`Player::RemoveSpell`,
/// `Player.cpp:3280`).
pub fn remove_represented_owned_auras_due_to_spell_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
) -> usize {
    let Some(player_guid) = host.player_guid() else {
        return 0;
    };
    let Some(visible_auras) = host.hub_ref().resolved_player_visible_auras_like_cpp() else {
        return 0;
    };
    let slots = visible_auras
        .values()
        .filter_map(|aura| {
            (aura.spell_id == spell_id && aura.caster_guid == player_guid).then_some(aura.slot)
        })
        .collect::<Vec<_>>();
    let removed = slots.len();
    for slot in slots {
        let _ = host.remove_aura(slot);
    }
    removed
}

fn item_spell_aura_slots_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    spell_id: i32,
    item_guid: ObjectGuid,
) -> Result<Vec<u8>, &'static str> {
    let mut slots = Vec::new();
    for aura in auras
        .runtime_applications_like_cpp()
        .values()
        .filter(|aura| aura.spell_id == spell_id)
    {
        let metadata = auras
            .aura_persistence_metadata(aura.slot)
            .ok_or("item provenance unavailable for matching looted aura")?;
        if metadata.item_guid == item_guid {
            slots.push(aura.slot);
        }
    }
    slots.sort_unstable();
    Ok(slots)
}

/// Remove only applications created by the selected physical item, matching
/// C++ `Unit::RemoveAurasDueToItemSpell(spellId, castItemGuid)`.
pub fn remove_represented_auras_due_to_item_spell_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    item_guid: ObjectGuid,
) -> Result<usize, &'static str> {
    if item_guid.is_empty() {
        return Err("physical item GUID unavailable for looted-aura removal");
    }
    let auras = host
        .hub_ref()
        .player_aura_subsystem_snapshot_like_cpp()
        .ok_or("Player aura applications unavailable for looted-aura removal")?;
    if !auras.persisted_player_aura_authority_complete_like_cpp()
        || auras.spell_hit_aura_authority_tombstoned_like_cpp()
    {
        return Err(
            "complete untombstoned Player aura authority unavailable for looted-aura removal",
        );
    }
    let slots = item_spell_aura_slots_like_cpp(&auras, spell_id, item_guid)?;
    let removed = slots.len();
    for slot in slots {
        host.remove_aura(slot)
            .map_err(|_| "failed to remove item-owned aura")?;
    }
    Ok(removed)
}

#[cfg(test)]
mod item_spell_removal_tests {
    use super::*;

    fn aura(spell_id: i32, slot: u8) -> wow_entities::AuraApplicationLikeCpp {
        wow_entities::AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid: ObjectGuid::create_player(1, 7),
            slot,
            duration_total: 30_000,
            duration_remaining: 30_000,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        }
    }

    fn persistence(item_guid: ObjectGuid) -> wow_entities::AuraPersistenceMetadata {
        wow_entities::AuraPersistenceMetadata {
            item_guid,
            cast_item_id: 0,
            cast_item_level: 0,
            recalculate_mask: 0,
            charges: 0,
            base_amounts: Vec::new(),
        }
    }

    #[test]
    fn item_spell_removal_selects_only_the_matching_spell_and_physical_item() {
        let first_item = ObjectGuid::create_item(1, 101);
        let other_item = ObjectGuid::create_item(1, 202);
        let mut auras = wow_entities::AuraSubsystem::default();
        for application in [aura(700, 2), aura(700, 3), aura(701, 4)] {
            let slot = application.slot;
            auras.insert_runtime_application_like_cpp(application);
            auras.set_aura_persistence_metadata(
                slot,
                persistence(if slot == 3 { other_item } else { first_item }),
            );
        }

        assert_eq!(
            item_spell_aura_slots_like_cpp(&auras, 700, first_item)
                .expect("all matching spell applications have item provenance"),
            [2],
            "other item GUIDs, different spells and unknown item provenance remain"
        );
        assert_eq!(
            item_spell_aura_slots_like_cpp(&auras, 700, other_item)
                .expect("all matching spell applications have item provenance"),
            [3]
        );

        auras.insert_runtime_application_like_cpp(aura(700, 5));
        assert!(item_spell_aura_slots_like_cpp(&auras, 700, first_item).is_err());
    }
}

pub fn apply_represented_provide_spell_focus_aura_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    effect: &wow_data::SpellEffectInfo,
) -> Result<(), &'static str> {
    let slot = next_player_visible_aura_slot_like_cpp(host)
        .ok_or("No free aura slots or missing Player aura owner")?;

    let aura = AuraApplication {
        spell_id,
        difficulty_id: host.core().current_map_difficulty_id_like_cpp(),
        caster_guid,
        slot,
        duration_total: 30_000,
        duration_remaining: 30_000,
        stack_count: 1,
        aura_flags: 0x0000_0001,
        effect_mask: 1u32 << effect.effect_index,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: Some(RepresentedAuraEffectLikeCpp::ProvideSpellFocus),
        represented_amount: effect.effect_base_points,
        represented_effect_amounts: represented_aura_effect_amounts_like_cpp(effect),
        represented_misc_value: Some(effect.effect_misc_value_1),
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    };

    if !insert_player_visible_aura_like_cpp(host, aura) {
        return Err("Missing Player aura owner");
    }
    send_aura_update_applied(host, spell_id, slot, caster_guid, 30_000, 0x0000_0001, 0x1);

    Ok(())
}

pub(crate) fn remove_represented_auras_with_attribute0_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
    attribute: u32,
) -> usize {
    let Some(spell_store) = host.hub_ref().catalogs.spell_catalogs.spell_store.as_ref() else {
        return 0;
    };
    let Some(visible_auras) = host.hub_ref().resolved_player_visible_auras_like_cpp() else {
        return 0;
    };

    let slots: Vec<u8> = visible_auras
        .values()
        .filter_map(|aura| {
            spell_store
                .has_attribute0_like_cpp(aura.spell_id, attribute)
                .then_some(aura.slot)
        })
        .collect();

    let removed = slots.len();
    for slot in slots {
        let _ = host.remove_aura(slot);
    }
    removed
}

pub fn remove_moving_or_turning_interrupt_auras_for_far_teleport_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
) -> usize {
    let represented_removed = remove_auras_with_interrupt_flags_like_cpp(
        host,
        SPELL_AURA_INTERRUPT_FLAG_MOVING_OR_TURNING_LIKE_CPP,
        0,
    );
    let canonical_removed = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            player
                .unit_mut()
                .subsystems_mut()
                .auras
                .remove_interruptible_auras(SPELL_AURA_INTERRUPT_FLAG_MOVING_OR_TURNING_LIKE_CPP, 0)
                .len()
        })
        .unwrap_or(0);

    represented_removed + canonical_removed
}

pub fn remove_auras_with_interrupt_flags_like_cpp<H: AuraHostLikeCpp>(
    host: &mut H,
    flags: u32,
    flags2: u32,
) -> usize {
    let hub = host.hub_ref();
    let Some(visible_auras) = hub.resolved_player_visible_auras_like_cpp() else {
        return 0;
    };
    let spell_store = hub.catalogs.spell_store().map(AsRef::as_ref);
    let difficulty_store = hub.catalogs.difficulty_store.as_deref();
    let slots: Vec<u8> = visible_auras
        .values()
        .filter(|aura| {
            let [eff_flags, eff_flags2] =
                if aura.aura_interrupt_flags != 0 || aura.aura_interrupt_flags2 != 0 {
                    [aura.aura_interrupt_flags, aura.aura_interrupt_flags2]
                } else {
                    spell_store
                        .and_then(|store| {
                            store.aura_interrupt_flags_for_difficulty_like_cpp(
                                aura.spell_id,
                                aura.difficulty_id,
                                difficulty_store,
                            )
                        })
                        .unwrap_or([0, 0])
                };
            (flags != 0 && eff_flags & flags != 0) || (flags2 != 0 && eff_flags2 & flags2 != 0)
        })
        .map(|aura| aura.slot)
        .collect();

    let removed = slots.len();
    for slot in slots {
        let _ = host.remove_aura(slot);
    }
    removed
}

/// Check all active auras for expiry and remove those whose duration has elapsed.
/// Called from the synchronous tick loop (~every 200ms via creature_tick).
#[cfg(any(test, feature = "test-fixtures"))]
pub fn tick_auras<H: AuraHostLikeCpp>(host: &mut H) {
    tick_auras_expiry_only(host);
    flush_pending_selected_aura_updates(host);
}

/// Run the existing 200ms aura-expiry work without consuming selected deltas.
pub fn tick_auras_expiry_only<H: AuraHostLikeCpp>(host: &mut H) {
    // C++ `Creature::Update` owns creature aura lifetimes; this session
    // expires the creature auras it applied through the same wall-clock
    // sweep it uses for its own auras.
    host.tick_represented_creature_auras_like_cpp();
    let Some(visible_auras) = host.hub_ref().resolved_player_visible_auras_like_cpp() else {
        return;
    };
    if visible_auras.is_empty() {
        return;
    }

    // Without a known current-race row, a nonempty set cannot distinguish a
    // selected sickness application from an unrelated aura. Keep the Player
    // sweep fail-closed so it never claims the selected Unit clock; the
    // creature sweep above retains its independent cadence.
    let sickness_spell = {
        let hub = host.hub_ref();
        let Some(races) = hub.catalogs.chr.races_store.as_deref() else {
            return;
        };
        let Some(race) = races.get(u32::from(hub.player_race_like_cpp())) else {
            return;
        };
        if race.res_sickness_spell_id < 0 {
            return;
        }
        race.res_sickness_spell_id
    };

    // Collect expired slots (avoid borrow conflict)
    let expired: Vec<u8> = visible_auras
        .values()
        .filter(|a| {
            !matches!(a.spell_id, 8_326 | 20_584)
                && (sickness_spell == 0 || a.spell_id != sickness_spell)
                && a.duration_total > 0
                && a.duration_remaining >= 0
                && a.applied_at.elapsed().as_millis() >= a.duration_remaining as u128
        })
        .map(|a| a.slot)
        .collect();

    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    for slot in expired {
        let expiring_aura = visible_auras.get(&slot).cloned();
        let spell_id = expiring_aura.as_ref().map(|a| a.spell_id).unwrap_or(0);
        // C++ `AuraEffect::HandleTriggerSpellOnExpire` (`SpellAuraEffects.cpp:5208-5224`):
        // fires strictly on `AURA_REMOVE_BY_EXPIRE` (never on cancel, dispel, or replace).
        let expire_triggers = match (expiring_aura.as_ref(), spell_store.as_deref()) {
            (Some(aura), Some(store)) if !player_guid.is_empty() => {
                super::collect_expire_triggered_spells_like_cpp(
                    aura,
                    player_guid,
                    store,
                    difficulty_store.as_deref(),
                )
            }
            _ => Vec::new(),
        };
        if host.remove_aura(slot).is_ok() && !expire_triggers.is_empty() {
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                for trigger in expire_triggers {
                    auras.push_pending_aura_trigger_spell_like_cpp(trigger);
                }
            });
        }
        debug!(
            account = host.core().account_id,
            slot = slot,
            spell_id = spell_id,
            "Aura expired"
        );
    }
}

/// Publish selected Ghost/Wisp deltas for an uncoordinated standalone Session
/// fixture. Production selected Player recovery owns these slots.
#[cfg(any(test, feature = "test-fixtures"))]
pub fn flush_pending_selected_aura_updates<H: AuraHostLikeCpp>(host: &mut H) {
    if host
        .hub_ref()
        .resolved_player_visible_auras_like_cpp()
        .is_none_or(|auras| auras.is_empty())
    {
        return;
    }

    // `Unit::m_visibleAurasToUpdate` is a slot-ordered set
    // (`Unit.h:638-639`, `Unit.cpp:13566-13569`). The Rust subsystem already
    // owns the pending slots; consume only the two selected resurrection
    // spells here and leave every other pending aura for its existing owner.
    let pending = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            let mut slots = auras
                .visible_auras_to_update
                .iter()
                .copied()
                .filter(|slot| {
                    auras
                        .runtime_application_like_cpp(*slot)
                        .is_some_and(|aura| matches!(aura.spell_id, 8326 | 20584))
                })
                .collect::<Vec<_>>();
            slots.sort_unstable();
            let applications = slots
                .iter()
                .filter_map(|slot| {
                    Some((
                        auras.runtime_application_like_cpp(*slot)?.clone(),
                        auras.aura_cast_provenance_like_cpp(*slot),
                    ))
                })
                .collect::<Vec<_>>();
            for slot in slots {
                auras.visible_auras_to_update.remove(&slot);
            }
            applications
        })
        .unwrap_or_default();
    for (aura, provenance) in pending {
        let (state, hub) = host.split_spell_state_ref();
        state.send_aura_application_update_with_provenance(hub, &aura, provenance);
    }
}
