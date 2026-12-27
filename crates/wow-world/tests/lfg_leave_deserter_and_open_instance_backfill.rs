// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.137 integration tests:
//! 1. Voluntary `CMSG_PARTY_LEAVE` on `GROUP_FLAG_LFG` groups (`Group.cpp:580-660`,
//!    `LFGScripts.cpp:151-205`):
//!    - Applies Deserter (`71041`, 30m) when `!FinishedDungeon` and `remaining >= 3`
//!      (`LFG_GROUP_KICK_VOTES_NEEDED`) without clearing `71328`; omits Deserter when
//!      `remaining < 3` or `FinishedDungeon`.
//!    - Emits `SMSG_LFG_UPDATE_STATUS(LEADER_UNK1 = 1, is_party = true)`, `SMSG_GROUP_UNINVITE`,
//!      teleports leaving player back to `bg_entry_point`, rotates leader & persists
//!      `DeleteMember`/`UpdateLeader`, sends `SMSG_PARTY_UPDATE` and `SMSG_LFG_OFFER_CONTINUE`
//!      (`0x2A34`) to the surviving leader (omitted on `FinishedDungeon`).
//!    - 2-member LFG group leaving: survives as a 1-member LFG group when sole survivor is
//!      inside `dungeon_map_id`, and disbands (`DeleteGroup`/`DeleteAllMembers`/`DeleteLfgData`
//!      + `GroupDestroyed`) when sole survivor is alive outside `dungeon_map_id`.
//! 2. Open-instance LFG backfill (`is_continue`, `LFGMgr.cpp:416-462, 553-606, 945-1036`,
//!    `LFGQueue.cpp:410-565`, `LFGHandler.cpp:33-36, 450-493`):
//!    - Incomplete LFG group with `71328` cooldown re-queues via `CMSG_DF_JOIN` (even from
//!      a non-leader with a mismatched slot): bypasses `71328`, forces active dungeon slot,
//!      restores `Dungeon` state if queue is cancelled, preserves `lfg_kicks_left_like_cpp`,
//!      auto-accepts existing members with `proposal_silent = true` & `is_requeue = true`,
//!      and teleports only the backfilled newcomer directly to an existing member inside the
//!      active instance!

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::quest::QuestStore;
use wow_data::{
    DifficultyEntry, DifficultyStore, LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp,
    LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, MapObjectRecord, Player,
    PlayerBattlegroundEntryPointLikeCpp, PlayerGroupState,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::LfgRideTicket;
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
    LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP,
    LFG_UPDATETYPE_LEADER_UNK1_LIKE_CPP, leave_global_lfg_player_like_cpp,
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

fn mk_party_leave() -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(true);
    pkt.flush_bits();
    pkt.write_uint8(GROUP_CATEGORY_INSTANCE_LIKE_CPP);
    pkt.reset_read();
    pkt
}

fn mk_df_join(queue_as_group: bool, roles: u8, slots: &[u32]) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(queue_as_group);
    pkt.write_bit(false);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.write_uint8(roles);
    pkt.write_uint32(slots.len() as u32);
    for &slot in slots {
        pkt.write_uint32(slot);
    }
    pkt.reset_read();
    pkt
}

fn mk_df_set_roles(roles_desired: u8) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.write_uint8(roles_desired);
    pkt.reset_read();
    pkt
}

fn write_ticket(pkt: &mut WorldPacket, ticket: LfgRideTicket) {
    pkt.write_packed_guid(&ticket.requester_guid);
    pkt.write_uint32(ticket.id);
    pkt.write_uint32(ticket.ride_type);
    pkt.write_int64(ticket.time);
    pkt.write_bit(ticket.unknown925);
    pkt.flush_bits();
}

fn read_ticket(pkt: &mut WorldPacket) -> LfgRideTicket {
    let requester_guid = pkt.read_packed_guid().unwrap();
    let id = pkt.read_uint32().unwrap();
    let ride_type = pkt.read_uint32().unwrap();
    let time = pkt.read_int64().unwrap();
    let unknown925 = pkt.read_bit().unwrap();
    pkt.reset_bits();
    LfgRideTicket {
        requester_guid,
        id,
        ride_type,
        time,
        unknown925,
    }
}

