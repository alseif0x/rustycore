// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.153 end-to-end integration tests (`L4` / `L18` / `#48`):
//! 1. Stealth & Invisibility visibility sync (`16`/`17`/`18`/`19`/`154`/`228`,
//!    `SpellAuraEffects.cpp:1476-1656`, `Object.cpp:1516-1744`):
//!    - `MOD_STEALTH_LEVEL (154)` modifies stealth strength without flagging `stealth_flags`.
//!    - `MOD_STEALTH (16)` hides from non-group viewers and sets `UNIT_VIS_FLAGS_STEALTHED`.
//!    - `DETECT_STEALTH (228)` unconditionally detects matching stealth type only.
//!    - `MOD_INVISIBILITY (18)` / `MOD_INVISIBILITY_DETECT (19)` hide/reveal while
//!      preserving `INVISIBILITY_DRUNK (6)` owned by `Player::SetDrunkValue`.
//!    - `Player::IsAlwaysDetectableFor` (`Player.cpp:23066-23079`): groupmates detect
//!      stealthed/invisible party members (including `Challenged` duels), EXCEPT when
//!      actively dueling (`InProgress`).
//! 2. Stat-conversion & AP/SP/armor live recalc (`stat_application.rs`):
//!    - Applying/removing `SPELL_AURA_MOD_STAT (29)`,
//!      `SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT (174)`,
//!      `SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT (182)`, and
//!      `SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT (366)` automatically refreshes
//!      live `PlayerEffectiveCombatStatsLikeCpp` without altering max HP/mana (except stamina).
//! 3. Remaining achievement criteria:
//!    - `WinDuel (76)` & `LoseDuel (77)` fire on `InProgress` duel surrender (`DUEL_WON`)
//!      and NOT on `Challenged` cancel (`DUEL_INTERRUPTED`).
//!    - `MostMoneyOwned (86)` (`Highest`) fires on money gain (and never drops on spend).
//!    - `MoneyLootedFromCreatures (67)` fires on loot payouts without double-counting
//!      legacy `LOOT_MONEY_CRITERION (4093)`.
//!    - `HonorableKillsForGuild (135)` & `CompleteQuestsCountForGuild (134)` strictly
//!      evaluate under `CRITERIA_FLAG_CU_GUILD` via `GuildAchievementRegistryLikeCpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, Gender, PowerType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::{ChrClassesEntry, ChrClassesStore};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_ATTACK_POWER, SPELL_AURA_MOD_INVISIBILITY, SPELL_AURA_MOD_INVISIBILITY_DETECT,
    SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT, SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT,
    SPELL_AURA_MOD_STAT, SPELL_AURA_MOD_STEALTH, SPELL_AURA_MOD_STEALTH_LEVEL,
    SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT,
};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, PlayerLevelStats, PlayerStatsStore,
    SpellCategoryStore, SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
};
use wow_entities::{
    Player, PlayerDuelInfoLikeCpp, PlayerDuelStateLikeCpp, PlayerEffectiveCombatStatsLikeCpp,
    PlayerGroupState,
};
use wow_map::{MapKey, MapManager};
use wow_packet::packets::loot::LootMoneyNotify;
use wow_persistence::{LOOT_MONEY_CRITERION, LootMoneyCriteriaProgress};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_social::guild::{GuildMemberSeed, GuildRegistry};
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
use wow_world_core::session::{
    ACHIEVEMENT_FLAG_GUILD_LIKE_CPP, CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp,
    CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    SessionHubHostLikeCpp, SessionState, global_guild_achievement_registry_like_cpp,
};
use wow_world_entities::visible_other_players_from_registry_like_cpp;
use wow_world_inventory::stage_player_money_change_like_cpp;
use wow_world_loot_ops::apply_durable_represented_loot_money_payout_like_cpp;
use wow_world_social::SessionSocialLimits;
use wow_world_spell::{
    AuraHostLikeCpp, SpellExecutionHostLikeCpp, sync_player_cc_unit_flags_like_cpp,
};

const SPELL_AURA_DETECT_STEALTH_RAW: i32 = 228;

