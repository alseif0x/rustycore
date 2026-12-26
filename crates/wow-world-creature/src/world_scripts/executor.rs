// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Lock-free canonical `Map` action flusher for [`WorldScriptActionLikeCpp`].
//!
//! Lock discipline:
//! - [`flush_world_script_actions_on_map_like_cpp`] operates strictly on an
//!   already-borrowed `&mut wow_map::Map` and NEVER acquires any secondary
//!   `Mutex` or `RwLock` (neither state tables nor delayed spell queues).
//! - [`flush_world_script_actions_on_manager_like_cpp`] locks `MapManager` for
//!   the canonical map pass, drops the lock completely, and ONLY then applies
//!   post-map state-table and delayed-cast actions.

use std::sync::atomic::{AtomicI64, Ordering};

use wow_constants::movement::MovementFlag;
use wow_constants::phasing::PhaseFlags;
use wow_constants::reputation::{REPUTATION_BOTTOM_LIKE_CPP, REPUTATION_CAP_LIKE_CPP};
use wow_constants::unit::{UnitFlags, UnitStandStateType};
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    Creature, CreatureAiState, GameObject, GoState, ItemObjectUpdateLikeCpp, LootState,
    MapObjectRecord, Player, ReactState, TRIGGERED_FULL_MASK_LIKE_CPP, Unit,
};
use wow_map::Map;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_spell::spell_scripts::{
    DelayedScriptEventLikeCpp, schedule_delayed_script_event_like_cpp,
};

use super::actions::WorldScriptActionLikeCpp;
use super::helpers::with_world_script_state_mut_like_cpp;

const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
const QUEST_STATUS_FAILED_LIKE_CPP: u8 = 5;
const QUEST_STATE_COMPLETE_LIKE_CPP: u32 = 0x0001;
const QUEST_STATE_FAIL_LIKE_CPP: u32 = 0x0002;

static WORLD_SCRIPT_CREATURE_COUNTER: AtomicI64 = AtomicI64::new(0x5000_0000);
static WORLD_SCRIPT_GO_COUNTER: AtomicI64 = AtomicI64::new(0x5800_0000);

/// Summary returned by flushing [`WorldScriptActionLikeCpp`] actions.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct WorldScriptActionFlushSummaryLikeCpp {
    pub actions_executed: usize,
    pub actions_deferred: usize,
    pub spawned_creatures: Vec<ObjectGuid>,
    pub spawned_gameobjects: Vec<ObjectGuid>,
    pub deferred_actions: Vec<WorldScriptActionLikeCpp>,
}

fn unit_mut_on_map(map: &mut Map, guid: ObjectGuid) -> Option<&mut Unit> {
    if guid.is_player() {
        map.get_typed_player_mut(guid).map(Player::unit_mut)
    } else if guid.is_creature_or_vehicle() {
        map.get_typed_creature_mut(guid).map(Creature::unit_mut)
    } else if guid.is_pet() {
        map.get_typed_pet_mut(guid)
            .map(|p| p.creature_mut().unit_mut())
    } else {
        None
    }
}

const fn stand_state_from_u8(raw: u8) -> UnitStandStateType {
    match raw {
        1 => UnitStandStateType::Sit,
        2 => UnitStandStateType::SitChair,
        3 => UnitStandStateType::Sleep,
        4 => UnitStandStateType::SitLowChair,
        5 => UnitStandStateType::SitMediumChair,
        6 => UnitStandStateType::SitHighChair,
        7 => UnitStandStateType::Dead,
        8 => UnitStandStateType::Kneel,
        9 => UnitStandStateType::Submerged,
        _ => UnitStandStateType::Stand,
    }
}

const fn go_state_from_i8(raw: i8) -> Option<GoState> {
    match raw {
        0 => Some(GoState::Active),
        1 => Some(GoState::Ready),
        2 => Some(GoState::Destroyed),
        24 => Some(GoState::TransportActive),
        25 => Some(GoState::TransportStopped),
        _ => None,
    }
}

const fn react_state_from_u8(raw: u8) -> ReactState {
    match raw {
        0 => ReactState::Passive,
        1 => ReactState::Defensive,
        _ => ReactState::Aggressive,
    }
}

