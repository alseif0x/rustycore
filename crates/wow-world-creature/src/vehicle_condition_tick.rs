// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `CONDITION_SOURCE_TYPE_CREATURE_TEMPLATE_VEHICLE` (`CombatAI.cpp:267-301`,
//! `SmartAI.cpp:877-904`) `1000ms` passenger check (`P2.229`) and `VehicleAI` `5000ms`
//! idle-dismiss (`CombatAI.h:83`, `CombatAI.cpp:229-265`, `P2.234 / #48`).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use wow_constants::ConditionSourceType;
use wow_core::ObjectGuid;
use wow_entities::{Creature, Vehicle};
use wow_world_core::session::{
    FullPlayerConditionContextLikeCpp, SharedCanonicalMapManager, directory::PlayerRegistry,
    evaluate_creature_template_vehicle_conditions_for_player_like_cpp as eval_veh_cond,
    global_condition_mgr_store_like_cpp,
    remove_canonical_creature_map_object_on_locked_map_like_cpp as remove_creature_locked,
};
use wow_world_entities::exit_vehicle_on_map_like_cpp;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;

/// C++ `VEHICLE_CONDITION_CHECK_TIME` (`CombatAI.h:82`, `SmartAI.cpp:900`).
pub const VEHICLE_CONDITION_CHECK_TIME_MS_LIKE_CPP: u32 = 1_000;
/// C++ `VEHICLE_DISMISS_TIME` (`CombatAI.h:83`, `CombatAI.cpp:233, 264`).
pub const VEHICLE_DISMISS_TIME_MS_LIKE_CPP: u32 = 5_000;

/// Per-vehicle C++ `VehicleAI` idle-dismiss state (`CombatAI.h:101-104`, `CombatAI.cpp:229-265`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VehicleIdleDismissStateLikeCpp {
    pub has_had_passenger: bool,
    pub dismiss_timer_ms: Option<u32>,
}

static VEHICLE_CONDITION_TIMERS_LIKE_CPP: OnceLock<Mutex<HashMap<(u16, u32, ObjectGuid), u32>>> =
    OnceLock::new();
static VEHICLE_IDLE_DISMISS_TIMERS_LIKE_CPP: OnceLock<
    Mutex<HashMap<ObjectGuid, VehicleIdleDismissStateLikeCpp>>,
> = OnceLock::new();

fn idle_dismiss_lock() -> &'static Mutex<HashMap<ObjectGuid, VehicleIdleDismissStateLikeCpp>> {
    VEHICLE_IDLE_DISMISS_TIMERS_LIKE_CPP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Reset per-vehicle `1000ms` condition timers and `5000ms` idle-dismiss state (used by tests).
pub fn reset_vehicle_condition_timers_for_tests_like_cpp() {
    if let Some(m) = VEHICLE_CONDITION_TIMERS_LIKE_CPP.get()
        && let Ok(mut g) = m.lock()
    {
        g.clear();
    }
    if let Ok(mut g) = idle_dismiss_lock().lock() {
        g.clear();
    }
}

fn vehicle_kit(c: &Creature) -> Option<&Vehicle> {
    c.unit().subsystems().vehicle.kit.as_ref()?.vehicle.as_ref()
}

fn vehicle_occupied(c: &Creature) -> bool {
    vehicle_kit(c).is_some_and(Vehicle::is_vehicle_in_use)
        || c.unit().subsystems().control.is_charmed()
}

fn step_idle_dismiss(
    s: &mut VehicleIdleDismissStateLikeCpp,
    occupied: bool,
    ejected_now: bool,
    diff_ms: u32,
) -> bool {
    if occupied {
        s.has_had_passenger = true;
        s.dismiss_timer_ms = None;
    } else if let Some(rem) = s.dismiss_timer_ms {
        s.dismiss_timer_ms = (rem > diff_ms).then(|| rem - diff_ms);
        return s.dismiss_timer_ms.is_none();
    } else if s.has_had_passenger || ejected_now {
        s.has_had_passenger = true;
        s.dismiss_timer_ms = Some(VEHICLE_DISMISS_TIME_MS_LIKE_CPP);
    }
    false
}

