// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.163 end-to-end integration tests:
//! 1. BarberShop (`CMSG_ALTER_APPEARANCE` & `CMSG_CONFIRM_BARBERS_CHOICE`):
//!    real `Player::GetBarberShopCost` via `gt/BarberShopCostBase.txt` +
//!    `ChrCustomizationOption.db2` `BarberShopCostModifier`, `SPELL_AURA_REMOVE_BARBER_SHOP_COST`
//!    (`223`) free override, copper check (`BARBER_SHOP_RESULT_NO_MONEY_LIKE_CPP`) & deduction,
//!    live canonical `Player` gender/customizations/stand-state mutation, and
//!    `MoneySpentAtBarberShop` (`65`) / `GotHaircut` (`48`) criteria updates.
//! 2. Gossip Battlemaster (`GossipOptionNpc::Battlemaster = 9`):
//!    replaces the former stub with real `BattlemasterListStore` lookup, level-bracket gate,
//!    and `SMSG_BATTLEFIELD_LIST` on `CONNECTION_TYPE_REALM`.
//! 3. `CMSG_CHAR_RACE_OR_FACTION_CHANGE`:
//!    enforces `(race, class)` combo validation, same-faction/cross-faction gates
//!    (`CHAR_CREATE_CHARACTER_SWAP_FACTION = 42` / `CHAR_CREATE_CHARACTER_RACE_ONLY = 43`),
//!    Arena team captain block (`CHAR_CREATE_CHARACTER_ARENA_LEADER = 39`),
//!    `AT_LOGIN_RESURRECT` flag preservation, and `commit_race_or_faction_change_like_cpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::character::{
    AT_LOGIN_CHANGE_FACTION_LIKE_CPP, AT_LOGIN_CHANGE_RACE_LIKE_CPP, AT_LOGIN_RESURRECT_LIKE_CPP,
    RESPONSE_SUCCESS_LIKE_CPP,
};
use wow_constants::unit::NPCFlags1;
use wow_constants::{ClientOpcodes, DeathState, Gender, ServerOpcodes, UnitStandStateType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::character_progression::ChrRacesStore;
use wow_data::{
    BATTLEGROUND_WS_LIKE_CPP, BattlemasterListEntry, BattlemasterListStore,
    MAP_BATTLEGROUND_LIKE_CPP,
};
use wow_entities::{
    BarberChairUseSource, Creature, CreatureAddonAuraEffectLikeCpp, MapObjectRecord, Player,
    PlayerCustomizationChoice, PlayerGossipOptionLikeCpp,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::character::{
    BARBER_SHOP_RESULT_NO_MONEY_LIKE_CPP, BARBER_SHOP_RESULT_NOT_ON_CHAIR_LIKE_CPP,
    BARBER_SHOP_RESULT_SUCCESS_LIKE_CPP,
};
use wow_persistence::{
    CharacterAdministrationLoadOutcomeLikeCpp as AdminLoad,
    CharacterAdministrationMutationOutcomeLikeCpp as AdminMut,
    CharacterAdministrationPersistencePortLikeCpp, CharacterCreatePersistenceRequestLikeCpp,
    CharacterCustomizationPersistenceLikeCpp, CharacterCustomizeCandidateLikeCpp,
    CharacterRaceOrFactionChangeCommitLikeCpp, CharacterRenameCandidateLikeCpp,
    PersistenceFutureLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionAdmissionPersistenceLikeCpp, SessionHandlerCatalogsLikeCpp,
    SessionPersistencePortsLikeCpp, WorldSession,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{
    CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
    CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp, SessionHubHostLikeCpp, SessionState,
};
use wow_world_instances::{
    ArenaTeamBracketLikeCpp, ArenaTeamEntryLikeCpp, ArenaTeamRecordLikeCpp,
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
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn attach_live_player(
    guid: ObjectGuid,
    level: u8,
    race: u8,
    class_id: u8,
    money: u64,
    canonical: Arc<Mutex<MapManager>>,
    registry: Arc<PlayerRegistry>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (_ptx, prx) = flume::bounded(16);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let pos = Position::new(100.0, 200.0, 10.0, 0.0);

    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Player::new(Some(guid.counter() as u64), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_race_class_gender(race, class_id, Gender::Male);
        player.unit_mut().set_faction(1);
        player.unit_mut().set_level(level);
        player.set_money(money);
        player.unit_mut().set_max_health(2_000);
        player.unit_mut().set_health(2_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        &format!("P2163_{}", guid.counter()),
        guid.counter() as u32,
        0,
        0,
        race,
        class_id,
        0,
        2,
        "enUS",
        Some(handle),
    );
    let _ = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level,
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
        "P2163_TEST".into(),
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
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().world_mut().object_mut().add_to_world());
    session.set_state(SessionState::LoggedIn);
    (session, srx, rrx)
}

fn build_alter_appearance_pkt(
    new_sex: u8,
    customized_race: i32,
    customized_chr_model_id: i32,
    choices: &[(i32, i32)],
) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_uint32(choices.len() as u32);
    w.write_uint8(new_sex);
    w.write_int32(customized_race);
    w.write_int32(customized_chr_model_id);
    for &(opt, choice) in choices {
        w.write_int32(opt);
        w.write_int32(choice);
    }
    WorldPacket::from_bytes(w.data())
}

fn build_confirm_barbers_choice_pkt(choices: &[(i32, i32)]) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_uint32(choices.len() as u32);
    for &(opt, choice) in choices {
        w.write_uint32(opt as u32);
        w.write_uint32(choice as u32);
    }
    WorldPacket::from_bytes(w.data())
}

fn decode_barber_result(raw: &[u8]) -> i32 {
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    pkt.read_int32().unwrap()
}

#[tokio::test]
async fn barber_shop_cost_copper_mutation_aura_override_and_criteria_match_cpp() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(1, 63_001);

    // Seed level-80 player with initial customization (10 -> 100) and 2500 copper.
    let (mut session, srx, rrx) = attach_live_player(
        guid,
        80,
        1,
        1,
        2_500,
        Arc::clone(&canonical),
        Arc::clone(&registry),
    );
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.hydrate_customizations_like_cpp(vec![PlayerCustomizationChoice {
            option_id: 10,
            choice_id: 100,
        }]);
    });

    // Seed ChrRacesStore with BarberShopCostBase[80] = 1000.0 copper,
    // option 10 modifier = 2.0 (2000 copper if changed), option 20 modifier = 1.5 (1500 copper).
    let mut races = ChrRacesStore::from_entries([]);
    races.insert_barber_shop_cost_base_like_cpp(80, 1_000.0);
    races.insert_customization_option_cost_modifier_like_cpp(10, 2.0);
    races.insert_customization_option_cost_modifier_like_cpp(20, 1.5);
    session.set_chr_races_store(Arc::new(races));

    // Seed CriteriaTreeCatalogLikeCpp with GotHaircut (48) and MoneySpentAtBarberShop (65).
    let mut crit_cat = CriteriaTreeCatalogLikeCpp::default();
    crit_cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 54_510,
        criteria_type: CriteriaTypeLikeCpp::GotHaircut,
        asset: 0,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    crit_cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 54_501,
        parent_id: 0,
        criteria_id: Some(54_510),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(545),
    });
    crit_cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 54_511,
        criteria_type: CriteriaTypeLikeCpp::MoneySpentAtBarberShop,
        asset: 0,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    crit_cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 54_502,
        parent_id: 0,
        criteria_id: Some(54_511),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1_000,
        flags: 0,
        achievement_id: Some(546),
    });
    crit_cat.recompute_criteria_flags_cu_like_cpp();
    SessionHubHostLikeCpp::core_mut(&mut session)
        .directory
        .criteria_tree_catalog = Some(Arc::new(crit_cat));

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let chair_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 191_028, 1);

    // 1. Not sitting on barber chair -> BARBER_SHOP_RESULT_NOT_ON_CHAIR_LIKE_CPP (2).
    let _ = drain_opcodes(&rrx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::AlterAppearance,
        build_alter_appearance_pkt(1, 1, 1, &[(10, 101)]),
    )
    .await;
    let pkts = drain_opcodes(&rrx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BarberShopResult as u16)
        .expect("BarberShopResult packet");
    assert_eq!(
        decode_barber_result(&res.1),
        BARBER_SHOP_RESULT_NOT_ON_CHAIR_LIKE_CPP
    );

    // Sit player on barber chair via represented barber-chair use.
    assert!(
        wow_world_entities::use_represented_gameobject_barber_chair_like_cpp(
            &mut session,
            chair_guid,
            guid,
            Position::new(100.0, 200.0, 10.0, 0.0),
            BarberChairUseSource {
                chair_height: 1,
                sit_anim_kit: 0,
                customization_scope: 0,
            },
        )
    );
    let _ = drain_opcodes(&srx);
    let _ = drain_opcodes(&rrx);

    // 2. Both option 10 (2000) and option 20 (1500) changed -> cost = 3500 > 2500 -> NO_MONEY!
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::AlterAppearance,
        build_alter_appearance_pkt(1, 1, 1, &[(10, 101), (20, 200)]),
    )
    .await;
    let pkts = drain_opcodes(&rrx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BarberShopResult as u16)
        .expect("BarberShopResult NoMoney");
    assert_eq!(
        decode_barber_result(&res.1),
        BARBER_SHOP_RESULT_NO_MONEY_LIKE_CPP
    );
    let money_after_fail = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| p.money())
        .unwrap();
    assert_eq!(money_after_fail, 2_500);

    // 3. Keep option 10 unchanged (10 -> 100, cost 0) and change option 20 (1500 <= 2500) -> SUCCESS!
    //    Deducts 1500 copper (remaining 1000), updates gender Male->Female, stores customizations,
    //    stands player up (`UnitStandStateType::Stand`), and earns both achievements!
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::AlterAppearance,
        build_alter_appearance_pkt(1, 1, 1, &[(10, 100), (20, 200)]),
    )
    .await;
    let pkts = drain_opcodes(&rrx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BarberShopResult as u16)
        .expect("BarberShopResult Success");
    assert_eq!(
        decode_barber_result(&res.1),
        BARBER_SHOP_RESULT_SUCCESS_LIKE_CPP
    );

    let (money, native_sex, stand, custs, earned_achs) = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            let earned: Vec<u32> = p
                .gameplay_state()
                .achievements
                .iter()
                .map(|a| a.achievement_id)
                .collect();
            (
                p.money(),
                p.data().native_sex,
                p.unit().stand_state_like_cpp(),
                p.gameplay_state().customizations.clone(),
                earned,
            )
        })
        .unwrap();
    assert_eq!(money, 1_000);
    assert_eq!(native_sex, Gender::Female as u8);
    assert_eq!(stand, UnitStandStateType::Stand);
    assert_eq!(
        custs,
        vec![
            PlayerCustomizationChoice {
                option_id: 10,
                choice_id: 100,
            },
            PlayerCustomizationChoice {
                option_id: 20,
                choice_id: 200,
            },
        ]
    );
    assert!(
        earned_achs.contains(&545),
        "GotHaircut achievement must trigger"
    );
    assert!(
        earned_achs.contains(&546),
        "MoneySpentAtBarberShop achievement must trigger"
    );

    // 4. ConfirmBarbersChoice: changing option 10 costs 2000 > remaining 1000 -> emits NO_MONEY!
    let _ = drain_opcodes(&rrx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::ConfirmBarbersChoice,
        build_confirm_barbers_choice_pkt(&[(10, 102)]),
    )
    .await;
    let pkts = drain_opcodes(&rrx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BarberShopResult as u16)
        .expect("ConfirmBarbersChoice NoMoney");
    assert_eq!(
        decode_barber_result(&res.1),
        BARBER_SHOP_RESULT_NO_MONEY_LIKE_CPP
    );

    // 5. Apply `SPELL_AURA_REMOVE_BARBER_SHOP_COST` (223) -> cost becomes 0 even with 0 copper,
    //    and ConfirmBarbersChoice succeeds silently (no BarberShopResult packet)!
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.set_money(0);
        let _ = p
            .unit_mut()
            .subsystems_mut()
            .auras
            .add_self_cast_addon_aura_application_with_effects_slot_like_cpp(
                77_777,
                guid,
                1,
                0x100,
                &[CreatureAddonAuraEffectLikeCpp {
                    aura_type: 223,
                    amount: 0,
                    misc_value: 0,
                    effect_index: 0,
                }],
            );
    });
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::ConfirmBarbersChoice,
        build_confirm_barbers_choice_pkt(&[(10, 102)]),
    )
    .await;
    let pkts = drain_opcodes(&srx);
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BarberShopResult as u16),
        "ConfirmBarbersChoice must not send a success BarberShopResult"
    );
    let updated_custs = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| p.gameplay_state().customizations.clone())
        .unwrap();
    assert_eq!(
        updated_custs,
        vec![PlayerCustomizationChoice {
            option_id: 10,
            choice_id: 102,
        }]
    );
}

