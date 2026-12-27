// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.141 end-to-end integration tests:
//! 1. Live Batch 5–7 deferred spell signal consumers (`EnableBattlePets`, `HealBattlePetsPct`,
//!    `ApplyEnchantIllusion`, `CastActionButton` with `MiscValueB` + `SPELL_ATTR7_CAN_BE_MULTI_CAST`
//!    + cooldown gate, `SummonRafFriend`, `PlayScene`, `PlaySceneScriptPackage`, `JumpCharge`,
//!    and bounded re-queue of `UnlockGuildVaultTab`).
//! 2. Mixed explicit + generic multi-effect `SPELL_EFFECT_APPLY_AURA`
//!    (`SPELL_AURA_MOD_INCREASE_SPEED` + `SPELL_AURA_PLAY_SCENE`) with `SmartScene` phase mutation
//!    via plumbed `phase_store`, deferred visibility refresh, and full speed + `CancelScene`
//!    cleanup on `CMSG_CANCEL_AURA`.
//! 3. SmartAI `SMART_ACTION_SET_INGAME_PHASE_ID` post-phase dirty-visibility marking and coalesced
//!    `RefreshVisibleWorldCreaturesLikeCpp` delivery.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::{ClientOpcodes, ItemModifier, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::phase::PHASE_ENTRY_FLAG_PERSONAL;
use wow_data::spell::aura_types::{SPELL_AURA_MOD_INCREASE_SPEED, SPELL_AURA_PLAY_SCENE};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_APPLY_ENCHANT_ILLUSION, SPELL_EFFECT_CAST_BUTTON,
    SPELL_EFFECT_ENABLE_BATTLE_PETS, SPELL_EFFECT_HEAL_BATTLEPET_PCT, SPELL_EFFECT_JUMP_CHARGE,
    SPELL_EFFECT_PLAY_SCENE, SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE,
    SPELL_EFFECT_SUMMON_RAF_FRIEND, SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    BattlePetBreedQualityEntry, BattlePetBreedQualityStore, BattlePetBreedStateEntry,
    BattlePetBreedStateStore, BattlePetSpeciesEntry, BattlePetSpeciesStateEntry,
    BattlePetSpeciesStateStore, BattlePetSpeciesStore, BattlePetXpGameTableLikeCpp, Db2IdStore,
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, PhaseEntry, PhaseGroupStore, PhaseStore,
    SceneTemplateRowLikeCpp, SceneTemplateStoreLikeCpp, ScriptNameInternerLikeCpp,
    SpellCategoryStore, SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    Creature, Item, MapObjectRecord, Player, PlayerActionButtonRecord, SpellCastMetadata,
};
use wow_map::{MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_persistence::{
    BattlePetAccountPersistencePortLikeCpp, BattlePetAddRequestKeyLikeCpp,
    BattlePetPersistenceErrorLikeCpp, BattlePetProcessLeaseLikeCpp, DurableBattlePetAddLikeCpp,
    DurableBattlePetAddReceiptLikeCpp, DurableBattlePetRowLikeCpp, DurableBattlePetSlotLikeCpp,
    LoadedBattlePetAccountLikeCpp, PersistBattlePetAddOutcomeLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world::BattlePetAccountRegistryLikeCpp;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureAggroConfigLikeCpp, CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp,
    WorldSession,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{
    CreatureAttackStartLikeCppCommand, DurableCreatureRuntimeCommandsLikeCpp, SessionCommand,
};
use wow_world_core::session::{
    SessionHubHostLikeCpp, SessionState, global_scene_script_registry_like_cpp,
};
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, run_admitted_creature_smart_scripts_like_cpp,
};
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    take_and_classify_spell_batch_signals_like_cpp,
    try_cast_server_normal_player_spell_with_generator_like_cpp,
};

static SCENE_SCRIPT_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn eff(
    index: u32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    m2: i32,
    trig: i32,
) -> SpellEffectInfo {
    SpellEffectInfo {
        effect_index: index,
        effect,
        effect_aura: aura,
        effect_base_points: bp,
        effect_misc_value_1: m1,
        effect_misc_value_2: m2,
        effect_trigger_spell: trig,
        ..Default::default()
    }
}

