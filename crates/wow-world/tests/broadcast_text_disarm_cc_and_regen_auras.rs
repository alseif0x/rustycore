// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.151 end-to-end integration tests (`L3`/`L4` / `#48`):
//! 1. Live `SPELL_EFFECT_SEND_CHAT_MESSAGE` (`284`, `SpellEffects.cpp:5798-5813`) ->
//!    `Unit::Talk` (`Unit.cpp:13470-13481`): localized `BroadcastTextStore` +
//!    `BroadcastTextLocaleStoreLikeCpp` resolution, gender selection, spatial range
//!    filtering (`MonsterSay` 25yd), targeted whisper (`MonsterWhisper`), and unknown ID no-op.
//! 2. Disarm / NoActions (`67`/`254`/`278`/`321`): `UnitFlags2::NO_ACTIONS` +
//!    `SPELL_PREVENTION_TYPE_NO_ACTIONS` (`4`) -> `SpellCastResult::NoActions` (`234`);
//!    `Spell::CheckItems` + `GetUseableItemByPos` disarm checks -> `EquippedItemClass` (`34`);
//!    `DISARM_OFFHAND` suppresses `haveOffhandWeapon` + offhand swings; `DISARMED` drops MH
//!    to unarmed damage.
//! 3. Live Regeneration Auras (`85`/`88`/`116`/`134`/`161`/`188`): applying MP5/Meditation
//!    automatically refreshes live `mana_regen` / `mana_regen_combat`, and
//!    `tick_player_regeneration_like_cpp` honors `161`/`116` in combat, `88` OOC, and `188`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{
    ChatMsg, DeathState, Gender, InventoryType, ItemClass, PowerType, ServerOpcodes,
    SpellCastResult, UnitFlags, UnitFlags2, UnitState, WeaponAttackType,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::{
    ChrClassesEntry, ChrClassesStore, PowerTypeEntry, PowerTypeStore,
};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_DISARM, SPELL_AURA_MOD_DISARM_OFFHAND, SPELL_AURA_MOD_DISARM_RANGED,
    SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT, SPELL_AURA_MOD_HEALTH_REGEN_PERCENT,
    SPELL_AURA_MOD_MANA_REGEN_INTERRUPT, SPELL_AURA_MOD_NO_ACTIONS, SPELL_AURA_MOD_POWER_REGEN,
    SPELL_AURA_MOD_REGEN_DURING_COMBAT, SPELL_AURA_PREVENT_REGENERATE_POWER,
};
use wow_data::spell::cast_prerequisites::{
    SPELL_PREVENTION_TYPE_NO_ACTIONS, SPELL_PREVENTION_TYPE_SILENCE,
};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_DUMMY, SPELL_EFFECT_SEND_CHAT_MESSAGE,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    BroadcastTextEntry, BroadcastTextLocaleStoreLikeCpp, BroadcastTextStore, DifficultyStore,
    EffectiveCoreSpellDb2StoresLikeCpp, ItemRecord, ItemStore, OctRegenHpEntryLikeCpp,
    OctRegenHpGameTableLikeCpp, PlayerLevelStats, PlayerStatsStore, RegenGameTablesLikeCpp,
    RegenHpPerSptEntryLikeCpp, RegenHpPerSptGameTableLikeCpp, RegenMpPerSptEntryLikeCpp,
    RegenMpPerSptGameTableLikeCpp, SpellCategoryStore, SpellClassOptionsStore, SpellEffectInfo,
    SpellEquippedItemsEntry, SpellEquippedItemsStore, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_OFFHAND, Item, Player,
    PlayerEffectiveCombatStatsLikeCpp, PlayerInventoryItem, SpellCastMetadata,
};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_core::session_policy::PlayerRegenerationRatesLikeCpp;
use wow_world_creature::{
    RepresentedArmorMitigationLikeCpp, RepresentedMeleeDamageBonusLikeCpp,
    take_canonical_player_attack_swings_like_cpp,
};
use wow_world_entities::{CreatureSpawnCatalogsLikeCpp, tick_player_regeneration_like_cpp};
use wow_world_spell::melee_rules::{
    RepresentedMeleeAttackerFactsLikeCpp, RepresentedMeleeDamageTakenLikeCpp,
    RepresentedMeleeVictimFactsLikeCpp,
};
use wow_world_spell::{
    AuraHostLikeCpp, SpellExecutionHostLikeCpp, check_client_cast_prerequisites_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    sync_player_cc_unit_flags_like_cpp, take_spell_batch5_signals_like_cpp,
};

