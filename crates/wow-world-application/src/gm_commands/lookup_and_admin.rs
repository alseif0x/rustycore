// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! GM lookup, mail/message, guild admin, and instance management commands:
//! `.lookup {creature,item,object,quest,spell,tele}`, `.send {message,mail,money,items}`,
//! `.guild {create,delete,invite,uninvite,rank,rename}`, `.instance {listbinds,unbind,stats}`
//! (`cs_lookup.cpp`, `cs_send.cpp`, `cs_guild.cpp`, `cs_instance.cpp`, Wave P2.224 / `#48`).

use std::sync::atomic::{AtomicU64, Ordering};

use wow_constants::item::ItemContext;
use wow_constants::mail::{mail_check_mask, mail_message_type, mail_state, mail_stationery};
use wow_core::ObjectGuid;
use wow_data::GameTeleStoreLikeCpp;
use wow_entities::{Item, ItemCreateInfo, PlayerMailItemRecord, PlayerMailRecord};
use wow_packet::ServerPacket;
use wow_packet::packets::chat::PrintNotification;
use wow_persistence::{
    MailCreatedItemInstanceLikeCpp, MailInsertRowLikeCpp, MailPersistenceOutcomeLikeCpp,
    MailSendItemTransferLikeCpp, MailSendPersistenceRequestLikeCpp,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::{
    deliver_online_mail_from_core_like_cpp, online_mail_recipient_by_name_from_core_like_cpp,
    online_who_players_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};
use wow_world_lifecycle::PlayerSaveHostLikeCpp;
use wow_world_social::GuildMemberSeed;
use wow_world_social::command_parser::tokenize_gm_args_like_cpp;

use super::GmCommandCatalogsLikeCpp;

const LOOKUP_RESULT_LIMIT: usize = 25;
static NEXT_GM_MAIL_ID: AtomicU64 = AtomicU64::new(800_000_000);

fn format_lookup(kind: &str, query: &str, mut matches: Vec<(u32, String)>) -> String {
    if matches.is_empty() {
        return format!("No {kind} matching '{query}' found.");
    }
    matches.sort_by_key(|(id, _)| *id);
    let total = matches.len();
    let mut lines = vec![format!("Found {total} {kind}(s) matching '{query}':")];
    for (id, name) in matches.into_iter().take(LOOKUP_RESULT_LIMIT) {
        lines.push(format!("  {id} - {name}"));
    }
    lines.join("\n")
}

/// `.lookup creature <name>` (`444`).
pub(super) fn handle_lookup_creature(catalogs: GmCommandCatalogsLikeCpp<'_>, args: &str) -> String {
    let query = args.trim();
    if query.is_empty() {
        return "Syntax: .lookup creature <name>".to_string();
    }
    let needle = query.to_ascii_lowercase();
    let matches: Vec<(u32, String)> = catalogs
        .object_mgr
        .creature
        .iter_templates_like_cpp()
        .filter(|t| t.name.to_ascii_lowercase().contains(&needle))
        .map(|t| (t.entry, t.name.clone()))
        .collect();
    format_lookup("creature", query, matches)
}

/// `.lookup object <name>` (`449`).
pub(super) fn handle_lookup_object(catalogs: GmCommandCatalogsLikeCpp<'_>, args: &str) -> String {
    let query = args.trim();
    if query.is_empty() {
        return "Syntax: .lookup object <name>".to_string();
    }
    let needle = query.to_ascii_lowercase();
    let matches: Vec<(u32, String)> = catalogs
        .object_mgr
        .gameobject
        .iter_templates_like_cpp()
        .filter(|t| t.name.to_ascii_lowercase().contains(&needle))
        .map(|t| (t.entry, t.name.clone()))
        .collect();
    format_lookup("gameobject", query, matches)
}

/// `.lookup item <name>` (`447`).
pub(super) fn handle_lookup_item<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let query = args.trim();
    if query.is_empty() {
        return "Syntax: .lookup item <name>".to_string();
    }
    let needle = query.to_ascii_lowercase();
    let Some(store) = host.hub_ref().catalogs.items.search_name_store.as_ref() else {
        return "Item search catalog unavailable.".to_string();
    };
    let matches: Vec<(u32, String)> = store
        .values()
        .filter(|entry| entry.display.to_ascii_lowercase().contains(&needle))
        .map(|entry| (entry.id, entry.display.clone()))
        .collect();
    format_lookup("item", query, matches)
}

