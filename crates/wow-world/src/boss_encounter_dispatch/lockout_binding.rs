// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Heroic/Raid boss-kill lockout binding (`InstanceMap::UpdateInstanceLock`, `Map.cpp:3070-3118`)
//! and LFG completion reward client packet builders (`SetCurrency`, `ItemPushResult`, `LogXpGain`),
//! kept in a dedicated submodule of `boss_encounter_dispatch` so `deliveries.rs` stays compact.

use wow_core::ObjectGuid;
use wow_data::DungeonEncounterStore;
use wow_instances::{InstanceLockUpdateEvent, ResetSchedule};
use wow_packet::ServerPacket;
use wow_packet::packets::instance::BossKill;
use wow_packet::packets::item::{ItemInstance, ItemPushResult, ItemPushResultDisplayType};
use wow_packet::packets::misc::{LogXpGain, SetCurrency};
use wow_persistence::InstanceLockPersistencePlanLikeCpp;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_creature::CreatureTextDeliveryLikeCpp;
use wow_world_instances::{
    LfgDungeonRewardPayoutLikeCpp, instance_script_sync_encounter_bits_like_cpp,
    map_db2_entries_downscaled_from_stores_like_cpp,
};

use super::BossEncounterLockContextLikeCpp;

/// C++ `CurrencyGainSource::QuestReward = 2` (`SharedDefines.h`).
const CURRENCY_GAIN_SOURCE_QUEST_REWARD_LIKE_CPP: i32 = 2;

/// Outcome of binding eligible non-GM players on a Heroic dungeon or Raid map to
/// `InstanceLockMgr` on boss completion (`Map.cpp:3070-3118`).
#[derive(Debug, Default)]
pub(crate) struct BossKillLockBindOutcomeLikeCpp {
    pub bound_players: Vec<ObjectGuid>,
    pub newly_bound_players: Vec<ObjectGuid>,
    pub completed_encounter_bit: Option<u32>,
    pub persistence_plan: InstanceLockPersistencePlanLikeCpp,
}

