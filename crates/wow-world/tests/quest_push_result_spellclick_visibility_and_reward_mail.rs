// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.172 integration tests:
//! 1. `CMSG_QUEST_PUSH_RESULT` online sharer `SMSG_QUEST_PUSH_RESULT` delivery on
//!    `CONNECTION_TYPE_REALM` (`QuestHandler.cpp:758-768`, `Player.cpp:16730-16747`,
//!    `Opcodes.cpp:1965`).
//! 2. `Player::CanSeeSpellClickOn` (`Player.cpp:26289-26308`, `ObjectMgr.cpp:184-217`,
//!    `Unit.cpp:11382-11418`): `SPELL_CLICK_USER_PARTY`, `SPELL_CLICK_USER_RAID`, and
//!    own-summon `SPELL_CLICK_USER_FRIEND` visibility filtering.
//! 3. `Player::RewardQuest` `RewardMailTemplateId` (`Player.cpp:14796-14805`,
//!    `Mail.cpp:105-285`): `MailDraftLikeCpp::prepare_items_like_cpp` (`LootTemplates_Mail`
//!    rolling, template `123` 100g grant), atomic `PlayerMailPersistencePortLikeCpp`
//!    commit-before-apply (including rollback), canonical `Player` mail + item delivery,
//!    and `SMSG_NOTIFY_RECEIVED_MAIL` on realm socket.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::mail::{mail_check_mask, mail_message_type};
use wow_constants::{ClientOpcodes, DeathState, InventoryType, ItemClass, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::ConditionEntriesByTypeStore;
use wow_data::item::{ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestTemplate,
};
use wow_data::spell_click::{
    NpcSpellClickRowLikeCpp, NpcSpellClickStoreLikeCpp, SPELL_CLICK_USER_FRIEND_LIKE_CPP,
    SPELL_CLICK_USER_PARTY_LIKE_CPP, SPELL_CLICK_USER_RAID_LIKE_CPP,
    UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP,
};
use wow_entities::{Creature, MapObjectRecord, Player, PlayerGroupState};
use wow_loot::{LootStore, LootStoreItem, LootStoreKind, LootStores, LootTemplateRow};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_persistence::{
    MailExpirySweepSummaryLikeCpp, MailPersistenceOutcomeLikeCpp, MailRecipientLookupLikeCpp,
    MailReturnPersistenceRequestLikeCpp, MailSendPersistenceRequestLikeCpp,
    MailStateUpdatePersistenceRequestLikeCpp, MailTakeItemPersistenceRequestLikeCpp,
    MailTakeMoneyPersistenceRequestLikeCpp, PersistenceFutureLikeCpp,
    PlayerMailPersistencePortLikeCpp,
};
use wow_social::group::{GroupInfo, GroupMemberSlotLikeCpp, GroupRegistry, PendingInvites};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    PlayerPersistenceCapabilitiesLikeCpp, SessionHandlerCatalogsLikeCpp,
    SessionPersistencePortsLikeCpp, WorldSession,
};
use wow_world_application::finish_quest_reward_spells_and_update_like_cpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::spell_click_values::RepresentedCanSeeSpellClickOutcomeLikeCpp;
use wow_world_quest::QuestSessionHostLikeCpp;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn sparse_template(max_stack: i32, max_durability: u32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable: max_stack,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 0.0,
        price_random_value: 0.0,
        max_durability,
        other_faction_item_id: 0,
        content_tuning_id: 0,
        player_level_to_item_level_curve_id: 0,
        limit_category: 0,
        instance_bound: 0,
        zone_bound: [0; 2],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: 0,
        container_slots: 0,
        inventory_type: 0,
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
    flume::Receiver<Vec<u8>>,
) {
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_send_tx, realm_send_rx) = flume::unbounded();
    let (_pkt_tx, pkt_rx) = flume::unbounded();
    let (command_tx, _command_rx) = flume::unbounded();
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

    (session, send_rx, realm_send_rx)
}

