// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Social ownership for the world-session application boundary.

mod arena_team_handlers;
mod arena_team_types;
mod battlemaster_skirmish;
mod calendar_handlers;
mod calendar_ops;
mod calendar_persistence;
mod catalogs;
mod chat;
mod chat_handlers;
mod contracts;
mod duel;
mod duel_publication;
pub mod friend_broadcast;
mod gm_weather_command;
mod group;
pub mod group_fanout;
mod group_handlers;
pub mod group_offline_leader_tick;
pub mod group_out_of_range;
mod group_owner;
mod guild;
mod guild_bank_handlers;
mod guild_bank_live;
mod guild_bank_live_transfers;
mod guild_bank_ops;
mod guild_handlers;
mod guild_meta_ops;
mod guild_ops;
mod guild_persistence;
mod petition_ops;
mod handlers;
mod lfg_lock_info;
mod module_hooks;
mod reputation;
mod reputation_gain;
mod requests;
mod social_contacts_handlers;
mod social_host;
pub mod social_ignore;
mod spell_effects;
mod state;
mod who_handlers;
mod zone_channels;
#[cfg(any(test, feature = "test-fixtures"))]
mod test_support;
#[cfg(test)]
#[path = "../unit_tests/support.rs"]
mod test_host_support;
#[cfg(test)]
#[path = "../unit_tests/arena_team_tests.rs"]
mod arena_team_tests;
#[cfg(test)]
#[path = "../unit_tests/calendar_tests.rs"]
mod calendar_tests;
#[cfg(test)]
#[path = "../unit_tests/chat_tests.rs"]
mod chat_tests;
#[cfg(test)]
#[path = "../unit_tests/guild_tests.rs"]
mod guild_tests;
#[cfg(test)]
#[path = "../unit_tests/guild_ops_tests.rs"]
mod guild_ops_tests;
#[cfg(test)]
#[path = "../unit_tests/petition_tests.rs"]
mod petition_tests;
#[cfg(test)]
#[path = "../unit_tests/reputation_tests.rs"]
mod reputation_tests;
#[cfg(test)]
#[path = "../unit_tests/social_and_group_rules_tests.rs"]
mod social_and_group_rules_tests;
#[cfg(test)]
#[path = "../unit_tests/social_contacts_tests.rs"]
mod social_contacts_tests;
#[cfg(test)]
#[path = "../unit_tests/trade_session_tests.rs"]
mod trade_session_tests;
mod text_emote;
mod track_a_handlers;
mod trade;
mod trade_commit;
mod trade_content_handlers;
pub mod trade_contents;
mod trade_handlers;
mod trade_initiate;
mod trade_spells;