#[allow(clippy::cast_precision_loss)]
fn hp_pct_of_max(max_hp: u64, pct: f32) -> u64 {
    let clamped = f64::from(pct.clamp(0.0, 100.0));
    (((max_hp as f64) * clamped / 100.0).round() as u64).min(max_hp)
}

const fn is_post_map_action(action: &WorldScriptActionLikeCpp) -> bool {
    matches!(
        action,
        WorldScriptActionLikeCpp::ScheduleEvent { .. }
            | WorldScriptActionLikeCpp::CancelEvent { .. }
            | WorldScriptActionLikeCpp::CastSpell { .. }
    )
}

fn remove_entity_from_map(map: &mut Map, guid: ObjectGuid) -> bool {
    if guid.is_empty() {
        return false;
    }
    map.remove_from_map_like_cpp(guid, true).is_ok() || map.remove_map_object(guid).is_some()
}

fn remove_player_item_count(player: &mut Player, item_id: u32, count: u32) -> u32 {
    if item_id == 0 || count == 0 {
        return 0;
    }
    let mut slots: Vec<(u8, ObjectGuid)> = player
        .inventory_runtime_like_cpp()
        .inventory_items()
        .iter()
        .filter(|(_, rec)| rec.entry_id == item_id)
        .map(|(&slot, rec)| (slot, rec.guid))
        .collect();
    slots.sort_unstable_by_key(|&(slot, _)| slot);
    let mut remaining = count;
    let mut removed = 0u32;
    for (slot, item_guid) in slots {
        if remaining == 0 {
            break;
        }
        let stack = player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&item_guid)
            .map_or(1, |item| item.count().max(1));
        if stack <= remaining {
            player
                .inventory_runtime_mut_like_cpp()
                .remove_item_from_slot_like_cpp(slot);
            player
                .inventory_runtime_mut_like_cpp()
                .remove_item_object_like_cpp(item_guid);
            remaining -= stack;
            removed = removed.saturating_add(stack);
        } else {
            player
                .inventory_runtime_mut_like_cpp()
                .apply_item_object_updates_like_cpp(
                    item_guid,
                    &[ItemObjectUpdateLikeCpp::SetCount(stack - remaining)],
                );
            removed = removed.saturating_add(remaining);
            remaining = 0;
        }
    }
    removed
}

fn apply_unit_state_action(map: &mut Map, action: &WorldScriptActionLikeCpp) -> Option<bool> {
    match action {
        WorldScriptActionLikeCpp::RemoveAura {
            target,
            spell_id,
            caster_filter,
        } => {
            let Some(unit) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            let _ = unit
                .subsystems_mut()
                .auras
                .remove_auras_due_to_spell_like_cpp(
                    *spell_id,
                    caster_filter.unwrap_or(ObjectGuid::EMPTY),
                    0,
                );
            Some(true)
        }
        WorldScriptActionLikeCpp::SetFaction { target, faction_id } => {
            if let Some(c) = map.get_typed_creature_mut(*target) {
                c.set_faction(*faction_id);
                return Some(true);
            }
            if let Some(u) = unit_mut_on_map(map, *target) {
                u.set_faction(*faction_id);
                return Some(true);
            }
            Some(false)
        }
        WorldScriptActionLikeCpp::SetUnitFlags { target, flags } => {
            let Some(unit) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            let next = unit.unit_flags_like_cpp() | UnitFlags::from_bits_truncate(*flags);
            unit.set_unit_flags_like_cpp(next);
            Some(true)
        }
        WorldScriptActionLikeCpp::RemoveUnitFlags { target, flags } => {
            let Some(unit) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            unit.remove_unit_flags_like_cpp(UnitFlags::from_bits_truncate(*flags));
            Some(true)
        }
        WorldScriptActionLikeCpp::SetNpcFlags { target, flags } => {
            if let Some(c) = map.get_typed_creature_mut(*target) {
                c.set_npc_flags_runtime_like_cpp(*flags);
                return Some(true);
            }
            if let Some(u) = unit_mut_on_map(map, *target) {
                u.set_npc_flags_like_cpp(*flags);
                return Some(true);
            }
            Some(false)
        }
        WorldScriptActionLikeCpp::SetReactState {
            target,
            react_state,
        } => {
            let Some(c) = map.get_typed_creature_mut(*target) else {
                return Some(false);
            };
            c.set_react_state(react_state_from_u8(*react_state));
            Some(true)
        }
        WorldScriptActionLikeCpp::SetWalk { target, walk } => {
            let Some(unit) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            let mut mov = unit.movement_flags_like_cpp();
            mov.set(MovementFlag::WALKING, *walk);
            unit.set_movement_flags_like_cpp(mov);
            Some(true)
        }
        WorldScriptActionLikeCpp::MovePoint {
            target,
            destination,
            ..
        } => {
            let relocated = map
                .relocate_map_object_like_cpp(*target, *destination)
                .is_ok();
            if relocated && let Some(unit) = unit_mut_on_map(map, *target) {
                unit.world_mut().relocate(*destination);
            }
            Some(relocated)
        }
        _ => None,
    }
}

