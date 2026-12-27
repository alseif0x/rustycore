// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.142 / P2.146 periodic Battleground & Arena match lifecycle ticking,
//! `Battleground::EndBattleground` / `Arena::EndBattleground` completion (Elo/MMR commit,
//! `SMSG_ARENA_TEAM_STATS`, `SMSG_PVP_LOG_DATA`, criteria), and Wintergrasp / SotA / IoC
//! siege vehicle & objective GameObject spawn synchronization (`L16` / `L18` / `#48`).
//!
//! C++ 3.4.3 wire boundary (`Opcodes.cpp:1086, 1922`, `Opcodes.h:1614-1616, 2107-2109`):
//! - `SMSG_PVP_LOG_DATA` (`0x2934`, `CONNECTION_TYPE_REALM`) carries the final scoreboard
//!   (`PvpMatchStatisticsMessage`, including `Ratings` and per-player rating/MMR deltas for
//!   rated Arenas), paired with `SMSG_PLAY_SOUND` (`8455`/`8454`, skipped on Arena draws).
//! - `SMSG_ARENA_TEAM_STATS` (`0x2764`, `CONNECTION_TYPE_REALM`) is broadcast to all online
//!   members of both rated Arena teams after match resolution (`ArenaTeam::NotifyStatsChanged`).
//! - `SMSG_PVP_MATCH_COMPLETE` (`0xBADD`) and `SMSG_PVP_MATCH_SET_STATE` (`0xBADD`)
//!   are unassigned in C++ 3.4.3, so they are intentionally not synthesized.
//!
//! Lock discipline: `BG_MATCH_REGISTRY`, `GLOBAL_OUTDOOR_PVP_RUNTIME`,
//! `GLOBAL_PVP_SPAWN_RUNTIME`, `GLOBAL_ARENA_TEAM_REGISTRY`, `MapManager`,
//! `GuildRegistry`, and `GLOBAL_GUILD_ACHIEVEMENTS` are never nested; all packets and
//! async DB commits run strictly outside every lock.

use std::collections::HashMap;
use std::sync::Arc;

use wow_constants::{DeathState, UnitFlags};
use wow_core::ObjectGuid;
use wow_data::spell::aura_types::SPELL_AURA_MOD_INVISIBILITY;
use wow_entities::RepresentedAuraEffectLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::battleground_status::ArenaTeamStats;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate, PlaySound, UpdateWorldState};
use wow_packet::packets::pvp_log::{
    PvpMatchPlayerStatistics, PvpMatchRatingData, PvpMatchStatistics, PvpMatchStatisticsMessage,
};
use wow_packet::packets::start_timer::{StartTimer, TIMER_TYPE_PVP_LIKE_CPP};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;
use wow_world_core::session::{
    AchievementCriteriaUpdateOutcomeLikeCpp, CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp,
    SharedCanonicalMapManager, apply_at_start_of_encounter_to_player_like_cpp,
    global_guild_achievement_registry_like_cpp,
};
use wow_world_creature::{CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp};
use wow_world_instances::{
    ArenaMatchResolutionLikeCpp, BG_SOUND_ALLIANCE_WINS_LIKE_CPP, BG_SOUND_HORDE_WINS_LIKE_CPP,
    BgMatchEndEventLikeCpp, BgTeamLikeCpp, SPELL_ARENA_PREPARATION_LIKE_CPP,
    SPELL_BG_PREPARATION_LIKE_CPP, apply_pending_pvp_map_spawn_actions_like_cpp,
    drain_bg_prep_tick_events_like_cpp, drain_bg_tick_world_state_deltas_like_cpp,
    global_arena_team_registry_like_cpp, remove_simple_player_aura_like_cpp,
    sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_lazy_like_cpp,
    tick_area_spirit_healers_on_manager_lazy_like_cpp,
    tick_bg_afk_debuffs_on_manager_lazy_like_cpp, tick_global_bg_matches_like_cpp,
    tick_global_outdoor_pvp_like_cpp, tick_outdoor_pvp_capture_points_on_maps_lazy_like_cpp,
};

use super::achievements::{
    push_encounter_achievement_deliveries_like_cpp, push_guild_criteria_event_deliveries_like_cpp,
};
use super::deliveries::BossEncounterPostLifecycleConfigLikeCpp;

