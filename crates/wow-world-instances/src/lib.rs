//! Session instance state and its operations.

mod area_spirit_healer;
mod arena_rating;
mod arena_team_registry;
mod battleground_handlers;
mod bg_match_runtime;
mod bg_match_tracker;
mod bg_matchmaker;
mod bg_objectives;
mod bg_objectives_av;
mod bg_objectives_sota_ioc;
mod bg_prep_and_triggers;
mod bg_queue_live;
mod bg_teleport;
mod bg_wg_spawns;
mod bg_world_states;
mod binding;
mod boss_encounter_factory;
mod boss_encounter_hooks;
mod boss_encounter_runtime;
mod boss_encounters;
mod boss_encounters_dungeons;
mod boss_encounters_early_5man;
mod boss_encounters_frozen_toc5;
mod boss_encounters_icc_extra;
mod boss_encounters_icc_ulduar;
mod boss_encounters_late_5man;
mod boss_encounters_mid_5man;
mod boss_encounters_naxx_extra;
mod boss_encounters_naxx_toc;
mod boss_encounters_ulduar_extra;
mod boss_encounters_ulduar_toc;
mod boss_encounters_voa;
mod constants;
mod contracts;
mod difficulty;
mod dungeon_finding_handlers;
#[cfg(any(test, feature = "test-fixtures"))]
mod fixture_access;
#[cfg(any(test, feature = "test-fixtures"))]
mod fixtures;
mod group_handlers;
pub mod group_membership;
mod group_session;
mod handlers;
mod instance;
mod instance_blueprints;
mod instance_blueprints_more;
mod instance_script;
mod instance_script_combat_res;
mod instance_script_doors;
mod instance_script_persistence;
mod instance_session;
mod lfg_boot_and_roles;
pub mod lfg_compatibility;
mod lfg_fanout;
pub mod lfg_manager;
mod lfg_matchmaking;
mod lfg_ops;
mod lfg_reward_delivery;
mod lfg_reward_grants;
mod lfg_rewards;
mod lfg_social_ignore;
mod lfg_teleport;
mod lfg_timeouts;
mod map_key;
mod map_resolution;
mod operations;
mod outdoor_pvp;
mod outdoor_pvp_capture_tick;
mod outdoor_pvp_runtime;
mod pending_raid_lock;
mod pvp_handlers;
mod pvp_spawn_runtime;
pub use pending_raid_lock::{
    apply_instance_map_expiry_to_occupant_like_cpp,
    complete_instance_map_player_entry_if_registered_like_cpp, start_raid_lock_on_map_entry,
};
#[cfg(test)]
#[path = "../unit_tests/battleground_tests.rs"]
mod battleground_tests;
#[cfg(test)]
#[path = "../unit_tests/boss_encounter_icc_extra_tests.rs"]
mod boss_encounter_icc_extra_tests;
#[cfg(test)]
#[path = "../unit_tests/boss_encounter_naxx_extra_tests.rs"]
mod boss_encounter_naxx_extra_tests;
#[cfg(test)]
#[path = "../unit_tests/boss_encounter_naxx_toc_tests.rs"]
mod boss_encounter_naxx_toc_tests;
#[cfg(test)]
#[path = "../unit_tests/boss_encounter_tests.rs"]
mod boss_encounter_tests;
#[cfg(test)]
#[path = "../unit_tests/boss_encounter_ulduar_extra_tests.rs"]
mod boss_encounter_ulduar_extra_tests;
#[cfg(test)]
#[path = "../unit_tests/boss_encounter_wings_tests.rs"]
mod boss_encounter_wings_tests;
#[cfg(test)]
#[path = "../unit_tests/dungeon_finding_tests.rs"]
mod dungeon_finding_tests;
#[cfg(test)]
#[path = "../unit_tests/instance_lock_and_difficulty_tests.rs"]
mod instance_lock_and_difficulty_tests;
mod state;
#[cfg(test)]
#[path = "../unit_tests/support.rs"]
mod test_host_support;
mod wintergrasp;
pub mod wintergrasp_scripts;

