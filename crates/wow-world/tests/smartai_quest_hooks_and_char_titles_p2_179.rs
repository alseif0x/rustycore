// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.179 integration tests:
//! 1. Typed `CharTitles.db2` (`CharTitlesStore`) `ID -> MaskID` lookup in
//!    `Player::RewardQuest` (`Player.cpp:14783-14786, 25512-25535`) and
//!    `HandlePlayerChoiceResponse` (`QuestHandler.cpp:815-816`), including duplicate
//!    title suppression and unknown / negative-`MaskID` rejection.
//! 2. Live SmartAI `OnQuestAccept` (`SMART_EVENT_ACCEPTED_QUEST = 19`) and
//!    `OnQuestReward` (`SMART_EVENT_REWARD_QUEST = 20`) through real
//!    `CMSG_QUEST_GIVER_ACCEPT_QUEST` and `CMSG_QUEST_GIVER_CHOOSE_REWARD` handlers
//!    for BOTH `Creature` (`SmartAI`) and `GameObject` (`SmartGameObjectAI`) quest
//!    givers, including state mutation, pending cast execution, and unmatched quest
//!    filtering.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::quest::QUEST_CHOICE_LOOT_ITEM_TYPE_ITEM_LIKE_CPP;
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::player::{
    PlayerChoiceResponseRewardRowLikeCpp, PlayerChoiceResponseRowLikeCpp, PlayerChoiceRowLikeCpp,
    PlayerChoiceStoreLikeCpp,
};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestStore, QuestTemplate,
};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL;
use wow_data::{CharTitlesEntry, CharTitlesStore, SpellEffectInfo, SpellInfo, SpellStore};
use wow_entities::{Creature, GameObject, MapObjectRecord, Player, PlayerQuestStatusRecord};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::player_choice::ChoiceResponse;
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerQuestActivePersistenceRowLikeCpp,
    PlayerQuestDailyPersistenceRowLikeCpp, PlayerQuestIdPersistenceRowLikeCpp,
    PlayerQuestLoadOutcomeLikeCpp, PlayerQuestLockoutPersistenceRequestLikeCpp,
    PlayerQuestObjectivePersistenceRowLikeCpp, PlayerQuestPersistencePortLikeCpp,
    PlayerQuestSeasonalPersistenceRowLikeCpp, PlayerQuestStatusPersistenceRequestLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
};
use wow_world::{
    handle_player_choice_response_for_session_like_cpp, install_char_titles_store_like_cpp,
    install_player_choice_store_like_cpp, send_player_choice_for_session_like_cpp,
};
use wow_world_character::CharacterLoginHostLikeCpp;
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
use wow_world_quest::PlayerChoiceResponseOutcomeLikeCpp;
use wow_world_quest::QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;

const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
const CREATURE_QG_ENTRY: u32 = 91_790;
const GO_QG_ENTRY: u32 = 91_795;
const QUEST_CREATURE_MATCH: u32 = 91_791;
const QUEST_GO_MATCH: u32 = 91_792;
const QUEST_UNMATCHED: u32 = 91_799;
const SPELL_CREATURE_ACCEPT_HEAL: i32 = 91_801;
const SPELL_CREATURE_REWARD_HEAL: i32 = 91_802;
const SPELL_GO_ACCEPT_HEAL: i32 = 91_803;
const SPELL_GO_REWARD_HEAL: i32 = 91_804;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

