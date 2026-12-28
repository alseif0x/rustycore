// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 damage-break aura interrupts (`Unit::DealDamage`, `Unit.cpp:816-826, 1024-1025`)
//! for Wave P2.190:
//! - Interrupts `SpellAuraInterruptFlags::Damage` (`0x0000_0002`) BEFORE checking `!damage`
//!   so absorbed hits break damage-breakable CC/food/drink auras (skipping spells carrying
//!   `SPELL_ATTR4_REACTIVE_DAMAGE_PROC` `0x4000` and never self-breaking the triggering spell).
//! - Interrupts `SpellAuraInterruptFlags::NonPeriodicDamage` (`0x0100_0000`) on positive
//!   direct melee or spell damage (`DIRECT_DAMAGE || SPELL_DIRECT_DAMAGE`), never DoT ticks.

use wow_constants::{UnitFlags, UnitState, movement::MovementFlag};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types};
use wow_data::{DifficultyStore, SpellClassOptionsStore, SpellStore};
use wow_entities::{DIMINISHING_NONE, Unit};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};

use crate::SpellExecutionHostLikeCpp;

const CC_UNIT_FLAGS_MASK: UnitFlags = UnitFlags::STUNNED
    .union(UnitFlags::CONFUSED)
    .union(UnitFlags::FLEEING)
    .union(UnitFlags::SILENCED)
    .union(UnitFlags::PACIFIED);

/// Sync canonical `UnitState::{STUNNED, CONFUSED, FLEEING, ROOT}` with CC `UnitFlags`
/// and `MovementFlag::ROOT` (`Unit.cpp:10765-10870`).
pub fn sync_unit_cc_states_from_flags_like_cpp(unit: &mut Unit, flags: UnitFlags, rooted: bool) {
    let mut states = 0_u32;
    if flags.contains(UnitFlags::STUNNED) {
        states |= UnitState::STUNNED.bits();
    }
    if flags.contains(UnitFlags::CONFUSED) {
        states |= UnitState::CONFUSED.bits();
    }
    if flags.contains(UnitFlags::FLEEING) {
        states |= UnitState::FLEEING.bits();
    }
    if rooted {
        states |= UnitState::ROOT.bits();
    }
    const CC_STATES: u32 = UnitState::STUNNED.bits()
        | UnitState::CONFUSED.bits()
        | UnitState::FLEEING.bits()
        | UnitState::ROOT.bits();
    unit.clear_unit_state(CC_STATES & !states);
    if states != 0 {
        unit.add_unit_state(states);
    }
}

/// Recompute a canonical `Unit`'s CC `UnitFlags`, `MovementFlag::ROOT`, and
/// `UnitState::{STUNNED, CONFUSED, FLEEING, ROOT}` directly from its auras.
pub fn sync_unit_cc_flags_and_states_from_auras_like_cpp(
    unit: &mut Unit,
    spell_store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    difficulty_id: u8,
) {
    let mut flags = UnitFlags::empty();
    let mut rooted = false;
    {
        let auras = &unit.subsystems().auras;
        for &aura_type in &[
            aura_types::SPELL_AURA_MOD_STUN,
            aura_types::SPELL_AURA_MOD_STUN_DISABLE_GRAVITY,
            aura_types::SPELL_AURA_MOD_CONFUSE,
            aura_types::SPELL_AURA_MOD_FEAR,
            aura_types::SPELL_AURA_MOD_SILENCE,
            aura_types::SPELL_AURA_MOD_PACIFY,
            aura_types::SPELL_AURA_MOD_PACIFY_SILENCE,
            aura_types::SPELL_AURA_MOD_ROOT,
            aura_types::SPELL_AURA_MOD_ROOT_2,
            aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY,
        ] {
            if auras.has_aura_type_like_cpp(aura_type) {
                let (cc, is_root) = super::periodic_and_cc::cc_flags_from_aura_type(aura_type);
                flags |= cc;
                rooted |= is_root;
            }
        }
        if let Some(store) = spell_store {
            for app in auras.runtime_applications_like_cpp().values() {
                if let Some(effects) = store
                    .effects_for_difficulty_like_cpp(app.spell_id, app.difficulty_id, difficulties)
                    .filter(|s| !s.is_empty())
                    .or_else(|| store.get(app.spell_id).map(wow_data::SpellInfo::effects))
                {
                    for eff in effects {
                        if app.effect_mask & (1u32 << eff.effect_index) != 0 {
                            let (cc, is_root) =
                                super::periodic_and_cc::cc_flags_from_aura_type(eff.effect_aura);
                            flags |= cc;
                            rooted |= is_root;
                        }
                    }
                }
            }
            for applied in &auras.applied_auras {
                let sid = applied.spell_id as i32;
                if let Some(effects) = store
                    .effects_for_difficulty_like_cpp(sid, difficulty_id, difficulties)
                    .filter(|s| !s.is_empty())
                    .or_else(|| store.get(sid).map(wow_data::SpellInfo::effects))
                {
                    for eff in effects {
                        if applied.effect_mask & (1u32 << eff.effect_index) != 0 {
                            let (cc, is_root) =
                                super::periodic_and_cc::cc_flags_from_aura_type(eff.effect_aura);
                            flags |= cc;
                            rooted |= is_root;
                        }
                    }
                }
            }
        }
    }
    let current = unit.unit_flags_like_cpp();
    unit.set_unit_flags_like_cpp((current & !CC_UNIT_FLAGS_MASK) | flags);
    let mut mov = unit.movement_flags_like_cpp();
    if rooted {
        mov.insert(MovementFlag::ROOT);
    } else {
        mov.remove(MovementFlag::ROOT);
    }
    unit.set_movement_flags_like_cpp(mov);
    sync_unit_cc_states_from_flags_like_cpp(unit, flags, rooted);
}

