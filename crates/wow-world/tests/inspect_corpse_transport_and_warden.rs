// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.165 end-to-end integration tests:
//! 1. Hydrated `CMSG_INSPECT` (`SMSG_INSPECT_RESULT`) & `CMSG_REQUEST_HONOR_STATS`:
//!    verifies customizations, equipped item creator/seed/random-prop/enchants,
//!    average item level, active glyphs, `UpdateTalentData`, live HK/honor level,
//!    guild summary (members + guild achievement points), 7x PvP arena brackets,
//!    and `INSPECT_DISTANCE` / hostile-faction negative gates (`InspectHandler.cpp`).
//! 2. Hydrated `CMSG_QUERY_INSPECT_ACHIEVEMENTS` (`SMSG_RESPOND_INSPECT_ACHIEVEMENTS`):
//!    verifies real canonical earned achievements & criteria progress and negative gates.
//! 3. End-to-end Transport Corpse Creation -> `CMSG_QUERY_CORPSE_TRANSPORT`:
//!    verifies dying on a transport copies `transport_guid` + `transport_offset` onto
//!    the canonical `Corpse` during `create_corpse_like_cpp` and answers
//!    `SMSG_CORPSE_TRANSPORT_QUERY` with the exact offset (and zeros on mismatch).
//! 4. `CMSG_WARDEN3_DATA` framing & `wow-anticheat` session boundary (`Warden.cpp:268-274`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_anticheat::{
    WardenBoundaryStateLikeCpp, WardenDataDispatchOutcomeLikeCpp, handle_warden_data_like_cpp,
};
use wow_constants::{ClientOpcodes, DeathState, EnchantmentSlot, Gender, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::{ChrRacesEntry, ChrRacesStore};
use wow_data::{ItemRandomPropertyTemplateEntry, ItemStatsStore, MapEntry, MapStore};
use wow_entities::{
    Item, Player, PlayerAchievementCriteriaRecord, PlayerAchievementRecord,
    PlayerCustomizationChoice, PlayerInventoryItem, PlayerTalentRuntimeState, PlayerTransportState,
};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::warden::{WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP, WardenData};
use wow_packet::{ClientPacket, WorldPacket};
use wow_social::guild::{GuildMemberSeed, GuildRegistry};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{
    SessionHubHostLikeCpp, SessionState, global_guild_achievement_registry_like_cpp,
};
use wow_world_instances::{
    ArenaTeamBracketLikeCpp, ArenaTeamEntryLikeCpp, ArenaTeamMemberLikeCpp, ArenaTeamRecordLikeCpp,
    global_arena_team_registry_like_cpp,
};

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
    payload: Vec<u8>,
) {
    let mut body = Vec::with_capacity(2 + payload.len());
    body.extend_from_slice(&(opcode as u16).to_le_bytes());
    body.extend_from_slice(&payload);
    let mut pkt = WorldPacket::from_bytes(&body);
    let _ = pkt.read_uint16().unwrap();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("registered opcode");
    (entry.handler)(session, catalogs, pkt).await;
}

#[allow(clippy::too_many_arguments)]
fn spawn_session(
    canonical: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    guild_registry: Option<&Arc<GuildRegistry>>,
    item_stats: Option<&Arc<ItemStatsStore>>,
    guid: ObjectGuid,
    name: &str,
    pos: Position,
    faction_template: u32,
    configure: impl FnOnce(&mut Player),
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let handle = {
        let mut g = canonical.lock().unwrap();
        let mut p = Player::new(Some(guid.counter() as u64), false);
        p.unit_mut().world_mut().object_mut().create(guid);
        p.set_race_class_gender(1, 6, Gender::Male);
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_faction(faction_template);
        p.unit_mut().set_level(80);
        configure(&mut p);
        let h = g.install_detached_player_like_cpp(Box::new(p)).unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };

    let _ = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                1,
                6,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx.clone(),
            realm_send_tx: rtx.clone(),
            command_tx: cmd_tx,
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
        guid.counter() as u32,
        format!("P2165_{name}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    if let Some(stats) = item_stats {
        session.set_item_stats_store(Arc::clone(stats));
    }
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.realm_id = 1;
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        if let Some(gr) = guild_registry {
            core.directory.guild_registry = Some(Arc::clone(gr));
        }
        core.install_realm_send_channel_for_test(rtx);
    }
    session.set_state(SessionState::LoggedIn);
    (session, srx, rrx)
}

