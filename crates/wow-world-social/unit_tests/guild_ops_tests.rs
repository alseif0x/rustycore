// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end tests for all 22 core guild handlers in `guild_ops` (`GuildHandler.cpp`, P2.1b).

use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, NPCFlags1, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::{ItemRecord, ItemStore};
use wow_entities::{Creature, MapObjectRecord, Player};
use wow_packet::WorldPacket;
use wow_social::guild::{GUILD_RANK_GUILD_MASTER, GuildMemberSeed, GuildRegistry, rank_rights};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};

use crate::PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP;
use crate::test_host_support::SocialTestHost;

fn make_player_host(
    guid: ObjectGuid,
    account_id: u32,
    name: &str,
    race: u8,
    class: u8,
    guild_reg: &Arc<GuildRegistry>,
    player_reg: &Arc<PlayerRegistry>,
    canonical_maps: &Arc<Mutex<wow_map::MapManager>>,
) -> (SocialTestHost, flume::Receiver<Vec<u8>>) {
    let (mut host, send_rx) = SocialTestHost::new();
    drop(send_rx);
    let (realm_tx, realm_rx) = flume::unbounded();
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let (cmd_tx, cmd_rx) = flume::bounded(8);
    let conn = wow_session::SessionConnection::new(realm_tx.clone(), pkt_rx);
    host.core = wow_world_core::session::SessionCore::new_for_world_session_like_cpp(
        account_id,
        format!("Acc{account_id}"),
        0,
        2,
        2,
        54_261,
        "enUS".into(),
        cmd_tx.clone(),
        cmd_rx,
        conn,
        vec![0; 40],
    );
    host.core.realm_id = 1;
    host.core.realm_policy.realm_region = 1;
    host.core.realm_policy.realm_battlegroup = 1;
    host.core.directory.guild_registry = Some(Arc::clone(guild_reg));
    host.core.player_registry = Some(Arc::clone(player_reg));
    host.core.canonical_map_manager = Some(Arc::clone(canonical_maps));
    host.core.player_guid = Some(guid);
    host.core.current_map_id = 0;

    let mut player = Player::new(Some(u64::from(account_id)), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().world_mut().set_name(name);
    player.unit_mut().set_race(race);
    player.unit_mut().set_class(class);
    player.unit_mut().set_level(80);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.unit_mut().set_max_health(100);
    player.unit_mut().set_health(100);
    player.unit_mut().set_faction(35);
    player.set_money(200_000);
    player.unit_mut().world_mut().set_map(0, 0).unwrap();
    player.unit_mut().world_mut().relocate(Position::ZERO);
    player.unit_mut().world_mut().object_mut().add_to_world();

    host.catalogs.items.store = Some(Arc::new(ItemStore::from_records([ItemRecord {
        id: wow_social::guild::GUILD_CHARTER_ITEM_ID_LIKE_CPP,
        class_id: 15,
        subclass_id: 0,
        material: 0,
        inventory_type: 0,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }])));

    let handle = {
        let mut guard = canonical_maps.lock().unwrap();
        guard
            .create_world_map(0, 0)
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        guard.adopt_active_player_like_cpp(guid).unwrap()
    };
    host.core.player_handle_like_cpp = Some(handle);

    player_reg.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name.to_owned(),
                account_id,
                0,
                0,
                race,
                class,
                0,
                2,
                "enUS",
                None,
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::ZERO,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            realm_send_tx: realm_tx.clone(),
            send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Default::default(),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Default::default(),
            visibility_refresh_pending_like_cpp: Default::default(),
        },
        Default::default(),
    );

    (host, realm_rx)
}

fn spawn_test_npc(
    maps: &Arc<Mutex<wow_map::MapManager>>,
    guid: ObjectGuid,
    entry: u32,
    npc_flags: u32,
) {
    let mut npc = Creature::new(false);
    npc.unit_mut().world_mut().object_mut().create(guid);
    npc.unit_mut().world_mut().object_mut().set_entry(entry);
    let _ = npc.unit_mut().world_mut().set_map(0, 0);
    npc.unit_mut().world_mut().relocate(Position::ZERO);
    npc.unit_mut().world_mut().object_mut().add_to_world();
    npc.unit_mut().set_death_state(DeathState::Alive);
    npc.unit_mut().set_max_health(100);
    npc.unit_mut().set_health(100);
    npc.unit_mut().set_faction(35);
    npc.unit_mut().set_npc_flags_like_cpp(npc_flags);
    npc.set_ai_identity_runtime(entry, 35, npc_flags, 0);
    maps.lock()
        .unwrap()
        .create_world_map(0, 0)
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(npc).unwrap())
        .unwrap();
}

