// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.156 end-to-end integration tests (`L4` / `#48`):
//! 1. `SPELL_AURA_MOD_PACIFY (25)`, `SPELL_AURA_MOD_PACIFY_SILENCE (60)`, `SPELL_AURA_MOD_SILENCE (27)`:
//!    - Pure `MOD_PACIFY` sets `UNIT_FLAG_PACIFIED` without interrupting active casts
//!      (`SpellAuraEffects.cpp:2387-2403`),
//!    - `MOD_SILENCE` / `MOD_PACIFY_SILENCE` interrupt ONLY active casts with
//!      `SPELL_PREVENTION_TYPE_SILENCE (1)` (`SpellAuraEffects.cpp:2358-2385`),
//!    - Pet `COMMAND_ATTACK` is silently ignored while owner is pacified (`PetHandler.cpp:183-188`).
//! 2. `SPELL_AURA_MOD_FIXATE (128)` & `SPELL_AURA_MOD_TOTAL_THREAT (103)`:
//!    - Creature `MOD_FIXATE` on player sets `CombatSubsystem::fixate_guid` (taking precedence
//!      even when `Suppressed`, `ThreatManager.cpp:594-596`) and clears on removal,
//!    - Player `MOD_TOTAL_THREAT` (`-500`) updates `ThreatReferenceState::temp_modifier` on
//!      engaging creatures immediately and on new damage, restoring full threat on removal.
//! 3. `SPELL_AURA_SPIRIT_OF_REDEMPTION (176)`:
//!    - Apply forces `UnitStandStateType::Stand` (`SpellAuraEffects.cpp:1703-1710`),
//!    - Remove transitions alive player to `DeathState::JustDied` (`SpellAuraEffects.cpp:1711-1715`).
//! 4. `SPELL_AURA_PREVENTS_FLEEING (92)`:
//!    - Cancels low-health `UnitFlags::FLEEING` without touching `SPELL_AURA_MOD_FEAR (7)`
//!      (`SpellAuraEffects.cpp:2946-2959`),
//!    - Blocks SmartAI `FleeForAssist` (`Creature.cpp:998`).
//! 5. `SPELL_AURA_PREVENT_RESURRECTION (314)`:
//!    - Cast-time `SpellInfo::CheckTarget` rejects resurrection with `TargetCannotBeResurrected`
//!      unless `SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA` is set (`SpellInfo.cpp:2316-2318`),
//!    - Dynamically toggles `PLAYER_LOCAL_FLAG_RELEASE_TIMER (0x08)` on apply/remove for dead
//!      players on non-instanceable maps (`SpellAuraEffects.cpp:5338-5351`).

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::unit::{UnitFlags, UnitStandStateType};
use wow_constants::{DeathState, Gender, PowerType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::attributes::SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA;
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_FEAR, SPELL_AURA_MOD_FIXATE, SPELL_AURA_MOD_PACIFY,
    SPELL_AURA_MOD_PACIFY_SILENCE, SPELL_AURA_MOD_SILENCE, SPELL_AURA_MOD_TOTAL_THREAT,
    SPELL_AURA_PREVENT_RESURRECTION, SPELL_AURA_PREVENTS_FLEEING, SPELL_AURA_SPIRIT_OF_REDEMPTION,
};
use wow_data::spell::cast_prerequisites::{
    SPELL_PREVENTION_TYPE_PACIFY, SPELL_PREVENTION_TYPE_SILENCE,
};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_RESURRECT, SPELL_EFFECT_SCHOOL_DAMAGE,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCategoryStore,
    SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    ACT_COMMAND_LIKE_CPP, AppliedAuraRef, Creature, MapObjectRecord, Pet, PetType, Player,
    SpellCastMetadata, SpellCastState, SpellCastTargetsLikeCpp, SpellCastVisualLikeCpp,
    ThreatOnlineState,
};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::spell::SpellCastVisual;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureAggroConfigLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    CreatureAttackStartLikeCppCommand, DurableCreatureRuntimeCommandsLikeCpp,
    SharedClientVisibleGuidsLikeCpp, SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, CreatureTextCatalogsLikeCpp,
    run_admitted_creature_smart_scripts_like_cpp,
};
use wow_world_entities::CombatHandlerCxLikeCpp;
use wow_world_spell::{
    AuraHostLikeCpp, SpellExecutionHostLikeCpp, check_client_cast_prerequisites_like_cpp,
    sync_creature_cc_unit_flags_like_cpp, sync_player_cc_unit_flags_like_cpp,
};