fn db2_effect(
    id: u32,
    spell_id: i32,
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
        effect: SPELL_EFFECT_APPLY_AURA,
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
    specs: Vec<(i32, Vec<SpellEffectDb2Entry>)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, spell_effs)) in specs.into_iter().enumerate() {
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
            prevention_type: 0,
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
    class_id: u8,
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
        let mut player = Box::new(Player::new(Some(guid.counter() as u64), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.set_race_class_gender(1, class_id, Gender::Male);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.unit_mut().set_power_index(PowerType::Mana, Some(0));
        player.unit_mut().set_max_power(PowerType::Mana, 10_000);
        player.unit_mut().set_power(PowerType::Mana, 10_000);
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
        format!("P2153_{name}"),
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
        cat.chr.classes_store = Some(Arc::new(ChrClassesStore::from_entries([ChrClassesEntry {
            id: u32::from(class_id),
            attack_power_per_strength: 2,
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

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        guid.counter() as u32,
        0,
        0,
        1,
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

#[tokio::test]
async fn stealth_invisibility_aura_sync_drunk_preservation_and_group_duel_visibility() {
    const SPELL_STEALTH_LEVEL: i32 = 96_001;
    const SPELL_STEALTH: i32 = 96_002;
    const SPELL_DETECT_STEALTH_0: i32 = 96_003;
    const SPELL_DETECT_STEALTH_1: i32 = 96_004;
    const SPELL_INVIS: i32 = 96_005;
    const SPELL_INVIS_DETECT: i32 = 96_006;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let _ = registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_STEALTH_LEVEL,
            vec![db2_effect(
                1,
                SPELL_STEALTH_LEVEL,
                SPELL_AURA_MOD_STEALTH_LEVEL,
                40,
                0,
                0,
            )],
        ),
        (
            SPELL_STEALTH,
            vec![db2_effect(
                2,
                SPELL_STEALTH,
                SPELL_AURA_MOD_STEALTH,
                420,
                0,
                0,
            )],
        ),
        (
            SPELL_DETECT_STEALTH_0,
            vec![db2_effect(
                3,
                SPELL_DETECT_STEALTH_0,
                SPELL_AURA_DETECT_STEALTH_RAW,
                1,
                0,
                0,
            )],
        ),
        (
            SPELL_DETECT_STEALTH_1,
            vec![db2_effect(
                4,
                SPELL_DETECT_STEALTH_1,
                SPELL_AURA_DETECT_STEALTH_RAW,
                1,
                1,
                0,
            )],
        ),
        (
            SPELL_INVIS,
            vec![db2_effect(
                5,
                SPELL_INVIS,
                SPELL_AURA_MOD_INVISIBILITY,
                300,
                0,
                0,
            )],
        ),
        (
            SPELL_INVIS_DETECT,
            vec![db2_effect(
                6,
                SPELL_INVIS_DETECT,
                SPELL_AURA_MOD_INVISIBILITY_DETECT,
                300,
                0,
                0,
            )],
        ),
    ]);

    let rogue_guid = ObjectGuid::create_player(1, 53_101);
    let seer_guid = ObjectGuid::create_player(1, 53_102);
    let rogue_pos = Position::new(20.0, 0.0, 0.0, 0.0);
    let seer_pos = Position::new(0.0, 0.0, 0.0, 0.0); // facing +X toward rogue at 20yd
    let (mut rogue, _rrx1, _rrx2) = setup_session(
        Arc::clone(&canonical),
        rogue_guid,
        "Rogue",
        rogue_pos,
        4,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );
    let (mut seer, _srx1, _srx2) = setup_session(
        Arc::clone(&canonical),
        seer_guid,
        "Seer",
        seer_pos,
        5,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );

    // 1. MOD_STEALTH_LEVEL (154) alone must NOT flag stealth or hide the player.
    rogue
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_STEALTH_LEVEL,
            rogue_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut rogue);
    let (stealthed_only_level, vis_flags_lvl) = SessionHubHostLikeCpp::core(&rogue)
        .with_owned_player_like_cpp(|p| {
            (
                p.unit().has_stealth_aura_like_cpp(),
                p.unit().vis_flags_like_cpp(),
            )
        })
        .unwrap();
    assert!(
        !stealthed_only_level,
        "154 MOD_STEALTH_LEVEL alone must not set stealth_flags"
    );
    assert_eq!(vis_flags_lvl & 0x02, 0);
    let vis_before = visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0);
    assert!(vis_before.iter().any(|(g, _)| *g == rogue_guid));

    // 2. MOD_STEALTH (16) sets stealth_flags + UNIT_VIS_FLAGS_STEALTHED (0x02) and hides at 20yd.
    rogue
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_STEALTH,
            rogue_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut rogue);
    let (stealthed, vis_flags_st) = SessionHubHostLikeCpp::core(&rogue)
        .with_owned_player_like_cpp(|p| {
            (
                p.unit().has_stealth_aura_like_cpp(),
                p.unit().vis_flags_like_cpp(),
            )
        })
        .unwrap();
    assert!(stealthed);
    assert_ne!(
        vis_flags_st & 0x02,
        0,
        "UNIT_VIS_FLAGS_STEALTHED must be set"
    );
    let vis_hidden = visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0);
    assert!(
        !vis_hidden.iter().any(|(g, _)| *g == rogue_guid),
        "stealthed rogue must be hidden at 20yd"
    );

    // 3. DETECT_STEALTH (228): wrong misc=1 does NOT detect stealth type 0; matching misc=0 DOES.
    seer.apply_aura_with_effect_mask_and_provenance_like_cpp(
        SPELL_DETECT_STEALTH_1,
        seer_guid,
        30_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut seer);
    assert!(
        !visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0)
            .iter()
            .any(|(g, _)| *g == rogue_guid)
    );
    let _ = seer.remove_aura(0);
    seer.apply_aura_with_effect_mask_and_provenance_like_cpp(
        SPELL_DETECT_STEALTH_0,
        seer_guid,
        30_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut seer);
    assert!(
        visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0)
            .iter()
            .any(|(g, _)| *g == rogue_guid)
    );
    let _ = seer.remove_aura(0);
    sync_player_cc_unit_flags_like_cpp(&mut seer);

    // 4. Group visibility bypass (`Player::IsAlwaysDetectableFor`) vs active duel exclusion.
    let groups = Arc::new(GroupRegistry::new());
    let pending = Arc::new(PendingInvites::new());
    let mut group = GroupInfo::new(seer_guid);
    assert!(group.add_member(rogue_guid));
    let group_id = group.group_guid;
    groups.register_group_like_cpp(group_id, group);
    let group_obj_guid = ObjectGuid::new(
        ((HighGuid::Party as i64) << 58) | (1_i64 << 42),
        group_id as i64,
    );
    seer.set_group_registry(Arc::clone(&groups), Arc::clone(&pending));
    seer.set_group_visibility_mode(1);
    for s in [&rogue, &seer] {
        let _ = SessionHubHostLikeCpp::core(s).mutate_canonical_player_like_cpp(|p| {
            p.set_group_like_cpp(Some(PlayerGroupState {
                group_guid: group_obj_guid,
                leader_guid: seer_guid,
                role_mask: 0,
                subgroup: 0,
            }));
        });
    }
    assert!(
        visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0)
            .iter()
            .any(|(g, _)| *g == rogue_guid),
        "party member must detect stealthed groupmate"
    );

    // Challenged duel still allows party bypass; InProgress duel suppresses party bypass!
    let _ = SessionHubHostLikeCpp::core(&rogue).mutate_canonical_player_like_cpp(|p| {
        p.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: seer_guid,
            state: PlayerDuelStateLikeCpp::Challenged,
        }));
    });
    assert!(
        visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0)
            .iter()
            .any(|(g, _)| *g == rogue_guid)
    );

    let _ = SessionHubHostLikeCpp::core(&rogue).mutate_canonical_player_like_cpp(|p| {
        p.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: seer_guid,
            state: PlayerDuelStateLikeCpp::InProgress,
        }));
    });
    assert!(
        !visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0)
            .iter()
            .any(|(g, _)| *g == rogue_guid),
        "active InProgress duel opponent must NOT receive party stealth bypass"
    );
    let _ = SessionHubHostLikeCpp::core(&rogue).mutate_canonical_player_like_cpp(|p| {
        p.clear_duel_like_cpp();
        p.set_group_like_cpp(None);
    });
    let _ = SessionHubHostLikeCpp::core(&seer)
        .mutate_canonical_player_like_cpp(|p| p.set_group_like_cpp(None));

    // 5. Invisibility (18) + InvisibilityDetect (19) + INVISIBILITY_DRUNK (6) preservation.
    let _ = rogue.remove_aura(1);
    let _ = rogue.remove_aura(0);
    rogue
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_INVIS,
            rogue_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut rogue);
    assert!(
        !visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0)
            .iter()
            .any(|(g, _)| *g == rogue_guid)
    );

    let _ = SessionHubHostLikeCpp::core(&seer).mutate_canonical_player_like_cpp(|p| {
        let _ = p.set_drunk_value_like_cpp(75, 0, false);
    });
    seer.apply_aura_with_effect_mask_and_provenance_like_cpp(
        SPELL_INVIS_DETECT,
        seer_guid,
        30_000,
        0x10,
        1,
        Default::default(),
        false,
    )
    .unwrap();
    sync_player_cc_unit_flags_like_cpp(&mut seer);
    assert!(
        visible_other_players_from_registry_like_cpp(&seer, 0, &seer_pos, 90.0)
            .iter()
            .any(|(g, _)| *g == rogue_guid)
    );
    // Verify INVISIBILITY_DRUNK (6) detect survived sync_player_cc_unit_flags_like_cpp!
    let mut drunk_target = Player::new(None, false);
    drunk_target.unit_mut().set_invisibility_like_cpp(6, 50);
    let can_still_see_drunk = SessionHubHostLikeCpp::core(&seer)
        .with_owned_player_like_cpp(|p| {
            p.unit()
                .can_detect_invisibility_of_like_cpp(drunk_target.unit())
        })
        .unwrap();
    assert!(
        can_still_see_drunk,
        "INVISIBILITY_DRUNK (6) detect must be preserved across aura sync"
    );
}

