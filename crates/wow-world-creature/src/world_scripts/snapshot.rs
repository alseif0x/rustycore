// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Lock-free read-only unit snapshot (`WorldScriptUnitSnapLikeCpp`) captured
//! before invoking world-script handlers so scripts NEVER hold `MapManager`.

use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};
use wow_entities::{Creature, PhaseRef, Player, Unit};
use wow_map::Map;
use wow_world_spell::spell_scripts::is_horde_race_like_cpp;

const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;

fn collect_unit_active_auras_like_cpp(unit: &Unit) -> Vec<u32> {
    let auras = &unit.subsystems().auras;
    let mut ids = Vec::new();
    for app in auras.runtime_applications_like_cpp().values() {
        if let Ok(sid) = u32::try_from(app.spell_id)
            && !ids.contains(&sid)
        {
            ids.push(sid);
        }
    }
    for applied in &auras.applied_auras {
        if !ids.contains(&applied.spell_id) {
            ids.push(applied.spell_id);
        }
    }
    ids
}

fn collect_player_item_counts_like_cpp(player: &Player) -> Vec<(u32, u32)> {
    let inv = player.inventory_runtime_like_cpp();
    let mut counts: Vec<(u32, u32)> = Vec::new();
    for rec in inv.inventory_items().values() {
        let stack = inv
            .item_objects()
            .get(&rec.guid)
            .map_or(1, |item| item.count().max(1));
        if let Some((_, total)) = counts.iter_mut().find(|(id, _)| *id == rec.entry_id) {
            *total = total.saturating_add(stack);
        } else {
            counts.push((rec.entry_id, stack));
        }
    }
    counts.sort_unstable_by_key(|&(id, _)| id);
    counts
}

/// Read-only unit snapshot captured before invoking world-script handlers so
/// scripts NEVER hold `MapManager` locks.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldScriptUnitSnapLikeCpp {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub is_player: bool,
    pub is_creature: bool,
    pub is_alive: bool,
    pub level: u8,
    pub class_id: u8,
    pub race_id: u8,
    pub team_is_horde: bool,
    pub faction_id: u32,
    pub health: u64,
    pub max_health: u64,
    pub position: Position,
    pub map_id: u16,
    pub zone_id: u32,
    pub area_id: u32,
    pub phase_id: u32,
    pub in_combat: bool,
    pub vehicle_guid: Option<ObjectGuid>,
    pub owner_guid: Option<ObjectGuid>,
    pub active_aura_spell_ids: Vec<u32>,
    pub active_quest_ids: Vec<u32>,
    pub rewarded_quest_ids: Vec<u32>,
    pub item_counts: Vec<(u32, u32)>,
    pub gender: u8,
    pub primary_specialization_id: u32,
    pub spell_power: i32,
}

impl WorldScriptUnitSnapLikeCpp {
    /// Minimal identity-only snapshot for callers without a live map borrow.
    #[must_use]
    pub fn minimal_like_cpp(guid: ObjectGuid, map_id: u16) -> Self {
        Self {
            guid,
            entry: guid.entry(),
            is_player: guid.is_player(),
            is_creature: guid.is_any_type_creature(),
            is_alive: !guid.is_empty(),
            map_id,
            ..Self::default()
        }
    }

    /// Snapshot a canonical [`Player`] while its map borrow is active.
    #[must_use]
    pub fn from_player_like_cpp(player: &Player, map_id: u16) -> Self {
        let unit = player.unit();
        let data = unit.data();
        let quests = &player.gameplay_state().quests;
        let active_quest_ids = quests
            .statuses_like_cpp()
            .iter()
            .filter(|(_, rec)| {
                matches!(
                    rec.status,
                    QUEST_STATUS_COMPLETE_LIKE_CPP | QUEST_STATUS_INCOMPLETE_LIKE_CPP
                )
            })
            .map(|(&qid, _)| qid)
            .collect();
        let rewarded_quest_ids = quests
            .rewarded_quest_ids_like_cpp()
            .iter()
            .copied()
            .collect();
        let phase_id = unit
            .world()
            .phase_shift()
            .phases_like_cpp()
            .next()
            .map_or(0, PhaseRef::id);
        let stats = player.effective_combat_stats_like_cpp();
        Self {
            guid: unit.world().guid(),
            entry: 0,
            is_player: true,
            is_creature: false,
            is_alive: unit.is_alive(),
            level: data.level.clamp(0, i32::from(u8::MAX)) as u8,
            class_id: data.class_id,
            race_id: data.race,
            team_is_horde: is_horde_race_like_cpp(data.race),
            faction_id: data.faction_template.max(0) as u32,
            health: data.health,
            max_health: data.max_health,
            position: unit.world().position(),
            map_id,
            zone_id: player.gameplay_state().world_local.zone_id_like_cpp(),
            area_id: player.gameplay_state().world_local.area_id_like_cpp(),
            phase_id,
            in_combat: (data.flags & UnitFlags::IN_COMBAT.bits()) != 0,
            vehicle_guid: unit.subsystems().vehicle.vehicle_guid,
            owner_guid: unit.subsystems().control.charmer_or_owner_guid(),
            active_aura_spell_ids: collect_unit_active_auras_like_cpp(unit),
            active_quest_ids,
            rewarded_quest_ids,
            item_counts: collect_player_item_counts_like_cpp(player),
            gender: data.sex,
            primary_specialization_id: player.primary_specialization_id_like_cpp(),
            spell_power: stats.spell_power,
        }
    }