struct CommitPlayerQuestPort;
impl PlayerQuestPersistencePortLikeCpp for CommitPlayerQuestPort {
    fn load_active_statuses_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        PlayerQuestLoadOutcomeLikeCpp<PlayerQuestActivePersistenceRowLikeCpp>,
    > {
        Box::pin(async { PlayerQuestLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
    fn load_objectives_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        PlayerQuestLoadOutcomeLikeCpp<PlayerQuestObjectivePersistenceRowLikeCpp>,
    > {
        Box::pin(async { PlayerQuestLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
    fn load_rewarded_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        PlayerQuestLoadOutcomeLikeCpp<PlayerQuestIdPersistenceRowLikeCpp>,
    > {
        Box::pin(async { PlayerQuestLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
    fn load_daily_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        PlayerQuestLoadOutcomeLikeCpp<PlayerQuestDailyPersistenceRowLikeCpp>,
    > {
        Box::pin(async { PlayerQuestLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
    fn load_weekly_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        PlayerQuestLoadOutcomeLikeCpp<PlayerQuestIdPersistenceRowLikeCpp>,
    > {
        Box::pin(async { PlayerQuestLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
    fn load_monthly_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        PlayerQuestLoadOutcomeLikeCpp<PlayerQuestIdPersistenceRowLikeCpp>,
    > {
        Box::pin(async { PlayerQuestLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
    fn load_seasonal_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        PlayerQuestLoadOutcomeLikeCpp<PlayerQuestSeasonalPersistenceRowLikeCpp>,
    > {
        Box::pin(async { PlayerQuestLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }
    fn persist_status_like_cpp(
        &self,
        _: PlayerQuestStatusPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn persist_tracker_completion_like_cpp(
        &self,
        _: u64,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn persist_lockout_like_cpp(
        &self,
        _: PlayerQuestLockoutPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

fn bare_quest(id: u32) -> QuestTemplate {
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
        log_title: format!("P2.179 Quest {id}"),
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
    entry: i64,
    source_type: SmartScriptType,
    event_id: u32,
    event_type: SmartEventType,
    quest_id: u32,
    action_type: SmartActionType,
    action_params: [u32; 7],
    target_type: SmartTargetType,
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid: entry,
        source_type,
        event_id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event_type as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [quest_id, 0, 0, 0, 0],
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

fn ensure_live_smart_catalogs() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let smart_scripts = SmartScriptStore::from_rows(vec![
            // Creature quest giver:
            // - AcceptedQuest(QUEST_CREATURE_MATCH) -> SetFaction(111) + Cast(SPELL_CREATURE_ACCEPT_HEAL) on Invoker
            smart_row(
                i64::from(CREATURE_QG_ENTRY),
                SmartScriptType::Creature,
                0,
                SmartEventType::AcceptedQuest,
                QUEST_CREATURE_MATCH,
                SmartActionType::SetFaction,
                [111, 0, 0, 0, 0, 0, 0],
                SmartTargetType::Self_,
            ),
            smart_row(
                i64::from(CREATURE_QG_ENTRY),
                SmartScriptType::Creature,
                1,
                SmartEventType::AcceptedQuest,
                QUEST_CREATURE_MATCH,
                SmartActionType::Cast,
                [SPELL_CREATURE_ACCEPT_HEAL as u32, 0, 0, 0, 0, 0, 0],
                SmartTargetType::ActionInvoker,
            ),
            // - RewardQuest(QUEST_CREATURE_MATCH) -> SetFaction(222) + Cast(SPELL_CREATURE_REWARD_HEAL) on Invoker
            smart_row(
                i64::from(CREATURE_QG_ENTRY),
                SmartScriptType::Creature,
                2,
                SmartEventType::RewardQuest,
                QUEST_CREATURE_MATCH,
                SmartActionType::SetFaction,
                [222, 0, 0, 0, 0, 0, 0],
                SmartTargetType::Self_,
            ),
            smart_row(
                i64::from(CREATURE_QG_ENTRY),
                SmartScriptType::Creature,
                3,
                SmartEventType::RewardQuest,
                QUEST_CREATURE_MATCH,
                SmartActionType::Cast,
                [SPELL_CREATURE_REWARD_HEAL as u32, 0, 0, 0, 0, 0, 0],
                SmartTargetType::ActionInvoker,
            ),
            // GameObject quest giver:
            // - AcceptedQuest(QUEST_GO_MATCH) -> SetGoState(0 = Active) + Cast(SPELL_GO_ACCEPT_HEAL) on Invoker
            smart_row(
                i64::from(GO_QG_ENTRY),
                SmartScriptType::GameObject,
                0,
                SmartEventType::AcceptedQuest,
                QUEST_GO_MATCH,
                SmartActionType::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                SmartTargetType::Self_,
            ),
            smart_row(
                i64::from(GO_QG_ENTRY),
                SmartScriptType::GameObject,
                1,
                SmartEventType::AcceptedQuest,
                QUEST_GO_MATCH,
                SmartActionType::Cast,
                [SPELL_GO_ACCEPT_HEAL as u32, 0, 0, 0, 0, 0, 0],
                SmartTargetType::ActionInvoker,
            ),
            // - RewardQuest(QUEST_GO_MATCH) -> GoSetGoState(1 = Ready) + Cast(SPELL_GO_REWARD_HEAL) on Invoker
            smart_row(
                i64::from(GO_QG_ENTRY),
                SmartScriptType::GameObject,
                2,
                SmartEventType::RewardQuest,
                QUEST_GO_MATCH,
                SmartActionType::GoSetGoState,
                [1, 0, 0, 0, 0, 0, 0],
                SmartTargetType::Self_,
            ),
            smart_row(
                i64::from(GO_QG_ENTRY),
                SmartScriptType::GameObject,
                3,
                SmartEventType::RewardQuest,
                QUEST_GO_MATCH,
                SmartActionType::Cast,
                [SPELL_GO_REWARD_HEAL as u32, 0, 0, 0, 0, 0, 0],
                SmartTargetType::ActionInvoker,
            ),
        ]);

        let mut spell_store = SpellStore::new();
        spell_store.insert(
            SPELL_CREATURE_ACCEPT_HEAL,
            heal_spell(SPELL_CREATURE_ACCEPT_HEAL, 111),
        );
        spell_store.insert(
            SPELL_CREATURE_REWARD_HEAL,
            heal_spell(SPELL_CREATURE_REWARD_HEAL, 222),
        );
        spell_store.insert(SPELL_GO_ACCEPT_HEAL, heal_spell(SPELL_GO_ACCEPT_HEAL, 333));
        spell_store.insert(SPELL_GO_REWARD_HEAL, heal_spell(SPELL_GO_REWARD_HEAL, 444));

        let mut catalogs = CreatureTextCatalogsLikeCpp::default();
        catalogs.smart_scripts = Arc::new(smart_scripts);
        catalogs.spell_store = Some(Arc::new(spell_store));
        register_live_creature_text_catalogs_like_cpp(Arc::new(catalogs));
    });
}

fn setup_session(
    account_id: u32,
    player_guid: ObjectGuid,
    quest_store: Arc<QuestStore>,
    char_titles: Option<Arc<CharTitlesStore>>,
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
        format!("P2179Tester{account_id}"),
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
    session.set_quest_store(quest_store);
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_player_quest_persistence_port_like_cpp(Arc::new(CommitPlayerQuestPort));
    if let Some(titles) = char_titles {
        install_char_titles_store_like_cpp(&mut session, titles);
    }
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));

    (session, send_rx, realm_rx, manager, registry)
}

async fn send_accept_quest(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    giver_guid: ObjectGuid,
    quest_id: u32,
) {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&giver_guid);
    pkt.write_uint32(quest_id);
    pkt.write_bit(false);
    pkt.flush_bits();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::QuestGiverAcceptQuest)
        .expect("QuestGiverAcceptQuest handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

async fn send_choose_reward(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    giver_guid: ObjectGuid,
    quest_id: u32,
    choice_item_id: u32,
) {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&giver_guid);
    pkt.write_uint32(quest_id);
    pkt.write_bits(u32::from(QUEST_CHOICE_LOOT_ITEM_TYPE_ITEM_LIKE_CPP), 2);
    pkt.flush_bits();
    pkt.write_int32(choice_item_id as i32);
    pkt.write_int32(0); // random_properties_seed
    pkt.write_int32(0); // random_properties_id
    pkt.write_bit(false); // has_item_bonus
    pkt.flush_bits();
    pkt.write_bits(0, 6); // item_mod_count
    pkt.flush_bits();
    pkt.write_int32(0); // quantity
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::QuestGiverChooseReward)
        .expect("QuestGiverChooseReward handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

#[tokio::test]
async fn player_reward_quest_and_player_choice_use_char_titles_mask_id_like_cpp() {
    let mut q_valid = bare_quest(91_701);
    q_valid.flags = QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    q_valid.reward_title_id = 77; // CharTitles ID 77 -> MaskID 42

    let mut q_duplicate = bare_quest(91_702);
    q_duplicate.flags = QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    q_duplicate.reward_title_id = 77; // Same title -> must NOT re-emit SMSG_TITLE_EARNED

    let mut q_unknown = bare_quest(91_703);
    q_unknown.flags = QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    q_unknown.reward_title_id = 999; // Not in CharTitles.db2 -> skipped

    let mut q_negative_mask = bare_quest(91_704);
    q_negative_mask.flags = QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    q_negative_mask.reward_title_id = 99; // MaskID -1 -> skipped

    let quest_store = Arc::new(QuestStore::from_quests_like_cpp([
        q_valid,
        q_duplicate,
        q_unknown,
        q_negative_mask,
    ]));
    let char_titles = Arc::new(CharTitlesStore::from_entries([
        CharTitlesEntry {
            id: 14,
            name: "Scout %s".into(),
            name1: "Scout %s".into(),
            mask_id: 13,
            flags: 0,
        },
        CharTitlesEntry {
            id: 77,
            name: "Champion of the Frozen Wastes %s".into(),
            name1: "Champion of the Frozen Wastes %s".into(),
            mask_id: 42,
            flags: 0,
        },
        CharTitlesEntry {
            id: 99,
            name: "Invalid Mask %s".into(),
            name1: "Invalid Mask %s".into(),
            mask_id: -1,
            flags: 0,
        },
    ]));

    let player_guid = ObjectGuid::create_player(1, 91_710);
    let (mut session, _send_rx, realm_rx, manager, _registry) =
        setup_session(9170, player_guid, quest_store, Some(char_titles), &[]);
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // Seed all 4 quests as COMPLETE in the canonical Player.
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        for (slot, qid) in [(0, 91_701), (1, 91_702), (2, 91_703), (3, 91_704)] {
            p.gameplay_state_mut().quests.insert_status_like_cpp(
                qid,
                PlayerQuestStatusRecord {
                    quest_id: qid,
                    status: QUEST_STATUS_COMPLETE_LIKE_CPP,
                    explored: false,
                    accept_time_secs: 0,
                    end_time_secs: 0,
                    objective_counts: Vec::new(),
                    slot,
                },
            );
        }
    }

    // 1. Reward quest 91_701 (CharTitles ID 77 -> MaskID 42).
    let _ = drain_opcodes(&realm_rx);
    send_choose_reward(&mut session, &catalogs, player_guid, 91_701, 0).await;
    let title_pkts: Vec<u32> = drain_opcodes(&realm_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::TitleEarned as u16)
        .map(|(_, payload)| u32::from_le_bytes(payload[..4].try_into().unwrap()))
        .collect();
    assert_eq!(
        title_pkts,
        vec![42],
        "SMSG_TITLE_EARNED must encode CharTitlesEntry::MaskID (42), not raw ID (77)"
    );
    {
        let mgr = manager.lock().unwrap();
        let p = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert!(
            p.has_title_like_cpp(42),
            "canonical player must learn MaskID 42"
        );
        assert!(
            !p.has_title_like_cpp(77),
            "canonical player must NOT store raw CharTitles ID 77 as a MaskID bit"
        );
    }

    // 2. Duplicate title grant (91_702), unknown title (91_703), negative MaskID (91_704) -> 0 SMSG_TITLE_EARNED.
    for qid in [91_702, 91_703, 91_704] {
        send_choose_reward(&mut session, &catalogs, player_guid, qid, 0).await;
    }
    let extra_titles: Vec<_> = drain_opcodes(&realm_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::TitleEarned as u16)
        .collect();
    assert!(
        extra_titles.is_empty(),
        "duplicate, unknown, and negative-MaskID reward titles must emit no SMSG_TITLE_EARNED"
    );

    // 3. HandlePlayerChoiceResponse also resolves CharTitles ID 14 -> MaskID 13!
    let choice_outcome =
        PlayerChoiceStoreLikeCpp::from_rows_rewards_items_currencies_factions_and_item_choices_like_cpp(
            [PlayerChoiceRowLikeCpp {
                choice_id: 700,
                ui_texture_kit_id: 0,
                sound_kit_id: 0,
                close_sound_kit_id: 0,
                duration: 0,
                question: "Pick title".into(),
                pending_choice_text: String::new(),
                hide_warboard_header: 0,
                keep_open_after_choice: 0,
            }],
            [PlayerChoiceResponseRowLikeCpp {
                choice_id: 700,
                response_id: 7001,
                response_identifier: 0,
                choice_art_file_id: 0,
                flags: 0,
                widget_set_id: 0,
                ui_texture_atlas_element_id: 0,
                sound_kit_id: 0,
                group_id: 0,
                ui_texture_kit_id: 0,
                answer: "Scout".into(),
                header: String::new(),
                sub_header: String::new(),
                button_tooltip: String::new(),
                description: String::new(),
                confirmation: String::new(),
                reward_quest_id: None,
            }],
            [PlayerChoiceResponseRewardRowLikeCpp {
                choice_id: 700,
                response_id: 7001,
                title_id: 14,
                package_id: 0,
                skill_line_id: 0,
                skill_point_count: 0,
                arena_point_count: 0,
                honor_point_count: 0,
                money: 0,
                xp: 0,
            }],
            [],
            [],
            [],
            [],
            [],
            |_| true,
            |_| true,
            |_| true,
            |_| true,
            |_| true,
            |_| true,
        );
    install_player_choice_store_like_cpp(&mut session, Arc::new(choice_outcome.store));
    assert!(send_player_choice_for_session_like_cpp(
        &session,
        player_guid,
        700
    ));
    let outcome = handle_player_choice_response_for_session_like_cpp(
        &mut session,
        &catalogs.id_generators.item,
        &ChoiceResponse {
            choice_id: 700,
            response_identifier: 0,
            is_reroll: false,
        },
    )
    .await;
    assert!(
        matches!(
            outcome,
            PlayerChoiceResponseOutcomeLikeCpp::Applied {
                rewarded_title: Some(13),
                ..
            }
        ),
        "expected Applied with rewarded_title=Some(13), got {outcome:?}"
    );
    let choice_title_pkts: Vec<u32> = drain_opcodes(&realm_rx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::TitleEarned as u16)
        .map(|(_, payload)| u32::from_le_bytes(payload[..4].try_into().unwrap()))
        .collect();
    assert_eq!(choice_title_pkts, vec![13]);
    {
        let mgr = manager.lock().unwrap();
        let p = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert!(p.has_title_like_cpp(13));
        assert!(!p.has_title_like_cpp(14));
    }
}

#[tokio::test]
async fn live_smartai_on_quest_accept_and_on_quest_reward_for_creature_and_gameobject_like_cpp() {
    ensure_live_smart_catalogs();

    let mut quest_store = QuestStore::from_quests_like_cpp([
        bare_quest(QUEST_CREATURE_MATCH),
        bare_quest(QUEST_GO_MATCH),
        bare_quest(QUEST_UNMATCHED),
    ]);
    quest_store.apply_creature_starter_rows_like_cpp(vec![
        (CREATURE_QG_ENTRY, QUEST_CREATURE_MATCH),
        (CREATURE_QG_ENTRY, QUEST_UNMATCHED),
    ]);
    quest_store.apply_creature_ender_rows_like_cpp(vec![
        (CREATURE_QG_ENTRY, QUEST_CREATURE_MATCH),
        (CREATURE_QG_ENTRY, QUEST_UNMATCHED),
    ]);
    quest_store.apply_gameobject_starter_rows_like_cpp(vec![(GO_QG_ENTRY, QUEST_GO_MATCH)]);
    quest_store.apply_gameobject_ender_rows_like_cpp(vec![(GO_QG_ENTRY, QUEST_GO_MATCH)]);

    let creature_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, CREATURE_QG_ENTRY, 1);
    let go_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, GO_QG_ENTRY, 2);
    let player_guid = ObjectGuid::create_player(1, 91_799);
    let (mut session, send_rx, _realm_rx, manager, _registry) = setup_session(
        9179,
        player_guid,
        Arc::new(quest_store),
        None,
        &[creature_guid, go_guid],
    );
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // Spawn canonical Creature & GameObject quest givers on map (0, 0) near the player.
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();

        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(creature_guid);
        c.unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(CREATURE_QG_ENTRY);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        c.unit_mut().set_death_state(DeathState::Alive);
        c.unit_mut().set_max_health(5_000);
        c.unit_mut().set_health(5_000);
        c.unit_mut().set_faction(35);
        c.unit_mut()
            .set_npc_flags_like_cpp(wow_constants::unit::NPCFlags1::QUEST_GIVER.bits());
        c.set_ai_identity_runtime(
            CREATURE_QG_ENTRY,
            35,
            wow_constants::unit::NPCFlags1::QUEST_GIVER.bits(),
            0,
        );
        c.unit_mut().world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();

        let mut go = GameObject::new();
        go.world_mut().object_mut().create(go_guid);
        go.world_mut().object_mut().set_entry(GO_QG_ENTRY);
        go.world_mut().set_map(0, 0).unwrap();
        go.world_mut().relocate(Position::new(11.0, 11.0, 0.0, 0.0));
        go.set_go_state(wow_entities::GoState::Ready); // Start Ready (1); AcceptedQuest transitions to Active (0).
        go.world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
    }
    {
        let (entities, _hub) =
            wow_world_quest::QuestHandlerSessionHostLikeCpp::split_world_entities_mut(&mut session);
        entities
            .ensure_represented_gameobject_use_state_like_cpp(go_guid)
            .go_type = Some(wow_entities::GAMEOBJECT_TYPE_QUESTGIVER as u8);
    }

    let player_hp = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .data()
            .health
    };
    let creature_faction = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .with_creature_like_cpp(creature_guid, |c| c.unit().data().faction_template)
            .unwrap()
    };
    let go_state = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .data()
            .state
    };

    // 1. Negative: accepting unmatched quest QUEST_UNMATCHED fires NO SmartAI actions!
    send_accept_quest(&mut session, &catalogs, creature_guid, QUEST_UNMATCHED).await;
    assert_eq!(player_hp(&manager), 1_000);
    assert_eq!(creature_faction(&manager), 35);

    // 2. Creature OnQuestAccept (QUEST_CREATURE_MATCH):
    // Fires SetFaction(111) + Cast(SPELL_CREATURE_ACCEPT_HEAL +111 HP -> 1111) + SMSG_SPELL_GO.
    let _ = drain_opcodes(&send_rx);
    send_accept_quest(&mut session, &catalogs, creature_guid, QUEST_CREATURE_MATCH).await;
    assert_eq!(creature_faction(&manager), 111);
    assert_eq!(player_hp(&manager), 1_111);
    assert!(
        drain_opcodes(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16),
        "Creature OnQuestAccept SMART_ACTION_CAST must deliver SMSG_SPELL_GO"
    );

    // 3. Creature OnQuestReward (QUEST_CREATURE_MATCH):
    // Mark quest COMPLETE then submit CMSG_QUEST_GIVER_CHOOSE_REWARD -> SetFaction(222) + Heal(+222 -> 1333).
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.gameplay_state_mut()
            .quests
            .status_mut_like_cpp(QUEST_CREATURE_MATCH)
            .unwrap()
            .status = QUEST_STATUS_COMPLETE_LIKE_CPP;
    }
    let _ = drain_opcodes(&send_rx);
    send_choose_reward(
        &mut session,
        &catalogs,
        creature_guid,
        QUEST_CREATURE_MATCH,
        0,
    )
    .await;
    assert_eq!(creature_faction(&manager), 222);
    assert_eq!(player_hp(&manager), 1_333);
    assert!(
        drain_opcodes(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16),
        "Creature OnQuestReward SMART_ACTION_CAST must deliver SMSG_SPELL_GO"
    );

    // 4. GameObject OnQuestAccept (QUEST_GO_MATCH):
    // Fires SetGoState(0) + non-creature Cast(SPELL_GO_ACCEPT_HEAL +333 -> 1666) + SMSG_SPELL_GO!
    let _ = drain_opcodes(&send_rx);
    send_accept_quest(&mut session, &catalogs, go_guid, QUEST_GO_MATCH).await;
    assert_eq!(
        go_state(&manager),
        0,
        "GameObject OnQuestAccept must set GO state to 0"
    );
    assert_eq!(player_hp(&manager), 1_666);
    assert!(
        drain_opcodes(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16),
        "GameObject OnQuestAccept SMART_ACTION_CAST must deliver SMSG_SPELL_GO"
    );

    // 5. GameObject OnQuestReward (QUEST_GO_MATCH):
    // Mark quest COMPLETE then submit CMSG_QUEST_GIVER_CHOOSE_REWARD -> SetGoState(1) + Heal(+444 -> 2110).
    {
        let mut mgr = manager.lock().unwrap();
        let p = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.gameplay_state_mut()
            .quests
            .status_mut_like_cpp(QUEST_GO_MATCH)
            .unwrap()
            .status = QUEST_STATUS_COMPLETE_LIKE_CPP;
    }
    let _ = drain_opcodes(&send_rx);
    send_choose_reward(&mut session, &catalogs, go_guid, QUEST_GO_MATCH, 0).await;
    assert_eq!(
        go_state(&manager),
        1,
        "GameObject OnQuestReward must restore GO state to 1"
    );
    assert_eq!(player_hp(&manager), 2_110);
    assert!(
        drain_opcodes(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16),
        "GameObject OnQuestReward SMART_ACTION_CAST must deliver SMSG_SPELL_GO"
    );
}
