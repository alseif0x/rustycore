// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.150 end-to-end integration tests (`L16` / `L18` / `L24` / `#48`):
//! 1. Live `BattlegroundDataPersistencePortLikeCpp` (`character_battleground_data`) wiring
//!    across LFG entry/relog hydration/exit and BG `BattlefieldPort` accept / `BattlefieldLeave`.
//! 2. Arena `EarnPersonalArenaRating (39)` exact bracket match, non-honor Arena
//!    `DeliveredKillingBlow (56)`, and open-world honorable PvP melee kill awarding
//!    `HonorableKills (113)`, `DeliverKillingBlowToClass (52)`, `DeliverKillingBlowToRace (53)`,
//!    `PVPKillInArea (31)` via `AreaTableStore` hierarchy, and `KillPlayer (70)`.
//! 3. Live `CMSG_QUEST_GIVER_CHOOSE_REWARD` quest turn-in firing `CompleteQuest (27)`,
//!    `CompleteQuestsInZone (11)`, `CompleteDailyQuest (14)`, and `MoneyEarnedFromQuesting (62)`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wow_constants::{ClientOpcodes, DeathState};
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_ARENA, MAP_BATTLEGROUND, MAP_COMMON, MAP_INSTANCE, MapEntry, MapStore};
use wow_data::quest::{
    QUEST_FLAGS_DAILY_LIKE_CPP, QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT,
    QUEST_REWARD_CURRENCY_COUNT, QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT,
    QUEST_REWARD_REPUTATIONS_COUNT, QuestStore, QuestTemplate,
};
use wow_data::{
    AreaTableEntry, AreaTableStore, BATTLEGROUND_WS_LIKE_CPP, BattlemasterListEntry,
    BattlemasterListStore, DifficultyEntry, DifficultyStore, LFG_TYPE_DUNGEON_LIKE_CPP,
    LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp, LfgDungeonsEntry, LfgDungeonsStore,
    MAP_BATTLEGROUND_LIKE_CPP, MapDifficultyEntry, MapDifficultyStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Player, PlayerBattlegroundQueueTypeIdLikeCpp, PlayerQuestStatusRecord,
    RepresentedAuraEffectLikeCpp,
};
use wow_map::{MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::battleground_status::RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP;
use wow_persistence::{
    ArenaPetPersistenceOutcomeLikeCpp, BattlegroundDataPersistencePortLikeCpp,
    CharacterBgDataPersistRowLikeCpp, PersistenceFutureLikeCpp,
};
use wow_social::group::{GroupRegistry, PendingInvites};
use wow_world::session::directory::PlayerRegistry;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    BossEncounterPostLifecycleConfigLikeCpp, CreatureTextCatalogsLikeCpp,
    SessionHandlerCatalogsLikeCpp, SmartScriptTickSummaryLikeCpp, WorldSession,
    boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_application::hydrate_persisted_battleground_data_for_login_like_cpp;
use wow_world_core::session::mailbox::{
    ApplyPlayerMeleeResultLikeCppCommand, PlayerMeleeSwingLikeCpp, SessionCommand,
};
use wow_world_core::session::{
    CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
    CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp, SessionHubHostLikeCpp, SessionState,
};
use wow_world_creature::deliver_creature_text_packets_like_cpp;
use wow_world_instances::{
    ArenaTeamBracketLikeCpp, ArenaTeamEntryLikeCpp, ArenaTeamMemberLikeCpp, ArenaTeamRecordLikeCpp,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BgTeamLikeCpp, bg_match_clear_instance_like_cpp,
    bg_match_record_kill_like_cpp, bg_match_register_arena_player_like_cpp,
    execute_lfg_teleport_on_host_like_cpp, global_arena_team_registry_like_cpp,
    pack_battleground_queue_id_like_cpp, set_global_bg_matchmaker_testing_mode_like_cpp,
};
use wow_world_quest::QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;

const MAP_DALARAN: u32 = 571;
const MAP_NEXUS: u32 = 576;
const ARENA_MAP_NAGRAND: u16 = 559;
const QUEST_STATUS_COMPLETE: u8 = 1;

#[derive(Default)]
struct InMemoryBgDataPersistence {
    rows: Mutex<HashMap<u64, CharacterBgDataPersistRowLikeCpp>>,
}

impl BattlegroundDataPersistencePortLikeCpp for InMemoryBgDataPersistence {
    fn load_player_bg_data_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<CharacterBgDataPersistRowLikeCpp>, String>>
    {
        let row = self.rows.lock().unwrap().get(&player_guid_low).copied();
        Box::pin(async move { Ok(row) })
    }

    fn save_player_bg_data_like_cpp(
        &self,
        row: CharacterBgDataPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        self.rows.lock().unwrap().insert(row.guid_low, row);
        Box::pin(async move { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }

    fn delete_player_bg_data_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp> {
        self.rows.lock().unwrap().remove(&player_guid_low);
        Box::pin(async move { ArenaPetPersistenceOutcomeLikeCpp::Committed })
    }
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("opcode must be registered");
    (entry.handler)(session, catalogs, pkt).await;
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;
}

fn map_entry(id: u32, instance_type: i8) -> MapEntry {
    MapEntry {
        id,
        instance_type,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }
}

fn add_criteria_ach(
    cat: &mut CriteriaTreeCatalogLikeCpp,
    criteria_id: u32,
    tree_id: u32,
    achievement_id: u32,
    criteria_type: CriteriaTypeLikeCpp,
    asset: u32,
    amount: u64,
) {
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: criteria_id,
        criteria_type,
        asset,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: tree_id,
        parent_id: 0,
        criteria_id: Some(criteria_id),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount,
        flags: 0,
        achievement_id: Some(achievement_id),
    });
}

#[allow(clippy::too_many_arguments)]
fn spawn_attached_player(
    mgr: &mut MapManager,
    acct: u64,
    guid: ObjectGuid,
    race: u8,
    class_id: u8,
    health: u64,
    key: MapKey,
    pos: Position,
) -> PlayerHandle {
    let mut p = Player::new(Some(acct), false);
    p.unit_mut().world_mut().object_mut().create(guid);
    p.unit_mut().set_race(race);
    p.unit_mut().set_class(class_id);
    p.unit_mut().set_level(80);
    p.unit_mut().set_max_health(10_000);
    p.unit_mut().set_health(health);
    p.unit_mut().set_death_state(DeathState::Alive);
    let h = mgr.install_detached_player_like_cpp(Box::new(p)).unwrap();
    mgr.attach_player_like_cpp(h, key, pos).unwrap();
    h
}

fn make_arena_team(
    team_id: u32,
    rating: u16,
    mmr: u16,
    members: &[ObjectGuid],
) -> ArenaTeamEntryLikeCpp {
    let rec = ArenaTeamRecordLikeCpp {
        team_id,
        bracket: ArenaTeamBracketLikeCpp::TwoVsTwo,
        rating,
        season_games: 0,
        season_wins: 0,
        week_games: 0,
        week_wins: 0,
        rank: 0,
        members: members
            .iter()
            .map(|&g| ArenaTeamMemberLikeCpp {
                guid: g,
                personal_rating: rating,
                matchmaker_rating: mmr,
                week_games: 0,
                week_wins: 0,
                season_games: 0,
                season_wins: 0,
            })
            .collect(),
    };
    ArenaTeamEntryLikeCpp {
        record: rec,
        name: format!("P2150Team{team_id}"),
        captain_guid: members[0],
        background_color: 0,
        emblem_style: 0,
        emblem_color: 0,
        border_style: 0,
        border_color: 0,
    }
}

fn mk_session(
    account_id: u32,
    player_guid: ObjectGuid,
    handle: PlayerHandle,
    map_id: u16,
    manager: Arc<Mutex<MapManager>>,
    maps: Arc<MapStore>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (_in_tx, in_rx) = flume::bounded(8);
    let (inst_tx, inst_rx) = flume::unbounded();
    let (raw_realm_tx, raw_realm_rx) = flume::unbounded::<Vec<u8>>();
    let (realm_tx, realm_rx) = flume::unbounded::<Vec<u8>>();
    let realm_fence = wow_network::SocketWriteFenceLikeCpp::default();
    let fence_clone = realm_fence.clone();
    tokio::spawn(async move {
        while let Ok(pkt) = raw_realm_rx.recv_async().await {
            if fence_clone.acknowledge_marker_like_cpp(&pkt) {
                continue;
            }
            if realm_tx.send(pkt).is_err() {
                break;
            }
        }
    });
    let mut session = WorldSession::new(
        account_id,
        format!("P2150_{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        in_rx,
        inst_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(manager);
    session.set_map_store(maps);
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.install_realm_send_channel_for_test(raw_realm_tx);
        core.install_realm_send_write_fence_for_test(realm_fence);
    }
    session.set_state(SessionState::LoggedIn);
    (session, inst_rx, realm_rx)
}

fn mk_battlemaster_join(queue_id: u64) -> WorldPacket {
    // 3.4.3.54261 CMSG_BATTLEMASTER_JOIN (0x3520): single queue_id, roles, blacklist_map[2],
    // battlemaster_guid, battlemaster_param, instance_id, join_as_group (1b).
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint64(queue_id);
    pkt.write_uint8(0);
    pkt.write_int32(0);
    pkt.write_int32(0);
    pkt.write_packed_guid(&ObjectGuid::EMPTY);
    pkt.write_int32(0);
    pkt.write_int32(0);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn mk_battlefield_port(requester: ObjectGuid, slot: u32, accepted_invite: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&requester);
    pkt.write_uint32(slot);
    pkt.write_uint32(RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP);
    pkt.write_int64(1_700_000_000);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.write_bit(accepted_invite);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn mk_quest_choose_reward(giver: ObjectGuid, quest_id: u32) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&giver);
    pkt.write_uint32(quest_id);
    pkt.write_bits(0, 2);
    pkt.flush_bits();
    pkt.write_int32(0);
    pkt.write_int32(0);
    pkt.write_int32(0);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.write_bits(0, 6);
    pkt.flush_bits();
    pkt.write_int32(0);
    pkt.reset_read();
    pkt
}

fn mk_lethal_melee_cmd(
    attacker_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
) -> SessionCommand {
    SessionCommand::ApplyPlayerMeleeResultLikeCpp(ApplyPlayerMeleeResultLikeCppCommand {
        attacker_guid,
        victim_guid: Some(victim_guid),
        map_id,
        instance_id,
        swing_error_after: None,
        combat_target_after: None,
        in_combat_after: None,
        swings: vec![PlayerMeleeSwingLikeCpp {
            damage: 200,
            original_damage: 200,
            over_damage: 100,
            blocked: 0,
            hit_info: 0x02,
            victim_state: 1,
        }],
        target_level: 80,
        victim_values_update: None,
        killed_creature: None,
    })
}

fn mk_quest_template(
    id: u32,
    quest_sort_id: i32,
    flags: u32,
    reward_bonus_money: u32,
) -> QuestTemplate {
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 2,
        flags,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: format!("Quest {id}"),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: Vec::new(),
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 80,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    }
}