fn build_hydrated_spell_store(
    specs: Vec<(i32, [i32; 15], Vec<SpellEffectInfo>)>,
) -> Arc<wow_data::SpellStore> {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _, _)| (*id as u32, 0u8)),
    );
    let (mut categories, mut miscs, mut db2_effects) = (Vec::new(), Vec::new(), Vec::new());
    let mut next_eff_id = 1u32;

    for (idx, (spell_id, attrs, effects)) in specs.into_iter().enumerate() {
        for e in &effects {
            db2_effects.push(SpellEffectDb2Entry {
                id: next_eff_id,
                spell_id: spell_id as u32,
                difficulty_id: 0,
                effect_index: e.effect_index as i32,
                effect: e.effect,
                effect_aura: e.effect_aura as i16,
                effect_aura_period: 0,
                effect_attributes: 0,
                effect_amplitude: 0.0,
                effect_bonus_coefficient: 0.0,
                effect_chain_amplitude: 1.0,
                effect_chain_targets: 0,
                effect_item_type: 0,
                effect_mechanic: 0,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: e.effect_trigger_spell,
                bonus_coefficient_from_ap: 0.0,
                pvp_multiplier: 1.0,
                coefficient: 0.0,
                variance: 0.0,
                resource_coefficient: 0.0,
                group_size_base_points_coefficient: 0.0,
                effect_base_points: e.effect_base_points,
                effect_die_sides: 0,
                effect_misc_value: [e.effect_misc_value_1, e.effect_misc_value_2],
                effect_radius_index: [0; 2],
                effect_spell_class_mask: [0; 4],
                implicit_target: [1, 0],
            });
            next_eff_id += 1;
        }
        categories.push(SpellCategoriesEntry {
            id: (idx + 1) as u32,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        miscs.push(SpellMiscEntry {
            id: (idx + 1) as u32,
            attributes: attrs,
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: 1,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: spell_id as u32,
        });
        let first = effects.first().cloned().unwrap_or_default();
        store.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: first.effect,
                effect_base_points: first.effect_base_points,
                effect_bonus_coefficient: 0.0,
                aura_type: (first.effect_aura != 0).then_some(first.effect_aura),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects,
            },
        );
    }

    Arc::new(
        store.hydrate_effective_core_db2_like_cpp(EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        )),
    )
}

struct FakeBattlePetLease {
    held: Arc<AtomicBool>,
    fence: u64,
}
impl Drop for FakeBattlePetLease {
    fn drop(&mut self) {
        self.held.store(false, Ordering::Release);
    }
}
impl BattlePetProcessLeaseLikeCpp for FakeBattlePetLease {
    fn fence_like_cpp(&self) -> u64 {
        self.fence
    }
    fn is_valid_like_cpp(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }
}