#[tokio::test]
async fn gossip_select_option_battlemaster_dispatches_real_battlefield_list() {
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);

    let bm_entry = 19_855u32;
    let bm_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, bm_entry, 55);
    let unmapped_entry = 99_999u32;
    let unmapped_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, unmapped_entry, 56);
    for (entry_id, c_guid) in [(bm_entry, bm_guid), (unmapped_entry, unmapped_guid)] {
        let mut creature = Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(c_guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(entry_id);
        creature.unit_mut().world_mut().set_map(0, 0).unwrap();
        creature
            .unit_mut()
            .world_mut()
            .relocate(Position::new(102.0, 200.0, 10.0, 0.0));
        creature.set_npc_flags_runtime_like_cpp(
            NPCFlags1::GOSSIP.bits() | NPCFlags1::BATTLE_MASTER.bits(),
        );
        creature.set_faction(35);
        creature.unit_mut().set_max_health(1_000);
        creature.unit_mut().set_health(1_000);
        creature.unit_mut().set_death_state(DeathState::Alive);
        creature.unit_mut().world_mut().object_mut().add_to_world();
        let _ = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap());
    }

    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(1, 63_010);
    let low_guid = ObjectGuid::create_player(1, 63_011);

    let (mut session, _srx, rrx) = attach_live_player(
        guid,
        80,
        1,
        1,
        0,
        Arc::clone(&canonical),
        Arc::clone(&registry),
    );
    let (mut low_session, low_srx, low_rrx) = attach_live_player(
        low_guid,
        5,
        1,
        1,
        0,
        Arc::clone(&canonical),
        Arc::clone(&registry),
    );

    let mut bm_store = BattlemasterListStore::from_entries([BattlemasterListEntry {
        id: BATTLEGROUND_WS_LIKE_CPP,
        instance_type: MAP_BATTLEGROUND_LIKE_CPP,
        holiday_world_state: 0,
        flags: 0,
    }]);
    bm_store.insert_battlemaster_npc_entry_like_cpp(bm_entry, BATTLEGROUND_WS_LIKE_CPP);

    let bm_store = Arc::new(bm_store);
    wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session)
        .set_battlemaster_list_store(Arc::clone(&bm_store));
    wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut low_session)
        .set_battlemaster_list_store(Arc::clone(&bm_store));

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.battlemaster_lists = bm_store;

    let make_select = |unit: ObjectGuid, gossip_id: i32, opt_id: i32| {
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&unit);
        w.write_int32(gossip_id);
        w.write_int32(opt_id);
        w.write_bits(0, 8);
        w.flush_bits();
        WorldPacket::from_bytes(w.data())
    };
    let bm_gossip_opt = |menu_id: u32, opt_id: i32| PlayerGossipOptionLikeCpp {
        gossip_option_id: opt_id,
        menu_id,
        order_index: 0,
        option_npc: 9, // GossipOptionNpc::Battlemaster
        action_menu_id: 0,
    };

    // 1. Eligible level-80 player -> SMSG_BATTLEFIELD_LIST on CONNECTION_TYPE_REALM.
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.set_interaction_source_like_cpp(bm_guid);
        p.replace_gossip_options_like_cpp(vec![bm_gossip_opt(700, 1)]);
    });
    let _ = drain_opcodes(&rrx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        make_select(bm_guid, 700, 1),
    )
    .await;
    let realm_pkts = drain_opcodes(&rrx);
    assert!(
        realm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldList as u16),
        "GossipOptionNpc::Battlemaster must emit SMSG_BATTLEFIELD_LIST on realm connection"
    );

    // 2. Under-level player (level 5 < WSG min_level 10) -> PrintNotification, no BattlefieldList.
    let _ = SessionHubHostLikeCpp::core(&low_session).mutate_canonical_player_like_cpp(|p| {
        p.set_interaction_source_like_cpp(bm_guid);
        p.replace_gossip_options_like_cpp(vec![bm_gossip_opt(700, 1)]);
    });
    let _ = drain_opcodes(&low_srx);
    let _ = drain_opcodes(&low_rrx);
    dispatch(
        &mut low_session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        make_select(bm_guid, 700, 1),
    )
    .await;
    let _low_inst = drain_opcodes(&low_srx);
    let low_realm = drain_opcodes(&low_rrx);
    assert!(
        low_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PrintNotification as u16)
    );
    assert!(
        !low_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldList as u16)
    );

    // 3. Unmapped creature (`BATTLEGROUND_TYPE_NONE`) -> rejected without BattlefieldList.
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.set_interaction_source_like_cpp(unmapped_guid);
        p.replace_gossip_options_like_cpp(vec![bm_gossip_opt(701, 2)]);
    });
    let _ = drain_opcodes(&rrx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        make_select(unmapped_guid, 701, 2),
    )
    .await;
    let realm_pkts = drain_opcodes(&rrx);
    assert!(
        !realm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldList as u16)
    );
}

