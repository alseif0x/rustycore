// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-free creature incarnation admission boundary tests migrated from
//! `wow-world` under `#1441` T1.

use std::sync::{Arc, Mutex};

use crate::insert_canonical_creature_map_object_on_map_like_cpp;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_loot::CreatureLoot;
use wow_packet::packets::loot::LOOT_TYPE_CORPSE_LIKE_CPP;
use wow_world_core::session::{
    SharedCanonicalMapManager, remove_canonical_creature_map_object_on_map_like_cpp,
};

fn shared_canonical_map_manager() -> SharedCanonicalMapManager {
    Arc::new(Mutex::new(wow_map::MapManager::new(60_000, 1)))
}

fn test_creature_guid(counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9_001, counter)
}

fn admission_candidate_like_cpp(guid: ObjectGuid) -> wow_entities::Creature {
    let mut creature = wow_entities::Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(9_400);
    let _ = creature.unit_mut().world_mut().set_map(0, 0);
    creature.unit_mut().world_mut().relocate(Position::ZERO);
    creature.unit_mut().set_level(1);
    creature.unit_mut().set_max_health(100);
    creature.unit_mut().set_health(100);
    creature
}

fn candidate_loot_like_cpp(coins: u32, player: ObjectGuid) -> CreatureLoot {
    CreatureLoot {
        loot_guid: ObjectGuid::create_world_object(
            HighGuid::LootObject,
            0,
            0,
            0,
            0,
            0,
            i64::from(coins),
        ),
        coins,
        unlooted_count: 0,
        loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: 0,
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: ObjectGuid::EMPTY,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: vec![player],
        items: Vec::new(),
        looted_by_player: false,
    }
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

#[test]
fn recreated_canonical_creature_gets_a_new_incarnation_like_cpp() {
    let canonical = shared_canonical_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let guid = test_creature_guid(91_400);

    let first = admission_candidate_like_cpp(guid);
    let first_authority = first.loot_authority_like_cpp().clone();
    let first_timeline = first.unit().health_state_revision_authority_like_cpp();
    let admitted = insert_canonical_creature_map_object_on_map_like_cpp(&canonical, 0, 0, first)
        .expect("fresh admission installs the incarnation");
    assert!(
        admitted
            .loot_authority
            .shares_storage_like_cpp(&first_authority)
    );

    // The object is destroyed and recreated under the same GUID.
    remove_canonical_creature_map_object_on_map_like_cpp(&canonical, 0, 0, guid);
    let replacement = insert_canonical_creature_map_object_on_map_like_cpp(
        &canonical,
        0,
        0,
        admission_candidate_like_cpp(guid),
    )
    .expect("the recreation is admitted");
    assert!(
        !replacement
            .loot_authority
            .shares_storage_like_cpp(&first_authority),
        "a destroyed/recreated creature gets a new allocation"
    );
    let replacement_timeline = canonical_creature_like_cpp(&canonical, guid)
        .expect("replacement")
        .unit()
        .health_state_revision_authority_like_cpp();
    assert!(
        !replacement_timeline.shares_storage_like_cpp(&first_timeline),
        "a destroyed/recreated creature gets a new health timeline"
    );
}

#[test]
fn canonical_admission_refuses_a_competing_retired_candidate_like_cpp() {
    let canonical = shared_canonical_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let guid = test_creature_guid(91_401);
    let player = ObjectGuid::create_player(1, 91_401);

    let admitted = insert_canonical_creature_map_object_on_map_like_cpp(
        &canonical,
        0,
        0,
        admission_candidate_like_cpp(guid),
    )
    .expect("fresh admission installs the incarnation");
    admitted
        .loot_authority
        .initialize_shared_like_cpp(candidate_loot_like_cpp(33, player));
    let canonical_stamp_before = admitted.loot_authority.stamp_like_cpp();

    // A second, independently allocated pool that has already owned a lifetime:
    // C++ `ClearLoot` retired it, so it is a used allocation, not a pristine
    // candidate.
    let mut candidate = admission_candidate_like_cpp(guid);
    candidate.initialize_shared_loot_authority_like_cpp(candidate_loot_like_cpp(9, player));
    candidate.clear_loot_like_cpp();
    let candidate_authority = candidate.loot_authority_like_cpp().clone();
    assert_eq!(
        candidate_authority.lifecycle_like_cpp(),
        wow_loot::OwnedLootAuthorityLifecycle::Retired
    );

    let refused = insert_canonical_creature_map_object_on_map_like_cpp(&canonical, 0, 0, candidate);
    assert!(
        refused.is_none(),
        "a competing retired pool must be refused, never reconciled into the canonical object"
    );

    let stored = canonical_creature_like_cpp(&canonical, guid).expect("canonical object");
    assert!(
        stored
            .loot_authority_like_cpp()
            .shares_storage_like_cpp(&admitted.loot_authority)
    );
    assert_eq!(
        stored.loot_authority_like_cpp().stamp_like_cpp(),
        canonical_stamp_before,
        "a refused candidate must not mutate the canonical lifetime"
    );
    assert_eq!(
        stored.loot_authority_like_cpp().lifecycle_like_cpp(),
        wow_loot::OwnedLootAuthorityLifecycle::Active
    );
    assert_eq!(
        stored
            .loot_authority_like_cpp()
            .shared_snapshot_like_cpp()
            .expect("the canonical pool stays openable")
            .loot
            .coins,
        33
    );
    assert_eq!(
        candidate_authority.lifecycle_like_cpp(),
        wow_loot::OwnedLootAuthorityLifecycle::Retired,
        "the refused candidate keeps its own untouched allocation"
    );
}