struct FakeBattlePetPersistence {
    held: Arc<AtomicBool>,
    fence: AtomicU64,
    next_guid: AtomicU64,
    pets: Mutex<Vec<DurableBattlePetRowLikeCpp>>,
    slots: Mutex<Vec<DurableBattlePetSlotLikeCpp>>,
}
impl FakeBattlePetPersistence {
    fn new(pets: Vec<DurableBattlePetRowLikeCpp>, slots: Vec<DurableBattlePetSlotLikeCpp>) -> Self {
        Self {
            held: Arc::new(AtomicBool::new(false)),
            fence: AtomicU64::new(0),
            next_guid: AtomicU64::new(100),
            pets: Mutex::new(pets),
            slots: Mutex::new(slots),
        }
    }
}
impl BattlePetAccountPersistencePortLikeCpp for FakeBattlePetPersistence {
    fn try_acquire_process_lease<'a>(
        &'a self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<Option<Box<dyn BattlePetProcessLeaseLikeCpp>>, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move {
            Ok(self
                .held
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
                .then(|| {
                    let fence = self.fence.fetch_add(1, Ordering::AcqRel) + 1;
                    Box::new(FakeBattlePetLease {
                        held: Arc::clone(&self.held),
                        fence,
                    }) as Box<dyn BattlePetProcessLeaseLikeCpp>
                }))
        })
    }
    fn load_account<'a>(
        &'a self,
        _account_id: u32,
        _realm_id: u16,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<LoadedBattlePetAccountLikeCpp, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move {
            Ok(LoadedBattlePetAccountLikeCpp {
                pets: self.pets.lock().unwrap().clone(),
                slots: self.slots.lock().unwrap().clone(),
            })
        })
    }
    fn allocate_guid_counter_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move { Ok(self.next_guid.fetch_add(1, Ordering::AcqRel)) })
    }
    fn insert_pet_idempotently<'a>(
        &'a self,
        request: DurableBattlePetAddLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<PersistBattlePetAddOutcomeLikeCpp, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move {
            self.pets.lock().unwrap().push(request.pet);
            Ok(PersistBattlePetAddOutcomeLikeCpp::Inserted)
        })
    }
    fn lookup_add_request<'a>(
        &'a self,
        _account_id: u32,
        _request_key: BattlePetAddRequestKeyLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<Option<DurableBattlePetAddReceiptLikeCpp>, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move { Ok(None) })
    }
    fn update_pet<'a>(
        &'a self,
        _account_id: u32,
        _fence: u64,
        pet: DurableBattlePetRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, Result<(), BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move {
            if let Some(existing) = self
                .pets
                .lock()
                .unwrap()
                .iter_mut()
                .find(|p| p.guid_counter == pet.guid_counter)
            {
                *existing = pet;
            }
            Ok(())
        })
    }
    fn delete_pet<'a>(
        &'a self,
        _account_id: u32,
        _fence: u64,
        pet_guid_counter: u64,
        _slots: Vec<DurableBattlePetSlotLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'a, Result<(), BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move {
            self.pets
                .lock()
                .unwrap()
                .retain(|p| p.guid_counter != pet_guid_counter);
            Ok(())
        })
    }
    fn replace_slots<'a>(
        &'a self,
        _account_id: u32,
        _fence: u64,
        slots: Vec<DurableBattlePetSlotLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'a, Result<(), BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move {
            *self.slots.lock().unwrap() = slots;
            Ok(())
        })
    }
}

fn register_in_registry(
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    handle: PlayerHandle,
    name: &str,
    pos: Position,
) -> (flume::Receiver<Vec<u8>>, flume::Receiver<SessionCommand>) {
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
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
    (send_rx, cmd_rx)
}

fn setup_session(
    account_id: u32,
    player_guid: ObjectGuid,
    spell_store: Arc<wow_data::SpellStore>,
    pos: Position,
) -> (
    WorldSession,
    Arc<Mutex<MapManager>>,
    PlayerHandle,
    flume::Receiver<Vec<u8>>,
) {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        account_id,
        format!("P2141_{account_id}"),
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
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    }
    session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
    session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
    wow_world::session::install_serverside_spell_catalog(
        &mut session,
        Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
    );
    session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
        ..Default::default()
    });
    session.set_state(SessionState::LoggedIn);
    (session, manager, handle, srx)
}

fn mk_scene_row(
    scene_id: i64,
    id: u32,
    ev: SmartEventType,
    act: SmartActionType,
    p0: u32,
    p1: u32,
) -> SmartScriptHolder {
    SmartScriptHolder::from_raw_columns(
        scene_id,
        SmartScriptType::Scene as u8,
        id,
        0,
        Vec::new(),
        ev as u8,
        0,
        100,
        0,
        [0; 5],
        String::new(),
        act as u8,
        [p0, p1, 0, 0, 0, 0, 0],
        7,
        [0; 4],
        0.0,
        0.0,
        0.0,
        0.0,
    )
    .unwrap()
}