const PLAYER_LOCAL_FLAG_RELEASE_TIMER: u32 = 0x0000_0008;

struct SpellSpec {
    id: i32,
    prevention_type: i8,
    attr7: u32,
    effects: Vec<SpellEffectDb2Entry>,
}

fn db2_effect(
    id: u32,
    spell_id: i32,
    effect: u32,
    aura: i32,
    base_points: i32,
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
        effect_misc_value: [0, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    }
}

fn build_spell_store(specs: Vec<SpellSpec>) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|s| (s.id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, spec) in specs.into_iter().enumerate() {
        let primary = &spec.effects[0];
        let info_effects = spec
            .effects
            .iter()
            .map(|e| SpellEffectInfo {
                effect_index: e.effect_index as u32,
                effect: e.effect,
                effect_aura: i32::from(e.effect_aura),
                effect_base_points: e.effect_base_points,
                ..Default::default()
            })
            .collect();
        store.insert(
            spec.id,
            SpellInfo {
                spell_id: spec.id,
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
        effs.extend(spec.effects);
        cats.push(SpellCategoriesEntry {
            id: 96_000 + idx as u32,
            spell_id: spec.id as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: spec.prevention_type,
            start_recovery_category: 0,
            charge_category: 0,
        });
        let mut attrs = [0i32; 15];
        attrs[7] = spec.attr7 as i32;
        miscs.push(SpellMiscEntry {
            id: 96_000 + idx as u32,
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
            spell_id: spec.id as u32,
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

fn build_session(
    canonical: Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    name: &str,
    registry: Arc<PlayerRegistry>,
    spell_store: Arc<wow_data::SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
) -> WorldSession {
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Box::new(Player::new(Some(guid.counter() as u64), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_race_class_gender(1, 5, Gender::Male);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_power_index(PowerType::Mana, Some(0));
        player.unit_mut().set_max_power(PowerType::Mana, 5_000);
        player.unit_mut().set_power(PowerType::Mana, 5_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, _srx) = flume::unbounded();
    let (rtx, _rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("P2156_{name}"),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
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

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        guid.counter() as u32,
        0,
        0,
        1,
        5,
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
    session
}

#[tokio::test]
async fn pacify_silence_cast_interrupt_and_pet_attack_gates() {
    let (spell_store, misc_store) = build_spell_store(vec![
        SpellSpec {
            id: 56_001,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                1,
                56_001,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_PACIFY,
                0,
            )],
        },
        SpellSpec {
            id: 56_002,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                2,
                56_002,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_SILENCE,
                0,
            )],
        },
        SpellSpec {
            id: 56_003,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                3,
                56_003,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_PACIFY_SILENCE,
                0,
            )],
        },
        SpellSpec {
            id: 56_010,
            prevention_type: SPELL_PREVENTION_TYPE_SILENCE as i8,
            attr7: 0,
            effects: vec![db2_effect(4, 56_010, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 50)],
        },
        SpellSpec {
            id: 56_011,
            prevention_type: SPELL_PREVENTION_TYPE_PACIFY as i8,
            attr7: 0,
            effects: vec![db2_effect(5, 56_011, SPELL_EFFECT_SCHOOL_DAMAGE, 0, 50)],
        },
    ]);

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let player_guid = ObjectGuid::create_player(0, 56_001);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 0, 0, 0, 100, 56_001);
    let mob_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 3001, 56_002);

    let mut session = build_session(
        Arc::clone(&canonical),
        player_guid,
        "Pacified",
        Arc::clone(&registry),
        spell_store,
        misc_store,
    );

    // Spawn player's pet and bind control.
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut pet = Pet::new(player_guid, PetType::Hunter);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(pet_guid);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(100);
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .set_map(0, 0)
            .unwrap();
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .object_mut()
            .add_to_world();
        pet.creature_mut()
            .unit_mut()
            .set_death_state(DeathState::Alive);
        pet.creature_mut().unit_mut().set_max_health(1_000);
        pet.creature_mut().unit_mut().set_health(1_000);
        map.insert_map_object_record(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();
        map.get_typed_player_mut(player_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .control
            .set_pet_guid(pet_guid);
    }

    let install_cast = |s: &mut WorldSession, spell_id: i32| {
        s.mutate_cast_execution_like_cpp(|st| {
            st.active = Some(SpellCastState {
                spell_id,
                cast_id: ObjectGuid::EMPTY,
                target_guid: mob_guid,
                target_data: SpellCastTargetsLikeCpp::default(),
                cast_start_time: Instant::now(),
                cast_time_ms: 1_500,
                spell_visual: SpellCastVisualLikeCpp::default(),
                metadata: SpellCastMetadata::default(),
            });
        });
    };

    // 1. Pure MOD_PACIFY (25) sets PACIFIED but must NOT interrupt an active cast.
    install_cast(&mut session, 56_011);
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            56_001,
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
        session
            .mutate_cast_execution_like_cpp(|st| st.active.is_some())
            .unwrap_or(false),
        "MOD_PACIFY must NOT interrupt active casts"
    );

    // 2. While owner is PACIFIED, pet COMMAND_ATTACK (flag=ACT_COMMAND, action=2) is silently ignored.
    let attack_action = (u32::from(ACT_COMMAND_LIKE_CPP) << 24) | 2_u32;
    let make_pet_action_pkt = || {
        let mut wire = wow_packet::WorldPacket::new_empty();
        wire.write_packed_guid(&pet_guid);
        wire.write_uint32(attack_action);
        wire.write_packed_guid(&mob_guid);
        wire.write_float(0.0);
        wire.write_float(0.0);
        wire.write_float(0.0);
        wow_packet::WorldPacket::from_bytes(wire.data())
    };
    let mut pet_ops = CombatHandlerCxLikeCpp::new(session.hub_mut());
    pet_ops.handle_pet_action(make_pet_action_pkt()).await;
    drop(pet_ops);
    let pet_attacking = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_pet(pet_guid)
        .unwrap()
        .creature()
        .unit()
        .attacking();
    assert_eq!(
        pet_attacking, None,
        "Pacified owner must not command pet to attack"
    );

    // Remove MOD_PACIFY -> pet COMMAND_ATTACK now succeeds!
    let _ = session.remove_aura(0);
    sync_player_cc_unit_flags_like_cpp(&mut session);
    let mut pet_ops = CombatHandlerCxLikeCpp::new(session.hub_mut());
    pet_ops.handle_pet_action(make_pet_action_pkt()).await;
    drop(pet_ops);
    let pet_attacking_after = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_pet(pet_guid)
        .unwrap()
        .creature()
        .unit()
        .attacking();
    assert_eq!(pet_attacking_after, Some(mob_guid));

    // 3. MOD_SILENCE (27) does NOT interrupt non-silence spell (56_011) but DOES interrupt silence-prevented spell (56_010).
    install_cast(&mut session, 56_011);
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            56_002,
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
        session
            .mutate_cast_execution_like_cpp(|st| st.active.is_some())
            .unwrap_or(false),
        "MOD_SILENCE must NOT interrupt spells without SPELL_PREVENTION_TYPE_SILENCE"
    );

    install_cast(&mut session, 56_010);
    sync_player_cc_unit_flags_like_cpp(&mut session);
    assert!(
        session
            .mutate_cast_execution_like_cpp(|st| st.active.is_none())
            .unwrap_or(false),
        "MOD_SILENCE must interrupt spells with SPELL_PREVENTION_TYPE_SILENCE"
    );

    // 4. MOD_PACIFY_SILENCE (60) sets BOTH flags and interrupts SPELL_PREVENTION_TYPE_SILENCE casts.
    let _ = session.remove_aura(0);
    sync_player_cc_unit_flags_like_cpp(&mut session);
    install_cast(&mut session, 56_010);
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            56_003,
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
        session
            .mutate_cast_execution_like_cpp(|st| st.active.is_none())
            .unwrap_or(false)
    );
    let flags = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| p.unit().unit_flags_like_cpp())
        .unwrap();
    assert!(flags.contains(UnitFlags::PACIFIED | UnitFlags::SILENCED));
}

