// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.212 integration tests: Live RBAC-gated GM `.command` / `!command`
//! framework, explicit RBAC grant/deny precedence, stealth non-GM passthrough,
//! and core world/player/combat/cheat GM commands (`ChatHandler.cpp:212-236`,
//! `RBAC.cpp:200-233`, `cs_*.cpp`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, PowerType, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::{
    GameTeleRowLikeCpp, GameTeleStoreLikeCpp, MapEntry, MapStore, RBAC_PERM_COMMAND_GPS,
    RBAC_PERM_COMMAND_TELE, RbacAccountPermissionsLikeCpp, RbacCatalogLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord, Player, PlayerSpellCooldownRecord};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_TELE_TEST_LOCK: Mutex<()> = Mutex::new(());

const SPELL_GM_TEST_FIREBALL: i32 = 133;
const SPELL_GM_TEST_BUFF: i32 = 1459;

fn build_chat_say_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_uint16(ClientOpcodes::ChatMessageSay as u16);
    w.write_int32(7); // LANG_COMMON
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false); // is_secure
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut pkt = WorldPacket::from_bytes(w.data());
    pkt.skip_opcode();
    pkt
}

async fn send_say(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    text: &str,
) {
    let say_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageSay)
        .expect("ChatMessageSay registered");
    (say_entry.handler)(session, catalogs, build_chat_say_packet(text)).await;
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        let op = WorldPacket::from_bytes(&raw).server_opcode();
        out.push((op, raw));
    }
    out
}

fn build_test_map_store() -> Arc<MapStore> {
    let map0 = MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    };
    Arc::new(MapStore::from_entries([map0]))
}

fn spawn_test_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    security: u8,
    explicit_rbac: &[(u32, bool)],
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(8); // Mage (has Mana)
        u.set_level(10);
        u.set_max_health(1_000);
        u.set_health(1_000);
        u.set_power_index(PowerType::Mana, Some(0));
        u.set_max_power(PowerType::Mana, 500);
        u.set_power(PowerType::Mana, 250);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    player.set_zone_id_like_cpp(12);
    player
        .gameplay_state_mut()
        .world_local
        .set_zone_area_like_cpp(12, 12);
    let mut sr = player.spell_runtime_like_cpp().clone();
    sr.replace_loaded_spell_rows_like_cpp(Default::default(), true);
    player.replace_spell_runtime_like_cpp(sr);

    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };

    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.to_string(),
        security,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(build_test_map_store());
    let spell_store = Arc::new(
        wow_world_test_support::spell_catalog::canonical_spell_store([
            (SPELL_GM_TEST_FIREBALL as u32, 0u8),
            (SPELL_GM_TEST_BUFF as u32, 0u8),
        ]),
    );
    session.set_spell_store(spell_store);
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(tx_realm.clone());
        if !explicit_rbac.is_empty() {
            let catalog = RbacCatalogLikeCpp::default_wotlk_like_cpp();
            core.account_state.rbac_permissions = Some(Arc::new(
                RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(
                    security,
                    explicit_rbac,
                    &catalog,
                ),
            ));
        }
    }
    session.set_state(SessionState::LoggedIn);
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
    cat.spell_catalogs.serverside_spell_store =
        Some(Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()));
    cat.spell_catalogs.set_spell_class_options_store(Arc::new(
        wow_data::SpellClassOptionsStore::from_entries([]),
    ));

    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                u32::from(security),
                1,
                8,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 10,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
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
    (session, rx_inst, rx_realm, guid)
}

