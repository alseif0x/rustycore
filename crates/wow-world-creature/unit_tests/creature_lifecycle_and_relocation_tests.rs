// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-free creature relocation, respawn rebuild, and deferred-residence
//! lifecycle tests migrated from `wow-world` under `#1441` T1.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::canonical_creatures::run_canonical_creature_lifecycle_phase_for_test_like_cpp;
use wow_constants::UnitMoveType;
use wow_core::{ObjectGuid, Position};
use wow_world_core::session::{
    SharedCanonicalMapManager, relocate_canonical_creature_map_object_on_map_like_cpp,
};
use wow_world_core::{creature_projection, creature_respawn};
use wow_world_entities::creature_aggro_contracts::CreatureLifecycleTickOutcomeLikeCpp;
use wow_world_test_support::canonical_creatures::{
    CanonicalCreatureFixtureLikeCpp, shared_canonical_map_manager,
};
use wow_world_test_support::lifecycle::lifecycle_test_map_store_like_cpp;
use wow_world_test_support::map_objects::{
    add_canonical_test_creature_on_map, add_canonical_test_player_on_map, test_creature_guid,
};

fn shared_map_manager() -> SharedCanonicalMapManager {
    Arc::new(Mutex::new(wow_map::MapManager::new(60_000, 1)))
}

fn canonical_creature_like_cpp(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
) -> Option<wow_entities::Creature> {
    canonical
        .lock()
        .ok()?
        .find_map(0, 0)?
        .map()
        .with_creature_like_cpp(guid, Clone::clone)
}

fn residence_respawn_like_cpp(
    residence: (u16, u32),
    guid: ObjectGuid,
    hp: u32,
    now: Instant,
) -> creature_respawn::PendingRespawn {
    let queued = creature_projection::new_runtime_creature_like_cpp(
        guid,
        9_001,
        Position::new(10.0, 10.0, 0.0, 0.0),
        hp,
        8,
        9,
        13,
        20.0,
        105,
        14,
        0,
        0,
    );
    creature_respawn::pending_respawn_from_creature_like_cpp(
        &queued,
        now - Duration::from_secs(1),
        residence.0,
    )
}

fn run_respawn_tick_like_cpp(
    manager: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    hp: u32,
    now: Instant,
) -> CreatureLifecycleTickOutcomeLikeCpp {
    let queued = creature_projection::new_runtime_creature_like_cpp(
        guid,
        9001,
        Position::new(10.0, 10.0, 0.0, 0.0),
        hp,
        8,
        9,
        13,
        20.0,
        105,
        14,
        0,
        0,
    );
    let pending = creature_respawn::pending_respawn_from_creature_like_cpp(&queued, now, 0);
    {
        let mut guard = manager
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.find_map(0, 0).is_some() {
            guard.push_respawn(0, 0, pending);
        } else {
            guard.defer_creature_respawn_like_cpp(wow_map::MapKey::new(0, 0), pending);
        }
    }
    run_canonical_creature_lifecycle_phase_for_test_like_cpp(
        manager,
        &lifecycle_test_map_store_like_cpp(0, wow_data::map::MAP_COMMON, 0),
        now + Duration::from_secs(1),
    )
}

#[test]
fn canonical_creature_relocation_helper_uses_explicit_map_and_instance_like_cpp() {
    let canonical = shared_canonical_map_manager();
    let guid = test_creature_guid(613);
    let player_guid = ObjectGuid::create_player(1, 613);
    let initial = Position::new(10.0, 20.0, 30.0, 1.0);
    add_canonical_test_creature_on_map(&canonical, guid, 9001, initial, 0, 609, 7);
    add_canonical_test_player_on_map(&canonical, player_guid, initial, 609, 7);
    {
        let mut manager = canonical.lock().unwrap();
        let map = manager.find_map_mut(609, 7).unwrap().map_mut();
        let threat_ref = {
            let creature = map.get_typed_creature_mut(guid).unwrap();
            creature
                .unit_mut()
                .subsystems_mut()
                .combat
                .set_threat(player_guid, 25.0);
            *creature
                .unit()
                .subsystems()
                .combat
                .threat_ref(player_guid)
                .unwrap()
        };
        map.get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .combat
            .put_threatened_by_me_ref(guid, threat_ref);
    }

    let relocated = Position::new(15.0, 25.0, 35.0, 2.0);
    relocate_canonical_creature_map_object_on_map_like_cpp(&canonical, 609, 7, guid, relocated);
    {
        let guard = canonical.lock().unwrap();
        let creature = guard
            .find_map(609, 7)
            .unwrap()
            .map()
            .get_creature(guid)
            .expect("creature remains in explicit map instance");
        assert_eq!(creature.position(), relocated);
    }
}