/// `.lookup quest <name>` (`450`).
pub(super) fn handle_lookup_quest<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let query = args.trim();
    if query.is_empty() {
        return "Syntax: .lookup quest <name>".to_string();
    }
    let needle = query.to_ascii_lowercase();
    let Some(store) = host.hub_ref().catalogs.quests.store.as_ref() else {
        return "Quest catalog unavailable.".to_string();
    };
    let matches: Vec<(u32, String)> = store
        .quests
        .values()
        .filter(|q| q.log_title.to_ascii_lowercase().contains(&needle))
        .map(|q| (q.id, q.log_title.clone()))
        .collect();
    format_lookup("quest", query, matches)
}

/// `.lookup spell <name>` (`456`).
pub(super) fn handle_lookup_spell<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let query = args.trim();
    if query.is_empty() {
        return "Syntax: .lookup spell <name>".to_string();
    }
    let needle = query.to_ascii_lowercase();
    let Some(store) = host.hub_ref().catalogs.spell_store() else {
        return "Spell catalog unavailable.".to_string();
    };
    let matches: Vec<(u32, String)> = store
        .spell_names_like_cpp()
        .iter()
        .filter(|(id, name)| {
            name.to_ascii_lowercase().contains(&needle) || id.to_string().contains(&needle)
        })
        .map(|(&id, name)| (id, name.clone()))
        .collect();
    format_lookup("spell", query, matches)
}

/// `.lookup tele <name>` (`459`).
pub(super) fn handle_lookup_tele(args: &str) -> String {
    let query = args.trim();
    if query.is_empty() {
        return "Syntax: .lookup tele <name>".to_string();
    }
    let needle = query.to_ascii_lowercase();
    let Some(store) = GameTeleStoreLikeCpp::global_live_store_like_cpp() else {
        return "Teleport catalog unavailable.".to_string();
    };
    let matches: Vec<(u32, String)> = store
        .entries_like_cpp()
        .values()
        .filter(|t| t.name.to_ascii_lowercase().contains(&needle))
        .map(|t| (t.id, t.name.clone()))
        .collect();
    format_lookup("teleport", query, matches)
}

/// `.send message <player> <text>` (`486`).
pub(super) fn handle_send_message<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    if tokens.len() < 2 {
        return "Syntax: .send message <player> <text>".to_string();
    }
    let target_name = &tokens[0];
    let text = tokens[1..].join(" ");
    let Some(target) = online_who_players_from_core_like_cpp(host.core())
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(target_name))
    else {
        return format!("Player '{target_name}' is not online.");
    };
    let pkt = PrintNotification {
        notify_text: text.clone(),
    };
    let _ = send_online_packet_from_core_like_cpp(host.core(), target.guid, pkt.to_bytes());
    format!("Message sent to {}: {text}", target.name)
}

