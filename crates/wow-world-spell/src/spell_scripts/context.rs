// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Read-only unit snapshots, stack-owned per-cast scratch state, process-wide
//! lock-ordered aura script runtime state, and mutable hook contexts for
//! `SpellScript` and `AuraScript` dispatch.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_constants::{PowerType, SpellCastResult, UnitFlags};
use wow_core::ObjectGuid;
use wow_entities::{Creature, Player};
use wow_map::Map;
use wow_world_core::session::SessionCore;

use super::delayed_events::DelayedScriptEventLikeCpp;
use super::hooks::{ScriptActionLikeCpp, ScriptArgsLikeCpp};

const fn power_type_from_u8_like_cpp(raw: u8) -> PowerType {
    match raw {
        0 => PowerType::Mana,
        1 => PowerType::Rage,
        2 => PowerType::Focus,
        3 => PowerType::Energy,
        4 => PowerType::ComboPoints,
        5 => PowerType::Runes,
        6 => PowerType::RunicPower,
        _ => PowerType::Mana,
    }
}

/// WotLK 3.4.3 Horde playable races (`Orc`, `Undead`, `Tauren`, `Troll`, `Goblin`, `BloodElf`).
#[must_use]
pub const fn is_horde_race_like_cpp(race_id: u8) -> bool {
    matches!(race_id, 2 | 5 | 6 | 8 | 9 | 10)
}

/// Read-only snapshot of a canonical `Player` or `Creature` captured before
/// invoking `SpellScript` / `AuraScript` hooks so hooks NEVER hold map locks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UnitScriptSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub is_player: bool,
    pub is_creature: bool,
    pub is_alive: bool,
    pub health: u64,
    pub max_health: u64,
    pub power_type: u8,
    pub power: i32,
    pub max_power: i32,
    pub level: u8,
    pub class_id: u8,
    pub race_id: u8,
    pub combo_points: u8,
    pub shapeshift_form: u8,
    pub zone_id: u32,
    pub area_id: u32,
    pub map_id: u16,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub o: f32,
    pub pet_guid: Option<ObjectGuid>,
    pub vehicle_guid: Option<ObjectGuid>,
    pub active_aura_spell_ids: Vec<u32>,
    pub active_aura_stacks: Vec<(u32, u8)>,
    pub known_spell_ids: Vec<u32>,
    pub attack_power: i32,
    pub spell_power: i32,
    pub is_in_combat: bool,
    pub team_is_horde: bool,
}

impl UnitScriptSnapshotLikeCpp {
    /// Minimal identity-only snapshot when a unit is not resident on a live map
    /// (e.g. lightweight unit tests or out-of-map targets).
    #[must_use]
    pub fn minimal_like_cpp(guid: ObjectGuid, map_id: u16) -> Self {
        Self {
            guid,
            is_player: guid.is_player(),
            is_creature: guid.is_any_type_creature(),
            is_alive: !guid.is_empty(),
            map_id,
            ..Self::default()
        }
    }