/// C++ `SpellAuraInterruptFlags::Damage` (`SpellDefines.h:74`).
pub const SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP: u32 = 0x0000_0002;
/// C++ `SpellAuraInterruptFlags::NonPeriodicDamage` (`SpellDefines.h:99`).
pub const SPELL_AURA_INTERRUPT_FLAG_NON_PERIODIC_DAMAGE_LIKE_CPP: u32 = 0x0100_0000;

fn compute_damage_interrupt_mask_like_cpp(
    spell_store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    difficulty_id: u8,
    triggering_spell_id: Option<i32>,
    is_direct_damage: bool,
    positive_damage: bool,
    absorbed_or_positive: bool,
) -> u32 {
    if !absorbed_or_positive {
        return 0;
    }
    let reactive_proc = triggering_spell_id.is_some_and(|sid| {
        spell_store.is_some_and(|store| {
            store
                .misc_attributes_for_difficulty_like_cpp(sid, difficulty_id, difficulties)
                .is_some_and(|attrs| attrs[4] & attributes::SPELL_ATTR4_REACTIVE_DAMAGE_PROC != 0)
        })
    });
    let mut mask = 0_u32;
    if !reactive_proc {
        mask |= SPELL_AURA_INTERRUPT_FLAG_DAMAGE_LIKE_CPP;
    }
    if is_direct_damage && positive_damage {
        mask |= SPELL_AURA_INTERRUPT_FLAG_NON_PERIODIC_DAMAGE_LIKE_CPP;
    }
    mask
}