    /// Snapshot a canonical [`Creature`] while its map borrow is active.
    #[must_use]
    pub fn from_creature_like_cpp(creature: &Creature, map_id: u16) -> Self {
        let unit = creature.unit();
        let data = unit.data();
        let phase_id = unit
            .world()
            .phase_shift()
            .phases_like_cpp()
            .next()
            .map_or(0, PhaseRef::id);
        let owner_guid = unit
            .subsystems()
            .control
            .charmer_or_owner_guid()
            .or_else(|| (!data.summoned_by.is_empty()).then_some(data.summoned_by));
        Self {
            guid: unit.world().guid(),
            entry: creature.entry(),
            is_player: false,
            is_creature: true,
            is_alive: unit.is_alive(),
            level: data.level.clamp(0, i32::from(u8::MAX)) as u8,
            class_id: data.class_id,
            race_id: data.race,
            team_is_horde: false,
            faction_id: data.faction_template.max(0) as u32,
            health: data.health,
            max_health: data.max_health,
            position: unit.world().position(),
            map_id,
            zone_id: 0,
            area_id: 0,
            phase_id,
            in_combat: creature.is_in_combat() || (data.flags & UnitFlags::IN_COMBAT.bits()) != 0,
            vehicle_guid: unit.subsystems().vehicle.vehicle_guid,
            owner_guid,
            active_aura_spell_ids: collect_unit_active_auras_like_cpp(unit),
            active_quest_ids: Vec::new(),
            rewarded_quest_ids: Vec::new(),
            item_counts: Vec::new(),
            gender: data.sex,
            primary_specialization_id: 0,
            spell_power: 0,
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

    #[must_use]
    pub fn has_aura(&self, spell_id: u32) -> bool {
        self.active_aura_spell_ids.contains(&spell_id)
    }

    #[must_use]
    pub fn has_active_quest(&self, quest_id: u32) -> bool {
        self.active_quest_ids.contains(&quest_id)
    }

    #[must_use]
    pub fn has_rewarded_quest(&self, quest_id: u32) -> bool {
        self.rewarded_quest_ids.contains(&quest_id)
    }

    #[must_use]
    pub fn item_count(&self, item_id: u32) -> u32 {
        self.item_counts
            .iter()
            .find(|&&(id, _)| id == item_id)
            .map_or(0, |&(_, count)| count)
    }

    #[must_use]
    pub fn has_item(&self, item_id: u32, min_count: u32) -> bool {
        self.item_count(item_id) >= min_count
    }

    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn health_pct(&self) -> f32 {
        if self.max_health == 0 {
            0.0
        } else {
            (self.health as f64 * 100.0 / self.max_health as f64) as f32
        }
    }

    /// Lightweight faction/team hostility check used by world scripts outside
    /// DB2 `FactionTemplateStore`.
    #[must_use]
    pub fn is_hostile_to(&self, other: &Self) -> bool {
        if self.guid == other.guid {
            return false;
        }
        if self.faction_id != 0 && other.faction_id != 0 {
            return crate::creature_area_aura_tick::units_are_hostile_like_cpp(
                self.faction_id,
                other.faction_id,
                None,
            );
        }
        if self.is_player && other.is_player {
            return self.team_is_horde != other.team_is_horde;
        }
        self.is_player != other.is_player
    }

    /// Complementary friendliness check (`self == other || !is_hostile_to`).
    #[must_use]
    pub fn is_friendly_to(&self, other: &Self) -> bool {
        self.guid == other.guid || !self.is_hostile_to(other)
    }
}
