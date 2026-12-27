// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Achievement and timed-criteria delivery helpers, split from
//! `boss_encounter_dispatch/deliveries.rs` (`L15` / `L18` / `#48`).

use std::collections::{HashMap, HashSet};

use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::{
    BroadcastTextLocaleStoreLikeCpp, BroadcastTextStore, resolve_broadcast_text_value_like_cpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg as WireChatMsg, ChatPkt};
use wow_packet::packets::misc::{
    AccountCriteriaUpdate, AchievementEarned, AchievementProgress, BroadcastAchievement,
    CriteriaDeleted, CriteriaUpdate, EarnedAchievement, GuildAchievementEarned,
    GuildCriteriaProgress, GuildCriteriaUpdate,
};
use wow_social::guild::GuildRegistry;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP, ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP,
    ACHIEVEMENT_FLAG_REALM_FIRST_REACH_LIKE_CPP, ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP,
    CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP, CRITERIA_FLAG_CU_PLAYER_LIKE_CPP,
    CriteriaProgressModeLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTypeLikeCpp,
    GuildAchievementRegistryLikeCpp, SharedCanonicalMapManager, evaluate_event_on_guild_like_cpp,
};
use wow_world_creature::CreatureTextDeliveryLikeCpp;

/// C++ `BROADCAST_TEXT_ACHIEVEMENT_EARNED = 29245` (`Language.h:23`).
const BROADCAST_TEXT_ACHIEVEMENT_EARNED_LIKE_CPP: u32 = 29_245;

