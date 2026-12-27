// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.160 end-to-end integration tests:
//! 1. `CMSG_LEARN_PREVIEW_TALENTS` (`SkillHandler.cpp:35-41`): full `Player::LearnTalent`
//!    validation (`Talent.db2` / `TalentTab.db2`, prerequisites, class mask, point spend, spell
//!    learn) and unconditional `SMSG_UPDATE_TALENT_DATA` emission.
//! 2. `CMSG_REMOVE_GLYPH` (`SkillHandler.cpp:89-106`): `GlyphProperties.db2` lookup,
//!    `RemoveAurasDueToSpell(gp->SpellID)`, slot clear, and `SMSG_UPDATE_TALENT_DATA`.
//! 3. `CMSG_UNLEARN_SKILL` (`SkillHandler.cpp:72-79`, `Player.cpp:5753-5776`):
//!    `SkillRaceClassInfo` `SKILL_FLAG_UNLEARNABLE (0x20)` guard, recursive child skill-line
//!    clearing (`New -> Unchanged`, loaded `-> Deleted`), `SkillLineAbility` spell removal,
//!    and `UpdateObject` VALUES skill publication.
//! 4. `CMSG_BATTLEMASTER_HELLO` (`BattleGroundHandler.cpp:43-64`): creature movement pause,
//!    `home_position` update, `battlemaster_entry` lookup, `GetBGAccessByLevel` notification on
//!    under-level players, and `SMSG_BATTLEFIELD_LIST` (`pvp_anywhere = false`,
//!    `battlemaster_guid = unit`) on eligible players.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::unit::NPCFlags1;
use wow_constants::{ClientOpcodes, DeathState, Gender, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::progression_rewards::{NumTalentsAtLevelEntry, NumTalentsAtLevelStore};
use wow_data::spell::spell_effect_types;
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    BATTLEGROUND_WS_LIKE_CPP, BattlemasterListEntry, BattlemasterListStore, DifficultyStore,
    EffectiveCoreSpellDb2StoresLikeCpp, GlyphPropertiesEntry, GlyphPropertiesStore,
    MAP_BATTLEGROUND_LIKE_CPP, SKILL_FLAG_UNLEARNABLE_LIKE_CPP, SkillLineAbilityRecord,
    SkillLineEntry, SkillLineStore, SkillRaceClassInfoRecord, SkillStore, SpellCategoryStore,
    SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellStore, SpellXSpellVisualStore,
    TalentEntry, TalentTabEntry, TalentTabStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, PlayerSkillLoadState,
    PlayerSkillRecord,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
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
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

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

fn build_hydrated_spell_store(spell_ids: &[i32]) -> (Arc<SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        spell_ids.iter().map(|&id| (id as u32, 0u8)),
    );
    let mut cats = Vec::new();
    let mut miscs = Vec::new();
    let mut effs = Vec::new();
    for (idx, &spell_id) in spell_ids.iter().enumerate() {
        store.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(4),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_aura: 4,
                    ..Default::default()
                }],
            },
        );
        let row_id = 98_000 + idx as u32;
        cats.push(SpellCategoriesEntry {
            id: row_id,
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
            id: row_id,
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
            spell_id: spell_id as u32,
        });
        effs.push(SpellEffectDb2Entry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_aura: 4,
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
            effect_base_points: 0,
            effect_die_sides: 0,
            effect_misc_value: [0, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [1, 0],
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

fn attach_session(
    guid: ObjectGuid,
    level: u8,
    race: u8,
    class: u8,
    canonical: Arc<Mutex<MapManager>>,
    registry: Arc<PlayerRegistry>,
    spell_store: Arc<SpellStore>,
    spell_misc_store: Arc<SpellMiscStore>,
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
    let pos = Position::new(100.0, 200.0, 10.0, 0.0);

    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Player::new(Some(guid.counter() as u64), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_race_class_gender(race, class, Gender::Male);
        player.unit_mut().set_level(level);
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
        "SkillTester",
        guid.counter() as u32,
        0,
        0,
        race,
        class,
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
        "P2160_TEST".into(),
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
    session.set_creature_aggro_config_like_cpp(wow_world::session::CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
        ..Default::default()
    });
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);
    (session, srx, rrx)
}

#[tokio::test]
async fn learn_preview_talents_and_remove_glyph_match_cpp_skill_handler() {
    let talent_a_spell = 61_001i32;
    let talent_b_spell = 61_002i32;
    let glyph_spell = 61_050i32;
    let (spell_store, spell_misc_store) =
        build_hydrated_spell_store(&[talent_a_spell, talent_b_spell, glyph_spell]);

    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(1, 61_001);

    // Human (race=1) Warrior (class=1, class_mask=1), level 80.
    let (mut session, srx, _rrx) = attach_session(
        guid,
        80,
        1,
        1,
        Arc::clone(&canonical),
        Arc::clone(&registry),
        spell_store,
        spell_misc_store,
    );

    let mut talent_a_ranks = [0; 9];
    talent_a_ranks[0] = talent_a_spell;
    let talent_a = TalentEntry {
        id: 101,
        description: String::new(),
        tier_id: 0,
        flags: 0,
        column_index: 0,
        tab_id: 10,
        class_id: 1,
        spec_id: 0,
        spell_id: talent_a_spell,
        overrides_spell_id: 0,
        required_spell_id: 0,
        category_mask: [0; 2],
        spell_rank: talent_a_ranks,
        prereq_talent: [0; 3],
        prereq_rank: [0; 3],
    };
    let mut talent_b_ranks = [0; 9];
    talent_b_ranks[0] = talent_b_spell;
    let talent_b = TalentEntry {
        id: 102,
        description: String::new(),
        tier_id: 0,
        flags: 0,
        column_index: 1,
        tab_id: 10,
        class_id: 1,
        spec_id: 0,
        spell_id: talent_b_spell,
        overrides_spell_id: 0,
        required_spell_id: 0,
        category_mask: [0; 2],
        spell_rank: talent_b_ranks,
        prereq_talent: [101, 0, 0],
        prereq_rank: [0, 0, 0],
    };
    session.set_talent_store(Arc::new(wow_data::TalentStore::from_entries([
        talent_a, talent_b,
    ])));
    session.set_num_talents_at_level_store(Arc::new(NumTalentsAtLevelStore::from_entries([
        NumTalentsAtLevelEntry {
            id: 80,
            num_talents: 71,
            num_talents_death_knight: 71,
            num_talents_demon_hunter: 71,
        },
    ])));
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        let mut rt = p.talent_runtime_like_cpp().clone();
        rt.mark_talents_loaded_like_cpp();
        rt.mark_glyphs_loaded_like_cpp();
        rt.set_glyph_like_cpp(0, 0, 311);
        rt.set_glyph_like_cpp(0, 1, 999); // unknown in GlyphPropertiesStore
        p.replace_talent_runtime_like_cpp(rt);
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id: glyph_spell,
                difficulty_id: 0,
                caster_guid: guid,
                slot: 2,
                duration_total: -1,
                duration_remaining: -1,
                stack_count: 1,
                aura_flags: 0x100,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
    });

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.player_bootstrap = Arc::new(wow_world_core::session::PlayerBootstrapCatalogsLikeCpp {
        talent_tabs: Arc::new(TalentTabStore::from_entries([TalentTabEntry {
            id: 10,
            name: "Arms".into(),
            background_file: String::new(),
            order_index: 0,
            race_mask: 0,
            class_mask: 1, // Warrior
            pet_talent_mask: 0,
            spell_icon_id: 0,
        }])),
        glyph_properties: Arc::new(GlyphPropertiesStore::from_entries([GlyphPropertiesEntry {
            id: 311,
            spell_id: glyph_spell as u32,
            glyph_type: 0,
            glyph_exclusive_category_id: 0,
            spell_icon_file_data_id: 0,
            glyph_slot_flags: 0,
        }])),
        ..Default::default()
    });

    // 1. LearnPreviewTalents: learning talent 102 BEFORE prereq 101 fails for 102,
    //    yet still emits SMSG_UPDATE_TALENT_DATA per SkillHandler.cpp:40.
    let make_preview_pkt = |items: &[(u32, u8)]| {
        let mut w = WorldPacket::new_empty();
        w.write_uint32(items.len() as u32);
        for &(tid, rank) in items {
            w.write_uint32(tid);
            w.write_uint8(rank);
        }
        WorldPacket::from_bytes(w.data())
    };
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::LearnPreviewTalents,
        make_preview_pkt(&[(102, 0)]),
    )
    .await;
    let ops_bad = drain_opcodes(&srx);
    assert!(
        ops_bad
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateTalentData as u16),
        "LearnPreviewTalents must always send SMSG_UPDATE_TALENT_DATA"
    );
    let known_after_bad = wow_world_spell::known_spells_like_cpp(&session);
    assert!(
        !known_after_bad.contains(&talent_b_spell),
        "prerequisite check must reject talent 102 before talent 101"
    );

    // 2. LearnPreviewTalents: valid order [101 rank 0, 102 rank 0] learns BOTH spells & updates talent_runtime.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::LearnPreviewTalents,
        make_preview_pkt(&[(101, 0), (102, 0)]),
    )
    .await;
    let ops_ok = drain_opcodes(&srx);
    assert!(
        ops_ok
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateTalentData as u16),
        "LearnPreviewTalents must send SMSG_UPDATE_TALENT_DATA"
    );
    let known_after_ok = wow_world_spell::known_spells_like_cpp(&session);
    assert!(known_after_ok.contains(&talent_a_spell));
    assert!(known_after_ok.contains(&talent_b_spell));

    // 3. RemoveGlyph on slot 1 (unknown glyph 999 in populated GlyphPropertiesStore): rejected, slot unchanged.
    let make_remove_glyph = |slot: u8| {
        let mut w = WorldPacket::new_empty();
        w.write_uint8(slot);
        WorldPacket::from_bytes(w.data())
    };
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::RemoveGlyph,
        make_remove_glyph(1),
    )
    .await;
    assert!(drain_opcodes(&srx).is_empty());
    let slot1_glyph = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            p.talent_runtime_like_cpp().glyph_groups_snapshot_like_cpp()[0][1]
        })
        .unwrap();
    assert_eq!(slot1_glyph, 999);

    // 4. RemoveGlyph on slot 0 (valid glyph 311 -> spell 61_050): removes aura, clears slot 0, sends UpdateTalentData.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::RemoveGlyph,
        make_remove_glyph(0),
    )
    .await;
    let glyph_ops = drain_opcodes(&srx);
    assert!(
        glyph_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateTalentData as u16),
        "RemoveGlyph must emit SMSG_UPDATE_TALENT_DATA"
    );
    let (slot0_glyph, has_glyph_aura) = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            (
                p.talent_runtime_like_cpp().glyph_groups_snapshot_like_cpp()[0][0],
                p.unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .contains_key(&2),
            )
        })
        .unwrap();
    assert_eq!(slot0_glyph, 0);
    assert!(
        !has_glyph_aura,
        "RemoveGlyph must remove the GlyphProperties.db2 aura"
    );
}

