// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live RBAC-gated GM `.command` / `!command` framework
//! (`Chat.cpp:162-198`, `cs_*.cpp`, Waves P2.212 / P2.216 / P2.224 / P2.235).

mod list_reset_and_sight;
mod lookup_and_admin;
mod moderation;
mod player_and_combat;
mod registry;
mod server_and_announce;
mod tickets;
mod world_and_tele;
mod world_spawn;

use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR;
use wow_packet::packets::chat::{ChatMsg, ChatPkt};
use wow_world_core::session::ObjectMgrCatalogsLikeCpp;
use wow_world_entities::{
    CombatSessionHostLikeCpp, CorpseHostLikeCpp, CreatureSpawnCatalogsLikeCpp,
    PlayerTeleportHostLikeCpp, ResurrectionOperationCatalogs,
};
use wow_world_inventory::{ItemSessionHostLikeCpp, VendorSessionHostLikeCpp};
use wow_world_lifecycle::PlayerSaveHostLikeCpp;
use wow_world_quest::{QuestItemStorageHostLikeCpp, QuestSessionHostLikeCpp};
use wow_world_social::command_parser::{
    GmCommandResolutionLikeCpp, escape_sys_message_lines_like_cpp, resolve_gm_command_like_cpp,
    strip_gm_command_prefix_like_cpp,
};
use wow_world_spell::{
    AuraHostLikeCpp, PlayerCastHostLikeCpp, SpellStateHostLikeCpp, SpellbookHostLikeCpp,
    TalentHostLikeCpp,
};

use crate::{
    CreatureDamageHostLikeCpp, LoadedItemModsHostLikeCpp, SessionLifecycleHostLikeCpp,
    TrainerSessionHostLikeCpp,
};

use registry::{GM_COMMANDS_LIKE_CPP, GmCommandIdLikeCpp};

const LANG_UNIVERSAL_SYSTEM_LIKE_CPP: u32 = 0;

/// Borrowed process catalogs required by GM commands.
#[derive(Clone, Copy)]
pub struct GmCommandCatalogsLikeCpp<'a> {
    pub creature_spawns: &'a CreatureSpawnCatalogsLikeCpp,
    pub object_mgr: &'a ObjectMgrCatalogsLikeCpp,
    pub item_guid_generator: &'a ObjectGuidGenerator,
    pub resurrection: ResurrectionOperationCatalogs<'a>,
}

/// C++ `ChatHandler::ParseCommands` + `ChatHandler::_ParseCommands` (`Chat.cpp:162-198`).
pub async fn try_execute_gm_command_like_cpp<H>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    raw_chat_text: &str,
) -> bool
where
    H: PlayerTeleportHostLikeCpp
        + CombatSessionHostLikeCpp
        + CorpseHostLikeCpp
        + PlayerCastHostLikeCpp
        + SpellStateHostLikeCpp
        + SpellbookHostLikeCpp
        + AuraHostLikeCpp
        + TalentHostLikeCpp
        + QuestSessionHostLikeCpp
        + QuestItemStorageHostLikeCpp
        + ItemSessionHostLikeCpp
        + VendorSessionHostLikeCpp
        + PlayerSaveHostLikeCpp
        + SessionLifecycleHostLikeCpp
        + CreatureDamageHostLikeCpp
        + LoadedItemModsHostLikeCpp
        + TrainerSessionHostLikeCpp
        + Send,
{
    let Some(command_line) = strip_gm_command_prefix_like_cpp(raw_chat_text) else {
        return false;
    };

    let resolution = {
        let hub = host.hub_ref();
        resolve_gm_command_like_cpp(command_line, GM_COMMANDS_LIKE_CPP, |perm| {
            hub.has_rbac_permission_like_cpp(perm)
        })
    };

    match resolution {
        GmCommandResolutionLikeCpp::Matched { descriptor, args } => {
            let reply =
                execute_matched_gm_command_like_cpp(host, catalogs, descriptor.id, &args).await;
            if !reply.is_empty() {
                send_gm_sys_message_like_cpp(host, &reply);
            }
            true
        }
        GmCommandResolutionLikeCpp::Ambiguous { token, candidates } => {
            let msg = format!(
                "Ambiguous command '{token}'. Possible subcommands: {}",
                candidates.join(", ")
            );
            send_gm_sys_message_like_cpp(host, &msg);
            true
        }
        GmCommandResolutionLikeCpp::NotFound => {
            if !host
                .hub_ref()
                .has_rbac_permission_like_cpp(RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR)
            {
                return false;
            }
            send_gm_sys_message_like_cpp(host, "There is no such command.");
            true
        }
    }
}

