// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use std::sync::atomic::{AtomicUsize, Ordering};

use super::driver::drive_boss_encounter_events_like_cpp;
use super::*;
use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
use wow_entities::{Creature, MapObjectRecord};
use wow_map::MapManager;
use wow_persistence::{
    InstanceLockPersistenceLoadOutcomeLikeCpp, InstanceLockPersistenceOutcomeLikeCpp,
    InstanceLockPersistencePlanLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world_creature::SmartScriptInstanceDataEventLikeCpp;
use wow_world_instances::{
    INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP, NPC_LOKEN_LIKE_CPP, instance_script_clear_like_cpp,
    instance_script_completed_encounters_mask_like_cpp,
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
    loken
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(NPC_LOKEN_LIKE_CPP);
    loken
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .expect("map");
    loken.unit_mut().set_max_health(1_000);
    loken.unit_mut().set_health(500);
    loken.set_faction(14);
    loken.unit_mut().set_attacking(Some(target_guid));

    let mut target = Creature::new(false);
    target
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(target_guid);
    target.unit_mut().world_mut().object_mut().set_entry(1001);
    target
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .expect("map");
    target.unit_mut().set_max_health(500);
    target.unit_mut().set_health(500);

    let entry = raw_manager.create_world_map(u32::from(map_id), instance_id);
    entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec"))
        .expect("add");
    entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(target).expect("rec"))
        .expect("add");
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));
    let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
    let key = (map_id, instance_id, loken_guid);

    // Engage auto-registers blueprint; duplicate engage while active is ignored.
    let s_eng = drive_boss_encounter_events_like_cpp(
        &manager,
        &registry,
        &[key],
        &[],
        &[],
        &[key],
        1_000,
        false,
    );
    assert_eq!((s_eng.engaged, s_eng.ticked), (1, 0));
    let s_dup = drive_boss_encounter_events_like_cpp(
        &manager,
        &registry,
        &[key],
        &[],
        &[],
        &[key],
        1_000,
        false,
    );
    assert_eq!((s_dup.engaged, s_dup.ticked), (0, 1));

    // Evade clears encounter without marking Done.
    let s_evade = drive_boss_encounter_events_like_cpp(
        &manager,
        &registry,
        &[],
        &[key],
        &[],
        &[key],
        1_000,
        false,
    );
    assert_eq!((s_evade.evaded, s_evade.ticked), (1, 0));
    assert_eq!(
        instance_script_completed_encounters_mask_like_cpp(map_id, instance_id),
        0
    );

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
    let catalogs =
        CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(Arc::new(spells));
    let (deliveries, casts) = collect_boss_encounter_action_deliveries_like_cpp(
        &catalogs,
        &manager,
        &registry,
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
    let _ =
        drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[], 0, false);
    let s_die = drive_boss_encounter_events_like_cpp(
        &manager,
        &registry,
        &[],
        &[],
        &[key, key],
        &[],
        0,
        false,
    );
    assert_eq!(s_die.died, 1);
    assert_eq!(s_die.maps_to_persist, vec![(map_id, instance_id)]);
    assert_eq!(
        instance_script_completed_encounters_mask_like_cpp(map_id, instance_id),
        1 << 3
    );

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
    loken
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(NPC_LOKEN_LIKE_CPP);
    loken
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .expect("map");
    loken.unit_mut().set_max_health(1_000);
    loken.unit_mut().set_health(1_000);
    loken.set_faction(14);
    loken.unit_mut().set_attacking(Some(victim_guid));

    let mut trash = Creature::new(false);
    trash.unit_mut().world_mut().object_mut().create(trash_guid);
    trash.unit_mut().world_mut().object_mut().set_entry(1001);
    trash
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .expect("map");

    let map_entry = raw_manager.create_world_map(u32::from(map_id), instance_id);
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec"))
        .expect("add");
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(trash).expect("rec"))
        .expect("add");
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));

    // 1. SummonCreature spawns `count` adds inheriting faction and attacking boss victim;
    //    TriggerGameEvent & EnterPhase consume cleanly without spawning or delivering.
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let (deliveries, casts) = collect_boss_encounter_action_deliveries_like_cpp(
        &catalogs,
        &manager,
        &Mutex::new(ActiveBossEncounterRegistryLikeCpp::new()),
        &Vec::new,
        None,
        vec![
            (
                map_id,
                instance_id,
                loken_guid,
                BossEncounterActionLikeCpp::SummonCreature {
                    entry: 99_901,
                    count: 2,
                },
            ),
            (
                map_id,
                instance_id,
                loken_guid,
                BossEncounterActionLikeCpp::TriggerGameEvent { event_id: 10_286 },
            ),
            (
                map_id,
                instance_id,
                loken_guid,
                BossEncounterActionLikeCpp::EnterPhase { phase: 2 },
            ),
        ],
    );
    assert!(deliveries.is_empty());
    assert_eq!(casts, 0);
    {
        let guard = manager.lock().unwrap();
        let map = guard
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map();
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
    let s_trash = drive_boss_encounter_events_like_cpp(
        &manager,
        &registry,
        &[],
        &[],
        &[trash_key],
        &[],
        0,
        false,
    );
    assert_eq!(s_trash.died, 0);
    assert!(s_trash.maps_to_persist.is_empty());
    assert!(registry.lock().unwrap().is_empty());

    // 3. One-shot kill on unengaged boss engages-and-dies in one pass, persists once, and clears registry.
    let boss_key = (map_id, instance_id, loken_guid);
    let s_one_shot = drive_boss_encounter_events_like_cpp(
        &manager,
        &registry,
        &[],
        &[],
        &[boss_key],
        &[],
        0,
        false,
    );
    assert_eq!(s_one_shot.died, 1);
    assert_eq!(s_one_shot.maps_to_persist, vec![(map_id, instance_id)]);
    assert_eq!(
        instance_script_completed_encounters_mask_like_cpp(map_id, instance_id),
        1 << 3
    );
    assert!(registry.lock().unwrap().is_empty());

    // 4. Duplicate one-shot death on already-Done boss does not emit duplicate persistence.
    let s_again = drive_boss_encounter_events_like_cpp(
        &manager,
        &registry,
        &[],
        &[],
        &[boss_key],
        &[],
        0,
        false,
    );
    assert_eq!(s_again.died, 1);
    assert!(s_again.maps_to_persist.is_empty());
    assert!(registry.lock().unwrap().is_empty());

    instance_script_clear_like_cpp(map_id, instance_id);
}

