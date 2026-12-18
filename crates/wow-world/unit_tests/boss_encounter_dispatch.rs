// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
use wow_entities::{Creature, MapObjectRecord};
use wow_map::MapManager;
use wow_persistence::{
    InstanceLockPersistenceLoadOutcomeLikeCpp, InstanceLockPersistenceOutcomeLikeCpp,
    InstanceLockPersistencePlanLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world_instances::{
    INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP, NPC_LOKEN_LIKE_CPP,
    instance_script_clear_like_cpp, instance_script_completed_encounters_mask_like_cpp,
};

struct CountingPort(AtomicUsize);
impl InstanceLockPersistencePortLikeCpp for CountingPort {
    fn load_all_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceLoadOutcomeLikeCpp> {
        Box::pin(async {
            InstanceLockPersistenceLoadOutcomeLikeCpp::Loaded {
                shared_rows: Vec::new(),
                character_rows: Vec::new(),
            }
        })
    }
    fn commit_plan_like_cpp<'a>(
        &'a self,
        _plan: InstanceLockPersistencePlanLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceOutcomeLikeCpp> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { InstanceLockPersistenceOutcomeLikeCpp::Committed })
    }
}

#[tokio::test]
async fn boss_encounter_dispatch_drives_lifecycle_dedup_save_and_cast_delivery() {
    let map_id = INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP;
    let instance_id = 60_278;
    let loken_guid = ObjectGuid::create_creature_like_cpp(1, map_id, NPC_LOKEN_LIKE_CPP, 1);
    let target_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 1001, 2);
    instance_script_clear_like_cpp(map_id, instance_id);

    let mut raw_manager = MapManager::new(300_000, 10);
    let mut loken = Creature::new(false);
    loken.unit_mut().world_mut().object_mut().create(loken_guid);
    loken.unit_mut().world_mut().object_mut().set_entry(NPC_LOKEN_LIKE_CPP);
    loken.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");
    loken.unit_mut().set_max_health(1_000);
    loken.unit_mut().set_health(500);
    loken.set_faction(14);
    loken.unit_mut().set_attacking(Some(target_guid));

    let mut target = Creature::new(false);
    target.unit_mut().world_mut().object_mut().create(target_guid);
    target.unit_mut().world_mut().object_mut().set_entry(1001);
    target.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");
    target.unit_mut().set_max_health(500);
    target.unit_mut().set_health(500);

    let entry = raw_manager.create_world_map(u32::from(map_id), instance_id);
    entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec")).expect("add");
    entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(target).expect("rec")).expect("add");
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));
    let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
    let key = (map_id, instance_id, loken_guid);

    // Engage auto-registers blueprint; duplicate engage while active is ignored.
    let s_eng = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[key], 1_000, false);
    assert_eq!((s_eng.engaged, s_eng.ticked), (1, 0));
    let s_dup = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[key], 1_000, false);
    assert_eq!((s_dup.engaged, s_dup.ticked), (0, 1));

    // Evade clears encounter without marking Done.
    let s_evade = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[key], &[], &[key], 1_000, false);
    assert_eq!((s_evade.evaded, s_evade.ticked), (1, 0));
    assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 0);

    // Deliver queued CastSpell against current victim using catalogs.spell_store.
    let mut spells = wow_data::SpellStore::new();
    spells.insert(
        52_921,
        wow_data::SpellInfo {
            spell_id: 52_921,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 120,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 120,
                ..Default::default()
            }],
        },
    );
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(Arc::new(spells));
    let (deliveries, casts) = collect_boss_encounter_action_deliveries_like_cpp(
        &catalogs,
        &manager,
        &Vec::new,
        None,
        vec![(
            map_id,
            instance_id,
            loken_guid,
            BossEncounterActionLikeCpp::CastSpell {
                spell_id: 52_921,
                target: BossSpellTargetLikeCpp::CurrentVictim,
                triggered: false,
            },
        )],
    );
    assert!(deliveries.is_empty());
    assert_eq!(casts, 1);
    let remaining_hp = manager
        .lock()
        .unwrap()
        .find_map(u32::from(map_id), instance_id)
        .unwrap()
        .map()
        .get_typed_creature(target_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(remaining_hp, 380);

    // Re-engage then die -> deduplicated async SaveToDB runs once and skips instance_id 0.
    let _ = drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[], 0, false);
    let s_die = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[key, key], &[], 0, false);
    assert_eq!(s_die.died, 1);
    assert_eq!(s_die.maps_to_persist, vec![(map_id, instance_id)]);
    assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 1 << 3);

    let port = CountingPort(AtomicUsize::new(0));
    let saved = persist_newly_done_maps_like_cpp(
        &[(map_id, 0), (map_id, instance_id), (map_id, instance_id)],
        &port,
    )
    .await;
    assert_eq!(saved, 1);
    assert_eq!(port.0.load(Ordering::SeqCst), 1);

    instance_script_clear_like_cpp(map_id, instance_id);
}