/// C++ `InstanceMap::UpdateInstanceLock(UpdateBossStateSaveDataEvent)` (`Map.cpp:3070-3118`):
/// 1. Resolves `DungeonEncounter.db2` `Bit` (`1u32 << encounter.bit`, NOT sequential boss index).
/// 2. Synchronizes `INSTANCE_SCRIPT_REGISTRY` encounter bits and snapshots save data + mask.
/// 3. Checks `MapDb2Entries::has_reset_schedule()` (Heroic dungeons & Raids bind; Normal 5-man
///    dungeons with `ResetInterval::Anytime` do not).
/// 4. Snapshots non-GM players on `(map_id, instance_id)` under one short `MapManager` lock
///    (`if (player->IsGameMaster()) continue;`, `Map.cpp:3088`).
/// 5. Acquires `instance_lock_mgr.write()` strictly outside `MapManager` and `INSTANCE_SCRIPT_REGISTRY`,
///    binds each eligible non-GM player, updates shared lock data for instance-ID-bound maps, and
///    returns the DB persistence plan (`character_instance_lock` + `instance`).
pub(crate) fn bind_instance_locks_on_boss_kill_like_cpp(
    manager: &SharedCanonicalMapManager,
    lock_ctx: &BossEncounterLockContextLikeCpp,
    map_id: u16,
    instance_id: u32,
    difficulty_id: wow_map::Difficulty,
    enc_id: u32,
    now_secs: u64,
) -> BossKillLockBindOutcomeLikeCpp {
    let mut outcome = BossKillLockBindOutcomeLikeCpp::default();
    if instance_id == 0 || enc_id == 0 {
        return outcome;
    }

    let encounter = lock_ctx.dungeon_encounter_store.get(enc_id);
    let bit = encounter.and_then(|e| u32::try_from(e.bit).ok().filter(|&b| b < 32));
    outcome.completed_encounter_bit = bit;

    let (save_data, script_mask) = instance_script_sync_encounter_bits_like_cpp(
        map_id,
        instance_id,
        difficulty_id,
        &lock_ctx.dungeon_encounter_store,
    )
    .unwrap_or_default();

    let Some(entries) = map_db2_entries_downscaled_from_stores_like_cpp(
        &lock_ctx.map_store,
        &lock_ctx.map_difficulty_store,
        &lock_ctx.difficulty_store,
        u32::from(map_id),
        difficulty_id,
    ) else {
        return outcome;
    };
    if !entries.has_reset_schedule() {
        return outcome;
    }

    // Snapshot eligible non-GM players under one short `MapManager` lock (`Map.cpp:3088`).
    let non_gm_players: Vec<ObjectGuid> = manager
        .lock()
        .ok()
        .and_then(|map_guard| {
            let entry = map_guard.find_map(u32::from(map_id), instance_id)?;
            Some(
                entry
                    .map()
                    .typed_combat_unit_guids_like_cpp()
                    .into_iter()
                    .filter(|&guid| {
                        guid.is_player()
                            && entry
                                .map()
                                .get_typed_player(guid)
                                .is_some_and(|p| !p.is_game_master_like_cpp())
                    })
                    .collect(),
            )
        })
        .unwrap_or_default();

    let instance_mask = script_mask | bit.map_or(0, |b| 1u32 << b);
    let Ok(mut lock_mgr) = lock_ctx.instance_lock_mgr.write() else {
        return outcome;
    };

    let schedule = ResetSchedule::default();
    for player_guid in non_gm_players {
        let is_new_lock = lock_mgr
            .find_active_instance_lock_at(player_guid, &entries, now_secs)
            .is_none_or(|lock| lock.is_new || lock.is_expired_at(now_secs));
        let event = InstanceLockUpdateEvent {
            instance_id,
            new_data: save_data.clone(),
            instance_completed_encounters_mask: instance_mask,
            completed_encounter_bit: bit.and_then(|b| u8::try_from(b).ok()),
            entrance_world_safe_loc_id: None,
        };
        if lock_mgr
            .update_instance_lock_for_player_with_persistence_at(
                &mut outcome.persistence_plan,
                player_guid,
                &entries,
                event,
                schedule,
                now_secs,
            )
            .is_some()
        {
            outcome.bound_players.push(player_guid);
            if is_new_lock {
                outcome.newly_bound_players.push(player_guid);
            }
        }
    }

    if entries.is_instance_id_bound() {
        let shared_event = InstanceLockUpdateEvent {
            instance_id,
            new_data: save_data,
            instance_completed_encounters_mask: instance_mask,
            completed_encounter_bit: bit.and_then(|b| u8::try_from(b).ok()),
            entrance_world_safe_loc_id: None,
        };
        let _ = lock_mgr.update_shared_instance_lock_with_persistence(
            &mut outcome.persistence_plan,
            shared_event,
        );
    }

    outcome
}

/// Resolve the primary `DungeonEncounter.ID` matching `difficulty_id` from a boss's 4-slot array.
pub(crate) fn select_primary_dungeon_encounter_id_like_cpp(
    enc_ids: [u32; 4],
    difficulty_id: u32,
    store: Option<&DungeonEncounterStore>,
) -> u32 {
    if let Some(store) = store
        && let Some(matched) = enc_ids.iter().copied().find(|&id| {
            id != 0
                && store.get(id).is_some_and(|e| {
                    e.difficulty_id == 0 || e.difficulty_id == difficulty_id as i32
                })
        })
    {
        return matched;
    }
    enc_ids.iter().copied().find(|&id| id != 0).unwrap_or(0)
}