fn db2_effect(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i32,
    base_points: i32,
    misc1: i32,
    misc2: i32,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura as i16,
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
        effect_trigger_spell: 0,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_base_points: base_points,
        effect_die_sides: 0,
        effect_misc_value: [misc1, misc2],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    }
}

fn build_spell_store(
    specs: Vec<(i32, i8, Vec<SpellEffectDb2Entry>)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, prevention_type, spell_effs)) in specs.into_iter().enumerate() {
        let primary = &spell_effs[0];
        let info_effects = spell_effs
            .iter()
            .map(|e| SpellEffectInfo {
                effect_index: e.effect_index as u32,
                effect: e.effect,
                effect_aura: i32::from(e.effect_aura),
                effect_base_points: e.effect_base_points,
                effect_misc_value_1: e.effect_misc_value[0],
                effect_misc_value_2: e.effect_misc_value[1],
                ..Default::default()
            })
            .collect();
        store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: primary.effect,
                effect_base_points: primary.effect_base_points,
                effect_bonus_coefficient: 0.0,
                aura_type: (primary.effect_aura != 0).then_some(i32::from(primary.effect_aura)),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: info_effects,
            },
        );
        effs.extend(spell_effs);
        cats.push(SpellCategoriesEntry {
            id: (idx + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 1,
            dispel_type: 0,
            mechanic: 0,
            prevention_type,
            start_recovery_category: 0,
            charge_category: 0,
        });
        miscs.push(SpellMiscEntry {
            id: (idx + 1) as u32,
            attributes: [0; 15],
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
            spell_id: sid as u32,
        });
    }
    let misc_store = Arc::new(SpellMiscStore::from_entries(miscs.clone()));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(cats),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effs),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store)
}

