// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.134 integration tests:
//! 1. `CMSG_PARTY_UNINVITE` on `GROUP_FLAG_LFG` groups (`Player.cpp:25122-25151`,
//!    `LFGScripts.cpp:162-170`, `LFGMgr.cpp:1260-1285`): non-leader can vote-kick the leader,
//!    all 5 members including victim receive `SMSG_LFG_BOOT_PLAYER` (`0x2A35`) on realm,
//!    duplicate uninvite returns `PARTY_LFG_BOOT_IN_PROGRESS` (`22`), and `kicks_left == 0`
//!    takes priority with `PARTY_LFG_BOOT_LIMIT` (`20`).
//! 2. `CMSG_DF_BOOT_PLAYER_VOTE` kick-on-pass (`LFGMgr.cpp:1341-1346`, `LFGScripts.cpp:183-204`,
//!    `Group.cpp:580-665`): removes victim from `GroupRegistry` & `GLOBAL_LFG_MANAGER`,
//!    decrements `lfg_kicks_left_like_cpp`, rotates leader & persists `DeleteMember` +
//!    `UpdateLeader`, clears `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) without Deserter (`71041`),
//!    emits `SMSG_LFG_UPDATE_STATUS(LEADER_UNK1 = 1, is_party = true)`, delivers
//!    `ApplyGroupRemovalLikeCpp` with `lfg_teleport_out_dungeon_map_id = Some(574)` which
//!    teleports the victim back to `bg_entry_point` and sends `SMSG_GROUP_UNINVITE`,
//!    broadcasts `SMSG_PARTY_UPDATE`, and emits `SMSG_LFG_OFFER_CONTINUE` (`0x2A34`) to the
//!    post-kick leader unless the dungeon is `FinishedDungeon`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::quest::QuestStore;
use wow_data::{
    LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp, LfgDungeonsEntry, LfgDungeonsStore,
    MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, MapObjectRecord, Player,
    PlayerBattlegroundEntryPointLikeCpp, PlayerGroupState,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::party::party_result;
use wow_persistence::{
    PersistenceFutureLikeCpp, RepresentedGroupPersistenceCommandLikeCpp,
    RepresentedGroupPersistenceOutcomeLikeCpp, RepresentedGroupPersistencePortLikeCpp,
    RepresentedGroupPersistenceRequestLikeCpp,
};
use wow_social::group::{
    GROUP_CATEGORY_INSTANCE_LIKE_CPP, GroupInfo, GroupLfgDbStateLikeCpp, GroupRegistry,
    LFG_STATE_DUNGEON_LIKE_CPP, LFG_STATE_FINISHED_DUNGEON_LIKE_CPP, PendingInvites,
};
use wow_social::lfg_group::convert_to_lfg_like_cpp;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::PlayerTeleportHostLikeCpp;
use wow_world_instances::lfg_manager::{
    LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP, LFG_UPDATETYPE_LEADER_UNK1_LIKE_CPP,
    init_global_lfg_boot_at_like_cpp, leave_global_lfg_player_like_cpp,
};
use wow_world_instances::{
    LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP, LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP,
};

const MAP_DALARAN: u32 = 571;
const MAP_UK: u32 = 574;
const DUNGEON_UK_ID: u32 = 202;

#[derive(Default)]
struct RecordingGroupPersistence {
    commands: Mutex<Vec<RepresentedGroupPersistenceCommandLikeCpp>>,
}

impl RepresentedGroupPersistencePortLikeCpp for RecordingGroupPersistence {
    fn persist_group_commands_like_cpp(
        &self,
        request: RepresentedGroupPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, RepresentedGroupPersistenceOutcomeLikeCpp> {
        let count = request.commands.len();
        self.commands.lock().unwrap().extend(request.commands);
        Box::pin(async move {
            RepresentedGroupPersistenceOutcomeLikeCpp::Applied {
                command_count: count,
            }
        })
    }
}

fn lfg_store_uk() -> Arc<LfgDungeonStoreLikeCpp> {
    let db2 = LfgDungeonsStore::from_entries([LfgDungeonsEntry {
        id: DUNGEON_UK_ID,
        name: "Utgarde Keep".to_string(),
        description: String::new(),
        type_id: 1,
        subtype: 1,
        faction: -1,
        min_level: 68,
        max_level: 80,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: MAP_UK as i16,
        difficulty_id: 1,
        min_gear: 0.0,
        group_id: 20,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 68,
        target_level_max: 80,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id: 0,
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
    let map_diff = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 1,
        message: String::new(),
        map_id: MAP_UK,
        difficulty_id: 1,
        lock_id: 0,
        reset_interval: 0,
        max_players: 5,
        flags: 0,
    }]);
    let built = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &map_diff,
        [LfgDungeonTemplateRowLikeCpp {
            dungeon_id: DUNGEON_UK_ID,
            position_x: 156.0,
            position_y: -86.0,
            position_z: 12.5,
            orientation: 0.0,
            required_item_level: 0,
        }],
        [],
        &QuestStore::default(),
    );
    Arc::new(built.store)
}

fn map_store_dalaran_and_uk() -> Arc<MapStore> {
    Arc::new(MapStore::from_entries([
        MapEntry {
            id: MAP_DALARAN,
            instance_type: 0,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: MAP_UK,
            instance_type: 1,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]))
}

async fn dispatch_client_packet(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("opcode must be registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn mk_party_uninvite(target: ObjectGuid, reason: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(true);
    pkt.write_bits(reason.len() as u32, 8);
    pkt.flush_bits();
    pkt.write_packed_guid(&target);
    pkt.write_uint8(GROUP_CATEGORY_INSTANCE_LIKE_CPP);
    pkt.write_bytes(reason.as_bytes());
    pkt.reset_read();
    pkt
}

fn mk_df_boot_vote(vote: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(vote);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

struct RegisteredPlayerFixture {
    guid: ObjectGuid,
    session: WorldSession,
    instance_rx: flume::Receiver<Vec<u8>>,
    realm_rx: flume::Receiver<Vec<u8>>,
}

#[allow(clippy::too_many_arguments)]
fn spawn_registered_player(
    registry: &Arc<PlayerRegistry>,
    manager: &Arc<Mutex<MapManager>>,
    groups: &Arc<GroupRegistry>,
    pending: &Arc<PendingInvites>,
    persistence: &Arc<RecordingGroupPersistence>,
    map_store: &Arc<MapStore>,
    low: u64,
    name: &str,
    map_id: u32,
    group_guid: u64,
    leader_guid: ObjectGuid,
    with_cooldown_aura: bool,
) -> RegisteredPlayerFixture {
    let guid = ObjectGuid::create_player(1, low as i64);
    let (_in_tx, in_rx) = flume::bounded(8);
    let (inst_tx, inst_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();

    let mut session = WorldSession::new(
        low as u32,
        name.to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        in_rx,
        inst_tx.clone(),
        build_dispatch_table(),
    );
    let dalaran_pos = Position::new(5804.0, 624.0, 647.0, 1.5);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(map_id, 0).unwrap();
        let mut p = Player::new(Some(low), false);
        p.unit_mut().world_mut().object_mut().create(guid);
        p.unit_mut().world_mut().set_map(map_id, 0).unwrap();
        p.unit_mut()
            .world_mut()
            .relocate(Position::new(100.0, 50.0, 10.0, 0.0));
        p.unit_mut().world_mut().object_mut().add_to_world();
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(10_000);
        p.unit_mut().set_health(10_000);
        p.gameplay_state_mut().group = Some(PlayerGroupState {
            group_guid: ObjectGuid::create_group(group_guid),
            leader_guid,
            role_mask: 0,
            subgroup: 0,
        });
        p.gameplay_state_mut().bg_entry_point = Some(PlayerBattlegroundEntryPointLikeCpp {
            map_id: MAP_DALARAN,
            position: dalaran_pos,
            mount_spell: 0,
            taxi_path: [0, 0],
        });
        if with_cooldown_aura {
            let auras = &mut p.unit_mut().subsystems_mut().auras;
            auras.add_applied(AppliedAuraRef {
                spell_id: LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP,
                caster_guid: guid,
                slot: 0,
                effect_mask: 0x01,
            });
            auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id: LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP as i32,
                difficulty_id: 0,
                caster_guid: guid,
                slot: 0,
                duration_total: 900_000,
                duration_remaining: 900_000,
                stack_count: 1,
                aura_flags: 0x0014,
                effect_mask: 0x01,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
        }
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(manager));
    session.set_map_store(Arc::clone(map_store));
    session.set_player_registry(Arc::clone(registry));
    session.set_group_registry(Arc::clone(groups), Arc::clone(pending));
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_represented_group_persistence_port_like_cpp(Arc::clone(persistence) as _);
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
        core.install_realm_send_channel_for_test(realm_tx.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let cmd_tx = session.session_command_tx();
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        low as u32,
        0,
        0,
        1,
        1,
        0,
        2,
        "enUS",
        Some(handle),
    );
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: map_id as u16,
                instance_id: 0,
                position: Position::new(100.0, 50.0, 10.0, 0.0),
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: inst_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    RegisteredPlayerFixture {
        guid,
        session,
        instance_rx: inst_rx,
        realm_rx,
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push((u16::from_le_bytes([bytes[0], bytes[1]]), bytes));
        }
    }
    out
}

fn decode_boot_summary(
    bytes: &[u8],
) -> (
    bool,
    bool,
    bool,
    bool,
    ObjectGuid,
    u32,
    u32,
    i32,
    u32,
    String,
) {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgBootPlayer as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let in_progress = pkt.read_bit().unwrap();
    let passed = pkt.read_bit().unwrap();
    let my_completed = pkt.read_bit().unwrap();
    let my_vote = pkt.read_bit().unwrap();
    let reason_len = pkt.read_bits(8).unwrap() as usize;
    let target = pkt.read_packed_guid().unwrap();
    let total_votes = pkt.read_uint32().unwrap();
    let boot_votes = pkt.read_uint32().unwrap();
    let time_left = pkt.read_int32().unwrap();
    let votes_needed = pkt.read_uint32().unwrap();
    let reason = String::from_utf8(pkt.read_bytes(reason_len).unwrap()).unwrap();
    (
        in_progress,
        passed,
        my_completed,
        my_vote,
        target,
        total_votes,
        boot_votes,
        time_left,
        votes_needed,
        reason,
    )
}

fn decode_party_result(bytes: &[u8]) -> u8 {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::PartyCommandResult as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let name_len = pkt.read_bits(9).unwrap() as usize;
    let _cmd = pkt.read_bits(4).unwrap();
    let result = pkt.read_bits(6).unwrap() as u8;
    let _result_data = pkt.read_uint32().unwrap();
    let _result_guid = pkt.read_packed_guid().unwrap();
    let _name = pkt.read_bytes(name_len).unwrap();
    result
}

#[tokio::test]
async fn party_uninvite_on_lfg_group_initiates_boot_and_enforces_in_progress_and_limit_priority() {
    let lfg_store = lfg_store_uk();
    let map_store = map_store_dalaran_and_uk();
    let registry = Arc::new(PlayerRegistry::new());
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(MAP_DALARAN, 0);
        mgr.create_world_map(MAP_UK, 0);
    }
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let groups = Arc::new(GroupRegistry::new());
    let pending = Arc::new(PendingInvites::default());
    let persistence = Arc::new(RecordingGroupPersistence::default());

    let p1_guid = ObjectGuid::create_player(1, 134_101);
    let p2_guid = ObjectGuid::create_player(1, 134_102);
    let p3_guid = ObjectGuid::create_player(1, 134_103);
    let p4_guid = ObjectGuid::create_player(1, 134_104);
    let p5_guid = ObjectGuid::create_player(1, 134_105);

    let mut group = GroupInfo::new(p1_guid);
    for g in [p2_guid, p3_guid, p4_guid, p5_guid] {
        group.add_member(g);
    }
    convert_to_lfg_like_cpp(&mut group);
    let uk_entry = lfg_store.get(DUNGEON_UK_ID).unwrap().entry_like_cpp();
    group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
        dungeon_id: uk_entry,
        state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
    });
    let gid = group.group_guid;
    groups.register_group_like_cpp(gid, group);

    let p1 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_101,
        "LeaderVictim",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let mut p2 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_102,
        "KickerTwo",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let mut p3 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_103,
        "VoterThree",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let mut p4 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_104,
        "VoterFour",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let p5 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_105,
        "MemberFive",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    // 1. Non-leader (`p2`) initiates vote-kick against the leader (`p1`) via `CMSG_PARTY_UNINVITE`.
    dispatch_client_packet(
        &mut p2.session,
        &catalogs,
        ClientOpcodes::PartyUninvite,
        mk_party_uninvite(p1.guid, "AFK boss"),
    )
    .await;

    // All 5 members INCLUDING victim (`p1`) must receive `SMSG_LFG_BOOT_PLAYER` on realm.
    for (label, rx, exp_done, exp_vote) in [
        ("victim", &p1.realm_rx, true, false),
        ("kicker", &p2.realm_rx, true, true),
        ("voter3", &p3.realm_rx, false, false),
        ("voter4", &p4.realm_rx, false, false),
        ("voter5", &p5.realm_rx, false, false),
    ] {
        let pkts = drain_opcodes(rx);
        let (_, bytes) = pkts
            .iter()
            .find(|(op, _)| *op == ServerOpcodes::LfgBootPlayer as u16)
            .unwrap_or_else(|| panic!("{label} must receive SMSG_LFG_BOOT_PLAYER"));
        let (in_prog, passed, my_done, my_vote, target, total, yes, time_left, needed, reason) =
            decode_boot_summary(bytes);
        assert!(in_prog && !passed, "{label} init boot flags");
        assert_eq!(
            (my_done, my_vote),
            (exp_done, exp_vote),
            "{label} vote state"
        );
        assert_eq!(target, p1.guid);
        assert_eq!(
            (total, yes, needed),
            (2, 1, LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP)
        );
        assert!(time_left > 0 && time_left <= 120);
        assert_eq!(reason, "AFK boss");
    }

    // 2. Second `CMSG_PARTY_UNINVITE` while vote is active returns `PARTY_LFG_BOOT_IN_PROGRESS` (`22`).
    dispatch_client_packet(
        &mut p3.session,
        &catalogs,
        ClientOpcodes::PartyUninvite,
        mk_party_uninvite(p5.guid, "Other"),
    )
    .await;
    let p3_pkts = drain_opcodes(&p3.realm_rx);
    let (_, res_bytes) = p3_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PartyCommandResult as u16)
        .expect("PartyCommandResult for active boot");
    assert_eq!(
        decode_party_result(res_bytes),
        party_result::PARTY_LFG_BOOT_IN_PROGRESS
    );

    // 3. When `kicks_left == 0`, `PARTY_LFG_BOOT_LIMIT` (`20`) takes precedence over `IN_PROGRESS` (`22`).
    if let Some(mut g) = groups.get(&gid) {
        g.lfg_kicks_left_like_cpp = 0;
        groups.register_group_like_cpp(gid, g);
    }
    dispatch_client_packet(
        &mut p3.session,
        &catalogs,
        ClientOpcodes::PartyUninvite,
        mk_party_uninvite(p5.guid, "No kicks left"),
    )
    .await;
    let p3_pkts2 = drain_opcodes(&p3.realm_rx);
    let (_, lim_bytes) = p3_pkts2
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PartyCommandResult as u16)
        .expect("PartyCommandResult for kick limit");
    assert_eq!(
        decode_party_result(lim_bytes),
        party_result::PARTY_LFG_BOOT_LIMIT
    );

    // Clean up global boot state for isolation.
    if let Some(mut g) = groups.get(&gid) {
        g.lfg_kicks_left_like_cpp = 3;
        groups.register_group_like_cpp(gid, g);
    }
    dispatch_client_packet(
        &mut p3.session,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(false),
    )
    .await;
    dispatch_client_packet(
        &mut p4.session,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(false),
    )
    .await;
    for g in [p1_guid, p2_guid, p3_guid, p4_guid, p5_guid] {
        let _ = leave_global_lfg_player_like_cpp(g);
    }
}