fn mk_df_proposal_response(ticket: LfgRideTicket, proposal_id: u32, accepted: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    write_ticket(&mut pkt, ticket);
    pkt.write_uint64(0);
    pkt.write_uint32(proposal_id);
    pkt.write_bit(accepted);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

struct RegisteredPlayerFixture {
    guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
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
    pos: Position,
    group_membership: Option<(u64, ObjectGuid)>,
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
        p.unit_mut().world_mut().relocate(pos);
        p.unit_mut().world_mut().object_mut().add_to_world();
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(10_000);
        p.unit_mut().set_health(10_000);
        if let Some((group_guid, leader_guid)) = group_membership {
            p.gameplay_state_mut().group = Some(PlayerGroupState {
                group_guid: ObjectGuid::create_group(group_guid),
                leader_guid,
                role_mask: 0,
                subgroup: 0,
            });
        }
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
    {
        let cats = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cats.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([DifficultyEntry {
            id: 1,
            instance_type: 1,
            flags: 0,
            fallback_difficulty_id: 0,
            toggle_difficulty_id: 0,
        }])));
        cats.maps.difficulty_store = Some(Arc::new(MapDifficultyStore::from_entries([
            MapDifficultyEntry {
                id: 1,
                message: String::new(),
                map_id: MAP_UK,
                difficulty_id: 1,
                lock_id: 0,
                reset_interval: 0,
                max_players: 5,
                flags: 0,
            },
        ])));
    }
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
                position: pos,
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
        handle,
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

#[derive(Debug)]
struct DecodedProposalUpdate {
    proposal_id: u32,
    slot: u32,
    proposal_silent: bool,
    is_requeue: bool,
    players: Vec<(u8, bool, bool, bool, bool, bool)>,
}

fn decode_proposal_update(bytes: &[u8]) -> DecodedProposalUpdate {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgProposalUpdate as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let _ticket = read_ticket(&mut pkt);
    let _instance_id = pkt.read_uint64().unwrap();
    let proposal_id = pkt.read_uint32().unwrap();
    let slot = pkt.read_uint32().unwrap();
    let _state = pkt.read_int8().unwrap();
    let _completed = pkt.read_uint32().unwrap();
    let _encounter = pkt.read_uint32().unwrap();
    let count = pkt.read_uint32().unwrap() as usize;
    let _unused = pkt.read_uint8().unwrap();
    let _valid = pkt.read_bit().unwrap();
    let proposal_silent = pkt.read_bit().unwrap();
    let is_requeue = pkt.read_bit().unwrap();
    pkt.reset_bits();
    let mut players = Vec::with_capacity(count);
    for _ in 0..count {
        let roles = pkt.read_uint8().unwrap();
        let me = pkt.read_bit().unwrap();
        let same_party = pkt.read_bit().unwrap();
        let my_party = pkt.read_bit().unwrap();
        let responded = pkt.read_bit().unwrap();
        let accepted = pkt.read_bit().unwrap();
        pkt.reset_bits();
        players.push((roles, me, same_party, my_party, responded, accepted));
    }
    DecodedProposalUpdate {
        proposal_id,
        slot,
        proposal_silent,
        is_requeue,
        players,
    }
}

fn player_has_aura(
    manager: &Arc<Mutex<MapManager>>,
    handle: wow_map::PlayerHandle,
    spell: u32,
) -> bool {
    let mgr = manager.lock().unwrap();
    mgr.with_player_like_cpp(handle, |p| {
        let auras = &p.unit().subsystems().auras;
        auras.has_aura_spell_like_cpp(spell)
            || auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == spell as i32)
    })
    .unwrap_or(false)
}