#[tokio::test]
async fn unlearn_skill_enforces_flag_clears_child_skills_unlearns_spells_and_publishes_values() {
    let prof_spell = 61_201i32;
    let child_spell = 61_202i32;
    let class_spell = 61_203i32;
    let (spell_store, spell_misc_store) =
        build_hydrated_spell_store(&[prof_spell, child_spell, class_spell]);

    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let guid = ObjectGuid::create_player(1, 61_002);

    let (mut session, srx, _rrx) = attach_session(
        guid,
        80,
        1,
        1,
        Arc::clone(&canonical),
        Arc::clone(&registry),
        spell_store,
        spell_misc_store,
    );

    let skill_store = SkillStore::from_skill_line_abilities_and_race_class_like_cpp(
        vec![
            SkillLineAbilityRecord {
                id: 1,
                race_mask: -1,
                skill_line: 164, // Blacksmithing
                spell: prof_spell,
                min_skill_line_rank: 1,
                class_mask: -1,
                supercedes_spell: 0,
                acquire_method: 0,
                trivial_rank_high: 0,
                trivial_rank_low: 0,
                flags: 0,
                num_skill_ups: 0,
                skillup_skill_line_id: 0,
            },
            SkillLineAbilityRecord {
                id: 2,
                race_mask: -1,
                skill_line: 978, // Child skill line
                spell: child_spell,
                min_skill_line_rank: 1,
                class_mask: -1,
                supercedes_spell: 0,
                acquire_method: 0,
                trivial_rank_high: 0,
                trivial_rank_low: 0,
                flags: 0,
                num_skill_ups: 0,
                skillup_skill_line_id: 0,
            },
            SkillLineAbilityRecord {
                id: 3,
                race_mask: -1,
                skill_line: 26, // Arms (NOT unlearnable)
                spell: class_spell,
                min_skill_line_rank: 1,
                class_mask: -1,
                supercedes_spell: 0,
                acquire_method: 0,
                trivial_rank_high: 0,
                trivial_rank_low: 0,
                flags: 0,
                num_skill_ups: 0,
                skillup_skill_line_id: 0,
            },
        ],
        vec![
            SkillRaceClassInfoRecord {
                id: 1,
                race_mask: -1,
                skill_id: 164,
                class_mask: -1,
                flags: SKILL_FLAG_UNLEARNABLE_LIKE_CPP,
                availability: 0,
                min_level: 1,
                skill_tier_id: 0,
            },
            SkillRaceClassInfoRecord {
                id: 2,
                race_mask: -1,
                skill_id: 26,
                class_mask: -1,
                flags: 0, // NOT unlearnable
                availability: 1,
                min_level: 1,
                skill_tier_id: 0,
            },
        ],
    );
    let skill_line_store = SkillLineStore::from_entries([
        SkillLineEntry {
            id: 164,
            display_name: "Blacksmithing".into(),
            alternate_verb: String::new(),
            description: String::new(),
            horde_display_name: String::new(),
            override_source_info_display_name: String::new(),
            category_id: 11,
            spell_icon_file_id: 0,
            can_link: 0,
            parent_skill_line_id: 0,
            parent_tier_index: 0,
            flags: 0,
            spell_book_spell_id: 0,
        },
        SkillLineEntry {
            id: 978,
            display_name: "Armorsmith".into(),
            alternate_verb: String::new(),
            description: String::new(),
            horde_display_name: String::new(),
            override_source_info_display_name: String::new(),
            category_id: 11,
            spell_icon_file_id: 0,
            can_link: 0,
            parent_skill_line_id: 164,
            parent_tier_index: 0,
            flags: 0,
            spell_book_spell_id: 0,
        },
    ]);
    session.set_skill_store(Arc::new(skill_store));
    session.set_skill_line_store(Arc::new(skill_line_store));
    session.set_skill_tiers_store(Arc::new(
        wow_data::SkillTiersStoreLikeCpp::from_rows_like_cpp([]),
    ));

    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.replace_represented_skill_records_like_cpp(
            vec![
                (
                    164,
                    PlayerSkillRecord {
                        skill_line_id: 164,
                        step: 1,
                        current_value: 300,
                        max_value: 300,
                        profession_slot: 0,
                        state: PlayerSkillLoadState::Unchanged,
                    },
                ),
                (
                    978,
                    PlayerSkillRecord {
                        skill_line_id: 978,
                        step: 1,
                        current_value: 1,
                        max_value: 1,
                        profession_slot: -1,
                        state: PlayerSkillLoadState::New,
                    },
                ),
                (
                    26,
                    PlayerSkillRecord {
                        skill_line_id: 26,
                        step: 0,
                        current_value: 1,
                        max_value: 1,
                        profession_slot: -1,
                        state: PlayerSkillLoadState::Unchanged,
                    },
                ),
            ],
            true,
            true,
        );
    });
    wow_world_spell::learn_dependent_known_spell_like_cpp(&mut session, prof_spell);
    wow_world_spell::learn_dependent_known_spell_like_cpp(&mut session, child_spell);
    wow_world_spell::learn_dependent_known_spell_like_cpp(&mut session, class_spell);

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let make_unlearn = |skill: u32| {
        let mut w = WorldPacket::new_empty();
        w.write_uint32(skill);
        WorldPacket::from_bytes(w.data())
    };

    // 1. Negative: Arms (26) lacks SKILL_FLAG_UNLEARNABLE -> untouched, no packets.
    let _ = drain_opcodes(&srx);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UnlearnSkill,
        make_unlearn(26),
    )
    .await;
    assert!(drain_opcodes(&srx).is_empty());
    assert!(wow_world_spell::known_spells_like_cpp(&session).contains(&class_spell));

    // 2. Positive: Blacksmithing (164) unlearns both 164 (Deleted) and child 978 (New -> Unchanged),
    //    unlearns prof_spell & child_spell, keeps class_spell, and publishes UpdateObject VALUES.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UnlearnSkill,
        make_unlearn(164),
    )
    .await;
    let ops = drain_opcodes(&srx);
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "UnlearnSkill must publish UpdateObject skill values"
    );
    let known = wow_world_spell::known_spells_like_cpp(&session);
    assert!(!known.contains(&prof_spell));
    assert!(!known.contains(&child_spell));
    assert!(known.contains(&class_spell));

    let states: Vec<(u32, u16, PlayerSkillLoadState)> = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            p.skill_records_like_cpp()
                .iter()
                .map(|r| (r.skill_line_id, r.current_value, r.state))
                .collect()
        })
        .unwrap();
    assert!(states.contains(&(164, 0, PlayerSkillLoadState::Deleted)));
    assert!(states.contains(&(978, 0, PlayerSkillLoadState::Unchanged)));
    assert!(states.contains(&(26, 1, PlayerSkillLoadState::Unchanged)));
}