#[tokio::test]
async fn lfg_boot_vote_pass_kicks_victim_clears_cooldown_teleports_out_rotates_leader_and_offers_continue()
 {
    let lfg_store = lfg_store_uk();
    let map_store = map_store_dalaran_and_uk();
    let registry = Arc::new(PlayerRegistry::new());
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(MAP_DALARAN, 0);
        mgr.create_world_map(MAP_UK, 0);
    }
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let groups = Arc::new(GroupRegistry::new());
    let pending = Arc::new(PendingInvites::default());
    let persistence = Arc::new(RecordingGroupPersistence::default());

    let p1_guid = ObjectGuid::create_player(1, 134_201);
    let p2_guid = ObjectGuid::create_player(1, 134_202);
    let p3_guid = ObjectGuid::create_player(1, 134_203);
    let p4_guid = ObjectGuid::create_player(1, 134_204);
    let p5_guid = ObjectGuid::create_player(1, 134_205);

    let mut group = GroupInfo::new(p1_guid);
    for g in [p2_guid, p3_guid, p4_guid, p5_guid] {
        group.add_member(g);
    }
    convert_to_lfg_like_cpp(&mut group);
    let uk_entry = lfg_store.get(DUNGEON_UK_ID).unwrap().entry_like_cpp();
    group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
        dungeon_id: uk_entry,
        state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
    });
    let gid = group.group_guid;
    let db_store_id = group.db_store_id;
    groups.register_group_like_cpp(gid, group);

    let mut p1 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_201,
        "KickedLeader",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let mut p2 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_202,
        "NewLeader",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let mut p3 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_203,
        "VoterA",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let mut p4 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_204,
        "VoterB",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );
    let mut p5 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_205,
        "VoterC",
        MAP_UK,
        gid,
        p1_guid,
        true,
    );

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    // Kicker (`p2`) starts vote-kick against leader (`p1`).
    dispatch_client_packet(
        &mut p2.session,
        &catalogs,
        ClientOpcodes::PartyUninvite,
        mk_party_uninvite(p1.guid, "Offline"),
    )
    .await;
    for f in [&mut p1, &mut p2, &mut p3, &mut p4, &mut p5] {
        let _ = drain_opcodes(&f.realm_rx);
        let _ = drain_opcodes(&f.instance_rx);
    }

    // `p3` agrees (2/3 -> undecided), then `p4` agrees (3/3 -> PASSED!).
    dispatch_client_packet(
        &mut p3.session,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;
    dispatch_client_packet(
        &mut p4.session,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;

    // GroupRegistry updated: victim removed, kicks_left decremented 3 -> 2, leader rotated to `p2`.
    let updated = groups.get(&gid).expect("LFG group survives at 4 members");
    assert_eq!(updated.members.len(), 4);
    assert!(!updated.members.contains(&p1.guid));
    assert_eq!(updated.lfg_kicks_left_like_cpp, 2);
    assert_eq!(updated.leader_guid, p2.guid);

    // DB persistence intents recorded `DeleteMember(p1)` + `UpdateLeader(p2)`.
    let persisted = persistence.commands.lock().unwrap().clone();
    assert!(persisted.iter().any(|c| matches!(
        c,
        RepresentedGroupPersistenceCommandLikeCpp::DeleteMember { member_guid }
            if *member_guid == p1.guid.counter() as u64
    )));
    assert!(persisted.iter().any(|c| matches!(
        c,
        RepresentedGroupPersistenceCommandLikeCpp::UpdateLeader { db_store_id: id, leader_guid }
            if *id == db_store_id && *leader_guid == p2.guid.counter() as u64
    )));

    // Pump mailboxes so victim executes `ApplyGroupRemovalLikeCpp` (clear `71328`, uninvite, teleport out).
    for f in [&mut p1, &mut p2, &mut p3, &mut p4, &mut p5] {
        f.session
            .run_session_commands_and_kills_for_test_like_cpp(|_| {})
            .await;
    }

    // Victim must have left Utgarde Keep (`574`) toward Dalaran (`571`) via worldport transfer.
    let dalaran_pos = Position::new(5804.0, 624.0, 647.0, 1.5);
    assert_eq!(
        p1.session.pending_teleport_like_cpp(),
        Some((MAP_DALARAN, dalaran_pos))
    );
    {
        let mgr = manager.lock().unwrap();
        assert!(
            mgr.find_map(MAP_UK, 0)
                .unwrap()
                .map()
                .get_typed_player(p1.guid)
                .is_none(),
            "kicked victim must be detached from dungeon map during worldport transfer"
        );
    }

    let p1_realm = drain_opcodes(&p1.realm_rx);
    assert!(
        p1_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GroupUninvite as u16),
        "kicked victim must receive SMSG_GROUP_UNINVITE"
    );
    let (_, status_bytes) = p1_realm
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::LfgUpdateStatus as u16)
        .expect("kicked victim must receive SMSG_LFG_UPDATE_STATUS(LEADER_UNK1)");
    let mut spkt = WorldPacket::from_bytes(&status_bytes[2..]);
    let _req = spkt.read_packed_guid().unwrap();
    let _id = spkt.read_uint32().unwrap();
    let _ty = spkt.read_uint32().unwrap();
    let _tm = spkt.read_int64().unwrap();
    let _sub = spkt.read_uint8().unwrap();
    assert_eq!(
        spkt.read_uint8().unwrap(),
        LFG_UPDATETYPE_LEADER_UNK1_LIKE_CPP
    );

    assert!(
        p1_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::TransferPending as u16),
        "kicked victim must receive SMSG_TRANSFER_PENDING on realm connection"
    );
    // Victim received `SMSG_AURA_UPDATE` clearing `71328` on instance channel.
    let p1_inst = drain_opcodes(&p1.instance_rx);
    assert!(
        p1_inst
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16),
        "kicked victim must receive SMSG_AURA_UPDATE clearing 71328"
    );

    // New leader (`p2`) must receive `SMSG_LFG_OFFER_CONTINUE` (`0x2A34`) with UK entry slot
    // and `SMSG_PARTY_UPDATE`.
    let p2_realm = drain_opcodes(&p2.realm_rx);
    let (_, offer_bytes) = p2_realm
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::LfgOfferContinue as u16)
        .expect("new leader must receive SMSG_LFG_OFFER_CONTINUE");
    let mut opkt = WorldPacket::from_bytes(&offer_bytes[2..]);
    assert_eq!(opkt.read_uint32().unwrap(), uk_entry);
    assert!(
        p2_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PartyUpdate as u16),
        "remaining members must receive SMSG_PARTY_UPDATE"
    );

    for g in [p1_guid, p2_guid, p3_guid, p4_guid, p5_guid] {
        let _ = leave_global_lfg_player_like_cpp(g);
    }
}