#[tokio::test]
async fn fixate_total_threat_spirit_of_redemption_prevents_fleeing_and_prevent_resurrection() {
    let (spell_store, misc_store) = build_spell_store(vec![
        SpellSpec {
            id: 56_101,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                1,
                56_101,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_FIXATE,
                0,
            )],
        },
        SpellSpec {
            id: 56_102,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                2,
                56_102,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_TOTAL_THREAT,
                -500,
            )],
        },
        SpellSpec {
            id: 56_103,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                3,
                56_103,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_SPIRIT_OF_REDEMPTION,
                0,
            )],
        },
        SpellSpec {
            id: 56_104,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                4,
                56_104,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_PREVENTS_FLEEING,
                0,
            )],
        },
        SpellSpec {
            id: 56_105,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                5,
                56_105,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_MOD_FEAR,
                0,
            )],
        },
        SpellSpec {
            id: 56_106,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(
                6,
                56_106,
                SPELL_EFFECT_APPLY_AURA,
                SPELL_AURA_PREVENT_RESURRECTION,
                0,
            )],
        },
        SpellSpec {
            id: 56_107,
            prevention_type: 0,
            attr7: 0,
            effects: vec![db2_effect(7, 56_107, SPELL_EFFECT_RESURRECT, 0, 50)],
        },
        SpellSpec {
            id: 56_108,
            prevention_type: 0,
            attr7: SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA,
            effects: vec![db2_effect(8, 56_108, SPELL_EFFECT_RESURRECT, 0, 50)],
        },
    ]);

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let p1_guid = ObjectGuid::create_player(0, 56_101);
    let p2_guid = ObjectGuid::create_player(0, 56_102);
    let mob_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 3001, 56_101);

    let mut p1 = build_session(
        Arc::clone(&canonical),
        p1_guid,
        "Tank",
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );
    let mut p2 = build_session(
        Arc::clone(&canonical),
        p2_guid,
        "Healer",
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );

    // Spawn creature with threat for both p1 (100) and p2 (1_000).
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(mob_guid);
        c.unit_mut().world_mut().object_mut().set_entry(3001);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().object_mut().add_to_world();
        c.unit_mut().set_death_state(DeathState::Alive);
        c.unit_mut().set_max_health(5_000);
        c.unit_mut().set_health(5_000);
        c.set_ai_identity_runtime(3001, 14, 0, 0);
        let combat = &mut c.unit_mut().subsystems_mut().combat;
        combat.add_threat(p1_guid, 100.0);
        combat.add_threat(p2_guid, 1_000.0);
        map.insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    // 1. MOD_FIXATE (128): creature fixates p1 even though p2 has 10x higher threat and p1 is Suppressed.
    p1.apply_aura_with_effect_mask_and_provenance_like_cpp(
        56_101,
        mob_guid,
        10_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    {
        let mut mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        let combat = &mut c.unit_mut().subsystems_mut().combat;
        assert_eq!(combat.fixate_guid, Some(p1_guid));
        combat.set_threat_online_state(p1_guid, ThreatOnlineState::Suppressed);
        assert_eq!(
            combat.reselect_victim(&HashSet::new()),
            Some(p1_guid),
            "Fixate must hold while Suppressed (`ThreatManager.cpp:594-596`)"
        );
        combat.set_threat_online_state(p1_guid, ThreatOnlineState::Online);
    }
    let _ = p1.remove_aura(0);
    {
        let mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert_eq!(c.unit().subsystems().combat.fixate_guid, None);
    }

    // 2. MOD_TOTAL_THREAT (103, -500 Fade): reduces p2's effective threat 1000 -> 500, restores 1000 on remove.
    p2.apply_aura_with_effect_mask_and_provenance_like_cpp(
        56_102,
        p2_guid,
        10_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    {
        let mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        let tref = c.unit().subsystems().combat.threat_ref(p2_guid).unwrap();
        assert_eq!(tref.temp_modifier, -500);
        assert_eq!(tref.threat(), 500.0);
    }
    let _ = p2.remove_aura(0);
    {
        let mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        let tref = c.unit().subsystems().combat.threat_ref(p2_guid).unwrap();
        assert_eq!(tref.temp_modifier, 0);
        assert_eq!(tref.threat(), 1_000.0);
    }

    // 3. PREVENTS_FLEEING (92): cancels non-fear FLEEING, blocks SmartAI FleeForAssist, preserves MOD_FEAR.
    {
        let mut mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        c.unit_mut().set_unit_flags_like_cpp(UnitFlags::FLEEING);
        c.unit_mut()
            .subsystems_mut()
            .auras
            .applied_auras
            .push(AppliedAuraRef::new(56_104, p1_guid, 0, 1));
    }
    sync_creature_cc_unit_flags_like_cpp(&mut p1, mob_guid);
    {
        let mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert!(
            !c.unit().unit_flags_like_cpp().contains(UnitFlags::FLEEING),
            "PREVENTS_FLEEING (92) must clear non-fear FLEEING"
        );
    }
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![SmartScriptHolder {
        entry_or_guid: 3001,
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
        action_type: SmartActionType::FleeForAssist as u8,
        action_params: [0; 7],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }]));
    let smart_cats = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(scripts);
    let smart_out = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: 0,
        admitted_creatures: vec![(0, 0, mob_guid)],
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: vec![CreatureAttackStartLikeCppCommand {
            attacker_guid: mob_guid,
            victim_guid: p1_guid,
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
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &smart_out,
        &smart_cats,
        &canonical,
        &registry,
        |_| None,
        None,
    );
    {
        let mut mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(mob_guid)
            .unwrap();
        assert!(
            !c.unit().unit_flags_like_cpp().contains(UnitFlags::FLEEING),
            "SmartAI FleeForAssist must be blocked while PREVENTS_FLEEING (92) is active"
        );
        // Adding MOD_FEAR (7) alongside PREVENTS_FLEEING (92) preserves FLEEING!
        c.unit_mut()
            .subsystems_mut()
            .auras
            .applied_auras
            .push(AppliedAuraRef::new(56_105, p1_guid, 1, 1));
    }
    sync_creature_cc_unit_flags_like_cpp(&mut p1, mob_guid);
    {
        let mgr = canonical.lock().unwrap();
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        assert!(
            c.unit().unit_flags_like_cpp().contains(UnitFlags::FLEEING),
            "PREVENTS_FLEEING (92) must NOT override SPELL_AURA_MOD_FEAR (7)"
        );
    }

    // 4. SPIRIT_OF_REDEMPTION (176): apply stands sitting player up; remove transitions alive -> JustDied.
    let _ = SessionHubHostLikeCpp::core(&p2).with_owned_player_mut_like_cpp(|p| {
        p.unit_mut()
            .set_stand_state_like_cpp(UnitStandStateType::Sit);
    });
    p2.apply_aura_with_effect_mask_and_provenance_like_cpp(
        56_103,
        p2_guid,
        15_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    let stand_after = SessionHubHostLikeCpp::core(&p2)
        .with_owned_player_like_cpp(|p| p.unit().stand_state_like_cpp())
        .unwrap();
    assert_eq!(stand_after, UnitStandStateType::Stand);
    let _ = p2.remove_aura(0);
    let death_after = SessionHubHostLikeCpp::core(&p2)
        .with_owned_player_like_cpp(|p| p.unit().death_state())
        .unwrap();
    assert_eq!(
        death_after,
        DeathState::JustDied,
        "Removing Spirit of Redemption must kill alive player"
    );

    // 5. PREVENT_RESURRECTION (314): dynamic PLAYER_LOCAL_FLAG_RELEASE_TIMER toggle + cast-time gate.
    assert!(wow_world_entities::kill_player_like_cpp(&mut p2, &Default::default()).await);
    let local_before = SessionHubHostLikeCpp::core(&p2)
        .with_owned_player_like_cpp(|p| p.gameplay_state().active_local_flags)
        .unwrap();
    assert_ne!(local_before & PLAYER_LOCAL_FLAG_RELEASE_TIMER, 0);

    p2.apply_aura_with_effect_mask_and_provenance_like_cpp(
        56_106,
        p1_guid,
        30_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    let local_with_314 = SessionHubHostLikeCpp::core(&p2)
        .with_owned_player_like_cpp(|p| p.gameplay_state().active_local_flags)
        .unwrap();
    assert_eq!(
        local_with_314 & PLAYER_LOCAL_FLAG_RELEASE_TIMER,
        0,
        "Applying PREVENT_RESURRECTION (314) must clear PLAYER_LOCAL_FLAG_RELEASE_TIMER"
    );

    let client_meta = SpellCastMetadata {
        from_client: true,
        ..SpellCastMetadata::default()
    };
    // Normal resurrection spell 56_107 is blocked by 314 (`TargetCannotBeResurrected`).
    let res_normal = spell_store.get(56_107).unwrap();
    assert!(
        !check_client_cast_prerequisites_like_cpp(
            &mut p1,
            res_normal,
            ObjectGuid::EMPTY,
            &SpellCastVisual::default(),
            p2_guid,
            None,
            0,
            true,
            client_meta.clone(),
        ),
        "Normal resurrection must be rejected while target has PREVENT_RESURRECTION (314)"
    );
    // Bypass resurrection spell 56_108 (SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA) is allowed!
    let res_bypass = spell_store.get(56_108).unwrap();
    assert!(
        check_client_cast_prerequisites_like_cpp(
            &mut p1,
            res_bypass,
            ObjectGuid::EMPTY,
            &SpellCastVisual::default(),
            p2_guid,
            None,
            0,
            true,
            client_meta.clone(),
        ),
        "SPELL_ATTR7_BYPASS_NO_RESURRECT_AURA must bypass PREVENT_RESURRECTION (314)"
    );

    // Removing 314 from dead player on non-instanceable map 0 restores PLAYER_LOCAL_FLAG_RELEASE_TIMER
    // and allows normal resurrection again.
    let _ = p2.remove_aura(0);
    let local_restored = SessionHubHostLikeCpp::core(&p2)
        .with_owned_player_like_cpp(|p| p.gameplay_state().active_local_flags)
        .unwrap();
    assert_ne!(
        local_restored & PLAYER_LOCAL_FLAG_RELEASE_TIMER,
        0,
        "Removing PREVENT_RESURRECTION (314) on non-instanceable map must restore PLAYER_LOCAL_FLAG_RELEASE_TIMER"
    );
    assert!(
        check_client_cast_prerequisites_like_cpp(
            &mut p1,
            res_normal,
            ObjectGuid::EMPTY,
            &SpellCastVisual::default(),
            p2_guid,
            None,
            0,
            true,
            client_meta,
        ),
        "Normal resurrection must succeed once PREVENT_RESURRECTION (314) is removed"
    );
}