    /// Snapshot a canonical [`Player`] while its borrow is active.
    #[must_use]
    pub fn from_player_like_cpp(player: &Player, map_id: u16) -> Self {
        let unit = player.unit();
        let data = unit.data();
        let pos = unit.world().position();
        let pt = power_type_from_u8_like_cpp(data.display_power);
        let combo_points = if unit.get_power_index(PowerType::ComboPoints).is_some() {
            unit.get_power(PowerType::ComboPoints)
                .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        let auras = &unit.subsystems().auras;
        let mut active_aura_spell_ids = Vec::new();
        let mut active_aura_stacks = Vec::new();
        for app in auras.runtime_applications_like_cpp().values() {
            if let Ok(sid) = u32::try_from(app.spell_id) {
                active_aura_spell_ids.push(sid);
                active_aura_stacks.push((sid, app.stack_count.max(1)));
            }
        }
        for applied in &auras.applied_auras {
            if !active_aura_spell_ids.contains(&applied.spell_id) {
                active_aura_spell_ids.push(applied.spell_id);
                active_aura_stacks.push((applied.spell_id, 1));
            }
        }
        let known_spell_ids = player
            .gameplay_state()
            .spells
            .known_spells_like_cpp()
            .iter()
            .filter_map(|&id| u32::try_from(id).ok())
            .collect();
        let stats = player.effective_combat_stats_like_cpp();
        let pet_raw = unit.subsystems().control.pet_guid();
        let pet_guid = if !pet_raw.is_empty() {
            Some(pet_raw)
        } else {
            player.gameplay_state().pet_guid
        };
        Self {
            guid: unit.world().guid(),
            entry: 0,
            is_player: true,
            is_creature: false,
            is_alive: unit.is_alive(),
            health: data.health,
            max_health: data.max_health,
            power_type: data.display_power,
            power: unit.get_power(pt),
            max_power: unit.get_max_power(pt),
            level: data.level.clamp(0, i32::from(u8::MAX)) as u8,
            class_id: data.class_id,
            race_id: data.race,
            combo_points,
            shapeshift_form: data.shapeshift_form,
            zone_id: player.gameplay_state().world_local.zone_id_like_cpp(),
            area_id: player.gameplay_state().world_local.area_id_like_cpp(),
            map_id,
            x: pos.x,
            y: pos.y,
            z: pos.z,
            o: pos.orientation,
            pet_guid,
            vehicle_guid: unit.subsystems().vehicle.vehicle_guid,
            active_aura_spell_ids,
            active_aura_stacks,
            known_spell_ids,
            attack_power: stats.attack_power,
            spell_power: stats.spell_power,
            is_in_combat: (data.flags & UnitFlags::IN_COMBAT.bits()) != 0,
            team_is_horde: is_horde_race_like_cpp(data.race),
        }
    }

    /// Snapshot a canonical [`Creature`] while its borrow is active.
    #[must_use]
    pub fn from_creature_like_cpp(creature: &Creature, map_id: u16) -> Self {
        let unit = creature.unit();
        let data = unit.data();
        let pos = unit.world().position();
        let pt = power_type_from_u8_like_cpp(data.display_power);
        let auras = &unit.subsystems().auras;
        let mut active_aura_spell_ids = Vec::new();
        let mut active_aura_stacks = Vec::new();
        for app in auras.runtime_applications_like_cpp().values() {
            if let Ok(sid) = u32::try_from(app.spell_id) {
                active_aura_spell_ids.push(sid);
                active_aura_stacks.push((sid, app.stack_count.max(1)));
            }
        }
        for applied in &auras.applied_auras {
            if !active_aura_spell_ids.contains(&applied.spell_id) {
                active_aura_spell_ids.push(applied.spell_id);
                active_aura_stacks.push((applied.spell_id, 1));
            }
        }
        let pet_raw = unit.subsystems().control.pet_guid();
        Self {
            guid: unit.world().guid(),
            entry: creature.entry(),
            is_player: false,
            is_creature: true,
            is_alive: unit.is_alive(),
            health: data.health,
            max_health: data.max_health,
            power_type: data.display_power,
            power: unit.get_power(pt),
            max_power: unit.get_max_power(pt),
            level: data.level.clamp(0, i32::from(u8::MAX)) as u8,
            class_id: data.class_id,
            race_id: data.race,
            combo_points: 0,
            shapeshift_form: data.shapeshift_form,
            zone_id: 0,
            area_id: 0,
            map_id,
            x: pos.x,
            y: pos.y,
            z: pos.z,
            o: pos.orientation,
            pet_guid: (!pet_raw.is_empty()).then_some(pet_raw),
            vehicle_guid: unit.subsystems().vehicle.vehicle_guid,
            active_aura_spell_ids,
            active_aura_stacks,
            known_spell_ids: Vec::new(),
            attack_power: 0,
            spell_power: 0,
            is_in_combat: creature.is_in_combat()
                || (data.flags & UnitFlags::IN_COMBAT.bits()) != 0,
            team_is_horde: false,
        }
    }

    /// Snapshot any typed `Player`, `Creature`, or `Pet` currently on `map`.
    #[must_use]
    pub fn from_unit_on_map_like_cpp(map: &Map, guid: ObjectGuid, map_id: u16) -> Option<Self> {
        if guid.is_empty() {
            return None;
        }
        if guid.is_player() {
            map.get_typed_player(guid)
                .map(|p| Self::from_player_like_cpp(p, map_id))
        } else if guid.is_creature_or_vehicle() {
            map.get_typed_creature(guid)
                .map(|c| Self::from_creature_like_cpp(c, map_id))
        } else if guid.is_pet() {
            map.get_typed_pet(guid)
                .map(|p| Self::from_creature_like_cpp(p.creature(), map_id))
        } else {
            None
        }
    }

    /// Snapshot a unit via [`SessionCore`] with a brief, non-nested read lock,
    /// falling back to a minimal snapshot when no canonical map residence exists.
    #[must_use]
    pub fn from_session_core_like_cpp(core: &SessionCore, guid: ObjectGuid) -> Self {
        if guid.is_empty() {
            return Self::default();
        }
        let map_id = core.player_map_id_like_cpp();
        if Some(guid) == core.player_guid() {
            return core
                .with_owned_player_like_cpp(|player| Self::from_player_like_cpp(player, map_id))
                .unwrap_or_else(|| Self::minimal_like_cpp(guid, map_id));
        }
        let from_map = core
            .current_canonical_player_map_key_like_cpp()
            .and_then(|key| {
                let mgr = core.canonical_map_manager.as_ref()?.lock().ok()?;
                let managed = mgr.find_map(key.map_id, key.instance_id)?;
                Self::from_unit_on_map_like_cpp(managed.map(), guid, map_id)
            });
        from_map.unwrap_or_else(|| Self::minimal_like_cpp(guid, map_id))
    }

    #[must_use]
    pub fn has_aura(&self, spell_id: u32) -> bool {
        self.active_aura_spell_ids.contains(&spell_id)
    }

    #[must_use]
    pub fn aura_stacks(&self, spell_id: u32) -> u8 {
        self.active_aura_stacks
            .iter()
            .find(|(id, _)| *id == spell_id)
            .map_or(0, |(_, stacks)| *stacks)
    }

    #[must_use]
    pub fn has_known_spell(&self, spell_id: u32) -> bool {
        self.known_spell_ids.contains(&spell_id)
    }

    #[must_use]
    pub fn health_pct(&self) -> f32 {
        if self.max_health == 0 {
            0.0
        } else {
            (self.health as f32) * 100.0 / (self.max_health as f32)
        }
    }

    #[must_use]
    pub fn power_pct(&self) -> f32 {
        if self.max_power <= 0 {
            0.0
        } else {
            (self.power.max(0) as f32) * 100.0 / (self.max_power as f32)
        }
    }

    #[must_use]
    pub fn distance_2d(&self, x: f32, y: f32) -> f32 {
        let dx = self.x - x;
        let dy = self.y - y;
        (dx * dx + dy * dy).sqrt()
    }

    #[must_use]
    pub fn distance_3d(&self, x: f32, y: f32, z: f32) -> f32 {
        let dx = self.x - x;
        let dy = self.y - y;
        let dz = self.z - z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}

/// Stack-owned per-cast mutable scratch for stateful `SpellScript`s (zero heap
/// allocation, dropped automatically when the cast finishes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpellCastScriptStateLikeCpp {
    pub i32_slots: [i32; 4],
    pub u64_slots: [u64; 2],
    pub f32_slots: [f32; 2],
    pub guid_slot: Option<ObjectGuid>,
    pub flag_bits: u32,
}

/// Per-aura-instance mutable scratch for stateful `AuraScript`s (`alter_time`,
/// `death_strike_enabler`, `eclipse_dummy`, `ring_of_frost`, `turkey_marker`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AuraScriptRuntimeStateLikeCpp {
    pub i32_slots: [i32; 6],
    pub f32_slots: [f32; 4],
    pub guid_slots: [Option<ObjectGuid>; 2],
    pub ring_i32: Vec<i32>,
    pub flag_bits: u32,
}