/// C++ `PlayerAchievementMgr::SendAchievementEarned` (`AchievementMgr.cpp:608-664`):
/// 1. `SMSG_CRITERIA_UPDATE` (earner-only, instance).
/// 2. Skip `ACHIEVEMENT_FLAG_HIDDEN`.
/// 3. If not `ACHIEVEMENT_FLAG_TRACKING_FLAG`:
///    - Guild chat (`CHAT_MSG_GUILD_ACHIEVEMENT` `0x2F`, `realm: true`, excludes earner).
///    - If `REALM_FIRST_KILL | REALM_FIRST_REACH`: global `SMSG_BROADCAST_ACHIEVEMENT` (`0x2BBC`,
///      `realm: true`, includes earner); else nearby same-phase `CHAT_MSG_ACHIEVEMENT` (`0x2E`,
///      `realm: true`, includes earner) within 3D `IsWithinDist` (`listen_range_say` + both
///      `combat_reach` radii, `AchievementMgr.cpp:639`, `Object.cpp:1062-1082`).
/// 4. `SMSG_ACHIEVEMENT_EARNED` (`0x2643`, instance): earner-only for `TRACKING_FLAG`, else
///    nearby same-phase within 2D `listen_range_say` (`MessageDistDeliverer`, `req3dDist = false`,
///    `AchievementMgr.cpp:659`, `GridNotifiersImpl.h:46`), with per-receiver `timezone_offset_minutes`.
///
/// Recorded boundaries: skips mid-transfer sessions with `!is_in_world`, and delivers
/// `SMSG_ACHIEVEMENT_EARNED` to the earner as well as nearby witnesses.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_encounter_achievement_deliveries_like_cpp(
    manager: &SharedCanonicalMapManager,
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
    broadcast_texts: Option<&BroadcastTextStore>,
    broadcast_text_locales: Option<&BroadcastTextLocaleStoreLikeCpp>,
    guild_registry: Option<&GuildRegistry>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    awarded: &[(
        ObjectGuid,
        wow_world_core::session::AchievementCriteriaUpdateOutcomeLikeCpp,
    )],
    virtual_realm: u32,
    listen_range_say: f32,
    now_secs: u64,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let max_dist_sq = listen_range_say.max(0.0) * listen_range_say.max(0.0);
    let needs_map_snapshot = awarded.iter().any(|(_, outcome)| {
        outcome.achievements_earned.iter().any(|&id| {
            let flags = catalog.map_or(0, |c| c.achievement_flags_like_cpp(id));
            flags & (ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP | ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP)
                == 0
        })
    });
    let mut phase_shifts: HashMap<ObjectGuid, wow_entities::PhaseShift> = HashMap::new();
    let mut native_sexes: HashMap<ObjectGuid, u8> = HashMap::new();
    let mut combat_reaches: HashMap<ObjectGuid, f32> = HashMap::new();
    if needs_map_snapshot {
        let map_keys: HashSet<(u16, u32)> = awarded
            .iter()
            .filter_map(|(pg, _)| {
                recipients
                    .iter()
                    .find(|r| r.guid == *pg && r.is_in_world)
                    .map(|r| (r.map_id, r.instance_id))
            })
            .collect();
        if let Ok(map_guard) = manager.lock() {
            for (map_id, instance_id) in map_keys {
                let Some(entry) = map_guard.find_map(u32::from(map_id), instance_id) else {
                    continue;
                };
                for r in recipients {
                    if r.is_in_world
                        && r.map_id == map_id
                        && r.instance_id == instance_id
                        && let Some(player) = entry.map().get_typed_player(r.guid)
                    {
                        phase_shifts.insert(r.guid, player.unit().world().phase_shift().clone());
                        native_sexes.insert(r.guid, player.data().native_sex);
                        combat_reaches.insert(r.guid, player.unit().data().combat_reach);
                    }
                }
            }
        }
    }

    let bct_entry = broadcast_texts.and_then(|s| s.get(BROADCAST_TEXT_ACHIEVEMENT_EARNED_LIKE_CPP));
    let bct_language = bct_entry.map_or(0, |e| e.language_id.max(0) as u32);
    // C++ `DB2Manager::GetBroadcastTextValue` (`DB2Stores.cpp:1812-1826`) per recipient locale.
    let bct_text_for = |gender: u8, locale: &str| -> String {
        resolve_broadcast_text_value_like_cpp(
            BROADCAST_TEXT_ACHIEVEMENT_EARNED_LIKE_CPP,
            locale,
            gender,
            broadcast_texts,
            broadcast_text_locales,
        )
    };

    for (player_guid, outcome) in awarded {
        let Some(earner) = recipients
            .iter()
            .find(|r| r.guid == *player_guid && r.is_in_world)
        else {
            continue;
        };
        let earner_packed_date =
            wow_core::time::pack_session_wow_time(now_secs as i64, earner.timezone_offset_minutes);
        let sender_account_guid = if earner.account_id != 0 {
            ObjectGuid::create_global(HighGuid::WowAccount, 0, i64::from(earner.account_id))
        } else {
            ObjectGuid::EMPTY
        };
        let earner_bnet_guid = if earner.battlenet_account_id != 0 {
            ObjectGuid::create_global(
                HighGuid::BNetAccount,
                0,
                i64::from(earner.battlenet_account_id),
            )
        } else {
            ObjectGuid::EMPTY
        };
        for &(criteria_id, quantity) in &outcome.criteria_updated {
            let flags_cu = catalog.map_or(CRITERIA_FLAG_CU_PLAYER_LIKE_CPP, |c| {
                c.criteria_flags_cu_like_cpp(criteria_id)
            });
            // C++ `PlayerAchievementMgr::SendCriteriaUpdate` (`AchievementMgr.cpp:561-599`).
            if flags_cu & CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP != 0 {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: *player_guid,
                    registration: earner.registration,
                    packet_bytes: AccountCriteriaUpdate(AchievementProgress {
                        id: criteria_id,
                        quantity,
                        player: earner_bnet_guid,
                        packed_date: earner_packed_date,
                    })
                    .to_bytes(),
                    realm: false,
                });
            }
            if flags_cu & CRITERIA_FLAG_CU_PLAYER_LIKE_CPP != 0 {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: *player_guid,
                    registration: earner.registration,
                    packet_bytes: CriteriaUpdate(AchievementProgress {
                        id: criteria_id,
                        quantity,
                        player: *player_guid,
                        packed_date: earner_packed_date,
                    })
                    .to_bytes(),
                    realm: false,
                });
            }
        }
        let earner_phase = phase_shifts.get(player_guid);
        let earner_sex = native_sexes.get(player_guid).copied().unwrap_or(0);
        let has_public_achievement = outcome.achievements_earned.iter().any(|&id| {
            let flags = catalog.map_or(0, |c| c.achievement_flags_like_cpp(id));
            flags & (ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP | ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP)
                == 0
        });
        // Read `GuildRegistry` strictly outside `MapManager` lock.
        let guild_info: Option<(ObjectGuid, HashSet<ObjectGuid>)> = if has_public_achievement {
            guild_registry
                .and_then(|reg| reg.get_by_player(player_guid))
                .map(|guild| {
                    let gguid = ObjectGuid::create_guild(
                        HighGuid::Guild,
                        earner.guid.realm_id(),
                        guild.id as i64,
                    );
                    let members = guild.online_member_guids().into_iter().collect();
                    (gguid, members)
                })
        } else {
            None
        };
        let sender_guild_guid = guild_info.as_ref().map_or(ObjectGuid::EMPTY, |(g, _)| *g);
        let mut text_by_locale: HashMap<&str, String> = HashMap::new();

        for &achievement_id in &outcome.achievements_earned {
            let flags = catalog.map_or(0, |c| c.achievement_flags_like_cpp(achievement_id));
            if flags & ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP != 0 {
                continue;
            }
            if flags & ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP != 0 {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: *player_guid,
                    registration: earner.registration,
                    packet_bytes: AchievementEarned(EarnedAchievement {
                        id: achievement_id,
                        packed_date: earner_packed_date,
                        owner: *player_guid,
                        realm: virtual_realm,
                    })
                    .to_bytes(),
                    realm: false,
                });
                continue;
            }

            if let Some((_, online_members)) = guild_info.as_ref() {
                let mut guild_chat_by_locale: HashMap<&str, Vec<u8>> = HashMap::new();
                for r in recipients {
                    // C++ `Guild::BroadcastWorker(_localizer, _owner)` (`Guild.h:816-822`) excludes earner.
                    if r.is_in_world && r.guid != *player_guid && online_members.contains(&r.guid) {
                        let loc = r.locale.as_str();
                        let packet_bytes = guild_chat_by_locale
                            .entry(loc)
                            .or_insert_with(|| {
                                let text = text_by_locale
                                    .entry(loc)
                                    .or_insert_with(|| bct_text_for(earner_sex, loc))
                                    .clone();
                                ChatPkt {
                                    msg_type: WireChatMsg::GuildAchievement,
                                    language: bct_language,
                                    sender_guid: *player_guid,
                                    sender_name: String::new(),
                                    target_guid: *player_guid,
                                    target_name: String::new(),
                                    prefix: String::new(),
                                    channel: String::new(),
                                    text,
                                    virtual_realm,
                                }
                                .to_bytes_with_achievement_like_cpp(
                                    achievement_id,
                                    sender_guild_guid,
                                    sender_account_guid,
                                )
                            })
                            .clone();
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            recipient_guid: r.guid,
                            registration: r.registration,
                            packet_bytes,
                            realm: true,
                        });
                    }
                }
            }

            let is_realm_first = flags
                & (ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP
                    | ACHIEVEMENT_FLAG_REALM_FIRST_REACH_LIKE_CPP)
                != 0;
            if is_realm_first {
                let broadcast_bytes = BroadcastAchievement {
                    name: earner.name.clone(),
                    player_guid: *player_guid,
                    achievement_id,
                    guild_achievement: false,
                }
                .to_bytes();
                for r in recipients {
                    if r.is_in_world {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            recipient_guid: r.guid,
                            registration: r.registration,
                            packet_bytes: broadcast_bytes.clone(),
                            realm: true,
                        });
                    }
                }
            } else {
                let mut local_chat_by_locale: HashMap<&str, Vec<u8>> = HashMap::new();
                let earner_reach = combat_reaches
                    .get(player_guid)
                    .copied()
                    .unwrap_or(0.0)
                    .max(0.0);
                for r in recipients {
                    if !r.is_in_world
                        || r.map_id != earner.map_id
                        || r.instance_id != earner.instance_id
                    {
                        continue;
                    }
                    // C++ `Trinity::PlayerDistWorker` -> `IsWithinDist` (`Object.cpp:1062-1082`):
                    // 3D Euclidean distance including both units' `combat_reach`.
                    let in_range_and_phase = r.guid == *player_guid
                        || ({
                            let dx = r.position.x - earner.position.x;
                            let dy = r.position.y - earner.position.y;
                            let dz = r.position.z - earner.position.z;
                            let r_reach =
                                combat_reaches.get(&r.guid).copied().unwrap_or(0.0).max(0.0);
                            let combined = listen_range_say.max(0.0) + earner_reach + r_reach;
                            (dx * dx + dy * dy + dz * dz) <= combined * combined
                                && earner_phase
                                    .zip(phase_shifts.get(&r.guid))
                                    .is_some_and(|(ep, rp)| rp.can_see(ep))
                        });
                    if in_range_and_phase {
                        let loc = r.locale.as_str();
                        let packet_bytes = local_chat_by_locale
                            .entry(loc)
                            .or_insert_with(|| {
                                let text = text_by_locale
                                    .entry(loc)
                                    .or_insert_with(|| bct_text_for(earner_sex, loc))
                                    .clone();
                                ChatPkt {
                                    msg_type: WireChatMsg::Achievement,
                                    language: bct_language,
                                    sender_guid: *player_guid,
                                    sender_name: String::new(),
                                    target_guid: *player_guid,
                                    target_name: String::new(),
                                    prefix: String::new(),
                                    channel: String::new(),
                                    text,
                                    virtual_realm,
                                }
                                .to_bytes_with_achievement_like_cpp(
                                    achievement_id,
                                    sender_guild_guid,
                                    sender_account_guid,
                                )
                            })
                            .clone();
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            recipient_guid: r.guid,
                            registration: r.registration,
                            packet_bytes,
                            realm: true,
                        });
                    }
                }
            }

            for r in recipients {
                if !r.is_in_world
                    || r.map_id != earner.map_id
                    || r.instance_id != earner.instance_id
                {
                    continue;
                }
                // C++ `Trinity::MessageDistDeliverer` (`req3dDist = false`, `GridNotifiersImpl.h:46`): 2D.
                let in_range_and_phase = if r.guid == *player_guid {
                    true
                } else {
                    let dx = r.position.x - earner.position.x;
                    let dy = r.position.y - earner.position.y;
                    (dx * dx + dy * dy) <= max_dist_sq
                        && earner_phase
                            .zip(phase_shifts.get(&r.guid))
                            .is_some_and(|(ep, rp)| rp.can_see(ep))
                };
                if in_range_and_phase {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: r.guid,
                        registration: r.registration,
                        packet_bytes: AchievementEarned(EarnedAchievement {
                            id: achievement_id,
                            packed_date: wow_core::time::pack_session_wow_time(
                                now_secs as i64,
                                r.timezone_offset_minutes,
                            ),
                            owner: *player_guid,
                            realm: virtual_realm,
                        })
                        .to_bytes(),
                        realm: false,
                    });
                }
            }
        }
    }
}