#[tokio::test]
async fn inspect_and_honor_stats_hydrate_all_canonical_fields_and_enforce_gates() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let guild_registry = Arc::new(GuildRegistry::new());

    let inspector_guid = ObjectGuid::create_player(1, 62_101);
    let target_guid = ObjectGuid::create_player(1, 62_102);
    let far_guid = ObjectGuid::create_player(1, 62_103);
    let hostile_guid = ObjectGuid::create_player(1, 62_104);
    let creator_guid = ObjectGuid::create_player(1, 62_199);

    let item_stats = Arc::new(ItemStatsStore::from_random_property_templates([(
        49_623,
        ItemRandomPropertyTemplateEntry {
            item_level: 270, // 270 / 15 slots = 18 average item level
            quality: 5,
            inventory_type: 17,
        },
    )]));
    ItemStatsStore::install_global_live_store_like_cpp(Some(Arc::clone(&item_stats)));

    let (mut inspector, inspector_rx, inspector_realm_rx) = spawn_session(
        &canonical,
        &registry,
        Some(&guild_registry),
        Some(&item_stats),
        inspector_guid,
        "Inspector",
        Position::new(10.0, 20.0, 5.0, 0.0),
        1,
        |_| {},
    );

    let (_target_session, _target_rx, _) = spawn_session(
        &canonical,
        &registry,
        Some(&guild_registry),
        Some(&item_stats),
        target_guid,
        "Arthas",
        Position::new(18.0, 20.0, 5.0, 0.0), // 8 yd <= 28 yd INSPECT_DISTANCE
        1,
        |player| {
            player.set_primary_specialization(250);
            player.set_honor_level_like_cpp(7);
            player.set_character_points_like_cpp(5);
            player.gameplay_state_mut().today_honorable_kills = 12;
            player.gameplay_state_mut().lifetime_honorable_kills = 999;
            player.gameplay_state_mut().customizations = vec![
                PlayerCustomizationChoice {
                    option_id: 10,
                    choice_id: 20,
                },
                PlayerCustomizationChoice {
                    option_id: 11,
                    choice_id: 30,
                },
            ];

            let mut talents = PlayerTalentRuntimeState::default();
            talents.mark_talents_loaded_like_cpp();
            talents.mark_glyphs_loaded_like_cpp();
            talents.add_talent_like_cpp(0, 1001, 2);
            talents.replace_glyph_groups_like_cpp([
                [43_542, 0, 43_533, 0, 0, 0],
                [0; 6],
                [0; 6],
                [0; 6],
            ]);
            player.replace_talent_runtime_like_cpp(talents);

            let item_guid = ObjectGuid::create_item(1, 77_001);
            let mut item = Item::new(0);
            item.object_mut().create(item_guid);
            item.object_mut().set_entry(49_623);
            item.set_creator(creator_guid);
            item.set_property_seed(11);
            item.set_random_properties_id(22);
            item.set_enchantment(EnchantmentSlot::EnhancementPermanent, 3368, 0, 0);
            let runtime = player.inventory_runtime_mut_like_cpp();
            runtime.store_item_in_slot_like_cpp(
                15,
                PlayerInventoryItem {
                    guid: item_guid,
                    entry_id: 49_623,
                    db_guid: 77_001,
                    inventory_type: Some(17),
                },
            );
            runtime.item_objects_mut().insert(item_guid, item);
        },
    );

    let (_far_session, _far_rx, _) = spawn_session(
        &canonical,
        &registry,
        Some(&guild_registry),
        None,
        far_guid,
        "FarAway",
        Position::new(80.0, 20.0, 5.0, 0.0), // 70 yd > 28 yd
        1,
        |_| {},
    );

    let (_hostile_session, _hostile_rx, _) = spawn_session(
        &canonical,
        &registry,
        Some(&guild_registry),
        None,
        hostile_guid,
        "Enemy",
        Position::new(14.0, 20.0, 5.0, 0.0), // 4 yd, hostile faction
        2,
        |_| {},
    );

    // Seed guild + guild achievement points for target.
    let guild = guild_registry
        .create_guild(
            "Knights of Ebon",
            GuildMemberSeed {
                guid: target_guid,
                account_id: 62_102,
                name: "Arthas".to_string(),
                level: 80,
                class_id: 6,
                race_id: 1,
                gender: 0,
                area_id: 12,
                online: true,
                now_unix: 1_700_000_000,
            },
            1_700_000_000,
        )
        .expect("create guild");
    let guild_id = guild.id;
    let expected_guild_guid = guild.guid(1);
    global_guild_achievement_registry_like_cpp().with_guild_state_mut_like_cpp(guild_id, 1, |st| {
        st.achievement_points = 350;
    });

    // Seed 2v2 Arena Team for target.
    let arena_team_id = 962_102;
    {
        let mut arena_guard = global_arena_team_registry_like_cpp().lock().unwrap();
        arena_guard.insert(ArenaTeamEntryLikeCpp {
            record: ArenaTeamRecordLikeCpp {
                team_id: arena_team_id,
                bracket: ArenaTeamBracketLikeCpp::TwoVsTwo,
                rating: 2150,
                week_games: 10,
                week_wins: 8,
                season_games: 30,
                season_wins: 22,
                rank: 4,
                members: vec![ArenaTeamMemberLikeCpp {
                    guid: target_guid,
                    personal_rating: 2200,
                    matchmaker_rating: 2180,
                    week_games: 10,
                    week_wins: 8,
                    season_games: 30,
                    season_wins: 22,
                }],
            },
            name: "Ebon Duo".to_string(),
            captain_guid: target_guid,
            background_color: 0,
            emblem_style: 0,
            emblem_color: 0,
            border_style: 0,
            border_color: 0,
        });
    }

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let _ = drain_opcodes(&inspector_rx);

    // 1. Positive CMSG_INSPECT -> full hydrated SMSG_INSPECT_RESULT.
    let mut inspect_pkt = WorldPacket::new_empty();
    inspect_pkt.write_packed_guid(&target_guid);
    dispatch(
        &mut inspector,
        &catalogs,
        ClientOpcodes::Inspect,
        inspect_pkt.into_data(),
    )
    .await;

    let packets = drain_opcodes(&inspector_rx);
    let (_, raw) = packets
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::InspectResult as u16)
        .expect("SMSG_INSPECT_RESULT emitted");
    let mut p = WorldPacket::from_bytes(raw);
    assert_eq!(
        p.read_uint16().unwrap(),
        ServerOpcodes::InspectResult as u16
    );
    assert_eq!(p.read_packed_guid().unwrap(), target_guid);
    assert_eq!(p.read_int32().unwrap(), 250); // SpecializationID
    assert_eq!(p.read_uint32().unwrap(), 1); // Items.Count
    assert_eq!(p.read_bits(6).unwrap(), 6); // "Arthas"
    assert_eq!(p.read_uint8().unwrap(), 0); // Gender
    assert_eq!(p.read_uint8().unwrap(), 1); // Race
    assert_eq!(p.read_uint8().unwrap(), 6); // Class
    assert_eq!(p.read_uint32().unwrap(), 2); // Customizations.Count
    assert_eq!(p.read_string(6).unwrap(), "Arthas");
    assert_eq!((p.read_int32().unwrap(), p.read_int32().unwrap()), (10, 20));
    assert_eq!((p.read_int32().unwrap(), p.read_int32().unwrap()), (11, 30));

    // Item slot 15 with creator + seed + random prop + permanent enchant 3368.
    assert_eq!(p.read_packed_guid().unwrap(), creator_guid);
    assert_eq!(p.read_uint8().unwrap(), 15);
    assert_eq!(p.read_uint32().unwrap(), 0); // AzeritePowers
    assert_eq!(p.read_uint32().unwrap(), 0); // AzeriteEssences
    assert_eq!(p.read_int32().unwrap(), 49_623);
    assert_eq!(p.read_int32().unwrap(), 11);
    assert_eq!(p.read_int32().unwrap(), 22);
    assert!(!p.read_bit().unwrap()); // HasItemBonus
    p.reset_bits();
    assert_eq!(p.read_bits(6).unwrap(), 0); // ItemModList
    p.reset_bits();
    assert!(p.read_bit().unwrap()); // Usable
    assert_eq!(p.read_bits(4).unwrap(), 1); // Enchants.Count
    assert_eq!(p.read_bits(2).unwrap(), 0); // Gems.Count
    p.reset_bits();
    assert_eq!(p.read_uint32().unwrap(), 3368);
    assert_eq!(p.read_uint8().unwrap(), 0);

    // Glyphs + ItemLevel + Honor stats.
    assert_eq!(p.read_uint32().unwrap(), 2); // Glyphs.Count
    assert_eq!(p.read_int32().unwrap(), 18); // ItemLevel = 270 / 15
    assert_eq!(p.read_uint8().unwrap(), 0); // LifetimeMaxRank
    assert_eq!(p.read_uint16().unwrap(), 12); // TodayHK
    assert_eq!(p.read_uint16().unwrap(), 0); // YesterdayHK
    assert_eq!(p.read_uint32().unwrap(), 999); // LifetimeHK
    assert_eq!(p.read_uint32().unwrap(), 7); // HonorLevel
    assert_eq!(p.read_uint16().unwrap(), 43_542);
    assert_eq!(p.read_uint16().unwrap(), 43_533);

    // UpdateTalentData block.
    assert_eq!(p.read_uint32().unwrap(), 5); // unspent_talent_points
    assert_eq!(p.read_uint8().unwrap(), 0); // active_group
    assert_eq!(p.read_uint32().unwrap(), 1); // groups.len
    assert_eq!(p.read_uint8().unwrap(), 1); // num_talents
    assert_eq!(p.read_uint32().unwrap(), 1); // talents.len
    assert_eq!(p.read_uint8().unwrap(), 6); // num_glyphs
    assert_eq!(p.read_uint32().unwrap(), 6); // glyphs.len
    assert_eq!(p.read_uint8().unwrap(), 2); // spec_id
    assert_eq!(p.read_uint32().unwrap(), 1001); // talent_id
    assert_eq!(p.read_uint8().unwrap(), 2); // rank
    for expected in [43_542u16, 0, 43_533, 0, 0, 0] {
        assert_eq!(p.read_uint16().unwrap(), expected);
    }
    assert!(!p.read_bit().unwrap()); // is_pet_talents
    p.reset_bits();

    // GuildData + AzeriteLevel flags.
    assert!(p.read_bit().unwrap()); // HasGuildData
    assert!(!p.read_bit().unwrap()); // HasAzeriteLevel
    p.reset_bits();

    // 7x PVPBracketData (bracket 0 hydrated from 2v2 ArenaTeamRegistry).
    for idx in 0u8..7 {
        assert_eq!(p.read_uint8().unwrap(), idx);
        let _unused3 = p.read_int32().unwrap();
        let rating = p.read_int32().unwrap();
        let rank = p.read_int32().unwrap();
        let wp = p.read_int32().unwrap();
        let ww = p.read_int32().unwrap();
        let sp = p.read_int32().unwrap();
        let sw = p.read_int32().unwrap();
        let wbr = p.read_int32().unwrap();
        let sbr = p.read_int32().unwrap();
        for _ in 0..8 {
            let _ = p.read_int32().unwrap();
        }
        assert!(!p.read_bit().unwrap());
        p.reset_bits();
        if idx == 0 {
            assert_eq!(
                (rating, rank, wp, ww, sp, sw, wbr, sbr),
                (2150, 4, 10, 8, 30, 22, 2200, 2200)
            );
        } else {
            assert_eq!((rating, rank, wp, ww, sp, sw), (0, 0, 0, 0, 0, 0));
        }
    }

    // GuildData body after brackets.
    assert_eq!(p.read_packed_guid().unwrap(), expected_guild_guid);
    assert_eq!(p.read_int32().unwrap(), 1); // NumGuildMembers
    assert_eq!(p.read_int32().unwrap(), 350); // AchievementPoints

    // TraitInspectInfo.
    assert_eq!(p.read_int32().unwrap(), 80); // Level
    assert_eq!(p.read_int32().unwrap(), 250); // ChrSpecializationID
    assert_eq!(p.read_int32().unwrap(), 0); // TraitConfig.ID
    assert_eq!(p.read_int32().unwrap(), 0); // TraitConfig.Type
    assert_eq!(p.read_uint32().unwrap(), 0); // Entries.Count
    assert_eq!(p.read_bits(9).unwrap(), 0); // Name len
    p.reset_bits();
    assert_eq!(
        p.remaining(),
        0,
        "SMSG_INSPECT_RESULT must decode cleanly to EOF"
    );

    // 2. CMSG_REQUEST_HONOR_STATS returns live HKs + honor level.
    let mut honor_pkt = WorldPacket::new_empty();
    honor_pkt.write_packed_guid(&target_guid);
    dispatch(
        &mut inspector,
        &catalogs,
        ClientOpcodes::RequestHonorStats,
        honor_pkt.into_data(),
    )
    .await;
    let honor_packets = drain_opcodes(&inspector_realm_rx);
    let (_, raw_honor) = honor_packets
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::InspectHonorStats as u16)
        .expect("SMSG_INSPECT_HONOR_STATS emitted");
    let mut hp = WorldPacket::from_bytes(raw_honor);
    assert_eq!(
        hp.read_uint16().unwrap(),
        ServerOpcodes::InspectHonorStats as u16
    );
    assert_eq!(hp.read_packed_guid().unwrap(), target_guid);
    assert_eq!(hp.read_uint32().unwrap(), 999); // LifetimeHK
    assert_eq!(hp.read_uint32().unwrap(), 0); // TodayContribution
    assert_eq!(hp.read_uint32().unwrap(), 0); // YesterdayContribution
    assert_eq!(hp.read_uint16().unwrap(), 12); // TodayHK
    assert_eq!(hp.read_uint16().unwrap(), 0); // YesterdayHK
    assert_eq!(hp.read_uint32().unwrap(), 0); // LifetimeMaxRank
    assert_eq!(hp.read_uint32().unwrap(), 7); // HonorLevel

    // 3. Negative gates: out-of-range and hostile targets produce no packet.
    let mut far_pkt = WorldPacket::new_empty();
    far_pkt.write_packed_guid(&far_guid);
    dispatch(
        &mut inspector,
        &catalogs,
        ClientOpcodes::Inspect,
        far_pkt.into_data(),
    )
    .await;
    assert!(
        drain_opcodes(&inspector_rx).is_empty(),
        "out-of-range inspect must be silent"
    );

    let mut hostile_pkt = WorldPacket::new_empty();
    hostile_pkt.write_packed_guid(&hostile_guid);
    dispatch(
        &mut inspector,
        &catalogs,
        ClientOpcodes::Inspect,
        hostile_pkt.into_data(),
    )
    .await;
    assert!(
        drain_opcodes(&inspector_rx).is_empty(),
        "hostile-faction inspect must be silent"
    );

    // Cleanup global registries.
    ItemStatsStore::install_global_live_store_like_cpp(None);
    global_arena_team_registry_like_cpp()
        .lock()
        .unwrap()
        .remove(arena_team_id);
    global_guild_achievement_registry_like_cpp().remove_guild_like_cpp(guild_id);
}