pub use area_spirit_healer::{
    AreaSpiritHealerDeliveryLikeCpp, BG_RESURRECTION_INTERVAL_MS_LIKE_CPP,
    MAX_AREA_SPIRIT_HEALER_RANGE_LIKE_CPP, SPELL_SPIRIT_HEAL_CHANNEL_AOE_LIKE_CPP,
    SPELL_SPIRIT_HEAL_CHANNEL_SELF_LIKE_CPP, SPELL_SPIRIT_HEAL_LIKE_CPP,
    SPELL_SPIRIT_HEAL_MANA_LIKE_CPP, SPELL_SPIRIT_HEAL_PLAYER_AURA_LIKE_CPP,
    SPELL_WAITING_FOR_RESURRECT_LIKE_CPP, query_area_spirit_healer_time_from_core_like_cpp,
    queue_player_for_area_spirit_healer_from_core_like_cpp,
    register_area_spirit_healer_wave_like_cpp, reset_area_spirit_healers_for_tests_like_cpp,
    tick_area_spirit_healers_on_manager_lazy_like_cpp,
    tick_area_spirit_healers_on_manager_like_cpp, unqueue_player_from_area_spirit_healer_like_cpp,
};
pub use arena_rating::{
    ARENA_LOSE_RATING_MODIFIER_LIKE_CPP, ARENA_MMR_MODIFIER_LIKE_CPP, ARENA_START_MMR_LIKE_CPP,
    ARENA_START_RATING_LIKE_CPP, ARENA_TIMELIMIT_POINTS_LOSS_LIKE_CPP,
    ARENA_WIN_RATING_MODIFIER_1_LIKE_CPP, ARENA_WIN_RATING_MODIFIER_2_LIKE_CPP,
    ArenaMatchDeltaLikeCpp, ArenaTeamBracketLikeCpp, ArenaTeamMemberLikeCpp,
    ArenaTeamRecordLikeCpp, arena_chance_against_like_cpp, arena_mmr_mod_like_cpp,
    arena_rating_mod_like_cpp,
};
pub use arena_team_registry::{
    ARENA_POINTS_FLOOR_S6_LIKE_CPP, ARENA_POINTS_RATE_2V2_LIKE_CPP, ARENA_POINTS_RATE_3V3_LIKE_CPP,
    ARENA_POINTS_RATE_5V5_LIKE_CPP, ArenaMatchPersistSummaryLikeCpp, ArenaMatchResolutionLikeCpp,
    ArenaMemberMatchDeltaLikeCpp, ArenaResolvedTeamStatsLikeCpp, ArenaTeamEntryLikeCpp,
    ArenaTeamRegistryLikeCpp, arena_weekly_points_like_cpp, global_arena_team_registry_like_cpp,
    hydrate_arena_team_registry_from_port_like_cpp, inspect_pvp_brackets_for_player_like_cpp,
    resolve_and_persist_arena_match_like_cpp,
};
pub use battleground_handlers::{
    BattlegroundHandlerCxLikeCpp, BattlegroundHandlerHostLikeCpp,
    register_battleground_handlers_like_cpp,
};
pub use bg_match_runtime::{
    BgMatchEndEventLikeCpp, BgMatchRuntimeSnapshotLikeCpp, BgObjectivesRuntimeLikeCpp,
    bg_match_begin_wait_join_prep_like_cpp, bg_match_mark_player_offline_like_cpp,
    bg_match_mark_player_online_like_cpp, bg_runtime_ab_interact_node_like_cpp,
    bg_runtime_av_boss_killed_like_cpp, bg_runtime_av_interact_node_like_cpp,
    bg_runtime_destroy_destructible_go_like_cpp, bg_runtime_end_match_like_cpp,
    bg_runtime_ey_capture_flag_like_cpp, bg_runtime_ey_drop_flag_like_cpp,
    bg_runtime_ey_pickup_flag_like_cpp, bg_runtime_ey_set_tower_owner_like_cpp,
    bg_runtime_ioc_interact_node_like_cpp, bg_runtime_match_snapshot_like_cpp,
    bg_runtime_sota_activate_titan_relic_like_cpp, bg_runtime_sota_capture_graveyard_like_cpp,
    bg_runtime_sota_destroy_gate_like_cpp, bg_runtime_wsg_capture_flag_like_cpp,
    bg_runtime_wsg_drop_flag_like_cpp, bg_runtime_wsg_interact_flag_like_cpp,
    drain_bg_prep_tick_events_like_cpp, drain_bg_tick_world_state_deltas_like_cpp,
    drop_bg_flags_for_player_from_core_like_cpp, tick_global_bg_matches_like_cpp,
};
pub use bg_match_tracker::{
    ArenaEarlyLeaveInfoLikeCpp, ArenaMatchMetaLikeCpp, BG_AB_MAX_TEAM_SCORE_LIKE_CPP,
    BG_ARENA_MAX_DURATION_MS_LIKE_CPP, BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP,
    BG_EY_MAX_TEAM_SCORE_LIKE_CPP, BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP,
    BG_LOSER_BONUS_HONOR_LIKE_CPP, BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP,
    BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP,
    BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, BG_MAP_WARSONG_GULCH_LIKE_CPP,
    BG_WINNER_BONUS_HONOR_LIKE_CPP, BG_WSG_MAX_TEAM_SCORE_LIKE_CPP, BgMatchStateLikeCpp,
    BgMatchStatusLikeCpp, BgPlayerScoreLikeCpp, BgTeamLikeCpp,
    PVP_STAT_AB_BASES_ASSAULTED_LIKE_CPP, PVP_STAT_AB_BASES_DEFENDED_LIKE_CPP,
    PVP_STAT_AV_GRAVEYARDS_ASSAULTED_LIKE_CPP, PVP_STAT_AV_GRAVEYARDS_DEFENDED_LIKE_CPP,
    PVP_STAT_AV_MINES_CAPTURED_LIKE_CPP, PVP_STAT_AV_TOWERS_ASSAULTED_LIKE_CPP,
    PVP_STAT_AV_TOWERS_DEFENDED_LIKE_CPP, PVP_STAT_EY_FLAG_CAPTURES_LIKE_CPP,
    PVP_STAT_IC_BASES_ASSAULTED_LIKE_CPP, PVP_STAT_IC_BASES_DEFENDED_LIKE_CPP,
    PVP_STAT_SA_DEMOLISHERS_DESTROYED_LIKE_CPP, PVP_STAT_SA_GATES_DESTROYED_LIKE_CPP,
    PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP, PVP_STAT_WSG_FLAG_RETURNS_LIKE_CPP,
    SPELL_LAST_MAN_STANDING_LIKE_CPP, bg_match_clear_instance_like_cpp,
    bg_match_mark_player_left_like_cpp, bg_match_player_score_snapshot_like_cpp,
    bg_match_record_damage_done_like_cpp, bg_match_record_healing_done_like_cpp,
    bg_match_record_kill_like_cpp, bg_match_record_objective_like_cpp,
    bg_match_register_arena_player_like_cpp, bg_match_register_player_like_cpp,
};
pub use bg_match_tracker::{
    BG_SOUND_ALLIANCE_WINS_LIKE_CPP, BG_SOUND_HORDE_WINS_LIKE_CPP, BG_TIME_AUTOCLOSE_MS_LIKE_CPP,
};
pub use bg_matchmaker::{
    ARENA_DEFAULT_MAX_RATING_DIFF_LIKE_CPP, ARENA_DEFAULT_RATING_DISCARD_MS_LIKE_CPP,
    BG_INVITATION_REMIND_TIME_MS_LIKE_CPP, BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP,
    BattlegroundMatchmakerLikeCpp, BgActiveInstanceSlotLikeCpp, BgInviteEventLikeCpp,
    BgQueueBracketConfigLikeCpp, BgQueueTickOutcomeLikeCpp, BgQueuedGroupLikeCpp,
    build_bg_data_persist_row_like_cpp,
};
pub use bg_objectives::{
    AbNodeStateLikeCpp, AbObjectivesStateLikeCpp, BG_AB_CAPTURE_TIME_MS_LIKE_CPP,
    BG_AB_NODE_COUNT_LIKE_CPP, BG_AB_TICK_INTERVAL_MS_LIKE_CPP, BG_AB_TICK_POINTS_LIKE_CPP,
    BG_EY_FLAG_CAPTURE_POINTS_LIKE_CPP, BG_EY_FLAG_RESPAWN_TIME_MS_LIKE_CPP,
    BG_EY_TICK_INTERVAL_MS_LIKE_CPP, BG_EY_TICK_POINTS_LIKE_CPP, BG_EY_TOWER_COUNT_LIKE_CPP,
    BG_WS_FLAG_DROP_TIME_MS_LIKE_CPP, BG_WS_FLAG_RESPAWN_TIME_MS_LIKE_CPP,
    BG_WS_SPELL_BRUTAL_ASSAULT_LIKE_CPP, BG_WS_SPELL_FOCUSED_ASSAULT_LIKE_CPP,
    BG_WS_SPELL_SILVERWING_FLAG_LIKE_CPP, BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP, EyFlagStateLikeCpp,
    EyObjectivesStateLikeCpp, WsgFlagStateLikeCpp, WsgObjectivesStateLikeCpp,
};
pub use bg_objectives_av::{
    AvMineLikeCpp, AvNodeInfoLikeCpp, AvNodeLikeCpp, AvNodeStateLikeCpp, AvObjectivesStateLikeCpp,
    BG_AV_CAP_TIME_MS_LIKE_CPP, BG_AV_MINE_RECLAIM_TIMER_MS_LIKE_CPP,
    BG_AV_MINE_TICK_TIMER_MS_LIKE_CPP, BG_AV_NEAR_LOSE_THRESHOLD_LIKE_CPP,
    BG_AV_NODE_COUNT_LIKE_CPP, BG_AV_RES_CAPTAIN_LIKE_CPP, BG_AV_RES_TOWER_LIKE_CPP,
    BG_AV_SNOWFALL_FIRST_CAP_MS_LIKE_CPP,
};
pub use bg_objectives_sota_ioc::{
    BG_IC_BANNER_STATE_CHANGE_MS_LIKE_CPP, BG_IC_DOCKS_UPDATE_MS_LIKE_CPP,
    BG_IC_NODE_COUNT_LIKE_CPP, BG_IC_NPC_HALFORD_WYRMBANE_LIKE_CPP,
    BG_IC_NPC_OVERLORD_AGMAR_LIKE_CPP, BG_IC_RESOURCE_TICK_MS_LIKE_CPP,
    BG_IC_WORKSHOP_UPDATE_MS_LIKE_CPP, BG_SA_GATE_COUNT_LIKE_CPP, BG_SA_ROUND_LENGTH_MS_LIKE_CPP,
    BG_SA_WARMUP_LENGTH_MS_LIKE_CPP, IocNodeInfoLikeCpp, IocNodeLikeCpp, IocNodeStateLikeCpp,
    IocObjectivesStateLikeCpp, SotaGateLikeCpp, SotaGateStateLikeCpp, SotaGraveyardLikeCpp,
    SotaObjectivesStateLikeCpp, SotaPhaseLikeCpp, SotaRoundScoreLikeCpp,
};
pub use bg_prep_and_triggers::{
    ARENA_COUNTDOWN_MAX_SECS_LIKE_CPP, BG_COUNTDOWN_MAX_SECS_LIKE_CPP,
    BG_COUNTDOWN_PACKET_INTERVAL_MS_LIKE_CPP, BG_OFFLINE_MAX_TIME_SECS_LIKE_CPP,
    BG_STARTING_EVENT_1_LIKE_CPP, BG_STARTING_EVENT_2_LIKE_CPP, BG_STARTING_EVENT_3_LIKE_CPP,
    BG_STARTING_EVENT_4_LIKE_CPP, BgAreaTriggerActionLikeCpp, BgMatchStartedEventLikeCpp,
    BgPrepStateLikeCpp, BgPrepTickEventsLikeCpp, BgStartTimerBroadcastLikeCpp,
    SPELL_ARENA_PREPARATION_LIKE_CPP, SPELL_BACK_DOOR_JOB_ACHIEVEMENT_LIKE_CPP,
    SPELL_BG_PREPARATION_LIKE_CPP, SPELL_WARL_DEMONIC_CIRCLE_LIKE_CPP,
    bg_arena_under_map_rescue_pos_like_cpp, handle_bg_area_trigger_like_cpp,
    install_global_bg_under_map_rescue_hook_like_cpp, tick_bg_prep_and_offline_queue_like_cpp,
};
pub use bg_queue_live::{
    BgTickDeliveryLikeCpp, PLAYER_MAX_BATTLEGROUND_QUEUES_LIKE_CPP, SPELL_BG_DESERTER_LIKE_CPP,
    SPELL_GM_FREEZE_LIKE_CPP, bg_invite_accept_wait_time_ms_like_cpp,
    pack_battleground_queue_id_like_cpp, send_battleground_list_for_npc_like_cpp,
    set_global_bg_matchmaker_testing_mode_like_cpp, tick_global_bg_matchmaker_like_cpp,
};
pub use bg_teleport::{bg_team_start_position_like_cpp, leave_battleground_for_afk_like_cpp};
pub use bg_wg_spawns::{
    GO_SA_TITAN_RELIC_LIKE_CPP, GO_WG_TITANS_RELIC_LIKE_CPP, IC_DOCKS_CATAPULT_COUNT_LIKE_CPP,
    IC_DOCKS_GLAIVE_COUNT_LIKE_CPP, IC_WORKSHOP_DEMOLISHER_COUNT_LIKE_CPP,
    NPC_IC_CATAPULT_LIKE_CPP, NPC_IC_DEMOLISHER_LIKE_CPP, NPC_IC_GLAIVE_THROWER_ALLIANCE_LIKE_CPP,
    NPC_IC_GLAIVE_THROWER_HORDE_LIKE_CPP, NPC_IC_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
    NPC_IC_SIEGE_ENGINE_HORDE_LIKE_CPP, NPC_SA_DEMOLISHER_LIKE_CPP, NPC_WG_CATAPULT_LIKE_CPP,
    NPC_WG_DEMOLISHER_LIKE_CPP, NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
    NPC_WG_SIEGE_ENGINE_HORDE_LIKE_CPP, PvpSpawnedVehicleLikeCpp, PvpVehiclePoolLikeCpp,
    SA_BEACH_DEMOLISHERS_PER_ROUND_LIKE_CPP, SA_WORKSHOP_DEMOLISHERS_PER_CAPTURE_LIKE_CPP,
    WgVehicleKindLikeCpp, reset_sota_gate_gos_on_map_like_cpp,
    sync_pvp_objective_go_state_on_map_like_cpp,
};
pub use bg_world_states::{
    BG_AB_WS_OCCUPIED_BASES_ALLY_LIKE_CPP, BG_AB_WS_OCCUPIED_BASES_HORDE_LIKE_CPP,
    BG_AB_WS_RESOURCES_ALLY_LIKE_CPP, BG_AB_WS_RESOURCES_HORDE_LIKE_CPP,
    BG_AB_WS_RESOURCES_MAX_LIKE_CPP, BG_AB_WS_RESOURCES_WARNING_LIKE_CPP,
    BG_AV_WS_ALLIANCE_REINFORCEMENTS_LIKE_CPP, BG_AV_WS_HORDE_REINFORCEMENTS_LIKE_CPP,
    BG_AV_WS_MAX_REINFORCEMENTS_LIKE_CPP, BG_AV_WS_SHOW_ALLIANCE_REINFORCEMENTS_LIKE_CPP,
    BG_AV_WS_SHOW_HORDE_REINFORCEMENTS_LIKE_CPP, BG_EY_SPELL_NETHERSTORM_FLAG_LIKE_CPP,
    BG_EY_WS_ALLIANCE_BASE_LIKE_CPP, BG_EY_WS_ALLIANCE_RESOURCES_LIKE_CPP,
    BG_EY_WS_FLAG_STATE_ALLIANCE_LIKE_CPP, BG_EY_WS_FLAG_STATE_HORDE_LIKE_CPP,
    BG_EY_WS_HORDE_BASE_LIKE_CPP, BG_EY_WS_HORDE_RESOURCES_LIKE_CPP,
    BG_EY_WS_MAX_RESOURCES_LIKE_CPP, BG_EY_WS_NETHERSTORM_FLAG_LIKE_CPP,
    BG_IC_WS_ALLIANCE_REINFORCEMENTS_LIKE_CPP, BG_IC_WS_HORDE_REINFORCEMENTS_LIKE_CPP,
    BG_IC_WS_MAX_REINFORCEMENTS_LIKE_CPP, BG_SA_WS_ALLY_ATTACKS_LIKE_CPP,
    BG_SA_WS_ATTACKER_TEAM_LIKE_CPP, BG_SA_WS_HORDE_ATTACKS_LIKE_CPP,
    BG_WS_WS_FLAG_CAPTURES_ALLIANCE_LIKE_CPP, BG_WS_WS_FLAG_CAPTURES_HORDE_LIKE_CPP,
    BG_WS_WS_FLAG_CAPTURES_MAX_LIKE_CPP, BG_WS_WS_FLAG_CAPTURES_MAX_NEW_LIKE_CPP,
    BG_WS_WS_FLAG_STATE_ALLIANCE_LIKE_CPP, BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP,
    apply_simple_player_aura_like_cpp, bg_default_zone_id_for_map_like_cpp,
    bg_world_states_snapshot_like_cpp, broadcast_bg_world_state_updates_from_core_like_cpp,
    build_bg_init_world_states_packet_like_cpp, diff_bg_world_states_like_cpp,
    remove_simple_player_aura_like_cpp,
};
pub use binding::{
    create_map_instance_lock_token_like_cpp,
    player_is_locked_to_dungeon_encounter_with_stores_like_cpp,
};
pub use boss_encounter_factory::{
    BossStateTransitionSummaryLikeCpp, WotlkAnyBossEncounterLikeCpp,
    apply_and_persist_boss_encounter_actions_like_cpp, apply_boss_encounter_state_actions_like_cpp,
};
pub use boss_encounter_runtime::{
    ActiveBossEncounterKeyLikeCpp, ActiveBossEncounterRegistryLikeCpp,
    PendingBossEncounterActionLikeCpp, despawn_active_boss_encounter_summon_like_cpp,
    die_active_boss_encounter_like_cpp, die_and_persist_active_boss_encounter_like_cpp,
    drain_pending_boss_encounter_actions_like_cpp,
    drain_pending_completed_dungeon_encounters_like_cpp,
    drain_pending_ended_dungeon_encounters_like_cpp,
    drain_pending_started_dungeon_encounters_like_cpp, engage_active_boss_encounter_like_cpp,
    evade_active_boss_encounter_like_cpp, global_active_boss_encounter_registry_like_cpp,
    notify_related_creature_death_like_cpp, push_pending_boss_encounter_actions_like_cpp,
    push_pending_completed_dungeon_encounter_like_cpp,
    push_pending_completed_dungeon_encounters_like_cpp,
    push_pending_ended_dungeon_encounter_like_cpp, push_pending_started_dungeon_encounter_like_cpp,
    raid_difficulty_from_map_like_cpp, register_active_boss_encounter_summon_like_cpp,
    tick_active_boss_encounter_like_cpp,
};
pub use boss_encounters::{
    BOSS_ID_KELTHUZAD_LIKE_CPP, BOSS_ID_LORD_MARROWGAR_LIKE_CPP, BOSS_ID_PATCHWERK_LIKE_CPP,
    BOSS_ID_SARTHARION_LIKE_CPP, BOSS_ID_THE_LICH_KING_LIKE_CPP, BossEncounterActionLikeCpp,
    BossSpellTargetLikeCpp, NPC_KEL_THUZAD_LIKE_CPP, NPC_LORD_MARROWGAR_LIKE_CPP,
    NPC_PATCHWERK_LIKE_CPP, NPC_SARTHARION_LIKE_CPP, NPC_THE_LICH_KING_LIKE_CPP,
    RaidDifficultyLikeCpp, SPELL_LK_FURY_OF_FROSTMOURNE_LIKE_CPP,
    SPELL_LK_FURY_OF_FROSTMOURNE_NO_REZ_LIKE_CPP, SPELL_LK_MASS_RESURRECTION_LIKE_CPP,
    SPELL_LK_RAISE_DEAD_LIKE_CPP, SPELL_LK_SOUL_BARRAGE_LIKE_CPP,
    SPELL_LK_SUMMON_BROKEN_FROSTMOURNE_3_LIKE_CPP, WotlkBossEncounterLikeCpp,
    apply_boss_encounter_actions_to_map_like_cpp,
};
pub use boss_encounters_dungeons::{
    BOSS_ID_ANUBARAK_AZJOL_LIKE_CPP, BOSS_ID_FALRIC_LIKE_CPP, BOSS_ID_INGVAR_LIKE_CPP,
    BOSS_ID_KERISTRASZA_LIKE_CPP, BOSS_ID_KING_YMIRON_LIKE_CPP, BOSS_ID_MALGANIS_LIKE_CPP,
    BOSS_ID_MARWYN_LIKE_CPP, NPC_ANUBARAK_AZJOL_LIKE_CPP, NPC_FALRIC_LIKE_CPP, NPC_INGVAR_LIKE_CPP,
    NPC_INGVAR_UNDEAD_LIKE_CPP, NPC_KERISTRASZA_LIKE_CPP, NPC_KING_YMIRON_LIKE_CPP,
    NPC_MALGANIS_LIKE_CPP, NPC_MARWYN_LIKE_CPP, SPELL_KERI_FROZEN_PRISON_LIKE_CPP,
    WotlkDungeonBossEncounterLikeCpp,
};
pub use boss_encounters_early_5man::{
    BOSS_ID_ANOMALUS_LIKE_CPP, BOSS_ID_GORTOK_PALEHOOF_LIKE_CPP, BOSS_ID_HADRONOX_LIKE_CPP,
    BOSS_ID_KRIKTHIR_LIKE_CPP, BOSS_ID_MAGUS_TELESTRA_LIKE_CPP, BOSS_ID_NEXUS_COMMANDER_LIKE_CPP,
    BOSS_ID_ORMOROK_LIKE_CPP, BOSS_ID_PRINCE_KELESETH_UK_LIKE_CPP,
    BOSS_ID_SKADI_THE_RUTHLESS_LIKE_CPP, BOSS_ID_SKARVALD_DALRONN_LIKE_CPP,
    BOSS_ID_SVALA_SORROWGRAVE_LIKE_CPP, Early5ManBossKindLikeCpp, NPC_ANOMALUS_LIKE_CPP,
    NPC_COMMANDER_KOLURG_LIKE_CPP, NPC_COMMANDER_STOUTBEARD_LIKE_CPP, NPC_DALRONN_LIKE_CPP,
    NPC_GORTOK_PALEHOOF_LIKE_CPP, NPC_HADRONOX_LIKE_CPP, NPC_KRIKTHIR_LIKE_CPP,
    NPC_MAGUS_TELESTRA_LIKE_CPP, NPC_ORMOROK_LIKE_CPP, NPC_PRINCE_KELESETH_UK_LIKE_CPP,
    NPC_SKADI_THE_RUTHLESS_LIKE_CPP, NPC_SKARVALD_LIKE_CPP, NPC_SVALA_SORROWGRAVE_LIKE_CPP,
    WotlkEarly5ManBossLikeCpp,
};
pub use boss_encounters_frozen_toc5::{
    BOSS_ID_BRONJAHM_LIKE_CPP, BOSS_ID_CONFESSOR_PALETRESS_LIKE_CPP,
    BOSS_ID_DEVOURER_OF_SOULS_LIKE_CPP, BOSS_ID_EADRIC_THE_PURE_LIKE_CPP,
    BOSS_ID_GARFROST_LIKE_CPP, BOSS_ID_GRAND_CHAMPIONS_LIKE_CPP,
    BOSS_ID_HOR_LICH_KING_ESCAPE_LIKE_CPP, BOSS_ID_KRICK_AND_ICK_LIKE_CPP,
    BOSS_ID_THE_BLACK_KNIGHT_LIKE_CPP, BOSS_ID_TYRANNUS_LIKE_CPP, FrozenToc5BossKindLikeCpp,
    NPC_BRONJAHM_LIKE_CPP, NPC_CONFESSOR_PALETRESS_LIKE_CPP, NPC_DEVOURER_OF_SOULS_LIKE_CPP,
    NPC_EADRIC_THE_PURE_LIKE_CPP, NPC_GARFROST_LIKE_CPP, NPC_HOR_LICH_KING_ESCAPE_LIKE_CPP,
    NPC_ICK_LIKE_CPP, NPC_KRICK_LIKE_CPP, NPC_THE_BLACK_KNIGHT_LIKE_CPP, NPC_TOC5_JACOB_LIKE_CPP,
    NPC_TOC5_MOKRA_LIKE_CPP, NPC_TYRANNUS_LIKE_CPP, WotlkFrozenToc5BossLikeCpp,
};
pub use boss_encounters_icc_extra::{
    BOSS_ID_BLOOD_PRINCE_COUNCIL_LIKE_CPP, BOSS_ID_BLOOD_QUEEN_LANATHEL_LIKE_CPP,
    BOSS_ID_FESTERGUT_LIKE_CPP, BOSS_ID_GUNSHIP_LIKE_CPP, BOSS_ID_MALYGOS_LIKE_CPP,
    BOSS_ID_ONYXIA_LIKE_CPP, BOSS_ID_ROTFACE_LIKE_CPP, BOSS_ID_VALITHRIA_DREAMWALKER_LIKE_CPP,
    IccExtraBossKindLikeCpp, NPC_BLOOD_QUEEN_LANATHEL_LIKE_CPP, NPC_FESTERGUT_LIKE_CPP,
    NPC_IGB_MURADIN_LIKE_CPP, NPC_IGB_SAURFANG_LIKE_CPP, NPC_MALYGOS_LIKE_CPP, NPC_ONYXIA_LIKE_CPP,
    NPC_PRINCE_KELESETH_LIKE_CPP, NPC_PRINCE_TALDARAM_LIKE_CPP, NPC_PRINCE_VALANAR_LIKE_CPP,
    NPC_ROTFACE_LIKE_CPP, NPC_VALITHRIA_DREAMWALKER_LIKE_CPP, WotlkIccExtraBossLikeCpp,
};
pub use boss_encounters_icc_ulduar::{
    BOSS_ID_DEATHBRINGER_SAURFANG_LIKE_CPP, BOSS_ID_FLAME_LEVIATHAN_LIKE_CPP,
    BOSS_ID_FREYA_LIKE_CPP, BOSS_ID_LADY_DEATHWHISPER_LIKE_CPP, BOSS_ID_MIMIRON_LIKE_CPP,
    BOSS_ID_PROFESSOR_PUTRICIDE_LIKE_CPP, BOSS_ID_SINDRAGOSA_LIKE_CPP, BOSS_ID_THORIM_LIKE_CPP,
    NPC_DEATHBRINGER_SAURFANG_LIKE_CPP, NPC_FLAME_LEVIATHAN_LIKE_CPP, NPC_FREYA_LIKE_CPP,
    NPC_LADY_DEATHWHISPER_LIKE_CPP, NPC_MIMIRON_LIKE_CPP, NPC_PROFESSOR_PUTRICIDE_LIKE_CPP,
    NPC_SINDRAGOSA_LIKE_CPP, NPC_THORIM_LIKE_CPP, WotlkWingBossEncounterLikeCpp,
};
pub use boss_encounters_late_5man::{
    BOSS_ID_CYANIGOSA_LIKE_CPP, BOSS_ID_DRAKKARI_COLOSSUS_LIKE_CPP,
    BOSS_ID_ECK_THE_FEROCIOUS_LIKE_CPP, BOSS_ID_EREKEM_LIKE_CPP, BOSS_ID_GAL_DARAH_LIKE_CPP,
    BOSS_ID_GENERAL_BJARNGRIM_LIKE_CPP, BOSS_ID_ICHORON_LIKE_CPP, BOSS_ID_IONAR_LIKE_CPP,
    BOSS_ID_KRYSTALLUS_LIKE_CPP, BOSS_ID_LAVANTHOR_LIKE_CPP, BOSS_ID_LOKEN_LIKE_CPP,
    BOSS_ID_MAIDEN_OF_GRIEF_LIKE_CPP, BOSS_ID_MOORABI_LIKE_CPP, BOSS_ID_MORAGG_LIKE_CPP,
    BOSS_ID_SJONNIR_LIKE_CPP, BOSS_ID_SLAD_RAN_LIKE_CPP, BOSS_ID_TRIBUNAL_OF_AGES_LIKE_CPP,
    BOSS_ID_VOLKHAN_LIKE_CPP, BOSS_ID_XEVOZZ_LIKE_CPP, BOSS_ID_ZURAMAT_LIKE_CPP,
    Late5ManBossKindLikeCpp, NPC_CYANIGOSA_LIKE_CPP, NPC_DRAKKARI_COLOSSUS_LIKE_CPP,
    NPC_ECK_THE_FEROCIOUS_LIKE_CPP, NPC_EREKEM_LIKE_CPP, NPC_GAL_DARAH_LIKE_CPP,
    NPC_GENERAL_BJARNGRIM_LIKE_CPP, NPC_HOS_BRANN_TRIBUNAL_LIKE_CPP, NPC_ICHORON_LIKE_CPP,
    NPC_IONAR_LIKE_CPP, NPC_KRYSTALLUS_LIKE_CPP, NPC_LAVANTHOR_LIKE_CPP, NPC_LOKEN_LIKE_CPP,
    NPC_MAIDEN_OF_GRIEF_LIKE_CPP, NPC_MOORABI_LIKE_CPP, NPC_MORAGG_LIKE_CPP, NPC_SJONNIR_LIKE_CPP,
    NPC_SLAD_RAN_LIKE_CPP, NPC_VOLKHAN_LIKE_CPP, NPC_XEVOZZ_LIKE_CPP, NPC_ZURAMAT_LIKE_CPP,
    WotlkLate5ManBossLikeCpp,
};
pub use boss_encounters_mid_5man::{
    BOSS_ID_AMANITAR_LIKE_CPP, BOSS_ID_CHRONO_LORD_EPOCH_LIKE_CPP, BOSS_ID_DRAKOS_LIKE_CPP,
    BOSS_ID_ELDER_NADOX_LIKE_CPP, BOSS_ID_EREGOS_LIKE_CPP, BOSS_ID_HERALD_VOLAZJ_LIKE_CPP,
    BOSS_ID_INFINITE_CORRUPTOR_LIKE_CPP, BOSS_ID_JEDOGA_SHADOWSEEKER_LIKE_CPP,
    BOSS_ID_KING_DRED_LIKE_CPP, BOSS_ID_MEATHOOK_LIKE_CPP, BOSS_ID_NOVOS_LIKE_CPP,
    BOSS_ID_PRINCE_TALDARAM_AK_LIKE_CPP, BOSS_ID_SALRAMM_LIKE_CPP, BOSS_ID_THARON_JA_LIKE_CPP,
    BOSS_ID_TROLLGORE_LIKE_CPP, BOSS_ID_UROM_LIKE_CPP, BOSS_ID_VAROS_LIKE_CPP,
    Mid5ManBossKindLikeCpp, NPC_AMANITAR_LIKE_CPP, NPC_CHRONO_LORD_EPOCH_LIKE_CPP,
    NPC_DRAKOS_LIKE_CPP, NPC_ELDER_NADOX_LIKE_CPP, NPC_EREGOS_LIKE_CPP, NPC_HERALD_VOLAZJ_LIKE_CPP,
    NPC_INFINITE_CORRUPTOR_LIKE_CPP, NPC_JEDOGA_SHADOWSEEKER_LIKE_CPP, NPC_KING_DRED_LIKE_CPP,
    NPC_MEATHOOK_LIKE_CPP, NPC_NOVOS_LIKE_CPP, NPC_PRINCE_TALDARAM_AK_LIKE_CPP,
    NPC_SALRAMM_LIKE_CPP, NPC_THARON_JA_LIKE_CPP, NPC_TROLLGORE_LIKE_CPP, NPC_UROM_LIKE_CPP,
    NPC_VAROS_LIKE_CPP, WotlkMid5ManBossLikeCpp,
};
pub use boss_encounters_naxx_extra::{
    BOSS_ID_ANUBREKHAN_LIKE_CPP, BOSS_ID_FAERLINA_LIKE_CPP, BOSS_ID_GLUTH_LIKE_CPP,
    BOSS_ID_GOTHIK_LIKE_CPP, BOSS_ID_GROBBULUS_LIKE_CPP, BOSS_ID_MAEXXNA_LIKE_CPP,
    BOSS_ID_NOTH_LIKE_CPP, BOSS_ID_RAZUVIOUS_LIKE_CPP, GO_NAXX_ANUB_DOOR_LIKE_CPP,
    GO_NAXX_FAERLINA_WEB_LIKE_CPP, GO_NAXX_GLUTH_EXIT_DOOR_LIKE_CPP,
    GO_NAXX_GOTHIK_EXIT_DOOR_LIKE_CPP, GO_NAXX_NOTH_EXIT_DOOR_LIKE_CPP,
    GO_NAXX_RAZUVIOUS_DOOR_LIKE_CPP, NPC_ANUBREKHAN_LIKE_CPP, NPC_CRYPT_GUARD_LIKE_CPP,
    NPC_FAERLINA_LIKE_CPP, NPC_GLUTH_LIKE_CPP, NPC_GOTHIK_LIKE_CPP,
    NPC_GOTHIK_LIVE_TRAINEE_LIKE_CPP, NPC_GROBBULUS_LIKE_CPP, NPC_MAEXXNA_LIKE_CPP,
    NPC_MAEXXNA_SPIDERLING_LIKE_CPP, NPC_NOTH_LIKE_CPP, NPC_PLAGUED_WARRIOR_LIKE_CPP,
    NPC_RAZUVIOUS_LIKE_CPP, NPC_ZOMBIE_CHOW_10_LIKE_CPP, NPC_ZOMBIE_CHOW_25_LIKE_CPP,
    NaxxExtraBossKindLikeCpp, WotlkNaxxExtraBossLikeCpp,
};
pub use boss_encounters_naxx_toc::{
    BOSS_ID_FACTION_CHAMPIONS_LIKE_CPP, BOSS_ID_FOUR_HORSEMEN_LIKE_CPP, BOSS_ID_HEIGAN_LIKE_CPP,
    BOSS_ID_LOATHEB_LIKE_CPP, BOSS_ID_NORTHREND_BEASTS_LIKE_CPP, BOSS_ID_SAPPHIRON_LIKE_CPP,
    BOSS_ID_THADDIUS_LIKE_CPP, BOSS_ID_TWIN_VALKYR_LIKE_CPP,
    NPC_FACTION_CHAMPIONS_CONTROLLER_LIKE_CPP, NPC_FEUGEN_LIKE_CPP,
    NPC_FOUR_HORSEMEN_BARON_LIKE_CPP, NPC_FOUR_HORSEMEN_LADY_LIKE_CPP,
    NPC_FOUR_HORSEMEN_SIR_LIKE_CPP, NPC_FOUR_HORSEMEN_THANE_LIKE_CPP, NPC_HEIGAN_LIKE_CPP,
    NPC_LOATHEB_LIKE_CPP, NPC_NORTHREND_BEASTS_ACIDMAW_LIKE_CPP,
    NPC_NORTHREND_BEASTS_DREADSCALE_LIKE_CPP, NPC_NORTHREND_BEASTS_GORMOK_LIKE_CPP,
    NPC_NORTHREND_BEASTS_ICEHOWL_LIKE_CPP, NPC_SAPPHIRON_LIKE_CPP, NPC_STALAGG_LIKE_CPP,
    NPC_THADDIUS_LIKE_CPP, NPC_TWIN_VALKYR_EYDIS_LIKE_CPP, NPC_TWIN_VALKYR_FJOLA_LIKE_CPP,
    NaxxTocTimer, WotlkNaxxTocBossEncounterLikeCpp,
};
pub use boss_encounters_ulduar_extra::{
    BOSS_ID_ASSEMBLY_OF_IRON_LIKE_CPP, BOSS_ID_AURIAYA_LIKE_CPP, BOSS_ID_GENERAL_VEZAX_LIKE_CPP,
    BOSS_ID_HODIR_LIKE_CPP, BOSS_ID_IGNIS_LIKE_CPP, BOSS_ID_KOLOGARN_LIKE_CPP,
    BOSS_ID_RAZORSCALE_LIKE_CPP, GO_ULDUAR_ANCIENT_GATE_LIKE_CPP, GO_ULDUAR_ARCHIVUM_DOOR_LIKE_CPP,
    GO_ULDUAR_HODIR_DOOR_LIKE_CPP, GO_ULDUAR_HODIR_ICE_DOOR_LIKE_CPP,
    GO_ULDUAR_HODIR_RARE_CACHE_10_LIKE_CPP, GO_ULDUAR_HODIR_RARE_CACHE_25_LIKE_CPP,
    GO_ULDUAR_VEZAX_DOOR_LIKE_CPP, NPC_AURIAYA_LIKE_CPP, NPC_GENERAL_VEZAX_LIKE_CPP,
    NPC_HODIR_LIKE_CPP, NPC_IGNIS_IRON_CONSTRUCT_LIKE_CPP, NPC_IGNIS_LIKE_CPP,
    NPC_KOLOGARN_LEFT_ARM_LIKE_CPP, NPC_KOLOGARN_LIKE_CPP, NPC_KOLOGARN_RIGHT_ARM_LIKE_CPP,
    NPC_RAZORSCALE_LIKE_CPP, NPC_RUNEMASTER_MOLGEIM_LIKE_CPP, NPC_STEELBREAKER_LIKE_CPP,
    NPC_STORMCALLER_BRUNDIR_LIKE_CPP, UlduarExtraBossKindLikeCpp, WotlkUlduarExtraBossLikeCpp,
};
pub use boss_encounters_ulduar_toc::{
    BOSS_ID_ALGALON_LIKE_CPP, BOSS_ID_ANUBARAK_TRIAL_LIKE_CPP, BOSS_ID_HALION_LIKE_CPP,
    BOSS_ID_LORD_JARAXXUS_LIKE_CPP, BOSS_ID_XT002_LIKE_CPP, BOSS_ID_YOGG_SARON_LIKE_CPP,
    NPC_ALGALON_THE_OBSERVER_LIKE_CPP, NPC_ANUBARAK_TRIAL_LIKE_CPP, NPC_HALION_LIKE_CPP,
    NPC_LORD_JARAXXUS_LIKE_CPP, NPC_XT002_DECONSTRUCTOR_LIKE_CPP, NPC_YOGG_SARON_LIKE_CPP,
    WotlkTier2BossEncounterLikeCpp,
};
pub use boss_encounters_voa::{
    BOSS_ID_ARCHAVON_LIKE_CPP, BOSS_ID_EMALON_LIKE_CPP, BOSS_ID_KORALON_LIKE_CPP,
    BOSS_ID_TORAVON_LIKE_CPP, NPC_ARCHAVON_LIKE_CPP, NPC_EMALON_LIKE_CPP, NPC_KORALON_LIKE_CPP,
    NPC_TEMPEST_MINION_LIKE_CPP, NPC_TORAVON_LIKE_CPP, VoaBossKindLikeCpp, WotlkVoaBossLikeCpp,
};
pub use constants::{
    DIFFICULTY_10_N_LIKE_CPP, DIFFICULTY_NORMAL_LIKE_CPP, DIFFICULTY_NORMAL_RAID_LIKE_CPP,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use contracts::RepresentedAreaZoneCriteriaLikeCpp;
pub use contracts::{RepresentedAdventureMapStartQuestLikeCpp, RepresentedPendingBind};
pub use difficulty::SessionDifficultyKindLikeCpp;
pub use dungeon_finding_handlers::{
    DungeonFindingHandlerCxLikeCpp, DungeonFindingHandlerHostLikeCpp,
    register_dungeon_finding_handlers_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use fixtures::InstanceTestFixtureLikeCpp;
pub use group_handlers::GroupPublicationTailLikeCpp;
pub use group_handlers::resolved_group_guid_like_cpp;
pub use group_handlers::{
    GroupHandlerCxLikeCpp, GroupHandlerHostLikeCpp, register_group_handlers_like_cpp,
};
pub use group_membership::{
    authoritative_group_membership_like_cpp, current_group_member_guids_for_tap_like_cpp,
    current_player_is_in_raid_group_like_cpp, represented_player_is_same_raid_with_like_cpp,
    reset_group_update_sequence_if_needed_like_cpp,
};
pub use group_session::{
    GroupSessionHostLikeCpp, apply_group_publication_tail_like_cpp,
    handle_apply_group_difficulty_command_like_cpp, handle_apply_group_join_command_like_cpp,
    handle_apply_group_removal_command_like_cpp, handle_apply_group_subgroup_command_like_cpp,
    handle_send_party_update_command_like_cpp, reconcile_group_state_like_cpp,
};
pub use handlers::confirm_pending_bind_like_cpp;
pub use handlers::{
    InstanceDifficultyHandlerCxLikeCpp, InstanceLockOperationsHandlerCxLikeCpp,
    InstanceLockResponseOutcomeLikeCpp, InstanceRaidInfoHandlerCxLikeCpp,
    InstanceResetMethodLikeCpp, InstancesHandlerHostLikeCpp,
    handle_instance_lock_response_like_cpp, handle_request_raid_info_like_cpp,
    handle_reset_instances_like_cpp, handle_set_difficulty_id_like_cpp,
    handle_set_dungeon_difficulty_like_cpp, handle_set_raid_difficulty_like_cpp,
    handle_set_saved_instance_extend_like_cpp, handle_toggle_difficulty_like_cpp,
    register_instance_handlers_like_cpp, reset_represented_instances_like_cpp,
};
pub use instance_blueprints::{
    INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, INSTANCE_MAP_NAXXRAMAS_LIKE_CPP,
    INSTANCE_MAP_THE_NEXUS_LIKE_CPP, INSTANCE_MAP_TRIAL_OF_THE_CRUSADER_LIKE_CPP,
    INSTANCE_MAP_ULDUAR_LIKE_CPP, INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP,
    create_wotlk_instance_script_like_cpp, instance_script_register_for_map_like_cpp,
    supported_wotlk_instance_blueprint_maps_like_cpp,
};
pub use instance_blueprints_more::{
    INSTANCE_MAP_AHNKAHET_LIKE_CPP, INSTANCE_MAP_AZJOL_NERUB_LIKE_CPP,
    INSTANCE_MAP_CULLING_OF_STRATHOLME_LIKE_CPP, INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP,
    INSTANCE_MAP_EYE_OF_ETERNITY_LIKE_CPP, INSTANCE_MAP_FORGE_OF_SOULS_LIKE_CPP,
    INSTANCE_MAP_GUNDRAK_LIKE_CPP, INSTANCE_MAP_HALLS_OF_LIGHTNING_LIKE_CPP,
    INSTANCE_MAP_HALLS_OF_REFLECTION_LIKE_CPP, INSTANCE_MAP_HALLS_OF_STONE_LIKE_CPP,
    INSTANCE_MAP_OBSIDIAN_SANCTUM_LIKE_CPP, INSTANCE_MAP_ONYXIAS_LAIR_LIKE_CPP,
    INSTANCE_MAP_PIT_OF_SARON_LIKE_CPP, INSTANCE_MAP_RUBY_SANCTUM_LIKE_CPP,
    INSTANCE_MAP_THE_OCULUS_LIKE_CPP, INSTANCE_MAP_TRIAL_OF_THE_CHAMPION_LIKE_CPP,
    INSTANCE_MAP_UTGARDE_PINNACLE_LIKE_CPP, INSTANCE_MAP_VAULT_OF_ARCHAVON_LIKE_CPP,
    INSTANCE_MAP_VIOLET_HOLD_LIKE_CPP,
};
pub use instance_script::{
    CRITERIA_FAIL_EVENT_SEND_EVENT_LIKE_CPP, CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
    EncounterDoorBehaviorLikeCpp, EncounterStateLikeCpp, InstanceBossInfoLikeCpp,
    InstanceDoorRuleLikeCpp, InstanceGameEventTriggerOutcomeLikeCpp, InstanceScriptStateLikeCpp,
    SetBossStateOutcomeLikeCpp, instance_script_advance_combat_resurrections_like_cpp,
    instance_script_apply_smart_inst_data_like_cpp,
    instance_script_apply_smart_inst_data_with_door_guids_like_cpp,
    instance_script_award_criteria_on_map_like_cpp,
    instance_script_award_encounter_achievements_on_map_like_cpp, instance_script_clear_like_cpp,
    instance_script_combat_resurrections_like_cpp,
    instance_script_completed_encounters_mask_like_cpp, instance_script_ensure_registered_like_cpp,
    instance_script_get_guid_data_like_cpp,
    instance_script_grant_due_combat_resurrections_like_cpp,
    instance_script_initialize_combat_resurrections_like_cpp,
    instance_script_player_timed_criteria_remaining_ms_like_cpp,
    instance_script_register_door_on_map_like_cpp, instance_script_register_like_cpp,
    instance_script_set_boss_state_like_cpp, instance_script_set_boss_state_on_map_like_cpp,
    instance_script_set_data_like_cpp, instance_script_set_guid_data_like_cpp,
    instance_script_tick_all_timed_criteria_like_cpp, instance_script_trigger_game_event_like_cpp,
    instance_script_triggered_events_like_cpp,
};
pub use instance_script_combat_res::{
    CombatResurrectionUseOutcomeLikeCpp, instance_script_is_combat_resurrection_exhausted_like_cpp,
    instance_script_try_use_combat_resurrection_like_cpp,
};
pub use instance_script_doors::{
    instance_script_register_doors_batch_like_cpp, instance_script_resolve_door_guids_like_cpp,
    instance_script_sync_encounter_bits_like_cpp,
    instance_script_sync_spawned_doors_on_map_like_cpp, instance_script_unregister_door_like_cpp,
};
pub use instance_script_persistence::{
    build_instance_script_save_plan_like_cpp, build_instance_script_save_plan_with_store_like_cpp,
    drain_pending_instance_lock_persistence_plans_like_cpp,
    hydrate_instance_scripts_from_port_like_cpp, hydrate_instance_scripts_from_rows_like_cpp,
    persist_instance_script_state_like_cpp, push_pending_instance_lock_persistence_plan_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use instance_session::represented_taxi_usable_mount_displays_like_cpp;
pub use instance_session::update_changed_player_phase_conditions_like_cpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use instance_session::{
    AREA_FLAG_ENEMIES_PVP_FLAGGED_LIKE_CPP, set_represented_tavern_resting_like_cpp,
    update_area_represented_with_rest_update_like_cpp,
};
pub use instance_session::{
    AreaTriggerCatalogAccessLikeCpp, AreaTriggerHostLikeCpp,
    CreateMapSideEffectApplySummaryLikeCpp, InstanceSessionHostLikeCpp, REST_FLAG_IN_CITY_LIKE_CPP,
    REST_FLAG_IN_FACTION_AREA_LIKE_CPP, REST_FLAG_IN_TAVERN_LIKE_CPP,
    TRANSFER_ABORT_DIFFICULTY_LIKE_CPP, TRANSFER_ABORT_ERROR_LIKE_CPP,
    TRANSFER_ABORT_MAX_PLAYERS_LIKE_CPP, TRANSFER_ABORT_NEED_GROUP_LIKE_CPP,
    TRANSFER_ABORT_TOO_MANY_INSTANCES_LIKE_CPP, TRANSFER_ABORT_ZONE_IN_COMBAT_LIKE_CPP,
    access_requirement_abort_like_cpp, access_requirement_leader_has_achievement_like_cpp,
    apply_create_map_side_effects_like_cpp,
    check_area_explore_and_outdoor_represented_with_catalogs_like_cpp,
    check_area_triggers_with_catalogs_like_cpp, create_map_active_instance_lock_context_like_cpp,
    create_map_active_instance_lock_context_with_expiry_like_cpp,
    create_map_instance_owner_guid_like_cpp, create_map_player_context_like_cpp,
    ensure_canonical_login_map_for_current_player_like_cpp,
    ensure_canonical_player_owner_for_map_like_cpp,
    ensure_canonical_world_map_for_current_player_like_cpp, handle_activate_taxi,
    handle_area_trigger_with_catalogs_like_cpp,
    handle_represented_tavern_area_trigger_with_catalog_like_cpp,
    load_represented_explored_zones_like_cpp, load_represented_player_difficulties_like_cpp,
    load_represented_xp_rest_bonus_like_cpp, player_cannot_enter_target_map_like_cpp,
    player_explored_zones_snapshot_like_cpp, player_is_in_area_trigger_radius_like_cpp,
    prepare_canonical_map_entry_like_cpp, remove_player_rest_flag_like_cpp,
    revalidate_represented_tavern_resting_with_catalog_like_cpp, set_player_rest_flag_like_cpp,
    take_player_deferred_rest_flag_update_dirty_like_cpp,
    try_attach_worldport_destination_like_cpp,
    try_attach_worldport_destination_with_grid_load_like_cpp,
    try_attach_worldport_destination_with_publication_like_cpp, update_zone_represented_like_cpp,
    update_zone_represented_without_rest_update_packet_like_cpp,
    with_owned_player_mut_for_rest_like_cpp,
};
pub use lfg_fanout::{
    build_lfg_boot_player_for_recipient_like_cpp, fanout_boot_player_update_from_core_like_cpp,
    fanout_boot_player_update_like_cpp,
};
pub use lfg_manager::LfgSocialIgnoreSnapshotLikeCpp;
pub use lfg_reward_delivery::{
    LfgEncounterCompletionOutcomeLikeCpp, PeriodicQuestResetDeliverySummaryLikeCpp,
    deliver_lfg_dungeon_rewards_on_map_like_cpp, on_dungeon_encounter_done_on_map_like_cpp,
    run_periodic_quest_resets_across_maps_like_cpp,
    try_reward_global_lfg_on_encounter_done_like_cpp,
};
pub use lfg_reward_grants::{
    LfgGrantedCurrencyLikeCpp, LfgGrantedItemLikeCpp, grant_lfg_reward_xp_like_cpp,
};
pub use lfg_rewards::{
    DAILY_QUEST_RESET_DEFAULT_HOUR_LIKE_CPP, DIFFICULTY_HEROIC_DUNGEON_LIKE_CPP,
    DailyQuestResetOutcomeLikeCpp, LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP,
    LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP, LfgDungeonRewardPayoutLikeCpp,
    LfgRewardCompletionSummaryLikeCpp, PeriodicQuestResetScheduleLikeCpp,
    PeriodicQuestResetTickOutcomeLikeCpp, SECONDS_PER_DAY_LIKE_CPP, SECONDS_PER_WEEK_LIKE_CPP,
    WEEKLY_QUEST_RESET_DEFAULT_WDAY_LIKE_CPP, apply_daily_reset_on_map_if_due_like_cpp,
    apply_periodic_resets_on_map_if_due_like_cpp, next_daily_reset_timestamp_like_cpp,
    next_monthly_reset_timestamp_like_cpp, next_weekly_reset_timestamp_like_cpp,
    persist_due_periodic_quest_resets_like_cpp, reset_player_daily_lfg_and_quests_like_cpp,
    reset_player_monthly_quests_like_cpp, reset_player_weekly_quests_like_cpp,
    reward_lfg_dungeon_done_on_map_like_cpp, reward_lfg_dungeon_done_with_selected_on_map_like_cpp,
};
pub use lfg_teleport::{
    LfgTeleportCatalogsLikeCpp, execute_lfg_teleport_on_host_like_cpp,
    handle_apply_group_join_with_lfg_teleport_like_cpp,
    handle_apply_group_removal_with_lfg_teleport_like_cpp, handle_df_teleport_on_host_like_cpp,
};
pub use lfg_timeouts::{
    LfgTimeoutDeliveryLikeCpp, tick_global_lfg_timeouts_like_cpp,
    tick_lfg_timeouts_on_manager_like_cpp,
};
pub use map_key::{
    map_db2_entries_downscaled_from_stores_like_cpp, map_db2_entries_from_stores_like_cpp,
};
pub use outdoor_pvp::{
    HpTowerLikeCpp, NaWyvernRoostLikeCpp, OPVP_HP_BUFF_ZONES_LIKE_CPP,
    OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP, OPVP_HP_SPELL_ALLIANCE_KILL_REWARD_LIKE_CPP,
    OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP, OPVP_HP_SPELL_HORDE_KILL_REWARD_LIKE_CPP,
    OPVP_NA_BUFF_ZONE_LIKE_CPP, OPVP_NA_CAPTURE_WINDOW_MS_LIKE_CPP, OPVP_NA_GUARDS_MAX_LIKE_CPP,
    OPVP_NA_SPELL_CAPTURE_BUFF_LIKE_CPP, OPVP_NA_SPELL_KILL_TOKEN_ALLIANCE_LIKE_CPP,
    OPVP_NA_SPELL_KILL_TOKEN_HORDE_LIKE_CPP, OPVP_SI_AREATRIGGER_ALLIANCE_LIKE_CPP,
    OPVP_SI_AREATRIGGER_HORDE_LIKE_CPP, OPVP_SI_BUFF_ZONES_LIKE_CPP,
    OPVP_SI_MAX_RESOURCES_LIKE_CPP, OPVP_SI_SPELL_CENARION_FAVOR_LIKE_CPP,
    OPVP_SI_SPELL_SILITHYST_FLAG_LIKE_CPP, OPVP_SI_SPELL_TRACES_OF_SILITHYST_LIKE_CPP,
    OPVP_TF_BUFF_ZONES_LIKE_CPP, OPVP_TF_LOCK_TIME_MS_LIKE_CPP,
    OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP, OPVP_TF_TOWER_COUNT_LIKE_CPP,
    OPVP_ZM_BUFF_ZONES_LIKE_CPP, OPVP_ZM_NPC_ALLIANCE_FIELD_SCOUT_LIKE_CPP,
    OPVP_ZM_NPC_HORDE_FIELD_SCOUT_LIKE_CPP, OPVP_ZM_SPELL_BATTLE_STANDARD_ALLIANCE_LIKE_CPP,
    OPVP_ZM_SPELL_BATTLE_STANDARD_HORDE_LIKE_CPP, OPVP_ZM_SPELL_CAPTURE_BUFF_LIKE_CPP,
    OutdoorPvpHellfireStateLikeCpp, OutdoorPvpManagerLikeCpp, OutdoorPvpNagrandStateLikeCpp,
    OutdoorPvpSilithusStateLikeCpp, OutdoorPvpTerokkarStateLikeCpp,
    OutdoorPvpZangarmarshStateLikeCpp, TfTowerLikeCpp, ZmBeaconLikeCpp,
};
pub use outdoor_pvp_capture_tick::{
    CapturePointBindingLikeCpp, CapturePointRuntimeStateLikeCpp, CapturePointStateLikeCpp,
    CapturePointTargetLikeCpp, GAMEOBJECT_TYPE_CONTROL_ZONE_LIKE_CPP,
    capture_point_state_snapshot_like_cpp, register_capture_point_binding_like_cpp,
    reset_capture_point_runtime_for_tests_like_cpp,
    tick_outdoor_pvp_capture_points_on_maps_lazy_like_cpp,
    tick_outdoor_pvp_capture_points_on_maps_like_cpp,
};
pub use outdoor_pvp_runtime::{
    ALL_OUTDOOR_PVP_ZONE_BUFF_SPELLS_LIKE_CPP, GlobalOutdoorPvpRuntimeLikeCpp,
    OutdoorPvpTickOutcomeLikeCpp, global_outdoor_pvp_snapshot_like_cpp,
    global_outdoor_pvp_zone_buff_like_cpp, reset_global_outdoor_pvp_for_tests_like_cpp,
    sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_lazy_like_cpp,
    sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_like_cpp,
    sync_player_outdoor_pvp_zone_buff_from_core_like_cpp, tick_global_outdoor_pvp_like_cpp,
    wg_runtime_breach_vault_like_cpp, with_global_outdoor_pvp_mut_like_cpp,
};
pub use pvp_handlers::{
    BG_AFK_IDLE_DURATION_MS_LIKE_CPP, BG_AFK_INACTIVE_DURATION_MS_LIKE_CPP,
    BG_AFK_REPORT_THRESHOLD_LIKE_CPP, BG_AFK_REPORTER_LIMIT_LIKE_CPP, SPELL_BG_IDLE_LIKE_CPP,
    SPELL_BG_INACTIVE_LIKE_CPP, clear_bg_afk_debuffs_on_leave_from_core_like_cpp,
    clear_bg_afk_idle_from_core_like_cpp, is_arena_map_like_cpp,
    is_battleground_or_arena_map_like_cpp, is_non_arena_battleground_map_like_cpp,
    reset_bg_afk_reports_for_tests_like_cpp, tick_bg_afk_debuffs_on_manager_lazy_like_cpp,
    tick_bg_afk_debuffs_on_manager_like_cpp,
};
pub use pvp_spawn_runtime::{
    PvpMapSpawnActionLikeCpp, active_pvp_vehicle_count_like_cpp,
    apply_pending_pvp_map_spawn_actions_like_cpp, enqueue_pvp_map_spawn_action_like_cpp,
    register_bg_prep_doors_like_cpp, register_sota_objective_gos_like_cpp,
    register_wg_titan_relic_go_like_cpp, reset_global_pvp_spawn_runtime_for_tests_like_cpp,
    spawn_wg_workshop_vehicle_on_manager_like_cpp,
};
pub use state::InstanceState;
pub use wintergrasp::{
    WG_ALL_SOUTH_TOWERS_TIME_REDUCTION_MS_LIKE_CPP, WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP,
    WG_DEFAULT_NO_WAR_TIME_MS_LIKE_CPP, WG_MAP_ID_LIKE_CPP, WG_SPELL_CORPORAL_LIKE_CPP,
    WG_SPELL_ESSENCE_OF_WINTERGRASP_LIKE_CPP, WG_SPELL_FIRST_LIEUTENANT_LIKE_CPP,
    WG_SPELL_TENACITY_LIKE_CPP, WG_SPELL_TENACITY_VEHICLE_LIKE_CPP,
    WG_TENACITY_MAX_STACKS_LIKE_CPP, WG_VEHICLES_PER_WORKSHOP_LIKE_CPP, WG_WORKSHOP_COUNT_LIKE_CPP,
    WG_ZONE_ID_LIKE_CPP, WgBattleOutcomeLikeCpp, WgPlayerRankLikeCpp, WgTowerLikeCpp,
    WgWorkshopLikeCpp, WintergraspStateLikeCpp, compute_wintergrasp_tenacity_like_cpp,
};
pub use wintergrasp_scripts::{
    GO_WG_VEHICLE_TELEPORTER_LIKE_CPP, NPC_WG_CONTROL_ARMS_LIKE_CPP,
    NPC_WG_GNOMISH_ENGINEER_LIKE_CPP, NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
    NPC_WG_TOWER_CANNON_LIKE_CPP, WG_CONTROL_ARMS_SEARCH_RANGE_LIKE_CPP,
    WG_DEFAULT_MAX_PLAYERS_PER_TEAM_LIKE_CPP, WG_DEFAULT_MIN_LEVEL_LIKE_CPP,
    WG_DEFAULT_MIN_PLAYERS_PER_TEAM_LIKE_CPP, WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP,
    WG_FACTION_HORDE_GENERIC_LIKE_CPP, WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP,
    WG_GOSSIP_ACTION_BUILD_DEMOLISHER_LIKE_CPP, WG_GOSSIP_ACTION_BUILD_SIEGE_ENGINE_LIKE_CPP,
    WG_GOSSIP_ACTION_CANNOT_BUILD_MORE_LIKE_CPP, WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP,
    WG_GOSSIP_HELLO_DEMO1_LIKE_CPP, WG_GOSSIP_HELLO_DEMO2_LIKE_CPP, WG_GOSSIP_HELLO_DEMO3_LIKE_CPP,
    WG_GOSSIP_HELLO_DEMO4_LIKE_CPP, WG_GOSSIP_OPTION_NPC_NONE_LIKE_CPP,
    WG_GOSSIP_SENDER_MAIN_LIKE_CPP, WG_GOSSIPTEXT_GY_ALLIANCE_LIKE_CPP,
    WG_GOSSIPTEXT_GY_HORDE_LIKE_CPP, WG_GOSSIPTEXT_GY_KEEP_LIKE_CPP, WG_GOSSIPTEXT_GY_NE_LIKE_CPP,
    WG_GOSSIPTEXT_GY_NW_LIKE_CPP, WG_GOSSIPTEXT_GY_SE_LIKE_CPP, WG_GOSSIPTEXT_GY_SW_LIKE_CPP,
    WG_GRAVEYARD_COUNT_LIKE_CPP, WG_GRAVEYARDS_LIKE_CPP, WG_NPCQUEUE_TEXT_A_NOWAR_LIKE_CPP,
    WG_NPCQUEUE_TEXT_A_QUEUE_LIKE_CPP, WG_NPCQUEUE_TEXT_A_WAR_LIKE_CPP,
    WG_NPCQUEUE_TEXT_H_NOWAR_LIKE_CPP, WG_NPCQUEUE_TEXT_H_QUEUE_LIKE_CPP,
    WG_NPCQUEUE_TEXT_H_WAR_LIKE_CPP, WG_NPCQUEUE_TEXTOPTION_JOIN_LIKE_CPP,
    WG_QUEUE_FROST_ARMOR_INTERVAL_MS_LIKE_CPP, WG_SPELL_ACTIVATE_CONTROL_ARMS_LIKE_CPP,
    WG_SPELL_BUILD_CATAPULT_FORCE_LIKE_CPP, WG_SPELL_BUILD_DEMOLISHER_FORCE_LIKE_CPP,
    WG_SPELL_BUILD_SIEGE_ALLIANCE_LIKE_CPP, WG_SPELL_BUILD_SIEGE_HORDE_LIKE_CPP,
    WG_SPELL_FROST_ARMOR_LIKE_CPP, WG_SPELL_RECRUIT_LIKE_CPP, WG_SPELL_TOWER_CONTROL_LIKE_CPP,
    WG_SPELL_VEHICLE_TELEPORT_LIKE_CPP, WG_START_GROUPING_SECS_LIKE_CPP,
    WG_TEAM_FACTION_ALLIANCE_LIKE_CPP, WG_TEAM_FACTION_HORDE_LIKE_CPP,
    WG_TELEPORTER_CHECK_INTERVAL_MS_LIKE_CPP, WG_TELEPORTER_DEST_X_OFFSET_LIKE_CPP,
    WG_TELEPORTER_DEST_Z_OFFSET_LIKE_CPP, WG_TELEPORTER_SEARCH_RANGE_LIKE_CPP,
    WG_TELEPORTER_TRIGGER_DESPAWN_MS_LIKE_CPP, WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP,
    WG_VEHICLES_LIST_LIKE_CPP, WG_WS_TIME_NEXT_BATTLE_LIKE_CPP, WINTERGRASP_NON_SPELL_SCRIPT_NAMES,
    WgConditionCtxLikeCpp, WgControlArmsCandidateLikeCpp, WgDidntStandCtxLikeCpp,
    WgDidntStandVictimLikeCpp, WgEngineerHelloCtxLikeCpp, WgEngineerSelectCtxLikeCpp,
    WgEngineerSelectOutcomeLikeCpp, WgGossipHelloOutcomeLikeCpp, WgGossipOptionLikeCpp,
    WgGraveyardIdLikeCpp, WgGraveyardSpecLikeCpp, WgNonSpellScriptKindLikeCpp,
    WgPlayerQueueStatusLikeCpp, WgQueueActionLikeCpp, WgQueueAiStateLikeCpp,
    WgQueueHelloCtxLikeCpp, WgQueueRejectLikeCpp, WgQueueSelectCtxLikeCpp,
    WgQueueSelectOutcomeLikeCpp, WgSpiritGuideHelloCtxLikeCpp, WgSpiritGuideSelectOutcomeLikeCpp,
    WgTeleporterPassengerLikeCpp, WgTeleporterStateLikeCpp, WgTeleporterVehicleLikeCpp,
    WgVehicleTeleportActionLikeCpp, WgWorldLocationLikeCpp,
    achievement_wg_didnt_stand_a_chance_on_check_like_cpp,
    condition_is_wintergrasp_alliance_on_check_like_cpp,
    condition_is_wintergrasp_horde_on_check_like_cpp,
    go_wg_vehicle_teleporter_get_valid_vehicle_like_cpp,
    go_wg_vehicle_teleporter_is_friendly_like_cpp,
    go_wg_vehicle_teleporter_on_gossip_hello_like_cpp,
    npc_wg_demolisher_engineer_gossip_hello_like_cpp,
    npc_wg_demolisher_engineer_gossip_select_like_cpp, npc_wg_queue_gossip_hello_like_cpp,
    npc_wg_queue_gossip_select_like_cpp, npc_wg_spirit_guide_gossip_hello_like_cpp,
    npc_wg_spirit_guide_gossip_select_like_cpp, wg_demolisher_engineer_can_build_like_cpp,
    wg_demolisher_engineer_team_like_cpp, wg_graveyard_control_team_like_cpp,
    wg_non_spell_script_kind_like_cpp, wg_rank_from_auras_like_cpp,
    wg_war_join_teleport_dest_like_cpp,
};
