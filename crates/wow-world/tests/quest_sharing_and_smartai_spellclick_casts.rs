// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.177 integration tests:
//! 1. Quest-sharing party eligibility & production `QuestPoolMgr` gate (`QuestHandler.cpp:603-756`,
//!    `Player.cpp:14087-14097, 15360, 15515-15544`): pool active/inactive, `GetQuestStatus`
//!    active-before-rewarded & `GetQuestRewardStatus` repeatable/seasonal rules, `DisableMgr`
//!    (`DISABLE_TYPE_QUEST`), `SatisfyQuestSkill`, `SatisfyQuestTimed`, `SatisfyQuestWeek`,
//!    `SatisfyQuestMonth`, and exclusive-group peer weekly/seasonal gates.
//! 2. SmartAI `SMART_EVENT_ON_SPELLCLICK` (`73`) runtime dispatch (`SmartAI.cpp:869-875`,
//!    `Unit.cpp:11978-11980`) with `SMART_ACTION_INVOKER_CAST` (`134`), repeatability,
//!    `NOT_REPEATABLE`, and unhandled-click gating.
//! 3. Non-creature SmartAI pending casts (`Player` & `GameObject` casters for
//!    `SMART_ACTION_INVOKER_CAST` `134`, `SMART_ACTION_SELF_CAST` `85`, and GameObject-origin
//!    `SMART_ACTION_CAST` `11` via `dispatch_game_event_smart_ai_scripts_like_cpp`) with
//!    cooldown/GCD/`SMARTCAST_TRIGGERED`/`SMARTCAST_AURA_NOT_PRESENT`, HaveAtClient visibility
//!    filtering, and GameObject non-Unit target guard (`SmartScript.cpp:582`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType, smart_event_flags,
};
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::quest::{
    QUEST_FLAGS_DAILY_LIKE_CPP, QUEST_FLAGS_WEEKLY_LIKE_CPP, QUEST_ITEM_DROP_COUNT,
    QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT, QUEST_REWARD_DISPLAY_SPELL_COUNT,
    QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT, QUEST_SPECIAL_FLAGS_MONTHLY_LIKE_CPP,
    QuestPoolMemberRowLikeCpp, QuestPoolSavedActiveRowLikeCpp, QuestPoolStoreLikeCpp, QuestStore,
    QuestTemplate,
};
use wow_data::spell::aura_types::SPELL_AURA_MOD_DECREASE_SPEED;
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_HEAL, SPELL_EFFECT_SCHOOL_DAMAGE,
};
use wow_data::{
    DISABLE_TYPE_QUEST, DisableDbRowLikeCpp, DisableMgrLikeCpp, DisableMgrRefsLikeCpp,
    SpellDurationEntry, SpellDurationStore, SpellEffectInfo, SpellInfo, SpellStore,
};
use wow_entities::{
    Creature, GameObject, MapObjectRecord, Player, PlayerGroupState, PlayerQuestStatusRecord,
    PlayerSkillLoadState, PlayerSkillRecord,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::quest::quest_push_reason;
use wow_social::group::{GroupInfo, GroupMemberSlotLikeCpp, GroupRegistry, PendingInvites};
use wow_world::install_quest_pool_store_like_cpp;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{
    SmartScriptPendingCastLikeCpp, append_executed_smart_cast_deliveries_like_cpp,
    deliver_creature_text_packets_like_cpp, dispatch_creature_spell_click_smart_ai_like_cpp,
    dispatch_game_event_smart_ai_scripts_like_cpp, execute_smart_pending_casts_at_ms_like_cpp,
};
use wow_world_quest::{
    QUEST_FLAGS_SHARABLE_LIKE_CPP, QUEST_PUSH_REASON_ALREADY_DONE_LIKE_CPP,
    QUEST_PUSH_REASON_ALREADY_DONE_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_INVALID_LIKE_CPP,
    QUEST_PUSH_REASON_INVALID_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_ON_QUEST_LIKE_CPP,
    QUEST_PUSH_REASON_ON_QUEST_TO_RECIPIENT_LIKE_CPP, QUEST_PUSH_REASON_SUCCESS_LIKE_CPP,
};

const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
const QUEST_SPECIAL_FLAGS_REPEATABLE_LIKE_CPP: u32 = 0x0000_0001;
const QUEST_SORT_SEASONAL_NEGATIVE_LIKE_CPP: i32 = -22;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw[2..].to_vec()));
        }
    }
    out
}

fn decode_quest_push_result(payload: &[u8]) -> (ObjectGuid, u8, String) {
    let mut pkt = WorldPacket::from_bytes(payload);
    let guid = pkt.read_packed_guid().expect("packed guid");
    let result = pkt.read_uint8().expect("result");
    let len = pkt.read_bits(9).expect("title len") as usize;
    let title = pkt.read_string(len).expect("title");
    (guid, result, title)
}

