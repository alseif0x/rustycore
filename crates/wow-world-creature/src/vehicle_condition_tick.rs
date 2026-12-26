// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `CONDITION_SOURCE_TYPE_CREATURE_TEMPLATE_VEHICLE` (`CombatAI.cpp:267-301`,
//! `SmartAI.cpp:877-904`) periodic `1000ms` passenger check (`Wave P2.229 / #48`).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use wow_constants::ConditionSourceType;
use wow_core::ObjectGuid;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{
    FullPlayerConditionContextLikeCpp, SharedCanonicalMapManager,
    evaluate_creature_template_vehicle_conditions_for_player_like_cpp,
};
use wow_world_entities::{CharmTransitionOutcomeLikeCpp, exit_vehicle_on_map_like_cpp};

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;

/// C++ `VEHICLE_CONDITION_CHECK_TIME` (`CombatAI.h:84`, `SmartAI.cpp:900`).
pub const VEHICLE_CONDITION_CHECK_TIME_MS_LIKE_CPP: u32 = 1_000;

static VEHICLE_CONDITION_TIMERS_LIKE_CPP: OnceLock<Mutex<HashMap<(u16, u32, ObjectGuid), u32>>> =
    OnceLock::new();

fn timer_map() -> &'static Mutex<HashMap<(u16, u32, ObjectGuid), u32>> {
    VEHICLE_CONDITION_TIMERS_LIKE_CPP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Reset per-vehicle `1000ms` condition timers (used by integration tests).
pub fn reset_vehicle_condition_timers_for_tests_like_cpp() {
    if let Ok(mut guard) = timer_map().lock() {
        guard.clear();
    }
}

/// C++ `VehicleAI::CheckConditions` / `SmartAI::CheckConditions` (`CombatAI.cpp:272-301`,
/// `SmartAI.cpp:877-904`): every `1000ms`, evaluate `CONDITION_SOURCE_TYPE_CREATURE_TEMPLATE_VEHICLE`
/// for seated players on creature vehicles, ejecting the first failing passenger per vehicle
/// and delivering all transition packets & hooks strictly outside `MapManager` locks.
pub fn tick_vehicle_template_conditions_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    diff_ms: u32,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let global_store = catalogs
        .condition_store
        .is_none()
        .then(wow_world_core::session::global_condition_mgr_store_like_cpp)
        .flatten();
    let Some(cond_store) = catalogs.condition_store.as_deref().or(global_store.as_deref()) else {
        return 0;
    };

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

    let mut ejected_outcomes: Vec<(u16, u32, CharmTransitionOutcomeLikeCpp)> = Vec::new();
    let mut seen_vehicles: HashSet<(u16, u32, ObjectGuid)> = HashSet::new();

    {
        let Ok(mut map_guard) = manager.lock() else {
            return 0;
        };
        let Ok(mut timers) = timer_map().lock() else {
            return 0;
        };

        map_guard.do_for_all_maps_mut(|managed| {
            let map_id = managed.map_id() as u16;
            let instance_id = managed.instance_id();
            let map = managed.map_mut();
            let candidate_vehicles: Vec<(ObjectGuid, u32, Vec<ObjectGuid>)> = map
                .admitted_creature_guids_like_cpp()
                .into_iter()
                .filter_map(|v_guid| {
                    let c = map.get_typed_creature(v_guid)?;
                    let entry = c.entry();
                    cond_store.conditions_for_like_cpp(
                        ConditionSourceType::CreatureTemplateVehicle,
                        wow_data::ConditionId::new(0, entry as i32, 0),
                    )?;
                    let kit = c.unit().subsystems().vehicle.kit.as_ref()?.vehicle.as_ref()?;
                    let players: Vec<ObjectGuid> = kit
                        .seats()
                        .values()
                        .filter_map(|s| {
                            let pg = s.passenger.guid;
                            pg.is_player().then_some(pg)
                        })
                        .collect();
                    (!players.is_empty()).then_some((v_guid, entry, players))
                })
                .collect();

            for (v_guid, v_entry, seated_players) in candidate_vehicles {
                let key = (map_id, instance_id, v_guid);
                seen_vehicles.insert(key);
                let remaining = timers
                    .entry(key)
                    .or_insert(VEHICLE_CONDITION_CHECK_TIME_MS_LIKE_CPP);
                if *remaining > diff_ms {
                    *remaining -= diff_ms;
                    continue;
                }
                // C++ `CombatAI.cpp:277-298` / `SmartAI.cpp:882-901`: check seated players and
                // eject at most one failing passenger per tick (`return; // check other passenger
                // in next tick`), resetting timer to 1000ms when all seated players pass.
                let mut failing_player = None;
                for p_guid in seated_players {
                    let passes = match (map.get_typed_player(p_guid), map.get_typed_creature(v_guid))
                    {
                        (Some(player), Some(vehicle)) => {
                            evaluate_creature_template_vehicle_conditions_for_player_like_cpp(
                                Some(cond_store),
                                v_entry,
                                player,
                                vehicle,
                                &ctx,
                            )
                        }
                        _ => true,
                    };
                    if !passes {
                        failing_player = Some(p_guid);
                        break;
                    }
                }
                if let Some(p_guid) = failing_player {
                    if let Some(out) = exit_vehicle_on_map_like_cpp(map, p_guid, None) {
                        ejected_outcomes.push((map_id, instance_id, out));
                    }
                } else {
                    *remaining = VEHICLE_CONDITION_CHECK_TIME_MS_LIKE_CPP;
                }
            }
        });
        timers.retain(|k, _| seen_vehicles.contains(k));
    }

    let mut ejected_count = 0usize;
    for (map_id, instance_id, outcome) in &ejected_outcomes {
        ejected_count += 1;
        for pkt in &outcome.packets {
            if let Some(reg) = registry.current_registration_like_cpp(pkt.recipient_guid) {
                let _ = if pkt.realm_connection {
                    registry.try_send_current_realm_packet(reg, pkt.bytes.clone())
                } else {
                    registry.try_send_current_packet(reg, pkt.bytes.clone())
                };
            }
        }
        for &(vehicle_guid, passenger_guid, seat_id, boarded) in &outcome.passenger_boarded_events {
            crate::smart_script_interactive::dispatch_passenger_boarded_smart_ai_like_cpp(
                *map_id,
                *instance_id,
                vehicle_guid,
                passenger_guid,
                seat_id,
                boarded,
                catalogs,
                manager,
                registry,
                |_| None,
            );
        }
    }
    ejected_count
}