/// C++ `VehicleAI::UpdateAI` / `CheckConditions` (`CombatAI.cpp:229-301`, `SmartAI.cpp:877-904`):
/// evaluate `1000ms` vehicle template conditions, tick `VehicleAI` `5000ms` idle-dismiss timers
/// in a leaf-only map (never nested with `MapManager`), and publish packets/visibility outside locks.
pub fn tick_vehicle_template_conditions_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    diff_ms: u32,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let global = catalogs
        .condition_store
        .is_none()
        .then(global_condition_mgr_store_like_cpp)
        .flatten();
    let cond_store = catalogs.condition_store.as_deref().or(global.as_deref());
    let ctx = FullPlayerConditionContextLikeCpp {
        area_table_store: catalogs.area_table_store.as_deref(),
        quest_store: catalogs.quest_store.as_deref(),
        faction_store: catalogs.faction_store.as_deref(),
        player_condition_store: catalogs.player_condition_store.as_deref(),
        active_event_ids: &[],
        can_be_game_master: false,
        pet_type: None,
        active_expansion: catalogs.server_expansion,
        server_expansion: catalogs.server_expansion,
        battle_pet_counts: &[],
    };
    let cond_lock = VEHICLE_CONDITION_TIMERS_LIKE_CPP.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cond_timers = cond_store
        .and_then(|_| cond_lock.lock().ok().map(|g| g.clone()))
        .unwrap_or_default();
    let (mut ejected, mut seen_cond, mut dismiss_obs) = (Vec::new(), HashSet::new(), Vec::new());

    let Ok(mut map_guard) = manager.lock() else {
        return 0;
    };
    let src = ConditionSourceType::CreatureTemplateVehicle;
    map_guard.do_for_all_maps_mut(|managed| {
        let (map_id, inst_id) = (managed.map_id() as u16, managed.instance_id());
        let map = managed.map_mut();
        for vg in map.admitted_creature_guids_like_cpp() {
            let info = map.get_typed_creature(vg).and_then(|c| {
                let (kit, entry) = (vehicle_kit(c)?, c.entry());
                let cid = wow_data::ConditionId::new(0, entry as i32, 0);
                let has_cond =
                    cond_store.is_some_and(|s| s.conditions_for_like_cpp(src, cid).is_some());
                let ai = c.lifecycle_metadata().ai_name.as_str();
                let temp = c.temp_summon_state_like_cpp().is_some() || c.is_summon_like_cpp();
                let eligible = ai != "SmartAI" && (has_cond || ai == "VehicleAI" || temp);
                let ps: Vec<_> = kit
                    .seats()
                    .values()
                    .filter_map(|s| s.passenger.guid.is_player().then_some(s.passenger.guid))
                    .collect();
                (has_cond || eligible).then_some((entry, has_cond, eligible, ps))
            });
            let Some((entry, has_cond, eligible, players)) = info else {
                continue;
            };
            let mut ejected_now = false;
            if has_cond
                && !players.is_empty()
                && let Some(store) = cond_store
            {
                let key = (map_id, inst_id, vg);
                seen_cond.insert(key);
                let rem = cond_timers
                    .entry(key)
                    .or_insert(VEHICLE_CONDITION_CHECK_TIME_MS_LIKE_CPP);
                if *rem > diff_ms {
                    *rem -= diff_ms;
                } else if let Some(pg) = players.iter().copied().find(|&pg| {
                    let pair = map.get_typed_player(pg).zip(map.get_typed_creature(vg));
                    pair.is_some_and(|(p, v)| !eval_veh_cond(Some(store), entry, p, v, &ctx))
                }) {
                    if let Some(out) = exit_vehicle_on_map_like_cpp(map, pg, None) {
                        ejected.push((map_id, inst_id, out));
                        ejected_now = true;
                    }
                } else {
                    *rem = VEHICLE_CONDITION_CHECK_TIME_MS_LIKE_CPP;
                }
            }
            if eligible && let Some(c) = map.get_typed_creature(vg) {
                dismiss_obs.push((map_id, inst_id, vg, vehicle_occupied(c), ejected_now));
            }
        }
    });
    drop(map_guard);

    if cond_store.is_some()
        && let Ok(mut g) = cond_lock.lock()
    {
        cond_timers.retain(|k, _| seen_cond.contains(k));
        *g = cond_timers;
    }
    let mut to_despawn = Vec::new();
    if let Ok(mut states) = idle_dismiss_lock().lock() {
        let mut live = HashSet::with_capacity(dismiss_obs.len());
        for &(map_id, inst_id, vg, occ, ejected_now) in &dismiss_obs {
            let st = states.entry(vg).or_default();
            if step_idle_dismiss(st, occ, ejected_now, diff_ms) {
                to_despawn.push((map_id, inst_id, vg));
            } else {
                live.insert(vg);
            }
        }
        states.retain(|guid, _| live.contains(guid));
    }

    let (mut despawned, mut dirty_maps) = (0usize, HashSet::new());
    if !to_despawn.is_empty()
        && let Ok(mut map_guard) = manager.lock()
    {
        for (map_id, inst_id, vg) in to_despawn {
            let empty = map_guard
                .find_map(u32::from(map_id), inst_id)
                .and_then(|m| m.map().get_typed_creature(vg))
                .is_some_and(|c| !vehicle_occupied(c));
            if empty {
                remove_creature_locked(&mut map_guard, u32::from(map_id), inst_id, vg);
                dirty_maps.insert((map_id, inst_id));
                despawned += 1;
            }
        }
    }

    let dispatch = crate::smart_script_interactive::dispatch_passenger_boarded_smart_ai_like_cpp;
    for (map_id, inst_id, out) in &ejected {
        for pkt in &out.packets {
            if let Some(reg) = registry.current_registration_like_cpp(pkt.recipient_guid) {
                let _ = if pkt.realm_connection {
                    registry.try_send_current_realm_packet(reg, pkt.bytes.clone())
                } else {
                    registry.try_send_current_packet(reg, pkt.bytes.clone())
                };
            }
        }
        for &(vg, pg, seat, boarded) in &out.passenger_boarded_events {
            dispatch(
                *map_id,
                *inst_id,
                vg,
                pg,
                seat,
                boarded,
                catalogs,
                manager,
                registry,
                |_| None,
            );
        }
    }
    let _ = registry.request_visibility_refresh_for_maps_like_cpp(&dirty_maps);
    ejected.len() + despawned
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wow_constants::{ConditionType, DeathState};
    use wow_data::vehicle::{VEHICLE_SEAT_FLAG_CAN_CONTROL, VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT};
    use wow_data::{
        Condition, ConditionEntriesByTypeStore, VehicleEntry, VehicleSeatEntry, VehicleSeatStore,
        VehicleStore,
    };
    use wow_entities::{MapObjectRecord, Player};
    use wow_map::MapManager;
    use wow_world_entities::{
        ensure_creature_vehicle_kit_on_map_like_cpp as ensure_kit, enter_vehicle_on_map_like_cpp,
    };

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn setup_veh(id: i64, ai: &str) -> (SharedCanonicalMapManager, ObjectGuid, ObjectGuid) {
        let mut mgr = MapManager::new(300_000, 10);
        let (entry, map) = (79_000 + id as u32, mgr.create_world_map(0, 0).map_mut());
        let pg = ObjectGuid::create_player(1, id);
        let vg = ObjectGuid::create_vehicle_like_cpp(1, 0, entry, id + 100);
        let mut p = Player::new(Some(id as u64), false);
        p.unit_mut().world_mut().object_mut().create(pg);
        p.unit_mut().world_mut().set_map(0, 0).unwrap();
        p.unit_mut().set_death_state(DeathState::Alive);
        let _ = map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap());
        let flags = VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT | VEHICLE_SEAT_FLAG_CAN_CONTROL;
        let seats = VehicleSeatStore::from_entries([VehicleSeatEntry {
            id: 900,
            flags,
            flags_b: 0,
            flags_c: 0,
            attachment_offset_x: 0.0,
            attachment_offset_y: 0.0,
            attachment_offset_z: 0.0,
        }]);
        let vehs = VehicleStore::from_entries([VehicleEntry {
            id: 901,
            flags: 0,
            flags_b: 0,
            seat_ids: [900, 0, 0, 0, 0, 0, 0, 0],
        }]);
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(vg);
        c.unit_mut().world_mut().object_mut().set_entry(entry);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().set_death_state(DeathState::Alive);
        c.set_ai_identity_names_runtime_like_cpp(ai, "");
        let rec = MapObjectRecord::new_creature(c).unwrap();
        let _ = map.add_map_object_record_to_map_like_cpp(rec);
        assert!(ensure_kit(map, vg, 901, Some(&vehs), Some(&seats)));
        (Arc::new(Mutex::new(mgr)), pg, vg)
    }

    fn state(m: &SharedCanonicalMapManager, vg: ObjectGuid) -> (bool, Option<u32>) {
        let g = m.lock().unwrap();
        let alive = g
            .find_map(0, 0)
            .is_some_and(|x| x.map().get_typed_creature(vg).is_some());
        drop(g);
        let l = idle_dismiss_lock().lock().unwrap();
        (alive, l.get(&vg).and_then(|s| s.dismiss_timer_ms))
    }

    fn ride(m: &SharedCanonicalMapManager, pg: ObjectGuid, vg: Option<ObjectGuid>) -> bool {
        let mut g = m.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        match vg {
            Some(v) => enter_vehicle_on_map_like_cpp(map, pg, v, 0, None).is_some(),
            None => exit_vehicle_on_map_like_cpp(map, pg, None).is_some(),
        }
    }

    #[test]
    fn vehicle_ai_5s_dismiss_arms_cancels_on_reboard_and_despawns_on_expiry_like_cpp() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_vehicle_condition_timers_for_tests_like_cpp();
        let (m, pg, vg) = setup_veh(1, "VehicleAI");
        let reg = PlayerRegistry::new();
        let cat = CreatureTextCatalogsLikeCpp::default();
        let tick = |ms| tick_vehicle_template_conditions_on_maps_like_cpp(&cat, &m, &reg, ms);
        let t5 = Some(VEHICLE_DISMISS_TIME_MS_LIKE_CPP);
        assert_eq!((tick(10_000), state(&m, vg)), (0, (true, None)));
        assert!(ride(&m, pg, Some(vg)) && tick(200) == 0 && ride(&m, pg, None));
        assert_eq!((tick(100), state(&m, vg)), (0, (true, t5)));
        assert_eq!((tick(3_000), state(&m, vg)), (0, (true, Some(2_000))));
        assert!(ride(&m, pg, Some(vg)));
        assert_eq!((tick(6_000), state(&m, vg)), (0, (true, None)));
        assert!(ride(&m, pg, None) && tick(100) == 0);
        assert_eq!((tick(2_500), state(&m, vg)), (0, (true, Some(2_500))));
        assert_eq!((tick(2_500), state(&m, vg)), (1, (false, None)));
        assert!(!idle_dismiss_lock().lock().unwrap().contains_key(&vg));
    }

    #[test]
    fn conditioned_vehicle_eject_arms_5s_dismiss_and_despawns_on_expiry_like_cpp() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_vehicle_condition_timers_for_tests_like_cpp();
        let (m, pg, vg) = setup_veh(2, "");
        let reg = PlayerRegistry::new();
        let cond = Condition {
            source_type: ConditionSourceType::CreatureTemplateVehicle,
            source_group: 0,
            source_entry: 79_002,
            source_id: 0,
            else_group: 0,
            condition_type: ConditionType::Aura,
            condition_target: 0,
            condition_value1: 9999,
            condition_value2: 0,
            condition_value3: 0,
            condition_string_value1: String::new(),
            negative_condition: false,
            error_type: 0,
            error_text_id: 0,
            reference_id: 0,
            script_id: 0,
        };
        let mut cat = CreatureTextCatalogsLikeCpp::default();
        let store = ConditionEntriesByTypeStore::from_conditions_like_cpp([cond]);
        cat.condition_store = Some(Arc::new(store));
        let tick = |ms| tick_vehicle_template_conditions_on_maps_like_cpp(&cat, &m, &reg, ms);
        let t5 = Some(VEHICLE_DISMISS_TIME_MS_LIKE_CPP);
        assert!(ride(&m, pg, Some(vg)));
        assert_eq!((tick(1_000), state(&m, vg)), (1, (true, t5)));
        assert_eq!((tick(4_999), state(&m, vg)), (0, (true, Some(1))));
        assert_eq!((tick(1), state(&m, vg)), (1, (false, None)));
    }
}