#[tokio::test]
async fn voluntary_lfg_leave_applies_deserter_teleports_out_offers_continue_and_handles_two_member_survival()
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
    let groups = Arc::new(GroupRegistry::new());
    let pending = Arc::new(PendingInvites::new());
    let persistence = Arc::new(RecordingGroupPersistence::default());
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    let group_guid_u64 = 0x4000_1371_u64;
    let leader_guid = ObjectGuid::create_player(1, 137_001);
    let mut fixtures = Vec::new();
    let uk_pos = Position::new(100.0, 50.0, 10.0, 0.0);
    for (idx, name) in ["LeadLeave", "SurvA", "SurvB", "SurvC"].iter().enumerate() {
        fixtures.push(spawn_registered_player(
            &registry,
            &manager,
            &groups,
            &pending,
            &persistence,
            &map_store,
            137_001 + idx as u64,
            name,
            MAP_UK,
            uk_pos,
            Some((group_guid_u64, leader_guid)),
            true,
        ));
    }
    let mut group = GroupInfo::new(leader_guid);
    group.group_guid = group_guid_u64;
    convert_to_lfg_like_cpp(&mut group);
    for f in &fixtures[1..] {
        let _ = group.add_member(f.guid);
    }
    group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
        dungeon_id: DUNGEON_UK_ID | (1 << 24),
        state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
    });
    let _ = groups.register_group_like_cpp(group_guid_u64, group);

    // 1. Leader leaves 4-member active LFG group (`3` remaining >= `LFG_GROUP_KICK_VOTES_NEEDED`):
    // Deserter 71041 applied, 71328 NOT cleared, LEADER_UNK1 + GroupUninvite + teleport to Dalaran,
    // leader rotates to SurvA who gets SMSG_LFG_OFFER_CONTINUE(202 | (1 << 24)).
    dispatch_client_packet(
        &mut fixtures[0].session,
        &catalogs,
        ClientOpcodes::LeaveGroup,
        mk_party_leave(),
    )
    .await;

    assert_eq!(
        fixtures[0]
            .session
            .pending_teleport_like_cpp()
            .map(|(m, _)| m),
        Some(MAP_DALARAN),
        "voluntary leave inside dungeon must initiate worldport out to bg_entry_point"
    );
    assert!(
        player_has_aura(
            &manager,
            fixtures[0].handle,
            LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP
        ),
        "leaving active 4-member LFG group must apply Deserter 71041"
    );
    assert!(
        player_has_aura(
            &manager,
            fixtures[0].handle,
            LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP
        ),
        "voluntary LFG leave must NOT clear 71328 cooldown (unlike vote-kick)"
    );
    let leaver_realm = drain_opcodes(&fixtures[0].realm_rx);
    assert!(
        leaver_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GroupUninvite as u16),
        "leaver must receive SMSG_GROUP_UNINVITE"
    );
    let leaver_status = leaver_realm
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::LfgUpdateStatus as u16)
        .expect("leaver must receive SMSG_LFG_UPDATE_STATUS");
    let mut spkt = WorldPacket::from_bytes(&leaver_status.1[2..]);
    let _ticket = read_ticket(&mut spkt);
    let sub_type = spkt.read_uint8().unwrap();
    assert_eq!(sub_type, LFG_UPDATETYPE_LEADER_UNK1_LIKE_CPP);

    let updated = groups.get(&group_guid_u64).expect("group survives with 3");
    assert_eq!(updated.members.len(), 3);
    assert_eq!(updated.leader_guid, fixtures[1].guid);
    fixtures[1]
        .session
        .run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    let surv_a_realm = drain_opcodes(&fixtures[1].realm_rx);
    let offer_pkt = surv_a_realm
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::LfgOfferContinue as u16)
        .expect("new leader SurvA must receive SMSG_LFG_OFFER_CONTINUE");
    let mut opkt = WorldPacket::from_bytes(&offer_pkt.1[2..]);
    assert_eq!(opkt.read_uint32().unwrap(), DUNGEON_UK_ID | (1 << 24));
    assert!(
        surv_a_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PartyUpdate as u16)
    );

    // 2. SurvB leaves 3-member group (`2` remaining < 3): NO Deserter 71041, still gets OfferContinue.
    let _ = drain_opcodes(&fixtures[1].realm_rx);
    dispatch_client_packet(
        &mut fixtures[2].session,
        &catalogs,
        ClientOpcodes::LeaveGroup,
        mk_party_leave(),
    )
    .await;
    assert!(
        !player_has_aura(
            &manager,
            fixtures[2].handle,
            LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP
        ),
        "leaving when < 3 remain must NOT apply Deserter 71041"
    );
    assert!(
        drain_opcodes(&fixtures[1].realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::LfgOfferContinue as u16)
    );

    // 3. SurvC leaves 2-member group while sole survivor SurvA is inside Utgarde Keep (MAP_UK):
    // 1-member LFG group survives!
    dispatch_client_packet(
        &mut fixtures[3].session,
        &catalogs,
        ClientOpcodes::LeaveGroup,
        mk_party_leave(),
    )
    .await;
    let solo_group = groups
        .get(&group_guid_u64)
        .expect("1-member LFG group must survive while sole survivor is in dungeon");
    assert_eq!(solo_group.members, vec![fixtures[1].guid]);

    // 4. FinishedDungeon: leaving does NOT apply Deserter and does NOT emit SMSG_LFG_OFFER_CONTINUE.
    let fin_group_id = 0x4000_1372_u64;
    let fin_leader = ObjectGuid::create_player(1, 137_101);
    let mut fin_fixtures = Vec::new();
    for (idx, name) in ["FinA", "FinB", "FinC", "FinD"].iter().enumerate() {
        fin_fixtures.push(spawn_registered_player(
            &registry,
            &manager,
            &groups,
            &pending,
            &persistence,
            &map_store,
            137_101 + idx as u64,
            name,
            MAP_UK,
            uk_pos,
            Some((fin_group_id, fin_leader)),
            false,
        ));
    }
    let mut fin_group = GroupInfo::new(fin_leader);
    fin_group.group_guid = fin_group_id;
    convert_to_lfg_like_cpp(&mut fin_group);
    for f in &fin_fixtures[1..] {
        let _ = fin_group.add_member(f.guid);
    }
    fin_group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
        dungeon_id: DUNGEON_UK_ID | (1 << 24),
        state: Some(LFG_STATE_FINISHED_DUNGEON_LIKE_CPP),
    });
    let _ = groups.register_group_like_cpp(fin_group_id, fin_group);
    dispatch_client_packet(
        &mut fin_fixtures[3].session,
        &catalogs,
        ClientOpcodes::LeaveGroup,
        mk_party_leave(),
    )
    .await;
    assert!(
        !player_has_aura(
            &manager,
            fin_fixtures[3].handle,
            LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP,
        ),
        "FinishedDungeon leave must never apply Deserter 71041"
    );
    assert!(
        !drain_opcodes(&fin_fixtures[0].realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::LfgOfferContinue as u16),
        "FinishedDungeon leave must not emit SMSG_LFG_OFFER_CONTINUE"
    );

    // 5. 2-member LFG group where sole survivor is alive OUTSIDE dungeon -> disbands immediately
    // with DeleteGroup + DeleteAllMembers + DeleteLfgData + GroupDestroyed.
    let dis_group_id = 0x4000_1373_u64;
    let dis_leaver_guid = ObjectGuid::create_player(1, 137_151);
    let mut dis_leaver = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        137_151,
        "DisLeave",
        MAP_UK,
        uk_pos,
        Some((dis_group_id, dis_leaver_guid)),
        false,
    );
    let mut dis_survivor = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        137_152,
        "DisOut",
        MAP_DALARAN,
        Position::new(5804.0, 624.0, 647.0, 1.5),
        Some((dis_group_id, dis_leaver_guid)),
        false,
    );
    let mut dis_group = GroupInfo::new(dis_leaver_guid);
    dis_group.group_guid = dis_group_id;
    convert_to_lfg_like_cpp(&mut dis_group);
    let _ = dis_group.add_member(dis_survivor.guid);
    dis_group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
        dungeon_id: DUNGEON_UK_ID | (1 << 24),
        state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
    });
    let _ = groups.register_group_like_cpp(dis_group_id, dis_group);
    dispatch_client_packet(
        &mut dis_leaver.session,
        &catalogs,
        ClientOpcodes::LeaveGroup,
        mk_party_leave(),
    )
    .await;
    assert!(
        groups.get(&dis_group_id).is_none(),
        "2-member LFG group must disband when sole survivor is alive outside dungeon"
    );
    dis_survivor
        .session
        .run_session_commands_and_kills_for_test_like_cpp(|_| {})
        .await;
    assert!(
        drain_opcodes(&dis_survivor.realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GroupDestroyed as u16),
        "disbanded survivor must receive SMSG_GROUP_DESTROYED"
    );

    // Cleanup global LFG state for all test GUIDs.
    for f in fixtures.iter().chain(fin_fixtures.iter()) {
        leave_global_lfg_player_like_cpp(f.guid);
    }
    leave_global_lfg_player_like_cpp(dis_leaver.guid);
    leave_global_lfg_player_like_cpp(dis_survivor.guid);
    let _ = &fixtures[0].instance_rx;
}