/// Canonical key for process-wide aura script runtime scratch:
/// `(unit_guid, spell_id, caster_guid)`.
pub type AuraStateKeyLikeCpp = (ObjectGuid, u32, ObjectGuid);

/// Lock-ordered runtime scratch table for stateful `AuraScript`s.
///
/// The internal `Mutex` is ONLY held during O(1) entry access or removal and is
/// NEVER held across `MapManager` locks, `.await`, I/O, or packet delivery.
#[derive(Debug, Default)]
pub struct AuraScriptStateTableLikeCpp {
    entries: Mutex<HashMap<AuraStateKeyLikeCpp, AuraScriptRuntimeStateLikeCpp>>,
}

impl AuraScriptStateTableLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Borrow or initialize the runtime state for `(unit_guid, spell_id, caster_guid)`.
    pub fn with_state_mut<R>(
        &self,
        unit_guid: ObjectGuid,
        spell_id: u32,
        caster_guid: ObjectGuid,
        f: impl FnOnce(&mut AuraScriptRuntimeStateLikeCpp) -> R,
    ) -> R {
        if let Ok(mut guard) = self.entries.lock() {
            let entry = guard.entry((unit_guid, spell_id, caster_guid)).or_default();
            f(entry)
        } else {
            let mut fallback = AuraScriptRuntimeStateLikeCpp::default();
            f(&mut fallback)
        }
    }

    #[must_use]
    pub fn get_cloned(
        &self,
        unit_guid: ObjectGuid,
        spell_id: u32,
        caster_guid: ObjectGuid,
    ) -> Option<AuraScriptRuntimeStateLikeCpp> {
        self.entries
            .lock()
            .ok()?
            .get(&(unit_guid, spell_id, caster_guid))
            .cloned()
    }

    /// Remove the state for one aura instance (`AfterEffectRemove`).
    /// When `caster_guid` is empty, removes all matching `(unit_guid, spell_id, *)`.
    pub fn cleanup_aura(
        &self,
        unit_guid: ObjectGuid,
        spell_id: u32,
        caster_guid: ObjectGuid,
    ) -> bool {
        let Ok(mut guard) = self.entries.lock() else {
            return false;
        };
        if !caster_guid.is_empty() {
            return guard.remove(&(unit_guid, spell_id, caster_guid)).is_some();
        }
        let before = guard.len();
        guard.retain(|&(u, s, _), _| !(u == unit_guid && s == spell_id));
        guard.len() < before
    }

    /// Remove every aura runtime state owned by `unit_guid` (logout / despawn).
    pub fn cleanup_unit(&self, unit_guid: ObjectGuid) -> usize {
        let Ok(mut guard) = self.entries.lock() else {
            return 0;
        };
        let before = guard.len();
        guard.retain(|&(u, _, _), _| u != unit_guid);
        before.saturating_sub(guard.len())
    }
}

