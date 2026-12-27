// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.181 integration tests:
//! 1. Live SmartAI `OnGossipHello` (`SMART_EVENT_GOSSIP_HELLO = 64`) and
//!    `OnGossipSelect` (`SMART_EVENT_GOSSIP_SELECT = 62`) through real
//!    `CMSG_TALK_TO_GOSSIP`, `CMSG_QUEST_GIVER_HELLO`, and
//!    `CMSG_GOSSIP_SELECT_OPTION` handlers for creatures (non-overriding side
//!    effects + fallthrough, `SMART_ACTION_CLOSE_GOSSIP`, and
//!    `SMART_ACTION_SEND_GOSSIP_MENU` `_gossipReturn = true` override).
//! 2. Live `SmartGameObjectAI` `OnGossipHello` (`CMSG_GAME_OBJ_USE`, `var0 = 0`),
//!    `OnReportUse` (`CMSG_GAME_OBJ_REPORT_USE`, `var0 = 1`), filter `0`/`1`/`2`,
//!    `_gossipReturn = true` short-circuit, and `OnGossipSelect`
//!    (`CMSG_GOSSIP_SELECT_OPTION`).
//! 3. Live `SmartAI::ReceiveEmote` (`SMART_EVENT_RECEIVE_EMOTE = 22`) through
//!    real `CMSG_SEND_TEXT_EMOTE` (`ChatHandler.cpp:726-728`), including exact
//!    `TextEmote` ID match/mismatch, non-creature target filtering, cast &
//!    state mutation, and cooldown suppression.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::unit::NPCFlags1;
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::entities_movement::{EmotesEntry, EmotesTextEntry};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL;
use wow_data::world::query_catalog::{
    GameObjectQueryCatalogLikeCpp, GameObjectQueryTemplateLikeCpp,
};
use wow_data::{
    EmotesStore, EmotesTextStore, SpellEffectInfo, SpellInfo, SpellStore,
    WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP,
};
use wow_entities::{
    Creature, GAMEOBJECT_TYPE_DOOR, GAMEOBJECT_TYPE_GOOBER, GameObject, GoState, MapObjectRecord,
    Player, PlayerGossipOptionLikeCpp,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_persistence::{
    GossipBroadcastTextLocaleRequestLikeCpp, GossipCatalogPersistencePortLikeCpp,
    GossipCatalogReadOutcomeLikeCpp, GossipCreatureMenuRequestLikeCpp,
    GossipMenuCatalogRequestLikeCpp, GossipMenuOptionCatalogRowLikeCpp,
    GossipNpcTextCatalogRequestLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
};
use wow_world_character::{CharacterLoginHostLikeCpp, replace_player_gossip_options_like_cpp};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::register_live_creature_text_catalogs_like_cpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

const CREATURE_GOSSIP_ENTRY: u32 = 92_181;
const CREATURE_OVERRIDE_ENTRY: u32 = 92_182;
const CREATURE_QG_HELLO_ENTRY: u32 = 92_183;
const GO_FILTER_ENTRY: u32 = 92_184;
const GO_MENU_DOOR_ENTRY: u32 = 92_185;
const CREATURE_EMOTE_ENTRY: u32 = 92_186;

const MENU_BASE_ID: u32 = 5_001;
const MENU_OVERRIDE_ID: u32 = 5_002;
const MENU_QG_OVERRIDE_ID: u32 = 5_003;
const MENU_GO_DOOR_ID: u32 = 5_004;

const SPELL_HELLO_HEAL: i32 = 92_201;
const SPELL_SELECT_HEAL: i32 = 92_202;
const SPELL_GO_HELLO_HEAL: i32 = 92_203;
const SPELL_GO_REPORT_HEAL: i32 = 92_204;
const SPELL_GO_ANY_HEAL: i32 = 92_205;
const SPELL_EMOTE_HEAL: i32 = 92_206;

const TEXT_EMOTE_SALUTE: u32 = 78;
const TEXT_EMOTE_WAVE: u32 = 101;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push(u16::from_le_bytes([raw[0], raw[1]]));
        }
    }
    out
}