async fn dispatch_push_quest(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    quest_id: u32,
) {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(quest_id);
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::PushQuestToParty)
        .expect("PushQuestToParty handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn sharable_quest(id: u32) -> QuestTemplate {
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 12,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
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
        flags: QUEST_FLAGS_SHARABLE_LIKE_CPP,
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

fn build_session_with_player(
    account_id: u32,
    player_guid: ObjectGuid,
    name: &str,
    map_id: u16,
    canonical_maps: Arc<Mutex<MapManager>>,
    player_registry: Arc<PlayerRegistry>,
    group_registry: Arc<GroupRegistry>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<wow_world_core::session::mailbox::SessionCommand>,
) {
    let (send_tx, send_rx) = flume::unbounded();
    let realm_send_tx = send_tx.clone();
    let (_pkt_tx, pkt_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let pos = Position::new(10.0, 0.0, 0.0, 0.0);
    let mut player = Player::new(Some(player_guid.counter() as u64), false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
    player.unit_mut().set_race(1);
    player.unit_mut().set_class(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(5_000);
    player.unit_mut().set_health(5_000);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.unit_mut().world_mut().object_mut().add_to_world();

    let handle = {
        let mut mgr = canonical_maps.lock().unwrap();
        mgr.create_world_map(u32::from(map_id), 0);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), 0), pos)
            .unwrap();
        h
    };

    let _ = player_registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: send_tx.clone(),
            realm_send_tx: realm_send_tx.clone(),
            command_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    let mut session = WorldSession::new(
        account_id,
        format!("ACC_{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(canonical_maps);
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry, Arc::new(PendingInvites::new()));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.realm_id = 1;
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.install_realm_send_channel_for_test(realm_send_tx);
    }
    session.set_state(SessionState::LoggedIn);

    (session, send_rx, command_rx)
}

fn active_quest_record(quest_id: u32, end_time_secs: i64) -> PlayerQuestStatusRecord {
    PlayerQuestStatusRecord {
        quest_id,
        status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
        explored: false,
        accept_time_secs: 1_000,
        end_time_secs,
        objective_counts: Vec::new(),
        slot: 0,
    }
}

fn mutate_player(
    maps: &Arc<Mutex<MapManager>>,
    map_id: u16,
    guid: ObjectGuid,
    f: impl FnOnce(&mut Player),
) {
    let mut mgr = maps.lock().unwrap();
    let entry = mgr.find_map_mut(u32::from(map_id), 0).unwrap();
    let player = entry.map_mut().get_typed_player_mut(guid).unwrap();
    f(player);
}

#[tokio::test]
async fn quest_sharing_pool_gate_repeatable_precedence_and_post_expansion_checks_like_cpp() {
    let map_id = 571_u16;
    let maps = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&maps));
    let groups = Arc::new(GroupRegistry::new());

    let sharer_guid = ObjectGuid::create_player(1, 77_101);
    let receiver_guid = ObjectGuid::create_player(1, 77_102);
    let (mut sharer, sharer_rx, _sharer_cmd_rx) = build_session_with_player(
        77_101,
        sharer_guid,
        "Sharer",
        map_id,
        Arc::clone(&maps),
        Arc::clone(&registry),
        Arc::clone(&groups),
    );
    let (_receiver, receiver_rx, receiver_cmd_rx) = build_session_with_player(
        77_102,
        receiver_guid,
        "Receiver",
        map_id,
        Arc::clone(&maps),
        Arc::clone(&registry),
        Arc::clone(&groups),
    );

    // Build quest catalog covering every P2.177 gate.
    let mut q_pool_active = sharable_quest(77_001);
    q_pool_active.flags |= QUEST_FLAGS_DAILY_LIKE_CPP;
    let mut q_pool_inactive = sharable_quest(77_002);
    q_pool_inactive.flags |= QUEST_FLAGS_DAILY_LIKE_CPP;

    let mut q_repeatable = sharable_quest(77_003);
    q_repeatable.special_flags = QUEST_SPECIAL_FLAGS_REPEATABLE_LIKE_CPP;

    let q_disabled = sharable_quest(77_004);

    let mut q_skill = sharable_quest(77_005);
    q_skill.required_skill_id = 171; // Alchemy
    q_skill.required_skill_points = 300;

    let mut q_timed = sharable_quest(77_006);
    q_timed.limit_time_secs = 600;

    let mut q_weekly = sharable_quest(77_007);
    q_weekly.flags |= QUEST_FLAGS_WEEKLY_LIKE_CPP;
    q_weekly.special_flags = QUEST_SPECIAL_FLAGS_REPEATABLE_LIKE_CPP;

    let mut q_monthly = sharable_quest(77_008);
    q_monthly.special_flags =
        QUEST_SPECIAL_FLAGS_MONTHLY_LIKE_CPP | QUEST_SPECIAL_FLAGS_REPEATABLE_LIKE_CPP;

    let mut q_seasonal = sharable_quest(77_009);
    q_seasonal.quest_sort_id = QUEST_SORT_SEASONAL_NEGATIVE_LIKE_CPP;
    q_seasonal.event_id_for_quest = 24;

    // Exclusive group 500: peer 77_010 (weekly) and peer 77_011 (seasonal) block 77_012.
    let mut q_excl_weekly_peer = sharable_quest(77_010);
    q_excl_weekly_peer.flags |= QUEST_FLAGS_WEEKLY_LIKE_CPP;
    q_excl_weekly_peer.special_flags = QUEST_SPECIAL_FLAGS_REPEATABLE_LIKE_CPP;
    q_excl_weekly_peer.exclusive_group = 500;

    let mut q_excl_seasonal_peer = sharable_quest(77_011);
    q_excl_seasonal_peer.quest_sort_id = QUEST_SORT_SEASONAL_NEGATIVE_LIKE_CPP;
    q_excl_seasonal_peer.event_id_for_quest = 24;
    q_excl_seasonal_peer.exclusive_group = 500;

    let mut q_excl_target = sharable_quest(77_012);
    q_excl_target.exclusive_group = 500;

    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![
        q_pool_active,
        q_pool_inactive,
        q_repeatable,
        q_disabled,
        q_skill,
        q_timed,
        q_weekly,
        q_monthly,
        q_seasonal,
        q_excl_weekly_peer,
        q_excl_seasonal_peer,
        q_excl_target,
    ]));

    let pool_store = Arc::new(QuestPoolStoreLikeCpp::from_rows_like_cpp(
        &quest_store,
        [
            QuestPoolMemberRowLikeCpp {
                quest_id: 77_001,
                pool_id: 90,
                pool_index: 0,
                num_active: Some(1),
            },
            QuestPoolMemberRowLikeCpp {
                quest_id: 77_002,
                pool_id: 90,
                pool_index: 1,
                num_active: Some(1),
            },
        ],
        [QuestPoolSavedActiveRowLikeCpp {
            pool_id: 90,
            quest_id: 77_001,
        }],
    ));

    let (disable_mgr, _) = DisableMgrLikeCpp::from_rows_like_cpp(
        [DisableDbRowLikeCpp {
            source_type: DISABLE_TYPE_QUEST,
            entry: 77_004,
            flags: 0,
            params_0: String::new(),
            params_1: String::new(),
        }],
        DisableMgrRefsLikeCpp {
            quest_store: Some(&quest_store),
            ..Default::default()
        },
    );

    sharer.set_quest_store(Arc::clone(&quest_store));
    install_quest_pool_store_like_cpp(&mut sharer, Arc::clone(&pool_store));
    sharer.set_disable_mgr(Arc::new(disable_mgr));

    // Give sharer all 12 quests as active so CanShareQuest passes.
    mutate_player(&maps, map_id, sharer_guid, |p| {
        let mut statuses = BTreeMap::new();
        for qid in 77_001..=77_012 {
            statuses.insert(qid, active_quest_record(qid, 0));
        }
        p.gameplay_state_mut()
            .quests
            .replace_statuses_like_cpp(statuses, true);
    });

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // 1. Inactive pooled quest fails with NOT_DAILY even BEFORE party membership check.
    dispatch_push_quest(&mut sharer, &catalogs, 77_002).await;
    let sharer_pkts = drain_opcodes(&sharer_rx);
    assert_eq!(sharer_pkts.len(), 1);
    assert_eq!(sharer_pkts[0].0, ServerOpcodes::QuestPushResult as u16);
    assert_eq!(
        decode_quest_push_result(&sharer_pkts[0].1),
        (sharer_guid, quest_push_reason::NOT_DAILY, String::new())
    );

    // Put sharer & receiver into one party.
    let group_id = 77_001_u64;
    let group_guid = ObjectGuid::create_group(group_id);
    let mut group = GroupInfo::new(sharer_guid);
    group.group_guid = group_id;
    group.members = vec![sharer_guid, receiver_guid];
    group.member_slots = vec![
        GroupMemberSlotLikeCpp {
            guid: sharer_guid,
            name: "Sharer".to_string(),
            race: 1,
            class: 1,
            subgroup: 0,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
        GroupMemberSlotLikeCpp {
            guid: receiver_guid,
            name: "Receiver".to_string(),
            race: 1,
            class: 1,
            subgroup: 0,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
    ];
    groups.register_group_like_cpp(group_id, group);
    for g in [sharer_guid, receiver_guid] {
        mutate_player(&maps, map_id, g, |p| {
            p.gameplay_state_mut().group = Some(PlayerGroupState {
                group_guid,
                leader_guid: sharer_guid,
                role_mask: 0,
                subgroup: 0,
            });
        });
    }

    // 2. Active pooled quest passes pool check and succeeds to eligible receiver.
    dispatch_push_quest(&mut sharer, &catalogs, 77_001).await;
    let sharer_pkts = drain_opcodes(&sharer_rx);
    assert_eq!(
        decode_quest_push_result(&sharer_pkts[0].1),
        (
            receiver_guid,
            QUEST_PUSH_REASON_SUCCESS_LIKE_CPP,
            String::new()
        )
    );
    assert!(receiver_cmd_rx.try_recv().is_ok());
    let _ = drain_opcodes(&receiver_rx);

    // 3. Repeatable quest in BOTH rewarded_quests AND active_quest_statuses -> OnQuest (not AlreadyDone).
    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut()
            .quests
            .replace_rewarded_quest_ids_like_cpp(BTreeSet::from([77_003]));
        p.gameplay_state_mut().quests.replace_statuses_like_cpp(
            BTreeMap::from([(77_003, active_quest_record(77_003, 0))]),
            true,
        );
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_003).await;
    let sharer_pkts = drain_opcodes(&sharer_rx);
    let recv_pkts = drain_opcodes(&receiver_rx);
    assert_eq!(
        decode_quest_push_result(&sharer_pkts[0].1),
        (
            receiver_guid,
            QUEST_PUSH_REASON_ON_QUEST_LIKE_CPP,
            String::new()
        )
    );
    assert_eq!(
        decode_quest_push_result(&recv_pkts[0].1),
        (
            sharer_guid,
            QUEST_PUSH_REASON_ON_QUEST_TO_RECIPIENT_LIKE_CPP,
            "Quest 77003".to_string()
        )
    );

    // 4. Repeatable quest in rewarded_quests ONLY (not active) -> Success (Player.cpp:15523-15527).
    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut()
            .quests
            .replace_statuses_like_cpp(BTreeMap::new(), true);
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_003).await;
    let sharer_pkts = drain_opcodes(&sharer_rx);
    assert_eq!(
        decode_quest_push_result(&sharer_pkts[0].1),
        (
            receiver_guid,
            QUEST_PUSH_REASON_SUCCESS_LIKE_CPP,
            String::new()
        )
    );
    let _ = drain_opcodes(&receiver_rx);

    // Helper asserting Invalid / InvalidToRecipient pair.
    let assert_invalid =
        |sharer_rx: &flume::Receiver<Vec<u8>>, receiver_rx: &flume::Receiver<Vec<u8>>, qid: u32| {
            let s = drain_opcodes(sharer_rx);
            let r = drain_opcodes(receiver_rx);
            assert_eq!(
                decode_quest_push_result(&s[0].1),
                (
                    receiver_guid,
                    QUEST_PUSH_REASON_INVALID_LIKE_CPP,
                    String::new()
                ),
                "expected sender Invalid for quest {qid}"
            );
            assert_eq!(
                decode_quest_push_result(&r[0].1),
                (
                    sharer_guid,
                    QUEST_PUSH_REASON_INVALID_TO_RECIPIENT_LIKE_CPP,
                    format!("Quest {qid}")
                ),
                "expected recipient InvalidToRecipient for quest {qid}"
            );
        };

    // 5. DisableMgr (`DISABLE_TYPE_QUEST`) -> Invalid.
    dispatch_push_quest(&mut sharer, &catalogs, 77_004).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_004);

    // 6. SatisfyQuestSkill -> fails without skill, fails at 299, passes at 300.
    dispatch_push_quest(&mut sharer, &catalogs, 77_005).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_005);

    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.replace_skill_records_like_cpp(
            vec![PlayerSkillRecord {
                skill_line_id: 171,
                current_value: 299,
                max_value: 450,
                step: 0,
                profession_slot: 0,
                state: PlayerSkillLoadState::Unchanged,
            }],
            true,
            true,
            None,
            BTreeSet::new(),
        );
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_005).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_005);

    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.replace_skill_records_like_cpp(
            vec![PlayerSkillRecord {
                skill_line_id: 171,
                current_value: 300,
                max_value: 450,
                step: 0,
                profession_slot: 0,
                state: PlayerSkillLoadState::Unchanged,
            }],
            true,
            true,
            None,
            BTreeSet::new(),
        );
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_005).await;
    assert_eq!(
        decode_quest_push_result(&drain_opcodes(&sharer_rx)[0].1),
        (
            receiver_guid,
            QUEST_PUSH_REASON_SUCCESS_LIKE_CPP,
            String::new()
        )
    );
    let _ = drain_opcodes(&receiver_rx);

    // 7. SatisfyQuestTimed -> blocked while receiver has another active timed quest (`end_time_secs > 0`).
    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut().quests.replace_statuses_like_cpp(
            BTreeMap::from([(99_999, active_quest_record(99_999, 9_999_999))]),
            true,
        );
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_006).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_006);
    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut()
            .quests
            .replace_statuses_like_cpp(BTreeMap::new(), true);
    });

    // 8. SatisfyQuestWeek & SatisfyQuestMonth -> Invalid when already completed this week/month.
    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut()
            .quests
            .set_weekly_like_cpp(77_007, true);
        p.gameplay_state_mut()
            .quests
            .set_monthly_like_cpp(77_008, true);
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_007).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_007);
    dispatch_push_quest(&mut sharer, &catalogs, 77_008).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_008);

    // 9. Seasonal non-repeatable quest in seasonal_quests -> AlreadyDone (Player.cpp:15520-15521).
    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut()
            .quests
            .set_seasonal_like_cpp(24, 77_009, 1_700_000_000);
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_009).await;
    assert_eq!(
        decode_quest_push_result(&drain_opcodes(&sharer_rx)[0].1),
        (
            receiver_guid,
            QUEST_PUSH_REASON_ALREADY_DONE_LIKE_CPP,
            String::new()
        )
    );
    assert_eq!(
        decode_quest_push_result(&drain_opcodes(&receiver_rx)[0].1),
        (
            sharer_guid,
            QUEST_PUSH_REASON_ALREADY_DONE_TO_RECIPIENT_LIKE_CPP,
            "Quest 77009".to_string()
        )
    );

    // 10. Exclusive-group peer weekly & seasonal completions block peer 77_012 with Invalid.
    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut()
            .quests
            .set_weekly_like_cpp(77_010, true);
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_012).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_012);

    mutate_player(&maps, map_id, receiver_guid, |p| {
        p.gameplay_state_mut()
            .quests
            .set_weekly_like_cpp(77_010, false);
        p.gameplay_state_mut()
            .quests
            .set_seasonal_like_cpp(24, 77_011, 1_700_000_000);
    });
    dispatch_push_quest(&mut sharer, &catalogs, 77_012).await;
    assert_invalid(&sharer_rx, &receiver_rx, 77_012);
}