static GLOBAL_AURA_SCRIPT_STATES: LazyLock<AuraScriptStateTableLikeCpp> =
    LazyLock::new(AuraScriptStateTableLikeCpp::new);

#[must_use]
pub fn global_aura_script_state_table_like_cpp() -> &'static AuraScriptStateTableLikeCpp {
    &GLOBAL_AURA_SCRIPT_STATES
}

pub fn with_aura_script_state_mut_like_cpp<R>(
    unit_guid: ObjectGuid,
    spell_id: u32,
    caster_guid: ObjectGuid,
    f: impl FnOnce(&mut AuraScriptRuntimeStateLikeCpp) -> R,
) -> R {
    GLOBAL_AURA_SCRIPT_STATES.with_state_mut(unit_guid, spell_id, caster_guid, f)
}

#[must_use]
pub fn get_aura_script_state_like_cpp(
    unit_guid: ObjectGuid,
    spell_id: u32,
    caster_guid: ObjectGuid,
) -> Option<AuraScriptRuntimeStateLikeCpp> {
    GLOBAL_AURA_SCRIPT_STATES.get_cloned(unit_guid, spell_id, caster_guid)
}

/// Remove runtime scratch for one removed aura (`AfterEffectRemove`).
pub fn cleanup_aura_state_like_cpp(
    unit_guid: ObjectGuid,
    spell_id: u32,
    caster_guid: ObjectGuid,
) -> bool {
    GLOBAL_AURA_SCRIPT_STATES.cleanup_aura(unit_guid, spell_id, caster_guid)
}

