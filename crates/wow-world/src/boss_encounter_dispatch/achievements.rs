// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Achievement and timed-criteria delivery helpers, split from
//! `boss_encounter_dispatch/deliveries.rs` (`L15` / `L18` / `#48`).

use std::collections::{HashMap, HashSet};

use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{
    AchievementEarned, AchievementProgress, CriteriaDeleted, CriteriaUpdate, EarnedAchievement,
};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP, ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP,
    CriteriaTreeCatalogLikeCpp, SharedCanonicalMapManager,
};
use wow_world_creature::CreatureTextDeliveryLikeCpp;

/// C++ `PlayerAchievementMgr::SendAchievementEarned` (`AchievementMgr.cpp:608-664`) for
/// `SMSG_CRITERIA_UPDATE` (earner-only) and `SMSG_ACHIEVEMENT_EARNED` (`0x2643`, instance):
/// skips `ACHIEVEMENT_FLAG_HIDDEN`, restricts `ACHIEVEMENT_FLAG_TRACKING_FLAG` to the earner,
/// and otherwise broadcasts `SMSG_ACHIEVEMENT_EARNED` to in-world same-map/instance, same-phase
/// players within 2D `listen_range_say`. (`CHAT_MSG_ACHIEVEMENT`, `CHAT_MSG_GUILD_ACHIEVEMENT`,
/// `SMSG_BROADCAST_ACHIEVEMENT`, and per-receiver timezone offsets remain deferred.)
#[allow(clippy::too_many_arguments)]
pub(super) fn push_encounter_achievement_deliveries_like_cpp(
    manager: &SharedCanonicalMapManager,
    catalog: Option<&CriteriaTreeCatalogLikeCpp>,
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
    let packed_date = wow_core::time::pack_session_wow_time(now_secs as i64, 0);
    let max_dist_sq = listen_range_say.max(0.0) * listen_range_say.max(0.0);
    let needs_phase_snapshot = awarded.iter().any(|(_, outcome)| {
        outcome.achievements_earned.iter().any(|&id| {
            let flags = catalog.map_or(0, |c| c.achievement_flags_like_cpp(id));
            flags & (ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP | ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP)
                == 0
        })
    });
    let phase_shifts: HashMap<ObjectGuid, wow_entities::PhaseShift> = if needs_phase_snapshot {
        let map_keys: HashSet<(u16, u32)> = awarded
            .iter()
            .filter_map(|(pg, _)| {
                recipients
                    .iter()
                    .find(|r| r.guid == *pg && r.is_in_world)
                    .map(|r| (r.map_id, r.instance_id))
            })
            .collect();
        let mut out = HashMap::new();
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
                        out.insert(r.guid, player.unit().world().phase_shift().clone());
                    }
                }
            }
        }
        out
    } else {
        HashMap::new()
    };

    for (player_guid, outcome) in awarded {
        let Some(earner) = recipients.iter().find(|r| r.guid == *player_guid && r.is_in_world)
        else {
            continue;
        };
        for &(criteria_id, quantity) in &outcome.criteria_updated {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: *player_guid,
                registration: earner.registration,
                packet_bytes: CriteriaUpdate(AchievementProgress {
                    id: criteria_id,
                    quantity,
                    player: *player_guid,
                    packed_date,
                })
                .to_bytes(),
                realm: false,
            });
        }
        let earner_phase = phase_shifts.get(player_guid);
        for &achievement_id in &outcome.achievements_earned {
            let flags = catalog.map_or(0, |c| c.achievement_flags_like_cpp(achievement_id));
            if flags & ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP != 0 {
                continue;
            }
            let bytes = AchievementEarned(EarnedAchievement {
                id: achievement_id,
                packed_date,
                owner: *player_guid,
                realm: virtual_realm,
            })
            .to_bytes();
            if flags & ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP != 0 {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: *player_guid,
                    registration: earner.registration,
                    packet_bytes: bytes,
                    realm: false,
                });
                continue;
            }
            for r in recipients {
                if !r.is_in_world || r.map_id != earner.map_id || r.instance_id != earner.instance_id
                {
                    continue;
                }
                let in_range_and_phase = if r.guid == *player_guid {
                    true
                } else {
                    let dx = r.position.x - earner.position.x;
                    let dy = r.position.y - earner.position.y;
                    (dx * dx + dy * dy) <= max_dist_sq
                        && earner_phase.zip(phase_shifts.get(&r.guid)).is_some_and(
                            |(ep, rp)| rp.can_see(ep),
                        )
                };
                if in_range_and_phase {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: r.guid,
                        registration: r.registration,
                        packet_bytes: bytes.clone(),
                        realm: false,
                    });
                }
            }
        }
    }
}

/// Encode `SMSG_CRITERIA_DELETED` (`0x26e7`) and `SMSG_CRITERIA_UPDATE` (`0x26e1`, `flags = 1`)
/// for matching online players (`Opcodes.cpp:1326-1327`, `CONNECTION_TYPE_INSTANCE`).
/// Boundary: uses UTC offset `0` because `PlayerCreatureTextRecipientLikeCpp` omits timezone offset.
pub(super) fn push_timed_criteria_deliveries_like_cpp(
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    timed_failed: &[(ObjectGuid, u32)],
    timed_started: &[(ObjectGuid, u32)],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    for &(player_guid, criteria_id) in timed_failed {
        if let Some(r) = recipients.iter().find(|r| r.guid == player_guid && r.is_in_world) {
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
    let packed_date = wow_core::time::pack_session_wow_time(unix_now().max(0), 0);
    for &(player_guid, criteria_id) in timed_started {
        if let Some(r) = recipients.iter().find(|r| r.guid == player_guid && r.is_in_world) {
            let progress = AchievementProgress {
                id: criteria_id,
                quantity: 0,
                player: player_guid,
                packed_date,
            };
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: player_guid,
                registration: r.registration,
                packet_bytes: CriteriaUpdate::to_timed_bytes_like_cpp(progress, 1, 0),
                realm: false,
            });
        }
    }
}