/// `.send mail` (`485`), `.send money` (`487`), `.send items` (`484`).
pub(super) async fn handle_send_gm_mail<H: PlayerSaveHostLikeCpp + SessionHubHostLikeCpp + Send>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
    mode: &str,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let min_tokens = if mode == "mail" { 3 } else { 4 };
    if tokens.len() < min_tokens {
        return match mode {
            "money" => "Syntax: .send money <player> \"<subject>\" \"<text>\" <copper>".to_string(),
            "items" => "Syntax: .send items <player> \"<subject>\" \"<text>\" <itemId[:count]>..."
                .to_string(),
            _ => "Syntax: .send mail <player> \"<subject>\" \"<text>\"".to_string(),
        };
    }
    let receiver_name = &tokens[0];
    let subject = tokens[1].clone();
    let body = tokens[2].clone();

    let mut money: u64 = 0;
    let mut item_specs: Vec<(u32, u32)> = Vec::new();
    match mode {
        "money" => {
            let Ok(copper) = tokens[3].parse::<u64>() else {
                return "Invalid copper amount.".to_string();
            };
            money = copper;
        }
        "items" => {
            for spec in &tokens[3..] {
                let mut parts = spec.splitn(2, ':');
                let Some(id_str) = parts.next() else {
                    continue;
                };
                let Ok(item_id) = id_str.parse::<u32>() else {
                    return format!("Invalid item ID '{spec}'.");
                };
                let count = match parts.next() {
                    Some(c) => match c.parse::<u32>() {
                        Ok(n) if n > 0 => n,
                        _ => return format!("Invalid item count in '{spec}'."),
                    },
                    None => 1,
                };
                item_specs.push((item_id, count));
            }
            if item_specs.is_empty() || item_specs.len() > 12 {
                return "Specify between 1 and 12 items.".to_string();
            }
        }
        _ => {}
    }

    let mail_port = host
        .player_save_participants_like_cpp()
        .lifecycle
        .player_mail_persistence_port_like_cpp();

    let online_receiver =
        online_mail_recipient_by_name_from_core_like_cpp(host.core(), receiver_name);
    let receiver_guid = if let Some(ref online) = online_receiver {
        online.guid
    } else if let Some(ref port) = mail_port {
        match port
            .lookup_recipient_by_name_like_cpp(receiver_name.to_owned())
            .await
        {
            Ok(Some(rec)) => ObjectGuid::create_player(0, rec.guid_low as i64),
            _ => return format!("Player '{receiver_name}' not found."),
        }
    } else {
        return format!("Player '{receiver_name}' not found.");
    };

    let now = unix_now();
    let expire = now.saturating_add(30 * 86_400);
    let sender_low = host
        .core()
        .player_guid()
        .map_or(0, |g| g.counter().max(0) as u64);
    let receiver_low = receiver_guid.counter().max(0) as u64;
    let mail_id = if let Some(ref port) = mail_port {
        match port.next_mail_id_like_cpp().await {
            Ok(id) => id,
            Err(err) => return format!("Failed to allocate mail ID: {err}"),
        }
    } else {
        NEXT_GM_MAIL_ID.fetch_add(1, Ordering::Relaxed)
    };

    let mut persist_items = Vec::new();
    let mut live_items = Vec::new();
    let mut mail_item_records = Vec::new();
    let realm_id = host.core().realm_id();
    for (entry_id, count) in item_specs {
        let item_guid_low = catalogs.item_guid_generator.generate().max(0) as u64;
        let item_guid = ObjectGuid::create_item(realm_id, item_guid_low as i64);
        persist_items.push(MailSendItemTransferLikeCpp {
            item_guid: item_guid_low,
            from_owner_guid: sender_low,
            to_owner_guid: receiver_low,
            delete_from_sender_inventory: false,
            create_instance: Some(MailCreatedItemInstanceLikeCpp {
                item_guid: item_guid_low,
                item_entry: entry_id,
                owner_guid: receiver_low,
                count,
                durability: 0,
                flags: 0,
                random_properties_id: 0,
                random_properties_seed: 0,
                context: 0,
            }),
        });
        mail_item_records.push(PlayerMailItemRecord {
            item_guid: item_guid_low,
            item_entry: entry_id,
        });
        let mut item = Item::new(0);
        item.initialize_created_state(ItemCreateInfo {
            guid: item_guid,
            item_id: entry_id,
            context: ItemContext::None,
            owner: Some(receiver_guid),
            max_durability: 0,
            expiration: 0,
            spell_charges: [0; 5],
        });
        item.set_count(count);
        live_items.push(item);
    }

    if let Some(ref port) = mail_port {
        let req = MailSendPersistenceRequestLikeCpp {
            mail: MailInsertRowLikeCpp {
                mail_id,
                message_type: mail_message_type::MAIL_NORMAL,
                stationery: mail_stationery::MAIL_STATIONERY_GM as i8,
                mail_template_id: 0,
                sender: sender_low,
                receiver: receiver_low,
                subject: subject.clone(),
                body: body.clone(),
                has_items: !persist_items.is_empty(),
                expire_time: expire,
                deliver_time: now,
                money,
                cod: 0,
                checked: mail_check_mask::MAIL_CHECK_MASK_NONE as u8,
            },
            items: persist_items,
            sender_money_after: None,
        };
        match port.persist_send_mail_like_cpp(req).await {
            MailPersistenceOutcomeLikeCpp::Committed => {}
            MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
            | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                return format!("Mail persistence failed: {reason}");
            }
        }
    }

    let record = PlayerMailRecord {
        mail_id,
        message_type: mail_message_type::MAIL_NORMAL,
        sender: sender_low,
        receiver: receiver_low,
        template_id: None,
        deliver_time: now.max(0) as u64,
        expire_time: expire.max(0) as u64,
        checked_flags: mail_check_mask::MAIL_CHECK_MASK_NONE,
        stationery_id: mail_stationery::MAIL_STATIONERY_GM,
        subject: subject.clone(),
        body,
        money,
        cod: 0,
        items: mail_item_records,
        state: mail_state::MAIL_STATE_UNCHANGED,
    };
    let delivered_online =
        deliver_online_mail_from_core_like_cpp(host.core(), receiver_guid, record, live_items, 0.0);
    format!(
        "Mail #{mail_id} sent to '{receiver_name}' (subject='{subject}', copper={money}, online_delivered={delivered_online})."
    )
}