async fn execute_matched_gm_command_like_cpp<H>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    cmd: GmCommandIdLikeCpp,
    args: &str,
) -> String
where
    H: PlayerTeleportHostLikeCpp
        + CombatSessionHostLikeCpp
        + CorpseHostLikeCpp
        + PlayerCastHostLikeCpp
        + SpellStateHostLikeCpp
        + SpellbookHostLikeCpp
        + AuraHostLikeCpp
        + TalentHostLikeCpp
        + QuestSessionHostLikeCpp
        + QuestItemStorageHostLikeCpp
        + ItemSessionHostLikeCpp
        + VendorSessionHostLikeCpp
        + PlayerSaveHostLikeCpp
        + SessionLifecycleHostLikeCpp
        + CreatureDamageHostLikeCpp
        + LoadedItemModsHostLikeCpp
        + TrainerSessionHostLikeCpp
        + Send,
{
    use GmCommandIdLikeCpp as Cmd;
    use wow_persistence::SupportTicketKindLikeCpp as TKind;
    match cmd {
        Cmd::Help => handle_help_command(host, args),
        Cmd::Commands => handle_commands_list(host),
        Cmd::Gm => world_and_tele::handle_gm_mode(host, args),
        Cmd::GmVisible => world_and_tele::handle_gm_visible(host, args),
        Cmd::GmFly => world_and_tele::handle_gm_fly(host, args),
        Cmd::ServerInfo => world_and_tele::handle_server_info(host),
        Cmd::Gps => world_and_tele::handle_gps(host),
        Cmd::Tele => world_and_tele::handle_tele(host, args).await,
        Cmd::GoXyz => world_and_tele::handle_go_xyz(host, args).await,
        Cmd::Appear => world_and_tele::handle_appear(host, args).await,
        Cmd::Summon => world_and_tele::handle_summon(host, args),
        Cmd::NpcInfo => world_and_tele::handle_npc_info(host),
        Cmd::NpcAdd => world_spawn::handle_npc_add(host, catalogs, false, args),
        Cmd::NpcAddTemp => world_spawn::handle_npc_add(host, catalogs, true, args),
        Cmd::NpcDelete => world_spawn::handle_npc_delete(host, args),
        Cmd::NpcNear => world_spawn::handle_npc_near(host, args),
        Cmd::GobjectAdd => world_spawn::handle_gobject_add(host, catalogs, false, args),
        Cmd::GobjectAddTemp => world_spawn::handle_gobject_add(host, catalogs, true, args),
        Cmd::GobjectDelete => world_spawn::handle_gobject_delete(host, args),
        Cmd::GobjectNear => world_spawn::handle_gobject_near(host, args),
        Cmd::GobjectTarget => world_spawn::handle_gobject_target(host, args),
        Cmd::GobjectActivate => world_spawn::handle_gobject_activate(host, args),
        Cmd::Wchange => wow_world_social::execute_gm_wchange_args_like_cpp(&host.hub_ref(), args),
        Cmd::Save => world_and_tele::handle_save(host, catalogs).await,
        Cmd::LevelUp => player_and_combat::handle_levelup(host, args),
        Cmd::ModifyMoney => player_and_combat::handle_modify_money(host, args),
        Cmd::ModifyHp => player_and_combat::handle_modify_hp(host, args),
        Cmd::ModifyMana => {
            player_and_combat::handle_modify_power(host, wow_constants::PowerType::Mana, 1, args)
        }
        Cmd::ModifyRage => {
            player_and_combat::handle_modify_power(host, wow_constants::PowerType::Rage, 10, args)
        }
        Cmd::ModifyEnergy => {
            player_and_combat::handle_modify_power(host, wow_constants::PowerType::Energy, 1, args)
        }
        Cmd::ModifyRunicPower => player_and_combat::handle_modify_power(
            host,
            wow_constants::PowerType::RunicPower,
            10,
            args,
        ),
        Cmd::ModifySpeed => player_and_combat::handle_modify_speed(host, args),
        Cmd::ModifyScale => player_and_combat::handle_modify_scale(host, args),
        Cmd::AddItem => player_and_combat::handle_additem(host, catalogs, args).await,
        Cmd::Learn => player_and_combat::handle_learn(host, args),
        Cmd::Unlearn => player_and_combat::handle_unlearn(host, args),
        Cmd::Aura => player_and_combat::handle_aura(host, args),
        Cmd::Unaura => player_and_combat::handle_unaura(host, args),
        Cmd::Cooldown => player_and_combat::handle_cooldown(host, args),
        Cmd::QuestAdd => player_and_combat::handle_quest_add(host, args),
        Cmd::QuestComplete => player_and_combat::handle_quest_complete(host, args),
        Cmd::QuestRemove => player_and_combat::handle_quest_remove(host, args),
        Cmd::Revive => player_and_combat::handle_revive(host, catalogs).await,
        Cmd::Die => player_and_combat::handle_die(host, catalogs).await,
        Cmd::Damage => player_and_combat::handle_damage(host, catalogs, args).await,
        Cmd::CheatGod => player_and_combat::handle_cheat_toggle(host, "god", args),
        Cmd::CheatCasttime => player_and_combat::handle_cheat_toggle(host, "casttime", args),
        Cmd::CheatCooldown => player_and_combat::handle_cheat_toggle(host, "cooldown", args),
        Cmd::CheatPower => player_and_combat::handle_cheat_toggle(host, "power", args),
        Cmd::CheatTaxi => player_and_combat::handle_cheat_toggle(host, "taxi", args),
        Cmd::CheatWaterwalk => player_and_combat::handle_cheat_toggle(host, "waterwalk", args),
        Cmd::CheatStatus => player_and_combat::handle_cheat_status(host),
        Cmd::Kick => moderation::handle_kick(host, args),
        Cmd::Mute => moderation::handle_mute(host, args).await,
        Cmd::Unmute => moderation::handle_unmute(host, args).await,
        Cmd::BanAccount => moderation::handle_ban(host, true, args).await,
        Cmd::BanCharacter | Cmd::BanPlayerAccount => {
            moderation::handle_ban(host, false, args).await
        }
        Cmd::UnbanAccount => moderation::handle_unban(host, true, args).await,
        Cmd::UnbanCharacter | Cmd::UnbanPlayerAccount => {
            moderation::handle_unban(host, false, args).await
        }
        Cmd::LookupCreature => lookup_and_admin::handle_lookup_creature(catalogs, args),
        Cmd::LookupItem => lookup_and_admin::handle_lookup_item(host, args),
        Cmd::LookupObject => lookup_and_admin::handle_lookup_object(catalogs, args),
        Cmd::LookupQuest => lookup_and_admin::handle_lookup_quest(host, args),
        Cmd::LookupSpell => lookup_and_admin::handle_lookup_spell(host, args),
        Cmd::LookupTele => lookup_and_admin::handle_lookup_tele(args),
        Cmd::SendMessage => lookup_and_admin::handle_send_message(host, args),
        Cmd::SendMail => lookup_and_admin::handle_send_gm_mail(host, catalogs, "mail", args).await,
        Cmd::SendMoney => {
            lookup_and_admin::handle_send_gm_mail(host, catalogs, "money", args).await
        }
        Cmd::SendItems => {
            lookup_and_admin::handle_send_gm_mail(host, catalogs, "items", args).await
        }
        Cmd::GuildCreate => lookup_and_admin::handle_guild_admin(host, "create", args),
        Cmd::GuildDelete => lookup_and_admin::handle_guild_admin(host, "delete", args),
        Cmd::GuildInvite => lookup_and_admin::handle_guild_admin(host, "invite", args),
        Cmd::GuildUninvite => lookup_and_admin::handle_guild_admin(host, "uninvite", args),
        Cmd::GuildRank => lookup_and_admin::handle_guild_admin(host, "rank", args),
        Cmd::GuildRename => lookup_and_admin::handle_guild_admin(host, "rename", args),
        Cmd::InstanceListBinds => lookup_and_admin::handle_instance_admin(host, "listbinds", args),
        Cmd::InstanceUnbind => lookup_and_admin::handle_instance_admin(host, "unbind", args),
        Cmd::InstanceStats => lookup_and_admin::handle_instance_admin(host, "stats", args),
        Cmd::EventActiveList => world_and_tele::handle_event_admin("activelist", args),
        Cmd::EventInfo => world_and_tele::handle_event_admin("info", args),
        Cmd::EventStart => world_and_tele::handle_event_admin("start", args),
        Cmd::EventStop => world_and_tele::handle_event_admin("stop", args),
        Cmd::ChannelSetOwnership => moderation::handle_channel_set_ownership(host, args).await,
        Cmd::TicketBugList => tickets::handle_ticket_list(TKind::Bug, false),
        Cmd::TicketBugClosedList => tickets::handle_ticket_list(TKind::Bug, true),
        Cmd::TicketBugView => tickets::handle_ticket_view(TKind::Bug, args),
        Cmd::TicketBugAssign => tickets::handle_ticket_assign(host, TKind::Bug, args).await,
        Cmd::TicketBugUnassign => tickets::handle_ticket_unassign(host, TKind::Bug, args).await,
        Cmd::TicketBugComment => tickets::handle_ticket_comment(host, TKind::Bug, args).await,
        Cmd::TicketBugClose => tickets::handle_ticket_close(host, TKind::Bug, args).await,
        Cmd::TicketBugDelete => tickets::handle_ticket_delete(host, TKind::Bug, args).await,
        Cmd::TicketComplaintList => tickets::handle_ticket_list(TKind::Complaint, false),
        Cmd::TicketComplaintClosedList => tickets::handle_ticket_list(TKind::Complaint, true),
        Cmd::TicketComplaintView => tickets::handle_ticket_view(TKind::Complaint, args),
        Cmd::TicketComplaintAssign => {
            tickets::handle_ticket_assign(host, TKind::Complaint, args).await
        }
        Cmd::TicketComplaintUnassign => {
            tickets::handle_ticket_unassign(host, TKind::Complaint, args).await
        }
        Cmd::TicketComplaintComment => {
            tickets::handle_ticket_comment(host, TKind::Complaint, args).await
        }
        Cmd::TicketComplaintClose => {
            tickets::handle_ticket_close(host, TKind::Complaint, args).await
        }
        Cmd::TicketComplaintDelete => {
            tickets::handle_ticket_delete(host, TKind::Complaint, args).await
        }
        Cmd::TicketSuggestionList => tickets::handle_ticket_list(TKind::Suggestion, false),
        Cmd::TicketSuggestionClosedList => tickets::handle_ticket_list(TKind::Suggestion, true),
        Cmd::TicketSuggestionView => tickets::handle_ticket_view(TKind::Suggestion, args),
        Cmd::TicketSuggestionAssign => {
            tickets::handle_ticket_assign(host, TKind::Suggestion, args).await
        }
        Cmd::TicketSuggestionUnassign => {
            tickets::handle_ticket_unassign(host, TKind::Suggestion, args).await
        }
        Cmd::TicketSuggestionComment => {
            tickets::handle_ticket_comment(host, TKind::Suggestion, args).await
        }
        Cmd::TicketSuggestionClose => {
            tickets::handle_ticket_close(host, TKind::Suggestion, args).await
        }
        Cmd::TicketSuggestionDelete => {
            tickets::handle_ticket_delete(host, TKind::Suggestion, args).await
        }
        Cmd::TicketResetAll => tickets::handle_ticket_reset(host, None).await,
        Cmd::TicketResetBug => tickets::handle_ticket_reset(host, Some(TKind::Bug)).await,
        Cmd::TicketResetComplaint => {
            tickets::handle_ticket_reset(host, Some(TKind::Complaint)).await
        }
        Cmd::TicketResetSuggestion => {
            tickets::handle_ticket_reset(host, Some(TKind::Suggestion)).await
        }
        Cmd::TicketToggleSystem => tickets::handle_ticket_togglesystem(),
        Cmd::ServerShutdown => server_and_announce::handle_server_shutdown(host, args),
        Cmd::ServerShutdownCancel
        | Cmd::ServerRestartCancel
        | Cmd::ServerIdleShutdownCancel
        | Cmd::ServerIdleRestartCancel => server_and_announce::handle_server_shutdown_cancel(host),
        Cmd::ServerShutdownForce => server_and_announce::handle_server_shutdown_force(host, args),
        Cmd::ServerRestart => server_and_announce::handle_server_restart(host, args),
        Cmd::ServerRestartForce => server_and_announce::handle_server_restart_force(host, args),
        Cmd::ServerIdleShutdown => server_and_announce::handle_server_idleshutdown(host, args),
        Cmd::ServerIdleRestart => server_and_announce::handle_server_idlerestart(host, args),
        Cmd::ServerMotd => server_and_announce::handle_server_motd(),
        Cmd::ServerSetMotd => server_and_announce::handle_server_set_motd(host, args),
        Cmd::Announce => server_and_announce::handle_announce(host, args),
        Cmd::GmAnnounce => server_and_announce::handle_gmannounce(host, args),
        Cmd::Notify => server_and_announce::handle_notify(host, args),
        Cmd::GmNotify => server_and_announce::handle_gmnotify(host, args),
        Cmd::ListCreature => list_reset_and_sight::handle_list_world_spawns(host, true, args),
        Cmd::ListItem => list_reset_and_sight::handle_list_item(host, args),
        Cmd::ListObject => list_reset_and_sight::handle_list_world_spawns(host, false, args),
        Cmd::ListAuras => list_reset_and_sight::handle_list_auras(host, args),
        Cmd::ResetLevel => list_reset_and_sight::handle_reset_level(host, args),
        Cmd::ResetSpells => list_reset_and_sight::handle_reset_spells(host, args),
        Cmd::ResetStats => list_reset_and_sight::handle_reset_stats(host, args),
        Cmd::ResetTalents => list_reset_and_sight::handle_reset_talents(host, args),
        Cmd::ResetAll => list_reset_and_sight::handle_reset_all(host, args),
        Cmd::Pinfo => list_reset_and_sight::handle_pinfo(host, args).await,
        Cmd::MuteHistory => list_reset_and_sight::handle_mutehistory(host, args).await,
        Cmd::Possess => list_reset_and_sight::handle_possess(host, true),
        Cmd::Unpossess => list_reset_and_sight::handle_possess(host, false),
        Cmd::BindSight => list_reset_and_sight::handle_sight(host, true),
        Cmd::UnbindSight => list_reset_and_sight::handle_sight(host, false),
    }
}