#[allow(clippy::too_many_arguments)]
fn setup_session(
    canonical: Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    name: &str,
    pos: Position,
    gender: Gender,
    class_id: u8,
    locale: &str,
    registry: Arc<PlayerRegistry>,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_race_class_gender(1, class_id, gender);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_power_index(PowerType::Mana, Some(0));
        player.unit_mut().set_max_power(PowerType::Mana, 10_000);
        player.unit_mut().set_power(PowerType::Mana, 2_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("ACC_{name}"),
        0,
        2,
        2,
        54261,
        vec![],
        locale.into(),
        prx,
        stx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx.clone());
    }
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().world_mut().object_mut().add_to_world());
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(spell_misc_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.maps.store = Some(Arc::new(MapStore::from_entries([MapEntry {
            id: 0,
            instance_type: MAP_COMMON,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
        cat.chr.classes_store = Some(Arc::new(ChrClassesStore::from_entries([ChrClassesEntry {
            id: u32::from(class_id),
            attack_power_per_strength: 1,
            attack_power_per_agility: 1,
            ranged_attack_power_per_agility: 1,
            ..Default::default()
        }])));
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
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);

    let mut identity =
        PlayerDirectoryIdentityLikeCpp::new(name, guid.counter() as u32, 0, 1, class_id, 0, 2);
    identity.locale = locale.to_string();
    let _ = registry.register_or_replace(
        guid,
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
            send_tx: stx,
            realm_send_tx: rtx,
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
    (session, srx, rrx)
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>, opcode: ServerOpcodes) -> Vec<Vec<u8>> {
    let target = opcode as u16;
    let mut out = Vec::new();
    while let Ok(frame) = rx.try_recv() {
        if frame.len() >= 2 && u16::from_le_bytes([frame[0], frame[1]]) == target {
            out.push(frame);
        }
    }
    out
}

fn make_bct_entry(id: u32, male: &str, female: &str) -> BroadcastTextEntry {
    BroadcastTextEntry {
        id,
        text: male.to_string(),
        text1: female.to_string(),
        language_id: 0,
        condition_id: 0,
        emotes_id: 0,
        flags: 0,
        chat_bubble_duration_ms: 0,
        voice_over_priority_id: 0,
        sound_kit_id: [0; 2],
        emote_id: [0; 3],
        emote_delay: [0; 3],
    }
}

#[tokio::test]
async fn send_chat_broadcast_text_delivers_localized_spatial_and_whisper_frames() {
    const SPELL_SAY: i32 = 95_101;
    const SPELL_WHISPER: i32 = 95_102;
    const SPELL_UNKNOWN_BCT: i32 = 95_103;
    const BCT_ID: u32 = 88_001;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let _ = registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let mut whisper_eff = db2_effect(
        2,
        SPELL_WHISPER,
        SPELL_EFFECT_SEND_CHAT_MESSAGE,
        0,
        0,
        BCT_ID as i32,
        ChatMsg::MonsterWhisper as i32,
    );
    whisper_eff.implicit_target = [25, 0];
    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_SAY,
            0,
            vec![db2_effect(
                1,
                SPELL_SAY,
                SPELL_EFFECT_SEND_CHAT_MESSAGE,
                0,
                0,
                BCT_ID as i32,
                ChatMsg::MonsterSay as i32,
            )],
        ),
        (SPELL_WHISPER, 0, vec![whisper_eff]),
        (
            SPELL_UNKNOWN_BCT,
            0,
            vec![db2_effect(
                3,
                SPELL_UNKNOWN_BCT,
                SPELL_EFFECT_SEND_CHAT_MESSAGE,
                0,
                0,
                999_999,
                ChatMsg::MonsterSay as i32,
            )],
        ),
    ]);

    let caster_guid = ObjectGuid::create_player(1, 51_001);
    let near_guid = ObjectGuid::create_player(1, 51_002);
    let far_guid = ObjectGuid::create_player(1, 51_003);
    let (mut caster, caster_inst_rx, caster_rx) = setup_session(
        Arc::clone(&canonical),
        caster_guid,
        "Caster",
        Position::new(0.0, 0.0, 0.0, 0.0),
        Gender::Female,
        5,
        "enUS",
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );
    let (_near, near_inst_rx, near_rx) = setup_session(
        Arc::clone(&canonical),
        near_guid,
        "NearbyEs",
        Position::new(10.0, 0.0, 0.0, 0.0),
        Gender::Male,
        1,
        "esES",
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );
    let (_far, far_inst_rx, far_rx) = setup_session(
        Arc::clone(&canonical),
        far_guid,
        "Distant",
        Position::new(120.0, 0.0, 0.0, 0.0),
        Gender::Male,
        1,
        "enUS",
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );

    let bct_store = Arc::new(BroadcastTextStore::from_entries([make_bct_entry(
        BCT_ID,
        "Male English Line",
        "Female English Line",
    )]));
    let mut locales = BroadcastTextLocaleStoreLikeCpp::new();
    locales.insert_entry_like_cpp(
        BCT_ID,
        "esES",
        "Linea Masculina".to_string(),
        "Linea Femenina".to_string(),
    );
    wow_world::install_broadcast_text_stores_like_cpp(
        &mut caster,
        Some(bct_store),
        Arc::new(locales),
    );

    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let visual = SpellCastVisual::default();

    // 1. Spatial MonsterSay: female caster (enUS) + nearby esES player receive localized female text; distant player skipped.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster,
        &guid_gen,
        &catalogs,
        SPELL_SAY,
        caster_guid,
        ObjectGuid::EMPTY,
        visual.clone(),
        SpellTargetData {
            flags: 0x02,
            unit: caster_guid,
            ..SpellTargetData::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("SPELL_SAY executes");
    assert!(take_spell_batch5_signals_like_cpp(caster_guid).is_empty());

    let drain_both = |a: &flume::Receiver<Vec<u8>>, b: &flume::Receiver<Vec<u8>>| {
        let mut out = drain_opcodes(a, ServerOpcodes::Chat);
        out.extend(drain_opcodes(b, ServerOpcodes::Chat));
        out
    };
    let caster_chats = drain_both(&caster_inst_rx, &caster_rx);
    let near_chats = drain_both(&near_inst_rx, &near_rx);
    let far_chats = drain_both(&far_inst_rx, &far_rx);
    assert_eq!(caster_chats.len(), 1);
    assert_eq!(near_chats.len(), 1);
    assert!(far_chats.is_empty());
    assert!(String::from_utf8_lossy(&caster_chats[0]).contains("Female English Line"));
    assert!(String::from_utf8_lossy(&near_chats[0]).contains("Linea Femenina"));

    // 2. MonsterWhisper targeting near_guid delivers ONLY to target in target's locale.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster,
        &guid_gen,
        &catalogs,
        SPELL_WHISPER,
        near_guid,
        ObjectGuid::EMPTY,
        visual.clone(),
        SpellTargetData {
            flags: 0x02,
            unit: near_guid,
            ..SpellTargetData::default()
        },
        SpellCastMetadata::default(),
    )
    .await
    .expect("SPELL_WHISPER executes");
    assert!(drain_both(&caster_inst_rx, &caster_rx).is_empty());
    let whisper_frames = drain_both(&near_inst_rx, &near_rx);
    assert_eq!(whisper_frames.len(), 1);
    assert!(String::from_utf8_lossy(&whisper_frames[0]).contains("Linea Femenina"));
    assert!(drain_both(&far_inst_rx, &far_rx).is_empty());

    // 3. Unknown broadcast_text_id is a clean no-op.
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut caster,
        &guid_gen,
        &catalogs,
        SPELL_UNKNOWN_BCT,
        caster_guid,
        ObjectGuid::EMPTY,
        visual,
        SpellTargetData::default(),
        SpellCastMetadata::default(),
    )
    .await
    .expect("unknown BCT executes");
    let caster_w = drain_both(&caster_inst_rx, &caster_rx);
    assert!(
        caster_w.is_empty(),
        "expected 0 caster chats on whisper, got {}: {:?}",
        caster_w.len(),
        caster_w
            .iter()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .collect::<Vec<_>>()
    );
    assert!(drain_both(&near_inst_rx, &near_rx).is_empty());
}

#[tokio::test]
async fn no_actions_and_disarm_gates_enforce_cast_and_melee_parity() {
    const SPELL_NO_ACTIONS_AURA: i32 = 95_201;
    const SPELL_BLOCKED_BY_NO_ACTIONS: i32 = 95_202;
    const SPELL_UNBLOCKED_BY_NO_ACTIONS: i32 = 95_203;
    const SPELL_DISARM_MH: i32 = 95_204;
    const SPELL_DISARM_OH: i32 = 95_205;
    const SPELL_DISARM_RANGED: i32 = 95_206;
    const SPELL_REQUIRES_SWORD: i32 = 95_207;
    const SPELL_REQUIRES_BOW: i32 = 95_208;
    const ITEM_SWORD_ENTRY: u32 = 77_001;
    const ITEM_DAGGER_OH_ENTRY: u32 = 77_002;
    const ITEM_BOW_ENTRY: u32 = 77_003;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let _ = registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_NO_ACTIONS_AURA,
            0,
            vec![db2_effect(
                1,
                SPELL_NO_ACTIONS_AURA,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_NO_ACTIONS,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_BLOCKED_BY_NO_ACTIONS,
            SPELL_PREVENTION_TYPE_NO_ACTIONS as i8,
            vec![db2_effect(
                2,
                SPELL_BLOCKED_BY_NO_ACTIONS,
                SPELL_EFFECT_DUMMY,
                0,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_UNBLOCKED_BY_NO_ACTIONS,
            SPELL_PREVENTION_TYPE_SILENCE as i8,
            vec![db2_effect(
                3,
                SPELL_UNBLOCKED_BY_NO_ACTIONS,
                SPELL_EFFECT_DUMMY,
                0,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_DISARM_MH,
            0,
            vec![db2_effect(
                4,
                SPELL_DISARM_MH,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_DISARM,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_DISARM_OH,
            0,
            vec![db2_effect(
                5,
                SPELL_DISARM_OH,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_DISARM_OFFHAND,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_DISARM_RANGED,
            0,
            vec![db2_effect(
                6,
                SPELL_DISARM_RANGED,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_DISARM_RANGED,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_REQUIRES_SWORD,
            0,
            vec![db2_effect(
                7,
                SPELL_REQUIRES_SWORD,
                SPELL_EFFECT_DUMMY,
                0,
                0,
                0,
                0,
            )],
        ),
        (
            SPELL_REQUIRES_BOW,
            0,
            vec![db2_effect(
                8,
                SPELL_REQUIRES_BOW,
                SPELL_EFFECT_DUMMY,
                0,
                0,
                0,
                0,
            )],
        ),
    ]);

    let player_guid = ObjectGuid::create_player(1, 52_001);
    let (mut session, rx, _rrx) = setup_session(
        Arc::clone(&canonical),
        player_guid,
        "Warrior",
        Position::new(0.0, 0.0, 0.0, 0.0),
        Gender::Male,
        1,
        "enUS",
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        misc_store,
    );
    let item_rec = |id, subclass_id, inventory_type| ItemRecord {
        id,
        class_id: ItemClass::Weapon as u8,
        subclass_id,
        material: 1,
        inventory_type,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    };
    session.set_item_store(Arc::new(ItemStore::from_records([
        item_rec(ITEM_SWORD_ENTRY, 7, InventoryType::WeaponMainhand as i8),
        item_rec(ITEM_DAGGER_OH_ENTRY, 15, InventoryType::WeaponOffhand as i8),
        item_rec(ITEM_BOW_ENTRY, 2, InventoryType::Ranged as i8),
    ])));
    session.set_spell_equipped_items_store(Arc::new(SpellEquippedItemsStore::from_entries([
        SpellEquippedItemsEntry {
            id: 1,
            spell_id: SPELL_REQUIRES_SWORD,
            equipped_item_class: ItemClass::Weapon as i8,
            equipped_item_inv_types: 0,
            equipped_item_subclass: 1 << 7,
        },
        SpellEquippedItemsEntry {
            id: 2,
            spell_id: SPELL_REQUIRES_BOW,
            equipped_item_class: ItemClass::Weapon as i8,
            equipped_item_inv_types: 0,
            equipped_item_subclass: 1 << 2,
        },
    ])));

    let meta = SpellCastMetadata {
        from_client: true,
        ..SpellCastMetadata::default()
    };
    let visual = SpellCastVisual::default();

    // 1. SPELL_AURA_MOD_NO_ACTIONS (`321`) sets UnitFlags2::NO_ACTIONS & rejects NO_ACTIONS-prevented casts.
    let blocked_info = spell_store
        .get(SPELL_BLOCKED_BY_NO_ACTIONS)
        .unwrap()
        .clone();
    let unblocked_info = spell_store
        .get(SPELL_UNBLOCKED_BY_NO_ACTIONS)
        .unwrap()
        .clone();
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &blocked_info,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_NO_ACTIONS_AURA,
            player_guid,
            10_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(
        SessionHubHostLikeCpp::core(&session)
            .with_owned_player_like_cpp(|p| p
                .unit()
                .unit_flags2_like_cpp()
                .contains(UnitFlags2::NO_ACTIONS))
            .unwrap()
    );
    let _ = drain_opcodes(&rx, ServerOpcodes::CastFailed);
    assert!(!check_client_cast_prerequisites_like_cpp(
        &mut session,
        &blocked_info,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));
    let failed_frames = drain_opcodes(&rx, ServerOpcodes::CastFailed);
    assert_eq!(failed_frames.len(), 1);
    assert!(
        failed_frames[0]
            .windows(4)
            .any(|w| w == (SpellCastResult::NoActions as i32).to_le_bytes())
    );
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &unblocked_info,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));
    let removed = session.remove_aura(0);
    assert!(
        removed.is_ok(),
        "remove NO_ACTIONS aura slot 0: {removed:?}"
    );
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &blocked_info,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));

    // 2. Equip mainhand sword + offhand dagger; verify disarm cast & melee gating.
    let (sword_guid, dagger_guid) = (
        ObjectGuid::create_item(1, 88_001),
        ObjectGuid::create_item(1, 88_002),
    );
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|player| {
        for (guid, entry, slot, inv_type, db_guid) in [
            (
                sword_guid,
                ITEM_SWORD_ENTRY,
                EQUIPMENT_SLOT_MAINHAND,
                InventoryType::WeaponMainhand as u8,
                88_001,
            ),
            (
                dagger_guid,
                ITEM_DAGGER_OH_ENTRY,
                EQUIPMENT_SLOT_OFFHAND,
                InventoryType::WeaponOffhand as u8,
                88_002,
            ),
        ] {
            let mut it = Item::new(0);
            it.object_mut().create(guid);
            it.object_mut().set_entry(entry);
            it.set_slot(slot);
            it.set_max_durability(100);
            it.set_durability(100);
            let inv = player.inventory_runtime_mut_like_cpp();
            inv.inventory_items_mut().insert(
                slot,
                PlayerInventoryItem {
                    guid,
                    entry_id: entry,
                    db_guid,
                    inventory_type: Some(inv_type),
                },
            );
            inv.item_objects_mut().insert(guid, it);
        }
        let mut stats = PlayerEffectiveCombatStatsLikeCpp::default();
        stats.weapon_damage[WeaponAttackType::BaseAttack as usize] = [100.0, 100.0];
        stats.weapon_damage[WeaponAttackType::OffAttack as usize] = [60.0, 60.0];
        player.replace_effective_combat_stats_like_cpp(stats);
        player
            .unit_mut()
            .set_weapon_damage(WeaponAttackType::BaseAttack, 1.0, 2.0);
    });

    let sword_spell = spell_store.get(SPELL_REQUIRES_SWORD).unwrap().clone();
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &sword_spell,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_DISARM_MH,
            player_guid,
            10_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_DISARM_OH,
            player_guid,
            10_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut session);
    let _ = drain_opcodes(&rx, ServerOpcodes::CastFailed);
    assert!(!check_client_cast_prerequisites_like_cpp(
        &mut session,
        &sword_spell,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));
    let disarm_fail = drain_opcodes(&rx, ServerOpcodes::CastFailed);
    assert_eq!(disarm_fail.len(), 1);
    assert!(
        disarm_fail[0]
            .windows(4)
            .any(|w| w == (SpellCastResult::EquippedItemClass as i32).to_le_bytes())
    );

    let (has_oh_disarmed, swings_disarmed) = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|player| {
            let has_oh = player.has_offhand_weapon_for_attack_like_cpp();
            player
                .unit_mut()
                .add_unit_state(UnitState::MELEE_ATTACKING.bits());
            player
                .unit_mut()
                .set_attack_timer(WeaponAttackType::BaseAttack, 0);
            player
                .unit_mut()
                .set_attack_timer(WeaponAttackType::OffAttack, 0);
            let out = take_canonical_player_attack_swings_like_cpp(
                player,
                0,
                true,
                true,
                true,
                [RepresentedMeleeDamageBonusLikeCpp::NONE; 2],
                RepresentedArmorMitigationLikeCpp::default(),
                (
                    RepresentedMeleeAttackerFactsLikeCpp {
                        level: 80,
                        ..Default::default()
                    },
                    RepresentedMeleeVictimFactsLikeCpp {
                        level: 80,
                        ..Default::default()
                    },
                ),
                RepresentedMeleeDamageTakenLikeCpp::NONE,
            )
            .map(|(s, _)| s)
            .unwrap_or_default();
            (has_oh, out)
        })
        .unwrap();
    assert!(!has_oh_disarmed);
    assert_eq!(swings_disarmed.len(), 1);
    assert!(
        swings_disarmed[0].damage <= 4,
        "disarmed MH must use unarmed damage"
    );

    for slot in [0u8, 1u8] {
        let _ = session.remove_aura(slot);
    }
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(
        SessionHubHostLikeCpp::core(&session)
            .with_owned_player_like_cpp(|p| p.has_offhand_weapon_for_attack_like_cpp())
            .unwrap()
    );
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &sword_spell,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));

    // 3. Ranged disarm (`278`) blocks a ranged-weapon spell on a bow equipped in MAINHAND.
    let bow_guid = ObjectGuid::create_item(1, 88_003);
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|player| {
        let mut bow = Item::new(0);
        bow.object_mut().create(bow_guid);
        bow.object_mut().set_entry(ITEM_BOW_ENTRY);
        bow.set_slot(EQUIPMENT_SLOT_MAINHAND);
        bow.set_max_durability(100);
        bow.set_durability(100);
        let inv = player.inventory_runtime_mut_like_cpp();
        inv.inventory_items_mut().insert(
            EQUIPMENT_SLOT_MAINHAND,
            PlayerInventoryItem {
                guid: bow_guid,
                entry_id: ITEM_BOW_ENTRY,
                db_guid: 88_003,
                inventory_type: Some(InventoryType::Ranged as u8),
            },
        );
        inv.item_objects_mut().insert(bow_guid, bow);
    });
    let bow_spell = spell_store.get(SPELL_REQUIRES_BOW).unwrap().clone();
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &bow_spell,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_DISARM_RANGED,
            player_guid,
            10_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(!check_client_cast_prerequisites_like_cpp(
        &mut session,
        &bow_spell,
        ObjectGuid::EMPTY,
        &visual,
        player_guid,
        None,
        0,
        true,
        meta
    ));
}