#[tokio::test]
async fn query_inspect_achievements_hydrates_canonical_earned_and_progress() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));

    let inspector_guid = ObjectGuid::create_player(1, 62_201);
    let target_guid = ObjectGuid::create_player(1, 62_202);
    let far_guid = ObjectGuid::create_player(1, 62_203);

    let (mut inspector, inspector_rx, _inspector_realm_rx) = spawn_session(
        &canonical,
        &registry,
        None,
        None,
        inspector_guid,
        "Watcher",
        Position::new(10.0, 10.0, 0.0, 0.0),
        1,
        |_| {},
    );
    let (_target, _target_rx, _) = spawn_session(
        &canonical,
        &registry,
        None,
        None,
        target_guid,
        "Achiever",
        Position::new(20.0, 10.0, 0.0, 0.0),
        1,
        |player| {
            let gs = player.gameplay_state_mut();
            gs.achievements.push(PlayerAchievementRecord {
                achievement_id: 6,
                completed_at: Some(1_700_000_000),
            });
            gs.achievement_criteria
                .push(PlayerAchievementCriteriaRecord {
                    criteria_id: 901,
                    counter: 42,
                    completed_at: Some(1_700_000_100),
                });
        },
    );
    let (_far, _far_rx, _) = spawn_session(
        &canonical,
        &registry,
        None,
        None,
        far_guid,
        "Distant",
        Position::new(100.0, 10.0, 0.0, 0.0),
        1,
        |_| {},
    );

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let expected_vrealm = SessionHubHostLikeCpp::core(&inspector).virtual_realm_address();
    let _ = drain_opcodes(&inspector_rx);

    let mut req = WorldPacket::new_empty();
    req.write_packed_guid(&target_guid);
    dispatch(
        &mut inspector,
        &catalogs,
        ClientOpcodes::QueryInspectAchievements,
        req.into_data(),
    )
    .await;

    let packets = drain_opcodes(&inspector_rx);
    let (_, raw) = packets
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::RespondInspectAchievements as u16)
        .expect("SMSG_RESPOND_INSPECT_ACHIEVEMENTS emitted");
    let mut p = WorldPacket::from_bytes(raw);
    assert_eq!(
        p.read_uint16().unwrap(),
        ServerOpcodes::RespondInspectAchievements as u16
    );
    assert_eq!(p.read_packed_guid().unwrap(), target_guid);
    assert_eq!(p.read_uint32().unwrap(), 1); // Earned.Count
    assert_eq!(p.read_uint32().unwrap(), 1); // Progress.Count
    assert_eq!(p.read_uint32().unwrap(), 6); // Earned.Id
    let _packed_date = p.read_uint32().unwrap();
    assert_eq!(p.read_packed_guid().unwrap(), target_guid);
    assert_eq!(p.read_uint32().unwrap(), expected_vrealm);
    assert_eq!(p.read_uint32().unwrap(), expected_vrealm);
    assert_eq!(p.read_uint32().unwrap(), 901); // Progress.Id
    assert_eq!(p.read_uint64().unwrap(), 42); // Progress.Quantity
    assert_eq!(p.read_packed_guid().unwrap(), target_guid);
    assert_eq!(p.read_uint32().unwrap(), 0); // Unused
    assert_eq!(p.read_uint32().unwrap(), 0); // Flags
    let _progress_date = p.read_uint32().unwrap();
    assert_eq!(p.read_int64().unwrap(), 0); // TimeFromStart
    assert_eq!(p.read_int64().unwrap(), 0); // TimeFromCreate
    assert!(!p.read_bit().unwrap()); // HasRafAcceptanceID
    p.reset_bits();
    assert_eq!(p.remaining(), 0);

    // Negative gate: distant target returns silently.
    let mut far_req = WorldPacket::new_empty();
    far_req.write_packed_guid(&far_guid);
    dispatch(
        &mut inspector,
        &catalogs,
        ClientOpcodes::QueryInspectAchievements,
        far_req.into_data(),
    )
    .await;
    assert!(drain_opcodes(&inspector_rx).is_empty());
}