struct SimpleTestPlayer {
    guid: ObjectGuid,
    send_rx: flume::Receiver<Vec<u8>>,
    visible: SharedClientVisibleGuidsLikeCpp,
}

fn spawn_simple_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    map_id: u16,
    instance_id: u32,
    pos: Position,
) -> SimpleTestPlayer {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Player::new(Some(guid.counter() as u64), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(2_000);
        player.unit_mut().set_health(1_500);
        player.unit_mut().set_death_state(DeathState::Alive);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let visible = SharedClientVisibleGuidsLikeCpp::default();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: visible.clone(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
    SimpleTestPlayer {
        guid,
        send_rx,
        visible,
    }
}

fn smart_row(
    entry_or_guid: i64,
    source_type: SmartScriptType,
    event_id: u32,
    event_type: SmartEventType,
    action_type: SmartActionType,
    target_type: SmartTargetType,
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid,
        source_type,
        event_id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event_type as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: action_type as u8,
        action_params: [0; 7],
        target_type: target_type as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

#[test]
fn smart_ai_on_spell_click_executes_invoker_cast_repeats_and_respects_flags_like_cpp() {
    let map_id = 571_u16;
    let instance_id = 0_u32;
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let clicker = spawn_simple_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 77_201),
        "Clicker",
        map_id,
        instance_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
    );
    let viewer_sees_clicker = spawn_simple_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 77_202),
        "ViewerSees",
        map_id,
        instance_id,
        Position::new(8.0, 0.0, 0.0, 0.0),
    );
    let viewer_blind = spawn_simple_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 77_203),
        "ViewerBlind",
        map_id,
        instance_id,
        Position::new(9.0, 0.0, 0.0, 0.0),
    );

    let creature_entry = 77_900_u32;
    let creature_guid = ObjectGuid::create_creature_like_cpp(1, map_id, creature_entry, 77_900);
    clicker.visible.insert(creature_guid);
    viewer_sees_clicker.visible.insert(clicker.guid);
    viewer_sees_clicker.visible.insert(creature_guid);
    viewer_blind.visible.insert(creature_guid); // intentionally does NOT have clicker in HaveAtClient!

    {
        let mut mgr = manager.lock().unwrap();
        let map_entry = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut creature = Creature::new(false);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(creature_guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(creature_entry);
        creature
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        creature
            .unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        creature.unit_mut().set_level(80);
        creature.unit_mut().set_max_health(1_000);
        creature.unit_mut().set_health(1_000);
        creature.unit_mut().set_death_state(DeathState::Alive);
        map_entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
    }

    // Event 0: repeatable OnSpellClick -> InvokerCast spell 77_500 onto creature (Self_).
    let mut on_click_cast = smart_row(
        i64::from(creature_entry),
        SmartScriptType::Creature,
        0,
        SmartEventType::OnSpellClick,
        SmartActionType::InvokerCast,
        SmartTargetType::Self_,
    );
    on_click_cast.action_params[0] = 77_500;

    // Event 1: NOT_REPEATABLE OnSpellClick -> SetFaction(35) once only.
    let mut on_click_once = smart_row(
        i64::from(creature_entry),
        SmartScriptType::Creature,
        1,
        SmartEventType::OnSpellClick,
        SmartActionType::SetFaction,
        SmartTargetType::Self_,
    );
    on_click_once.event_flags = smart_event_flags::NOT_REPEATABLE;
    on_click_once.action_params[0] = 35;

    let mut spells = SpellStore::new();
    spells.insert(
        77_500,
        SpellInfo {
            spell_id: 77_500,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 120,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_MOD_DECREASE_SPEED),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![
                SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: 120,
                    ..Default::default()
                },
                SpellEffectInfo {
                    effect_index: 1,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_MOD_DECREASE_SPEED,
                    effect_base_points: -30,
                    ..Default::default()
                },
            ],
        },
    );
    spells.insert_spell_duration_index_like_cpp(77_500, 0, 12);
    let durations = SpellDurationStore::from_entries([SpellDurationEntry {
        id: 12,
        duration: 10_000,
        duration_per_level: 0,
        max_duration: 10_000,
    }]);

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(Arc::new(SmartScriptStore::from_rows(vec![
            on_click_cast,
            on_click_once,
        ])))
        .with_spell_store_like_cpp(Arc::new(spells))
        .with_spell_duration_store_like_cpp(Arc::new(durations));

    // Unhandled spellclick (`spell_click_handled == false`) does nothing.
    let unhandled = dispatch_creature_spell_click_smart_ai_like_cpp(
        map_id,
        instance_id,
        creature_guid,
        clicker.guid,
        false,
        &catalogs,
        &manager,
        &registry,
        |_| None,
    );
    assert_eq!(unhandled.events_processed, 0);
    assert_eq!(unhandled.casts_executed, 0);

    // First handled spellclick: both events fire -> player casts 77_500 onto creature (HP 1000 -> 880)
    // and creature faction becomes 35.
    let first = dispatch_creature_spell_click_smart_ai_like_cpp(
        map_id,
        instance_id,
        creature_guid,
        clicker.guid,
        true,
        &catalogs,
        &manager,
        &registry,
        |_| None,
    );
    assert_eq!(first.events_processed, 1);
    assert_eq!(first.casts_executed, 1);
    {
        let mgr = manager.lock().unwrap();
        let c = mgr
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap();
        assert_eq!(c.unit().data().health, 880);
        assert_eq!(c.unit().data().faction_template, 35);
        assert!(
            c.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == 77_500
                    && a.caster_guid == clicker.guid
                    && a.duration_total == 10_000)
        );
    }

    // HaveAtClient parity for Player caster: clicker (self) & viewer_sees_clicker receive SpellGo;
    // viewer_blind does NOT receive SpellGo (clicker not in viewer_blind's committed visibility).
    let clicker_ops: Vec<u16> = drain_opcodes(&clicker.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    let sees_ops: Vec<u16> = drain_opcodes(&viewer_sees_clicker.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    let blind_ops: Vec<u16> = drain_opcodes(&viewer_blind.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(clicker_ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(sees_ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(!blind_ops.contains(&(ServerOpcodes::SpellGo as u16)));

    // Second handled spellclick: repeatable InvokerCast fires again (HP 880 -> 760),
    // while NOT_REPEATABLE SetFaction stays suppressed (only 1 action executed).
    let second = dispatch_creature_spell_click_smart_ai_like_cpp(
        map_id,
        instance_id,
        creature_guid,
        clicker.guid,
        true,
        &catalogs,
        &manager,
        &registry,
        |_| None,
    );
    assert_eq!(second.events_processed, 1);
    assert_eq!(second.casts_executed, 1);
    assert_eq!(second.actions_executed, 1);
    {
        let mgr = manager.lock().unwrap();
        let c = mgr
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap();
        assert_eq!(c.unit().data().health, 760);
    }
}

#[test]
fn non_creature_smart_pending_casts_player_and_gameobject_with_have_at_client_like_cpp() {
    let map_id = 571_u16;
    let instance_id = 0_u32;
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let caster_player = spawn_simple_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 77_301),
        "SelfCaster",
        map_id,
        instance_id,
        Position::new(2.0, 0.0, 0.0, 0.0),
    );
    let viewer_sees_go = spawn_simple_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 77_302),
        "SeesGo",
        map_id,
        instance_id,
        Position::new(4.0, 0.0, 0.0, 0.0),
    );
    let viewer_blind_go = spawn_simple_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 77_303),
        "BlindGo",
        map_id,
        instance_id,
        Position::new(6.0, 0.0, 0.0, 0.0),
    );

    let go_entry = 77_800_u32;
    let go_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 1, 0, map_id, 0, go_entry, 77_800);
    // viewer_sees_go sees the GameObject; caster_player (the target!) and viewer_blind_go do NOT.
    viewer_sees_go.visible.insert(go_guid);
    viewer_sees_go.visible.insert(caster_player.guid);

    {
        let mut mgr = manager.lock().unwrap();
        let map_entry = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(go_guid);
        go.world_mut().object_mut().set_entry(go_entry);
        go.world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        go.world_mut().relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        map_entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
    }

    let mut spells = SpellStore::new();
    // Spell 77_600: Player self-heal with 10s recovery & 1.5s GCD.
    spells.insert(
        77_600,
        SpellInfo {
            spell_id: 77_600,
            cast_time_ms: 0,
            cooldown_ms: 1_500,
            recovery_time_ms: 10_000,
            effect_type: SPELL_EFFECT_HEAL,
            effect_base_points: 200,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_HEAL,
                effect_base_points: 200,
                ..Default::default()
            }],
        },
    );
    // Spell 77_601: GameObject damage + aura debuff onto player.
    spells.insert(
        77_601,
        SpellInfo {
            spell_id: 77_601,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 100,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_MOD_DECREASE_SPEED),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![
                SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: 100,
                    ..Default::default()
                },
                SpellEffectInfo {
                    effect_index: 1,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_MOD_DECREASE_SPEED,
                    effect_base_points: -25,
                    ..Default::default()
                },
            ],
        },
    );
    spells.insert_spell_duration_index_like_cpp(77_601, 0, 12);
    let durations = SpellDurationStore::from_entries([SpellDurationEntry {
        id: 12,
        duration: 8_000,
        duration_per_level: 0,
        max_duration: 8_000,
    }]);

    // 1. Player caster cooldown & SMARTCAST_TRIGGERED (`0x02`) + dead player guard.
    let pending_self_heal = SmartScriptPendingCastLikeCpp {
        map_id,
        instance_id,
        caster_guid: caster_player.guid,
        spell_id: 77_600,
        cast_flags: 0,
        self_cast: true,
        invoker_cast: false,
        invoker_guid: Some(caster_player.guid),
    };
    {
        let mut mgr = manager.lock().unwrap();
        let first = execute_smart_pending_casts_at_ms_like_cpp(
            &mut mgr,
            std::slice::from_ref(&pending_self_heal),
            Some(&spells),
            Some(&durations),
            None,
            100_000,
        );
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].heal_applied, 200);
        assert_eq!(
            mgr.find_map(u32::from(map_id), instance_id)
                .unwrap()
                .map()
                .get_typed_player(caster_player.guid)
                .unwrap()
                .unit()
                .data()
                .health,
            1_700
        );

        // Second non-triggered cast at +1s blocked by 10s spell cooldown.
        let blocked = execute_smart_pending_casts_at_ms_like_cpp(
            &mut mgr,
            std::slice::from_ref(&pending_self_heal),
            Some(&spells),
            Some(&durations),
            None,
            101_000,
        );
        assert!(blocked.is_empty());

        // Triggered cast (`SMARTCAST_TRIGGERED = 0x02`) bypasses cooldown (HP 1700 -> 1900).
        let mut triggered = pending_self_heal.clone();
        triggered.cast_flags = 0x02;
        let bypassed = execute_smart_pending_casts_at_ms_like_cpp(
            &mut mgr,
            &[triggered],
            Some(&spells),
            Some(&durations),
            None,
            101_000,
        );
        assert_eq!(bypassed.len(), 1);
        assert_eq!(bypassed[0].heal_applied, 200);

        // Dead player caster is skipped even when triggered.
        mgr.find_map_mut(u32::from(map_id), instance_id)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_player.guid)
            .unwrap()
            .unit_mut()
            .set_death_state(DeathState::Dead);
        let mut dead_cast = pending_self_heal.clone();
        dead_cast.cast_flags = 0x02;
        let dead_res = execute_smart_pending_casts_at_ms_like_cpp(
            &mut mgr,
            &[dead_cast],
            Some(&spells),
            Some(&durations),
            None,
            102_000,
        );
        assert!(dead_res.is_empty());

        // Revive player at 1900 HP for GameObject test.
        let p = mgr
            .find_map_mut(u32::from(map_id), instance_id)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(caster_player.guid)
            .unwrap();
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_health(1_900);

        // Negative guard (`SmartScript.cpp:582`): GameObject casting onto non-Unit (GameObject) target is skipped.
        let go_to_go = SmartScriptPendingCastLikeCpp {
            map_id,
            instance_id,
            caster_guid: go_guid,
            spell_id: 77_601,
            cast_flags: 0,
            self_cast: false,
            invoker_cast: true,
            invoker_guid: Some(go_guid),
        };
        assert!(
            execute_smart_pending_casts_at_ms_like_cpp(
                &mut mgr,
                &[go_to_go],
                Some(&spells),
                Some(&durations),
                None,
                103_000,
            )
            .is_empty()
        );
    }

    // 2. GameObject-origin `SMART_ACTION_CAST` (`11`) via `dispatch_game_event_smart_ai_scripts_like_cpp`
    //    targeting closest player within 10y (`SmartTargetType::ClosestPlayer`).
    let mut go_event_cast = smart_row(
        i64::from(go_entry),
        SmartScriptType::GameObject,
        0,
        SmartEventType::GameEventStart,
        SmartActionType::Cast,
        SmartTargetType::ClosestPlayer,
    );
    go_event_cast.event_params[0] = 55;
    go_event_cast.action_params[0] = 77_601;
    go_event_cast.target_params[0] = 10; // 10y range

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(Arc::new(SmartScriptStore::from_rows(vec![go_event_cast])))
        .with_spell_store_like_cpp(Arc::new(spells))
        .with_spell_duration_store_like_cpp(Arc::new(durations));

    let summary = {
        let mut mgr = manager.lock().unwrap();
        dispatch_game_event_smart_ai_scripts_like_cpp(
            &mut mgr,
            55,
            true,
            &catalogs,
            Some(&registry),
        )
    };
    assert_eq!(summary.gameobjects_dispatched, 1);
    assert!(summary.packets_delivered > 0);
    {
        let mgr = manager.lock().unwrap();
        let target = mgr
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_player(caster_player.guid)
            .unwrap();
        assert_eq!(target.unit().data().health, 1_800);
        assert!(
            target
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == 77_601
                    && a.caster_guid == go_guid
                    && a.duration_total == 8_000)
        );
    }

    // HaveAtClient parity for GameObject caster:
    // - viewer_sees_go (has go_guid in visible) receives SpellGo.
    // - viewer_blind_go (does NOT have go_guid in visible) receives NO SpellGo.
    // - caster_player (the target, does NOT have go_guid in visible) receives NO SpellGo,
    //   but STILL receives AuraUpdate on itself!
    let sees_go_ops: Vec<u16> = drain_opcodes(&viewer_sees_go.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    let blind_go_ops: Vec<u16> = drain_opcodes(&viewer_blind_go.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    let target_ops: Vec<u16> = drain_opcodes(&caster_player.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(sees_go_ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(!blind_go_ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(!target_ops.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(target_ops.contains(&(ServerOpcodes::AuraUpdate as u16)));

    // 3. Deferred `SMART_ACTION_SELF_CAST` (`85`) with `SMARTCAST_AURA_NOT_PRESENT` (`0x20`):
    //    Event 56 triggers `SelfCast` of spell 77_601 on `ClosestPlayer` (`caster_player`).
    //    Because `caster_player` ALREADY has aura 77_601 from the GO cast above, the cast is
    //    suppressed (HP stays 1800); clearing the aura lets the next `SelfCast` execute (HP -> 1700).
    let mut self_cast_row = smart_row(
        i64::from(go_entry),
        SmartScriptType::GameObject,
        1,
        SmartEventType::GameEventStart,
        SmartActionType::SelfCast,
        SmartTargetType::ClosestPlayer,
    );
    self_cast_row.event_params[0] = 56;
    self_cast_row.action_params[0] = 77_601;
    self_cast_row.action_params[1] = 0x20; // SMARTCAST_AURA_NOT_PRESENT
    self_cast_row.target_params[0] = 10;

    let self_cast_catalogs = catalogs
        .clone()
        .with_smart_scripts_like_cpp(Arc::new(SmartScriptStore::from_rows(vec![self_cast_row])));
    // Re-create fresh runtime state so event 1 loads on the GO.
    let self_cast_catalogs = CreatureTextCatalogsLikeCpp {
        smart_runtime_state: Arc::new(Mutex::new(Default::default())),
        ..self_cast_catalogs
    };

    {
        let mut mgr = manager.lock().unwrap();
        let skipped = dispatch_game_event_smart_ai_scripts_like_cpp(
            &mut mgr,
            56,
            true,
            &self_cast_catalogs,
            Some(&registry),
        );
        assert_eq!(skipped.gameobjects_dispatched, 1);
        assert_eq!(skipped.packets_delivered, 0);
        assert_eq!(
            mgr.find_map(u32::from(map_id), instance_id)
                .unwrap()
                .map()
                .get_typed_player(caster_player.guid)
                .unwrap()
                .unit()
                .data()
                .health,
            1_800
        );

        // Clear aura 77_601 (both applied & runtime applications) on caster_player, then fire event 56 again -> executes SelfCast!
        {
            let auras = &mut mgr
                .find_map_mut(u32::from(map_id), instance_id)
                .unwrap()
                .map_mut()
                .get_typed_player_mut(caster_player.guid)
                .unwrap()
                .unit_mut()
                .subsystems_mut()
                .auras;
            auras.remove_auras_due_to_spell_like_cpp(77_601, ObjectGuid::EMPTY, 0);
            auras.clear_runtime_applications_like_cpp();
        }

        let executed = dispatch_game_event_smart_ai_scripts_like_cpp(
            &mut mgr,
            56,
            true,
            &self_cast_catalogs,
            Some(&registry),
        );
        assert_eq!(executed.gameobjects_dispatched, 1);
        assert!(executed.packets_delivered > 0);
        assert_eq!(
            mgr.find_map(u32::from(map_id), instance_id)
                .unwrap()
                .map()
                .get_typed_player(caster_player.guid)
                .unwrap()
                .unit()
                .data()
                .health,
            1_700
        );
    }

    // Keep unused import check clean while validating delivery helper compiles in integration scope.
    let _ = (
        append_executed_smart_cast_deliveries_like_cpp as fn(_, _, _, _, _, _),
        deliver_creature_text_packets_like_cpp as fn(_, _) -> usize,
    );
}