fn spawn_spellclick_summon(
    canonical_maps: &Arc<Mutex<MapManager>>,
    map_id: u16,
    counter: i64,
    entry: u32,
    is_summon: bool,
    owner_guid: Option<ObjectGuid>,
) -> ObjectGuid {
    let guid = ObjectGuid::create_creature_like_cpp(1, map_id, entry, counter);
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), 0)
        .unwrap();
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 0.0, 0.0, 0.0));
    creature
        .unit_mut()
        .set_npc_flags_like_cpp(UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32);
    creature.ai_ownership_mut().npc_flags = UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP as u32;
    creature.unit_mut().set_level(80);
    creature.unit_mut().set_max_health(1_000);
    creature.unit_mut().set_health(1_000);
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.set_summon_like_cpp(is_summon);
    creature.unit_mut().subsystems_mut().control.owner_guid = owner_guid;
    creature.unit_mut().world_mut().object_mut().add_to_world();

    let mut mgr = canonical_maps.lock().unwrap();
    mgr.create_world_map(u32::from(map_id), 0);
    mgr.find_map_mut(u32::from(map_id), 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
    guid
}

fn minimal_quest_template(id: u32) -> QuestTemplate {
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
        flags: 0,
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

#[derive(Default)]
struct RecordingMailPort {
    next_id: AtomicU64,
    fail_commits: AtomicBool,
    sends: Mutex<Vec<MailSendPersistenceRequestLikeCpp>>,
}

impl RecordingMailPort {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            next_id: AtomicU64::new(500),
            ..Default::default()
        })
    }
}

impl PlayerMailPersistencePortLikeCpp for RecordingMailPort {
    fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(id) })
    }

    fn lookup_recipient_by_name_like_cpp(
        &self,
        _normalized_name: String,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<MailRecipientLookupLikeCpp>, String>> {
        Box::pin(async { Ok(None) })
    }

    fn persist_send_mail_like_cpp(
        &self,
        request: MailSendPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        self.sends.lock().unwrap().push(request);
        let outcome = if self.fail_commits.load(Ordering::SeqCst) {
            MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: "injected quest reward mail rollback".into(),
            }
        } else {
            MailPersistenceOutcomeLikeCpp::Committed
        };
        Box::pin(async move { outcome })
    }

    fn persist_take_money_like_cpp(
        &self,
        _request: MailTakeMoneyPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
    }

    fn persist_take_item_like_cpp(
        &self,
        _request: MailTakeItemPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
    }

    fn persist_return_mail_like_cpp(
        &self,
        _request: MailReturnPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
    }

    fn persist_update_mail_state_like_cpp(
        &self,
        _request: MailStateUpdatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async { MailPersistenceOutcomeLikeCpp::Committed })
    }

    fn return_or_delete_old_mails_like_cpp(
        &self,
        _now_unix_secs: i64,
        _online_receiver_guids: Vec<u64>,
        _server_up: bool,
    ) -> PersistenceFutureLikeCpp<'_, Result<MailExpirySweepSummaryLikeCpp, String>> {
        Box::pin(async { Ok(MailExpirySweepSummaryLikeCpp::default()) })
    }
}