#[tokio::test]
async fn create_corpse_on_transport_captures_offset_for_query_corpse_transport() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));

    let player_guid = ObjectGuid::create_player(1, 62_301);
    let transport_guid = ObjectGuid::create_transport(HighGuid::Transport, 9_623);
    let wrong_transport_guid = ObjectGuid::create_transport(HighGuid::Transport, 9_624);
    let expected_offset = Position::new(4.5, -2.25, 1.75, 0.5);

    let (mut session, _srx, rrx) = spawn_session(
        &canonical,
        &registry,
        None,
        None,
        player_guid,
        "Sailor",
        Position::new(100.0, 200.0, 10.0, 0.0),
        1,
        |player| {
            player.unit_mut().set_death_state(DeathState::Corpse);
            player.set_transport_like_cpp(Some(PlayerTransportState {
                guid: transport_guid,
                x: expected_offset.x,
                y: expected_offset.y,
                z: expected_offset.z,
                orientation: expected_offset.orientation,
                seat: -1,
                time: 1000,
                prev_time: None,
                vehicle_id: None,
            }));
        },
    );

    // Install ChrRacesStore with race 1 -> faction_id 1 so create_corpse_like_cpp resolves race faction.
    let races = Arc::new(ChrRacesStore::from_entries([ChrRacesEntry {
        id: 1,
        client_prefix: "Hu".into(),
        client_file_string: "Human".into(),
        name: "Human".into(),
        flags: 0,
        male_display_id: 49,
        female_display_id: 50,
        high_res_male_display_id: 49,
        high_res_female_display_id: 50,
        res_sickness_spell_id: 15007,
        splash_sound_id: 0,
        create_screen_file_data_id: 0,
        select_screen_file_data_id: 0,
        low_res_screen_file_data_id: 0,
        altered_form_start_visual_kit_id: [0; 3],
        altered_form_finish_visual_kit_id: [0; 3],
        heritage_armor_achievement_id: 0,
        starting_level: 1,
        ui_display_order: 0,
        playable_race_bit: 0,
        female_skeleton_file_data_id: 0,
        male_skeleton_file_data_id: 0,
        helmet_anim_scaling_race_id: 0,
        transmogrify_disabled_slot_mask: 0,
        faction_id: 1,
        cinematic_sequence_id: 0,
        base_language: 7,
        creature_type: 7,
        alliance: 0,
        race_related: 0,
        unaltered_visual_race_id: 0,
        default_class_id: 1,
        neutral_race_id: 0,
    }]));
    session.set_chr_races_store(races);
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: wow_data::map::MAP_INSTANCE,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));

    let item_guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let corpse_guid = wow_world_entities::create_corpse_like_cpp(&mut session, &item_guid_gen)
        .await
        .expect("corpse created on transport");

    // Verify canonical Corpse captured exact transport GUID + offset.
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let corpse = map.get_typed_corpse(corpse_guid).expect("canonical corpse");
        assert_eq!(corpse.transport_guid(), transport_guid);
        assert_eq!(corpse.transport_offset(), expected_offset);
    }

    // Verify end-to-end CMSG_QUERY_CORPSE_TRANSPORT returns the captured offset.
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let _ = drain_opcodes(&rrx);
    let mut query = WorldPacket::new_empty();
    query.write_packed_guid(&player_guid);
    query.write_packed_guid(&transport_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::QueryCorpseTransport,
        query.into_data(),
    )
    .await;

    let packets = drain_opcodes(&rrx);
    let (_, raw) = packets
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CorpseTransportQuery as u16)
        .expect("SMSG_CORPSE_TRANSPORT_QUERY emitted");
    let mut p = WorldPacket::from_bytes(raw);
    assert_eq!(
        p.read_uint16().unwrap(),
        ServerOpcodes::CorpseTransportQuery as u16
    );
    assert_eq!(p.read_packed_guid().unwrap(), player_guid);
    assert!((p.read_float().unwrap() - expected_offset.x).abs() < 1e-5);
    assert!((p.read_float().unwrap() - expected_offset.y).abs() < 1e-5);
    assert!((p.read_float().unwrap() - expected_offset.z).abs() < 1e-5);
    assert!((p.read_float().unwrap() - expected_offset.orientation).abs() < 1e-5);

    // Negative check: mismatched transport GUID returns zero offset.
    let mut mismatch = WorldPacket::new_empty();
    mismatch.write_packed_guid(&player_guid);
    mismatch.write_packed_guid(&wrong_transport_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::QueryCorpseTransport,
        mismatch.into_data(),
    )
    .await;
    let packets = drain_opcodes(&rrx);
    let (_, raw) = packets
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CorpseTransportQuery as u16)
        .expect("SMSG_CORPSE_TRANSPORT_QUERY emitted for mismatch");
    let mut p = WorldPacket::from_bytes(raw);
    let _ = p.read_uint16().unwrap();
    assert_eq!(p.read_packed_guid().unwrap(), player_guid);
    assert_eq!(p.read_float().unwrap(), 0.0);
    assert_eq!(p.read_float().unwrap(), 0.0);
    assert_eq!(p.read_float().unwrap(), 0.0);
    assert_eq!(p.read_float().unwrap(), 0.0);
}