/// Remove damage-broken auras directly from a canonical `Unit` (creature or player),
/// updating DR stacks (`Unit::ApplyDiminishingAura(group, false)`) and returning
/// the removed `(slot, spell_id)` pairs so callers publish `SMSG_AURA_UPDATE` outside locks.
#[allow(clippy::too_many_arguments)]
pub fn interrupt_unit_auras_on_damage_like_cpp(
    unit: &mut Unit,
    is_player: bool,
    spell_store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    difficulty_id: u8,
    triggering_spell_id: Option<i32>,
    is_direct_damage: bool,
    positive_damage: bool,
    absorbed_or_positive: bool,
    now_ms: u64,
) -> Vec<(u8, i32)> {
    let mask = compute_damage_interrupt_mask_like_cpp(
        spell_store,
        difficulties,
        difficulty_id,
        triggering_spell_id,
        is_direct_damage,
        positive_damage,
        absorbed_or_positive,
    );
    if mask == 0 {
        return Vec::new();
    }

    let mut removed = Vec::new();
    let auras = &mut unit.subsystems_mut().auras;

    if is_player {
        let matching: Vec<(u8, i32, u8)> = auras
            .runtime_applications_like_cpp()
            .values()
            .filter_map(|app| {
                if triggering_spell_id == Some(app.spell_id) {
                    return None;
                }
                let flags = if app.aura_interrupt_flags != 0 {
                    app.aura_interrupt_flags
                } else {
                    spell_store
                        .and_then(|s| {
                            s.aura_interrupt_flags_for_difficulty_like_cpp(
                                app.spell_id,
                                app.difficulty_id,
                                difficulties,
                            )
                        })
                        .map_or(0, |f| f[0])
                };
                (flags & mask != 0).then_some((app.slot, app.spell_id, app.difficulty_id))
            })
            .collect();
        for (slot, spell_id, diff) in matching {
            let _ = auras.remove_runtime_application_like_cpp(slot);
            if let Ok(sid_u32) = u32::try_from(spell_id) {
                let _ = auras.remove_auras_due_to_spell_like_cpp(sid_u32, ObjectGuid::EMPTY, 0);
            }
            let _ = auras.clear_visible(slot);
            if let Some(info) = spell_store.and_then(|s| s.get(spell_id)) {
                let dr = super::diminishing::classify_spell_diminish_info_like_cpp(
                    info,
                    diff,
                    difficulties,
                    class_options,
                );
                if dr.group != DIMINISHING_NONE {
                    auras.apply_diminishing_aura(dr.group, false, now_ms);
                }
            }
            removed.push((slot, spell_id));
        }
    } else {
        let matching: Vec<(u8, u32, ObjectGuid, u32)> = auras
            .applied_auras
            .iter()
            .filter_map(|applied| {
                let sid_i32 = i32::try_from(applied.spell_id).ok()?;
                if triggering_spell_id == Some(sid_i32) {
                    return None;
                }
                let flags = spell_store
                    .and_then(|s| {
                        s.aura_interrupt_flags_for_difficulty_like_cpp(
                            sid_i32,
                            difficulty_id,
                            difficulties,
                        )
                    })
                    .map_or(0, |f| f[0]);
                (flags & mask != 0).then_some((
                    applied.slot,
                    applied.spell_id,
                    applied.caster_guid,
                    applied.effect_mask,
                ))
            })
            .collect();

        let mut released_spells = Vec::new();
        for (slot, spell_id, caster_guid, effect_mask) in matching {
            let applied =
                wow_entities::AppliedAuraRef::new(spell_id, caster_guid, slot, effect_mask);
            if auras.unapply_aura(applied, 0) {
                let _ = auras.clear_visible(slot);
                let _ = auras.remove_runtime_application_like_cpp(slot);
                let sid_i32 = spell_id as i32;
                if !removed.iter().any(|&(s, _)| s == slot) {
                    removed.push((slot, sid_i32));
                }
                if !released_spells.contains(&sid_i32) {
                    released_spells.push(sid_i32);
                }
            }
        }
        for sid_i32 in released_spells {
            if let Some(info) = spell_store.and_then(|s| s.get(sid_i32)) {
                let dr = super::diminishing::classify_spell_diminish_info_like_cpp(
                    info,
                    difficulty_id,
                    difficulties,
                    class_options,
                );
                if dr.group != DIMINISHING_NONE {
                    auras.apply_diminishing_aura(dr.group, false, now_ms);
                }
            }
        }
    }

    removed
}

/// Interrupt damage-breakable auras on the owning session's canonical player
/// (`Unit.cpp:816-826, 1024-1025`) through `host.remove_aura(slot)`, emitting
/// `SMSG_AURA_UPDATE` and resyncing CC flags/`UnitState` outside locks.
pub fn interrupt_player_auras_on_damage_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    triggering_spell_id: Option<i32>,
    is_direct_damage: bool,
    positive_damage: bool,
    absorbed_or_positive: bool,
) -> usize {
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let slots: Vec<u8> = {
        let hub = host.hub_ref();
        let store = hub.catalogs.spell_store().map(AsRef::as_ref);
        let diffs = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let mask = compute_damage_interrupt_mask_like_cpp(
            store,
            diffs,
            difficulty_id,
            triggering_spell_id,
            is_direct_damage,
            positive_damage,
            absorbed_or_positive,
        );
        if mask == 0 {
            return 0;
        }
        let Some(visible) = hub.resolved_player_visible_auras_like_cpp() else {
            return 0;
        };
        visible
            .values()
            .filter(|app| {
                if triggering_spell_id == Some(app.spell_id) {
                    return false;
                }
                let flags = if app.aura_interrupt_flags != 0 {
                    app.aura_interrupt_flags
                } else {
                    store
                        .and_then(|s| {
                            s.aura_interrupt_flags_for_difficulty_like_cpp(
                                app.spell_id,
                                app.difficulty_id,
                                diffs,
                            )
                        })
                        .map_or(0, |f| f[0])
                };
                flags & mask != 0
            })
            .map(|app| app.slot)
            .collect()
    };
    if slots.is_empty() {
        return 0;
    }
    let mut removed = 0;
    for slot in slots {
        if host.remove_aura(slot).is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        crate::sync_player_cc_unit_flags_like_cpp(host);
    }
    removed
}