#[derive(Default)]
struct RaceChangeAdminPortFixture {
    candidate: Mutex<Option<CharacterCustomizeCandidateLikeCpp>>,
    commits: Mutex<Vec<CharacterRaceOrFactionChangeCommitLikeCpp>>,
}

impl CharacterAdministrationPersistencePortLikeCpp for RaceChangeAdminPortFixture {
    fn find_character_name_like_cpp(
        &self,
        _name: &str,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<()>> {
        Box::pin(async { AdminLoad::NotFound })
    }

    fn load_account_character_count_like_cpp(
        &self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<u64>> {
        Box::pin(async { AdminLoad::Loaded(1) })
    }

    fn create_character_like_cpp(
        &self,
        _request: CharacterCreatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }

    fn delete_owned_character_like_cpp(
        &self,
        _guid: u64,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }

    fn load_rename_candidate_like_cpp(
        &self,
        _guid: u64,
        _new_name: &str,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<CharacterRenameCandidateLikeCpp>> {
        Box::pin(async { AdminLoad::NotFound })
    }

    fn commit_rename_like_cpp(
        &self,
        _guid: u64,
        _new_name: &str,
        _at_login_flags: u16,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }

    fn load_customize_candidate_like_cpp(
        &self,
        _guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, AdminLoad<CharacterCustomizeCandidateLikeCpp>> {
        let candidate = self.candidate.lock().unwrap().clone();
        Box::pin(async move {
            match candidate {
                Some(c) => AdminLoad::Loaded(c),
                None => AdminLoad::NotFound,
            }
        })
    }

    fn commit_customize_like_cpp(
        &self,
        _guid: u64,
        _name: &str,
        _at_login_flags: u16,
        _customizations: Vec<CharacterCustomizationPersistenceLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        Box::pin(async { AdminMut::Applied })
    }

    fn commit_race_or_faction_change_like_cpp(
        &self,
        request: CharacterRaceOrFactionChangeCommitLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AdminMut> {
        self.commits.lock().unwrap().push(request);
        Box::pin(async { AdminMut::Applied })
    }
}

fn build_race_or_faction_change_pkt(
    faction_change: bool,
    guid: ObjectGuid,
    sex_id: u8,
    race_id: u8,
    initial_race_id: u8,
    name: &str,
    customizations: &[(i32, i32)],
) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_bit(faction_change);
    w.write_bits(name.len() as u32, 6);
    w.flush_bits();
    w.write_packed_guid(&guid);
    w.write_uint8(sex_id);
    w.write_uint8(race_id);
    w.write_uint8(initial_race_id);
    w.write_uint32(customizations.len() as u32);
    w.write_string(name);
    for &(opt, choice) in customizations {
        w.write_int32(opt);
        w.write_int32(choice);
    }
    WorldPacket::from_bytes(w.data())
}

fn decode_faction_change_result_code(raw: &[u8]) -> u8 {
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    pkt.read_uint8().unwrap()
}

#[tokio::test]
async fn race_or_faction_change_enforces_cpp_gates_and_commits_atomic_payload() {
    let (_ptx, prx) = flume::bounded(16);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        63_100,
        "RACE_CHANGE_TEST".into(),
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

    let char_guid = ObjectGuid::create_player(1, 63_100);
    SessionHubHostLikeCpp::core_mut(&mut session).set_legit_characters(vec![char_guid]);

    let port = Arc::new(RaceChangeAdminPortFixture::default());
    session.set_required_persistence_capabilities_like_cpp(
        SessionPersistencePortsLikeCpp::required_like_cpp(
            SessionAdmissionPersistenceLikeCpp::default()
                .with_character_administration_like_cpp(Arc::clone(&port) as _),
            Default::default(),
            Default::default(),
            Default::default(),
        ),
    );
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // Candidate: Human (1) Warrior (1) with both AT_LOGIN_CHANGE_RACE and AT_LOGIN_CHANGE_FACTION.
    *port.candidate.lock().unwrap() = Some(CharacterCustomizeCandidateLikeCpp {
        old_name: "Aldric".into(),
        race: 1,
        class: 1,
        gender: 0,
        at_login_flags: AT_LOGIN_CHANGE_RACE_LIKE_CPP | AT_LOGIN_CHANGE_FACTION_LIKE_CPP,
    });

    // 1. Invalid (race, class) combo: Blood Elf (10) cannot be Warrior (1) in WotLK -> CHAR_CREATE_ERROR (25).
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CharRaceOrFactionChange,
        build_race_or_faction_change_pkt(true, char_guid, 0, 10, 1, "Aldric", &[]),
    )
    .await;
    let pkts = drain_opcodes(&srx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CharFactionChangeResult as u16)
        .unwrap();
    assert_eq!(decode_faction_change_result_code(&res.1), 25);

    // 2. Same-faction swap with faction_change=true (Human 1 -> Dwarf 3) -> CHAR_CREATE_CHARACTER_SWAP_FACTION (42).
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CharRaceOrFactionChange,
        build_race_or_faction_change_pkt(true, char_guid, 0, 3, 1, "Aldric", &[]),
    )
    .await;
    let pkts = drain_opcodes(&srx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CharFactionChangeResult as u16)
        .unwrap();
    assert_eq!(decode_faction_change_result_code(&res.1), 42);

    // 3. Cross-faction swap with faction_change=false (Human 1 -> Orc 2) -> CHAR_CREATE_CHARACTER_RACE_ONLY (43).
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CharRaceOrFactionChange,
        build_race_or_faction_change_pkt(false, char_guid, 0, 2, 1, "Aldric", &[]),
    )
    .await;
    let pkts = drain_opcodes(&srx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CharFactionChangeResult as u16)
        .unwrap();
    assert_eq!(decode_faction_change_result_code(&res.1), 43);

    // 4. Arena team captain block -> CHAR_CREATE_CHARACTER_ARENA_LEADER (39).
    let team_id = 63_199u32;
    {
        let mut reg = global_arena_team_registry_like_cpp().lock().unwrap();
        reg.insert(ArenaTeamEntryLikeCpp {
            record: ArenaTeamRecordLikeCpp {
                team_id,
                bracket: ArenaTeamBracketLikeCpp::TwoVsTwo,
                rating: 1500,
                week_games: 0,
                week_wins: 0,
                season_games: 0,
                season_wins: 0,
                rank: 0,
                members: Vec::new(),
            },
            name: "P2163Captains".into(),
            captain_guid: char_guid,
            background_color: 0,
            emblem_style: 0,
            emblem_color: 0,
            border_style: 0,
            border_color: 0,
        });
    }
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CharRaceOrFactionChange,
        build_race_or_faction_change_pkt(false, char_guid, 1, 3, 1, "Baelor", &[(10, 44)]),
    )
    .await;
    {
        let mut reg = global_arena_team_registry_like_cpp().lock().unwrap();
        let _ = reg.remove(team_id);
    }
    let pkts = drain_opcodes(&srx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CharFactionChangeResult as u16)
        .unwrap();
    assert_eq!(decode_faction_change_result_code(&res.1), 39);
    assert!(port.commits.lock().unwrap().is_empty());