/// Advance global Wintergrasp / Classic-TBC OutdoorPvP timers, all live Battleground &
/// Arena engines, and pending Wintergrasp/SotA/IoC siege vehicle & objective GO spawn
/// actions on `MapManager`.
pub(super) fn process_bg_match_and_outdoor_pvp_ticks_like_cpp<'a>(
    admitted_diff_ms: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    config: &BossEncounterPostLifecycleConfigLikeCpp,
    manager: &SharedCanonicalMapManager,
    get_recipients: impl FnOnce() -> &'a [PlayerCreatureTextRecipientLikeCpp],
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    if admitted_diff_ms == 0 {
        return;
    }

    // 1. Advance Wintergrasp (`BattlefieldWG::Update`) & Classic/TBC OutdoorPvP timers.
    let _ = tick_global_outdoor_pvp_like_cpp(admitted_diff_ms);

    // 2. Advance live BG & Arena engines and drain completed matches, WorldState deltas, and prep events.
    let ended_matches = tick_global_bg_matches_like_cpp(admitted_diff_ms);
    let tick_ws_deltas = drain_bg_tick_world_state_deltas_like_cpp();
    let prep_events = drain_bg_prep_tick_events_like_cpp();

    // 3. Apply any pending Wintergrasp / SotA / IoC siege vehicle & GO spawn actions
    //    strictly outside `BG_MATCH_REGISTRY` and `GLOBAL_OUTDOOR_PVP_RUNTIME`.
    let spawn_dirty = apply_pending_pvp_map_spawn_actions_like_cpp(manager);
    dirty_maps.extend(spawn_dirty);

    // 4. Advance Area Spirit Healer 30s resurrection waves, BG AFK Idle->Inactive timers,
    //    and OutdoorPvP zone-control aura sync strictly outside nested locks, resolving
    //    recipients lazily only when packets actually need delivery.
    let mut cached_recipients: Option<&'a [PlayerCreatureTextRecipientLikeCpp]> = None;
    let mut get_recipients = Some(get_recipients);
    let mut resolve_recipients = || -> &'a [PlayerCreatureTextRecipientLikeCpp] {
        *cached_recipients.get_or_insert_with(|| get_recipients.take().map(|f| f()).unwrap_or(&[]))
    };
    let mut aux_deliveries = Vec::new();
    let _ = tick_area_spirit_healers_on_manager_lazy_like_cpp(
        admitted_diff_ms,
        manager,
        &mut resolve_recipients,
        dirty_maps,
        &mut aux_deliveries,
    );
    let _ = tick_bg_afk_debuffs_on_manager_lazy_like_cpp(
        admitted_diff_ms,
        manager,
        &mut resolve_recipients,
        &mut aux_deliveries,
    );
    aux_deliveries.extend(tick_outdoor_pvp_capture_points_on_maps_lazy_like_cpp(
        manager,
        &mut resolve_recipients,
        admitted_diff_ms,
    ));
    let _ = sync_outdoor_pvp_zone_buffs_on_manager_if_dirty_lazy_like_cpp(
        manager,
        &mut resolve_recipients,
        &mut aux_deliveries,
    );
    for item in aux_deliveries {
        deliveries.push(CreatureTextDeliveryLikeCpp {
            recipient_guid: item.recipient_guid,
            registration: item.registration,
            packet_bytes: item.packet_bytes,
            realm: false,
        });
    }

    // 5. Broadcast periodic Battleground WorldState deltas (2s AB/EotS ticks, 60s node flips,
    //    WSG flag respawn/return, AV/IoC ticks) to matching online occupants.
    if tick_ws_deltas
        .iter()
        .any(|(_, _, changes)| !changes.is_empty())
    {
        let recipients = resolve_recipients();
        for (ws_map_id, ws_instance_id, changes) in tick_ws_deltas {
            for (variable_id, value) in changes {
                let bytes = UpdateWorldState::new(variable_id, value).to_bytes();
                for r in recipients {
                    if r.is_in_world && r.map_id == ws_map_id && r.instance_id == ws_instance_id {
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

    // 6. Broadcast prep `SMSG_START_TIMER` (`0x25A5`, realm) and run match-start cleanup.
    if !prep_events.start_timers.is_empty() {
        let recipients = resolve_recipients();
        for st in &prep_events.start_timers {
            let bytes = StartTimer::new(
                st.total_time_secs,
                st.time_left_secs,
                TIMER_TYPE_PVP_LIKE_CPP,
            )
            .to_bytes();
            for r in recipients {
                if r.is_in_world && r.map_id == st.map_id && r.instance_id == st.instance_id {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: r.guid,
                        registration: r.registration,
                        packet_bytes: bytes.clone(),
                        realm: true,
                    });
                }
            }
        }
    }
    if !prep_events.started_matches.is_empty() {
        let (spells, diffs) = (
            catalogs.spell_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
        );
        let mut buf: Vec<(ObjectGuid, Vec<u8>)> = Vec::new();
        if let Ok(mut mg) = manager.lock() {
            for s in &prep_events.started_matches {
                let Some(e) = mg.find_map_mut(u32::from(s.map_id), s.instance_id) else {
                    continue;
                };
                let diff = e.difficulty();
                let prep_id = if s.is_arena {
                    SPELL_ARENA_PREPARATION_LIKE_CPP
                } else {
                    SPELL_BG_PREPARATION_LIKE_CPP
                };
                for pg in e.map().map_reference_order_like_cpp().to_vec() {
                    let Some(p) = e.map_mut().get_typed_player_mut(pg) else {
                        continue;
                    };
                    let enc = apply_at_start_of_encounter_to_player_like_cpp(
                        p, false, diff, spells, diffs,
                    );
                    buf.extend(enc.packets.into_iter().map(|b| (pg, b)));
                    if let Some(b) = remove_simple_player_aura_like_cpp(p, prep_id) {
                        buf.push((pg, b));
                    }
                    if s.is_arena
                        && !p.is_game_master_like_cpp()
                        && let Some(b) = strip_arena_start_buffs_like_cpp(p, spells, diffs)
                    {
                        buf.push((pg, b));
                    }
                }
            }
        }
        if !buf.is_empty() {
            let recipients = resolve_recipients();
            for (pg, packet_bytes) in buf {
                if let Some(r) = recipients.iter().find(|r| r.guid == pg && r.is_in_world) {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: pg,
                        registration: r.registration,
                        packet_bytes,
                        realm: false,
                    });
                }
            }
        }
    }

    if ended_matches.is_empty() {
        return;
    }

    let recipients = resolve_recipients();
    let now_secs = unix_now().max(0) as u64;
    for ended in ended_matches {
        dispatch_bg_match_end_like_cpp(
            &ended, catalogs, config, manager, recipients, now_secs, deliveries,
        );
    }
}