#[tokio::test]
async fn quest_push_result_delivers_smsg_to_online_sharer_on_realm_socket_like_cpp() {
    const QUEST_PUSH_REASON_ACCEPTED: u8 = 5;
    const QUEST_PUSH_REASON_DECLINED: u8 = 6;

    let canonical_maps = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_registry = Arc::new(PlayerRegistry::new());
    player_registry.bind_canonical_map_manager(Arc::clone(&canonical_maps));
    let group_registry = Arc::new(GroupRegistry::new());

    let sharer_guid = ObjectGuid::create_player(1, 72_101);
    let receiver_guid = ObjectGuid::create_player(1, 72_102);

    let (_sharer, sharer_inst_rx, sharer_realm_rx) = build_session_with_player(
        72_101,
        sharer_guid,
        "Sharer",
        571,
        Arc::clone(&canonical_maps),
        Arc::clone(&player_registry),
        Arc::clone(&group_registry),
    );
    let (mut receiver, _recv_inst_rx, _recv_realm_rx) = build_session_with_player(
        72_102,
        receiver_guid,
        "Receiver",
        571,
        Arc::clone(&canonical_maps),
        Arc::clone(&player_registry),
        Arc::clone(&group_registry),
    );

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // Positive: receiver responds to sharer's pending shared quest.
    receiver.core().with_owned_player_mut_like_cpp(|player| {
        player
            .gameplay_state_mut()
            .quests
            .set_pending_share_like_cpp(Some((sharer_guid, 9101)));
    });
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&sharer_guid);
    pkt.write_uint32(9101);
    pkt.write_uint8(QUEST_PUSH_REASON_ACCEPTED);
    dispatch(
        &mut receiver,
        &catalogs,
        ClientOpcodes::QuestPushResult,
        pkt,
    )
    .await;

    let realm_packets = drain_opcodes(&sharer_realm_rx);
    let inst_packets = drain_opcodes(&sharer_inst_rx);
    assert!(
        inst_packets.is_empty(),
        "SMSG_QUEST_PUSH_RESULT must route on CONNECTION_TYPE_REALM, not instance socket"
    );
    assert_eq!(realm_packets.len(), 1);
    assert_eq!(realm_packets[0].0, ServerOpcodes::QuestPushResult as u16);

    let mut resp = WorldPacket::from_bytes(&realm_packets[0].1[2..]);
    let sender_guid = resp.read_packed_guid().unwrap();
    let result = resp.read_uint8().unwrap();
    let title_len = resp.read_bits(9).unwrap();
    let quest_title = resp.read_string(title_len as usize).unwrap();
    assert_eq!(sender_guid, receiver_guid);
    assert_eq!(result, QUEST_PUSH_REASON_ACCEPTED);
    assert_eq!(quest_title, "");

    // Negative: sender mismatch clears pending sharing without notifying any sharer.
    let wrong_sender = ObjectGuid::create_player(1, 72_999);
    receiver.core().with_owned_player_mut_like_cpp(|player| {
        player
            .gameplay_state_mut()
            .quests
            .set_pending_share_like_cpp(Some((sharer_guid, 9102)));
    });
    let mut bad_pkt = WorldPacket::new_empty();
    bad_pkt.write_packed_guid(&wrong_sender);
    bad_pkt.write_uint32(9102);
    bad_pkt.write_uint8(QUEST_PUSH_REASON_DECLINED);
    dispatch(
        &mut receiver,
        &catalogs,
        ClientOpcodes::QuestPushResult,
        bad_pkt,
    )
    .await;

    assert!(drain_opcodes(&sharer_realm_rx).is_empty());
    let pending_after = receiver.core().with_owned_player_like_cpp(|player| {
        player.gameplay_state().quests.pending_share_like_cpp()
    });
    assert_eq!(pending_after, Some(None));
}

