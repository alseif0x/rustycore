// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `UnitCondition.db2` snapshot builders and evaluators
//! (`ConditionMgr.cpp:3608-3921`, `SpellInfo.cpp:4454-4455`, Wave P2.229 / `#48`).

use std::collections::HashSet;

use wow_conditions::{
    UnitConditionAuraSnapshotLikeCpp, UnitConditionSnapshotLikeCpp,
    is_unit_meeting_condition_like_cpp,
};
use wow_constants::movement::MovementFlag;
use wow_constants::{PowerType, UnitFlags};
use wow_core::ObjectGuid;
use wow_data::{ConditionPresenceCatalog, SpellStore, UnitConditionStoreLikeCpp};
use wow_entities::{
    Creature, CurrentSpellSlot, EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_OFFHAND, Player,
    SUMMON_SLOT_TOTEM, SUMMON_SLOT_TOTEM_2, SUMMON_SLOT_TOTEM_3, SUMMON_SLOT_TOTEM_4, Unit,
};

/// C++ `AFLAG_NEGATIVE` (`SpellAuraDefines.h`).
const AFLAG_NEGATIVE_LIKE_CPP: u32 = 0x0000_0010;
/// C++ `SpellAuraInterruptFlags::Damage` (`0x0000_0002`).
const SPELL_AURA_INTERRUPT_DAMAGE_LIKE_CPP: u32 = 0x0000_0002;

#[inline]
fn guid_to_u128_like_cpp(guid: ObjectGuid) -> u128 {
    u128::from_le_bytes(guid.to_raw_bytes())
}

fn power_pct_like_cpp(unit: &Unit, pt: PowerType) -> i32 {
    let max = unit.get_max_power(pt);
    if max == 0 {
        0
    } else {
        ((unit.get_power(pt) as f64 / max as f64) * 100.0) as i32
    }
}

fn collect_unit_condition_auras_like_cpp(
    unit: &Unit,
    spell_store: Option<&SpellStore>,
) -> Vec<UnitConditionAuraSnapshotLikeCpp> {
    let mut out = Vec::new();
    let mut seen_runtime = HashSet::new();
    for app in unit
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
    {
        seen_runtime.insert(app.spell_id);
        let (dispel_type, mechanic_mask, school_mask, effect_auras) = if let Some(store) =
            spell_store
        {
            let dispel =
                store.dispel_type_for_difficulty_like_cpp(app.spell_id, app.difficulty_id, None)
                    as i32;
            let mech = store.spell_all_effects_mechanic_mask_for_difficulty_like_cpp(
                app.spell_id,
                app.difficulty_id,
                None,
            );
            let school = u32::from(
                store
                    .school_mask_for_difficulty_like_cpp(app.spell_id, app.difficulty_id, None)
                    .unwrap_or(0),
            );
            let effs: Vec<i32> = store
                .get(app.spell_id)
                .map(|s| {
                    s.effects
                        .iter()
                        .filter(|e| e.effect_aura != 0)
                        .map(|e| e.effect_aura)
                        .collect()
                })
                .unwrap_or_default();
            (dispel, mech, school, effs)
        } else {
            (0, 0, 0, Vec::new())
        };
        out.push(UnitConditionAuraSnapshotLikeCpp {
            spell_id: app.spell_id,
            is_negative: (app.aura_flags & AFLAG_NEGATIVE_LIKE_CPP) != 0,
            dispel_type,
            mechanic_mask,
            school_mask,
            effect_auras,
            canceled_by_damage: (app.aura_interrupt_flags & SPELL_AURA_INTERRUPT_DAMAGE_LIKE_CPP)
                != 0,
        });
    }
    for applied in &unit.subsystems().auras.applied_auras {
        let spell_id = applied.spell_id as i32;
        if seen_runtime.contains(&spell_id) {
            continue;
        }
        let (dispel_type, mechanic_mask, school_mask, effect_auras) =
            if let Some(store) = spell_store {
                let dispel = store.dispel_type_for_difficulty_like_cpp(spell_id, 0, None) as i32;
                let mech = store
                    .spell_all_effects_mechanic_mask_for_difficulty_like_cpp(spell_id, 0, None);
                let school = u32::from(
                    store
                        .school_mask_for_difficulty_like_cpp(spell_id, 0, None)
                        .unwrap_or(0),
                );
                let effs: Vec<i32> = store
                    .get(spell_id)
                    .map(|s| {
                        s.effects
                            .iter()
                            .filter(|e| e.effect_aura != 0)
                            .map(|e| e.effect_aura)
                            .collect()
                    })
                    .unwrap_or_default();
                (dispel, mech, school, effs)
            } else {
                (0, 0, 0, Vec::new())
            };
        out.push(UnitConditionAuraSnapshotLikeCpp {
            spell_id,
            is_negative: false,
            dispel_type,
            mechanic_mask,
            school_mask,
            effect_auras,
            canceled_by_damage: false,
        });
    }
    out
}