/// Encode `SMSG_CRITERIA_DELETED` (`0x26e7`), `SMSG_ACCOUNT_CRITERIA_UPDATE` (`0x2868`,
/// `flags = 1` for account-wide criteria), and `SMSG_CRITERIA_UPDATE` (`0x26e1`, `flags = 1`
/// for character criteria) for matching online players (`Opcodes.cpp:1326-1327`,
/// `AchievementMgr.cpp:561-599`, `CONNECTION_TYPE_INSTANCE`), using each recipient's
/// `timezone_offset_minutes`.
pub(super) fn push_timed_criteria_deliveries_like_cpp(
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    timed_failed: &[(ObjectGuid, u32)],
    timed_started: &[(ObjectGuid, u32)],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    for &(player_guid, criteria_id) in timed_failed {
        if let Some(r) = recipients
            .iter()
            .find(|r| r.guid == player_guid && r.is_in_world)
        {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: player_guid,
                registration: r.registration,
                packet_bytes: CriteriaDeleted { criteria_id }.to_bytes(),
                realm: false,
            });
        }
    }
    if timed_started.is_empty() {
        return;
    }
    let now_unix = unix_now().max(0);
    for &(player_guid, criteria_id) in timed_started {
        if let Some(r) = recipients
            .iter()
            .find(|r| r.guid == player_guid && r.is_in_world)
        {
            let packed_date =
                wow_core::time::pack_session_wow_time(now_unix, r.timezone_offset_minutes);
            let flags_cu = catalog.map_or(CRITERIA_FLAG_CU_PLAYER_LIKE_CPP, |c| {
                c.criteria_flags_cu_like_cpp(criteria_id)
            });
            if flags_cu & CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP != 0 {
                let bnet_guid = if r.battlenet_account_id != 0 {
                    ObjectGuid::create_global(
                        HighGuid::BNetAccount,
                        0,
                        i64::from(r.battlenet_account_id),
                    )
                } else {
                    ObjectGuid::EMPTY
                };
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: player_guid,
                    registration: r.registration,
                    packet_bytes: AccountCriteriaUpdate::to_timed_bytes_like_cpp(
                        AchievementProgress {
                            id: criteria_id,
                            quantity: 0,
                            player: bnet_guid,
                            packed_date,
                        },
                        1,
                        0,
                    ),
                    realm: false,
                });
            }
            if flags_cu & CRITERIA_FLAG_CU_PLAYER_LIKE_CPP != 0 {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: player_guid,
                    registration: r.registration,
                    packet_bytes: CriteriaUpdate::to_timed_bytes_like_cpp(
                        AchievementProgress {
                            id: criteria_id,
                            quantity: 0,
                            player: player_guid,
                            packed_date,
                        },
                        1,
                        0,
                    ),
                    realm: false,
                });
            }
        }
    }
}