fn apply_unit_combat_action(map: &mut Map, action: &WorldScriptActionLikeCpp) -> Option<bool> {
    match action {
        WorldScriptActionLikeCpp::StartAttack { attacker, victim } => {
            let Some(c) = map.get_typed_creature_mut(*attacker) else {
                return Some(false);
            };
            let combat = &mut c.unit_mut().subsystems_mut().combat;
            let _ = combat.set_in_combat_with(*victim, false, false);
            combat.add_threat(*victim, 1.0);
            Some(true)
        }
        WorldScriptActionLikeCpp::CombatStop { target } => {
            let Some(c) = map.get_typed_creature_mut(*target) else {
                return Some(false);
            };
            c.combat_stop();
            Some(true)
        }
        WorldScriptActionLikeCpp::EnterEvadeMode { target } => {
            let Some(home) = map.get_typed_creature(*target).map(Creature::home_position) else {
                return Some(false);
            };
            if let Some(c) = map.get_typed_creature_mut(*target) {
                c.combat_stop();
                let max_hp = c.unit().data().max_health;
                if max_hp > 0 {
                    c.unit_mut().set_health(max_hp);
                }
                c.set_ai_state(CreatureAiState::Idle);
            }
            if home != Position::ZERO
                && map.relocate_map_object_like_cpp(*target, home).is_ok()
                && let Some(c) = map.get_typed_creature_mut(*target)
            {
                c.unit_mut().world_mut().relocate(home);
            }
            Some(true)
        }
        WorldScriptActionLikeCpp::SetHpPct { target, pct } => {
            let Some(unit) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            let max_hp = unit.data().max_health;
            unit.set_health(hp_pct_of_max(max_hp, *pct));
            Some(true)
        }
        WorldScriptActionLikeCpp::KillUnit { target } => {
            if let Some(c) = map.get_typed_creature_mut(*target) {
                c.unit_mut().set_health(0);
                c.combat_stop();
                return Some(true);
            }
            if let Some(u) = unit_mut_on_map(map, *target) {
                u.set_health(0);
                return Some(true);
            }
            Some(false)
        }
        _ => None,
    }
}

fn apply_unit_visual_action(map: &mut Map, action: &WorldScriptActionLikeCpp) -> Option<bool> {
    match action {
        WorldScriptActionLikeCpp::Emote { target, emote_id } => {
            let Some(u) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            u.set_emote_state_like_cpp(*emote_id);
            Some(true)
        }
        WorldScriptActionLikeCpp::SetStandState {
            target,
            stand_state,
        } => {
            let Some(u) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            u.set_stand_state_like_cpp(stand_state_from_u8(*stand_state));
            Some(true)
        }
        WorldScriptActionLikeCpp::Mount { target, display_id } => {
            let Some(u) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            u.set_mount_display_id(*display_id);
            Some(true)
        }
        WorldScriptActionLikeCpp::Dismount { target } => {
            let Some(u) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            u.set_mount_display_id(0);
            Some(true)
        }
        WorldScriptActionLikeCpp::SetDisplayId { target, display_id } => {
            if let Some(c) = map.get_typed_creature_mut(*target) {
                c.set_display_id(*display_id, false, None);
                return Some(true);
            }
            if let Some(u) = unit_mut_on_map(map, *target) {
                u.set_display_id(*display_id, false);
                return Some(true);
            }
            Some(false)
        }
        WorldScriptActionLikeCpp::SetPhaseShift {
            target,
            phase_id,
            apply,
        } => {
            let Some(u) = unit_mut_on_map(map, *target) else {
                return Some(false);
            };
            let shift = u.world_mut().phase_shift_mut();
            if *apply {
                let _ = shift.add_phase_like_cpp(*phase_id, PhaseFlags::NONE, 1);
            } else {
                let _ = shift.remove_phase_like_cpp(*phase_id);
            }
            Some(true)
        }
        _ => None,
    }
}

