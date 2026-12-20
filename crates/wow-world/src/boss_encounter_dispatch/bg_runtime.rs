// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.142 periodic Battleground match objective ticking,
//! `Battleground::EndBattleground` reward/criteria/scoreboard completion, and
//! Wintergrasp / Classic-TBC `OutdoorPvP` world ticking (`L16` / `L18` / `#48`).
//!
//! C++ 3.4.3 wire boundary (`Opcodes.h:1614-1616, 2107-2109`):
//! - `SMSG_PVP_LOG_DATA` (`0x2934`, `CONNECTION_TYPE_INSTANCE`) carries the final
//!   scoreboard (`PvpMatchStatisticsMessage`), paired with `SMSG_PLAY_SOUND`
//!   (`SOUND_ALLIANCE_WINS = 8455` / `SOUND_HORDE_WINS = 8454`).
//! - `SMSG_PVP_MATCH_COMPLETE` (`0xBADD`) and `SMSG_PVP_MATCH_SET_STATE` (`0xBADD`)
//!   are unassigned in C++ 3.4.3, so they are intentionally not synthesized.
//!
//! Lock discipline: `BG_MATCH_REGISTRY`, `GLOBAL_OUTDOOR_PVP_RUNTIME`, `MapManager`,
//! `GuildRegistry`, and `GLOBAL_GUILD_ACHIEVEMENTS` are never nested; all packets are
//! queued strictly outside every lock.

use std::collections::HashMap;

use wow_constants::{DeathState, UnitFlags};
use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::PlaySound;
use wow_packet::packets::pvp_log::{
    PvpMatchPlayerStatistics, PvpMatchStatistics, PvpMatchStatisticsMessage,
};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp,
    SharedCanonicalMapManager, global_guild_achievement_registry_like_cpp,
};
use wow_world_creature::{CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp};
use wow_world_instances::{
    BG_SOUND_ALLIANCE_WINS_LIKE_CPP, BG_SOUND_HORDE_WINS_LIKE_CPP, BgMatchEndEventLikeCpp,
    BgTeamLikeCpp, tick_global_bg_matches_like_cpp, tick_global_outdoor_pvp_like_cpp,
};

use super::achievements::{
    push_encounter_achievement_deliveries_like_cpp, push_guild_criteria_event_deliveries_like_cpp,
};
use super::deliveries::BossEncounterPostLifecycleConfigLikeCpp;

/// Advance global Wintergrasp / Classic-TBC OutdoorPvP timers and all live
/// Battleground objective engines, dispatching `Battleground::EndBattleground`
/// (honor credit, resurrect/combat-stop, `WinBattleground` & `ParticipateInBattleground`
/// player + guild criteria, victory sound, and final `SMSG_PVP_LOG_DATA`) for any
/// newly completed Battleground instance.
pub(super) fn process_bg_match_and_outdoor_pvp_ticks_like_cpp<'a>(
    admitted_diff_ms: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    config: &BossEncounterPostLifecycleConfigLikeCpp,
    manager: &SharedCanonicalMapManager,
    get_recipients: impl FnOnce() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    if admitted_diff_ms == 0 {
        return;
    }

    // 1. Advance Wintergrasp (`BattlefieldWG::Update`) & Classic/TBC OutdoorPvP timers.
    let _ = tick_global_outdoor_pvp_like_cpp(admitted_diff_ms);

    // 2. Advance live BG objective engines and drain any newly completed matches.
    let ended_matches = tick_global_bg_matches_like_cpp(admitted_diff_ms);
    if ended_matches.is_empty() {
        return;
    }

    let recipients = get_recipients();
    let now_secs = unix_now().max(0) as u64;
    for ended in ended_matches {
        dispatch_bg_match_end_like_cpp(
            &ended,
            catalogs,
            config,
            manager,
            recipients,
            now_secs,
            deliveries,
        );
    }
}