#[tokio::test]
async fn gm_rbac_commands_framework_end_to_end_p2_212() {
    let _guard = GLOBAL_TELE_TEST_LOCK.lock().unwrap();
    let tele_outcome = GameTeleStoreLikeCpp::from_rows_like_cpp([GameTeleRowLikeCpp {
        id: 1,
        position_x: 120.0,
        position_y: 240.0,
        position_z: 15.0,
        orientation: 1.5,
        map_id: 0,
        name: "Goldshire".to_string(),
    }]);
    GameTeleStoreLikeCpp::install_global_live_store_like_cpp(Arc::new(tele_outcome.store));

    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let (mut admin, admin_inst_rx, admin_realm_rx, admin_guid) = spawn_test_session(
        &canonical,
        &registry,
        2121,
        21_201,
        "AdminGM",
        3,
        &[],
        Position::new(10.0, 20.0, 5.0, 0.0),
    );
    let (mut player, player_inst_rx, player_realm_rx, _player_guid) = spawn_test_session(
        &canonical,
        &registry,
        2122,
        21_202,
        "RegularJoe",
        0,
        &[],
        Position::new(50.0, 60.0, 5.0, 0.0),
    );
    // Security=0 player with explicit RBAC grant for `.gps`, and security=3 admin with explicit deny for `.tele`.
    let (mut granted_player, _granted_inst_rx, granted_realm_rx, _) = spawn_test_session(
        &canonical,
        &registry,
        2123,
        21_203,
        "GrantedScout",
        0,
        &[(RBAC_PERM_COMMAND_GPS, true)],
        Position::new(15.0, 25.0, 5.0, 0.0),
    );
    let (mut denied_admin, _denied_inst_rx, denied_realm_rx, _) = spawn_test_session(
        &canonical,
        &registry,
        2124,
        21_204,
        "DeniedAdmin",
        3,
        &[(RBAC_PERM_COMMAND_TELE, false)],
        Position::new(15.0, 25.0, 5.0, 0.0),
    );

    // 1. Non-GM stealth passthrough: `.tele Goldshire` is NOT executed and passes through as Say chat.
    drain_packets(&player_realm_rx);
    send_say(&mut player, &catalogs, ".tele Goldshire").await;
    let player_pkts = drain_packets(&player_realm_rx);
    assert!(
        player_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::Chat)),
        "non-GM unauthorized command should fall through as normal Say chat"
    );
    let player_pos = player
        .core()
        .with_owned_player_like_cpp(|p| p.unit().world().position())
        .unwrap();
    assert!((player_pos.x - 50.0).abs() < 0.01);

    // 2. Explicit RBAC grant lets security=0 player run `.gps`, while explicit RBAC deny blocks security=3 `.tele`.
    drain_packets(&granted_realm_rx);
    send_say(&mut granted_player, &catalogs, ".gps").await;
    let granted_pkts = drain_packets(&granted_realm_rx);
    assert!(
        granted_pkts.iter().any(|(op, raw)| {
            *op == Some(ServerOpcodes::Chat)
                && String::from_utf8_lossy(raw).contains("GPS (GrantedScout)")
        }),
        "explicit RBAC grant should execute .gps for security=0 player"
    );

    drain_packets(&denied_realm_rx);
    send_say(&mut denied_admin, &catalogs, ".tele Goldshire").await;
    let denied_pkts = drain_packets(&denied_realm_rx);
    assert!(
        denied_pkts.iter().any(|(op, raw)| {
            *op == Some(ServerOpcodes::Chat)
                && String::from_utf8_lossy(raw).contains("There is no such command")
        }),
        "explicit RBAC deny should reject .tele for security=3 admin with GM not-found feedback"
    );

    // 3. `.help`, `.commands`, `.server info`, `.gps`, `.gm on`, `.gm fly on`, `.gm visible off`.
    for cmd in [
        ".help tele",
        ".commands",
        ".server info",
        ".gps",
        ".gm on",
        ".gm fly on",
        ".gm visible off",
    ] {
        send_say(&mut admin, &catalogs, cmd).await;
    }
    let admin_pkts = drain_packets(&admin_inst_rx);
    assert!(
        admin_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::MoveSetCanFly)),
        ".gm fly on must emit SMSG_MOVE_SET_CAN_FLY"
    );
    let (gm_flag, gm_fly, gm_vis) = admin
        .core()
        .with_owned_player_like_cpp(|p| {
            (
                p.has_player_flag(0x0000_0008),
                p.gameplay_state().gm_cheats.gm_fly,
                p.gameplay_state().gm_cheats.gm_visible,
            )
        })
        .unwrap();
    assert!(gm_flag && gm_fly && !gm_vis);

    // 4. `.tele Goldshire` and `.go xyz 300 400 20` (same-map near teleports).
    drain_packets(&admin_realm_rx);
    send_say(&mut admin, &catalogs, ".tele Goldshire").await;
    let tele_pkts = drain_packets(&admin_realm_rx);
    assert!(
        tele_pkts.iter().any(|(op, raw)| {
            *op == Some(ServerOpcodes::Chat)
                && String::from_utf8_lossy(raw).contains("Teleporting to Goldshire")
        }),
        ".tele Goldshire should succeed using global GameTeleStoreLikeCpp"
    );

    send_say(&mut admin, &catalogs, ".go xyz 300 400 20").await;
    let go_pkts = drain_packets(&admin_realm_rx);
    assert!(
        go_pkts.iter().any(|(op, raw)| {
            *op == Some(ServerOpcodes::Chat)
                && String::from_utf8_lossy(raw).contains("Teleporting to Map 0 (300.00")
        }),
        ".go xyz should succeed on map 0"
    );

    // 5. `.levelup 5`, `.modify money 50000`, `.modify hp 2500`, `.modify mana 400`, `.modify speed 2.5`, `.modify scale 1.5`.
    drain_packets(&admin_realm_rx);
    for cmd in [
        ".levelup 5",
        ".modify money 50000",
        ".modify hp 2500",
        ".modify mana 400",
        ".modify speed 2.5",
        ".modify scale 1.5",
    ] {
        send_say(&mut admin, &catalogs, cmd).await;
    }
    let (lvl, money, hp, mana, scale) = admin
        .core()
        .with_owned_player_like_cpp(|p| {
            (
                p.unit().data().level,
                p.active_data().coinage,
                p.unit().data().health,
                p.unit().get_power(PowerType::Mana),
                p.unit().world().object().scale(),
            )
        })
        .unwrap();
    assert_eq!(lvl, 15);
    assert_eq!(money, 50_000);
    assert_eq!(hp, 2_500);
    assert_eq!(mana, 400);
    assert!((scale - 1.5).abs() < 0.01);

    // 6. `.learn`, `.unlearn`, `.aura`, `.unaura`, `.cooldown`, `.quest add|complete|remove`.
    send_say(
        &mut admin,
        &catalogs,
        ".learn |cff71d5ff|Hspell:133|h[Fireball]|h|r",
    )
    .await;
    assert!(
        admin
            .core()
            .with_owned_player_like_cpp(|p| p
                .spell_runtime_like_cpp()
                .known_spells_like_cpp()
                .contains(&SPELL_GM_TEST_FIREBALL))
            .unwrap()
    );
    send_say(&mut admin, &catalogs, ".unlearn 133").await;
    assert!(
        !admin
            .core()
            .with_owned_player_like_cpp(|p| p
                .spell_runtime_like_cpp()
                .known_spells_like_cpp()
                .contains(&SPELL_GM_TEST_FIREBALL))
            .unwrap()
    );

    send_say(&mut admin, &catalogs, ".aura 1459").await;
    assert!(
        admin
            .core()
            .with_owned_player_like_cpp(|p| p
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == SPELL_GM_TEST_BUFF))
            .unwrap()
    );
    send_say(&mut admin, &catalogs, ".unaura all").await;
    assert!(
        admin
            .core()
            .with_owned_player_like_cpp(|p| p
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .is_empty())
            .unwrap()
    );

    let _ = admin.core().with_owned_player_mut_like_cpp(|p| {
        p.gameplay_state_mut()
            .spell_cooldowns
            .push(PlayerSpellCooldownRecord {
                spell_id: 133,
                item_id: None,
                category_id: None,
                cooldown_expires_at: 9_999_999_999,
                category_cooldown_expires_at: None,
            });
    });
    drain_packets(&admin_inst_rx);
    send_say(&mut admin, &catalogs, ".cooldown").await;
    assert!(
        admin
            .core()
            .with_owned_player_like_cpp(|p| p.gameplay_state().spell_cooldowns.is_empty())
            .unwrap()
    );

    send_say(&mut admin, &catalogs, ".quest add 783").await;
    send_say(&mut admin, &catalogs, ".quest complete 783").await;
    assert_eq!(
        admin
            .core()
            .with_owned_player_like_cpp(|p| p
                .gameplay_state()
                .quests
                .status_like_cpp(783)
                .map(|s| s.status))
            .flatten(),
        Some(1)
    );
    send_say(&mut admin, &catalogs, ".quest remove 783").await;
    assert!(
        admin
            .core()
            .with_owned_player_like_cpp(|p| p
                .gameplay_state()
                .quests
                .status_like_cpp(783)
                .is_none())
            .unwrap()
    );

    // 7. `.cheat god on` protects against `.damage 500`, `.cheat status` reports ON,
    // `.die` kills self, and dead GM can still run `.revive` before IsAlive chat check!
    admin.set_quest_store(Arc::new(wow_data::quest::QuestStore::default()));
    send_say(&mut admin, &catalogs, ".cheat god on").await;
    send_say(&mut admin, &catalogs, ".damage 500").await;
    assert_eq!(
        admin
            .core()
            .with_owned_player_like_cpp(|p| p.unit().data().health)
            .unwrap(),
        2_500,
        "cheat god must prevent .damage from reducing health"
    );
    drain_packets(&admin_realm_rx);
    send_say(&mut admin, &catalogs, ".cheat status").await;
    let cheat_pkts = drain_packets(&admin_realm_rx);
    assert!(cheat_pkts.iter().any(|(op, raw)| {
        *op == Some(ServerOpcodes::Chat) && String::from_utf8_lossy(raw).contains("god=ON")
    }));

    drain_packets(&admin_realm_rx);
    send_say(&mut admin, &catalogs, ".die").await;
    let die_msgs: Vec<String> = drain_packets(&admin_realm_rx)
        .into_iter()
        .filter(|(op, _)| *op == Some(ServerOpcodes::Chat))
        .map(|(_, raw)| String::from_utf8_lossy(&raw).into_owned())
        .collect();
    assert_eq!(
        admin.hub_ref().resolved_player_is_alive_like_cpp(),
        Some(false),
        ".die should kill self; system replies: {die_msgs:?}"
    );
    send_say(&mut admin, &catalogs, ".revive").await;
    assert_eq!(
        admin.hub_ref().resolved_player_is_alive_like_cpp(),
        Some(true),
        "dead GM must be able to execute .revive before Say IsAlive gate"
    );

    // 8. `.npc info` on a selected creature.
    let npc_guid = ObjectGuid::create_creature_like_cpp(0, 1, 299, 99_212);
    {
        let mut mgr = canonical.lock().unwrap();
        let mut creature = Creature::new(false);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(npc_guid);
        creature.unit_mut().world_mut().object_mut().set_entry(299);
        creature.set_spawn_id(99_212);
        creature.unit_mut().set_level(5);
        creature.unit_mut().set_max_health(120);
        creature.unit_mut().set_health(120);
        creature.unit_mut().world_mut().set_map(0, 0).unwrap();
        creature
            .unit_mut()
            .world_mut()
            .relocate(Position::new(12.0, 22.0, 5.0, 0.0));
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();
    }
    let _ = admin.core().with_owned_player_mut_like_cpp(|p| {
        p.unit_mut().set_target(npc_guid);
    });
    drain_packets(&admin_realm_rx);
    send_say(&mut admin, &catalogs, ".npc info").await;
    let npc_pkts = drain_packets(&admin_realm_rx);
    assert!(npc_pkts.iter().any(|(op, raw)| {
        *op == Some(ServerOpcodes::Chat) && String::from_utf8_lossy(raw).contains("Entry=299")
    }));

    // 9. `.summon RegularJoe` delivers SMSG_SUMMON_REQUEST and records pending_summon on RegularJoe.
    drain_packets(&player_inst_rx);
    drain_packets(&player_realm_rx);
    send_say(&mut admin, &catalogs, ".summon RegularJoe").await;
    let mut summon_pkts = drain_packets(&player_inst_rx);
    summon_pkts.extend(drain_packets(&player_realm_rx));
    assert!(
        summon_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SummonRequest)),
        ".summon must deliver SMSG_SUMMON_REQUEST to target player"
    );
    let pending = player
        .core()
        .with_owned_player_like_cpp(|p| p.gameplay_state().pending_summon)
        .flatten();
    assert_eq!(pending.map(|s| s.summoner_guid), Some(admin_guid));
}