fn spawn_script_creature(
    map: &mut Map,
    summoner: ObjectGuid,
    entry: u32,
    position: Position,
    summary: &mut WorldScriptActionFlushSummaryLikeCpp,
) -> bool {
    if entry == 0 {
        return false;
    }
    let map_id = u16::try_from(map.map_id()).unwrap_or(0);
    let low = WORLD_SCRIPT_CREATURE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let guid = ObjectGuid::create_creature_like_cpp(summoner.realm_id(), map_id, entry, low);
    let mut creature = Creature::new(false);
    {
        let world = creature.unit_mut().world_mut();
        world.object_mut().create(guid);
        world.object_mut().set_entry(entry);
        if world.set_map(u32::from(map_id), map.instance_id()).is_err() {
            return false;
        }
        world.relocate(position);
    }
    creature.set_ai_home_position(position);
    creature.unit_mut().set_max_health(100);
    creature.unit_mut().set_health(100);
    let Ok(rec) = MapObjectRecord::new_creature(creature) else {
        return false;
    };
    if map.add_map_object_record_to_map_like_cpp(rec).is_ok() {
        summary.spawned_creatures.push(guid);
        true
    } else {
        false
    }
}

fn spawn_script_gameobject(
    map: &mut Map,
    summoner: ObjectGuid,
    entry: u32,
    position: Position,
    despawn_secs: u32,
    summary: &mut WorldScriptActionFlushSummaryLikeCpp,
) -> bool {
    if entry == 0 {
        return false;
    }
    let map_id = u16::try_from(map.map_id()).unwrap_or(0);
    let low = WORLD_SCRIPT_GO_COUNTER.fetch_add(1, Ordering::Relaxed);
    let guid = ObjectGuid::create_gameobject_like_cpp(summoner.realm_id(), map_id, entry, low);
    let mut go = GameObject::new();
    {
        let world = go.world_mut();
        world.object_mut().create(guid);
        world.object_mut().set_entry(entry);
        if world.set_map(u32::from(map_id), map.instance_id()).is_err() {
            return false;
        }
        world.relocate(position);
    }
    go.set_go_state(GoState::Ready);
    go.set_loot_state(LootState::Ready, Some(summoner));
    if despawn_secs > 0 {
        go.set_respawn_time(unix_now().saturating_add(i64::from(despawn_secs)));
    }
    let Ok(rec) = MapObjectRecord::new_game_object(go) else {
        return false;
    };
    if map.add_map_object_record_to_map_like_cpp(rec).is_ok() {
        summary.spawned_gameobjects.push(guid);
        true
    } else {
        false
    }
}

fn apply_spawn_go_and_despawn_action(
    map: &mut Map,
    source_guid: ObjectGuid,
    action: &WorldScriptActionLikeCpp,
    summary: &mut WorldScriptActionFlushSummaryLikeCpp,
) -> Option<bool> {
    match action {
        WorldScriptActionLikeCpp::SummonCreature {
            summoner,
            entry,
            position,
            ..
        } => Some(spawn_script_creature(
            map, *summoner, *entry, *position, summary,
        )),
        WorldScriptActionLikeCpp::DespawnSelf { delay_ms: 0 } => {
            Some(remove_entity_from_map(map, source_guid))
        }
        WorldScriptActionLikeCpp::DespawnTarget {
            target,
            delay_ms: 0,
        } => Some(remove_entity_from_map(map, *target)),
        WorldScriptActionLikeCpp::SetGoState { go_guid, state } => {
            let Some(go_state) = go_state_from_i8(*state) else {
                return Some(false);
            };
            Some(
                map.set_gameobject_go_state_like_cpp(*go_guid, go_state)
                    .new_state
                    == Some(*state),
            )
        }
        WorldScriptActionLikeCpp::UseGameObject { go_guid, user } => {
            let now = unix_now();
            let _ = map.set_gameobject_loot_state_like_cpp(
                *go_guid,
                LootState::Ready,
                None,
                now,
                0,
                false,
            );
            let _ = map.set_gameobject_go_state_like_cpp(*go_guid, GoState::Active);
            let out = map.set_gameobject_loot_state_like_cpp(
                *go_guid,
                LootState::Activated,
                *user,
                now,
                0,
                false,
            );
            Some(out.new_loot_state == Some(LootState::Activated))
        }
        WorldScriptActionLikeCpp::SpawnGameObject {
            summoner,
            entry,
            position,
            despawn_secs,
        } => Some(spawn_script_gameobject(
            map,
            *summoner,
            *entry,
            *position,
            *despawn_secs,
            summary,
        )),
        WorldScriptActionLikeCpp::DespawnGameObject {
            go_guid,
            delay_secs: 0,
        } => Some(remove_entity_from_map(map, *go_guid)),
        _ => None,
    }
}