#[tokio::test]
async fn p2_141_deferred_spell_batch_signals_execute_end_to_end() {
    let _guard = SCENE_SCRIPT_TEST_LOCK.lock().await;
    const SPELL_ENABLE_BP: i32 = 141_001;
    const SPELL_HEAL_BP: i32 = 141_002;
    const SPELL_ILLUSION: i32 = 141_003;
    const SPELL_CAST_BTNS: i32 = 141_004;
    const SPELL_BTN_OK: i32 = 141_005;
    const SPELL_BTN_NO_ATTR: i32 = 141_006;
    const SPELL_BTN_ON_CD: i32 = 141_007;
    const SPELL_RAF_CALL: i32 = 141_008;
    const SPELL_RAF_TRIG: i32 = 141_009;
    const SPELL_PLAY_SCENE: i32 = 141_010;
    const SPELL_PLAY_PKG: i32 = 141_011;
    const SPELL_JUMP_CHARGE: i32 = 141_012;
    const SPELL_GUILD_TAB: i32 = 141_013;

    let mut multi_cast = [0i32; 15];
    multi_cast[7] = 0x0000_0020; // SPELL_ATTR7_CAN_BE_MULTI_CAST

    let spell_store = build_hydrated_spell_store(vec![
        (
            SPELL_ENABLE_BP,
            [0; 15],
            vec![eff(0, SPELL_EFFECT_ENABLE_BATTLE_PETS, 0, 0, 0, 0, 0)],
        ),
        (
            SPELL_HEAL_BP,
            [0; 15],
            vec![eff(0, SPELL_EFFECT_HEAL_BATTLEPET_PCT, 0, 50, 0, 0, 0)],
        ),
        (
            SPELL_ILLUSION,
            [0; 15],
            vec![eff(
                0,
                SPELL_EFFECT_APPLY_ENCHANT_ILLUSION,
                0,
                0,
                5_384,
                0,
                0,
            )],
        ),
        (
            SPELL_CAST_BTNS,
            [0; 15],
            vec![eff(0, SPELL_EFFECT_CAST_BUTTON, 0, 0, 0, 3, 0)],
        ),
        (
            SPELL_BTN_OK,
            multi_cast,
            vec![eff(
                0,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_INCREASE_SPEED,
                10,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_BTN_NO_ATTR,
            [0; 15],
            vec![eff(
                0,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_INCREASE_SPEED,
                20,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_BTN_ON_CD,
            multi_cast,
            vec![eff(
                0,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_INCREASE_SPEED,
                30,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_RAF_CALL,
            [0; 15],
            vec![eff(
                0,
                SPELL_EFFECT_SUMMON_RAF_FRIEND,
                0,
                0,
                0,
                0,
                SPELL_RAF_TRIG,
            )],
        ),
        (
            SPELL_RAF_TRIG,
            [0; 15],
            vec![eff(
                0,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_INCREASE_SPEED,
                15,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_PLAY_SCENE,
            [0; 15],
            vec![eff(0, SPELL_EFFECT_PLAY_SCENE, 0, 0, 1_411, 0, 0)],
        ),
        (
            SPELL_PLAY_PKG,
            [0; 15],
            vec![eff(
                0,
                SPELL_EFFECT_PLAY_SCENE_SCRIPT_PACKAGE,
                0,
                0,
                9_412,
                0,
                0,
            )],
        ),
        (
            SPELL_JUMP_CHARGE,
            [0; 15],
            vec![eff(0, SPELL_EFFECT_JUMP_CHARGE, 0, 0, 30, 0, 0)],
        ),
        (
            SPELL_GUILD_TAB,
            [0; 15],
            vec![eff(0, SPELL_EFFECT_UNLOCK_GUILD_VAULT_TAB, 0, 2, 0, 0, 0)],
        ),
    ]);

    let p_guid = ObjectGuid::create_player(1, 14_101);
    let (mut session, manager, handle, srx) = setup_session(
        14_101,
        p_guid,
        spell_store,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );

    let persistence = Arc::new(FakeBattlePetPersistence::new(
        vec![DurableBattlePetRowLikeCpp {
            guid_counter: 501,
            species: 40,
            breed: 3,
            display_id: 100,
            level: 1,
            exp: 0,
            health: 20,
            quality: 1,
            flags: 0,
            name: String::new(),
            name_timestamp: 0,
            owner_guid_counter: None,
            declined_names: None,
        }],
        (0..3)
            .map(|index| DurableBattlePetSlotLikeCpp {
                index,
                pet_guid_counter: None,
                locked: true,
            })
            .collect(),
    ));
    let bp_registry = Arc::new(
        BattlePetAccountRegistryLikeCpp::new_with_persistence_like_cpp(
            Arc::clone(&persistence) as _,
            Arc::new(BattlePetSpeciesStore::from_entries([
                BattlePetSpeciesEntry {
                    id: 40,
                    description: String::new(),
                    source_text: String::new(),
                    creature_id: 100,
                    summon_spell_id: 0,
                    icon_file_data_id: 0,
                    pet_type_enum: 0,
                    flags: 0,
                    source_type_enum: 0,
                    card_ui_model_scene_id: 0,
                    loadout_ui_model_scene_id: 0,
                },
            ])),
            Arc::new(BattlePetBreedQualityStore::from_entries([
                BattlePetBreedQualityEntry {
                    id: 1,
                    state_multiplier: 1.0,
                    quality_enum: 1,
                },
            ])),
            Arc::new(BattlePetBreedStateStore::from_entries([
                BattlePetBreedStateEntry {
                    id: 1,
                    battle_pet_state_id: 18,
                    value: 10,
                    battle_pet_breed_id: 3,
                },
            ])),
            Arc::new(BattlePetSpeciesStateStore::from_entries([
                BattlePetSpeciesStateEntry {
                    id: 1,
                    battle_pet_state_id: 18,
                    value: 10,
                    battle_pet_species_id: 40,
                },
            ])),
            Arc::new(BattlePetXpGameTableLikeCpp::from_rows([])),
            1,
            1,
        ),
    );
    session.set_battle_pet_account_attachment_like_cpp(
        bp_registry.attach_like_cpp(14_101).await.unwrap(),
    );

    let item_guid = ObjectGuid::create_item(1, 77_141);
    let friend_guid = ObjectGuid::create_player(1, 14_199);
    let creature_guid = ObjectGuid::create_creature_like_cpp(0, 0, 94_101, 94_101);
    {
        let mut mgr = manager.lock().unwrap();
        let mut friend = Box::new(Player::new(Some(2), false));
        friend
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(friend_guid);
        friend.unit_mut().set_max_health(1_000);
        friend.unit_mut().set_health(1_000);
        let fh = mgr.install_detached_player_like_cpp(friend).unwrap();
        mgr.attach_player_like_cpp(fh, MapKey::new(0, 0), Position::new(5.0, 0.0, 0.0, 0.0))
            .unwrap();
        mgr.with_player_mut_like_cpp(handle, |p| {
            let mut item = Item::new(0);
            item.object_mut().create(item_guid);
            item.set_owner_guid(p_guid);
            p.inventory_runtime_mut_like_cpp()
                .item_objects_mut()
                .insert(item_guid, item);

            let mut sr = p.spell_runtime_like_cpp().clone();
            sr.replace_known_spells_like_cpp(vec![
                SPELL_BTN_OK,
                SPELL_BTN_NO_ATTR,
                SPELL_BTN_ON_CD,
            ]);
            p.replace_spell_runtime_like_cpp(sr);
            let now_ms = u64::from(wow_world_core::session::game_time_ms_like_cpp());
            p.unit_mut().subsystems_mut().spells.history.add_cooldown(
                SPELL_BTN_ON_CD as u32,
                0,
                now_ms + 60_000,
                0,
                0,
                false,
            );
            p.gameplay_state_mut().action_buttons = vec![
                PlayerActionButtonRecord {
                    button: 132,
                    action_id: SPELL_BTN_OK as u32,
                    action_type: 0,
                },
                PlayerActionButtonRecord {
                    button: 133,
                    action_id: SPELL_BTN_NO_ATTR as u32,
                    action_type: 0,
                },
                PlayerActionButtonRecord {
                    button: 134,
                    action_id: SPELL_BTN_ON_CD as u32,
                    action_type: 0,
                },
            ];
        })
        .unwrap();

        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(creature_guid);
        c.unit_mut().world_mut().object_mut().set_entry(94_101);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(30.0, 0.0, 0.0, 0.0));
        c.set_spawn_id(94_101);
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    let mut interner = ScriptNameInternerLikeCpp::new();
    let loaded = SceneTemplateStoreLikeCpp::from_rows_like_cpp(
        [SceneTemplateRowLikeCpp {
            scene_id: 1_411,
            flags: 0,
            script_package_id: 9_411,
            encrypted: 0,
            script_name: "SmartScene".to_string(),
        }],
        &mut interner,
    );
    session.set_script_name_interner(Arc::new(interner));
    wow_world::install_scene_stores_like_cpp(
        &mut session,
        Arc::new(loaded.store),
        Arc::new(Db2IdStore::from_ids("SceneScriptPackage", [9_411, 9_412])),
    );
    let prev_scripts = global_scene_script_registry_like_cpp().smart_scripts_like_cpp();
    global_scene_script_registry_like_cpp().set_smart_scripts_like_cpp(Some(Arc::new(
        SmartScriptStore::from_rows(vec![mk_scene_row(
            1_411,
            0,
            SmartEventType::SceneStart,
            SmartActionType::Sound,
            9_141,
            0,
        )]),
    )));

    let hc = SessionHandlerCatalogsLikeCpp::default();
    let meta = SpellCastMetadata {
        trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
        ..SpellCastMetadata::default()
    };

    // 1. EnableBattlePets + idempotent re-cast.
    let _ = drain_opcodes(&srx);
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_ENABLE_BP,
            p_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetBattleSlotUpdates as u16)
    );
    assert!(!persistence.slots.lock().unwrap()[0].locked);
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| assert!(p.has_player_flag(0x0100_0000)))
        .unwrap();
    let _ = try_cast_server_normal_player_spell_with_generator_like_cpp(
        &mut session,
        hc.id_generators.item.as_ref(),
        hc.creature_spawns.as_ref(),
        SPELL_ENABLE_BP,
        p_guid,
        meta,
    )
    .await;
    assert!(
        !drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PetBattleSlotUpdates as u16)
    );

    // 2. HealBattlePetsPct(50).
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_HEAL_BP,
            p_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlePetUpdates as u16)
    );
    assert!(persistence.pets.lock().unwrap()[0].health > 20);

    // 3. ApplyEnchantIllusion.
    let item_target = SpellTargetData {
        item: item_guid,
        ..SpellTargetData::default()
    };
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        hc.id_generators.item.as_ref(),
        hc.creature_spawns.as_ref(),
        SPELL_ILLUSION,
        p_guid,
        ObjectGuid::EMPTY,
        SpellCastVisual::default(),
        item_target,
        meta,
    )
    .await
    .unwrap();
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            let item = p
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&item_guid)
                .unwrap();
            assert_eq!(
                item.get_modifier(ItemModifier::EnchantIllusionAllSpecs),
                5_384
            );
        })
        .unwrap();

    // 4. CastActionButton (MiscValueB = 3): ONLY SPELL_BTN_OK fires.
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_CAST_BTNS,
            p_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            let ids: Vec<i32> = p
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .map(|a| a.spell_id)
                .collect();
            assert!(ids.contains(&SPELL_BTN_OK));
            assert!(!ids.contains(&SPELL_BTN_NO_ATTR));
            assert!(!ids.contains(&SPELL_BTN_ON_CD));
        })
        .unwrap();

    // 5. SummonRafFriend: self-target is rejected; distinct friend player triggers SPELL_RAF_TRIG.
    let _ = drain_opcodes(&srx);
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_RAF_CALL,
            p_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    assert_eq!(
        drain_opcodes(&srx)
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
            .count(),
        1,
        "self-targeted SummonRafFriend must not trigger child spell"
    );
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_RAF_CALL,
            friend_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    let raf_spell_gos = drain_opcodes(&srx)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
        .count();
    assert_eq!(
        raf_spell_gos, 2,
        "friend-targeted SummonRafFriend must emit SpellGo for parent AND triggered SPELL_RAF_TRIG"
    );

    // 6. PlayScene(1411) + SmartScene PlaySound + PlaySceneScriptPackage(9412).
    let _ = drain_opcodes(&srx);
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_PLAY_SCENE,
            p_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    let pkts = drain_opcodes(&srx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PlayScene as u16)
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PlaySound as u16)
    );
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_PLAY_PKG,
            p_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PlayScene as u16)
    );

    // 7. JumpCharge relocates caster and emits MonsterMove.
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_JUMP_CHARGE,
            creature_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16)
    );
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            assert!(p.unit().world().position().x > 20.0);
        })
        .unwrap();

    // 8. Bounded UnlockGuildVaultTab stays re-queued for outer DB-COMMIT owner.
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_GUILD_TAB,
            p_guid,
            meta,
        )
        .await,
        Ok(true)
    );
    assert_eq!(
        take_and_classify_spell_batch_signals_like_cpp(p_guid).unlock_guild_vault_tabs,
        vec![1]
    );

    global_scene_script_registry_like_cpp().set_smart_scripts_like_cpp(prev_scripts);
}

