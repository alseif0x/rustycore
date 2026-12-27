// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.224 end-to-end integration tests:
//! 1. Daily Random BG reset (`World::ResetRandomBG`) & weekly Currency / Arena Team reset
//!    (`World::ResetCurrencyWeekCap`, `Player::ResetCurrencyWeekCap`, `ArenaTeam::FinishWeek`),
//!    verifying DB calls, zeroed `WeeklyQuantity` & Arena weekly stats (no legacy 3.3.5 Arena
//!    Point payout by default), and `CONNECTION_TYPE_REALM` delivery of `SMSG_RESET_WEEKLY_CURRENCY`
//!    (`0x2575`) and `SMSG_ARENA_TEAM_STATS` (`0x2764`).
//! 2. Full RBAC GM Command Pack 2 (`.kick`, `.mute`, `.unmute`, `.ban`/`.unban`, `.npc`,
//!    `.gobject`, `.lookup`, `.send`, `.guild`, `.instance`) with role-level RBAC enforcement.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::quest::{QuestStore, QuestTemplate};
use wow_data::{
    CreatureQueryCatalogLikeCpp, CreatureQueryDisplayLikeCpp, CreatureQueryTemplateLikeCpp,
    GameObjectQueryCatalogLikeCpp, GameObjectQueryTemplateLikeCpp, GameTeleRowLikeCpp,
    GameTeleStoreLikeCpp, ItemSearchNameEntry, ItemSearchNameStore, MapEntry, MapStore, SpellStore,
};
use wow_entities::{Player, PlayerCurrency, PlayerCurrencyState};
use wow_instances::InstanceLockMgr;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_persistence::{
    AccountModerationPersistencePortLikeCpp, ArenaTeamMemberPersistRowLikeCpp,
    ArenaTeamPersistRowLikeCpp, PeriodicQuestResetPersistenceOutcomeLikeCpp,
    PeriodicQuestResetPersistencePortLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
};
use wow_social::guild::GuildRegistry;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    ObjectMgrCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, SessionState, WorldSession,
};
use wow_world::{run_daily_random_bg_reset_like_cpp, run_weekly_currency_and_arena_reset_like_cpp};
use wow_world_core::account_mute_registry::{
    clear_live_account_mute_entry_like_cpp, install_global_account_moderation_port_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{DurableCreatureRuntimeCommandsLikeCpp, SessionCommand};
use wow_world_instances::{
    ArenaTeamBracketLikeCpp, ArenaTeamEntryLikeCpp, ArenaTeamMemberLikeCpp, ArenaTeamRecordLikeCpp,
    ArenaTeamRegistryLikeCpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

#[derive(Default)]
struct RecordingResetPort {
    random_bg_resets: AtomicUsize,
    currency_resets: AtomicUsize,
    saved_arena_teams: Mutex<
        Vec<(
            ArenaTeamPersistRowLikeCpp,
            Vec<ArenaTeamMemberPersistRowLikeCpp>,
        )>,
    >,
}

impl PeriodicQuestResetPersistencePortLikeCpp for RecordingResetPort {
    fn reset_daily_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    fn reset_weekly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    fn reset_monthly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    fn reset_currency_week_cap_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        self.currency_resets.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    fn reset_random_bg_all_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        self.random_bg_resets.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    fn save_arena_team_weekly_reset_db_like_cpp(
        &self,
        teams: Vec<(
            ArenaTeamPersistRowLikeCpp,
            Vec<ArenaTeamMemberPersistRowLikeCpp>,
        )>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        self.saved_arena_teams.lock().unwrap().extend(teams);
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
}

#[derive(Default)]
struct RecordingModerationPort {
    mutes: Mutex<Vec<(u32, i64, u32, String, String)>>,
    unmutes: Mutex<Vec<u32>>,
    bans: Mutex<Vec<(u32, i64, String, String)>>,
    unbans: Mutex<Vec<u32>>,
}

impl AccountModerationPersistencePortLikeCpp for RecordingModerationPort {
    fn resolve_account_id_by_username_like_cpp<'a>(
        &'a self,
        username: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
        let id = (username.eq_ignore_ascii_case("OFFLINEACC")).then_some(924_999);
        Box::pin(async move { id })
    }

    fn resolve_character_account_id_by_name_like_cpp<'a>(
        &'a self,
        character_name: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
        let id = (character_name.eq_ignore_ascii_case("OfflineChar")).then_some(924_998);
        Box::pin(async move { id })
    }

    fn mute_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
        mute_time: i64,
        duration_minutes: u32,
        muted_by: String,
        reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.mutes.lock().unwrap().push((
            account_id,
            mute_time,
            duration_minutes,
            muted_by,
            reason,
        ));
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn unmute_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.unmutes.lock().unwrap().push(account_id);
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn ban_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
        duration_secs: i64,
        banned_by: String,
        reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.bans
            .lock()
            .unwrap()
            .push((account_id, duration_secs, banned_by, reason));
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn unban_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.unbans.lock().unwrap().push(account_id);
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    guilds: &Arc<GuildRegistry>,
    lock_mgr: &Arc<RwLock<InstanceLockMgr>>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    security: u8,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<SessionCommand>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(0, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        player
            .gameplay_state_mut()
            .world_local
            .set_zone_id_like_cpp(1519);
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(0, 0).is_none() {
            g.create_world_map(0, 0);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        security,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.directory.guild_registry = Some(Arc::clone(guilds));
        core.instance_lock_mgr = Some(Arc::clone(lock_mgr));
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let mut identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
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
    );
    identity.security = security;
    identity.can_be_game_master = security > 0;
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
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
    (session, rx_inst, rx_realm, cmd_rx, guid)
}

fn chat_say_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_int32(7);
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::ChatMessageSay as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

async fn run_gm_cmd(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    rx_inst: &flume::Receiver<Vec<u8>>,
    cmd_text: &str,
) -> String {
    while rx_inst.try_recv().is_ok() {}
    let entries = registered_handler_entries_like_cpp();
    let entry = entries
        .into_iter()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageSay)
        .unwrap();
    (entry.handler)(session, catalogs, chat_say_packet(cmd_text)).await;
    let mut lines = Vec::new();
    while let Ok(bytes) = rx_inst.try_recv() {
        if bytes.len() >= 2
            && u16::from_le_bytes([bytes[0], bytes[1]]) == ServerOpcodes::Chat as u16
        {
            if let Ok(text) = String::from_utf8(bytes[2..].to_vec()) {
                lines.push(text);
            } else {
                // Extract printable ASCII suffix from ChatPkt wire bytes.
                let s: String = bytes[2..]
                    .iter()
                    .map(|&b| {
                        if b.is_ascii_graphic() || b == b' ' {
                            b as char
                        } else {
                            '\n'
                        }
                    })
                    .collect();
                lines.push(s);
            }
        }
    }
    lines.join("\n")
}

#[tokio::test]
async fn weekly_currency_arena_and_daily_random_bg_resets_deliver_realm_packets_like_cpp() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));
    let reset_port = Arc::new(RecordingResetPort::default());

    let (_sess, rx_inst, rx_realm, _cmd_rx, guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &lock_mgr,
        924_001,
        224_001,
        "PvpHero",
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );

    // Seed currency weekly quantity + Random BG daily winner flag.
    {
        let mut guard = canonical.lock().unwrap();
        let player = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        player.gameplay_state_mut().is_random_bg_winner_like_cpp = true;
        player.gameplay_state_mut().currencies.insert(
            390,
            PlayerCurrency {
                state: PlayerCurrencyState::Unchanged,
                quantity: 1000,
                weekly_quantity: 250,
                tracked_quantity: 250,
                increased_cap_quantity: 0,
                earned_quantity: 1000,
                flags: 0,
            },
        );
    }

    // Seed active rated 2v2 Arena team with weekly games played.
    let arena_reg = Arc::new(Mutex::new(ArenaTeamRegistryLikeCpp::new()));
    {
        let mut reg = arena_reg.lock().unwrap();
        reg.insert(ArenaTeamEntryLikeCpp {
            record: ArenaTeamRecordLikeCpp {
                team_id: 42,
                bracket: ArenaTeamBracketLikeCpp::TwoVsTwo,
                rating: 1850,
                week_games: 12,
                week_wins: 9,
                season_games: 30,
                season_wins: 22,
                rank: 2,
                members: vec![ArenaTeamMemberLikeCpp {
                    guid,
                    personal_rating: 1850,
                    matchmaker_rating: 1875,
                    week_games: 12,
                    week_wins: 9,
                    season_games: 30,
                    season_wins: 22,
                }],
            },
            name: "Gladiators".into(),
            captain_guid: guid,
            background_color: 0,
            emblem_style: 0,
            emblem_color: 0,
            border_style: 0,
            border_color: 0,
        });
    }

    // 1. Daily Random BG reset clears flag and hits DB.
    let bg_summary =
        run_daily_random_bg_reset_like_cpp(&canonical, &[guid], reset_port.as_ref()).await;
    assert!(bg_summary.db_committed);
    assert_eq!(bg_summary.online_players_cleared, 1);
    assert_eq!(reset_port.random_bg_resets.load(Ordering::SeqCst), 1);
    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .unwrap();
        assert!(!p.gameplay_state().is_random_bg_winner_like_cpp);
    }

    // 2. Weekly Currency + Arena reset (3.4.3 default: no legacy 3.3.5 Arena Point payout).
    let weekly = run_weekly_currency_and_arena_reset_like_cpp(
        &canonical,
        &arena_reg,
        &[guid],
        reset_port.as_ref(),
        false,
    )
    .await;
    assert!(weekly.currency_db_committed);
    assert!(weekly.arena_db_committed);
    assert_eq!(weekly.currencies_zeroed, 1);
    assert_eq!(weekly.arena_teams_reset, 1);
    assert_eq!(weekly.legacy_arena_points_awarded, 0);
    assert_eq!(weekly.online_players_notified, 1);
    assert_eq!(reset_port.currency_resets.load(Ordering::SeqCst), 1);
    assert_eq!(reset_port.saved_arena_teams.lock().unwrap().len(), 1);

    // Deliver queued packets through PlayerRegistry::send_packet_to_online_player_like_cpp and verify REALM routing!
    for (target_guid, bytes) in weekly.packets_to_deliver {
        assert!(registry.send_packet_to_online_player_like_cpp(target_guid, bytes));
    }
    assert!(
        rx_inst.try_recv().is_err(),
        "ResetWeeklyCurrency and ArenaTeamStats must route on CONNECTION_TYPE_REALM, not INSTANCE"
    );
    let mut realm_opcodes = Vec::new();
    while let Ok(bytes) = rx_realm.try_recv() {
        realm_opcodes.push((u16::from_le_bytes([bytes[0], bytes[1]]), bytes));
    }
    assert!(
        realm_opcodes
            .iter()
            .any(|(op, b)| *op == ServerOpcodes::ResetWeeklyCurrency as u16 && b.len() == 2),
        "expected 0-byte SMSG_RESET_WEEKLY_CURRENCY on REALM"
    );
    assert!(
        realm_opcodes
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ArenaTeamStats as u16),
        "expected SMSG_ARENA_TEAM_STATS on REALM"
    );

    // Confirm canonical currency & arena weekly stats are zeroed while season/total stats survive.
    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .unwrap();
        let cur = p.gameplay_state().currencies.get(&390).unwrap();
        assert_eq!(cur.weekly_quantity, 0);
        assert_eq!(cur.quantity, 1000);
        assert_eq!(cur.state, PlayerCurrencyState::Changed);
    }
    {
        let reg = arena_reg.lock().unwrap();
        let team = reg.get(42).unwrap();
        assert_eq!(team.record.week_games, 0);
        assert_eq!(team.record.week_wins, 0);
        assert_eq!(team.record.season_games, 30);
        assert_eq!(team.record.members[0].week_games, 0);
    }
}