/// Encode `SMSG_BOSS_KILL` (`0x2951`, `InstanceScript.cpp:855-861`, `CONNECTION_TYPE_INSTANCE`)
/// for every online in-world player on `(map_id, instance_id)` regardless of achievement awards.
pub(crate) fn push_boss_kill_deliveries_like_cpp(
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    completed: &[(u16, u32, u32)],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    for &(map_id, instance_id, dungeon_encounter_id) in completed {
        if instance_id == 0 || dungeon_encounter_id == 0 {
            continue;
        }
        let bytes = BossKill {
            dungeon_encounter_id,
        }
        .to_bytes();
        for r in recipients {
            if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: r.guid,
                    registration: r.registration,
                    packet_bytes: bytes.clone(),
                    realm: false,
                });
            }
        }
    }
}

/// Build client notification packets (`SMSG_SET_CURRENCY`, `SMSG_ITEM_PUSH_RESULT`,
/// `SMSG_LOG_XP_GAIN`) for non-money LFG completion rewards granted to canonical `Player` state.
pub(crate) fn collect_lfg_reward_grant_packets_like_cpp(
    payouts: &[LfgDungeonRewardPayoutLikeCpp],
    realm_packets: &mut Vec<(ObjectGuid, Vec<u8>)>,
    instance_packets: &mut Vec<(ObjectGuid, Vec<u8>)>,
) {
    for payout in payouts {
        for grant in &payout.granted_currencies {
            let pkt = SetCurrency {
                type_id: grant.currency_id as i32,
                quantity: grant.total_quantity.min(i32::MAX as u32) as i32,
                flags: 0,
                weekly_quantity: Some(grant.weekly_quantity.min(i32::MAX as u32) as i32),
                tracked_quantity: Some(grant.tracked_quantity.min(i32::MAX as u32) as i32),
                max_quantity: None,
                total_earned: Some(grant.earned_quantity.min(i32::MAX as u32) as i32),
                suppress_chat_log: false,
                quantity_change: Some(grant.amount.min(i32::MAX as u32) as i32),
                quantity_gain_source: Some(CURRENCY_GAIN_SOURCE_QUEST_REWARD_LIKE_CPP),
                quantity_lost_source: None,
                first_craft_operation_id: None,
                next_recharge_time: None,
                recharge_cycle_start_time: None,
                overflown_currency_id: None,
            };
            realm_packets.push((payout.player_guid, pkt.to_bytes()));
        }
        for item in &payout.granted_items {
            let pkt = ItemPushResult {
                player_guid: payout.player_guid,
                slot: item.bag,
                slot_in_bag: item.slot_in_bag,
                item: ItemInstance {
                    item_id: item.item_id as i32,
                    ..ItemInstance::default()
                },
                quantity: item.quantity.min(i32::MAX as u32) as i32,
                quantity_in_inventory: item.quantity_in_inventory.min(i32::MAX as u32) as i32,
                item_guid: item.item_guid,
                pushed: true,
                display_text: ItemPushResultDisplayType::Normal,
                created: false,
                ..ItemPushResult::default()
            };
            realm_packets.push((payout.player_guid, pkt.to_bytes()));
        }
        if payout.reward_xp > 0 && payout.xp_applied {
            let xp_i32 = payout.reward_xp.min(i32::MAX as u32) as i32;
            let pkt = LogXpGain {
                victim: ObjectGuid::EMPTY,
                original: xp_i32,
                reason: 1,
                amount: xp_i32,
                group_bonus: 1.0,
            };
            instance_packets.push((payout.player_guid, pkt.to_bytes()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, RwLock};

    use wow_data::{
        DifficultyEntry, DifficultyStore, DungeonEncounterEntry, DungeonEncounterStore,
        MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
    };
    use wow_entities::{Creature, GameObject, GoState, MapObjectRecord, Player};
    use wow_instances::InstanceLockMgr;
    use wow_map::{ManagedMapKind, MapManager};
    use wow_persistence::{
        InstanceLockPersistenceLoadOutcomeLikeCpp, InstanceLockPersistenceMutationLikeCpp,
        InstanceLockPersistenceOutcomeLikeCpp, InstanceLockPersistencePlanLikeCpp,
        InstanceLockPersistencePortLikeCpp, PersistenceFutureLikeCpp,
    };
    use wow_world_instances::{
        ActiveBossEncounterRegistryLikeCpp, EncounterStateLikeCpp,
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
        NPC_LORD_MARROWGAR_LIKE_CPP, instance_script_clear_like_cpp,
        instance_script_register_for_map_like_cpp, instance_script_set_boss_state_like_cpp,
        player_is_locked_to_dungeon_encounter_with_stores_like_cpp,
        push_pending_instance_lock_persistence_plan_like_cpp,
    };

    use super::*;
    use crate::boss_encounter_dispatch::driver::{
        drive_boss_encounter_events_like_cpp, persist_newly_done_maps_like_cpp,
    };

    struct RecordingLockPort {
        commits: AtomicUsize,
        plans: Mutex<Vec<InstanceLockPersistencePlanLikeCpp>>,
    }

    impl InstanceLockPersistencePortLikeCpp for RecordingLockPort {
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
            plan: InstanceLockPersistencePlanLikeCpp,
        ) -> PersistenceFutureLikeCpp<'a, InstanceLockPersistenceOutcomeLikeCpp> {
            self.commits.fetch_add(1, Ordering::SeqCst);
            self.plans.lock().unwrap().push(plan);
            Box::pin(async { InstanceLockPersistenceOutcomeLikeCpp::Committed })
        }
    }

    #[tokio::test]
    async fn heroic_boss_kill_binds_non_gm_only_with_encounter_bit_and_persists_plan() {
        let map_id = INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP;
        let inst_id = 57_477;
        let enc_id = 2026;
        let enc_bit: i8 = 5; // intentionally != boss_id (0) to verify `1u32 << encounter.bit`
        instance_script_clear_like_cpp(map_id, inst_id);
        assert!(instance_script_register_for_map_like_cpp(map_id, inst_id));
        let _ = instance_script_set_boss_state_like_cpp(
            map_id,
            inst_id,
            0,
            EncounterStateLikeCpp::Done,
        );

        let non_gm_guid = ObjectGuid::create_player(1, 4101);
        let gm_guid = ObjectGuid::create_player(1, 4102);

        let mut raw_mgr = MapManager::new(300_000, 10);
        let entry = raw_mgr.create_map_entry(
            u32::from(map_id),
            inst_id,
            2,
            ManagedMapKind::Dungeon {
                has_reset_schedule: true,
            },
        );
        let mut normal_p = Player::new(Some(1), false);
        normal_p
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(non_gm_guid);
        normal_p
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), inst_id)
            .unwrap();
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(normal_p).unwrap())
            .unwrap();

        let mut gm_p = Player::new(Some(2), false);
        gm_p.unit_mut().world_mut().object_mut().create(gm_guid);
        gm_p.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), inst_id)
            .unwrap();
        gm_p.set_game_master_like_cpp(true);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(gm_p).unwrap())
            .unwrap();
        let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_mgr));

        let lock_ctx = BossEncounterLockContextLikeCpp {
            instance_lock_mgr: Arc::new(RwLock::new(InstanceLockMgr::default())),
            dungeon_encounter_store: Arc::new(DungeonEncounterStore::from_entries([
                DungeonEncounterEntry {
                    id: enc_id,
                    map_id: map_id as i16,
                    difficulty_id: 2,
                    order_index: 2,
                    bit: enc_bit,
                    flags: 0,
                    faction: -1,
                },
            ])),
            map_store: Arc::new(MapStore::from_entries([MapEntry {
                id: u32::from(map_id),
                instance_type: 1,
                expansion_id: 2,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            }])),
            map_difficulty_store: Arc::new(MapDifficultyStore::from_entries([
                MapDifficultyEntry {
                    id: 1,
                    message: String::new(),
                    map_id: u32::from(map_id),
                    difficulty_id: 2,
                    lock_id: 0,
                    reset_interval: 1, // Daily (Heroic)
                    max_players: 5,
                    flags: 0,
                },
            ])),
            difficulty_store: Arc::new(DifficultyStore::from_entries([DifficultyEntry {
                id: 2,
                instance_type: 1,
                flags: 0,
                fallback_difficulty_id: 0,
                toggle_difficulty_id: 0,
            }])),
        };

        let now_secs = 1_700_000_000u64;
        let bind_out = bind_instance_locks_on_boss_kill_like_cpp(
            &manager, &lock_ctx, map_id, inst_id, 2, enc_id, now_secs,
        );
        assert_eq!(bind_out.completed_encounter_bit, Some(5));
        assert_eq!(bind_out.bound_players, vec![non_gm_guid]);
        assert_eq!(bind_out.newly_bound_players, vec![non_gm_guid]);

        // Non-GM is now locked to encounter 2026 (`1 << 5`); GM is NOT bound!
        {
            let mgr = lock_ctx.instance_lock_mgr.read().unwrap();
            assert_eq!(
                player_is_locked_to_dungeon_encounter_with_stores_like_cpp(
                    non_gm_guid,
                    u32::from(map_id),
                    2,
                    enc_id,
                    &lock_ctx.dungeon_encounter_store,
                    &lock_ctx.map_store,
                    &lock_ctx.map_difficulty_store,
                    &lock_ctx.difficulty_store,
                    &mgr,
                    now_secs,
                ),
                Some(true)
            );
            assert_eq!(
                player_is_locked_to_dungeon_encounter_with_stores_like_cpp(
                    gm_guid,
                    u32::from(map_id),
                    2,
                    enc_id,
                    &lock_ctx.dungeon_encounter_store,
                    &lock_ctx.map_store,
                    &lock_ctx.map_difficulty_store,
                    &lock_ctx.difficulty_store,
                    &mgr,
                    now_secs,
                ),
                Some(false)
            );
        }

        // Persistence plan writes `1u32 << 5` for both character_instance_lock (non-GM only) and instance.
        assert!(bind_out.persistence_plan.mutations.iter().any(|m| matches!(
            m,
            InstanceLockPersistenceMutationLikeCpp::InsertCharacterLock {
                player_guid_counter,
                completed_encounters_mask,
                ..
            } if *player_guid_counter == non_gm_guid.counter() as u64
                && *completed_encounters_mask == (1u32 << 5)
        )));
        assert!(
            !bind_out.persistence_plan.mutations.iter().any(|m| matches!(
                m,
                InstanceLockPersistenceMutationLikeCpp::InsertCharacterLock {
                    player_guid_counter,
                    ..
                } if *player_guid_counter == gm_guid.counter() as u64
            ))
        );
        assert!(bind_out.persistence_plan.mutations.iter().any(|m| matches!(
            m,
            InstanceLockPersistenceMutationLikeCpp::InsertSharedInstance {
                completed_encounters_mask,
                ..
            } if *completed_encounters_mask == (1u32 << 5)
        )));

        // Enqueue and verify `persist_newly_done_maps_like_cpp` commits it even when `maps_to_persist` is empty.
        push_pending_instance_lock_persistence_plan_like_cpp(bind_out.persistence_plan);
        let port = RecordingLockPort {
            commits: AtomicUsize::new(0),
            plans: Mutex::new(Vec::new()),
        };
        let persisted = persist_newly_done_maps_like_cpp(&[], &port).await;
        assert!(persisted >= 1);
        assert!(port.commits.load(Ordering::SeqCst) >= 1);

        instance_script_clear_like_cpp(map_id, inst_id);
    }

    #[test]
    fn driver_registers_and_updates_boss_doors_on_engage_evade_and_death() {
        let map_id = INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP;
        let inst_id = 63_188;
        let boss_guid =
            ObjectGuid::create_creature_like_cpp(1, map_id, NPC_LORD_MARROWGAR_LIKE_CPP, 1);
        let room_door = ObjectGuid::create_gameobject_like_cpp(1, map_id, 201_857, 10);
        let exit_door = ObjectGuid::create_gameobject_like_cpp(1, map_id, 201_910, 11);
        instance_script_clear_like_cpp(map_id, inst_id);

        let mut raw_mgr = MapManager::new(300_000, 10);
        let entry = raw_mgr.create_world_map(u32::from(map_id), inst_id);
        let mut boss = Creature::new(false);
        boss.unit_mut().world_mut().object_mut().create(boss_guid);
        boss.unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(NPC_LORD_MARROWGAR_LIKE_CPP);
        boss.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), inst_id)
            .unwrap();
        boss.unit_mut().set_max_health(1_000);
        boss.unit_mut().set_health(1_000);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(boss).unwrap())
            .unwrap();
        for (guid, go_entry) in [(room_door, 201_857), (exit_door, 201_910)] {
            let mut go = GameObject::new();
            go.world_mut().object_mut().create(guid);
            go.world_mut().object_mut().set_entry(go_entry);
            go.world_mut().set_map(u32::from(map_id), inst_id).unwrap();
            entry
                .map_mut()
                .add_map_object_record_to_map_like_cpp(
                    MapObjectRecord::new_game_object(go).unwrap(),
                )
                .unwrap();
        }
        let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(raw_mgr));
        let registry = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
        let key = (map_id, inst_id, boss_guid);

        // Engage -> registers doors and closes room door (201857 = Ready), exit door stays Ready.
        let _ = drive_boss_encounter_events_like_cpp(
            &manager,
            &registry,
            &[key],
            &[],
            &[],
            &[],
            0,
            false,
        );
        {
            let g = manager.lock().unwrap();
            let m = g.find_map(u32::from(map_id), inst_id).unwrap().map();
            assert_eq!(
                m.get_typed_game_object(room_door).unwrap().data().state,
                GoState::Ready as i8
            );
            assert_eq!(
                m.get_typed_game_object(exit_door).unwrap().data().state,
                GoState::Ready as i8
            );
        }

        // Evade -> reopens room door (Active), exit door stays Ready.
        let _ = drive_boss_encounter_events_like_cpp(
            &manager,
            &registry,
            &[],
            &[key],
            &[],
            &[],
            0,
            false,
        );
        {
            let g = manager.lock().unwrap();
            let m = g.find_map(u32::from(map_id), inst_id).unwrap().map();
            assert_eq!(
                m.get_typed_game_object(room_door).unwrap().data().state,
                GoState::Active as i8
            );
            assert_eq!(
                m.get_typed_game_object(exit_door).unwrap().data().state,
                GoState::Ready as i8
            );
        }

        // Re-engage + Die -> opens exit door (201910 = Active) and room door (201857 = Active).
        let _ = drive_boss_encounter_events_like_cpp(
            &manager,
            &registry,
            &[key],
            &[],
            &[],
            &[],
            0,
            false,
        );
        let _ = drive_boss_encounter_events_like_cpp(
            &manager,
            &registry,
            &[],
            &[],
            &[key],
            &[],
            0,
            false,
        );
        {
            let g = manager.lock().unwrap();
            let m = g.find_map(u32::from(map_id), inst_id).unwrap().map();
            assert_eq!(
                m.get_typed_game_object(room_door).unwrap().data().state,
                GoState::Active as i8
            );
            assert_eq!(
                m.get_typed_game_object(exit_door).unwrap().data().state,
                GoState::Active as i8
            );
        }

        instance_script_clear_like_cpp(map_id, inst_id);
    }
}