pub use arena_team_handlers::{
    ArenaTeamHandlerCxLikeCpp, ArenaTeamHandlerHostLikeCpp, register_arena_team_handlers_like_cpp,
};
pub use arena_team_handlers::{
    ArenaTeamBackendLikeCpp, ArenaTeamMemberSnapshotLikeCpp, ArenaTeamSnapshotLikeCpp,
    ERR_ARENA_TEAM_DECLINED_INVITE_LIKE_CPP, ERR_ARENA_TEAM_LEADER_LEAVE_S_LIKE_CPP,
    install_arena_team_backend_like_cpp, send_arena_team_invite_like_cpp,
};
pub use track_a_handlers::{
    SPELL_ESCAPE_ARTIST_LIKE_CPP, SPELL_EVERY_MAN_FOR_HIMSELF_LIKE_CPP, SPELL_PVP_TRINKET_LIKE_CPP,
    SPELL_WILL_OF_THE_FORSAKEN_LIKE_CPP, resolve_crowd_control_spell_for_player_like_cpp,
};
pub use battlemaster_skirmish::{
    handle_accept_wargame_invite, handle_battlemaster_join_skirmish_with_catalog_like_cpp,
};
pub use calendar_handlers::{
    CalendarHandlerCxLikeCpp, CalendarHandlerHostLikeCpp, register_calendar_handlers_like_cpp,
};
pub use calendar_persistence::hydrate_calendar_registry_from_snapshot_like_cpp;
pub use friend_broadcast::{
    DEFAULT_GM_LEVEL_IN_WHO_LIST_LIKE_CPP, FRIEND_STATUS_AFK_LIKE_CPP, FRIEND_STATUS_DND_LIKE_CPP,
    FRIEND_STATUS_OFFLINE_LIKE_CPP, FRIEND_STATUS_ONLINE_LIKE_CPP, FRIEND_STATUS_RAF_LIKE_CPP,
    FriendBroadcastSubjectLikeCpp, broadcast_friend_status_like_cpp,
    compute_friend_online_status_like_cpp, is_visible_globally_for_like_cpp,
    wow_account_guid_like_cpp,
};
pub use social_ignore::{
    SOCIAL_FLAG_IGNORED_LIKE_CPP, canonical_player_has_ignore_like_cpp,
    hydrate_player_social_ignores_on_login_like_cpp, sync_player_add_ignore_like_cpp,
    sync_player_remove_ignore_like_cpp, sync_player_social_ignores_from_contact_rows_like_cpp,
};
pub use gm_weather_command::execute_gm_wchange_args_like_cpp;
pub use wow_chat::command_parser;
pub use wow_social::guild::GuildMemberSeed;
pub use chat_handlers::{
    ChatHandlerCxLikeCpp, ChatHandlerHostLikeCpp, register_chat_handlers_like_cpp,
};
pub use chat_handlers::GmCommandDispatchCatalogLikeCpp;
pub use chat_handlers::{
    GM_SILENCE_AURA_LIKE_CPP, LANG_ADDON_LIKE_CPP, LANG_ADDON_LOGGED_LIKE_CPP,
    LANG_UNIVERSAL_LIKE_CPP, secs_to_full_time_string_like_cpp,
};
pub use chat_handlers::{
    JoinChannelPrecheckLikeCpp, chat_msg_from_i32_like_cpp, is_known_language_like_cpp,
    join_channel_custom_precheck_like_cpp,
};
pub use chat_handlers::{
    player_name_and_guid_like_cpp, send_wait_before_speaking_notification_if_muted_like_cpp,
};
pub use contracts::{
    ChatFloodThrottleIndexLikeCpp, PlayerAwayModeLikeCpp, RepresentedCalendarAddEventLikeCpp,
    RepresentedCalendarCommunityInviteLikeCpp, RepresentedCalendarRemoveEventLikeCpp,
    RepresentedDeclinePetitionLikeCpp, RepresentedQueryPetitionLikeCpp,
    RepresentedSignPetitionLikeCpp,
};
pub use group_fanout::party_member_full_state_from_player_like_cpp;
pub use group_handlers::{
    SocialGroupHandlerCxLikeCpp, SocialGroupHandlerHostLikeCpp,
    register_social_group_handlers_like_cpp,
};
pub use group_offline_leader_tick::{
    OfflineLeaderMemberSnapshotLikeCpp, build_offline_leader_handover_realm_packets_like_cpp,
    encode_ready_check_event_bytes_like_cpp,
};
pub use group_out_of_range::{
    DEFAULT_GROUP_OUT_OF_RANGE_SIGHT_DISTANCE_LIKE_CPP, GROUP_UPDATE_FLAG_AURAS_LIKE_CPP,
    GROUP_UPDATE_FLAG_CUR_HP_LIKE_CPP, GROUP_UPDATE_FLAG_CUR_POWER_LIKE_CPP,
    GROUP_UPDATE_FLAG_FULL_LIKE_CPP, GROUP_UPDATE_FLAG_LEVEL_LIKE_CPP,
    GROUP_UPDATE_FLAG_MAX_HP_LIKE_CPP, GROUP_UPDATE_FLAG_MAX_POWER_LIKE_CPP,
    GROUP_UPDATE_FLAG_NONE_LIKE_CPP, GROUP_UPDATE_FLAG_POSITION_LIKE_CPP,
    GROUP_UPDATE_FLAG_POWER_TYPE_LIKE_CPP, GROUP_UPDATE_FLAG_STATUS_LIKE_CPP,
    GROUP_UPDATE_FLAG_ZONE_LIKE_CPP, GROUP_UPDATE_INTERVAL_MS_LIKE_CPP,
    is_group_member_out_of_range_like_cpp,
    tick_out_of_range_group_member_updates_from_core_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use guild::mutate_player_guild_state_for_test_like_cpp;
pub use guild::{
    player_guild_state_snapshot_like_cpp, resolved_represented_guild_id_like_cpp,
    set_represented_guild_id_like_cpp,
};
pub use guild_bank_handlers::{
    GuildBankHandlerCxLikeCpp, GuildBankHandlerHostLikeCpp, register_guild_bank_handlers_like_cpp,
};
pub use guild_bank_ops::{
    PreparedGuildVaultTabUnlockLikeCpp, apply_and_broadcast_unlocked_guild_vault_tab_like_cpp,
    commit_unlock_guild_vault_tab_like_cpp, prepare_unlock_guild_vault_tab_like_cpp,
};
pub use guild_handlers::{
    GuildHandlerCxLikeCpp, GuildHandlerHostLikeCpp, register_guild_handlers_like_cpp,
};
pub use who_handlers::filter_who_players_like_cpp;
pub use zone_channels::sync_session_zone_channels_like_cpp;
pub use guild_persistence::{
    guild_create_persist_request_like_cpp, guild_rank_persist_row_like_cpp,
    hydrate_guild_registry_from_snapshot_like_cpp,
};
pub use guild_persistence::hydrate_guild_petitions_from_snapshot_like_cpp;
pub use handlers::{
    InspectHandlerCxLikeCpp, SocialInspectHandlerHostLikeCpp,
    register_social_inspect_handlers_like_cpp,
};
pub use lfg_lock_info::{
    LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP, LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP,
    LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP, can_reward_lfg_quest_like_cpp,
    handle_df_get_system_info_with_catalog_like_cpp, lfg_is_disabled_map_type_for_player_like_cpp,
    lfg_lock_status_like_cpp, lfg_player_lock_info_like_cpp,
    populate_lfg_player_dungeon_reward_like_cpp,
};
pub use module_hooks::{
    ChatHookVerdictLikeCpp, ChatMessageHookEventLikeCpp, ChatModuleHookPortLikeCpp,
};
pub use reputation::{
    ReputationHandlerCxLikeCpp, ReputationHandlerHostLikeCpp, register_reputation_handlers_like_cpp,
};
pub use reputation_gain::{
    apply_recruit_a_friend_reputation_bonus_like_cpp, calculate_kill_reputation_gain_like_cpp,
    calculate_reputation_gain_like_cpp, reputation_gain_percent_before_reward_rate_like_cpp,
};
pub use social_contacts_handlers::normalize_player_name_like_cpp;
pub use social_contacts_handlers::{
    SocialContactsHandlerCxLikeCpp, SocialContactsHandlerHostLikeCpp,
    register_social_contacts_handlers_like_cpp,
};
pub use social_host::SocialSessionHostLikeCpp;
pub use spell_effects::{
    apply_duel_effect_like_cpp, apply_force_deselect_effect_like_cpp,
    apply_reputation_effect_like_cpp,
};
pub use state::SessionSocialLimits;
pub use text_emote::{
    ANIM_MOUNT_SPECIAL_LIKE_CPP, EMOTE_STATE_DANCE_LIKE_CPP, EMOTE_STATE_SIT_LIKE_CPP,
    handle_text_emote_with_catalogs_like_cpp,
};
pub use trade_commit::{
    PendingTradeCommitLikeCpp, TradeCommitHostLikeCpp, TradeFenceLikeCpp, TradeHostFutureLikeCpp,
    accept_trade_like_cpp, continue_pending_trade_commit_like_cpp, park_for_trade_commit_like_cpp,
    trade_commit_pending_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use trade_commit::{
    drop_pending_trade_commit_for_test_like_cpp, expire_pending_trade_commit_for_test_like_cpp,
};
pub use trade_handlers::{
    TradeHandlerCxLikeCpp, TradeHandlerHostLikeCpp, register_trade_handlers_like_cpp,
};
pub use trade_handlers::{
    player_trade_state_snapshot_like_cpp, resolved_represented_active_trade_partner_like_cpp,
    resolved_represented_duel_arbiter_guid_like_cpp, set_represented_duel_arbiter_guid_like_cpp,
    set_represented_duel_state_like_cpp,
};
pub use trade_initiate::{
    InitiateTradeContextLikeCpp, InitiateTradeOutcomeLikeCpp, LANG_TRADE_OTHER_REQ_LIKE_CPP,
    LANG_TRADE_REQ_LIKE_CPP, PLAYER_FLAGS_EX_MERCENARY_MODE_LIKE_CPP, TradePolicyLikeCpp,
    initiate_trade_pair_like_cpp, partner_is_same_bnet_account_like_cpp,
    send_trade_status_to_partner_like_cpp, trade_level_notification_like_cpp,
};

pub const GROUP_XP_DISTANCE_LIKE_CPP: f32 = 74.0;
pub const PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP: u32 = 0x0800_0000;
pub const SPELL_DUEL_LIKE_CPP: u32 = 7266;

/// C++ `DUEL_COUNTDOWN` before `SMSG_DUEL_COUNTDOWN`.
pub use duel::{DUEL_COUNTDOWN_MS_LIKE_CPP, award_duel_won_criteria_like_cpp};
pub const SPELL_MOUNTED_DUEL_LIKE_CPP: u32 = 62875;
#[cfg(any(test, feature = "test-fixtures"))]
pub const SPELL_DUEL_BEG_LIKE_CPP: u32 = 7267;
#[cfg(any(test, feature = "test-fixtures"))]
pub use contracts::{
    RepresentedCanDuelSpellCastLikeCpp, RepresentedDuelAcceptedLikeCpp,
    RepresentedDuelCancelOutcomeLikeCpp, RepresentedDuelCancelledLikeCpp,
    RepresentedDuelRequestedLikeCpp, RepresentedForceDeselectLikeCpp,
    RepresentedSilencePartyTalkerLikeCpp,
};