#[tokio::test]
async fn open_instance_lfg_backfill_preserves_kicks_bypasses_cooldown_and_teleports_newcomer_to_member()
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
    let groups = Arc::new(GroupRegistry::new());
    let pending = Arc::new(PendingInvites::new());
    let persistence = Arc::new(RecordingGroupPersistence::default());
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    let group_guid_u64 = 0x4000_1379_u64;
    let leader_guid = ObjectGuid::create_player(1, 137_201);
    let inside_pos = Position::new(212.5, -44.25, 18.0, 2.25);
    let dalaran_pos = Position::new(5804.0, 624.0, 647.0, 1.5);

    // 4 existing LFG members inside Utgarde Keep carrying `71328` cooldown aura + `kicks_left = 2`.
    let mut existing = Vec::new();
    for (idx, name) in ["BfTank", "BfHeal", "BfDps1", "BfDps2"].iter().enumerate() {
        existing.push(spawn_registered_player(
            &registry,
            &manager,
            &groups,
            &pending,
            &persistence,
            &map_store,
            137_201 + idx as u64,
            name,
            MAP_UK,
            inside_pos,
            Some((group_guid_u64, leader_guid)),
            true, // has 71328 cooldown aura — must be bypassed in is_continue!
        ));
    }
    // 1 solo DPS newcomer waiting in Dalaran.
    let mut newcomer = spawn_registered_player(
        &registry,
        &manager,
        &groups,
        &pending,
        &persistence,
        &map_store,
        137_205,
        "BfNewDps",
        MAP_DALARAN,
        dalaran_pos,
        None,
        false,
    );

    let mut group = GroupInfo::new(leader_guid);
    group.group_guid = group_guid_u64;
    convert_to_lfg_like_cpp(&mut group);
    group.lfg_kicks_left_like_cpp = 2; // Simulate 1 prior kick used.
    for f in &existing[1..] {
        let _ = group.add_member(f.guid);
    }
    group.lfg_db_state = Some(GroupLfgDbStateLikeCpp {
        dungeon_id: DUNGEON_UK_ID | (1 << 24),
        state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
    });
    let _ = groups.register_group_like_cpp(group_guid_u64, group);

    // 1. Solo newcomer queues for Utgarde Keep (202) as DPS.
    dispatch_client_packet(
        &mut newcomer.session,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(
            false,
            LFG_ROLE_DAMAGE_LIKE_CPP,
            &[DUNGEON_UK_ID | (1 << 24)],
        ),
    )
    .await;
    let _ = drain_opcodes(&newcomer.realm_rx);

    // 2. Non-leader member (`BfDps1`) initiates `is_continue` backfill passing a bogus slot (`999`)
    // and `queue_as_group = false`: must bypass `71328`, force `DUNGEON_UK_ID (202)`, and start rolecheck!
    dispatch_client_packet(
        &mut existing[2].session,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(false, LFG_ROLE_DAMAGE_LIKE_CPP, &[999]),
    )
    .await;

    // Confirm remaining 3 members' roles (`Tank`, `Healer`, `DPS2`) -> matches newcomer into backfill proposal!
    dispatch_client_packet(
        &mut existing[0].session,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(LFG_ROLE_TANK_LIKE_CPP),
    )
    .await;
    dispatch_client_packet(
        &mut existing[1].session,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(LFG_ROLE_HEALER_LIKE_CPP),
    )
    .await;
    let _ = drain_opcodes(&existing[0].realm_rx);
    let _ = drain_opcodes(&newcomer.realm_rx);
    dispatch_client_packet(
        &mut existing[3].session,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(LFG_ROLE_DAMAGE_LIKE_CPP),
    )
    .await;

    // Existing member receives ProposalUpdate with `proposal_silent = true`, `is_requeue = true`,
    // and 4 existing members already `responded = true, accepted = true`.
    let existing_prop = drain_opcodes(&existing[0].realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::LfgProposalUpdate as u16)
        .map(|(_, b)| decode_proposal_update(&b))
        .expect("existing member must receive SMSG_LFG_PROPOSAL_UPDATE");
    assert!(existing_prop.proposal_silent);
    assert!(existing_prop.is_requeue);
    assert_eq!(existing_prop.slot, DUNGEON_UK_ID | (1 << 24));
    assert_eq!(
        existing_prop.players.iter().filter(|p| p.4 && p.5).count(),
        4,
        "all 4 existing LFG members must auto-accept backfill proposal"
    );

    // Backfilled newcomer receives ProposalUpdate with `proposal_silent = false`, `is_requeue = true`.
    let newcomer_prop = drain_opcodes(&newcomer.realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::LfgProposalUpdate as u16)
        .map(|(_, b)| decode_proposal_update(&b))
        .expect("newcomer must receive SMSG_LFG_PROPOSAL_UPDATE");
    assert!(!newcomer_prop.proposal_silent);
    assert!(newcomer_prop.is_requeue);
    assert_eq!(newcomer_prop.proposal_id, existing_prop.proposal_id);

    // 3. Newcomer accepts proposal -> joins existing LFG group, preserves `lfg_kicks_left == 2`,
    // existing members are NOT re-teleported, and newcomer teleports directly to `inside_pos` on MAP_UK!
    dispatch_client_packet(
        &mut newcomer.session,
        &catalogs,
        ClientOpcodes::DfProposalResponse,
        mk_df_proposal_response(
            LfgRideTicket {
                requester_guid: newcomer.guid,
                id: 1,
                ride_type: 1,
                time: 0,
                unknown925: false,
            },
            newcomer_prop.proposal_id,
            true,
        ),
    )
    .await;

    let updated = groups
        .get(&group_guid_u64)
        .expect("LFG group reused in place");
    assert_eq!(updated.members.len(), 5);
    assert!(updated.members.contains(&newcomer.guid));
    assert_eq!(
        updated.lfg_kicks_left_like_cpp, 2,
        "backfill must preserve existing lfg_kicks_left_like_cpp"
    );
    // Existing member was NOT re-teleported; backfilled newcomer teleports straight to `inside_pos` on MAP_UK!
    assert_eq!(existing[0].session.pending_teleport_like_cpp(), None);
    assert_eq!(
        newcomer.session.pending_teleport_like_cpp(),
        Some((MAP_UK, inside_pos)),
        "backfilled newcomer must teleport into the active dungeon instance at an active member's position"
    );

    // Cleanup global LFG state.
    for f in existing.iter() {
        leave_global_lfg_player_like_cpp(f.guid);
    }
    leave_global_lfg_player_like_cpp(newcomer.guid);
}