fn dispatch_bg_match_end_like_cpp(
    ended: &BgMatchEndEventLikeCpp,
    catalogs: &CreatureTextCatalogsLikeCpp,
    config: &BossEncounterPostLifecycleConfigLikeCpp,
    manager: &SharedCanonicalMapManager,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    now_secs: u64,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    let catalog = catalogs.criteria_tree_catalog.as_deref();
    let map_asset = u32::from(ended.map_id);
    let mut player_meta: HashMap<ObjectGuid, (i32, i32, i8, u8)> = HashMap::new();
    let mut awarded: Vec<(ObjectGuid, AchievementCriteriaUpdateOutcomeLikeCpp)> = Vec::new();
    let mut winning_players: Vec<ObjectGuid> = Vec::new();
    let mut active_participants: Vec<ObjectGuid> = Vec::new();

    // Under ONE brief MapManager lock (`Battleground.cpp:703-804`):
    // resurrect dead participants, stop combat, credit end-match bonus honor,
    // collect identity metadata for SMSG_PVP_LOG_DATA, and update player criteria.
    if let Ok(mut map_guard) = manager.lock()
        && let Some(entry) = map_guard.find_map_mut(u32::from(ended.map_id), ended.instance_id)
    {
        let on_map: Vec<ObjectGuid> = entry.map().map_reference_order_like_cpp().to_vec();
        for pg in on_map {
            let Some(player) = entry.map_mut().get_typed_player_mut(pg) else {
                continue;
            };
            active_participants.push(pg);
            let score = ended.players.get(&pg);
            let is_alliance_race = matches!(player.unit().data().race, 1 | 3 | 4 | 7 | 11 | 22 | 25);
            let player_team = score.and_then(|s| s.team).unwrap_or(if is_alliance_race {
                BgTeamLikeCpp::Alliance
            } else {
                BgTeamLikeCpp::Horde
            });
            let is_winner = player_team == ended.winner;
            if is_winner {
                winning_players.push(pg);
            }

            if !player.unit().is_alive() {
                let max_hp = player.unit().data().max_health.max(1);
                player.unit_mut().set_death_state(DeathState::Alive);
                player.unit_mut().set_health(max_hp);
            } else {
                player.unit_mut().remove_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
            }

            let bonus_honor = if is_winner {
                ended.winner_bonus_honor
            } else {
                ended.loser_bonus_honor
            };
            let level = player.unit().data().level.clamp(1, u8::MAX as i32) as u8;
            let _ = player.add_honor_xp_like_cpp(bonus_honor, level);

            let race = i32::from(player.unit().data().race);
            let class = i32::from(player.unit().data().class_id);
            let sex = player.unit().data().sex as i8;
            player_meta.insert(pg, (race, class, sex, level));

            if let Some(cat) = catalog {
                let mut combined = AchievementCriteriaUpdateOutcomeLikeCpp::default();
                if is_winner {
                    let win_out = cat.evaluate_event_on_player_like_cpp(
                        player,
                        CriteriaTypeLikeCpp::WinBattleground,
                        map_asset,
                        1,
                        CriteriaProgressModeLikeCpp::Accumulate,
                        is_alliance_race,
                        now_secs,
                    );
                    combined.criteria_updated.extend(win_out.criteria_updated);
                    combined.achievements_earned.extend(win_out.achievements_earned);
                }
                let part_out = cat.evaluate_event_on_player_like_cpp(
                    player,
                    CriteriaTypeLikeCpp::ParticipateInBattleground,
                    map_asset,
                    1,
                    CriteriaProgressModeLikeCpp::Accumulate,
                    is_alliance_race,
                    now_secs,
                );
                combined.criteria_updated.extend(part_out.criteria_updated);
                combined
                    .achievements_earned
                    .extend(part_out.achievements_earned);
                if !combined.criteria_updated.is_empty()
                    || !combined.achievements_earned.is_empty()
                {
                    awarded.push((pg, combined));
                }
            }
        }
    }

    // Build final `SMSG_PVP_LOG_DATA` (`0x2934`) from match scores + online metadata.
    let mut statistics = Vec::with_capacity(ended.players.len().max(active_participants.len()));
    let mut team_counts = [0i8; 2];
    for (&pg, score) in &ended.players {
        let faction = score.team.map_or(0u8, |t| t as u8);
        team_counts[usize::from(faction.min(1))] =
            team_counts[usize::from(faction.min(1))].saturating_add(1);
        let (race, class, sex, _level) = player_meta.get(&pg).copied().unwrap_or((1, 1, 0, 80));
        statistics.push(PvpMatchPlayerStatistics {
            player_guid: pg,
            kills: score.killing_blows,
            damage_done: score.damage_done,
            healing_done: score.healing_done,
            stats: score.to_pvp_match_stats_like_cpp(),
            primary_talent_tree: 0,
            sex,
            race,
            class,
            creature_id: 0,
            honor_level: 0,
            role: 0,
            faction,
            is_in_world: active_participants.contains(&pg),
            honor: Some(score.to_pvp_match_honor_data_like_cpp()),
            pre_match_rating: None,
            rating_change: None,
            pre_match_mmr: None,
            mmr_change: None,
            post_match_mmr: None,
        });
    }

    let sound_id = match ended.winner {
        BgTeamLikeCpp::Alliance => BG_SOUND_ALLIANCE_WINS_LIKE_CPP as i32,
        BgTeamLikeCpp::Horde => BG_SOUND_HORDE_WINS_LIKE_CPP as i32,
    };
    let sound_bytes = PlaySound {
        sound_kit_id: sound_id,
        source_object_guid: ObjectGuid::EMPTY,
        broadcast_text_id: 0,
    }
    .to_bytes();
    let log_bytes = PvpMatchStatisticsMessage {
        data: PvpMatchStatistics {
            ratings: None,
            statistics,
            player_count: team_counts,
        },
    }
    .to_bytes();

    // Queue victory sound + final scoreboard to all online in-world BG occupants.
    for r in recipients {
        if r.is_in_world && r.map_id == ended.map_id && r.instance_id == ended.instance_id {
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: r.guid,
                registration: r.registration,
                packet_bytes: sound_bytes.clone(),
                realm: false,
            });
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: r.guid,
                registration: r.registration,
                packet_bytes: log_bytes.clone(),
                realm: false,
            });
        }
    }

    // Deliver player + guild `WinBattleground` / `ParticipateInBattleground` achievements.
    if !awarded.is_empty() {
        push_encounter_achievement_deliveries_like_cpp(
            manager,
            catalog,
            catalogs.broadcast_texts.as_deref(),
            catalogs.broadcast_text_locales.as_deref(),
            config.guild_registry.as_deref(),
            recipients,
            &awarded,
            catalogs.virtual_realm,
            catalogs.listen_range_say,
            now_secs,
            deliveries,
        );
    }
    if let Some(cat) = catalog
        && config.guild_registry.is_some()
        && !winning_players.is_empty()
    {
        push_guild_criteria_event_deliveries_like_cpp(
            cat,
            config.guild_registry.as_deref(),
            global_guild_achievement_registry_like_cpp(),
            recipients,
            &winning_players,
            CriteriaTypeLikeCpp::WinBattleground,
            map_asset,
            now_secs,
            deliveries,
        );
    }
}