fn strip_arena_start_buffs_like_cpp(
    player: &mut wow_entities::Player,
    spells: Option<&wow_data::SpellStore>,
    diffs: Option<&wow_data::DifficultyStore>,
) -> Option<Vec<u8>> {
    let pg = player.guid();
    let auras = &mut player.unit_mut().subsystems_mut().auras;
    let mut slots: Vec<u8> = auras
        .runtime_applications_like_cpp()
        .values()
        .filter(|a| {
            a.duration_total > 0
                && a.duration_remaining <= 30_000
                && (a.aura_flags & 0x0100) != 0
                && a.represented_effect != Some(RepresentedAuraEffectLikeCpp::Invisibility)
                && !spells.is_some_and(|st| {
                    st.has_attribute0_like_cpp(a.spell_id, 0x0000_0080)
                        || st
                            .effects_for_difficulty_like_cpp(a.spell_id, a.difficulty_id, diffs)
                            .filter(|es| !es.is_empty())
                            .or_else(|| st.get(a.spell_id).map(|i| i.effects.as_slice()))
                            .is_some_and(|es| {
                                es.iter()
                                    .any(|ef| ef.effect_aura == SPELL_AURA_MOD_INVISIBILITY)
                            })
                })
        })
        .map(|a| a.slot)
        .collect();
    if slots.is_empty() {
        return None;
    }
    slots.sort_unstable();
    let rm = slots
        .into_iter()
        .map(|slot| {
            for r in auras.applied_auras.clone() {
                if r.slot == slot {
                    let _ = auras.unapply_aura(r, 0);
                }
            }
            let _ = (
                auras.clear_visible(slot),
                auras.remove_runtime_application_like_cpp(slot),
            );
            AuraInfoLikeCpp {
                slot,
                aura_data: None,
            }
        })
        .collect();
    Some(
        AuraUpdate {
            unit_guid: pg,
            update_all: false,
            auras: rm,
        }
        .to_bytes(),
    )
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
    let is_arena = ended.arena.is_some();
    let is_rated_arena = ended.arena.as_ref().is_some_and(|a| a.is_rated);

    // For rated Arenas: resolve ratings/MMR/ranks synchronously under ONE brief
    // `GLOBAL_ARENA_TEAM_REGISTRY` lock, then dispatch async DB commits outside all locks.
    let arena_resolution: Option<ArenaMatchResolutionLikeCpp> = if let Some(ref arena) = ended.arena
        && arena.is_rated
    {
        let mut by_team: [Vec<ObjectGuid>; 2] = [Vec::new(), Vec::new()];
        for (&pg, score) in &ended.players {
            if let Some(team) = score.team {
                by_team[team.index()].push(pg);
            }
        }
        let resolved = global_arena_team_registry_like_cpp()
            .lock()
            .ok()
            .and_then(|mut reg| {
                reg.resolve_arena_match_for_end_like_cpp(
                    ended.winner.map(BgTeamLikeCpp::index),
                    arena.team_ids,
                    [&by_team[0], &by_team[1]],
                    &arena.penalized_leavers,
                )
            });

        if let Some(ref res) = resolved
            && let Some(ref port) = config.arena_persistence
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            for team_opt in &res.teams {
                if let Some(team) = team_opt {
                    let port_c = Arc::clone(port);
                    let (team_row, member_rows) = team.persist_rows.clone();
                    handle.spawn(async move {
                        let _ = port_c
                            .save_arena_match_stats_like_cpp(team_row, member_rows)
                            .await;
                    });
                }
            }
        }
        resolved
    } else {
        None
    };

    let catalog = catalogs.criteria_tree_catalog.as_deref();
    let map_asset = u32::from(ended.map_id);
    let mut player_meta: HashMap<ObjectGuid, (i32, i32, i8, u8)> = HashMap::new();
    let mut awarded: Vec<(ObjectGuid, AchievementCriteriaUpdateOutcomeLikeCpp)> = Vec::new();
    let mut winning_players: Vec<ObjectGuid> = Vec::new();
    let mut active_participants: Vec<ObjectGuid> = Vec::new();

    // Under ONE brief MapManager lock (`Battleground.cpp:703-804`, `Arena.cpp:219-275`):
    // resurrect dead participants, stop combat, credit BG end-match bonus honor (0 in Arena),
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
            let is_alliance_race =
                matches!(player.unit().data().race, 1 | 3 | 4 | 7 | 11 | 22 | 25);
            let player_team = score.and_then(|s| s.team).unwrap_or(if is_alliance_race {
                BgTeamLikeCpp::Alliance
            } else {
                BgTeamLikeCpp::Horde
            });
            let is_winner = ended.winner == Some(player_team);
            if is_winner {
                winning_players.push(pg);
            }

            if !player.unit().is_alive() {
                let max_hp = player.unit().data().max_health.max(1);
                player.unit_mut().set_death_state(DeathState::Alive);
                player.unit_mut().set_health(max_hp);
            } else {
                player
                    .unit_mut()
                    .remove_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
            }

            let level = player.unit().data().level.clamp(1, u8::MAX as i32) as u8;
            if !is_arena {
                let bonus_honor = if is_winner {
                    ended.winner_bonus_honor
                } else {
                    ended.loser_bonus_honor
                };
                let _ = player.add_honor_xp_like_cpp(bonus_honor, level);
            }

            let race = i32::from(player.unit().data().race);
            let class = i32::from(player.unit().data().class_id);
            let sex = player.unit().data().sex as i8;
            player_meta.insert(pg, (race, class, sex, level));

            if let Some(cat) = catalog {
                let mut combined = AchievementCriteriaUpdateOutcomeLikeCpp::default();
                if is_arena {
                    if is_winner {
                        if is_rated_arena {
                            // `Arena.cpp:249`: evaluated with pre-match rating (min 1) before personal update.
                            let pre_rating = arena_resolution
                                .as_ref()
                                .and_then(|res| res.teams[player_team.index()].as_ref())
                                .and_then(|t| t.member_deltas.get(&pg))
                                .map_or(1u64, |d| u64::from(d.pre_match_rating).max(1));
                            let ranked_out = cat.evaluate_event_on_player_like_cpp(
                                player,
                                CriteriaTypeLikeCpp::WinAnyRankedArena,
                                0,
                                pre_rating,
                                CriteriaProgressModeLikeCpp::Highest,
                                is_alliance_race,
                                now_secs,
                            );
                            combined
                                .criteria_updated
                                .extend(ranked_out.criteria_updated);
                            combined
                                .achievements_earned
                                .extend(ranked_out.achievements_earned);
                        }
                        let win_arena_out = cat.evaluate_event_on_player_like_cpp(
                            player,
                            CriteriaTypeLikeCpp::WinArena,
                            map_asset,
                            1,
                            CriteriaProgressModeLikeCpp::Accumulate,
                            is_alliance_race,
                            now_secs,
                        );
                        combined
                            .criteria_updated
                            .extend(win_arena_out.criteria_updated);
                        combined
                            .achievements_earned
                            .extend(win_arena_out.achievements_earned);
                    }
                    // `ArenaTeam::FinishGame` (`ArenaTeam.cpp:608`): `EarnTeamArenaRating (38)`,
                    // and `ArenaTeam::MemberWon/Lost` (`ArenaTeam.cpp:448`): `EarnPersonalArenaRating (39)`.
                    if let Some(team_stats) = arena_resolution
                        .as_ref()
                        .and_then(|res| res.teams[player_team.index()].as_ref())
                    {
                        let rating_out = cat.evaluate_event_on_player_like_cpp(
                            player,
                            CriteriaTypeLikeCpp::EarnTeamArenaRating,
                            u32::from(team_stats.bracket_type),
                            u64::from(team_stats.postmatch_rating),
                            CriteriaProgressModeLikeCpp::Highest,
                            is_alliance_race,
                            now_secs,
                        );
                        combined
                            .criteria_updated
                            .extend(rating_out.criteria_updated);
                        combined
                            .achievements_earned
                            .extend(rating_out.achievements_earned);
                        if let Some(delta) = team_stats.member_deltas.get(&pg) {
                            let post_personal = (i32::from(delta.pre_match_rating)
                                + delta.rating_change)
                                .max(0) as u64;
                            let personal_out = cat.evaluate_event_on_player_like_cpp(
                                player,
                                CriteriaTypeLikeCpp::EarnPersonalArenaRating,
                                u32::from(team_stats.bracket_type),
                                post_personal,
                                CriteriaProgressModeLikeCpp::Highest,
                                is_alliance_race,
                                now_secs,
                            );
                            combined
                                .criteria_updated
                                .extend(personal_out.criteria_updated);
                            combined
                                .achievements_earned
                                .extend(personal_out.achievements_earned);
                        }
                    }
                } else if is_winner {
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
                    combined
                        .achievements_earned
                        .extend(win_out.achievements_earned);
                }

                // `Battleground::EndBattleground` (`Battleground.cpp:803`): all BG & Arena participants.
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
                if !combined.criteria_updated.is_empty() || !combined.achievements_earned.is_empty()
                {
                    awarded.push((pg, combined));
                }
            }
        }
    }

    // Build final `SMSG_PVP_LOG_DATA` (`0x2934`, `CONNECTION_TYPE_REALM` per `Opcodes.cpp:1922`).
    let ratings = arena_resolution.as_ref().and_then(|res| {
        let t0 = res.teams[0].as_ref()?;
        let t1 = res.teams[1].as_ref()?;
        Some(PvpMatchRatingData {
            prematch: [t0.prematch_rating as i32, t1.prematch_rating as i32],
            postmatch: [t0.postmatch_rating as i32, t1.postmatch_rating as i32],
            prematch_mmr: [t0.prematch_mmr as i32, t1.prematch_mmr as i32],
        })
    });

    let mut statistics = Vec::with_capacity(ended.players.len().max(active_participants.len()));
    let mut team_counts = [0i8; 2];
    for (&pg, score) in &ended.players {
        let faction = score.team.map_or(0u8, |t| t as u8);
        let slot = usize::from(faction.min(1));
        team_counts[slot] = team_counts[slot].saturating_add(1);
        let (race, class, sex, _level) = player_meta.get(&pg).copied().unwrap_or((1, 1, 0, 80));
        let member_delta = arena_resolution
            .as_ref()
            .and_then(|res| res.teams[slot].as_ref())
            .and_then(|team| team.member_deltas.get(&pg));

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
            honor: (!is_arena).then(|| score.to_pvp_match_honor_data_like_cpp()),
            pre_match_rating: member_delta.map(|d| u32::from(d.pre_match_rating)),
            rating_change: member_delta.map(|d| d.rating_change),
            pre_match_mmr: member_delta.map(|d| u32::from(d.pre_match_mmr)),
            mmr_change: member_delta.map(|d| d.mmr_change),
            post_match_mmr: member_delta.map(|d| u32::from(d.post_match_mmr)),
        });
    }

    let sound_bytes = ended.winner.map(|winner| {
        let sound_id = match winner {
            BgTeamLikeCpp::Alliance => BG_SOUND_ALLIANCE_WINS_LIKE_CPP as i32,
            BgTeamLikeCpp::Horde => BG_SOUND_HORDE_WINS_LIKE_CPP as i32,
        };
        PlaySound {
            sound_kit_id: sound_id,
            source_object_guid: ObjectGuid::EMPTY,
            broadcast_text_id: 0,
        }
        .to_bytes()
    });
    let log_bytes = PvpMatchStatisticsMessage {
        data: PvpMatchStatistics {
            ratings,
            statistics,
            player_count: team_counts,
        },
    }
    .to_bytes();

    // Queue victory sound (instance, skipped on Arena draw) + final scoreboard (realm)
    // to all online in-world occupants.
    for r in recipients {
        if r.is_in_world && r.map_id == ended.map_id && r.instance_id == ended.instance_id {
            if let Some(ref sound) = sound_bytes {
                deliveries.push(CreatureTextDeliveryLikeCpp {
                    recipient_guid: r.guid,
                    registration: r.registration,
                    packet_bytes: sound.clone(),
                    realm: false,
                });
            }
            deliveries.push(CreatureTextDeliveryLikeCpp {
                recipient_guid: r.guid,
                registration: r.registration,
                packet_bytes: log_bytes.clone(),
                realm: true,
            });
        }
    }

    // `ArenaTeam::NotifyStatsChanged` (`ArenaTeam.cpp:398-418`): send `SMSG_ARENA_TEAM_STATS`
    // (`0x2764`, `CONNECTION_TYPE_REALM`) to ALL online members of both rated teams.
    if let Some(ref res) = arena_resolution {
        for team_opt in &res.teams {
            let Some(team) = team_opt else {
                continue;
            };
            let stats_bytes = ArenaTeamStats {
                team_id: team.team_id,
                rating: team.postmatch_rating,
                week_games: team.week_games,
                week_wins: team.week_wins,
                season_games: team.season_games,
                season_wins: team.season_wins,
                rank: team.rank,
            }
            .to_bytes();
            for r in recipients {
                if team.all_member_guids.contains(&r.guid) {
                    deliveries.push(CreatureTextDeliveryLikeCpp {
                        recipient_guid: r.guid,
                        registration: r.registration,
                        packet_bytes: stats_bytes.clone(),
                        realm: true,
                    });
                }
            }
        }
    }

    // Deliver player + guild achievement updates outside locks.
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
        if is_rated_arena {
            push_guild_criteria_event_deliveries_like_cpp(
                cat,
                config.guild_registry.as_deref(),
                global_guild_achievement_registry_like_cpp(),
                recipients,
                &winning_players,
                CriteriaTypeLikeCpp::WinAnyRankedArena,
                0,
                now_secs,
                deliveries,
            );
        } else if !is_arena {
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
}