/// Remove all aura script runtime scratch for a unit on logout or despawn.
pub fn cleanup_all_aura_states_for_unit_like_cpp(unit_guid: ObjectGuid) -> usize {
    GLOBAL_AURA_SCRIPT_STATES.cleanup_unit(unit_guid)
}

/// Mutable execution context passed to every `SpellScript` hook.
pub struct SpellScriptCtxLikeCpp<'a> {
    pub spell_id: u32,
    pub effect_index: u8,
    pub args: ScriptArgsLikeCpp,
    pub caster: UnitScriptSnapshotLikeCpp,
    pub target: Option<UnitScriptSnapshotLikeCpp>,
    pub original_caster_guid: Option<ObjectGuid>,
    pub cast_item_entry: Option<u32>,
    pub cast_item_guid: Option<ObjectGuid>,
    pub expl_dest: Option<(f32, f32, f32)>,
    pub hit_dest: Option<(f32, f32, f32)>,
    pub target_list: Vec<ObjectGuid>,
    pub hit_damage: i32,
    pub hit_heal: i32,
    pub effect_value: i32,
    pub crit_chance_mod: f32,
    pub custom_cast_result: Option<u8>,
    pub custom_cast_error: Option<u32>,
    pub prevent_default_effect: bool,
    pub prevent_hit_aura: bool,
    pub state: &'a mut SpellCastScriptStateLikeCpp,
    pub actions: Vec<ScriptActionLikeCpp>,
}

impl<'a> SpellScriptCtxLikeCpp<'a> {
    #[must_use]
    pub fn new(
        spell_id: u32,
        caster: UnitScriptSnapshotLikeCpp,
        target: Option<UnitScriptSnapshotLikeCpp>,
        state: &'a mut SpellCastScriptStateLikeCpp,
    ) -> Self {
        Self {
            spell_id,
            effect_index: 0,
            args: ScriptArgsLikeCpp::None,
            caster,
            target,
            original_caster_guid: None,
            cast_item_entry: None,
            cast_item_guid: None,
            expl_dest: None,
            hit_dest: None,
            target_list: Vec::new(),
            hit_damage: 0,
            hit_heal: 0,
            effect_value: 0,
            crit_chance_mod: 0.0,
            custom_cast_result: None,
            custom_cast_error: None,
            prevent_default_effect: false,
            prevent_hit_aura: false,
            state,
            actions: Vec::new(),
        }
    }

    pub fn prevent_hit_default_effect(&mut self) {
        self.prevent_default_effect = true;
    }

    pub fn prevent_hit_aura(&mut self) {
        self.prevent_hit_aura = true;
    }

    pub fn reject_cast(&mut self, result: u8) {
        self.custom_cast_result = Some(result);
    }

    pub fn set_custom_cast_result_message(&mut self, error: u32) {
        self.custom_cast_result = Some(SpellCastResult::CustomError as u8);
        self.custom_cast_error = Some(error);
    }