/// `.guild {create,delete,invite,uninvite,rank,rename}` (`402`–`407`).
pub(super) fn handle_guild_admin<H: SessionHubHostLikeCpp>(
    host: &H,
    subcmd: &str,
    args: &str,
) -> String {
    let Some(reg) = host.core().directory.guild_registry.as_ref() else {
        return "Guild registry unavailable.".to_string();
    };
    let tokens = tokenize_gm_args_like_cpp(args);
    let now = unix_now().max(0) as u64;
    let online = online_who_players_from_core_like_cpp(host.core());
    match subcmd {
        "create" => {
            if tokens.len() < 2 {
                return "Syntax: .guild create <leader> \"<name>\"".to_string();
            }
            let Some(leader) = online
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&tokens[0]))
            else {
                return format!("Leader '{}' not found online.", tokens[0]);
            };
            let seed = GuildMemberSeed {
                guid: leader.guid,
                account_id: leader.account_id,
                name: leader.name.clone(),
                level: leader.level,
                class_id: leader.class,
                race_id: leader.race,
                gender: leader.sex,
                area_id: leader.zone_id,
                online: true,
                now_unix: now,
            };
            match reg.create_guild(&tokens[1], seed, now) {
                Ok(guild) => format!(
                    "Guild '{}' (ID {}) created for {}.",
                    guild.name, guild.id, leader.name
                ),
                Err(err) => format!("Guild create failed: {:?}.", err.error),
            }
        }
        "delete" => {
            let Some(name) = tokens.first() else {
                return "Syntax: .guild delete \"<name>\"".to_string();
            };
            let Some(guild_id) = reg.guild_id_by_name_like_cpp(name) else {
                return format!("Guild '{name}' not found.");
            };
            let Some(leader_guid) = reg.get_by_id(guild_id).map(|g| g.leader_guid) else {
                return format!("Guild '{name}' not found.");
            };
            match reg.disband_guild(leader_guid) {
                Ok(_) => format!("Guild '{name}' (ID {guild_id}) disbanded."),
                Err(err) => format!("Guild delete failed: {:?}.", err.error),
            }
        }
        "invite" => {
            if tokens.len() < 2 {
                return "Syntax: .guild invite <player> \"<guild>\"".to_string();
            }
            let Some(target) = online
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&tokens[0]))
            else {
                return format!("Player '{}' not found online.", tokens[0]);
            };
            let Some(guild_id) = reg.guild_id_by_name_like_cpp(&tokens[1]) else {
                return format!("Guild '{}' not found.", tokens[1]);
            };
            let Some(leader_guid) = reg.get_by_id(guild_id).map(|g| g.leader_guid) else {
                return format!("Guild '{}' not found.", tokens[1]);
            };
            if let Err(err) = reg.invite_member(leader_guid, target.guid, &target.name, true, now) {
                return format!("Guild invite failed: {:?}.", err.error);
            }
            let seed = GuildMemberSeed {
                guid: target.guid,
                account_id: target.account_id,
                name: target.name.clone(),
                level: target.level,
                class_id: target.class,
                race_id: target.race,
                gender: target.sex,
                area_id: target.zone_id,
                online: true,
                now_unix: now,
            };
            match reg.accept_invite(seed) {
                Ok(_) => format!("Added {} to guild '{}'.", target.name, tokens[1]),
                Err(err) => format!("Guild join failed: {:?}.", err.error),
            }
        }
        "uninvite" => {
            let Some(target_name) = tokens.first() else {
                return "Syntax: .guild uninvite <player>".to_string();
            };
            let Some(target) = online
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(target_name))
            else {
                return format!("Player '{target_name}' not found online.");
            };
            let Some(guild_id) = reg.guild_id_for_player(&target.guid) else {
                return format!("Player '{}' is not in a guild.", target.name);
            };
            let Some(leader_guid) = reg.get_by_id(guild_id).map(|g| g.leader_guid) else {
                return "Guild unavailable.".to_string();
            };
            match reg.remove_member(leader_guid, target.guid, now) {
                Ok(_) => format!("Removed {} from guild {guild_id}.", target.name),
                Err(err) => format!("Guild uninvite failed: {:?}.", err.error),
            }
        }
        "rank" => {
            if tokens.len() < 2 {
                return "Syntax: .guild rank <player> <rank_order>".to_string();
            }
            let Ok(rank_order) = tokens[1].parse::<u8>() else {
                return "Invalid rank order.".to_string();
            };
            let Some(target) = online
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&tokens[0]))
            else {
                return format!("Player '{}' not found online.", tokens[0]);
            };
            let Some(guild_id) = reg.guild_id_for_player(&target.guid) else {
                return format!("Player '{}' is not in a guild.", target.name);
            };
            let Some(leader_guid) = reg.get_by_id(guild_id).map(|g| g.leader_guid) else {
                return "Guild unavailable.".to_string();
            };
            match reg.assign_member_rank(leader_guid, target.guid, rank_order, now) {
                Ok(_) => format!("Set {}'s guild rank order to {rank_order}.", target.name),
                Err(err) => format!("Guild rank change failed: {:?}.", err.error),
            }
        }
        "rename" => {
            if tokens.len() < 2 {
                return "Syntax: .guild rename \"<old_name>\" \"<new_name>\"".to_string();
            }
            match reg.rename_guild_by_name_like_cpp(&tokens[0], &tokens[1]) {
                Ok(id) => format!(
                    "Renamed guild #{id} from '{}' to '{}'.",
                    tokens[0], tokens[1]
                ),
                Err(err) => format!("Guild rename failed: {:?}.", err.error),
            }
        }
        _ => "Unknown guild subcommand.".to_string(),
    }
}