#[tokio::test]
async fn p2_150_bg_and_lfg_data_persistence_save_delete_and_login_hydration() {
    set_global_bg_matchmaker_testing_mode_like_cpp(true);
    let maps = Arc::new(MapStore::from_entries([
        map_entry(MAP_DALARAN, MAP_COMMON),
        map_entry(MAP_NEXUS, MAP_INSTANCE),
        map_entry(u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP), MAP_BATTLEGROUND),
    ]));
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(MAP_DALARAN, 0);
        mgr.create_world_map(MAP_NEXUS, 150_001);
        mgr.create_world_map(u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP), 0);
    }

    let bg_port = Arc::new(InMemoryBgDataPersistence::default());
    let bg_port_dyn: Arc<dyn BattlegroundDataPersistencePortLikeCpp> = Arc::clone(&bg_port) as _;

    // --- 1. LFG entry saves row, login hydrates bg_entry_point, LFG exit deletes row ---
    let lfg_guid = ObjectGuid::create_player(1, 150_010);
    let mount_spell_id: i32 = 32_242;
    let lfg_handle = {
        let mut mgr = manager.lock().unwrap();
        let h = spawn_attached_player(
            &mut mgr,
            10,
            lfg_guid,
            1,
            1,
            10_000,
            MapKey::new(MAP_DALARAN, 0),
            Position::new(50.0, 25.0, 10.0, 1.5),
        );
        mgr.with_player_mut_like_cpp(h, |p| {
            p.unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                    spell_id: mount_spell_id,
                    difficulty_id: 0,
                    caster_guid: lfg_guid,
                    slot: 0,
                    duration_total: -1,
                    duration_remaining: -1,
                    stack_count: 1,
                    aura_flags: 1,
                    effect_mask: 1,
                    aura_interrupt_flags: 0,
                    aura_interrupt_flags2: 0,
                    represented_effect: Some(RepresentedAuraEffectLikeCpp::Mounted),
                    represented_amount: 0,
                    represented_effect_amounts: Vec::new(),
                    represented_misc_value: Some(18_360),
                    represented_multiplier: 1.0,
                    applied_at: Instant::now(),
                });
        })
        .unwrap();
        h
    };
    let lfg_db2 = LfgDungeonsStore::from_entries([LfgDungeonsEntry {
        id: 225,
        name: "The Nexus".into(),
        description: String::new(),
        min_level: 70,
        max_level: 80,
        type_id: LFG_TYPE_DUNGEON_LIKE_CPP,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: MAP_NEXUS as i16,
        difficulty_id: 1,
        min_gear: 0.0,
        group_id: 0,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 71,
        target_level_min: 70,
        target_level_max: 75,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id: 526,
        count_tank: 1,
        count_healer: 1,
        count_damage: 3,
        min_count_tank: 1,
        min_count_healer: 1,
        min_count_damage: 3,
        bonus_reputation_amount: 0,
        mentor_item_level: 0,
        mentor_char_level: 0,
        flags: [0; 2],
    }]);
    let map_diffs = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 1,
        message: String::new(),
        map_id: MAP_NEXUS,
        difficulty_id: 1,
        lock_id: 0,
        reset_interval: 0,
        max_players: 5,
        flags: 0,
    }]);
    let dungeons = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &lfg_db2,
        &map_diffs,
        [LfgDungeonTemplateRowLikeCpp {
            dungeon_id: 225,
            position_x: 150.0,
            position_y: -20.0,
            position_z: -16.0,
            orientation: 3.14,
            required_item_level: 0,
        }],
        [],
        &QuestStore::default(),
    )
    .store;
    let groups = Arc::new(GroupRegistry::new());
    groups
        .make_or_update_lfg_group_like_cpp(
            150_101,
            &[(lfg_guid, 2)],
            1,
            dungeons.get(225).unwrap().entry_like_cpp(),
        )
        .unwrap();

    let (mut lfg_sess, _irx, _rrx) = mk_session(
        10,
        lfg_guid,
        lfg_handle,
        MAP_DALARAN as u16,
        Arc::clone(&manager),
        Arc::clone(&maps),
    );
    lfg_sess.set_group_registry(Arc::clone(&groups), Arc::new(PendingInvites::new()));
    {
        let cats = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut lfg_sess);
        cats.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([DifficultyEntry {
            id: 1,
            instance_type: 1,
            flags: 0,
            fallback_difficulty_id: 0,
            toggle_difficulty_id: 0,
        }])));
        cats.maps.difficulty_store = Some(Arc::new(map_diffs));
    }
    SessionHubHostLikeCpp::core_mut(&mut lfg_sess)
        .directory
        .bg_data_persistence = Some(Arc::clone(&bg_port_dyn));

    assert!(
        execute_lfg_teleport_on_host_like_cpp(&mut lfg_sess, Some(&dungeons), None, false, true)
            .await
    );
    let saved_lfg = bg_port
        .rows
        .lock()
        .unwrap()
        .get(&(lfg_guid.counter() as u64))
        .copied()
        .expect("LFG entry must persist character_battleground_data row");
    assert_eq!(
        (saved_lfg.instance_id, saved_lfg.team, saved_lfg.queue_id),
        (0, 0, 0)
    );
    assert_eq!(saved_lfg.join_map_id, MAP_DALARAN as u16);
    assert!((saved_lfg.join_x - 50.0).abs() < 0.001 && (saved_lfg.join_y - 25.0).abs() < 0.001);
    assert_eq!(saved_lfg.mount_spell, mount_spell_id as u32);

    // Simulate landing inside Nexus and relogging (in-memory bg_entry_point wiped).
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.detach_player_like_cpp(lfg_handle);
        mgr.attach_player_like_cpp(
            lfg_handle,
            MapKey::new(MAP_NEXUS, 150_001),
            Position::new(150.0, -20.0, -16.0, 3.14),
        )
        .unwrap();
        mgr.with_player_mut_like_cpp(lfg_handle, |p| {
            p.gameplay_state_mut().bg_entry_point = None;
            p.teleport_state_mut_like_cpp().far_pending = false;
            p.teleport_state_mut_like_cpp().far_destination = None;
        })
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut lfg_sess).current_map_id = MAP_NEXUS as u16;
    lfg_sess.set_state(SessionState::LoggedIn);

    let hydrated = hydrate_persisted_battleground_data_for_login_like_cpp(&lfg_sess, lfg_guid)
        .await
        .expect("login hydration must restore persisted LFG entry point");
    assert_eq!(hydrated.entry_point.map_id, MAP_DALARAN);
    let restored_ep = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(lfg_handle, |p| p.gameplay_state().bg_entry_point)
        .unwrap()
        .expect("bg_entry_point must be hydrated on Player");
    assert_eq!(
        (restored_ep.map_id, restored_ep.mount_spell),
        (MAP_DALARAN, mount_spell_id as u32)
    );

    // LFG exit deletes persisted row!
    assert!(
        execute_lfg_teleport_on_host_like_cpp(&mut lfg_sess, Some(&dungeons), None, true, true)
            .await
    );
    assert!(
        !bg_port
            .rows
            .lock()
            .unwrap()
            .contains_key(&(lfg_guid.counter() as u64))
    );

    // Negative sentinel: join_map_id == u16::MAX must not hydrate.
    bg_port.rows.lock().unwrap().insert(
        lfg_guid.counter() as u64,
        CharacterBgDataPersistRowLikeCpp {
            guid_low: lfg_guid.counter() as u64,
            instance_id: 0,
            team: 0,
            join_x: 0.0,
            join_y: 0.0,
            join_z: 0.0,
            join_o: 0.0,
            join_map_id: u16::MAX,
            taxi_start: 0,
            taxi_end: 0,
            mount_spell: 0,
            queue_id: 0,
        },
    );
    assert!(
        hydrate_persisted_battleground_data_for_login_like_cpp(&lfg_sess, lfg_guid)
            .await
            .is_none()
    );

    // --- 2. BG CMSG_BATTLEFIELD_PORT accept saves row; CMSG_BATTLEFIELD_LEAVE deletes row ---
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let ally_guid = ObjectGuid::create_player(1, 150_020);
    let horde_guid = ObjectGuid::create_player(1, 150_021);
    let bg_pos = Position::new(5800.0, 620.0, 650.0, 1.0);
    let (ally_h, horde_h) = {
        let mut mgr = manager.lock().unwrap();
        (
            spawn_attached_player(
                &mut mgr,
                20,
                ally_guid,
                1,
                1,
                10_000,
                MapKey::new(MAP_DALARAN, 0),
                bg_pos,
            ),
            spawn_attached_player(
                &mut mgr,
                21,
                horde_guid,
                2,
                1,
                10_000,
                MapKey::new(MAP_DALARAN, 0),
                bg_pos,
            ),
        )
    };
    let (mut ally_sess, _a_irx, _a_rrx) = mk_session(
        20,
        ally_guid,
        ally_h,
        MAP_DALARAN as u16,
        Arc::clone(&manager),
        Arc::clone(&maps),
    );
    let (mut horde_sess, _h_irx, _h_rrx) = mk_session(
        21,
        horde_guid,
        horde_h,
        MAP_DALARAN as u16,
        Arc::clone(&manager),
        Arc::clone(&maps),
    );
    ally_sess.set_player_registry(Arc::clone(&registry));
    horde_sess.set_player_registry(Arc::clone(&registry));
    SessionHubHostLikeCpp::core_mut(&mut ally_sess)
        .directory
        .bg_data_persistence = Some(Arc::clone(&bg_port_dyn));

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.battlemaster_lists = Arc::new(BattlemasterListStore::from_entries([
        BattlemasterListEntry {
            id: BATTLEGROUND_WS_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 0,
            flags: 0,
        },
    ]));
    let wsg_qid = pack_battleground_queue_id_like_cpp(PlayerBattlegroundQueueTypeIdLikeCpp {
        battlemaster_list_id: BATTLEGROUND_WS_LIKE_CPP as u16,
        queue_type: 0,
        rated: false,
        team_size: 0,
    });
    dispatch(
        &mut ally_sess,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(wsg_qid),
    )
    .await;
    dispatch(
        &mut horde_sess,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(wsg_qid),
    )
    .await;
    dispatch(
        &mut ally_sess,
        &catalogs,
        ClientOpcodes::BattlefieldPort,
        mk_battlefield_port(ally_guid, 0, true),
    )
    .await;

    let saved_bg = bg_port
        .rows
        .lock()
        .unwrap()
        .get(&(ally_guid.counter() as u64))
        .copied()
        .expect("BattlefieldPort accept must persist character_battleground_data row");
    assert_eq!(
        (saved_bg.team, saved_bg.join_map_id, saved_bg.queue_id),
        (469, MAP_DALARAN as u16, wsg_qid)
    );
    assert!((saved_bg.join_x - 5800.0).abs() < 0.001 && saved_bg.instance_id != 0);

    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(
            u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
            saved_bg.instance_id,
        );
        let _ = mgr.detach_player_like_cpp(ally_h);
        mgr.attach_player_like_cpp(
            ally_h,
            MapKey::new(
                u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
                saved_bg.instance_id,
            ),
            Position::new(1500.0, 1480.0, 350.0, 0.0),
        )
        .unwrap();
        mgr.with_player_mut_like_cpp(ally_h, |p| {
            p.teleport_state_mut_like_cpp().far_pending = false;
            p.teleport_state_mut_like_cpp().far_destination = None;
        })
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut ally_sess).current_map_id = BG_MAP_WARSONG_GULCH_LIKE_CPP;
    ally_sess.set_state(SessionState::LoggedIn);

    dispatch(
        &mut ally_sess,
        &catalogs,
        ClientOpcodes::BattlefieldLeave,
        WorldPacket::new_empty(),
    )
    .await;
    assert!(
        !bg_port
            .rows
            .lock()
            .unwrap()
            .contains_key(&(ally_guid.counter() as u64))
    );
    bg_match_clear_instance_like_cpp(BG_MAP_WARSONG_GULCH_LIKE_CPP, saved_bg.instance_id);
}