#[tokio::test]
async fn p2_141_mixed_play_scene_and_speed_aura_phases_refreshes_and_restores_on_cancel() {
    let _guard = SCENE_SCRIPT_TEST_LOCK.lock().await;
    const SPELL_MIXED: i32 = 141_101;
    let spell_store = build_hydrated_spell_store(vec![(
        SPELL_MIXED,
        [0; 15],
        vec![
            eff(
                0,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_INCREASE_SPEED,
                50,
                0,
                0,
                0,
            ),
            eff(
                1,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_PLAY_SCENE,
                0,
                1_412,
                0,
                0,
            ),
        ],
    )]);

    let p_guid = ObjectGuid::create_player(1, 14_102);
    let pos = Position::new(1.0, 2.0, 3.0, 0.0);
    let (mut session, manager, handle, srx) = setup_session(14_102, p_guid, spell_store, pos);

    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let (_reg_rx, cmd_rx) = register_in_registry(&registry, p_guid, handle, "MixedAura", pos);
    session.set_player_registry(Arc::clone(&registry));

    session.set_phase_store(Arc::new(PhaseStore::from_entries([PhaseEntry {
        id: 1_410,
        flags: PHASE_ENTRY_FLAG_PERSONAL,
    }])));
    let mut interner = ScriptNameInternerLikeCpp::new();
    let loaded = SceneTemplateStoreLikeCpp::from_rows_like_cpp(
        [SceneTemplateRowLikeCpp {
            scene_id: 1_412,
            flags: 0,
            script_package_id: 9_413,
            encrypted: 0,
            script_name: "SmartScene".to_string(),
        }],
        &mut interner,
    );
    session.set_script_name_interner(Arc::new(interner));
    wow_world::install_scene_stores_like_cpp(
        &mut session,
        Arc::new(loaded.store),
        Arc::new(Db2IdStore::from_ids("SceneScriptPackage", [9_413])),
    );
    let prev_scripts = global_scene_script_registry_like_cpp().smart_scripts_like_cpp();
    global_scene_script_registry_like_cpp().set_smart_scripts_like_cpp(Some(Arc::new(
        SmartScriptStore::from_rows(vec![mk_scene_row(
            1_412,
            0,
            SmartEventType::SceneStart,
            SmartActionType::SetIngamePhaseId,
            1_410,
            1,
        )]),
    )));

    let base_rate = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| p.unit().speed_rate_at_like_cpp(1).unwrap())
        .unwrap();

    let hc = SessionHandlerCatalogsLikeCpp::default();
    let _ = drain_opcodes(&srx);
    assert_eq!(
        try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            hc.id_generators.item.as_ref(),
            hc.creature_spawns.as_ref(),
            SPELL_MIXED,
            p_guid,
            SpellCastMetadata {
                trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
                ..SpellCastMetadata::default()
            },
        )
        .await,
        Ok(true)
    );

    let pkts = drain_opcodes(&srx);
    assert_eq!(
        pkts.iter()
            .filter(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
            .count(),
        1,
        "mixed aura must emit exactly ONE AuraUpdate"
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PlayScene as u16)
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PhaseShiftChange as u16)
    );
    let mut saw_vis = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, SessionCommand::RefreshVisibleWorldCreaturesLikeCpp(c) if c.map_id == 0 && c.instance_id == 0)
        {
            saw_vis = true;
        }
    }
    assert!(
        saw_vis,
        "SmartScene SetIngamePhaseId must queue map visibility refresh"
    );

    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            let apps: Vec<_> = p
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .filter(|a| a.spell_id == SPELL_MIXED)
                .collect();
            assert_eq!(apps.len(), 1);
            assert_eq!(apps[0].effect_mask, 0b11);
            assert!(p.unit().speed_rate_at_like_cpp(1).unwrap() > base_rate);
            assert_eq!(p.gameplay_state().scenes.active_count_like_cpp(), 1);
            assert!(p.unit().world().phase_shift().has_phase_like_cpp(1_410));
        })
        .unwrap();

    // CMSG_CANCEL_AURA emits CancelScene AND restores run speed rate!
    let mut cancel_pkt = WorldPacket::new_empty();
    cancel_pkt.write_int32(SPELL_MIXED);
    cancel_pkt.write_packed_guid(&p_guid);
    cancel_pkt.reset_read();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::CancelAura)
        .unwrap();
    (entry.handler)(&mut session, &hc, cancel_pkt).await;

    assert!(
        drain_opcodes(&srx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CancelScene as u16)
    );
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            assert_eq!(p.gameplay_state().scenes.active_count_like_cpp(), 0);
            let restored = p.unit().speed_rate_at_like_cpp(1).unwrap();
            assert!(
                (restored - base_rate).abs() < 0.01,
                "expected restored run speed {base_rate}, got {restored}"
            );
        })
        .unwrap();

    global_scene_script_registry_like_cpp().set_smart_scripts_like_cpp(prev_scripts);
}