#[test]
fn can_see_spell_click_enforces_party_raid_and_own_summon_visibility_like_cpp() {
    let canonical_maps = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_registry = Arc::new(PlayerRegistry::new());
    player_registry.bind_canonical_map_manager(Arc::clone(&canonical_maps));
    let group_registry = Arc::new(GroupRegistry::new());

    let viewer_guid = ObjectGuid::create_player(1, 72_201);
    let same_sub_ally = ObjectGuid::create_player(1, 72_202);
    let other_sub_ally = ObjectGuid::create_player(1, 72_203);
    let outsider_guid = ObjectGuid::create_player(1, 72_204);

    // Build a raid group: subgroup 0 has viewer + same_sub_ally, subgroup 1 has other_sub_ally.
    let mut group = GroupInfo::new(viewer_guid);
    group.group_guid = 72_777;
    group.group_flags |= 0x0002; // GROUP_FLAG_RAID
    group.members = vec![viewer_guid, same_sub_ally, other_sub_ally];
    group.member_slots = vec![
        GroupMemberSlotLikeCpp {
            guid: viewer_guid,
            name: "Viewer".to_string(),
            race: 1,
            class: 1,
            subgroup: 0,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
        GroupMemberSlotLikeCpp {
            guid: same_sub_ally,
            name: "SameSub".to_string(),
            race: 1,
            class: 1,
            subgroup: 0,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
        GroupMemberSlotLikeCpp {
            guid: other_sub_ally,
            name: "OtherSub".to_string(),
            race: 1,
            class: 1,
            subgroup: 1,
            flags: 0,
            roles: 0,
            ready_checked: false,
        },
    ];
    group_registry.register_group_like_cpp(72_777, group);

    let (mut session, _inst_rx, _realm_rx) = build_session_with_player(
        72_201,
        viewer_guid,
        "Viewer",
        571,
        Arc::clone(&canonical_maps),
        Arc::clone(&player_registry),
        Arc::clone(&group_registry),
    );
    session.core().with_owned_player_mut_like_cpp(|player| {
        player.gameplay_state_mut().group = Some(PlayerGroupState {
            group_guid: ObjectGuid::new(((HighGuid::Party as i64) << 58) | (1_i64 << 42), 72_777),
            leader_guid: viewer_guid,
            role_mask: 0,
            subgroup: 0,
        });
    });
    session.set_condition_store(Arc::new(ConditionEntriesByTypeStore::default()));
    session.set_npc_spell_click_store(Arc::new(NpcSpellClickStoreLikeCpp::from_rows_like_cpp(
        [
            NpcSpellClickRowLikeCpp {
                npc_entry: 8101,
                spell_id: 9101,
                cast_flags: 0,
                user_type: SPELL_CLICK_USER_PARTY_LIKE_CPP,
            },
            NpcSpellClickRowLikeCpp {
                npc_entry: 8102,
                spell_id: 9102,
                cast_flags: 0,
                user_type: SPELL_CLICK_USER_RAID_LIKE_CPP,
            },
            NpcSpellClickRowLikeCpp {
                npc_entry: 8103,
                spell_id: 9103,
                cast_flags: 0,
                user_type: SPELL_CLICK_USER_FRIEND_LIKE_CPP,
            },
        ],
        |entry| matches!(entry, 8101..=8103),
        |spell| matches!(spell, 9101..=9103),
    )));

    let party_same_sub =
        spawn_spellclick_summon(&canonical_maps, 571, 1, 8101, true, Some(same_sub_ally));
    let party_other_sub =
        spawn_spellclick_summon(&canonical_maps, 571, 2, 8101, true, Some(other_sub_ally));
    let party_own_summon =
        spawn_spellclick_summon(&canonical_maps, 571, 3, 8101, true, Some(viewer_guid));
    let party_unowned = spawn_spellclick_summon(&canonical_maps, 571, 4, 8101, false, None);
    let raid_other_sub =
        spawn_spellclick_summon(&canonical_maps, 571, 5, 8102, true, Some(other_sub_ally));
    let raid_outsider =
        spawn_spellclick_summon(&canonical_maps, 571, 6, 8102, true, Some(outsider_guid));
    let friend_own_summon =
        spawn_spellclick_summon(&canonical_maps, 571, 7, 8103, true, Some(viewer_guid));

    assert_eq!(
        session.represented_can_see_spell_click_on_creature_like_cpp(party_same_sub),
        RepresentedCanSeeSpellClickOutcomeLikeCpp::Visible,
        "SPELL_CLICK_USER_PARTY must be visible to same-subgroup ally"
    );
    assert_eq!(
        session.represented_can_see_spell_click_on_creature_like_cpp(party_other_sub),
        RepresentedCanSeeSpellClickOutcomeLikeCpp::Hidden,
        "SPELL_CLICK_USER_PARTY must be hidden across different raid subgroups"
    );
    assert_eq!(
        session.represented_can_see_spell_click_on_creature_like_cpp(party_own_summon),
        RepresentedCanSeeSpellClickOutcomeLikeCpp::Visible,
        "SPELL_CLICK_USER_PARTY must be visible on own summon"
    );
    assert_eq!(
        session.represented_can_see_spell_click_on_creature_like_cpp(party_unowned),
        RepresentedCanSeeSpellClickOutcomeLikeCpp::Hidden,
        "SPELL_CLICK_USER_PARTY must be hidden on non-player unowned creature"
    );
    assert_eq!(
        session.represented_can_see_spell_click_on_creature_like_cpp(raid_other_sub),
        RepresentedCanSeeSpellClickOutcomeLikeCpp::Visible,
        "SPELL_CLICK_USER_RAID must be visible across raid subgroups"
    );
    assert_eq!(
        session.represented_can_see_spell_click_on_creature_like_cpp(raid_outsider),
        RepresentedCanSeeSpellClickOutcomeLikeCpp::Hidden,
        "SPELL_CLICK_USER_RAID must be hidden for non-raid outsider summon"
    );
    assert_eq!(
        session.represented_can_see_spell_click_on_creature_like_cpp(friend_own_summon),
        RepresentedCanSeeSpellClickOutcomeLikeCpp::Visible,
        "SPELL_CLICK_USER_FRIEND on own summon must be visible without faction store"
    );
}

#[tokio::test]
async fn reward_quest_mail_template_persists_rolls_mail_loot_and_respects_rollback_like_cpp() {
    let canonical_maps = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_registry = Arc::new(PlayerRegistry::new());
    player_registry.bind_canonical_map_manager(Arc::clone(&canonical_maps));
    let group_registry = Arc::new(GroupRegistry::new());

    let player_guid = ObjectGuid::create_player(1, 72_301);
    let (mut session, _inst_rx, realm_rx) = build_session_with_player(
        72_301,
        player_guid,
        "MailHero",
        571,
        Arc::clone(&canonical_maps),
        Arc::clone(&player_registry),
        Arc::clone(&group_registry),
    );

    let mail_port = RecordingMailPort::new();
    session.set_required_persistence_capabilities_like_cpp(
        SessionPersistencePortsLikeCpp::required_like_cpp(
            Default::default(),
            PlayerPersistenceCapabilitiesLikeCpp::default()
                .with_player_mail_like_cpp(mail_port.clone()),
            Default::default(),
            Default::default(),
        ),
    );

    session.set_item_store(Arc::new(ItemStore::from_records([
        ItemRecord {
            id: 6948,
            class_id: ItemClass::Miscellaneous as u8,
            subclass_id: 0,
            material: 0,
            inventory_type: InventoryType::NonEquip as i8,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
        ItemRecord {
            id: 2589,
            class_id: ItemClass::Miscellaneous as u8,
            subclass_id: 0,
            material: 0,
            inventory_type: InventoryType::NonEquip as i8,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        },
    ])));
    session.set_item_stats_store(Arc::new(ItemStatsStore::from_sparse_templates([
        (6948, sparse_template(1, 0)),
        (2589, sparse_template(20, 0)),
    ])));

    let mut mail_store = LootStore::for_kind_like_cpp(LootStoreKind::Mail);
    mail_store
        .load_rows_like_cpp(
            [
                LootTemplateRow {
                    entry: 123,
                    item: LootStoreItem {
                        item_id: 6948,
                        reference: 0,
                        chance: 100.0,
                        needs_quest: false,
                        loot_mode: 1,
                        group_id: 0,
                        min_count: 1,
                        max_count: 1,
                    },
                },
                LootTemplateRow {
                    entry: 123,
                    item: LootStoreItem {
                        item_id: 2589,
                        reference: 0,
                        chance: 100.0,
                        needs_quest: false,
                        loot_mode: 1,
                        group_id: 0,
                        min_count: 5,
                        max_count: 5,
                    },
                },
            ],
            |_| true,
        )
        .unwrap();
    let mut loot_stores = LootStores::new();
    loot_stores.insert(LootStoreKind::Mail, mail_store);
    session.set_loot_stores(Arc::new(loot_stores));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 7000);

    // 1. Positive: RewardMailTemplateId 123 (100g + 2 rolled items) + explicit sender entry + delay.
    let mut quest = minimal_quest_template(7701);
    quest.reward_mail_template_id = 123;
    quest.reward_mail_delay_secs = 300;
    quest.reward_mail_sender_entry = 4444;
    let creature_giver = ObjectGuid::create_creature_like_cpp(1, 571, 1111, 1);

    finish_quest_reward_spells_and_update_like_cpp(&mut session, &item_gen, &quest, creature_giver)
        .await;

    let sends = mail_port.sends.lock().unwrap().clone();
    assert_eq!(sends.len(), 1);
    let persisted = &sends[0];
    assert_eq!(persisted.mail.mail_id, 500);
    assert_eq!(
        persisted.mail.message_type,
        mail_message_type::MAIL_CREATURE
    );
    assert_eq!(persisted.mail.sender, 4444);
    assert_eq!(persisted.mail.receiver, player_guid.counter() as u64);
    assert_eq!(persisted.mail.mail_template_id, 123);
    assert_eq!(
        persisted.mail.money, 1_000_000,
        "C++ Mail.cpp:113 template 123 grants 100g"
    );
    assert_eq!(
        persisted.mail.checked,
        mail_check_mask::MAIL_CHECK_MASK_HAS_BODY as u8
    );
    assert!(persisted.mail.has_items);
    assert_eq!(persisted.items.len(), 2);
    for transfer in &persisted.items {
        let created = transfer
            .create_instance
            .as_ref()
            .expect("rolled mail item must carry item_instance insert payload");
        assert_eq!(created.item_guid, transfer.item_guid);
        assert_eq!(created.owner_guid, player_guid.counter() as u64);
    }

    let (mail_count, first_mail_items, attached_present) = session
        .core()
        .with_owned_player_like_cpp(|player| {
            let mails = player.mails_like_cpp();
            let first = mails.first().expect("canonical player should receive mail");
            assert_eq!(first.mail_id, 500);
            assert_eq!(first.template_id, Some(123));
            assert_eq!(first.money, 1_000_000);
            assert_eq!(
                first.checked_flags,
                mail_check_mask::MAIL_CHECK_MASK_HAS_BODY
            );
            let all_items_stored = first
                .items
                .iter()
                .all(|rec| player.mail_item_like_cpp(rec.item_guid).is_some());
            (mails.len(), first.items.len(), all_items_stored)
        })
        .unwrap();
    assert_eq!(mail_count, 1);
    assert_eq!(first_mail_items, 2);
    assert!(attached_present);

    let realm_pkts = drain_opcodes(&realm_rx);
    let notify = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::NotifyReceivedMail as u16)
        .expect("SMSG_NOTIFY_RECEIVED_MAIL must be sent on realm socket");
    let mut notify_pkt = WorldPacket::from_bytes(&notify.1[2..]);
    let delay = notify_pkt.read_float().unwrap();
    assert!((delay - 300.0).abs() < 0.01);

    // 2. Positive: GameObject quest giver fallback + empty mail loot template.
    let mut go_quest = minimal_quest_template(7702);
    go_quest.reward_mail_template_id = 77;
    go_quest.reward_mail_delay_secs = 0;
    let go_giver = ObjectGuid::create_gameobject_like_cpp(1, 571, 2222, 1);
    finish_quest_reward_spells_and_update_like_cpp(&mut session, &item_gen, &go_quest, go_giver)
        .await;

    let sends = mail_port.sends.lock().unwrap().clone();
    assert_eq!(sends.len(), 2);
    assert_eq!(
        sends[1].mail.message_type,
        mail_message_type::MAIL_GAMEOBJECT
    );
    assert_eq!(sends[1].mail.sender, 2222);
    assert_eq!(sends[1].mail.mail_template_id, 77);
    assert_eq!(sends[1].mail.money, 0);
    assert!(!sends[1].mail.has_items);
    let _ = drain_opcodes(&realm_rx);

    // 3. Negative: persistence rollback leaves canonical inbox & realm socket untouched.
    mail_port.fail_commits.store(true, Ordering::SeqCst);
    let mut fail_quest = minimal_quest_template(7703);
    fail_quest.reward_mail_template_id = 123;
    finish_quest_reward_spells_and_update_like_cpp(
        &mut session,
        &item_gen,
        &fail_quest,
        creature_giver,
    )
    .await;

    let after_rollback_count = session
        .core()
        .with_owned_player_like_cpp(|player| player.mails_like_cpp().len())
        .unwrap();
    assert_eq!(
        after_rollback_count, 2,
        "commit-before-apply must leave canonical inbox unchanged on rollback"
    );
    assert!(
        drain_opcodes(&realm_rx)
            .iter()
            .all(|(op, _)| *op != ServerOpcodes::NotifyReceivedMail as u16),
        "rolled-back reward mail must not emit SMSG_NOTIFY_RECEIVED_MAIL"
    );
}
