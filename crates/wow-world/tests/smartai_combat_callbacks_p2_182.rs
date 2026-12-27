// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.182 integration tests:
//! 1. Live `SmartAI::SpellHit` & `SmartGameObjectAI::SpellHit` (`SMART_EVENT_SPELLHIT = 8`)
//!    via direct-damage (`creature_damage.rs`), non-damage/GO (`execution.rs`), school-mask
//!    filtering, miss/deflect suppression, cooldown suppression, and no double-fire.
//! 2. Live `SmartAI::HealReceived` (`SMART_EVENT_RECEIVE_HEAL = 53`) via direct heals
//!    (`healing.rs`, unclamped post-absorb `HealInfo::GetHeal()`) and periodic HoT ticks
//!    (`periodic_tick_and_dispel.rs`), enforcing strict `[min, max]` bounds and cooldown.
//! 3. Live `SmartAI::KilledUnit` (`SMART_EVENT_KILL = 5`) on native player death
//!    (`player_death.rs`) and creature melee kill (`run_admitted_creature_smart_scripts_like_cpp`),
//!    plus `SmartAI::SpellHitTarget` (`SMART_EVENT_SPELLHIT_TARGET = 31`) and
//!    `SMART_EVENT_FLAG_WHILE_CHARMED` enforcement.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType, smart_event_flags,
};
use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::spell::aura_types::{
    SPELL_AURA_DEFLECT_SPELLS, SPELL_AURA_DUMMY, SPELL_AURA_PERIODIC_HEAL,
};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_HEAL, SPELL_EFFECT_SCHOOL_DAMAGE,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, ServersideSpellStoreLikeCpp,
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellClassOptionsStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, GameObject, GoState, MapObjectRecord, Player,
    PlayerDeathOperationContext, SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP,
};
use wow_map::MapManager;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureTextCatalogsLikeCpp, WorldSession};
use wow_world_application::apply_player_damage_with_native_death_like_cpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, live_creature_text_catalogs_like_cpp,
    register_live_creature_text_catalogs_like_cpp, run_admitted_creature_smart_scripts_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::creature_aggro_contracts::{
    CreatureSmartKillEventLikeCpp, CreatureSmartSpellHitTargetEventLikeCpp,
};
use wow_world_spell::{
    execute_server_triggered_spell_like_cpp,
    execute_spell_with_visual_and_target_data_and_generator_like_cpp,
    set_player_aura_authority_complete_like_cpp, tick_periodic_auras_like_cpp,
};

const CREATURE_FIRE_HIT_ENTRY: u32 = 92_301;
const CREATURE_DUMMY_HIT_ENTRY: u32 = 92_302;
const GO_SPELL_HIT_ENTRY: u32 = 92_303;
const CREATURE_HEAL_ENTRY: u32 = 92_304;
const CREATURE_KILLER_PLAYER_ENTRY: u32 = 92_305;
const CREATURE_KILLER_CREATURE_ENTRY: u32 = 92_306;
const CREATURE_VICTIM_ENTRY: u32 = 92_309;
const CREATURE_HIT_TARGET_ENTRY: u32 = 92_307;

const SPELL_FIRE_DMG: i32 = 92_311;
const SPELL_FROST_DMG: i32 = 92_312;
const SPELL_DUMMY_PING: i32 = 92_313;
const SPELL_DIRECT_HEAL_SMALL: i32 = 92_314;
const SPELL_DIRECT_HEAL_MATCH: i32 = 92_315;
const SPELL_HOT_MATCH: i32 = 92_316;
const SPELL_CREATURE_CAST_FIRE: i32 = 92_317;
const SPELL_DEFLECT_AURA: i32 = 92_318;
const SPELL_SMART_REACTION_HEAL: i32 = 92_320;
const SPELL_SMART_GO_HEAL: i32 = 92_321;
const SPELL_SMART_RECEIVE_HEAL_RESPONSE: i32 = 92_322;

const SCHOOL_FIRE: u8 = 0x04;
const SCHOOL_FROST: u8 = 0x10;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push(u16::from_le_bytes([raw[0], raw[1]]));
        }
    }
    out
}

fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura_type: i32,
    base_points: i32,
    period_ms: i32,
    implicit_target: i16,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura_type as i16,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura_period: period_ms,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 0.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: 0,
        effect_points_per_resource: 0.0,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: 0,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: [0, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [implicit_target, 0],
    }
}

fn misc_row(
    id: u32,
    spell_id: i32,
    school_mask: u8,
    duration_index: u16,
    attr7: u32,
) -> SpellMiscEntry {
    let mut attributes = [0i32; 15];
    attributes[7] = attr7 as i32;
    SpellMiscEntry {
        id,
        attributes,
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index,
        range_index: 0,
        school_mask,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: spell_id as u32,
    }
}

fn cat_row(id: u32, spell_id: i32, defense_type: i8) -> SpellCategoriesEntry {
    SpellCategoriesEntry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        category: 0,
        defense_type,
        dispel_type: 0,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    }
}

fn runtime_aura(slot: u8, spell_id: i32, caster_guid: ObjectGuid) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0b01,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    }
}

fn smart_row(
    entry: u32,
    source_type: SmartScriptType,
    event_id: u32,
    event_type: SmartEventType,
    event_params: [u32; 5],
    event_flags: u32,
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
        event_flags,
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

fn build_test_spell_stores() -> (
    Arc<SpellStore>,
    Arc<SpellMiscStore>,
    Arc<SpellDurationStore>,
) {
    let no_miss = wow_data::spell::attributes::SPELL_ATTR7_NO_ATTACK_MISS;
    let store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_FIRE_DMG as u32, 0),
        (SPELL_FROST_DMG as u32, 0),
        (SPELL_DUMMY_PING as u32, 0),
        (SPELL_DIRECT_HEAL_SMALL as u32, 0),
        (SPELL_DIRECT_HEAL_MATCH as u32, 0),
        (SPELL_HOT_MATCH as u32, 0),
        (SPELL_CREATURE_CAST_FIRE as u32, 0),
        (SPELL_DEFLECT_AURA as u32, 0),
        (SPELL_SMART_REACTION_HEAL as u32, 0),
        (SPELL_SMART_GO_HEAL as u32, 0),
        (SPELL_SMART_RECEIVE_HEAL_RESPONSE as u32, 0),
    ]);
    let misc_entries = vec![
        misc_row(1, SPELL_FIRE_DMG, SCHOOL_FIRE, 0, no_miss),
        misc_row(2, SPELL_FROST_DMG, SCHOOL_FROST, 0, no_miss),
        misc_row(3, SPELL_DUMMY_PING, 0x01, 1, 0),
        misc_row(4, SPELL_DIRECT_HEAL_SMALL, 0x02, 0, 0),
        misc_row(5, SPELL_DIRECT_HEAL_MATCH, 0x02, 0, 0),
        misc_row(6, SPELL_HOT_MATCH, 0x08, 1, 0),
        misc_row(7, SPELL_CREATURE_CAST_FIRE, SCHOOL_FIRE, 0, no_miss),
        misc_row(8, SPELL_DEFLECT_AURA, 0x01, 1, 0),
        misc_row(9, SPELL_SMART_REACTION_HEAL, 0x02, 0, 0),
        misc_row(10, SPELL_SMART_GO_HEAL, 0x02, 0, 0),
        misc_row(11, SPELL_SMART_RECEIVE_HEAL_RESPONSE, 0x02, 0, 0),
    ];
    let misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries.clone()));
    let duration_store = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 10_000,
        duration_per_level: 0,
        max_duration: 10_000,
    }]));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                cat_row(1, SPELL_FIRE_DMG, 1), // SPELL_DAMAGE_CLASS_MAGIC = 1
                cat_row(2, SPELL_FROST_DMG, 1),
            ]),
            SpellMiscStore::from_entries(misc_entries),
            SpellEffectDb2Store::from_entries([
                db2_eff(1, SPELL_FIRE_DMG, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 120, 0, 6),
                db2_eff(2, SPELL_FROST_DMG, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 120, 0, 6),
                db2_eff(
                    3,
                    SPELL_DUMMY_PING,
                    SPELL_EFFECT_APPLY_AURA,
                    SPELL_AURA_DUMMY,
                    0,
                    0,
                    0,
                ),
                db2_eff(4, SPELL_DIRECT_HEAL_SMALL, SPELL_EFFECT_HEAL, 0, 50, 0, 21),
                db2_eff(5, SPELL_DIRECT_HEAL_MATCH, SPELL_EFFECT_HEAL, 0, 250, 0, 21),
                db2_eff(
                    6,
                    SPELL_HOT_MATCH,
                    SPELL_EFFECT_APPLY_AURA,
                    SPELL_AURA_PERIODIC_HEAL,
                    200,
                    1_000,
                    21,
                ),
                db2_eff(
                    7,
                    SPELL_CREATURE_CAST_FIRE,
                    SPELL_EFFECT_SCHOOL_DAMAGE,
                    0,
                    50,
                    0,
                    6,
                ),
                db2_eff(
                    8,
                    SPELL_DEFLECT_AURA,
                    SPELL_EFFECT_APPLY_AURA,
                    SPELL_AURA_DEFLECT_SPELLS,
                    100,
                    0,
                    1,
                ),
                db2_eff(
                    9,
                    SPELL_SMART_REACTION_HEAL,
                    SPELL_EFFECT_HEAL,
                    0,
                    150,
                    0,
                    21,
                ),
                db2_eff(10, SPELL_SMART_GO_HEAL, SPELL_EFFECT_HEAL, 0, 180, 0, 21),
                db2_eff(
                    11,
                    SPELL_SMART_RECEIVE_HEAL_RESPONSE,
                    SPELL_EFFECT_HEAL,
                    0,
                    200,
                    0,
                    21,
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store, duration_store)
}

fn ensure_live_smart_catalogs() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        use SmartActionType as A;
        use SmartEventType as E;
        use SmartScriptType as S;
        use SmartTargetType as T;
        let smart_scripts = SmartScriptStore::from_rows(vec![
            smart_row(
                CREATURE_FIRE_HIT_ENTRY,
                S::Creature,
                0,
                E::SpellHit,
                [0, u32::from(SCHOOL_FIRE), 5_000, 5_000, 0],
                0,
                A::SetFaction,
                [111, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_FIRE_HIT_ENTRY,
                S::Creature,
                1,
                E::SpellHit,
                [0, u32::from(SCHOOL_FIRE), 5_000, 5_000, 0],
                0,
                A::Cast,
                [SPELL_SMART_REACTION_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                CREATURE_DUMMY_HIT_ENTRY,
                S::Creature,
                0,
                E::SpellHit,
                [SPELL_DUMMY_PING as u32, 0, 0, 0, 0],
                0,
                A::SetFaction,
                [222, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                GO_SPELL_HIT_ENTRY,
                S::GameObject,
                0,
                E::SpellHit,
                [SPELL_DUMMY_PING as u32, 0, 0, 0, 0],
                0,
                A::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                GO_SPELL_HIT_ENTRY,
                S::GameObject,
                1,
                E::SpellHit,
                [SPELL_DUMMY_PING as u32, 0, 0, 0, 0],
                0,
                A::Cast,
                [SPELL_SMART_GO_HEAL as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                CREATURE_HEAL_ENTRY,
                S::Creature,
                0,
                E::ReceiveHeal,
                [100, 500, 3_000, 3_000, 0],
                0,
                A::SetFaction,
                [111, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_HEAL_ENTRY,
                S::Creature,
                1,
                E::ReceiveHeal,
                [100, 500, 3_000, 3_000, 0],
                0,
                A::Cast,
                [SPELL_SMART_RECEIVE_HEAL_RESPONSE as u32, 0, 0, 0, 0, 0, 0],
                T::ActionInvoker,
            ),
            smart_row(
                CREATURE_KILLER_PLAYER_ENTRY,
                S::Creature,
                0,
                E::Kill,
                [0, 0, 1, 0, 0],
                0,
                A::SetFaction,
                [222, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_KILLER_CREATURE_ENTRY,
                S::Creature,
                0,
                E::Kill,
                [0, 0, 0, CREATURE_VICTIM_ENTRY, 0],
                0,
                A::SetFaction,
                [222, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_HIT_TARGET_ENTRY,
                S::Creature,
                0,
                E::SpellHitTarget,
                [
                    SPELL_CREATURE_CAST_FIRE as u32,
                    u32::from(SCHOOL_FIRE),
                    0,
                    0,
                    0,
                ],
                0,
                A::SetFaction,
                [111, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
            smart_row(
                CREATURE_HIT_TARGET_ENTRY,
                S::Creature,
                1,
                E::SpellHitTarget,
                [SPELL_FROST_DMG as u32, u32::from(SCHOOL_FROST), 0, 0, 0],
                smart_event_flags::WHILE_CHARMED,
                A::SetFaction,
                [222, 0, 0, 0, 0, 0, 0],
                T::Self_,
            ),
        ]);

        let (spell_store, _, duration_store) = build_test_spell_stores();
        let mut catalogs = CreatureTextCatalogsLikeCpp::default();
        catalogs.smart_scripts = Arc::new(smart_scripts);
        catalogs.spell_store = Some(spell_store);
        catalogs.spell_duration_store = Some(duration_store);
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
    Arc<Mutex<MapManager>>,
    Arc<PlayerRegistry>,
) {
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let mut session = WorldSession::new(
        account_id,
        format!("P2182Tester{account_id}"),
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
        player.unit_mut().set_class(8);
        player.unit_mut().set_race(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_faction(1);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(1_000);
        let mut spell_rt = wow_entities::PlayerSpellRuntimeState::default();
        spell_rt.set_rows_complete_like_cpp(true);
        player.replace_spell_runtime_like_cpp(spell_rt);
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
        8,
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

    let (spell_store, misc_store, duration_store) = build_test_spell_stores();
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
    set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_spell_store(spell_store);
    session.set_spell_misc_store(misc_store);
    session.set_spell_duration_store(duration_store);
    wow_world::session::install_serverside_spell_catalog(
        &mut session,
        Arc::new(ServersideSpellStoreLikeCpp::default()),
    );
    session.set_difficulty_store(Arc::new(DifficultyStore::from_ids([])));
    session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
    session.set_quest_store(Arc::new(wow_data::quest::QuestStore::default()));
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
        FactionTemplateEntry {
            id: 14,
            faction: 14,
            flags: 0,
            faction_group: 4,
            friend_group: 0,
            enemy_group: 2,
            enemies: [0; 8],
            friend: [0; 8],
        },
        FactionTemplateEntry {
            id: 35,
            faction: 35,
            flags: 0,
            faction_group: 1,
            friend_group: 7,
            enemy_group: 0,
            enemies: [0; 8],
            friend: [0; 8],
        },
    ])));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));

    (session, send_rx, manager, registry)
}

fn spawn_creature(
    manager: &Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    entry: u32,
    faction: u32,
    max_hp: u64,
    cur_hp: u64,
) {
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
    creature.unit_mut().set_level(80);
    creature.unit_mut().set_max_health(max_hp);
    creature.unit_mut().set_health(cur_hp);
    creature.unit_mut().set_faction(faction);
    creature.set_ai_identity_runtime(entry, faction, 0, 0);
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

fn player_hp(manager: &Arc<Mutex<MapManager>>, guid: ObjectGuid) -> u64 {
    manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(guid)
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

fn empty_phases() -> AdmittedCreatureCombatPhasesOutcomeLikeCpp {
    AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: 0,
        admitted_creatures: Vec::new(),
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: Vec::new(),
        aggro_committed_stops: Vec::new(),
        spell_phase_executed: false,
        spell: Default::default(),
        melee: Default::default(),
    }
}

fn creature_guid(entry: u32, low: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, entry, low)
}

async fn cast_target(
    session: &mut WorldSession,
    item_gen: &ObjectGuidGenerator,
    spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    target: ObjectGuid,
    flags: u32,
) {
    execute_spell_with_visual_and_target_data_and_generator_like_cpp(
        session,
        item_gen,
        spawn_catalogs,
        spell_id,
        target,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData {
            flags,
            unit: target,
            ..SpellTargetData::default()
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn p2_182_spell_hit_on_creature_and_gameobject_filters_school_miss_and_cooldown() {
    ensure_live_smart_catalogs();

    let player_guid = ObjectGuid::create_player(1, 92_301);
    let c_fire = creature_guid(CREATURE_FIRE_HIT_ENTRY, 1);
    let c_frost = creature_guid(CREATURE_FIRE_HIT_ENTRY, 2);
    let c_deflect = creature_guid(CREATURE_FIRE_HIT_ENTRY, 3);
    let c_dummy = creature_guid(CREATURE_DUMMY_HIT_ENTRY, 4);
    let go_hit =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, GO_SPELL_HIT_ENTRY, 5);

    let (mut session, send_rx, manager, _registry) = setup_session(
        92_301,
        player_guid,
        &[c_fire, c_frost, c_deflect, c_dummy, go_hit],
    );
    for g in [c_fire, c_frost, c_deflect] {
        spawn_creature(&manager, g, CREATURE_FIRE_HIT_ENTRY, 14, 5_000, 5_000);
    }
    spawn_creature(
        &manager,
        c_dummy,
        CREATURE_DUMMY_HIT_ENTRY,
        35,
        5_000,
        5_000,
    );
    spawn_gameobject(&manager, go_hit, GO_SPELL_HIT_ENTRY);

    // Give c_deflect 100% SPELL_AURA_DEFLECT_SPELLS facing player so Fire spell deflects.
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(c_deflect, |c| {
                c.unit_mut().world_mut().relocate(Position::new(
                    11.0,
                    10.0,
                    0.0,
                    std::f32::consts::PI,
                ));
                c.unit_mut()
                    .subsystems_mut()
                    .auras
                    .insert_runtime_application_like_cpp(runtime_aura(
                        0,
                        SPELL_DEFLECT_AURA,
                        c_deflect,
                    ));
            });
    }

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    // 1. Direct-damage Fire spell hits c_fire -> fires SmartAI SpellHit ONCE (faction 111, +150 HP).
    cast_target(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_FIRE_DMG,
        c_fire,
        0x2,
    )
    .await;
    let opcodes = drain_opcodes(&send_rx);
    assert!(opcodes.contains(&(ServerOpcodes::SpellGo as u16)));
    assert_eq!(creature_faction(&manager, c_fire), 111);
    assert_eq!(
        player_hp(&manager, player_guid),
        1_150,
        "direct-damage SpellHit must fire once (not double-fire in execution.rs)"
    );

    // 2. Immediate repeat Fire hit on c_fire is suppressed by 5000ms cooldown.
    cast_target(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_FIRE_DMG,
        c_fire,
        0x2,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(player_hp(&manager, player_guid), 1_150);

    // 3. Frost spell (0x10) hitting c_frost does NOT match Fire filter (0x04).
    cast_target(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_FROST_DMG,
        c_frost,
        0x2,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(creature_faction(&manager, c_frost), 14);
    assert_eq!(player_hp(&manager, player_guid), 1_150);

    // 4. Deflected Fire spell on c_deflect must NOT fire SpellHit.
    cast_target(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_FIRE_DMG,
        c_deflect,
        0x2,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(creature_faction(&manager, c_deflect), 14);
    assert_eq!(player_hp(&manager, player_guid), 1_150);

    // 5. Non-damage spell hitting c_dummy fires SmartAI SpellHit -> faction 222.
    cast_target(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_DUMMY_PING,
        c_dummy,
        0x2,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(creature_faction(&manager, c_dummy), 222);

    // 6. Non-damage spell cast on GameObject go_hit fires SmartGameObjectAI::SpellHit -> Active + +180 HP.
    cast_target(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_DUMMY_PING,
        go_hit,
        0x800,
    )
    .await;
    let _ = drain_opcodes(&send_rx);
    assert_eq!(go_state_raw(&manager, go_hit), 0);
    assert_eq!(player_hp(&manager, player_guid), 1_330);
}

#[tokio::test]
async fn p2_182_receive_heal_direct_and_periodic_enforce_bounds_and_cooldown() {
    ensure_live_smart_catalogs();

    let player_guid = ObjectGuid::create_player(1, 92_302);
    let c_direct =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, CREATURE_HEAL_ENTRY, 11);
    let c_hot =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, CREATURE_HEAL_ENTRY, 12);

    let (mut session, send_rx, manager, _registry) =
        setup_session(92_302, player_guid, &[c_direct, c_hot]);
    // Spawn c_direct at FULL HP (5000/5000) to prove C++ unclamped HealInfo::GetHeal() parity!
    spawn_creature(&manager, c_direct, CREATURE_HEAL_ENTRY, 35, 5_000, 5_000);
    spawn_creature(&manager, c_hot, CREATURE_HEAL_ENTRY, 35, 5_000, 4_000);

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    // 1. Heal 50 (below min 100) must NOT trigger ReceiveHeal [100..500].
    execute_spell_with_visual_and_target_data_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_DIRECT_HEAL_SMALL,
        c_direct,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData {
            flags: 0x2,
            unit: c_direct,
            ..SpellTargetData::default()
        },
    )
    .await
    .unwrap();
    let _ = drain_opcodes(&send_rx);
    assert_eq!(creature_faction(&manager, c_direct), 35);
    assert_eq!(player_hp(&manager, player_guid), 1_000);

    // 2. Heal 250 (within [100..500], even at full HP) triggers ReceiveHeal -> faction 111 + +200 HP!
    execute_spell_with_visual_and_target_data_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_DIRECT_HEAL_MATCH,
        c_direct,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData {
            flags: 0x2,
            unit: c_direct,
            ..SpellTargetData::default()
        },
    )
    .await
    .unwrap();
    let _ = drain_opcodes(&send_rx);
    assert_eq!(creature_faction(&manager, c_direct), 111);
    assert_eq!(player_hp(&manager, player_guid), 1_200);

    // 3. Immediate second 250 heal is suppressed by 3000ms cooldown.
    execute_spell_with_visual_and_target_data_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_DIRECT_HEAL_MATCH,
        c_direct,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        SpellTargetData {
            flags: 0x2,
            unit: c_direct,
            ..SpellTargetData::default()
        },
    )
    .await
    .unwrap();
    let _ = drain_opcodes(&send_rx);
    assert_eq!(player_hp(&manager, player_guid), 1_200);

    // 4. Live cast + periodic HoT tick (200/tick) on c_hot fires ReceiveHeal!
    execute_server_triggered_spell_like_cpp(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        SPELL_HOT_MATCH,
        c_hot,
        SpellCastMetadata {
            cast_flags: 1,
            trigger_cast_flags_like_cpp: TRIGGERED_FULL_MASK_LIKE_CPP,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawn_catalogs).await;
    assert_eq!(creature_faction(&manager, c_hot), 111);
    assert_eq!(player_hp(&manager, player_guid), 1_400);
}

#[tokio::test]
async fn p2_182_on_kill_and_spell_hit_target_and_charmed_gate_like_cpp() {
    ensure_live_smart_catalogs();

    let player_guid = ObjectGuid::create_player(1, 92_303);
    let c_killer_p = creature_guid(CREATURE_KILLER_PLAYER_ENTRY, 21);
    let c_killer_c = creature_guid(CREATURE_KILLER_CREATURE_ENTRY, 22);
    let c_victim = creature_guid(CREATURE_VICTIM_ENTRY, 23);
    let c_caster_normal = creature_guid(CREATURE_HIT_TARGET_ENTRY, 24);
    let c_caster_charmed = creature_guid(CREATURE_HIT_TARGET_ENTRY, 25);

    let (mut session, _send_rx, manager, registry) = setup_session(
        92_303,
        player_guid,
        &[
            c_killer_p,
            c_killer_c,
            c_victim,
            c_caster_normal,
            c_caster_charmed,
        ],
    );
    spawn_creature(
        &manager,
        c_killer_p,
        CREATURE_KILLER_PLAYER_ENTRY,
        14,
        5_000,
        5_000,
    );
    spawn_creature(
        &manager,
        c_killer_c,
        CREATURE_KILLER_CREATURE_ENTRY,
        14,
        5_000,
        5_000,
    );
    spawn_creature(&manager, c_victim, CREATURE_VICTIM_ENTRY, 35, 5_000, 0);
    spawn_creature(
        &manager,
        c_caster_normal,
        CREATURE_HIT_TARGET_ENTRY,
        14,
        5_000,
        5_000,
    );
    spawn_creature(
        &manager,
        c_caster_charmed,
        CREATURE_HIT_TARGET_ENTRY,
        14,
        5_000,
        5_000,
    );

    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(c_caster_charmed, |c| {
                c.unit_mut().subsystems_mut().control.charmer_guid = Some(player_guid);
            });
    }

    // 1. Native player death killed by c_killer_p fires SMART_EVENT_KILL(playerOnly=1) -> faction 222.
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let _ = apply_player_damage_with_native_death_like_cpp(
        &mut session,
        10_000,
        PlayerDeathOperationContext::new(c_killer_p, false),
        &spawn_catalogs,
        &item_gen,
    )
    .await
    .unwrap();
    assert_eq!(
        creature_faction(&manager, c_killer_p),
        222,
        "Creature killing a player must fire SMART_EVENT_KILL (playerOnly=1)"
    );

    // 2. Tick-level creature kill + SpellHitTarget (normal vs charmed).
    let mut phases = empty_phases();
    phases
        .melee
        .creature_kills
        .push(CreatureSmartKillEventLikeCpp {
            map_id: 0,
            instance_id: 0,
            killer_guid: c_killer_c,
            victim_guid: c_victim,
            victim_entry: CREATURE_VICTIM_ENTRY,
        });
    phases
        .spell
        .spell_hit_targets
        .push(CreatureSmartSpellHitTargetEventLikeCpp {
            map_id: 0,
            instance_id: 0,
            caster_guid: c_caster_normal,
            target_guid: player_guid,
            spell_id: SPELL_CREATURE_CAST_FIRE as u32,
            school_mask: u32::from(SCHOOL_FIRE),
        });
    phases
        .spell
        .spell_hit_targets
        .push(CreatureSmartSpellHitTargetEventLikeCpp {
            map_id: 0,
            instance_id: 0,
            caster_guid: c_caster_charmed,
            target_guid: player_guid,
            spell_id: SPELL_CREATURE_CAST_FIRE as u32,
            school_mask: u32::from(SCHOOL_FIRE),
        });
    let catalogs = live_creature_text_catalogs_like_cpp().expect("catalogs registered");
    let tick1 = run_admitted_creature_smart_scripts_like_cpp(
        &phases,
        catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(tick1.events_processed, 2);
    assert_eq!(creature_faction(&manager, c_killer_c), 222);
    assert_eq!(creature_faction(&manager, c_caster_normal), 111);
    assert_eq!(
        creature_faction(&manager, c_caster_charmed),
        14,
        "charmed creature must skip SpellHitTarget without SMART_EVENT_FLAG_WHILE_CHARMED"
    );

    let mut phases2 = empty_phases();
    phases2
        .spell
        .spell_hit_targets
        .push(CreatureSmartSpellHitTargetEventLikeCpp {
            map_id: 0,
            instance_id: 0,
            caster_guid: c_caster_charmed,
            target_guid: player_guid,
            spell_id: SPELL_FROST_DMG as u32,
            school_mask: u32::from(SCHOOL_FROST),
        });
    let tick2 = run_admitted_creature_smart_scripts_like_cpp(
        &phases2,
        catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(tick2.events_processed, 1);
    assert_eq!(
        creature_faction(&manager, c_caster_charmed),
        222,
        "charmed creature must execute SpellHitTarget marked SMART_EVENT_FLAG_WHILE_CHARMED"
    );
}