fn fill_common_unit_condition_fields(
    snap: &mut UnitConditionSnapshotLikeCpp,
    unit: &Unit,
    spell_store: Option<&SpellStore>,
) {
    let udata = unit.data();
    let mov = unit.movement_flags_like_cpp();
    let ctrl = &unit.subsystems().control;
    snap.guid = guid_to_u128_like_cpp(unit.world().object().guid());
    snap.entry = unit.world().object().entry();
    snap.is_player_controlled = unit
        .unit_flags_like_cpp()
        .contains(UnitFlags::PLAYER_CONTROLLED);
    snap.race = udata.race;
    snap.class_id = udata.class_id;
    snap.sex = udata.sex;
    snap.level = udata.level.clamp(0, i32::from(u8::MAX)) as u8;
    snap.health = udata.health;
    snap.max_health = udata.max_health;
    snap.mana_pct = power_pct_like_cpp(unit, PowerType::Mana);
    snap.rage_pct = power_pct_like_cpp(unit, PowerType::Rage);
    snap.energy_pct = power_pct_like_cpp(unit, PowerType::Energy);
    snap.combo_points = unit.get_power(PowerType::ComboPoints);
    snap.charmer_guid = guid_to_u128_like_cpp(ctrl.charmer_guid.unwrap_or_default());
    snap.creator_guid = guid_to_u128_like_cpp(udata.created_by);
    snap.owner_guid = guid_to_u128_like_cpp(if !udata.summoned_by.is_empty() {
        udata.summoned_by
    } else {
        udata.created_by
    });
    snap.target_guid = guid_to_u128_like_cpp(udata.target);
    snap.charmed_guid = guid_to_u128_like_cpp(ctrl.charmed_guid.unwrap_or_default());
    snap.minion_guid = guid_to_u128_like_cpp(udata.summon);
    snap.critter_guid = guid_to_u128_like_cpp(udata.critter);
    snap.in_combat = unit.unit_flags_like_cpp().contains(UnitFlags::IN_COMBAT);
    snap.is_moving = mov.intersects(
        MovementFlag::FORWARD
            | MovementFlag::BACKWARD
            | MovementFlag::STRAFE_LEFT
            | MovementFlag::STRAFE_RIGHT,
    );
    snap.is_casting = unit.current_spell(CurrentSpellSlot::Generic).is_some();
    snap.is_channeling = unit.current_spell(CurrentSpellSlot::Channeled).is_some();
    snap.is_mounted = udata.mount_display_id != 0;
    snap.is_flying = mov.contains(MovementFlag::FLYING);
    snap.is_hovering = mov.contains(MovementFlag::HOVER);
    let pos = unit.world().position();
    snap.position = [pos.x, pos.y, pos.z];
    snap.combat_reach = udata.combat_reach.max(0.0);
    snap.threat_list_size = unit.subsystems().combat.threat_refs.len() as i32;
    snap.totem_slots_occupied = [
        !ctrl.summon_slots[SUMMON_SLOT_TOTEM as usize].is_empty(),
        !ctrl.summon_slots[SUMMON_SLOT_TOTEM_2 as usize].is_empty(),
        !ctrl.summon_slots[SUMMON_SLOT_TOTEM_3 as usize].is_empty(),
        !ctrl.summon_slots[SUMMON_SLOT_TOTEM_4 as usize].is_empty(),
    ];
    snap.auras = collect_unit_condition_auras_like_cpp(unit, spell_store);
}