#[tokio::test]
async fn battlemaster_hello_pauses_npc_enforces_level_and_sends_battlefield_list() {
    let (spell_store, spell_misc_store) = build_hydrated_spell_store(&[]);
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);

    let bm_entry = 19_855u32;
    let bm_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, bm_entry, 7);
    let bm_pos = Position::new(102.0, 200.0, 10.0, 1.5);
    let orig_home = Position::new(50.0, 50.0, 10.0, 0.0);
    {
        let mut creature = Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(bm_guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(bm_entry);
        creature.unit_mut().world_mut().set_map(0, 0).unwrap();
        creature.unit_mut().world_mut().relocate(bm_pos);
        creature.set_ai_home_position(orig_home);
        creature.set_npc_flags_runtime_like_cpp(NPCFlags1::BATTLE_MASTER.bits());
        let _ = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap());
    }

    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let low_guid = ObjectGuid::create_player(1, 61_010);
    let high_guid = ObjectGuid::create_player(1, 61_011);

    let (mut low_session, low_srx, low_rrx) = attach_session(
        low_guid,
        5, // WSG min_level = 10 -> rejected!
        1,
        1,
        Arc::clone(&canonical),
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&spell_misc_store),
    );
    let (mut high_session, high_srx, high_rrx) = attach_session(
        high_guid,
        80,
        1,
        1,
        Arc::clone(&canonical),
        Arc::clone(&registry),
        spell_store,
        spell_misc_store,
    );

    let mut bm_store = BattlemasterListStore::from_entries([BattlemasterListEntry {
        id: BATTLEGROUND_WS_LIKE_CPP,
        instance_type: MAP_BATTLEGROUND_LIKE_CPP,
        holiday_world_state: 0,
        flags: 0,
    }]);
    bm_store.insert_battlemaster_npc_entry_like_cpp(bm_entry, BATTLEGROUND_WS_LIKE_CPP);

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.battlemaster_lists = Arc::new(bm_store);

    let make_hello = |unit: ObjectGuid| {
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&unit);
        WorldPacket::from_bytes(w.data())
    };

    // 1. Under-level player (level 5 < WSG min_level 10): pauses NPC, updates home_position,
    //    sends SMSG_NOTIFICATION, and does NOT send SMSG_BATTLEFIELD_LIST.
    let _ = drain_opcodes(&low_srx);
    let _ = drain_opcodes(&low_rrx);
    dispatch(
        &mut low_session,
        &catalogs,
        ClientOpcodes::BattlemasterHello,
        make_hello(bm_guid),
    )
    .await;
    let _low_inst = drain_opcodes(&low_srx);
    let low_realm = drain_opcodes(&low_rrx);
    assert!(
        low_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PrintNotification as u16),
        "under-level BattlemasterHello must send SMSG_PRINT_NOTIFICATION"
    );
    assert!(
        !low_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldList as u16),
        "under-level BattlemasterHello must not send SMSG_BATTLEFIELD_LIST"
    );
    let new_home = {
        let guard = canonical.lock().unwrap();
        guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(bm_guid)
            .unwrap()
            .ai_home_position()
    };
    assert_eq!(new_home, bm_pos);

    // 2. Eligible level-80 player receives SMSG_BATTLEFIELD_LIST on CONNECTION_TYPE_REALM!
    let _ = drain_opcodes(&high_srx);
    let _ = drain_opcodes(&high_rrx);
    dispatch(
        &mut high_session,
        &catalogs,
        ClientOpcodes::BattlemasterHello,
        make_hello(bm_guid),
    )
    .await;
    let high_realm = drain_opcodes(&high_rrx);
    assert!(
        high_realm
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldList as u16),
        "eligible BattlemasterHello must emit SMSG_BATTLEFIELD_LIST on CONNECTION_TYPE_REALM"
    );
}