#[test]
fn p2_141_smart_ai_set_ingame_phase_id_marks_dirty_visibility_and_queues_refresh() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p_guid = ObjectGuid::create_player(1, 14_103);
    let c_guid = ObjectGuid::create_creature_like_cpp(0, 0, 94_103, 94_103);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(p_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().set_active(true);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        let h = mgr.adopt_active_player_like_cpp(p_guid).unwrap();

        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(c_guid);
        c.unit_mut().world_mut().object_mut().set_entry(94_103);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(1.0, 0.0, 0.0, 0.0));
        c.set_spawn_id(94_103);
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
        h
    };
    let (send_rx, cmd_rx) = register_in_registry(
        &registry,
        p_guid,
        handle,
        "SmartPhased",
        Position::new(0.0, 0.0, 0.0, 0.0),
    );

    let phase_store = Arc::new(PhaseStore::from_entries([PhaseEntry {
        id: 1_415,
        flags: PHASE_ENTRY_FLAG_PERSONAL,
    }]));
    let group_store = Arc::new(PhaseGroupStore::from_entries(&phase_store, []));
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![SmartScriptHolder {
        entry_or_guid: 94_103,
        source_type: SmartScriptType::Creature,
        event_id: 1,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::Aggro as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::SetIngamePhaseId as u8,
        action_params: [1_415, 1, 0, 0, 0, 0, 0],
        target_type: SmartTargetType::ActionInvoker as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_phase_stores_like_cpp(phase_store, group_store);
    let out = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: 0,
        admitted_creatures: vec![(0, 0, c_guid)],
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: vec![CreatureAttackStartLikeCppCommand {
            attacker_guid: c_guid,
            victim_guid: p_guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        }],
        aggro_committed_stops: Vec::new(),
        spell_phase_executed: false,
        spell: Default::default(),
        melee: Default::default(),
    };

    let summary = run_admitted_creature_smart_scripts_like_cpp(
        &out,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert!(summary.visibility_dirty_maps.contains(&(0, 0)));
    assert!(
        drain_opcodes(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PhaseShiftChange as u16)
    );
    let mut saw_refresh = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, SessionCommand::RefreshVisibleWorldCreaturesLikeCpp(c) if c.map_id == 0 && c.instance_id == 0)
        {
            saw_refresh = true;
        }
    }
    assert!(
        saw_refresh,
        "SmartAI SetIngamePhaseId must queue RefreshVisibleWorldCreaturesLikeCpp"
    );
}