fn heal_spell(spell_id: i32, amount: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_HEAL,
        effect_base_points: amount,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_HEAL,
            effect_base_points: amount,
            implicit_target_1: 21, // TARGET_UNIT_TARGET_ALLY
            ..Default::default()
        }],
    }
}

fn smart_row(
    entry: u32,
    source_type: SmartScriptType,
    event_id: u32,
    event_type: SmartEventType,
    event_params: [u32; 5],
    action_type: SmartActionType,
    action_params: [u32; 7],
    target_type: SmartTargetType,
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid: i64::from(entry),
        source_type,
        event_id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event_type as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params,
        event_param_string: String::new(),
        action_type: action_type as u8,
        action_params,
        target_type: target_type as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

struct InMemoryGossipPort {
    creature_menus: HashMap<u32, u32>,
    menu_options: HashMap<u32, Vec<GossipMenuOptionCatalogRowLikeCpp>>,
}

impl GossipCatalogPersistencePortLikeCpp for InMemoryGossipPort {
    fn load_creature_gossip_menu_id_like_cpp<'a>(
        &'a self,
        request: GossipCreatureMenuRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<u32>> {
        let res = match self.creature_menus.get(&request.creature_entry).copied() {
            Some(menu_id) => GossipCatalogReadOutcomeLikeCpp::Found(menu_id),
            None => GossipCatalogReadOutcomeLikeCpp::Missing,
        };
        Box::pin(async move { res })
    }

    fn load_gossip_menu_text_ids_like_cpp<'a>(
        &'a self,
        _request: GossipMenuCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<Vec<u32>>> {
        Box::pin(async { GossipCatalogReadOutcomeLikeCpp::Found(vec![100]) })
    }

    fn load_npc_text_broadcast_id_like_cpp<'a>(
        &'a self,
        request: GossipNpcTextCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<i32>> {
        let text_id = request.npc_text_id as i32;
        Box::pin(async move { GossipCatalogReadOutcomeLikeCpp::Found(text_id) })
    }

    fn load_gossip_menu_options_like_cpp<'a>(
        &'a self,
        request: GossipMenuCatalogRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        'a,
        GossipCatalogReadOutcomeLikeCpp<Vec<GossipMenuOptionCatalogRowLikeCpp>>,
    > {
        let res = match self.menu_options.get(&request.menu_id).cloned() {
            Some(rows) => GossipCatalogReadOutcomeLikeCpp::Found(rows),
            None => GossipCatalogReadOutcomeLikeCpp::Missing,
        };
        Box::pin(async move { res })
    }

    fn load_broadcast_text_locale_like_cpp<'a>(
        &'a self,
        _request: GossipBroadcastTextLocaleRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, GossipCatalogReadOutcomeLikeCpp<String>> {
        Box::pin(async { GossipCatalogReadOutcomeLikeCpp::Missing })
    }
}

fn ensure_live_smart_catalogs() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        use SmartActionType as A;
        use SmartEventType as E;
        use SmartScriptType as S;
        use SmartTargetType as T;
        let smart_scripts = SmartScriptStore::from_rows(vec![
            // Creature A: OnGossipHello(filter=1) -> SetFaction(111) + Cast(SPELL_HELLO_HEAL);
            // filter=2 must NOT fire on creature OnGossipHello.
            smart_row(
                CREATURE_GOSSIP_ENTRY,
                S::Creature,
                0,
                E::GossipHello,
                [1, 0, 0, 0, 0],
                A::SetFaction,
                [111, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_GOSSIP_ENTRY,
                S::Creature,
                1,
                E::GossipHello,
                [1, 0, 0, 0, 0],
                A::Cast,
                [SPELL_HELLO_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                CREATURE_GOSSIP_ENTRY,
                S::Creature,
                2,
                E::GossipHello,
                [2, 0, 0, 0, 0],
                A::SetFaction,
                [999, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            // Creature A: GossipSelect(5001, order=0) -> SetFaction(222) + Cast + CloseGossip.
            smart_row(
                CREATURE_GOSSIP_ENTRY,
                S::Creature,
                3,
                E::GossipSelect,
                [MENU_BASE_ID, 0, 0, 0, 0],
                A::SetFaction,
                [222, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_GOSSIP_ENTRY,
                S::Creature,
                4,
                E::GossipSelect,
                [MENU_BASE_ID, 0, 0, 0, 0],
                A::Cast,
                [SPELL_SELECT_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                CREATURE_GOSSIP_ENTRY,
                S::Creature,
                5,
                E::GossipSelect,
                [MENU_BASE_ID, 0, 0, 0, 0],
                A::CloseGossip,
                [0; 7],
                T::ActionInvoker,
            ),
            // Creature A: GossipSelect(5001, order=1) -> SendGossipMenu(5002, 8800) overrides Banker!
            smart_row(
                CREATURE_GOSSIP_ENTRY,
                S::Creature,
                6,
                E::GossipSelect,
                [MENU_BASE_ID, 1, 0, 0, 0],
                A::SendGossipMenu,
                [MENU_OVERRIDE_ID, 8_800, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            // Creature B: GossipHello(filter=0) -> SendGossipMenu(5002, 8801) overrides direct Banker!
            smart_row(
                CREATURE_OVERRIDE_ENTRY,
                S::Creature,
                0,
                E::GossipHello,
                [0, 0, 0, 0, 0],
                A::SendGossipMenu,
                [MENU_OVERRIDE_ID, 8_801, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            // Creature C: QuestGiverHello -> OnGossipHello -> SetFaction(111) + SendGossipMenu!
            smart_row(
                CREATURE_QG_HELLO_ENTRY,
                S::Creature,
                0,
                E::GossipHello,
                [0, 0, 0, 0, 0],
                A::SetFaction,
                [111, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_QG_HELLO_ENTRY,
                S::Creature,
                1,
                E::GossipHello,
                [0, 0, 0, 0, 0],
                A::SendGossipMenu,
                [MENU_QG_OVERRIDE_ID, 8_802, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            // GO A: filter=1 (OnGossipHello only), filter=2 (OnReportUse only), filter=0 (both).
            smart_row(
                GO_FILTER_ENTRY,
                S::GameObject,
                0,
                E::GossipHello,
                [1, 0, 0, 0, 0],
                A::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                GO_FILTER_ENTRY,
                S::GameObject,
                1,
                E::GossipHello,
                [1, 0, 0, 0, 0],
                A::Cast,
                [SPELL_GO_HELLO_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                GO_FILTER_ENTRY,
                S::GameObject,
                2,
                E::GossipHello,
                [2, 0, 0, 0, 0],
                A::GoSetGoState,
                [1, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                GO_FILTER_ENTRY,
                S::GameObject,
                3,
                E::GossipHello,
                [2, 0, 0, 0, 0],
                A::Cast,
                [SPELL_GO_REPORT_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                GO_FILTER_ENTRY,
                S::GameObject,
                4,
                E::GossipHello,
                [0, 0, 0, 0, 0],
                A::Cast,
                [SPELL_GO_ANY_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            // GO B (Door): OnGossipHello overrides with SendGossipMenu; GossipSelect opens door + closes gossip.
            smart_row(
                GO_MENU_DOOR_ENTRY,
                S::GameObject,
                0,
                E::GossipHello,
                [1, 0, 0, 0, 0],
                A::SendGossipMenu,
                [MENU_GO_DOOR_ID, 8_804, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                GO_MENU_DOOR_ENTRY,
                S::GameObject,
                1,
                E::GossipSelect,
                [MENU_GO_DOOR_ID, 0, 0, 0, 0],
                A::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                GO_MENU_DOOR_ENTRY,
                S::GameObject,
                2,
                E::GossipSelect,
                [MENU_GO_DOOR_ID, 0, 0, 0, 0],
                A::CloseGossip,
                [0; 7],
                T::ActionInvoker,
            ),
            // Creature D: ReceiveEmote(SALUTE=78, cooldown 3000ms) -> SetFaction(222) + Cast(SPELL_EMOTE_HEAL).
            smart_row(
                CREATURE_EMOTE_ENTRY,
                S::Creature,
                0,
                E::ReceiveEmote,
                [TEXT_EMOTE_SALUTE, 3_000, 3_000, 0, 0],
                A::SetFaction,
                [222, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_EMOTE_ENTRY,
                S::Creature,
                1,
                E::ReceiveEmote,
                [TEXT_EMOTE_SALUTE, 3_000, 3_000, 0, 0],
                A::Cast,
                [SPELL_EMOTE_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
        ]);

        let mut spell_store = SpellStore::new();
        for (id, amt) in [
            (SPELL_HELLO_HEAL, 100),
            (SPELL_SELECT_HEAL, 200),
            (SPELL_GO_HELLO_HEAL, 300),
            (SPELL_GO_REPORT_HEAL, 400),
            (SPELL_GO_ANY_HEAL, 50),
            (SPELL_EMOTE_HEAL, 250),
        ] {
            spell_store.insert(id, heal_spell(id, amt));
        }

        let mut catalogs = CreatureTextCatalogsLikeCpp::default();
        catalogs.smart_scripts = Arc::new(smart_scripts);
        catalogs.spell_store = Some(Arc::new(spell_store));
        register_live_creature_text_catalogs_like_cpp(Arc::new(catalogs));
    });
}

fn setup_session(
    account_id: u32,
    player_guid: ObjectGuid,
    visible_guids: &[ObjectGuid],
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    Arc<Mutex<MapManager>>,
    Arc<PlayerRegistry>,
) {
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let mut session = WorldSession::new(
        account_id,
        format!("P2181Tester{account_id}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(u64::from(account_id)), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_class(1);
        player.unit_mut().set_race(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_faction(1);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(1_000);
        player.unit_mut().subsystems_mut().control.unit_moved_by_me = Some(player_guid);
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    let registry = Arc::new(PlayerRegistry::new());
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        &format!("Hero{account_id}"),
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
    let visible = SharedClientVisibleGuidsLikeCpp::default();
    for &g in visible_guids {
        visible.insert(g);
    }
    let _ = registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: visible,
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);

    let friendly_faction = |id: u32| FactionTemplateEntry {
        id,
        faction: id as u16,
        flags: 0,
        faction_group: 1,
        friend_group: 7,
        enemy_group: 0,
        enemies: [0; 8],
        friend: [0; 8],
    };
    session.set_faction_template_store(Arc::new(FactionTemplateStore::from_entries([
        FactionTemplateEntry {
            id: 1,
            faction: 1,
            flags: 0,
            faction_group: 2,
            friend_group: 2,
            enemy_group: 4,
            enemies: [0; 8],
            friend: [0; 8],
        },
        friendly_faction(35),
        friendly_faction(111),
        friendly_faction(222),
    ])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));

    (session, send_rx, realm_rx, manager, registry)
}

fn spawn_creature(manager: &Arc<Mutex<MapManager>>, guid: ObjectGuid, entry: u32, npc_flags: u32) {
    let mut mgr = manager.lock().unwrap();
    let map = mgr.find_map_mut(0, 0).unwrap();
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.unit_mut().set_max_health(5_000);
    creature.unit_mut().set_health(5_000);
    creature.unit_mut().set_faction(35);
    creature.unit_mut().set_npc_flags_like_cpp(npc_flags);
    creature.set_ai_identity_runtime(entry, 35, npc_flags, 0);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    map.map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn spawn_gameobject(manager: &Arc<Mutex<MapManager>>, guid: ObjectGuid, entry: u32) {
    let mut mgr = manager.lock().unwrap();
    let map = mgr.find_map_mut(0, 0).unwrap();
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(guid);
    go.world_mut().object_mut().set_entry(entry);
    go.world_mut().set_map(0, 0).unwrap();
    go.world_mut().relocate(Position::new(11.0, 10.0, 0.0, 0.0));
    go.set_go_state(GoState::Ready);
    go.world_mut().object_mut().add_to_world();
    map.map_mut()
        .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
}

fn player_hp(manager: &Arc<Mutex<MapManager>>, player_guid: ObjectGuid) -> u64 {
    manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .data()
        .health
}

fn creature_faction(manager: &Arc<Mutex<MapManager>>, guid: ObjectGuid) -> i32 {
    manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(guid, |c| c.unit().data().faction_template)
        .unwrap()
}

fn go_state_raw(manager: &Arc<Mutex<MapManager>>, guid: ObjectGuid) -> i8 {
    manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_game_object(guid)
        .unwrap()
        .data()
        .state
}

fn dispatch_opcode_fut<'a>(
    session: &'a mut WorldSession,
    catalogs: &'a SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'a>> {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("handler for {opcode:?} registered"));
    (entry.handler)(session, catalogs, pkt)
}

fn make_gossip_select_packet(
    unit: ObjectGuid,
    gossip_id: i32,
    gossip_option_id: i32,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&unit);
    pkt.write_int32(gossip_id);
    pkt.write_int32(gossip_option_id);
    pkt.write_bits(0, 8);
    pkt.flush_bits();
    pkt
}

#[tokio::test]
async fn p2_181_creature_gossip_hello_and_select_dispatch_smart_ai_like_cpp() {
    ensure_live_smart_catalogs();

    let player_guid = ObjectGuid::create_player(1, 92_181);
    let creature_a =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, CREATURE_GOSSIP_ENTRY, 1);
    let creature_b =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, CREATURE_OVERRIDE_ENTRY, 2);
    let creature_c =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, CREATURE_QG_HELLO_ENTRY, 3);

    let (mut session, send_rx, realm_rx, manager, _registry) =
        setup_session(92_181, player_guid, &[creature_a, creature_b, creature_c]);
    spawn_creature(
        &manager,
        creature_a,
        CREATURE_GOSSIP_ENTRY,
        NPCFlags1::GOSSIP.bits() | NPCFlags1::BANKER.bits(),
    );
    spawn_creature(
        &manager,
        creature_b,
        CREATURE_OVERRIDE_ENTRY,
        NPCFlags1::GOSSIP.bits() | NPCFlags1::BANKER.bits(),
    );
    spawn_creature(
        &manager,
        creature_c,
        CREATURE_QG_HELLO_ENTRY,
        NPCFlags1::QUEST_GIVER.bits(),
    );

    let mut creature_menus = HashMap::new();
    creature_menus.insert(CREATURE_GOSSIP_ENTRY, MENU_BASE_ID);
    let mut menu_options = HashMap::new();
    let make_opt = |gossip_option_id: i32, option_id: u32, option_npc: u8, text: &str| {
        GossipMenuOptionCatalogRowLikeCpp {
            menu_id: MENU_BASE_ID,
            gossip_option_id,
            option_id,
            option_npc,
            option_text: text.into(),
            option_broadcast_text_id: 0,
            language: 0,
            flags: 0,
            action_menu_id: 0,
            action_poi_id: 0,
            gossip_npc_option_id: None,
            box_coded: false,
            box_money: 0,
            box_text: String::new(),
            box_broadcast_text_id: 0,
            spell_id: None,
            override_icon_id: None,
        }
    };
    menu_options.insert(
        MENU_BASE_ID,
        vec![
            make_opt(7_000, 0, 0, "Close and heal"),
            make_opt(7_001, 1, 6, "Banker overridden by SmartAI"),
        ],
    );
    menu_options.insert(MENU_OVERRIDE_ID, Vec::new());
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_gossip_catalog_persistence_port_like_cpp(Arc::new(InMemoryGossipPort {
            creature_menus,
            menu_options,
        }));

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // 1. CMSG_TALK_TO_GOSSIP on Creature A: fires GossipHello(filter=1) (skips filter=2),
    //    mutates faction to 111, casts SPELL_HELLO_HEAL (+100 HP), and sends DB menu 5001.
    let mut hello_pkt = WorldPacket::new_empty();
    hello_pkt.write_packed_guid(&creature_a);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::TalkToGossip,
        hello_pkt,
    )
    .await;

    let opcodes = drain_opcodes(&send_rx);
    let realm_opcodes = drain_opcodes(&realm_rx);
    assert!(opcodes.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(realm_opcodes.contains(&(ServerOpcodes::GossipMessage as u16)));
    assert_eq!(creature_faction(&manager, creature_a), 111);
    assert_eq!(player_hp(&manager, player_guid), 1_100);

    // 2. CMSG_GOSSIP_SELECT_OPTION(menu=5001, option=7000 / order_index=0):
    //    fires SmartAI GossipSelect -> SetFaction(222), Cast(+200 HP), CloseGossip.
    let select0 = make_gossip_select_packet(creature_a, MENU_BASE_ID as i32, 7_000);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        select0,
    )
    .await;
    let opcodes = drain_opcodes(&send_rx);
    let realm_opcodes = drain_opcodes(&realm_rx);
    assert!(opcodes.contains(&(ServerOpcodes::SpellGo as u16)));
    assert!(realm_opcodes.contains(&(ServerOpcodes::GossipComplete as u16)));
    assert_eq!(creature_faction(&manager, creature_a), 222);
    assert_eq!(player_hp(&manager, player_guid), 1_300);

    // 3. Re-open menu 5001 (GossipHello repeats without NOT_REPEATABLE) and select
    //    option 7001 (order_index=1, OptionNpc=6 Banker): SmartAI SendGossipMenu sets
    //    gossip_return=true -> sends SMSG_GOSSIP_MESSAGE and SUPPRESSES NpcInteractionOpenResult!
    let mut hello_again = WorldPacket::new_empty();
    hello_again.write_packed_guid(&creature_a);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::TalkToGossip,
        hello_again,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    let _ = drain_opcodes(&realm_rx);

    let select1 = make_gossip_select_packet(creature_a, MENU_BASE_ID as i32, 7_001);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        select1,
    )
    .await;
    let opcodes = drain_opcodes(&send_rx);
    let realm_opcodes = drain_opcodes(&realm_rx);
    assert!(realm_opcodes.contains(&(ServerOpcodes::GossipMessage as u16)));
    assert!(
        !opcodes.contains(&(ServerOpcodes::NpcInteractionOpenResult as u16)),
        "SMART_ACTION_SEND_GOSSIP_MENU sets _gossipReturn=true and must suppress built-in bank open"
    );

    // 4. Creature B (BANKER flag, no DB menu): SmartAI OnGossipHello SendGossipMenu
    //    sets _gossipReturn=true and suppresses direct-banker NpcInteractionOpenResult!
    let mut hello_b = WorldPacket::new_empty();
    hello_b.write_packed_guid(&creature_b);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::TalkToGossip,
        hello_b,
    )
    .await;
    let opcodes = drain_opcodes(&send_rx);
    let realm_opcodes = drain_opcodes(&realm_rx);
    assert!(realm_opcodes.contains(&(ServerOpcodes::GossipMessage as u16)));
    assert!(!opcodes.contains(&(ServerOpcodes::NpcInteractionOpenResult as u16)));

    // 5. Creature C via CMSG_QUEST_GIVER_HELLO (`QuestHandler.cpp:98`):
    //    fires OnGossipHello, mutates faction to 111, sends custom GossipMessage and stops.
    let mut qg_hello = WorldPacket::new_empty();
    qg_hello.write_packed_guid(&creature_c);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::QuestGiverHello,
        qg_hello,
    )
    .await;
    let realm_opcodes = drain_opcodes(&realm_rx);
    assert!(realm_opcodes.contains(&(ServerOpcodes::GossipMessage as u16)));
    assert_eq!(creature_faction(&manager, creature_c), 111);
}

#[tokio::test]
async fn p2_181_gameobject_gossip_hello_report_use_and_select_dispatch_smart_ai_like_cpp() {
    ensure_live_smart_catalogs();

    let player_guid = ObjectGuid::create_player(1, 92_182);
    let go_a =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, GO_FILTER_ENTRY, 11);
    let go_b =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, GO_MENU_DOOR_ENTRY, 12);

    let (mut session, send_rx, realm_rx, manager, _registry) =
        setup_session(92_182, player_guid, &[go_a, go_b]);
    spawn_gameobject(&manager, go_a, GO_FILTER_ENTRY);
    spawn_gameobject(&manager, go_b, GO_MENU_DOOR_ENTRY);

    let make_go_tpl = |entry: u32, go_type: u32, name: &str| GameObjectQueryTemplateLikeCpp {
        entry,
        go_type: go_type as i32,
        display_id: 1,
        name: name.into(),
        icon_name: "Interact".into(),
        cast_bar_caption: String::new(),
        unk_string: String::new(),
        size: 1.0,
        data: [0; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP],
        content_tuning_id: 0,
        min_money: 0,
        max_money: 0,
        script_name: String::new(),
    };
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    Arc::make_mut(&mut catalogs.object_mgr).gameobject =
        Arc::new(GameObjectQueryCatalogLikeCpp::from_rows_like_cpp(
            vec![
                make_go_tpl(
                    GO_FILTER_ENTRY,
                    GAMEOBJECT_TYPE_GOOBER,
                    "Smart Filter Goober",
                ),
                make_go_tpl(
                    GO_MENU_DOOR_ENTRY,
                    GAMEOBJECT_TYPE_DOOR,
                    "Smart Gossip Door",
                ),
            ],
            Vec::new(),
        ));

    // 1. CMSG_GAME_OBJ_USE on GO A (`report_use = false`, `var0 = 0`):
    //    fires filter=1 (+300 HP, GoState::Active=0) and filter=0 (+50 HP), skips filter=2!
    let mut use_a = WorldPacket::new_empty();
    use_a.write_packed_guid(&go_a);
    dispatch_opcode_fut(&mut session, &catalogs, ClientOpcodes::GameObjUse, use_a).await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(go_state_raw(&manager, go_a), 0);
    assert_eq!(player_hp(&manager, player_guid), 1_350);

    // 2. CMSG_GAME_OBJ_REPORT_USE on GO A (`report_use = true`, `var0 = 1`):
    //    fires filter=2 (+400 HP, GoState::Ready=1) and filter=0 (+50 HP), skips filter=1!
    let mut report_a = WorldPacket::new_empty();
    report_a.write_packed_guid(&go_a);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::GameObjReportUse,
        report_a,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(go_state_raw(&manager, go_a), 1);
    assert_eq!(player_hp(&manager, player_guid), 1_800);

    // 3. CMSG_GAME_OBJ_USE on GO B (Door): SmartGameObjectAI::OnGossipHello runs
    //    SMART_ACTION_SEND_GOSSIP_MENU -> gossip_return=true -> sends SMSG_GOSSIP_MESSAGE,
    //    sets canonical InteractionData source = go_b, and stops before Door toggle!
    let mut use_b = WorldPacket::new_empty();
    use_b.write_packed_guid(&go_b);
    dispatch_opcode_fut(&mut session, &catalogs, ClientOpcodes::GameObjUse, use_b).await;
    let _ = drain_opcodes(&send_rx);
    let opcodes = drain_opcodes(&realm_rx);
    assert!(opcodes.contains(&(ServerOpcodes::GossipMessage as u16)));
    assert_eq!(
        go_state_raw(&manager, go_b),
        1,
        "gossip_return=true must short-circuit GameObject::Use before Door toggle"
    );

    // 4. Seed active menu option for GO B (menu 5004, order_index 0) and send
    //    CMSG_GOSSIP_SELECT_OPTION -> SmartGameObjectAI::OnGossipSelect activates door + closes gossip!
    assert!(replace_player_gossip_options_like_cpp(
        &mut session,
        vec![PlayerGossipOptionLikeCpp {
            gossip_option_id: 7_500,
            menu_id: MENU_GO_DOOR_ID,
            order_index: 0,
            option_npc: 0,
            action_menu_id: 0,
        }],
    ));
    let select_b = make_gossip_select_packet(go_b, MENU_GO_DOOR_ID as i32, 7_500);
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::GossipSelectOption,
        select_b,
    )
    .await;
    let opcodes = drain_opcodes(&realm_rx);
    assert!(opcodes.contains(&(ServerOpcodes::GossipComplete as u16)));
    assert_eq!(go_state_raw(&manager, go_b), 0);
}

#[tokio::test]
async fn p2_181_text_emote_dispatches_smart_ai_receive_emote_with_cooldown_like_cpp() {
    ensure_live_smart_catalogs();

    let player_guid = ObjectGuid::create_player(1, 92_183);
    let creature_d =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, CREATURE_EMOTE_ENTRY, 21);

    let (mut session, send_rx, _realm_rx, manager, _registry) =
        setup_session(92_183, player_guid, &[creature_d]);
    spawn_creature(&manager, creature_d, CREATURE_EMOTE_ENTRY, 0);

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.emotes_text = Arc::new(EmotesTextStore::from_entries([
        EmotesTextEntry {
            id: TEXT_EMOTE_SALUTE,
            name: "SALUTE".into(),
            emote_id: 66,
        },
        EmotesTextEntry {
            id: TEXT_EMOTE_WAVE,
            name: "WAVE".into(),
            emote_id: 3,
        },
    ]));
    catalogs.emotes = Arc::new(EmotesStore::from_entries([
        EmotesEntry {
            id: 66,
            race_mask: 0,
            emote_slash_command: "/salute".into(),
            anim_id: 0,
            emote_flags: 0,
            emote_spec_proc: 0,
            emote_spec_proc_param: 0,
            event_sound_id: 0,
            spell_visual_kit_id: 0,
            class_mask: 0,
        },
        EmotesEntry {
            id: 3,
            race_mask: 0,
            emote_slash_command: "/wave".into(),
            anim_id: 0,
            emote_flags: 0,
            emote_spec_proc: 0,
            emote_spec_proc_param: 0,
            event_sound_id: 0,
            spell_visual_kit_id: 0,
            class_mask: 0,
        },
    ]));

    let send_emote = |target: ObjectGuid, emote_id: u32| {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&target);
        pkt.write_int32(emote_id as i32);
        pkt.write_int32(0);
        pkt.write_uint32(0);
        pkt.write_int32(0);
        pkt
    };

    // 1. Unmatched emote (/wave = 101) targeting Creature D: no SmartAI mutation or heal.
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::SendTextEmote,
        send_emote(creature_d, TEXT_EMOTE_WAVE),
    )
    .await;
    let opcodes = drain_opcodes(&send_rx);
    assert!(opcodes.contains(&(ServerOpcodes::TextEmote as u16)));
    assert!(!opcodes.contains(&(ServerOpcodes::SpellGo as u16)));
    assert_eq!(creature_faction(&manager, creature_d), 35);
    assert_eq!(player_hp(&manager, player_guid), 1_000);

    // 2. Matched emote (/salute = 78) targeting player self: ignored by Creature D.
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::SendTextEmote,
        send_emote(player_guid, TEXT_EMOTE_SALUTE),
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(creature_faction(&manager, creature_d), 35);

    // 3. Matched emote (/salute = 78) targeting Creature D: mutates faction + heals (+250 HP).
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::SendTextEmote,
        send_emote(creature_d, TEXT_EMOTE_SALUTE),
    )
    .await;
    let opcodes = drain_opcodes(&send_rx);
    assert!(opcodes.contains(&(ServerOpcodes::TextEmote as u16)));
    assert!(opcodes.contains(&(ServerOpcodes::SpellGo as u16)));
    assert_eq!(creature_faction(&manager, creature_d), 222);
    assert_eq!(player_hp(&manager, player_guid), 1_250);

    // 4. Immediate repeat /salute within 3000ms cooldown is suppressed.
    dispatch_opcode_fut(
        &mut session,
        &catalogs,
        ClientOpcodes::SendTextEmote,
        send_emote(creature_d, TEXT_EMOTE_SALUTE),
    )
    .await;
    let opcodes = drain_opcodes(&send_rx);
    assert!(!opcodes.contains(&(ServerOpcodes::SpellGo as u16)));
    assert_eq!(player_hp(&manager, player_guid), 1_250);
}