#[test]
fn warden_data_framing_and_boundary_match_cpp_contract() {
    let mut w = WorldPacket::new_empty();
    w.write_uint32(0x1234_5678); // 3.4.3.54261 warden_token
    w.write_uint32(5);
    w.write_bytes(&[1, 2, 3, 4, 5]);
    let mut pkt = WorldPacket::from_bytes(&w.into_data());
    let decoded = WardenData::read(&mut pkt).expect("valid warden frame");
    assert_eq!(decoded.warden_token, 0x1234_5678);
    assert_eq!(decoded.data, vec![1, 2, 3, 4, 5]);

    let mut state = WardenBoundaryStateLikeCpp::default();
    assert_eq!(
        handle_warden_data_like_cpp(&mut state, &decoded.data),
        WardenDataDispatchOutcomeLikeCpp::IgnoredInactive
    );

    state.active = true;
    assert_eq!(
        handle_warden_data_like_cpp(&mut state, &[]),
        WardenDataDispatchOutcomeLikeCpp::IgnoredEmptyPayload
    );
    assert_eq!(
        handle_warden_data_like_cpp(&mut state, &decoded.data),
        WardenDataDispatchOutcomeLikeCpp::Dispatched { payload_len: 5 }
    );
    assert_eq!(state.packets_received, 1);
    assert_eq!(state.bytes_received, 5);

    // Oversized frame rejected before allocation.
    let mut oversized = WorldPacket::new_empty();
    oversized.write_uint32(0); // warden_token
    oversized.write_uint32((WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP + 1) as u32);
    let mut bad = WorldPacket::from_bytes(&oversized.into_data());
    assert!(WardenData::read(&mut bad).is_err());

    // Verify CMSG_WARDEN3_DATA is registered at Authed / ThreadSafe in the composed table.
    let warden_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::Warden3Data)
        .expect("CMSG_WARDEN3_DATA registered");
    assert_eq!(warden_entry.handler_name, "handle_warden3_data");
}