fn handle_help_command<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
) -> String {
    let hub = host.hub_ref();
    let query = args.trim().to_ascii_lowercase();
    if query.is_empty() {
        return "Use '.commands' to list available commands or '.help <command>' for syntax."
            .to_string();
    }
    let matches: Vec<&str> = GM_COMMANDS_LIKE_CPP
        .iter()
        .filter(|cmd| hub.has_rbac_permission_like_cpp(cmd.permission))
        .filter(|cmd| cmd.path.starts_with(&query))
        .map(|cmd| cmd.help)
        .collect();
    if matches.is_empty() {
        format!("No help available for '{query}'.")
    } else {
        matches.join("\n")
    }
}

fn handle_commands_list<H: wow_world_core::session::SessionHubHostLikeCpp>(host: &H) -> String {
    let hub = host.hub_ref();
    let names: Vec<&str> = GM_COMMANDS_LIKE_CPP
        .iter()
        .filter(|cmd| hub.has_rbac_permission_like_cpp(cmd.permission))
        .map(|cmd| cmd.path)
        .collect();
    if names.is_empty() {
        "No commands available.".to_string()
    } else {
        format!("Commands available to you:\n{}", names.join(", "))
    }
}

/// C++ `ChatHandler::SendSysMessage` (`Chat.cpp:115-135`): escapes `|` to `||`
/// and sends one `SMSG_CHAT(ChatMsg::System)` per newline-delimited line.
pub(crate) fn send_gm_sys_message_like_cpp<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
    message: &str,
) {
    let virtual_realm = host.core().virtual_realm_address();
    let publication = host.core().packet_publication_access_like_cpp();
    for line in escape_sys_message_lines_like_cpp(message) {
        let pkt = ChatPkt {
            msg_type: ChatMsg::System,
            language: LANG_UNIVERSAL_SYSTEM_LIKE_CPP,
            sender_guid: ObjectGuid::EMPTY,
            sender_name: String::new(),
            target_guid: ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: String::new(),
            channel: String::new(),
            text: line,
            virtual_realm,
        };
        publication.send_packet(&pkt);
    }
}

pub(crate) fn parse_optional_bool_toggle(args: &str) -> Result<Option<bool>, &'static str> {
    let token = args.trim();
    if token.is_empty() {
        return Ok(None);
    }
    match token.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => Ok(Some(true)),
        "off" | "0" | "false" => Ok(Some(false)),
        _ => Err("Invalid argument; expected 'on' or 'off'."),
    }
}