/// C++ `Creature::UpdateEntry` (`Creature.cpp:547-550`): the respawn rebuild
/// applies the template walk/run rates its CREATE projection carries to
/// `Unit::m_speed_rate`, and swim/flight at 1.0.
#[test]
fn respawn_rebuild_applies_template_speed_rates_to_the_unit_like_cpp() {
    let guid = test_creature_guid(97_300);
    let queued = creature_projection::new_runtime_creature_like_cpp(
        guid,
        9001,
        Position::new(10.0, 10.0, 0.0, 0.0),
        25,
        8,
        3,
        5,
        20.0,
        14,
        0,
        0,
        0,
    );
    let mut pending =
        creature_respawn::pending_respawn_from_creature_like_cpp(&queued, Instant::now(), 0);
    pending.create_data.speed_walk_rate = 0.8;
    pending.create_data.speed_run_rate = 1.5;
    let creature = creature_respawn::creature_from_pending_respawn_like_cpp(&pending, 0);
    let rates = creature.unit().speed_rate();
    assert_eq!(rates[UnitMoveType::Walk as usize], 0.8);
    assert_eq!(rates[UnitMoveType::Run as usize], 1.5);
    assert_eq!(rates[UnitMoveType::Swim as usize], 1.0);
    assert_eq!(rates[UnitMoveType::Flight as usize], 1.0);
    // The legacy bridge projection of the same rebuild caches the same rates.
    let world_creature = creature_respawn::creature_from_pending_respawn_like_cpp(&pending, 0);
    assert_eq!(
        creature_projection::creature_create_data_like_cpp(&world_creature).speed_walk_rate,
        0.8
    );
    assert_eq!(
        creature_projection::creature_create_data_like_cpp(&world_creature).speed_run_rate,
        1.5
    );
    assert_eq!(
        world_creature.unit().speed_rate()[UnitMoveType::Run as usize],
        1.5
    );
}

#[test]
fn lifecycle_respawn_publishes_only_after_canonical_insertion_at_the_exact_residence_like_cpp() {
    let canonical = shared_map_manager();
    let now = Instant::now();
    let guid = test_creature_guid(91_609);
    let residence = (0_u16, 7_u32);
    let key = wow_map::MapKey::new(u32::from(residence.0), residence.1);
    let map_store =
        lifecycle_test_map_store_like_cpp(u32::from(residence.0), wow_data::map::MAP_COMMON, 0);

    canonical.lock().unwrap().defer_creature_respawn_like_cpp(
        key,
        residence_respawn_like_cpp(residence, guid, 105, now),
    );
    let deferred =
        run_canonical_creature_lifecycle_phase_for_test_like_cpp(&canonical, &map_store, now);
    assert_eq!(
        deferred.respawns_processed, 0,
        "no canonical instance means no publication"
    );
    assert_eq!(deferred.canonical_inserts, 0);
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .deferred_creature_respawn_count_like_cpp(key),
        1,
        "the respawn waits for its exact residence"
    );

    // A canonical instance for instance zero is not this creature's residence.
    canonical
        .lock()
        .unwrap()
        .create_world_map(u32::from(residence.0), 0);
    let still_deferred = run_canonical_creature_lifecycle_phase_for_test_like_cpp(
        &canonical,
        &map_store,
        now + Duration::from_secs(1),
    );
    assert_eq!(still_deferred.respawns_processed, 0);
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .deferred_creature_respawn_count_like_cpp(key),
        1
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(u32::from(residence.0), 0)
            .unwrap()
            .map()
            .with_creature_like_cpp(guid, |_| ())
            .is_none(),
        "lifecycle resolution must not invent instance zero"
    );

    // The exact residence takes the respawn, and only then is it published.
    canonical
        .lock()
        .unwrap()
        .create_world_map(u32::from(residence.0), residence.1);
    let published = run_canonical_creature_lifecycle_phase_for_test_like_cpp(
        &canonical,
        &map_store,
        now + Duration::from_secs(2),
    );
    assert_eq!(published.respawns_processed, 1);
    assert_eq!(published.canonical_inserts, 1);
    assert_eq!(published.respawn_publications_deferred_like_cpp, 0);
    assert_eq!(published.respawn_publications_refused_like_cpp, 0);
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(u32::from(residence.0), residence.1)
            .unwrap()
            .map()
            .with_creature_like_cpp(guid, |_| ())
            .is_some(),
        "the incarnation is installed at its own residence"
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(u32::from(residence.0), 0)
            .unwrap()
            .map()
            .with_creature_like_cpp(guid, |_| ())
            .is_none(),
        "the instance-zero instance stays empty"
    );
}

#[test]
fn lifecycle_respawn_without_canonical_incarnation_defers_publication_like_cpp() {
    let canonical = shared_map_manager();
    let now = Instant::now();
    let guid = test_creature_guid(91_302);

    let outcome = run_respawn_tick_like_cpp(&canonical, guid, 105, now - Duration::from_secs(1));
    assert_eq!(
        outcome.respawns_processed, 0,
        "a respawn with no canonical owner is not published"
    );
    assert_eq!(outcome.canonical_inserts, 0);
    assert!(
        canonical_creature_like_cpp(&canonical, guid).is_none(),
        "no canonical incarnation was admitted"
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .deferred_creature_respawn_count_like_cpp(wow_map::MapKey::new(0, 0)),
        1,
        "the built respawn candidate waits for legitimate admission"
    );

    // Eventual admission: once the canonical instance legitimately exists, the
    // next lifecycle phase publishes the deferred respawn.
    canonical.lock().unwrap().create_world_map(0, 0);
    let second = run_canonical_creature_lifecycle_phase_for_test_like_cpp(
        &canonical,
        &lifecycle_test_map_store_like_cpp(0, wow_data::map::MAP_COMMON, 0),
        now + Duration::from_secs(2),
    );
    assert_eq!(
        canonical.lock().unwrap().respawn_queue_len(0, 0),
        0,
        "the deferred respawn is no longer waiting"
    );
    assert_eq!(
        second.respawns_processed, 1,
        "the deferred respawn is published once it can be admitted"
    );
    let canonical_creature =
        canonical_creature_like_cpp(&canonical, guid).expect("the incarnation is admitted");
    assert_eq!(canonical_creature.unit().data().health, 105);
    assert_eq!(
        second.refresh_map_keys,
        vec![(0, 0)],
        "the map key is signalled so sessions recompute visibility"
    );
}