/// Interrupt damage-breakable auras on a canonical map creature target,
/// emitting slot-clear `SMSG_AURA_UPDATE` and resyncing CC flags/`UnitState` outside locks.
pub fn interrupt_creature_auras_on_damage_like_cpp<H: crate::SpellEffectHostLikeCpp>(
    host: &mut H,
    creature_guid: ObjectGuid,
    triggering_spell_id: Option<i32>,
    is_direct_damage: bool,
    positive_damage: bool,
    absorbed_or_positive: bool,
) -> usize {
    if !creature_guid.is_creature_or_vehicle() || !absorbed_or_positive {
        return 0;
    }
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let (spell_store, diffs, class_options) = {
        let hub = host.hub_ref();
        (
            hub.catalogs.spell_store().cloned(),
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
        )
    };
    let removed = host
        .core_mut()
        .mutate_canonical_creature_by_guid_like_cpp(creature_guid, |creature| {
            let removed = interrupt_unit_auras_on_damage_like_cpp(
                creature.unit_mut(),
                false,
                spell_store.as_deref(),
                diffs.as_deref(),
                class_options.as_deref(),
                difficulty_id,
                triggering_spell_id,
                is_direct_damage,
                positive_damage,
                absorbed_or_positive,
                now_ms,
            );
            if !removed.is_empty() {
                sync_unit_cc_flags_and_states_from_auras_like_cpp(
                    creature.unit_mut(),
                    spell_store.as_deref(),
                    diffs.as_deref(),
                    difficulty_id,
                );
            }
            removed
        })
        .unwrap_or_default();
    if removed.is_empty() {
        return 0;
    }
    let packet = AuraUpdate {
        unit_guid: creature_guid,
        update_all: false,
        auras: removed
            .iter()
            .map(|&(slot, _)| AuraInfoLikeCpp {
                slot,
                aura_data: None,
            })
            .collect(),
    };
    host.send_packet(&packet);
    host.broadcast_creature_packet_to_visible_set_like_cpp(creature_guid, packet.to_bytes());
    removed.len()
}

/// Interrupt damage-breakable auras on a remote canonical player target (PvP),
/// emitting slot-clear `SMSG_AURA_UPDATE` and syncing CC flags/`UnitState` outside locks.
pub fn interrupt_remote_player_auras_on_damage_like_cpp<H: crate::SpellEffectHostLikeCpp>(
    host: &mut H,
    victim_guid: ObjectGuid,
    triggering_spell_id: Option<i32>,
    is_direct_damage: bool,
    positive_damage: bool,
    absorbed_or_positive: bool,
) -> usize {
    if !victim_guid.is_player() || !absorbed_or_positive {
        return 0;
    }
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let (spell_store, diffs, class_options) = {
        let hub = host.hub_ref();
        (
            hub.catalogs.spell_store().cloned(),
            hub.catalogs.difficulty_store().cloned(),
            hub.catalogs.spell_class_options_store().cloned(),
        )
    };
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return 0;
    };
    let (map_id, instance_id) = host.core().current_runtime_map_key_like_cpp();
    let (removed, victim_pos) = {
        let Ok(mut mgr) = manager.lock() else {
            return 0;
        };
        let Some(map_entry) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return 0;
        };
        let Some(victim) = map_entry.map_mut().get_typed_player_mut(victim_guid) else {
            return 0;
        };
        let victim_pos = victim.unit().world().position();
        let removed = interrupt_unit_auras_on_damage_like_cpp(
            victim.unit_mut(),
            true,
            spell_store.as_deref(),
            diffs.as_deref(),
            class_options.as_deref(),
            difficulty_id,
            triggering_spell_id,
            is_direct_damage,
            positive_damage,
            absorbed_or_positive,
            now_ms,
        );
        if !removed.is_empty() {
            sync_unit_cc_flags_and_states_from_auras_like_cpp(
                victim.unit_mut(),
                spell_store.as_deref(),
                diffs.as_deref(),
                difficulty_id,
            );
        }
        (removed, victim_pos)
    };
    if removed.is_empty() {
        return 0;
    }
    let packet = AuraUpdate {
        unit_guid: victim_guid,
        update_all: false,
        auras: removed
            .iter()
            .map(|&(slot, _)| AuraInfoLikeCpp {
                slot,
                aura_data: None,
            })
            .collect(),
    };
    let bytes = packet.to_bytes();
    host.send_packet(&packet);
    if host.player_guid() != Some(victim_guid) {
        host.core()
            .packet_publication_access_like_cpp()
            .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                victim_guid,
                victim_pos,
                bytes,
                false,
            );
    }
    removed.len()
}