#[test]
fn boss_encounter_dispatch_summons_adds_and_completes_oneshot_unengaged_boss_kills() {
    let map_id = INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP;
    let instance_id = 60_279;
    let loken_guid = ObjectGuid::create_creature_like_cpp(1, map_id, NPC_LOKEN_LIKE_CPP, 10);
    let trash_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 1001, 11);
    let victim_guid = ObjectGuid::create_player(1, 500);
    instance_script_clear_like_cpp(map_id, instance_id);

    let mut raw_manager = MapManager::new(300_000, 10);
    let mut loken = Creature::new(false);
    loken.unit_mut().world_mut().object_mut().create(loken_guid);
    loken.unit_mut().world_mut().object_mut().set_entry(NPC_LOKEN_LIKE_CPP);
    loken.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");
    loken.set_faction(14);
    loken.unit_mut().set_attacking(Some(victim_guid));

    let mut trash = Creature::new(false);
    trash.unit_mut().world_mut().object_mut().create(trash_guid);
    trash.unit_mut().world_mut().object_mut().set_entry(1001);
    trash.unit_mut().world_mut().set_map(u32::from(map_id), instance_id).expect("map");

    let map_entry = raw_manager.create_world_map(u32::from(map_id), instance_id);
    map_entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec")).expect("add");
    map_entry.map_mut().add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(trash).expect("rec")).expect("add");
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));

    // 1. SummonCreature spawns `count` adds inheriting faction and attacking boss victim;
    //    TriggerGameEvent & EnterPhase consume cleanly without spawning or delivering.
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let (deliveries, casts) = collect_boss_encounter_action_deliveries_like_cpp(
        &catalogs,
        &manager,
        &Vec::new,
        None,
        vec![
            (map_id, instance_id, loken_guid, BossEncounterActionLikeCpp::SummonCreature { entry: 99_901, count: 2 }),
            (map_id, instance_id, loken_guid, BossEncounterActionLikeCpp::TriggerGameEvent { event_id: 10_286 }),
            (map_id, instance_id, loken_guid, BossEncounterActionLikeCpp::EnterPhase { phase: 2 }),
        ],
    );
    assert!(deliveries.is_empty());
    assert_eq!(casts, 0);
    {
        let guard = manager.lock().unwrap();
        let map = guard.find_map(u32::from(map_id), instance_id).unwrap().map();
        let nearby = map.nearby_cell_guids_like_cpp(0.0, 0.0, 10.0);
        let adds: Vec<_> = nearby
            .grid
            .creatures
            .iter()
            .filter_map(|&g| map.get_typed_creature(g))
            .filter(|c| c.entry() == 99_901)
            .collect();
        assert_eq!(adds.len(), 2);
        for add in adds {
            assert_eq!(add.faction(), 14);
            assert_eq!(add.unit().attacking(), Some(victim_guid));
        }
    }

    // 2. One-shot kill on unengaged non-boss leaves registry empty and persists nothing.
    let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
    let trash_key = (map_id, instance_id, trash_guid);
    let s_trash = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[trash_key], &[], 0, false);
    assert_eq!(s_trash.died, 0);
    assert!(s_trash.maps_to_persist.is_empty());
    assert!(registry.lock().unwrap().is_empty());

    // 3. One-shot kill on unengaged boss engages-and-dies in one pass, persists once, and clears registry.
    let boss_key = (map_id, instance_id, loken_guid);
    let s_one_shot = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[boss_key], &[], 0, false);
    assert_eq!(s_one_shot.died, 1);
    assert_eq!(s_one_shot.maps_to_persist, vec![(map_id, instance_id)]);
    assert_eq!(instance_script_completed_encounters_mask_like_cpp(map_id, instance_id), 1 << 3);
    assert!(registry.lock().unwrap().is_empty());

    // 4. Duplicate one-shot death on already-Done boss does not emit duplicate persistence.
    let s_again = drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[boss_key], &[], 0, false);
    assert_eq!(s_again.died, 1);
    assert!(s_again.maps_to_persist.is_empty());
    assert!(registry.lock().unwrap().is_empty());

    instance_script_clear_like_cpp(map_id, instance_id);
}