    pub fn push_action(&mut self, action: ScriptActionLikeCpp) {
        self.actions.push(action);
    }

    pub fn cast_triggered(&mut self, caster: ObjectGuid, target: ObjectGuid, spell_id: u32) {
        self.actions.push(ScriptActionLikeCpp::CastSpell {
            caster,
            target,
            spell_id,
            dest: None,
            triggered_flags: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [None; 3],
            original_caster: self.original_caster_guid,
            triggering_aura_spell_id: None,
            cast_item_guid: self.cast_item_guid,
        });
    }

    pub fn schedule_delayed(
        &mut self,
        owner_guid: ObjectGuid,
        delay_ms: u32,
        event: DelayedScriptEventLikeCpp,
    ) {
        self.actions
            .push(ScriptActionLikeCpp::ScheduleDelayedEvent {
                owner_guid,
                delay_ms,
                event,
            });
    }
}

/// Mutable execution context passed to every `AuraScript` hook.
#[derive(Debug, Clone)]
pub struct AuraScriptCtxLikeCpp {
    pub spell_id: u32,
    pub effect_index: u8,
    pub args: ScriptArgsLikeCpp,
    pub caster_guid: ObjectGuid,
    pub owner: UnitScriptSnapshotLikeCpp,
    pub target: Option<UnitScriptSnapshotLikeCpp>,
    pub amount: i32,
    pub can_be_recalculated: bool,
    pub amplitude_ms: u32,
    pub is_periodic: bool,
    pub crit_chance_mod: f32,
    pub damage_bonus: i32,
    pub absorb_damage: u32,
    pub absorbed_amount: u32,
    pub split_damage: u32,
    pub allow_proc: bool,
    pub prevent_default_action: bool,
    pub proc_spell_id: u32,
    pub proc_damage: u32,
    pub proc_heal: u32,
    pub proc_hit_mask: u32,
    pub proc_type_mask: u32,
    pub remove_mode: u8,
    pub charges: u8,
    pub stack_amount: u8,
    pub duration_ms: i32,
    pub max_duration_ms: i32,
    pub dispel_charges: u8,
    pub dispeller_guid: Option<ObjectGuid>,
    pub entering_combat: bool,
    pub actions: Vec<ScriptActionLikeCpp>,
}

impl AuraScriptCtxLikeCpp {
    #[must_use]
    pub fn new(
        spell_id: u32,
        effect_index: u8,
        caster_guid: ObjectGuid,
        owner: UnitScriptSnapshotLikeCpp,
    ) -> Self {
        Self {
            spell_id,
            effect_index,
            args: ScriptArgsLikeCpp::None,
            caster_guid,
            owner,
            target: None,
            amount: 0,
            can_be_recalculated: true,
            amplitude_ms: 0,
            is_periodic: false,
            crit_chance_mod: 0.0,
            damage_bonus: 0,
            absorb_damage: 0,
            absorbed_amount: 0,
            split_damage: 0,
            allow_proc: true,
            prevent_default_action: false,
            proc_spell_id: 0,
            proc_damage: 0,
            proc_heal: 0,
            proc_hit_mask: 0,
            proc_type_mask: 0,
            remove_mode: 0,
            charges: 0,
            stack_amount: 1,
            duration_ms: 0,
            max_duration_ms: 0,
            dispel_charges: 0,
            dispeller_guid: None,
            entering_combat: false,
            actions: Vec::new(),
        }
    }

    pub fn prevent_default_action(&mut self) {
        self.prevent_default_action = true;
    }

    pub fn push_action(&mut self, action: ScriptActionLikeCpp) {
        self.actions.push(action);
    }

    pub fn with_runtime_state_mut<R>(
        &self,
        f: impl FnOnce(&mut AuraScriptRuntimeStateLikeCpp) -> R,
    ) -> R {
        with_aura_script_state_mut_like_cpp(self.owner.guid, self.spell_id, self.caster_guid, f)
    }
}