#[tokio::test]
async fn p2_150_arena_personal_rating_and_pvp_kill_criteria_parity() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    add_criteria_ach(
        &mut cat,
        150_001,
        150_101,
        150_001,
        CriteriaTypeLikeCpp::EarnPersonalArenaRating,
        2,
        1510,
    );
    add_criteria_ach(
        &mut cat,
        150_002,
        150_102,
        150_002,
        CriteriaTypeLikeCpp::EarnPersonalArenaRating,
        3,
        1500,
    );
    add_criteria_ach(
        &mut cat,
        150_003,
        150_103,
        150_003,
        CriteriaTypeLikeCpp::DeliveredKillingBlow,
        0,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_004,
        150_104,
        150_004,
        CriteriaTypeLikeCpp::HonorableKills,
        0,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_005,
        150_105,
        150_005,
        CriteriaTypeLikeCpp::DeliverKillingBlowToClass,
        4,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_006,
        150_106,
        150_006,
        CriteriaTypeLikeCpp::DeliverKillingBlowToClass,
        8,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_007,
        150_107,
        150_007,
        CriteriaTypeLikeCpp::DeliverKillingBlowToRace,
        2,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_008,
        150_108,
        150_008,
        CriteriaTypeLikeCpp::DeliverKillingBlowToRace,
        5,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_009,
        150_109,
        150_009,
        CriteriaTypeLikeCpp::PVPKillInArea,
        400,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_010,
        150_110,
        150_010,
        CriteriaTypeLikeCpp::PVPKillInArea,
        999,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_011,
        150_111,
        150_011,
        CriteriaTypeLikeCpp::KillPlayer,
        0,
        1,
    );
    cat.recompute_criteria_flags_cu_like_cpp();
    let catalog = Arc::new(cat);

    let area_store = Arc::new(AreaTableStore::from_entries([
        AreaTableEntry {
            id: 400,
            continent_id: 0,
            parent_area_id: 0,
            area_bit: 1,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
        AreaTableEntry {
            id: 401,
            continent_id: 0,
            parent_area_id: 400,
            area_bit: 2,
            exploration_level: 1,
            mount_flags: 0,
            flags: 0,
        },
    ]));
    let maps = Arc::new(MapStore::from_entries([
        map_entry(0, MAP_COMMON),
        map_entry(u32::from(ARENA_MAP_NAGRAND), MAP_ARENA),
    ]));

    let inst_id = 150_777;
    bg_match_clear_instance_like_cpp(ARENA_MAP_NAGRAND, inst_id);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        mgr.create_world_map(u32::from(ARENA_MAP_NAGRAND), inst_id);
    }
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let killer_guid = ObjectGuid::create_player(1, 150_201);
    let victim_guid = ObjectGuid::create_player(1, 150_202);
    let (killer_h, victim_h) = {
        let mut mgr = manager.lock().unwrap();
        (
            spawn_attached_player(
                &mut mgr,
                31,
                killer_guid,
                1,
                1,
                10_000,
                MapKey::new(u32::from(ARENA_MAP_NAGRAND), inst_id),
                Position::new(0.0, 0.0, 0.0, 0.0),
            ),
            spawn_attached_player(
                &mut mgr,
                32,
                victim_guid,
                2,
                4,
                100,
                MapKey::new(u32::from(ARENA_MAP_NAGRAND), inst_id),
                Position::new(2.0, 0.0, 0.0, 0.0),
            ),
        )
    };

    // 1. Rated 2v2 Arena win -> EarnPersonalArenaRating (39) bracket 2 ONLY.
    let (team_ally_id, team_horde_id) = (150_901_u32, 150_902_u32);
    {
        let mut reg = global_arena_team_registry_like_cpp().lock().unwrap();
        reg.insert(make_arena_team(team_ally_id, 1500, 1500, &[killer_guid]));
        reg.insert(make_arena_team(team_horde_id, 1500, 1500, &[victim_guid]));
    }
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_id,
        killer_guid,
        BgTeamLikeCpp::Alliance,
        true,
        2,
        team_ally_id,
    );
    bg_match_register_arena_player_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_id,
        victim_guid,
        BgTeamLikeCpp::Horde,
        true,
        2,
        team_horde_id,
    );
    bg_match_record_kill_like_cpp(
        ARENA_MAP_NAGRAND,
        inst_id,
        killer_guid,
        Some(BgTeamLikeCpp::Alliance),
        victim_guid,
        Some(BgTeamLikeCpp::Horde),
        0,
    );

    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let text_catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::clone(&catalog)));
    let snapshot = || registry.creature_text_recipients(|_| None);
    let mut dirty = Vec::new();
    let summary = SmartScriptTickSummaryLikeCpp::default();
    let deliveries = hook(
        &text_catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        50,
        Some(&summary),
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliveries, &registry);
    tokio::time::sleep(Duration::from_millis(20)).await;

    let earned_ids = |mgr: &Arc<Mutex<MapManager>>| -> Vec<u32> {
        mgr.lock()
            .unwrap()
            .with_player_like_cpp(killer_h, |p| {
                p.gameplay_state()
                    .achievements
                    .iter()
                    .map(|a| a.achievement_id)
                    .collect()
            })
            .unwrap()
    };
    let after_arena = earned_ids(&manager);
    assert!(after_arena.contains(&150_001) && !after_arena.contains(&150_002));
    bg_match_clear_instance_like_cpp(ARENA_MAP_NAGRAND, inst_id);

    // 2. Non-honor Arena killing blow -> DeliveredKillingBlow (56) ONLY.
    let (mut killer_sess, _kirx, _krrx) = mk_session(
        31,
        killer_guid,
        killer_h,
        ARENA_MAP_NAGRAND,
        Arc::clone(&manager),
        Arc::clone(&maps),
    );
    killer_sess.set_area_table_store(Arc::clone(&area_store));
    SessionHubHostLikeCpp::core_mut(&mut killer_sess)
        .directory
        .criteria_tree_catalog = Some(Arc::clone(&catalog));

    killer_sess
        .session_command_tx()
        .try_send(mk_lethal_melee_cmd(
            killer_guid,
            victim_guid,
            ARENA_MAP_NAGRAND,
            inst_id,
        ))
        .unwrap();
    killer_sess
        .run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    let after_arena_kb = earned_ids(&manager);
    assert!(after_arena_kb.contains(&150_003));
    assert!(!after_arena_kb.contains(&150_004) && !after_arena_kb.contains(&150_011));

    // 3. Open-world honorable PvP kill in subzone 401 (parent 400) vs Orc (2) Rogue (4).
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.detach_player_like_cpp(killer_h);
        let _ = mgr.detach_player_like_cpp(victim_h);
        mgr.attach_player_like_cpp(
            killer_h,
            MapKey::new(0, 0),
            Position::new(10.0, 10.0, 0.0, 0.0),
        )
        .unwrap();
        mgr.attach_player_like_cpp(
            victim_h,
            MapKey::new(0, 0),
            Position::new(12.0, 10.0, 0.0, 0.0),
        )
        .unwrap();
        mgr.with_player_mut_like_cpp(killer_h, |p| p.set_zone_area_like_cpp(400, 401))
            .unwrap();
        mgr.with_player_mut_like_cpp(victim_h, |p| {
            p.unit_mut().set_death_state(DeathState::Alive);
            p.unit_mut().set_health(100);
        })
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut killer_sess).current_map_id = 0;

    killer_sess
        .session_command_tx()
        .try_send(mk_lethal_melee_cmd(killer_guid, victim_guid, 0, 0))
        .unwrap();
    killer_sess
        .run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;

    let (earned, today_hk, lifetime_hk) = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(killer_h, |p| {
            let gs = p.gameplay_state();
            (
                gs.achievements
                    .iter()
                    .map(|a| a.achievement_id)
                    .collect::<Vec<_>>(),
                gs.today_honorable_kills,
                gs.lifetime_honorable_kills,
            )
        })
        .unwrap();
    assert_eq!((today_hk, lifetime_hk), (1, 1));
    assert!(earned.contains(&150_004) && earned.contains(&150_005) && !earned.contains(&150_006));
    assert!(earned.contains(&150_007) && !earned.contains(&150_008));
    assert!(earned.contains(&150_009) && !earned.contains(&150_010) && earned.contains(&150_011));
}