    // 5. Valid race change (Human 1 -> Dwarf 3, faction_change=false):
    //    commits with AT_LOGIN_RESURRECT set, AT_LOGIN_CHANGE_RACE cleared, new_team_is_horde=false.
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CharRaceOrFactionChange,
        build_race_or_faction_change_pkt(false, char_guid, 1, 3, 1, "Baelor", &[(10, 44)]),
    )
    .await;
    let pkts = drain_opcodes(&srx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CharFactionChangeResult as u16)
        .unwrap();
    assert_eq!(
        decode_faction_change_result_code(&res.1),
        RESPONSE_SUCCESS_LIKE_CPP
    );

    // 6. Valid faction change (Human 1 -> Orc 2, faction_change=true):
    //    commits with AT_LOGIN_RESURRECT set, AT_LOGIN_CHANGE_FACTION cleared, new_team_is_horde=true.
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CharRaceOrFactionChange,
        build_race_or_faction_change_pkt(true, char_guid, 0, 2, 1, "Grommash", &[(12, 88)]),
    )
    .await;
    let pkts = drain_opcodes(&srx);
    let res = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CharFactionChangeResult as u16)
        .unwrap();
    assert_eq!(
        decode_faction_change_result_code(&res.1),
        RESPONSE_SUCCESS_LIKE_CPP
    );

    let commits = port.commits.lock().unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].old_race, 1);
    assert_eq!(commits[0].new_race, 3);
    assert_eq!(commits[0].new_sex, 1);
    assert!(!commits[0].faction_change);
    assert!(!commits[0].new_team_is_horde);
    assert_eq!(
        commits[0].at_login_flags,
        AT_LOGIN_CHANGE_FACTION_LIKE_CPP | AT_LOGIN_RESURRECT_LIKE_CPP
    );
    assert_eq!(commits[1].old_race, 1);
    assert_eq!(commits[1].new_race, 2);
    assert!(commits[1].faction_change);
    assert!(commits[1].new_team_is_horde);
    assert_eq!(
        commits[1].at_login_flags,
        AT_LOGIN_CHANGE_RACE_LIKE_CPP | AT_LOGIN_RESURRECT_LIKE_CPP
    );
}