/// `.instance {listbinds,unbind,stats}` (`413`–`415`).
pub(super) fn handle_instance_admin<H: SessionHubHostLikeCpp>(
    host: &H,
    subcmd: &str,
    args: &str,
) -> String {
    let Some(player_guid) = host.core().player_guid() else {
        return "Player unavailable.".to_string();
    };
    let now = unix_now().max(0) as u64;
    match subcmd {
        "listbinds" => {
            let Some(lock_mgr) = host.core().instance_lock_mgr.as_ref() else {
                return "Instance lock manager unavailable.".to_string();
            };
            let Ok(guard) = lock_mgr.read() else {
                return "Instance lock manager busy.".to_string();
            };
            let locks = guard.get_instance_locks_for_player(player_guid);
            if locks.is_empty() {
                return "You have no active instance binds.".to_string();
            }
            let mut lines = vec![format!("Active instance binds ({}):", locks.len())];
            for lock in locks {
                let remaining = lock.expiry_time.saturating_sub(now);
                lines.push(format!(
                    "  Map={} Diff={} Instance={} Permanent={} Remaining={}s",
                    lock.map_id, lock.difficulty_id, lock.instance_id, lock.extended, remaining
                ));
            }
            lines.join("\n")
        }
        "unbind" => {
            let tokens = tokenize_gm_args_like_cpp(args);
            let Some(target) = tokens.first() else {
                return "Syntax: .instance unbind <all|map_id> [difficulty]".to_string();
            };
            let map_filter = if target.eq_ignore_ascii_case("all") {
                None
            } else {
                match target.parse::<u32>() {
                    Ok(id) => Some(id),
                    Err(_) => return "Invalid map ID or 'all'.".to_string(),
                }
            };
            let diff_filter = tokens.get(1).and_then(|s| s.parse::<u8>().ok());
            let Some(lock_mgr) = host.core().instance_lock_mgr.as_ref() else {
                return "Instance lock manager unavailable.".to_string();
            };
            let Ok(mut guard) = lock_mgr.write() else {
                return "Instance lock manager busy.".to_string();
            };
            let removed =
                guard.gm_unbind_player_locks_like_cpp(player_guid, map_filter, diff_filter);
            format!("Unbound {removed} instance lockout(s).")
        }
        "stats" => {
            let mut total_maps = 0usize;
            let mut instance_maps = 0usize;
            let mut players_in_instances = 0usize;
            if let Some(mgr) = host.core().canonical_map_manager.as_ref()
                && let Ok(guard) = mgr.lock()
            {
                guard.do_for_all_maps(|managed| {
                    total_maps += 1;
                    if managed.instance_id() != 0 {
                        instance_maps += 1;
                        players_in_instances +=
                            managed.map().typed_player_counts_like_cpp().0 as usize;
                    }
                });
            }
            format!(
                "Instances loaded: {instance_maps} (total active maps: {total_maps}), players in instances: {players_in_instances}."
            )
        }
        _ => "Unknown instance subcommand.".to_string(),
    }
}