#[tokio::test]
async fn stat_conversion_auras_refresh_live_effective_combat_stats_on_apply_and_remove() {
    const SPELL_MOD_INT: i32 = 96_101;
    const SPELL_SP_OF_INT: i32 = 96_102;
    const SPELL_ARMOR_OF_INT: i32 = 96_103;
    const SPELL_FLAT_AP: i32 = 96_104;
    const SPELL_SP_BY_AP: i32 = 96_105;

    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let _ = registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_MOD_INT,
            vec![db2_effect(1, SPELL_MOD_INT, SPELL_AURA_MOD_STAT, 100, 3, 0)],
        ),
        (
            SPELL_SP_OF_INT,
            vec![db2_effect(
                2,
                SPELL_SP_OF_INT,
                SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT,
                50,
                0x7E,
                3,
            )],
        ),
        (
            SPELL_ARMOR_OF_INT,
            vec![db2_effect(
                3,
                SPELL_ARMOR_OF_INT,
                SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT,
                100,
                1,
                3,
            )],
        ),
        (
            SPELL_FLAT_AP,
            vec![db2_effect(
                4,
                SPELL_FLAT_AP,
                SPELL_AURA_MOD_ATTACK_POWER,
                400,
                0,
                0,
            )],
        ),
        (
            SPELL_SP_BY_AP,
            vec![db2_effect(
                5,
                SPELL_SP_BY_AP,
                SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT,
                50,
                0,
                0,
            )],
        ),
    ]);

    let player_guid = ObjectGuid::create_player(1, 53_201);
    let (mut session, _rx1, _rx2) = setup_session(
        Arc::clone(&canonical),
        player_guid,
        "Mage",
        Position::new(0.0, 0.0, 0.0, 0.0),
        8,
        Arc::clone(&registry),
        spell_store,
        misc_store,
    );
    session.set_player_stats(Arc::new(PlayerStatsStore::from_entries([(
        (1, 8, 80),
        PlayerLevelStats {
            strength: 30,
            agility: 30,
            stamina: 50,
            intellect: 200,
            spirit: 80,
            base_mana: 3_000,
        },
    )])));
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        let mut s = PlayerEffectiveCombatStatsLikeCpp::default();
        s.stats = [30, 30, 50, 200, 80];
        p.replace_effective_combat_stats_like_cpp(s);
    });

    // 1. Apply MOD_STAT (29) +100 Intellect -> live stats[3] rises from 200 to 300.
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_MOD_INT,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    let s1 = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert_eq!(s1.stats[3], 300);

    // 2. Apply SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT (174, 50% Int -> +150 SP) &
    //    SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT (182, 100% Int -> +300 Armor).
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_SP_OF_INT,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    let s2 = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert!(
        s2.mod_damage_done_pos[1] >= s1.mod_damage_done_pos[1] + 150,
        "174 must live-refresh spell damage bonus"
    );

    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_ARMOR_OF_INT,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    let s3 = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert!(
        s3.armor >= s2.armor + 300,
        "182 must live-refresh armor from intellect"
    );

    // 3. Apply MOD_ATTACK_POWER (99, +400 AP) + OVERRIDE_SPELL_POWER_BY_AP_PCT (366, 50% AP).
    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_FLAT_AP,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    let s4 = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert!(s4.attack_power_mod_pos >= 400);

    session
        .apply_aura_with_effect_mask_and_provenance_like_cpp(
            SPELL_SP_BY_AP,
            player_guid,
            30_000,
            0x10,
            1,
            Default::default(),
            false,
        )
        .unwrap();
    let s5 = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert!((s5.override_spell_power_by_ap_percent - 50.0).abs() < 0.01);

    // 4. Removing 182 reverts the +300 armor immediately.
    let _ = session.remove_aura(2);
    let s6 = SessionHubHostLikeCpp::core(&session)
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap();
    assert!(
        s6.armor <= s3.armor - 300,
        "removing 182 must live-revert armor"
    );
}