#[tokio::test]
async fn lfg_boot_vote_pass_suppresses_offer_continue_when_dungeon_finished() {
    let lfg_store = lfg_store_uk();
    let map_store = map_store_dalaran_and_uk();
    let registry = Arc::new(PlayerRegistry::new());
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(MAP_DALARAN, 0);
        mgr.create_world_map(MAP_UK, 0);
    }
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let groups = Arc::new(GroupRegistry::new());
    let pending = Arc::new(PendingInvites::default());
    let persistence = Arc::new(RecordingGroupPersistence::default());

    let p1_guid = ObjectGuid::create_player(1, 134_301);
    let p2_guid = ObjectGuid::create_player(1, 134_302);
    let p3_guid = ObjectGuid::create_player(1, 134_303);
    let p4_guid = ObjectGuid::create_player(1, 134_304);
    let p5_guid = ObjectGuid::create_player(1, 134_305);

    let mut group = GroupInfo::new(p1_guid);
    for g in [p2_guid, p3_guid, p4_guid, p5_guid] {
        group.add_member(g);
    }
    convert_to_lfg_like_cpp(&mut group);
    let uk_entry = lfg_store.get(DUNGEON_UK_ID).unwrap().entry_like_cpp();
    group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
        dungeon_id: uk_entry,
        state: Some(LFG_STATE_FINISHED_DUNGEON_LIKE_CPP),
    });
    let gid = group.group_guid;
    groups.register_group_like_cpp(gid, group);

    let mut p1 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_301,
        "FinLeader",
        MAP_UK,
        gid,
        p1_guid,
        false,
    );
    let mut p2 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_302,
        "FinTwo",
        MAP_UK,
        gid,
        p1_guid,
        false,
    );
    let mut p3 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_303,
        "FinThree",
        MAP_UK,
        gid,
        p1_guid,
        false,
    );
    let mut p4 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_304,
        "FinFour",
        MAP_UK,
        gid,
        p1_guid,
        false,
    );
    let mut p5 = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        134_305,
        "FinVictim",
        MAP_DALARAN,
        gid,
        p1_guid,
        true,
    );

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    let _ = init_global_lfg_boot_at_like_cpp(
        ObjectGuid::create_group(gid),
        p1.guid,
        p5.guid,
        vec![p1.guid, p2.guid, p3.guid, p4.guid, p5.guid],
        "Late boot".to_string(),
        20_000,
    );
    dispatch_client_packet(
        &mut p2.session,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;
    dispatch_client_packet(
        &mut p3.session,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;
    for f in [&mut p1, &mut p2, &mut p3, &mut p4, &mut p5] {
        f.session
            .run_session_commands_and_kills_for_test_like_cpp(|_| {})
            .await;
    }

    assert_eq!(groups.get(&gid).unwrap().members.len(), 4);
    // Victim outside dungeon stays on Dalaran with cooldown aura `71328` cleared and no Deserter `71041`.
    {
        let mgr = manager.lock().unwrap();
        let victim_player = mgr
            .find_map(MAP_DALARAN, 0)
            .unwrap()
            .map()
            .get_typed_player(p5.guid)
            .unwrap();
        let auras = &victim_player.unit().subsystems().auras;
        assert!(!auras.has_aura_spell_like_cpp(LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP));
        assert!(!auras.has_aura_spell_like_cpp(LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP));
    }
    assert_eq!(p5.session.pending_teleport_like_cpp(), None);
    let p1_realm = drain_opcodes(&p1.realm_rx);
    assert!(
        !p1_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::LfgOfferContinue as u16),
        "SMSG_LFG_OFFER_CONTINUE must NOT be sent when dungeon is FinishedDungeon"
    );

    for g in [p1_guid, p2_guid, p3_guid, p4_guid, p5_guid] {
        let _ = leave_global_lfg_player_like_cpp(g);
    }
}