#[tokio::test]
async fn regen_auras_refresh_live_mana_regen_and_drive_combat_hp_and_prevent_power() {
    const SPELL_MP5: i32 = 95_301;
    const SPELL_MEDITATION: i32 = 95_302;
    const SPELL_HP_COMBAT_FLAT: i32 = 95_303;
    const SPELL_HP_DURING_COMBAT: i32 = 95_304;
    const SPELL_HP_PCT: i32 = 95_305;
    const SPELL_PREVENT_MANA: i32 = 95_306;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let _ = registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_MP5,
            0,
            vec![db2_effect(
                1,
                SPELL_MP5,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_POWER_REGEN,
                250,
                PowerType::Mana as i32,
                0,
            )],
        ),
        (
            SPELL_MEDITATION,
            0,
            vec![db2_effect(
                2,
                SPELL_MEDITATION,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_MANA_REGEN_INTERRUPT,
                50,
                0,
                0,
            )],
        ),
        (
            SPELL_HP_COMBAT_FLAT,
            0,
            vec![db2_effect(
                3,
                SPELL_HP_COMBAT_FLAT,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT,
                120,
                0,
                0,
            )],
        ),
        (
            SPELL_HP_DURING_COMBAT,
            0,
            vec![db2_effect(
                4,
                SPELL_HP_DURING_COMBAT,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_REGEN_DURING_COMBAT,
                50,
                0,
                0,
            )],
        ),
        (
            SPELL_HP_PCT,
            0,
            vec![db2_effect(
                5,
                SPELL_HP_PCT,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_HEALTH_REGEN_PERCENT,
                100,
                0,
                0,
            )],
        ),
        (
            SPELL_PREVENT_MANA,
            0,
            vec![db2_effect(
                6,
                SPELL_PREVENT_MANA,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_PREVENT_REGENERATE_POWER,
                PowerType::Mana as i32,
                0,
                0,
            )],
        ),
    ]);

    let player_guid = ObjectGuid::create_player(1, 53_001);
    let (mut session, _rx, _rrx) = setup_session(
        Arc::clone(&canonical),
        player_guid,
        "Priest",
        Position::new(0.0, 0.0, 0.0, 0.0),
        Gender::Female,
        5,
        "enUS",
        Arc::clone(&registry),
        spell_store,
        misc_store,
    );
    session.set_player_stats(Arc::new(PlayerStatsStore::from_entries([(
        (1, 5, 80),
        PlayerLevelStats {
            strength: 20,
            agility: 20,
            stamina: 40,
            intellect: 100,
            spirit: 100,
            base_mana: 4_000,
        },
    )])));

    let mut mp_cols = [0.0; RegenMpPerSptGameTableLikeCpp::VALUE_COLUMN_COUNT];
    mp_cols[4] = 0.01;
    let mut hp_base_cols = [0.0; OctRegenHpGameTableLikeCpp::VALUE_COLUMN_COUNT];
    hp_base_cols[4] = 1.0;
    let mut hp_more_cols = [0.0; RegenHpPerSptGameTableLikeCpp::VALUE_COLUMN_COUNT];
    hp_more_cols[4] = 0.5;
    let mut mp_rows = vec![RegenMpPerSptEntryLikeCpp::default(); 79];
    mp_rows.push(RegenMpPerSptEntryLikeCpp::from_columns(mp_cols));
    let mut hp_base_rows = vec![OctRegenHpEntryLikeCpp::default(); 79];
    hp_base_rows.push(OctRegenHpEntryLikeCpp::from_columns(hp_base_cols));
    let mut hp_more_rows = vec![RegenHpPerSptEntryLikeCpp::default(); 79];
    hp_more_rows.push(RegenHpPerSptEntryLikeCpp::from_columns(hp_more_cols));
    let regen_tables = Arc::new(RegenGameTablesLikeCpp::from_tables(
        RegenMpPerSptGameTableLikeCpp::from_rows(mp_rows),
        RegenHpPerSptGameTableLikeCpp::from_rows(hp_more_rows),
        OctRegenHpGameTableLikeCpp::from_rows(hp_base_rows),
    ));
    session.set_regen_game_tables(Arc::clone(&regen_tables));

    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        let mut s = PlayerEffectiveCombatStatsLikeCpp::default();
        s.stats = [20, 20, 40, 100, 100];
        s.mana_regen = 10.0;
        s.mana_regen_combat = 0.0;
        p.replace_effective_combat_stats_like_cpp(s);
    });

    // 1. Applying MP5 (`85`) + Meditation (`134`) automatically refreshes live mana_regen & mana_regen_combat.
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_MP5,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    let after_mp5 = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert!(after_mp5.mana_regen >= 50.0 && after_mp5.mana_regen_combat >= 50.0);
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_MEDITATION,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    let after_med = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert!(after_med.mana_regen_combat > after_mp5.mana_regen_combat);

    // 2. Tick regeneration in combat with `161`+`116` + prevent-mana (`188`).
    let power_types = PowerTypeStore::from_entries([PowerTypeEntry {
        id: 0,
        name_global_string_tag: String::new(),
        cost_global_string_tag: String::new(),
        power_type_enum: PowerType::Mana as i8,
        min_power: 0,
        max_base_power: 0,
        center_power: 0,
        default_power: 0,
        display_modifier: 0,
        regen_interrupt_time_ms: 0,
        regen_peace: 0.0,
        regen_combat: 0.0,
        flags: 0,
    }]);
    let rates = PlayerRegenerationRatesLikeCpp::default();
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut().set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
        p.unit_mut().set_max_health(10_000);
        p.unit_mut().set_health(2_000);
        p.unit_mut().set_power(PowerType::Mana, 1_000);
    });
    for spell_id in [
        SPELL_HP_COMBAT_FLAT,
        SPELL_HP_DURING_COMBAT,
        SPELL_PREVENT_MANA,
    ] {
        session
            .apply_aura_with_effect_mask_and_provenance_like_cpp(
                spell_id,
                player_guid,
                30_000,
                0x10,
                1,
                Default::default(),
                false,
            )
            .unwrap();
    }
    tick_player_regeneration_like_cpp(
        &mut session,
        2_000,
        &power_types,
        Some(&regen_tables),
        &rates,
    );
    let (hp_combat, max_hp_c, in_world_c, alive_c, mana_prevented) =
        SessionHubHostLikeCpp::core(&session)
            .with_owned_player_like_cpp(|p| {
                (
                    p.unit().data().health,
                    p.unit().data().max_health,
                    p.unit().world().object().is_in_world(),
                    p.unit().is_alive(),
                    p.unit().get_power(PowerType::Mana),
                )
            })
            .unwrap();
    assert!(
        hp_combat > 2_000,
        "hp_combat={hp_combat} max_hp={max_hp_c} in_world={in_world_c} alive={alive_c} mana={mana_prevented}"
    );
    assert_eq!(mana_prevented, 1_000);

    // 3. Removing 188 + leaving combat with 88 regenerates both HP and live MP5-boosted Mana.
    let _ = session.remove_aura(4);
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut().set_unit_flags_like_cpp(UnitFlags::empty());
    });
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_HP_PCT,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    tick_player_regeneration_like_cpp(
        &mut session,
        2_000,
        &power_types,
        Some(&regen_tables),
        &rates,
    );
    let (hp_ooc, mana_restored) = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            (p.unit().data().health, p.unit().get_power(PowerType::Mana))
        })
        .unwrap();
    assert!(hp_ooc > hp_combat);
    assert!(mana_restored > 1_000);
}