#[tokio::test]
async fn duel_money_and_guild_achievement_criteria_fire_accurately_without_double_counting() {
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let _ = registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let (spell_store, misc_store) = build_spell_store(vec![]);

    let p1_guid = ObjectGuid::create_player(1, 53_301);
    let p2_guid = ObjectGuid::create_player(1, 53_302);
    let (mut p1, _p1_rx, p1_realm_rx) = setup_session(
        Arc::clone(&canonical),
        p1_guid,
        "Loser",
        Position::new(0.0, 0.0, 0.0, 0.0),
        1,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );
    let (mut p2, p2_rx, _p2_realm_rx) = setup_session(
        Arc::clone(&canonical),
        p2_guid,
        "Winner",
        Position::new(2.0, 0.0, 0.0, 0.0),
        1,
        Arc::clone(&registry),
        Arc::clone(&spell_store),
        Arc::clone(&misc_store),
    );

    // Build CriteriaTreeCatalog covering WinDuel(76), LoseDuel(77), MostMoneyOwned(86),
    // MoneyLootedFromCreatures(67, both 4093 & custom 9004), CompleteQuestsCountForGuild(134),
    // and HonorableKillsForGuild(135).
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    let add = |c: &mut CriteriaTreeCatalogLikeCpp,
               cid: u32,
               tid: u32,
               aid: u32,
               ct: CriteriaTypeLikeCpp,
               amt: u64,
               guild: bool| {
        c.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: cid,
            criteria_type: ct,
            asset: 0,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        c.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: tid,
            parent_id: 0,
            criteria_id: Some(cid),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: amt,
            flags: 0,
            achievement_id: Some(aid),
        });
        if guild {
            c.insert_achievement_flags_like_cpp(aid, ACHIEVEMENT_FLAG_GUILD_LIKE_CPP);
        }
    };
    add(
        &mut cat,
        9001,
        9101,
        9201,
        CriteriaTypeLikeCpp::WinDuel,
        1,
        false,
    );
    add(
        &mut cat,
        9002,
        9102,
        9202,
        CriteriaTypeLikeCpp::LoseDuel,
        1,
        false,
    );
    add(
        &mut cat,
        9003,
        9103,
        9203,
        CriteriaTypeLikeCpp::MostMoneyOwned,
        5_000,
        false,
    );
    add(
        &mut cat,
        LOOT_MONEY_CRITERION,
        9104,
        9204,
        CriteriaTypeLikeCpp::MoneyLootedFromCreatures,
        10_000,
        false,
    );
    add(
        &mut cat,
        9005,
        9105,
        9205,
        CriteriaTypeLikeCpp::MoneyLootedFromCreatures,
        500,
        false,
    );
    add(
        &mut cat,
        9006,
        9106,
        9206,
        CriteriaTypeLikeCpp::CompleteQuestsCountForGuild,
        1,
        true,
    );
    add(
        &mut cat,
        9007,
        9107,
        9207,
        CriteriaTypeLikeCpp::HonorableKillsForGuild,
        1,
        true,
    );
    cat.recompute_criteria_flags_cu_like_cpp();
    let cat = Arc::new(cat);

    let guilds = Arc::new(GuildRegistry::new());
    let guild = guilds
        .create_guild(
            "P2153Guild",
            GuildMemberSeed {
                guid: p1_guid,
                account_id: 53_301,
                name: "Loser".into(),
                level: 80,
                class_id: 1,
                race_id: 1,
                gender: 0,
                area_id: 12,
                online: true,
                now_unix: 1_700_000_000,
            },
            1_700_000_000,
        )
        .expect("create guild");
    let guild_id = guild.id;

    for s in [&mut p1, &mut p2] {
        let dir = &mut SessionHubHostLikeCpp::core_mut(s).directory;
        dir.criteria_tree_catalog = Some(Arc::clone(&cat));
        dir.guild_registry = Some(Arc::clone(&guilds));
    }

    // 1. Negative duel check: cancelling a Challenged duel (DUEL_INTERRUPTED) awards NO criteria.
    let mut social = SessionSocialLimits::default();
    let _ = SessionHubHostLikeCpp::core(&p1).mutate_canonical_player_like_cpp(|p| {
        p.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: p2_guid,
            state: PlayerDuelStateLikeCpp::Challenged,
        }));
    });
    assert!(social.handle_duel_cancelled_like_cpp(&mut p1.hub_mut()));
    assert!(
        SessionHubHostLikeCpp::core(&p1)
            .with_owned_player_like_cpp(|p| p.gameplay_state().achievements.is_empty())
            .unwrap()
    );
    assert!(
        SessionHubHostLikeCpp::core(&p2)
            .with_owned_player_like_cpp(|p| p.gameplay_state().achievements.is_empty())
            .unwrap()
    );

    // 2. Positive duel check: surrendering an InProgress duel (DUEL_WON) awards LoseDuel(77) to p1 & WinDuel(76) to p2.
    let _ = SessionHubHostLikeCpp::core(&p1).mutate_canonical_player_like_cpp(|p| {
        p.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: p2_guid,
            state: PlayerDuelStateLikeCpp::InProgress,
        }));
    });
    assert!(social.handle_duel_cancelled_like_cpp(&mut p1.hub_mut()));
    assert!(
        SessionHubHostLikeCpp::core(&p1)
            .with_owned_player_like_cpp(|p| p
                .gameplay_state()
                .achievements
                .iter()
                .any(|a| a.achievement_id == 9202))
            .unwrap()
    );
    assert!(
        SessionHubHostLikeCpp::core(&p2)
            .with_owned_player_like_cpp(|p| p
                .gameplay_state()
                .achievements
                .iter()
                .any(|a| a.achievement_id == 9201))
            .unwrap()
    );
    let p2_opcodes: Vec<u16> = p2_rx
        .try_iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    assert!(
        p2_opcodes.contains(&(ServerOpcodes::AchievementEarned as u16)),
        "winner must receive AchievementEarned"
    );

    // 3. MostMoneyOwned (86, Highest): increases to 6_000, spending down to 1_000 does NOT lower counter.
    assert!(stage_player_money_change_like_cpp(&mut p1, 0, 6_000));
    assert!(stage_player_money_change_like_cpp(&mut p1, 6_000, 1_000));
    let (has_money_ach, money_counter) = SessionHubHostLikeCpp::core(&p1)
        .with_owned_player_like_cpp(|p| {
            (
                p.gameplay_state()
                    .achievements
                    .iter()
                    .any(|a| a.achievement_id == 9203),
                p.gameplay_state()
                    .achievement_criteria
                    .iter()
                    .find(|c| c.criteria_id == 9003)
                    .map(|c| c.counter),
            )
        })
        .unwrap();
    assert!(has_money_ach);
    assert_eq!(money_counter, Some(6_000));

    // 4. Loot money payout: updates MoneyLootedFromCreatures (9005) WITHOUT double-counting 4093!
    let guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let legacy_progress = LootMoneyCriteriaProgress {
        counter: 750,
        date: 1_700_000_000,
        new_achievements: Vec::new(),
        achievement_date: None,
    };
    let _ = apply_durable_represented_loot_money_payout_like_cpp(
        &mut p1,
        &guid_gen,
        LootMoneyNotify {
            money: 750,
            money_mod: 0,
            sole_looter: true,
        },
        750,
        Some(&legacy_progress),
        true,
        true,
    )
    .await;
    let (c4093, c9005, has_loot_ach) = SessionHubHostLikeCpp::core(&p1)
        .with_owned_player_like_cpp(|p| {
            (
                p.gameplay_state()
                    .achievement_criteria
                    .iter()
                    .find(|c| c.criteria_id == LOOT_MONEY_CRITERION)
                    .map(|c| c.counter),
                p.gameplay_state()
                    .achievement_criteria
                    .iter()
                    .find(|c| c.criteria_id == 9005)
                    .map(|c| c.counter),
                p.gameplay_state()
                    .achievements
                    .iter()
                    .any(|a| a.achievement_id == 9205),
            )
        })
        .unwrap();
    assert_eq!(
        c4093,
        Some(750),
        "4093 must NOT be double-incremented to 1500"
    );
    assert_eq!(
        c9005,
        Some(750),
        "extra MoneyLootedFromCreatures criterion must accumulate 750"
    );
    assert!(has_loot_ach);

    // 5. Guild criteria: HonorableKillsForGuild (135) & CompleteQuestsCountForGuild (134).
    // Negative: non-honorable PvP kill must NOT trigger HonorableKillsForGuild (135).
    p1.hub_ref()
        .reward_pvp_kill_criteria_like_cpp(false, 1, 2, 12, 12);
    let guild_reg = global_guild_achievement_registry_like_cpp();
    assert!(
        !guild_reg
            .with_guild_state_like_cpp(guild_id, |s| s.has_achieved(9207))
            .unwrap_or(false)
    );

    // Positive: honorable kill triggers 135 -> guild achievement 9207; quest completion triggers 134 -> 9206.
    p1.hub_ref()
        .reward_pvp_kill_criteria_like_cpp(true, 1, 2, 12, 12);
    let _ = p1
        .hub_ref()
        .update_achievement_criteria_like_cpp(CriteriaTypeLikeCpp::CompleteQuestsCountForGuild, 1);
    assert!(
        guild_reg
            .with_guild_state_like_cpp(guild_id, |s| s.has_achieved(9207))
            .unwrap_or(false)
    );
    assert!(
        guild_reg
            .with_guild_state_like_cpp(guild_id, |s| s.has_achieved(9206))
            .unwrap_or(false)
    );
    // Must NEVER be awarded on personal player achievements!
    assert!(
        !SessionHubHostLikeCpp::core(&p1)
            .with_owned_player_like_cpp(|p| p
                .gameplay_state()
                .achievements
                .iter()
                .any(|a| a.achievement_id == 9206 || a.achievement_id == 9207))
            .unwrap()
    );
    let realm_opcodes: Vec<u16> = p1_realm_rx
        .try_iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    assert!(realm_opcodes.contains(&(ServerOpcodes::GuildAchievementEarned as u16)));
    guild_reg.remove_guild_like_cpp(guild_id);
}