fn client_pkt() -> WorldPacket {
    WorldPacket::new_empty()
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            let op = u16::from_le_bytes([bytes[0], bytes[1]]);
            out.push((op, bytes));
        }
    }
    out
}

fn seed_for(guid: ObjectGuid, account_id: u32, name: &str, race: u8, class: u8) -> GuildMemberSeed {
    GuildMemberSeed {
        guid,
        account_id,
        name: name.to_owned(),
        level: 80,
        class_id: class,
        race_id: race,
        gender: 0,
        area_id: 1519,
        online: true,
        now_unix: 1_700_000_000,
    }
}

fn invite_and_accept(guild_reg: &GuildRegistry, inviter: ObjectGuid, member_seed: GuildMemberSeed) {
    let target_guid = member_seed.guid;
    guild_reg
        .invite_member(inviter, target_guid, &member_seed.name, true, 1_700_000_000)
        .unwrap();
    guild_reg.accept_invite(member_seed).unwrap();
}

#[tokio::test]
async fn query_guild_info_roster_ranks_permissions_and_event_log_roundtrip() {
    let guild_reg = Arc::new(GuildRegistry::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    player_reg.bind_canonical_map_manager(Arc::clone(&maps));

    let gm_guid = ObjectGuid::create_player(1, 1001);
    let member_guid = ObjectGuid::create_player(1, 1002);

    let (mut gm, gm_rx) =
        make_player_host(gm_guid, 10, "Arthas", 1, 2, &guild_reg, &player_reg, &maps);
    let (mut member, mem_rx) = make_player_host(
        member_guid,
        11,
        "Uther",
        1,
        2,
        &guild_reg,
        &player_reg,
        &maps,
    );

    let guild = guild_reg
        .create_guild(
            "Silver Hand",
            seed_for(gm_guid, 10, "Arthas", 1, 2),
            1_700_000_000,
        )
        .unwrap();
    let guild_guid = guild.guid(1);
    invite_and_accept(
        &guild_reg,
        gm_guid,
        seed_for(member_guid, 11, "Uther", 1, 2),
    );

    // 1. QueryGuildInfo (works at Authed & LoggedIn).
    let mut pkt = client_pkt();
    pkt.write_packed_guid(&guild_guid);
    pkt.write_packed_guid(&gm_guid);
    pkt.reset_read();
    gm.guild_cx().handle_query_guild_info(pkt).await;
    let pkts = drain_opcodes(&gm_rx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::QueryGuildInfoResponse as u16);
    assert!(
        pkts[0]
            .1
            .windows(b"Silver Hand".len())
            .any(|w| w == b"Silver Hand")
    );

    // 2. GuildGetRoster (GM sees officer note; Initiate does not).
    guild_reg
        .set_member_note(gm_guid, member_guid, "Public!", true)
        .unwrap();
    guild_reg
        .set_member_note(gm_guid, member_guid, "SecretOfficer", false)
        .unwrap();

    gm.guild_cx()
        .handle_guild_get_roster(WorldPacket::new_empty())
        .await;
    let gm_roster = drain_opcodes(&gm_rx);
    assert_eq!(gm_roster.len(), 1);
    assert_eq!(gm_roster[0].0, ServerOpcodes::GuildRoster as u16);
    assert!(
        gm_roster[0]
            .1
            .windows(b"SecretOfficer".len())
            .any(|w| w == b"SecretOfficer")
    );

    member
        .guild_cx()
        .handle_guild_get_roster(WorldPacket::new_empty())
        .await;
    let mem_roster = drain_opcodes(&mem_rx);
    assert_eq!(mem_roster.len(), 1);
    assert_eq!(mem_roster[0].0, ServerOpcodes::GuildRoster as u16);
    assert!(
        !mem_roster[0]
            .1
            .windows(b"SecretOfficer".len())
            .any(|w| w == b"SecretOfficer")
    );

    // 3. GuildGetRanks
    let mut pkt = client_pkt();
    pkt.write_packed_guid(&guild_guid);
    pkt.reset_read();
    gm.guild_cx().handle_guild_get_ranks(pkt).await;
    let ranks_pkts = drain_opcodes(&gm_rx);
    assert_eq!(ranks_pkts.len(), 1);
    assert_eq!(ranks_pkts[0].0, ServerOpcodes::GuildRanks as u16);
    // Verify 3.4.3.54261 6-tab GuildRankData wire layout (no 16-byte shift hiding RankID=1).
    let mut reader = WorldPacket::from_bytes(&ranks_pkts[0].1);
    assert_eq!(
        reader.read_uint16().unwrap(),
        ServerOpcodes::GuildRanks as u16
    );
    assert_eq!(reader.read_uint32().unwrap(), 5);
    for (idx, expected_name) in ["Guild Master", "Officer", "Veteran", "Member", "Initiate"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(reader.read_uint8().unwrap(), idx as u8);
        assert_eq!(reader.read_int32().unwrap(), idx as i32);
        let _flags = reader.read_uint32().unwrap();
        let _withdraw_gold = reader.read_uint32().unwrap();
        for _ in 0..wow_packet::packets::guild::GUILD_BANK_MAX_TABS_WIRE {
            let _tab_flags = reader.read_uint32().unwrap();
            let _tab_limit = reader.read_uint32().unwrap();
        }
        let name_len = reader.read_bits(7).unwrap() as usize;
        assert_eq!(reader.read_string(name_len).unwrap(), expected_name);
    }
    assert_eq!(reader.remaining(), 0);

    // 4. GuildPermissionsQuery
    gm.guild_cx()
        .handle_guild_permissions_query(WorldPacket::new_empty())
        .await;
    assert_eq!(
        drain_opcodes(&gm_rx)[0].0,
        ServerOpcodes::GuildPermissionsQueryResults as u16
    );

    // 5. GuildEventLogQuery
    gm.guild_cx()
        .handle_guild_event_log_query(WorldPacket::new_empty())
        .await;
    assert_eq!(
        drain_opcodes(&gm_rx)[0].0,
        ServerOpcodes::GuildEventLogQueryResults as u16
    );
}

#[tokio::test]
async fn invite_decline_auto_decline_and_accept_flow_end_to_end() {
    let guild_reg = Arc::new(GuildRegistry::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    player_reg.bind_canonical_map_manager(Arc::clone(&maps));

    let gm_guid = ObjectGuid::create_player(1, 2001);
    let ally_guid = ObjectGuid::create_player(1, 2002);
    let horde_guid = ObjectGuid::create_player(1, 2003);

    let (mut gm, gm_rx) =
        make_player_host(gm_guid, 20, "Bolvar", 1, 2, &guild_reg, &player_reg, &maps);
    let (mut ally, ally_rx) =
        make_player_host(ally_guid, 21, "Jaina", 1, 8, &guild_reg, &player_reg, &maps);
    let (_horde, _horde_rx) = make_player_host(
        horde_guid,
        22,
        "Thrall",
        2,
        7,
        &guild_reg,
        &player_reg,
        &maps,
    );

    let guild = guild_reg
        .create_guild(
            "Alliance Guard",
            seed_for(gm_guid, 20, "Bolvar", 1, 2),
            1_700_000_000,
        )
        .unwrap();
    let guild_id = guild.id;

    let encode_invite = |name: &str| {
        let mut p = client_pkt();
        p.write_bits(name.len() as u32, 9);
        p.write_bit(false);
        p.flush_bits();
        p.write_string(name);
        p.reset_read();
        p
    };

    // Cross-faction invite fails with GuildCommandResult (NotAllied).
    gm.guild_cx()
        .handle_guild_invite_by_name(encode_invite("Thrall"))
        .await;
    assert_eq!(
        drain_opcodes(&gm_rx)[0].0,
        ServerOpcodes::GuildCommandResult as u16
    );

    // Valid invite delivers GuildInvite to Jaina and CommandResult to Bolvar.
    gm.guild_cx()
        .handle_guild_invite_by_name(encode_invite("Jaina"))
        .await;
    assert_eq!(
        drain_opcodes(&gm_rx)[0].0,
        ServerOpcodes::GuildCommandResult as u16
    );
    assert_eq!(
        drain_opcodes(&ally_rx)[0].0,
        ServerOpcodes::GuildInvite as u16
    );
    assert_eq!(
        guild_reg.pending_invite_for(&ally_guid).map(|i| i.guild_id),
        Some(guild_id)
    );

    // Auto-decline packet clears pending invite.
    ally.guild_cx()
        .handle_guild_auto_decline_invitation(WorldPacket::new_empty())
        .await;
    assert!(guild_reg.pending_invite_for(&ally_guid).is_none());

    // Re-invite then accept -> Jaina joins guild, broadcasts GuildEventPlayerJoined.
    gm.guild_cx()
        .handle_guild_invite_by_name(encode_invite("Jaina"))
        .await;
    drain_opcodes(&gm_rx);
    drain_opcodes(&ally_rx);

    ally.guild_cx()
        .handle_accept_guild_invite(WorldPacket::new_empty())
        .await;
    assert_eq!(guild_reg.guild_id_for_player(&ally_guid), Some(guild_id));
    assert!(
        drain_opcodes(&gm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventPlayerJoined as u16)
    );

    // Auto-decline player flag blocks future invites directly on canonical Player!
    let auto_guid = ObjectGuid::create_player(1, 2004);
    let (mut auto_p, auto_rx) = make_player_host(
        auto_guid,
        23,
        "Varian",
        1,
        1,
        &guild_reg,
        &player_reg,
        &maps,
    );
    auto_p.core.mutate_canonical_player_like_cpp(|p| {
        p.set_player_flag(PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP)
    });
    gm.guild_cx()
        .handle_guild_invite_by_name(encode_invite("Varian"))
        .await;
    assert_eq!(
        drain_opcodes(&gm_rx)[0].0,
        ServerOpcodes::GuildCommandResult as u16
    );
    assert!(drain_opcodes(&auto_rx).is_empty());
    assert!(guild_reg.pending_invite_for(&auto_guid).is_none());

    // Clear flag -> invite succeeds, then manual DeclineGuildInvitation clears it.
    auto_p.core.mutate_canonical_player_like_cpp(|p| {
        p.remove_player_flag(PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP)
    });
    gm.guild_cx()
        .handle_guild_invite_by_name(encode_invite("Varian"))
        .await;
    assert!(guild_reg.pending_invite_for(&auto_guid).is_some());
    drain_opcodes(&gm_rx);
    auto_p
        .guild_cx()
        .handle_guild_decline_invitation(WorldPacket::new_empty())
        .await;
    assert!(guild_reg.pending_invite_for(&auto_guid).is_none());
}

#[tokio::test]
async fn ranks_motd_info_notes_emblem_promote_demote_assign_gm_transfer_kick_leave_disband() {
    let guild_reg = Arc::new(GuildRegistry::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    player_reg.bind_canonical_map_manager(Arc::clone(&maps));

    let gm_guid = ObjectGuid::create_player(1, 3001);
    let m1_guid = ObjectGuid::create_player(1, 3002);
    let m2_guid = ObjectGuid::create_player(1, 3003);

    let (mut gm, gm_rx) =
        make_player_host(gm_guid, 30, "Tirion", 1, 2, &guild_reg, &player_reg, &maps);
    let (mut m1, m1_rx) =
        make_player_host(m1_guid, 31, "Darion", 1, 6, &guild_reg, &player_reg, &maps);
    let (_m2, m2_rx) =
        make_player_host(m2_guid, 32, "Koltira", 1, 6, &guild_reg, &player_reg, &maps);

    let guild = guild_reg
        .create_guild(
            "Argent Crusade",
            seed_for(gm_guid, 30, "Tirion", 1, 2),
            1_700_000_000,
        )
        .unwrap();
    let guild_id = guild.id;
    invite_and_accept(&guild_reg, gm_guid, seed_for(m1_guid, 31, "Darion", 1, 6));
    invite_and_accept(&guild_reg, gm_guid, seed_for(m2_guid, 32, "Koltira", 1, 6));

    // Promote (Initiate rank 4 -> Member rank 3), Demote (3 -> 4), AssignMemberRank (4 -> Officer 1)
    let mut p = client_pkt();
    p.write_packed_guid(&m1_guid);
    p.reset_read();
    gm.guild_cx().handle_guild_promote_member(p).await;
    assert_eq!(
        guild_reg.get_by_id(guild_id).unwrap().members[&m1_guid].rank_id,
        3
    );
    assert!(
        drain_opcodes(&gm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildSendRankChange as u16)
    );

    let mut p = client_pkt();
    p.write_packed_guid(&m1_guid);
    p.reset_read();
    gm.guild_cx().handle_guild_demote_member(p).await;
    assert_eq!(
        guild_reg.get_by_id(guild_id).unwrap().members[&m1_guid].rank_id,
        4
    );
    drain_opcodes(&gm_rx);

    let mut p = client_pkt();
    p.write_packed_guid(&m1_guid);
    p.write_int32(1);
    p.reset_read();
    gm.guild_cx().handle_guild_assign_member_rank(p).await;
    assert_eq!(
        guild_reg.get_by_id(guild_id).unwrap().members[&m1_guid].rank_id,
        1
    );
    drain_opcodes(&gm_rx);

    // MOTD, InfoText, MemberNote
    let mut p = client_pkt();
    p.write_bits(10, 11);
    p.flush_bits();
    p.write_string("Raid 20:00");
    p.reset_read();
    gm.guild_cx().handle_guild_update_motd_text(p).await;
    assert_eq!(guild_reg.get_by_id(guild_id).unwrap().motd, "Raid 20:00");
    assert!(
        drain_opcodes(&m1_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventMotd as u16)
    );

    let mut p = client_pkt();
    p.write_bits(8, 11);
    p.flush_bits();
    p.write_string("Icecrown");
    p.reset_read();
    gm.guild_cx().handle_guild_update_info_text(p).await;
    assert_eq!(guild_reg.get_by_id(guild_id).unwrap().info_text, "Icecrown");

    let mut p = client_pkt();
    p.write_packed_guid(&m1_guid);
    p.write_bits(4, 8);
    p.write_bit(true);
    p.flush_bits();
    p.write_string("Tank");
    p.reset_read();
    gm.guild_cx().handle_guild_set_member_note(p).await;
    assert_eq!(
        guild_reg.get_by_id(guild_id).unwrap().members[&m1_guid].public_note,
        "Tank"
    );
    assert!(
        drain_opcodes(&m1_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildMemberUpdateNote as u16)
    );

    // AddRank, ShiftRank, SetRankPermissions, DeleteRank
    let mut p = client_pkt();
    p.write_bits(5, 7);
    p.flush_bits();
    p.write_int32(5);
    p.write_string("Trial");
    p.reset_read();
    gm.guild_cx().handle_guild_add_rank(p).await;
    assert_eq!(guild_reg.get_by_id(guild_id).unwrap().ranks.len(), 6);
    drain_opcodes(&gm_rx);

    let mut p = client_pkt();
    p.write_int32(5);
    p.write_bit(true);
    p.flush_bits();
    p.reset_read();
    gm.guild_cx().handle_guild_shift_rank(p).await;
    assert!(
        drain_opcodes(&gm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventRanksUpdated as u16)
    );

    let mut p = client_pkt();
    p.write_uint32(1);
    p.write_int32(1);
    p.write_uint32(rank_rights::GCHAT_LISTEN | rank_rights::GCHAT_SPEAK | rank_rights::INVITE);
    p.write_uint32(500);
    for _ in 0..wow_packet::packets::guild::GUILD_BANK_MAX_TABS_WIRE {
        p.write_uint32(0);
        p.write_uint32(0);
    }
    p.write_uint32(rank_rights::GCHAT_LISTEN | rank_rights::GCHAT_SPEAK);
    p.write_bits(7, 7);
    p.flush_bits();
    p.write_string("Captain");
    p.reset_read();
    gm.guild_cx().handle_guild_set_rank_permissions(p).await;
    assert_eq!(
        guild_reg
            .get_by_id(guild_id)
            .unwrap()
            .rank_by_id(1)
            .unwrap()
            .name,
        "Captain"
    );
    assert!(
        drain_opcodes(&gm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventRankChanged as u16)
    );

    // Rank at order 5 now holds m2 (shifted down), so deleting order 5 is rejected;
    // deleting order 4 (empty "Trial" rank) succeeds.
    let mut p = client_pkt();
    p.write_int32(5);
    p.reset_read();
    gm.guild_cx().handle_guild_delete_rank(p).await;
    assert_eq!(guild_reg.get_by_id(guild_id).unwrap().ranks.len(), 6);
    drain_opcodes(&gm_rx);

    let mut p = client_pkt();
    p.write_int32(4);
    p.reset_read();
    gm.guild_cx().handle_guild_delete_rank(p).await;
    assert_eq!(guild_reg.get_by_id(guild_id).unwrap().ranks.len(), 5);
    drain_opcodes(&gm_rx);

    // SaveGuildEmblem (at Tabard Designer NPC, costing 10g = 100,000 copper)
    let tabard_npc_guid =
        ObjectGuid::create_world_object(wow_core::guid::HighGuid::Creature, 0, 1, 0, 0, 5193, 77);
    spawn_test_npc(
        &maps,
        tabard_npc_guid,
        5193,
        NPCFlags1::TABARD_DESIGNER.bits(),
    );
    let mut p = client_pkt();
    p.write_packed_guid(&tabard_npc_guid);
    for v in [12, 3, 4, 5, 6] {
        p.write_int32(v);
    }
    p.reset_read();
    gm.guild_cx().handle_save_guild_emblem(p).await;
    assert_eq!(guild_reg.get_by_id(guild_id).unwrap().emblem.style, 12);
    let emblem_pkts = drain_opcodes(&gm_rx);
    assert!(
        emblem_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PlayerSaveGuildEmblem as u16)
    );
    assert!(
        emblem_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::QueryGuildInfoResponse as u16)
    );

    // OfficerRemoveMember (remove m2)
    let mut p = client_pkt();
    p.write_packed_guid(&m2_guid);
    p.reset_read();
    gm.guild_cx().handle_guild_officer_remove_member(p).await;
    assert_eq!(guild_reg.guild_id_for_player(&m2_guid), None);
    assert!(
        drain_opcodes(&m2_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventPlayerLeft as u16)
    );

    // Negative: Officer cannot disband (only GM)
    drain_opcodes(&m1_rx);
    m1.guild_cx()
        .handle_guild_delete(WorldPacket::new_empty())
        .await;
    assert!(guild_reg.get_by_id(guild_id).is_some());
    assert_eq!(
        drain_opcodes(&m1_rx)[0].0,
        ServerOpcodes::GuildCommandResult as u16
    );

    // Transfer GM to m1, then old GM leaves, then new GM disbands.
    let mut p = client_pkt();
    p.write_bits(6, 9);
    p.flush_bits();
    p.write_string("Darion");
    p.reset_read();
    gm.guild_cx().handle_guild_set_guild_master(p).await;
    assert_eq!(guild_reg.get_by_id(guild_id).unwrap().leader_guid, m1_guid);
    assert_eq!(
        guild_reg.get_by_id(guild_id).unwrap().members[&m1_guid].rank_id,
        GUILD_RANK_GUILD_MASTER
    );
    assert!(
        drain_opcodes(&gm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventNewLeader as u16)
    );

    // Old GM leaves cleanly.
    gm.guild_cx()
        .handle_guild_leave(WorldPacket::new_empty())
        .await;
    assert_eq!(guild_reg.guild_id_for_player(&gm_guid), None);

    // New GM disbands guild -> GuildEventDisbanded.
    drain_opcodes(&m1_rx);
    m1.guild_cx()
        .handle_guild_delete(WorldPacket::new_empty())
        .await;
    assert!(guild_reg.get_by_id(guild_id).is_none());
    assert!(
        drain_opcodes(&m1_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildEventDisbanded as u16)
    );
}

#[test]
fn hydrate_guild_registry_from_snapshot_reconstructs_full_guild_state() {
    use wow_persistence::{
        LoadedGuildBankRightRowLikeCpp, LoadedGuildEventLogRowLikeCpp, LoadedGuildMemberRowLikeCpp,
        LoadedGuildRankRowLikeCpp, LoadedGuildRowLikeCpp, LoadedGuildSnapshotLikeCpp,
    };

    let reg = GuildRegistry::new();
    let snap = LoadedGuildSnapshotLikeCpp {
        guilds: vec![LoadedGuildRowLikeCpp {
            guild_id: 7,
            name: "Knights of Ebon Blade".into(),
            leader_guid_low: 500,
            emblem_style: 10,
            emblem_color: 2,
            border_style: 1,
            border_color: 3,
            background_color: 4,
            info_text: "Acherus".into(),
            motd: "Suffer well".into(),
            created_date: 1_700_000_000,
            bank_money: 99_999,
        }],
        ranks: vec![
            LoadedGuildRankRowLikeCpp {
                guild_id: 7,
                rank_id: 0,
                rank_order: 0,
                name: "Highlord".into(),
                rights: rank_rights::ALL,
                bank_money_per_day: u32::MAX,
            },
            LoadedGuildRankRowLikeCpp {
                guild_id: 7,
                rank_id: 1,
                rank_order: 1,
                name: "Deathlord".into(),
                rights: rank_rights::GCHAT_LISTEN | rank_rights::GCHAT_SPEAK,
                bank_money_per_day: 250,
            },
        ],
        members: vec![LoadedGuildMemberRowLikeCpp {
            guild_id: 7,
            player_guid_low: 500,
            rank_id: 0,
            public_note: "Leader".into(),
            officer_note: "Secret".into(),
            name: "Darion".into(),
            level: 80,
            race_id: 1,
            class_id: 6,
            gender: 0,
            zone_id: 4395,
            account_id: 42,
            logout_time: 1_700_000_500,
        }],
        bank_rights: vec![LoadedGuildBankRightRowLikeCpp {
            guild_id: 7,
            tab_id: 0,
            rank_id: 1,
            rights: 3,
            slots_per_day: 15,
        }],
        event_logs: vec![LoadedGuildEventLogRowLikeCpp {
            guild_id: 7,
            log_guid: 1,
            event_type: 2,
            player_guid_1_low: 500,
            player_guid_2_low: 0,
            new_rank: 0,
            timestamp: 1_700_000_001,
        }],
        ..Default::default()
    };

    let loaded = crate::hydrate_guild_registry_from_snapshot_like_cpp(&reg, snap, 1);
    assert_eq!(loaded, 1);
    let g = reg.get_by_id(7).expect("hydrated guild 7");
    assert_eq!(g.name, "Knights of Ebon Blade");
    assert_eq!(g.motd, "Suffer well");
    assert_eq!(g.info_text, "Acherus");
    assert_eq!(g.bank_money, 99_999);
    assert_eq!(g.ranks.len(), 2);
    assert_eq!(g.rank_by_id(1).unwrap().tab_rights[0].flags, 3);
    assert_eq!(
        g.rank_by_id(1).unwrap().tab_rights[0].withdraw_item_limit,
        15
    );
    let leader_guid = ObjectGuid::create_player(1, 500);
    assert_eq!(reg.guild_id_for_player(&leader_guid), Some(7));
    assert_eq!(g.members[&leader_guid].public_note, "Leader");
    assert_eq!(g.event_log.len(), 1);
}

#[tokio::test]
async fn petition_charter_buy_offer_sign_rename_and_turn_in_creates_guild() {
    let guild_reg = Arc::new(GuildRegistry::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    player_reg.bind_canonical_map_manager(Arc::clone(&maps));

    let owner_guid = ObjectGuid::create_player(1, 4001);
    let (mut owner, owner_rx) = make_player_host(
        owner_guid,
        40,
        "Founder",
        1,
        2,
        &guild_reg,
        &player_reg,
        &maps,
    );

    // 1. PetitionShowList (with canonical Petitioner NPC on map)
    let npc_guid =
        ObjectGuid::create_world_object(wow_core::guid::HighGuid::Creature, 0, 1, 0, 0, 461, 10);
    spawn_test_npc(&maps, npc_guid, 461, NPCFlags1::PETITIONER.bits());
    let mut p = client_pkt();
    p.write_packed_guid(&npc_guid);
    p.reset_read();
    owner.guild_cx().handle_petition_show_list(p).await;
    assert_eq!(
        drain_opcodes(&owner_rx)[0].0,
        ServerOpcodes::PetitionShowList as u16
    );

    // 2. PetitionBuy (creates real item 5863 + deducts 1,000 copper + sends UpdateObject & ItemPushResult)
    let mut p = client_pkt();
    p.write_bits(9, 7);
    p.flush_bits();
    p.write_packed_guid(&npc_guid);
    p.write_uint32(0);
    p.write_string("Dawnblade");
    p.reset_read();
    owner.guild_cx().handle_petition_buy(p).await;
    let buy_pkts = drain_opcodes(&owner_rx);
    assert!(
        buy_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
    );
    assert!(
        buy_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
    let petition = guild_reg
        .get_petition_by_owner(&owner_guid)
        .expect("petition created");
    let item_guid = petition.item_guid;

    // 3. QueryPetition (returns Allow=true with live title)
    let mut p = client_pkt();
    p.write_uint32(petition.petition_id() as u32);
    p.write_guid(&item_guid);
    p.reset_read();
    owner.trade_cx().handle_query_petition(p);
    let q_pkts = drain_opcodes(&owner_rx);
    assert_eq!(q_pkts[0].0, ServerOpcodes::QueryPetitionResponse as u16);
    assert!(
        q_pkts[0]
            .1
            .windows(b"Dawnblade".len())
            .any(|w| w == b"Dawnblade")
    );

    // 4. PetitionShowSignatures
    let mut p = client_pkt();
    p.write_packed_guid(&item_guid);
    p.reset_read();
    owner.guild_cx().handle_petition_show_signatures(p).await;
    assert_eq!(
        drain_opcodes(&owner_rx)[0].0,
        ServerOpcodes::PetitionShowSignatures as u16
    );

    // 5. PetitionRenameGuild
    let mut p = client_pkt();
    p.write_packed_guid(&item_guid);
    p.write_bits(12, 7);
    p.flush_bits();
    p.write_string("Sunwell Pact");
    p.reset_read();
    owner.guild_cx().handle_petition_rename_guild(p).await;
    assert_eq!(
        drain_opcodes(&owner_rx)[0].0,
        ServerOpcodes::PetitionRenameGuildResponse as u16
    );
    assert_eq!(
        guild_reg.get_petition(&item_guid).unwrap().title,
        "Sunwell Pact"
    );

    // 6. Negative TurnInPetition before enough signatures
    let mut p = client_pkt();
    p.write_packed_guid(&item_guid);
    p.reset_read();
    owner.guild_cx().handle_turn_in_petition(p).await;
    assert_eq!(
        drain_opcodes(&owner_rx)[0].0,
        ServerOpcodes::TurnInPetitionResult as u16
    );
    assert!(guild_reg.get_by_name("Sunwell Pact").is_none());

    // 7. Offer + Sign by 4 distinct accounts
    for idx in 1..=4u64 {
        let s_guid = ObjectGuid::create_player(1, 4001 + idx as i64);
        let name = format!("Signer{idx}");
        let (mut signer, signer_rx) = make_player_host(
            s_guid,
            40 + idx as u32,
            &name,
            1,
            1,
            &guild_reg,
            &player_reg,
            &maps,
        );
        let mut p = client_pkt();
        p.write_packed_guid(&item_guid);
        p.write_packed_guid(&s_guid);
        p.reset_read();
        owner.guild_cx().handle_offer_petition(p).await;
        assert_eq!(
            drain_opcodes(&signer_rx)[0].0,
            ServerOpcodes::PetitionShowSignatures as u16
        );

        let mut p = client_pkt();
        p.write_guid(&item_guid);
        p.write_uint8(0);
        p.reset_read();
        signer.trade_cx().handle_sign_petition(p).await;
        assert_eq!(
            drain_opcodes(&signer_rx)[0].0,
            ServerOpcodes::PetitionSignResults as u16
        );
        drain_opcodes(&owner_rx);
    }

    // 8. TurnInPetition succeeds -> creates guild with 5 members (founder + 4 signers)
    let mut p = client_pkt();
    p.write_packed_guid(&item_guid);
    p.reset_read();
    owner.guild_cx().handle_turn_in_petition(p).await;
    let out = drain_opcodes(&owner_rx);
    assert!(
        out.iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildCommandResult as u16)
    );
    assert!(
        out.iter()
            .any(|(op, _)| *op == ServerOpcodes::TurnInPetitionResult as u16)
    );
    let guild = guild_reg
        .get_by_name("Sunwell Pact")
        .expect("guild created on turn-in");
    assert_eq!(guild.leader_guid, owner_guid);
    assert_eq!(guild.members.len(), 5);
    assert!(guild_reg.get_petition(&item_guid).is_none());
}

#[tokio::test]
async fn guild_bank_ten_item_transfer_handlers_parse_and_gate_cleanly() {
    let (mut host, _rx) = SocialTestHost::new();
    let banker = ObjectGuid::create_world_object(
        wow_core::guid::HighGuid::GameObject,
        0,
        1,
        571,
        0,
        777,
        99,
    );
    host.set_guild_id(42);

    let slot_pkt = || {
        let mut p = client_pkt();
        p.write_packed_guid(&banker);
        p.write_uint8(0);
        p.write_uint8(1);
        p.write_uint8(23);
        p.write_bit(false);
        p.flush_bits();
        p.reset_read();
        p
    };
    let stack_pkt = || {
        let mut p = client_pkt();
        p.write_packed_guid(&banker);
        p.write_uint8(0);
        p.write_uint8(1);
        p.write_uint8(23);
        p.write_uint32(5);
        p.write_bit(false);
        p.flush_bits();
        p.reset_read();
        p
    };
    let bank_move_pkt = || {
        let mut p = client_pkt();
        p.write_packed_guid(&banker);
        p.write_uint8(0);
        p.write_uint8(1);
        p.write_uint8(0);
        p.write_uint8(2);
        p.reset_read();
        p
    };
    let bank_stack_pkt = || {
        let mut p = client_pkt();
        p.write_packed_guid(&banker);
        p.write_uint8(0);
        p.write_uint8(1);
        p.write_uint8(0);
        p.write_uint8(2);
        p.write_uint32(3);
        p.reset_read();
        p
    };

    host.guild_bank_cx()
        .handle_store_guild_bank_item(slot_pkt())
        .await;
    host.guild_bank_cx()
        .handle_swap_item_with_guild_bank_item(slot_pkt())
        .await;
    host.guild_bank_cx()
        .handle_swap_guild_bank_item_with_guild_bank_item(bank_move_pkt())
        .await;
    host.guild_bank_cx()
        .handle_move_guild_bank_item(bank_move_pkt())
        .await;
    host.guild_bank_cx()
        .handle_merge_item_with_guild_bank_item(stack_pkt())
        .await;
    host.guild_bank_cx()
        .handle_split_item_to_guild_bank(stack_pkt())
        .await;
    host.guild_bank_cx()
        .handle_merge_guild_bank_item_with_item(stack_pkt())
        .await;
    host.guild_bank_cx()
        .handle_split_guild_bank_item_to_inventory(stack_pkt())
        .await;
    host.guild_bank_cx()
        .handle_merge_guild_bank_item_with_guild_bank_item(bank_stack_pkt())
        .await;
    host.guild_bank_cx()
        .handle_split_guild_bank_item(bank_stack_pkt())
        .await;
}