#[test]
fn boss_encounter_dispatch_despawns_summons_on_evade_and_death_and_triggers_timed_criteria() {
    use wow_entities::Player;
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_instances::{
        CRITERIA_FAIL_EVENT_SEND_EVENT_LIKE_CPP, CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
        instance_script_player_timed_criteria_remaining_ms_like_cpp,
        instance_script_triggered_events_like_cpp,
    };

    let map_id = INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP;
    let instance_id = 60_280;
    let loken_guid = ObjectGuid::create_creature_like_cpp(1, map_id, NPC_LOKEN_LIKE_CPP, 20);
    let player_guid = ObjectGuid::create_player(1, 701);
    instance_script_clear_like_cpp(map_id, instance_id);

    let mut raw_manager = MapManager::new(300_000, 10);
    let mut loken = Creature::new(false);
    loken.unit_mut().world_mut().object_mut().create(loken_guid);
    loken
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(NPC_LOKEN_LIKE_CPP);
    loken
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .expect("map");
    loken.unit_mut().set_max_health(1_000);
    loken.unit_mut().set_health(1_000);
    loken.unit_mut().set_attacking(Some(player_guid));

    let mut player = Player::new(Some(1), false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
    player
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .expect("map");

    let map_entry = raw_manager.create_world_map(u32::from(map_id), instance_id);
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(loken).expect("rec"))
        .expect("add");
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).expect("rec"))
        .expect("add");
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_manager));
    let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
    let key = (map_id, instance_id, loken_guid);

    // Build a CriteriaTreeCatalog with one timed criteria started by Patchwerk's event 10286
    // (180s) and one failed by event 10286 (started earlier by 10285).
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 7_264,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1_118,
        start_event: CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
        start_asset: 10_286,
        start_timer_secs: 180,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: true,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 7_265,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1_118,
        start_event: CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
        start_asset: 10_285,
        start_timer_secs: 60,
        fail_event: CRITERIA_FAIL_EVENT_SEND_EVENT_LIKE_CPP,
        fail_asset: 10_286,
        reset_on_start: true,
    });
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));

    let count_adds = || -> usize {
        let guard = manager.lock().unwrap();
        let map = guard
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map();
        map.nearby_cell_guids_like_cpp(0.0, 0.0, 10.0)
            .grid
            .creatures
            .iter()
            .filter_map(|&g| map.get_typed_creature(g))
            .filter(|c| c.entry() == 99_902)
            .count()
    };

    // 1. Engage, summon 2 adds, trigger 10285 then 10286 -> 7265 fails, 7264 starts at 180_000 ms.
    let _ =
        drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[], 0, false);
    let _ = collect_boss_encounter_action_deliveries_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &Vec::new,
        None,
        vec![
            (
                map_id,
                instance_id,
                loken_guid,
                BossEncounterActionLikeCpp::SummonCreature {
                    entry: 99_902,
                    count: 2,
                },
            ),
            (
                map_id,
                instance_id,
                loken_guid,
                BossEncounterActionLikeCpp::TriggerGameEvent { event_id: 10_285 },
            ),
            (
                map_id,
                instance_id,
                loken_guid,
                BossEncounterActionLikeCpp::TriggerGameEvent { event_id: 10_286 },
            ),
        ],
    );
    assert_eq!(count_adds(), 2);
    assert_eq!(
        instance_script_triggered_events_like_cpp(map_id, instance_id),
        vec![(10_285, None), (10_286, None)]
    );
    assert_eq!(
        instance_script_player_timed_criteria_remaining_ms_like_cpp(
            map_id,
            instance_id,
            player_guid,
            7_265
        ),
        None
    );
    assert_eq!(
        instance_script_player_timed_criteria_remaining_ms_like_cpp(
            map_id,
            instance_id,
            player_guid,
            7_264
        ),
        Some(180_000)
    );

    // 2. Evade removes both tracked summons from Map (`BossAI::_Reset`).
    let s_evade =
        drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[key], &[], &[], 0, false);
    assert_eq!(s_evade.evaded, 1);
    assert_eq!(count_adds(), 0);

    // 3. Re-engage, summon 1 add, then die -> death also removes tracked summon (`BossAI::_JustDied`).
    let _ =
        drive_boss_encounter_events_like_cpp(&manager, &registry, &[key], &[], &[], &[], 0, false);
    let _ = collect_boss_encounter_action_deliveries_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &Vec::new,
        None,
        vec![(
            map_id,
            instance_id,
            loken_guid,
            BossEncounterActionLikeCpp::SummonCreature {
                entry: 99_902,
                count: 1,
            },
        )],
    );
    assert_eq!(count_adds(), 1);
    let s_die =
        drive_boss_encounter_events_like_cpp(&manager, &registry, &[], &[], &[key], &[], 0, false);
    assert_eq!(s_die.died, 1);
    assert_eq!(count_adds(), 0);

    // 4. SmartAI TriggerGameEvent drained via post-lifecycle hook even when boss actions are empty.
    let other_player = ObjectGuid::create_player(1, 88);
    let mut smart = wow_world_creature::SmartScriptTickSummaryLikeCpp::default();
    smart
        .triggered_game_events
        .push(wow_world_creature::SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 10_286,
            source_guid: Some(other_player),
            target_guid: Some(loken_guid),
        });
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    let scans = std::sync::atomic::AtomicUsize::new(0);
    let counting_snapshot = || {
        scans.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Vec::new()
    };
    let mut dirty = Vec::new();
    let _ = hook(
        &catalogs,
        &manager,
        &counting_snapshot,
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    assert_eq!(scans.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(
        instance_script_player_timed_criteria_remaining_ms_like_cpp(
            map_id,
            instance_id,
            other_player,
            7_264
        ),
        Some(180_000)
    );
    assert!(
        instance_script_triggered_events_like_cpp(map_id, instance_id)
            .contains(&(10_286, Some(other_player)))
    );

    // 5. Quiet tick with no expiration does not scan recipients; expiration tick clears and scans once.
    let _ = hook(
        &catalogs,
        &manager,
        &counting_snapshot,
        &|_| None,
        None,
        1_000,
        None,
        &mut dirty,
    );
    assert_eq!(scans.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(
        instance_script_player_timed_criteria_remaining_ms_like_cpp(
            map_id,
            instance_id,
            other_player,
            7_264
        ),
        Some(179_000)
    );
    let _ = hook(
        &catalogs,
        &manager,
        &counting_snapshot,
        &|_| None,
        None,
        179_000,
        None,
        &mut dirty,
    );
    assert_eq!(scans.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(
        instance_script_player_timed_criteria_remaining_ms_like_cpp(
            map_id,
            instance_id,
            other_player,
            7_264
        ),
        None
    );

    // 6. SmartAI `instance_data_events` (`SetInstData`, skipping `guid.is_some()`) and `pending_casts` drain cleanly.
    let caster_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 99_910, 501);
    let victim_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 99_911, 502);
    {
        let mut g = manager.lock().unwrap();
        let m = g
            .find_map_mut(u32::from(map_id), instance_id)
            .unwrap()
            .map_mut();
        for (cg, entry, hp) in [(caster_guid, 99_910, 500), (victim_guid, 99_911, 300)] {
            let mut c = wow_entities::Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(cg);
            c.unit_mut().world_mut().object_mut().set_entry(entry);
            c.unit_mut()
                .world_mut()
                .set_map(u32::from(map_id), instance_id)
                .unwrap();
            c.unit_mut().set_max_health(hp);
            c.unit_mut().set_health(hp);
            m.add_map_object_record_to_map_like_cpp(
                wow_entities::MapObjectRecord::new_creature(c).unwrap(),
            )
            .unwrap();
        }
    }
    let mut spells = wow_data::SpellStore::new();
    spells.insert(
        77_001,
        wow_data::SpellInfo {
            spell_id: 77_001,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 75,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![wow_data::SpellEffectInfo {
                effect_index: 0,
                effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 75,
                ..Default::default()
            }],
        },
    );
    let catalogs_with_spells = catalogs.with_spell_store_like_cpp(Arc::new(spells));
    let mut smart2 = wow_world_creature::SmartScriptTickSummaryLikeCpp::default();
    smart2
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id,
            field: 1,
            data: 3,
            is_boss_state: true,
            guid: None,
        });
    smart2
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id,
            field: 2,
            data: 3,
            is_boss_state: true,
            guid: Some(loken_guid),
        });
    smart2.pending_casts.push(SmartScriptPendingCastLikeCpp {
        map_id,
        instance_id,
        caster_guid,
        spell_id: 77_001,
        cast_flags: 0,
        self_cast: false,
        invoker_cast: true,
        invoker_guid: Some(victim_guid),
    });
    let _ = hook(
        &catalogs_with_spells,
        &manager,
        &counting_snapshot,
        &|_| None,
        None,
        0,
        Some(&smart2),
        &mut dirty,
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_creature(victim_guid)
            .unwrap()
            .unit()
            .data()
            .health,
        225
    );
    let mask = wow_world_instances::instance_script_completed_encounters_mask_like_cpp(
        map_id,
        instance_id,
    );
    assert_ne!(mask & (1 << 1), 0);
    assert_eq!(mask & (1 << 2), 0);
    assert_eq!(
        wow_world_instances::instance_script_get_guid_data_like_cpp(map_id, instance_id, 2),
        Some(loken_guid)
    );

    instance_script_clear_like_cpp(map_id, instance_id);
}