#[tokio::test]
async fn p2_150_quest_criteria_complete_zone_daily_and_money_parity() {
    const Q_NORMAL_NEG_SORT: u32 = 150_101;
    const Q_DAILY_ZONE_MONEY: u32 = 150_102;

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    add_criteria_ach(
        &mut cat,
        150_201,
        150_301,
        150_201,
        CriteriaTypeLikeCpp::CompleteQuest,
        Q_NORMAL_NEG_SORT,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_202,
        150_302,
        150_202,
        CriteriaTypeLikeCpp::CompleteQuest,
        150_999,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_203,
        150_303,
        150_203,
        CriteriaTypeLikeCpp::CompleteQuestsInZone,
        12,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_204,
        150_304,
        150_204,
        CriteriaTypeLikeCpp::CompleteQuestsInZone,
        14,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_205,
        150_305,
        150_205,
        CriteriaTypeLikeCpp::CompleteDailyQuest,
        0,
        1,
    );
    add_criteria_ach(
        &mut cat,
        150_206,
        150_306,
        150_206,
        CriteriaTypeLikeCpp::MoneyEarnedFromQuesting,
        0,
        500,
    );
    cat.recompute_criteria_flags_cu_like_cpp();

    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![
        mk_quest_template(
            Q_NORMAL_NEG_SORT,
            -261,
            QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP,
            0,
        ),
        mk_quest_template(
            Q_DAILY_ZONE_MONEY,
            12,
            QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP | QUEST_FLAGS_DAILY_LIKE_CPP,
            600,
        ),
    ]));
    let maps = Arc::new(MapStore::from_entries([map_entry(0, MAP_COMMON)]));
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    manager.lock().unwrap().create_world_map(0, 0);

    let player_guid = ObjectGuid::create_player(1, 150_300);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let h = spawn_attached_player(
            &mut mgr,
            40,
            player_guid,
            1,
            1,
            10_000,
            MapKey::new(0, 0),
            Position::new(0.0, 0.0, 0.0, 0.0),
        );
        mgr.with_player_mut_like_cpp(h, |p| {
            for (slot, qid) in [(0u8, Q_NORMAL_NEG_SORT), (1u8, Q_DAILY_ZONE_MONEY)] {
                p.gameplay_state_mut().quests.insert_status_like_cpp(
                    qid,
                    PlayerQuestStatusRecord {
                        quest_id: qid,
                        status: QUEST_STATUS_COMPLETE,
                        explored: true,
                        accept_time_secs: 0,
                        end_time_secs: 0,
                        objective_counts: Vec::new(),
                        slot,
                    },
                );
            }
        })
        .unwrap();
        h
    };

    let (mut sess, _irx, _rrx) = mk_session(
        40,
        player_guid,
        handle,
        0,
        Arc::clone(&manager),
        Arc::clone(&maps),
    );
    sess.set_quest_store(quest_store);
    SessionHubHostLikeCpp::core_mut(&mut sess)
        .directory
        .criteria_tree_catalog = Some(Arc::new(cat));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // 1. Non-daily, negative-sort, 0-money quest -> ONLY CompleteQuest(27) exact ID.
    dispatch(
        &mut sess,
        &catalogs,
        ClientOpcodes::QuestGiverChooseReward,
        mk_quest_choose_reward(player_guid, Q_NORMAL_NEG_SORT),
    )
    .await;
    let earned_1: Vec<u32> = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.gameplay_state()
                .achievements
                .iter()
                .map(|a| a.achievement_id)
                .collect()
        })
        .unwrap();
    assert!(earned_1.contains(&150_201) && !earned_1.contains(&150_202));
    assert!(
        !earned_1.contains(&150_203)
            && !earned_1.contains(&150_205)
            && !earned_1.contains(&150_206)
    );

    // 2. Daily, positive-zone (12), 600-copper quest -> Zone + Daily + Money all fire!
    dispatch(
        &mut sess,
        &catalogs,
        ClientOpcodes::QuestGiverChooseReward,
        mk_quest_choose_reward(player_guid, Q_DAILY_ZONE_MONEY),
    )
    .await;
    let earned_2: Vec<u32> = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.gameplay_state()
                .achievements
                .iter()
                .map(|a| a.achievement_id)
                .collect()
        })
        .unwrap();
    assert!(earned_2.contains(&150_203) && !earned_2.contains(&150_204));
    assert!(earned_2.contains(&150_205) && earned_2.contains(&150_206));
}