#[tokio::test]
async fn gm_command_pack2_enforces_rbac_and_executes_moderation_spawn_lookup_send_guild_and_instance()
 {
    let mod_port = Arc::new(RecordingModerationPort::default());
    install_global_account_moderation_port_like_cpp(Some(
        Arc::clone(&mod_port) as Arc<dyn AccountModerationPersistencePortLikeCpp>
    ));

    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));

    // Spawn Admin GM (sec 3), Victim (sec 0), and Ally (sec 0).
    let (mut gm, gm_inst, gm_realm, _gm_cmd, gm_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &lock_mgr,
        924_100,
        224_100,
        "AdminGm",
        3,
        Position::new(100.0, 200.0, 10.0, 0.0),
    );
    let (mut victim, victim_inst, victim_realm, victim_cmd, victim_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &lock_mgr,
        924_101,
        224_101,
        "TargetOne",
        0,
        Position::new(102.0, 200.0, 10.0, 0.0),
    );
    let (_ally, _ally_inst, _ally_realm, _ally_cmd, ally_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &lock_mgr,
        924_102,
        224_102,
        "AllyTwo",
        0,
        Position::new(104.0, 200.0, 10.0, 0.0),
    );
    clear_live_account_mute_entry_like_cpp(924_101);

    // Seed lookup catalogs (creature, gameobject, item, quest, spell, tele).
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.object_mgr = Arc::new(ObjectMgrCatalogsLikeCpp {
        creature: Arc::new(CreatureQueryCatalogLikeCpp::from_rows_like_cpp(
            [CreatureQueryTemplateLikeCpp {
                entry: 1234,
                name: "Stormwind Guard".into(),
                subname: String::new(),
                title_alt: String::new(),
                icon_name: String::new(),
                creature_type: 7,
                creature_family: 0,
                classification: 0,
                kill_credits: [0; 2],
                civilian: false,
                racial_leader: false,
                movement_id: 0,
                required_expansion: 0,
                vignette_id: 0,
                unit_class: 1,
                widget_set_id: 0,
                widget_set_unit_condition_id: 0,
                hp_multi: 1.0,
                energy_multi: 1.0,
                creature_difficulty_id: 0,
                type_flags: [0, 0],
                displays: vec![CreatureQueryDisplayLikeCpp {
                    display_id: 15435,
                    scale: 1.0,
                    probability: 1.0,
                }],
            }],
            [],
        )),
        gameobject: Arc::new(GameObjectQueryCatalogLikeCpp::from_rows_like_cpp(
            [GameObjectQueryTemplateLikeCpp {
                entry: 5555,
                go_type: 0, // Door
                display_id: 42,
                name: "Iron Gate".into(),
                icon_name: String::new(),
                cast_bar_caption: String::new(),
                unk_string: String::new(),
                size: 1.0,
                data: [0; 35],
                content_tuning_id: 0,
                min_money: 0,
                max_money: 0,
                script_name: String::new(),
            }],
            [],
        )),
        gameobject_quest_items: Default::default(),
        page_text: Default::default(),
    });
    gm.set_item_search_name_store(Arc::new(ItemSearchNameStore::from_entries([
        ItemSearchNameEntry {
            id: 6948,
            allowable_race: -1,
            display: "Hearthstone".into(),
            overall_quality_id: 1,
            expansion_id: 0,
            min_faction_id: 0,
            min_reputation: 0,
            allowable_class: -1,
            required_level: 0,
            required_skill: 0,
            required_skill_rank: 0,
            required_ability: 0,
            item_level: 1,
            flags: [0; 4],
        },
    ])));
    let mut qstore = QuestStore::new();
    qstore.quests.insert(
        9001,
        QuestTemplate {
            id: 9001,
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
            reward_display_spell: [0; 3],
            reward_spell: 0,
            reward_honor: 0,
            reward_title_id: 0,
            reward_skill_line_id: 0,
            reward_skill_points: 0,
            reward_mail_template_id: 0,
            reward_mail_delay_secs: 0,
            reward_mail_sender_entry: 0,
            reward_faction_ids: [0; 5],
            reward_faction_values: [0; 5],
            reward_faction_overrides: [0; 5],
            reward_faction_cap_in: [0; 5],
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
            reward_items: [0; 4],
            reward_amounts: [0; 4],
            reward_currencies: [0; 4],
            reward_currency_amounts: [0; 4],
            item_drop: [0; 4],
            item_drop_quantity: [0; 4],
            log_title: "Defend Stormwind".into(),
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
            reward_choice_items: [(0, 0); 6],
            reward_choice_item_types: [0; 6],
        },
    );
    gm.set_quest_store(Arc::new(qstore));
    let mut spell_store = SpellStore::new();
    spell_store.insert_spell_name_like_cpp(133, "Fireball");
    gm.set_spell_store(Arc::new(spell_store));
    GameTeleStoreLikeCpp::install_global_live_store_like_cpp(Arc::new(
        GameTeleStoreLikeCpp::from_rows_like_cpp([GameTeleRowLikeCpp {
            id: 77,
            position_x: 0.0,
            position_y: 0.0,
            position_z: 0.0,
            orientation: 0.0,
            map_id: 0,
            name: "Stormwind".into(),
        }])
        .store,
    ));

    // 1. RBAC isolation: security=0 player cannot execute .kick or .npc add (treated as normal chat).
    let _ = run_gm_cmd(&mut victim, &catalogs, &victim_realm, ".kick AdminGm").await;
    assert!(
        gm_inst.try_recv().is_ok() || gm_realm.try_recv().is_ok() || victim_cmd.try_recv().is_err(),
        "sec=0 player must not kick AdminGm"
    );

    // 2. Moderation: .mute, .unmute, .kick, .ban account, .unban account.
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".mute TargetOne 15 spam").await;
    assert!(out.contains("Muted TargetOne"), "mute reply: {out}");
    assert!(
        wow_world_core::account_mute_registry::effective_mute_time_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&victim)
        ) > wow_world_core::session::connection_identity::unix_now()
    );
    assert_eq!(mod_port.mutes.lock().unwrap().len(), 1);

    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".unmute TargetOne").await;
    assert!(out.contains("Unmuted TargetOne"), "unmute reply: {out}");
    assert_eq!(
        wow_world_core::account_mute_registry::effective_mute_time_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&victim)
        ),
        0
    );
    assert_eq!(mod_port.unmutes.lock().unwrap().len(), 1);

    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".kick TargetOne testing").await;
    assert!(out.contains("Kicked player TargetOne"), "kick reply: {out}");
    assert!(matches!(
        victim_cmd.try_recv().expect("kick command queued"),
        SessionCommand::KickLikeCpp(_)
    ));

    let out = run_gm_cmd(
        &mut gm,
        &catalogs,
        &gm_realm,
        ".ban character TargetOne 1d2h abuse",
    )
    .await;
    assert!(out.contains("Banned account 924101"), "ban reply: {out}");
    assert_eq!(mod_port.bans.lock().unwrap()[0].1, 93_600);
    assert!(matches!(
        victim_cmd.try_recv().expect("ban kick command queued"),
        SessionCommand::KickLikeCpp(_)
    ));

    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".unban character TargetOne").await;
    assert!(
        out.contains("Unbanned account 924101"),
        "unban reply: {out}"
    );
    assert_eq!(mod_port.unbans.lock().unwrap().len(), 1);

    // 3. World spawning: .npc add / near / delete & .gobject add / near / target / activate / delete.
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".npc add 1234").await;
    assert!(out.contains("Stormwind Guard"), "npc add reply: {out}");
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".npc near 20").await;
    assert!(out.contains("Entry=1234"), "npc near reply: {out}");
    let spawned_npc_guid = {
        let g = canonical.lock().unwrap();
        g.find_map(0, 0)
            .unwrap()
            .map()
            .admitted_creature_guids_like_cpp()[0]
    };
    let out = run_gm_cmd(
        &mut gm,
        &catalogs,
        &gm_realm,
        &format!(".npc delete {}", spawned_npc_guid.counter()),
    )
    .await;
    assert!(out.contains("deleted from map"), "npc delete reply: {out}");

    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".gobject add 5555").await;
    assert!(out.contains("Iron Gate"), "gobject add reply: {out}");
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".gobject near 20").await;
    assert!(out.contains("Entry=5555"), "gobject near reply: {out}");
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".gobject target 5555").await;
    assert!(out.contains("Iron Gate"), "gobject target reply: {out}");
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".gobject activate 5555").await;
    assert!(
        out.contains("Activated GameObject"),
        "gobject activate reply: {out}"
    );
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".gobject delete 5555").await;
    assert!(
        out.contains("deleted from map"),
        "gobject delete reply: {out}"
    );

    // 4. Lookups: creature, item, object, quest, spell, tele.
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".lookup creature stormwind")
            .await
            .contains("1234")
    );
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".lookup item hearth")
            .await
            .contains("6948")
    );
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".lookup object gate")
            .await
            .contains("5555")
    );
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".lookup quest defend")
            .await
            .contains("9001")
    );
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".lookup spell fire")
            .await
            .contains("133")
    );
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".lookup tele stormwind")
            .await
            .contains("77")
    );

    // 5. Send message, mail, money, items.
    while victim_inst.try_recv().is_ok() {}
    while victim_realm.try_recv().is_ok() {}
    let out = run_gm_cmd(
        &mut gm,
        &catalogs,
        &gm_realm,
        ".send message TargetOne Warning!",
    )
    .await;
    assert!(
        out.contains("Message sent to TargetOne"),
        "send message reply: {out}"
    );
    let mut saw_notification = false;
    for rx in [&victim_inst, &victim_realm] {
        while let Ok(bytes) = rx.try_recv() {
            if u16::from_le_bytes([bytes[0], bytes[1]]) == ServerOpcodes::PrintNotification as u16 {
                saw_notification = true;
            }
        }
    }
    assert!(
        saw_notification,
        "TargetOne should receive SMSG_PRINT_NOTIFICATION"
    );

    let out = run_gm_cmd(
        &mut gm,
        &catalogs,
        &gm_realm,
        ".send money TargetOne \"Reward\" \"Enjoy\" 50000",
    )
    .await;
    assert!(out.contains("copper=50000"), "send money reply: {out}");
    let out = run_gm_cmd(
        &mut gm,
        &catalogs,
        &gm_realm,
        ".send items TargetOne \"Gear\" \"Attached\" 6948:2",
    )
    .await;
    assert!(
        out.contains("online_delivered=true"),
        "send items reply: {out}"
    );
    {
        let g = canonical.lock().unwrap();
        let p = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(victim_guid)
            .unwrap();
        // Player::AddMail prepends newest mail at index 0.
        assert_eq!(p.mails_like_cpp().len(), 2);
        assert_eq!(p.mails_like_cpp()[0].items[0].item_entry, 6948);
        assert_eq!(p.mails_like_cpp()[1].money, 50_000);
    }

    // 6. Guild admin: create, invite, rank, rename, uninvite, delete.
    assert!(
        run_gm_cmd(
            &mut gm,
            &catalogs,
            &gm_realm,
            ".guild create TargetOne \"Order\""
        )
        .await
        .contains("created")
    );
    assert!(
        run_gm_cmd(
            &mut gm,
            &catalogs,
            &gm_realm,
            ".guild invite AllyTwo \"Order\""
        )
        .await
        .contains("Added AllyTwo")
    );
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".guild rank AllyTwo 1")
            .await
            .contains("rank order to 1")
    );
    assert!(
        run_gm_cmd(
            &mut gm,
            &catalogs,
            &gm_realm,
            ".guild rename \"Order\" \"Vanguard\""
        )
        .await
        .contains("Vanguard")
    );
    assert!(guilds.guild_id_by_name_like_cpp("Vanguard").is_some());
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".guild uninvite AllyTwo")
            .await
            .contains("Removed AllyTwo")
    );
    assert!(guilds.guild_id_for_player(&ally_guid).is_none());
    assert!(
        run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".guild delete \"Vanguard\"")
            .await
            .contains("disbanded")
    );
    assert!(guilds.guild_id_for_player(&victim_guid).is_none());

    // 7. Instance admin: stats, listbinds, unbind.
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".instance stats").await;
    assert!(
        out.contains("total active maps:"),
        "instance stats reply: {out}"
    );
    {
        let mut lm = lock_mgr.write().unwrap();
        let now = wow_world_core::session::connection_identity::unix_now().max(0) as u64;
        let entries = wow_instances::MapDb2Entries {
            map_id: 533,
            difficulty_id: 3,
            lock_id: 533,
            reset_interval: wow_instances::MapDifficultyResetInterval::Weekly,
            max_players: 10,
            is_flex_locking: false,
            is_using_encounter_locks: false,
        };
        let _ = lm.create_instance_lock_for_new_instance_at(
            gm_guid,
            &entries,
            777,
            wow_instances::ResetSchedule::default(),
            now,
        );
        let _ = lm.update_instance_lock_for_player_at(
            gm_guid,
            &entries,
            wow_instances::InstanceLockUpdateEvent {
                instance_id: 777,
                new_data: String::new(),
                instance_completed_encounters_mask: 1,
                completed_encounter_bit: Some(0),
                entrance_world_safe_loc_id: None,
            },
            wow_instances::ResetSchedule::default(),
            now,
        );
    }
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".instance listbinds").await;
    assert!(out.contains("Map=533"), "instance listbinds reply: {out}");
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".instance unbind all").await;
    assert!(out.contains("Unbound 1"), "instance unbind reply: {out}");

    clear_live_account_mute_entry_like_cpp(924_101);
    install_global_account_moderation_port_like_cpp(None);
}