fn apply_player_map_action(map: &mut Map, action: &WorldScriptActionLikeCpp) -> Option<bool> {
    match action {
        WorldScriptActionLikeCpp::AreaExploredOrEventHappens { player, quest_id } => {
            let Some(p) = map.get_typed_player_mut(*player) else {
                return Some(false);
            };
            let Some(rec) = p.gameplay_state_mut().quests.status_mut_like_cpp(*quest_id) else {
                return Some(false);
            };
            if rec.status != QUEST_STATUS_INCOMPLETE_LIKE_CPP {
                return Some(false);
            }
            rec.explored = true;
            if rec.objective_counts.is_empty() {
                rec.status = QUEST_STATUS_COMPLETE_LIKE_CPP;
                if let Some(slot) = p.find_quest_slot_like_cpp(*quest_id) {
                    let _ = p.set_quest_slot_state_like_cpp(slot, QUEST_STATE_COMPLETE_LIKE_CPP);
                }
            }
            Some(true)
        }
        WorldScriptActionLikeCpp::CompleteQuest { player, quest_id } => {
            let Some(p) = map.get_typed_player_mut(*player) else {
                return Some(false);
            };
            let Some(rec) = p.gameplay_state_mut().quests.status_mut_like_cpp(*quest_id) else {
                return Some(false);
            };
            rec.status = QUEST_STATUS_COMPLETE_LIKE_CPP;
            if let Some(slot) = p.find_quest_slot_like_cpp(*quest_id) {
                let _ = p.set_quest_slot_state_like_cpp(slot, QUEST_STATE_COMPLETE_LIKE_CPP);
            }
            Some(true)
        }
        WorldScriptActionLikeCpp::FailQuest { player, quest_id } => {
            let Some(p) = map.get_typed_player_mut(*player) else {
                return Some(false);
            };
            let Some(rec) = p.gameplay_state_mut().quests.status_mut_like_cpp(*quest_id) else {
                return Some(false);
            };
            rec.status = QUEST_STATUS_FAILED_LIKE_CPP;
            if let Some(slot) = p.find_quest_slot_like_cpp(*quest_id) {
                let _ = p.set_quest_slot_state_like_cpp(slot, QUEST_STATE_FAIL_LIKE_CPP);
            }
            Some(true)
        }
        WorldScriptActionLikeCpp::RemoveItem {
            player,
            item_id,
            count,
        } => {
            let Some(p) = map.get_typed_player_mut(*player) else {
                return Some(false);
            };
            Some(remove_player_item_count(p, *item_id, *count) > 0)
        }
        WorldScriptActionLikeCpp::TeleportPlayer {
            player,
            map_id,
            destination,
        } if u32::from(*map_id) == map.map_id() => {
            let relocated = map
                .relocate_map_object_like_cpp(*player, *destination)
                .is_ok();
            if relocated && let Some(p) = map.get_typed_player_mut(*player) {
                p.unit_mut().world_mut().relocate(*destination);
            }
            Some(relocated)
        }
        WorldScriptActionLikeCpp::ModifyReputation {
            player,
            faction_id,
            delta,
        } => {
            let Some(p) = map.get_typed_player_mut(*player) else {
                return Some(false);
            };
            for faction in p.reputation_mut_like_cpp().factions_mut_like_cpp() {
                if faction.faction_id == *faction_id {
                    faction.standing = faction
                        .standing
                        .saturating_add(*delta)
                        .clamp(REPUTATION_BOTTOM_LIKE_CPP, REPUTATION_CAP_LIKE_CPP);
                    faction.need_send = true;
                    faction.need_save = true;
                    return Some(true);
                }
            }
            Some(false)
        }
        _ => None,
    }
}