/// Evaluate guild-flagged criteria once per distinct guild among `players` and emit live
/// `SMSG_GUILD_CRITERIA_UPDATE` (`0x29C4`, `realm: true`, tracking guild members only),
/// `SMSG_BROADCAST_ACHIEVEMENT` (`0x2BBC`, `realm: true`, `guild_achievement: true` on realm-firsts),
/// and `SMSG_GUILD_ACHIEVEMENT_EARNED` (`0x29C5`, `realm: true`, online guild members), matching
/// C++ `GuildAchievementMgr::SendCriteriaUpdate` + `SendAchievementEarned`
/// (`AchievementMgr.cpp:965-1015`, `Opcodes.cpp:1522`).
///
/// Lock discipline: snapshots `GuildRegistry` first, then mutates `GuildAchievementRegistryLikeCpp`
/// after releasing `GuildRegistry`, and builds all wire packets after releasing every lock.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_guild_criteria_event_deliveries_like_cpp(
    catalog: &CriteriaTreeCatalogLikeCpp,
    guild_registry: Option<&GuildRegistry>,
    guild_achievement_registry: &GuildAchievementRegistryLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    players: &[ObjectGuid],
    criteria_type: CriteriaTypeLikeCpp,
    asset: u32,
    now_secs: u64,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let Some(guild_registry) = guild_registry else {
        return;
    };
    if players.is_empty() || catalog.criteria_count() == 0 {
        return;
    }

    struct GuildEventGroup {
        guild_id: u64,
        guild_name: String,
        realm_id: u16,
        online_members: Vec<ObjectGuid>,
        actor_guid: ObjectGuid,
        eligible_lows: Vec<u64>,
        is_alliance: bool,
    }

    let mut group_index: HashMap<u64, usize> = HashMap::new();
    let mut groups: Vec<GuildEventGroup> = Vec::new();
    for &pg in players {
        let Some(guild) = guild_registry.get_by_player(&pg) else {
            continue;
        };
        let low = u64::try_from(pg.counter()).unwrap_or(0);
        if let Some(&idx) = group_index.get(&guild.id) {
            if low != 0 && !groups[idx].eligible_lows.contains(&low) {
                groups[idx].eligible_lows.push(low);
            }
            continue;
        }
        let is_alliance = recipients
            .iter()
            .find(|r| r.guid == pg)
            .is_some_and(|r| r.team == wow_constants::Team::Alliance);
        let idx = groups.len();
        group_index.insert(guild.id, idx);
        groups.push(GuildEventGroup {
            guild_id: guild.id,
            guild_name: guild.name.clone(),
            realm_id: pg.realm_id(),
            online_members: guild.online_member_guids(),
            actor_guid: pg,
            eligible_lows: if low != 0 { vec![low] } else { Vec::new() },
            is_alliance,
        });
    }

    let now_i64 = now_secs.min(i64::MAX as u64) as i64;
    for group in groups {
        let Some(outcome) = guild_achievement_registry.with_guild_state_mut_like_cpp(
            group.guild_id,
            group.realm_id,
            |state| {
                evaluate_event_on_guild_like_cpp(
                    catalog,
                    state,
                    criteria_type,
                    asset,
                    1,
                    CriteriaProgressModeLikeCpp::Accumulate,
                    group.actor_guid,
                    &group.eligible_lows,
                    group.is_alliance,
                    now_secs,
                )
            },
        ) else {
            continue;
        };
        if outcome.criteria_updated.is_empty() && outcome.achievements_earned.is_empty() {
            continue;
        }

        let guild_guid =
            ObjectGuid::create_guild(HighGuid::Guild, group.realm_id, group.guild_id as i64);
        for &(criteria_id, quantity, completed_guid_low) in &outcome.criteria_updated {
            let tracking = guild_achievement_registry
                .guild_members_tracking_criteria_like_cpp(criteria_id, &group.online_members);
            if tracking.is_empty() {
                continue;
            }
            let player_guid = if completed_guid_low == 0 {
                ObjectGuid::EMPTY
            } else {
                ObjectGuid::create_player(group.realm_id, completed_guid_low as i64)
            };
            for r in recipients {
                if r.is_in_world && tracking.binary_search(&r.guid).is_ok() {
                    let packet_bytes = GuildCriteriaUpdate {
                        progress: vec![GuildCriteriaProgress {
                            criteria_id: criteria_id as i32,
                            date_created: 0,
                            date_started: 0,
                            packed_date_updated: wow_core::time::pack_session_wow_time(
                                now_i64,
                                r.timezone_offset_minutes,
                            ),
                            quantity,
                            player_guid,
                            unused_10_1_5: 0,
                            flags: 0,
                        }],
                    }
                    .to_bytes();
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: r.guid,
                        registration: r.registration,
                        packet_bytes,
                        realm: true,
                    });
                }
            }
        }

        if outcome.achievements_earned.is_empty() {
            continue;
        }
        let online_set: HashSet<ObjectGuid> = group.online_members.iter().copied().collect();
        for &achievement_id in &outcome.achievements_earned {
            let flags = catalog.achievement_flags_like_cpp(achievement_id);
            if flags
                & (ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP
                    | ACHIEVEMENT_FLAG_REALM_FIRST_REACH_LIKE_CPP)
                != 0
            {
                let broadcast_bytes = BroadcastAchievement {
                    name: group.guild_name.clone(),
                    player_guid: guild_guid,
                    achievement_id,
                    guild_achievement: true,
                }
                .to_bytes();
                for r in recipients {
                    if r.is_in_world {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            recipient_guid: r.guid,
                            registration: r.registration,
                            packet_bytes: broadcast_bytes.clone(),
                            realm: true,
                        });
                    }
                }
            }
            for r in recipients {
                if r.is_in_world && online_set.contains(&r.guid) {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: r.guid,
                        registration: r.registration,
                        packet_bytes: GuildAchievementEarned {
                            guild_guid,
                            achievement_id,
                            packed_time_earned: wow_core::time::pack_session_wow_time(
                                now_i64,
                                r.timezone_offset_minutes,
                            ),
                        }
                        .to_bytes(),
                        realm: true,
                    });
                }
            }
        }
    }
}