/// Build a [`UnitConditionSnapshotLikeCpp`] from a canonical [`Player`].
#[must_use]
pub fn build_unit_condition_snapshot_for_player_like_cpp(
    player: &Player,
    spell_store: Option<&SpellStore>,
) -> UnitConditionSnapshotLikeCpp {
    let mut snap = UnitConditionSnapshotLikeCpp {
        is_player: true,
        ..Default::default()
    };
    fill_common_unit_condition_fields(&mut snap, player.unit(), spell_store);
    snap.is_player_controlled = true;
    snap.level = player.level_like_cpp();
    let inv = player.inventory_runtime_like_cpp();
    snap.has_weapon = inv.inventory_items().contains_key(&EQUIPMENT_SLOT_MAINHAND)
        || inv.inventory_items().contains_key(&EQUIPMENT_SLOT_OFFHAND);
    snap.known_spells = player
        .spell_runtime_like_cpp()
        .known_spells_like_cpp()
        .iter()
        .copied()
        .collect();
    snap
}

/// Build a [`UnitConditionSnapshotLikeCpp`] from a canonical [`Creature`].
#[must_use]
pub fn build_unit_condition_snapshot_for_creature_like_cpp(
    creature: &Creature,
    spell_store: Option<&SpellStore>,
) -> UnitConditionSnapshotLikeCpp {
    let mut snap = UnitConditionSnapshotLikeCpp {
        is_creature: true,
        creature_type: creature.lifecycle_metadata().creature_type as i32,
        ..Default::default()
    };
    fill_common_unit_condition_fields(&mut snap, creature.unit(), spell_store);
    let vi = &creature.unit().data().virtual_items;
    snap.has_weapon = vi[0].item_id != 0 || vi[1].item_id != 0;
    snap
}

/// Evaluate C++ `ConditionMgr::IsUnitMeetingCondition` for a [`Player`] against
/// `condition_id` (`UnitCondition.db2` / `hotfixes.unit_condition`).
///
/// Returns `Some(true)` if the condition passes or no row exists in either the
/// presence catalog or store; returns `Some(false)` if the row exists and fails;
/// returns `None` only if `condition_presence` proves the ID exists yet no payload
/// store is hydrated (fail-closed parity).
#[must_use]
pub fn evaluate_unit_condition_id_for_player_like_cpp(
    player: &Player,
    other: Option<&UnitConditionSnapshotLikeCpp>,
    condition_id: u16,
    condition_presence: Option<&ConditionPresenceCatalog>,
    spell_store: Option<&SpellStore>,
) -> Option<bool> {
    if condition_id == 0 {
        return Some(true);
    }
    let id = u32::from(condition_id);
    let global_store = UnitConditionStoreLikeCpp::global_live_store_like_cpp();
    let entry = condition_presence
        .and_then(|c| c.unit_condition(id))
        .or_else(|| global_store.as_deref().and_then(|s| s.get(id)));
    let Some(entry) = entry else {
        if condition_presence.is_some_and(|c| c.contains_unit_condition(id)) {
            return None;
        }
        return Some(true);
    };
    let snap = build_unit_condition_snapshot_for_player_like_cpp(player, spell_store);
    Some(is_unit_meeting_condition_like_cpp(&snap, other, entry))
}

/// Evaluate C++ `ConditionMgr::IsUnitMeetingCondition` for a [`Creature`] against `condition_id`.
#[must_use]
pub fn evaluate_unit_condition_id_for_creature_like_cpp(
    creature: &Creature,
    other: Option<&UnitConditionSnapshotLikeCpp>,
    condition_id: u16,
    condition_presence: Option<&ConditionPresenceCatalog>,
    spell_store: Option<&SpellStore>,
) -> Option<bool> {
    if condition_id == 0 {
        return Some(true);
    }
    let id = u32::from(condition_id);
    let global_store = UnitConditionStoreLikeCpp::global_live_store_like_cpp();
    let entry = condition_presence
        .and_then(|c| c.unit_condition(id))
        .or_else(|| global_store.as_deref().and_then(|s| s.get(id)));
    let Some(entry) = entry else {
        if condition_presence.is_some_and(|c| c.contains_unit_condition(id)) {
            return None;
        }
        return Some(true);
    };
    let snap = build_unit_condition_snapshot_for_creature_like_cpp(creature, spell_store);
    Some(is_unit_meeting_condition_like_cpp(&snap, other, entry))
}