/// Apply all map-direct [`WorldScriptActionLikeCpp`] mutations on an already
/// borrowed `&mut Map` without acquiring any secondary locks.
///
/// State-table, delayed-cast, cross-map, and packet-delivery actions are
/// returned in `summary.deferred_actions` for lock-safe post-map execution.
pub fn flush_world_script_actions_on_map_like_cpp(
    map: &mut Map,
    source_guid: ObjectGuid,
    actions: &[WorldScriptActionLikeCpp],
) -> WorldScriptActionFlushSummaryLikeCpp {
    let mut summary = WorldScriptActionFlushSummaryLikeCpp::default();
    for action in actions {
        let handled = apply_unit_state_action(map, action)
            .or_else(|| apply_unit_combat_action(map, action))
            .or_else(|| apply_unit_visual_action(map, action))
            .or_else(|| apply_spawn_go_and_despawn_action(map, source_guid, action, &mut summary))
            .or_else(|| apply_player_map_action(map, action));
        match handled {
            Some(true) => summary.actions_executed += 1,
            Some(false) => {}
            None => {
                summary.actions_deferred += 1;
                summary.deferred_actions.push(action.clone());
            }
        }
    }
    summary
}

/// Execute deferred state-table and delayed-spell actions strictly OUTSIDE any
/// `MapManager` lock so `MapManager` and state-table locks NEVER nest.
pub fn apply_post_map_world_script_actions_like_cpp(actions: &[WorldScriptActionLikeCpp]) -> usize {
    let mut executed = 0usize;
    for action in actions {
        match action {
            WorldScriptActionLikeCpp::ScheduleEvent {
                owner,
                event_id,
                delay_ms,
            } => {
                with_world_script_state_mut_like_cpp(*owner, |st| {
                    st.schedule_event(*event_id, *delay_ms);
                });
                executed += 1;
            }
            WorldScriptActionLikeCpp::CancelEvent { owner, event_id } => {
                with_world_script_state_mut_like_cpp(*owner, |st| {
                    st.cancel_event(*event_id);
                });
                executed += 1;
            }
            WorldScriptActionLikeCpp::CastSpell {
                caster,
                target,
                spell_id,
                dest,
                triggered,
                bp0,
                ..
            } => {
                schedule_delayed_script_event_like_cpp(
                    *caster,
                    0,
                    DelayedScriptEventLikeCpp::CastSpellAfterDelay {
                        caster_guid: *caster,
                        target_guid: *target,
                        spell_id: *spell_id,
                        dest: dest.map(|p| (p.x, p.y, p.z)),
                        triggered_flags: if *triggered {
                            TRIGGERED_FULL_MASK_LIKE_CPP
                        } else {
                            0
                        },
                        bp: [*bp0, None, None],
                    },
                );
                executed += 1;
            }
            _ => {}
        }
    }
    executed
}

/// Lock-ordered convenience flusher over `&SharedCanonicalMapManager`:
/// acquires `MapManager` for map mutations, drops it, and then applies
/// post-map state/delayed-cast actions with zero lock nesting.
pub fn flush_world_script_actions_on_manager_like_cpp(
    manager: &SharedCanonicalMapManager,
    map_id: u16,
    instance_id: u32,
    source_guid: ObjectGuid,
    actions: &[WorldScriptActionLikeCpp],
) -> WorldScriptActionFlushSummaryLikeCpp {
    if actions.is_empty() {
        return WorldScriptActionFlushSummaryLikeCpp::default();
    }
    let mut summary = {
        let Ok(mut guard) = manager.lock() else {
            return WorldScriptActionFlushSummaryLikeCpp::default();
        };
        let Some(managed) = guard.find_map_mut(u32::from(map_id), instance_id) else {
            return WorldScriptActionFlushSummaryLikeCpp::default();
        };
        flush_world_script_actions_on_map_like_cpp(managed.map_mut(), source_guid, actions)
    };
    let post_executed = apply_post_map_world_script_actions_like_cpp(&summary.deferred_actions);
    summary.actions_executed += post_executed;
    summary.deferred_actions.retain(|a| !is_post_map_action(a));
    summary.actions_deferred = summary.deferred_actions.len();
    summary
}
