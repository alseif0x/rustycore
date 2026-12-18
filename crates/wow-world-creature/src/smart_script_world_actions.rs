// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.19 SmartAI world-level & player-facing action executors
//! (`SmartScript.cpp`, L7 / #48):
//! - `SummonCreature` (`SMART_ACTION_SUMMON_CREATURE = 12`): spawns temporary
//!   `Creature` on the canonical `Map`, configures faction/home/despawn timer,
//!   engages invoker when `attack_invoker` is set, and triggers `JustSummoned`.
//! - Non-self `KillUnit` (`SMART_ACTION_KILL_UNIT = 37`): kills targeted
//!   creature(s) on the canonical `Map`.
//! - `SetInCombatWithZone` (`SMART_ACTION_SET_IN_COMBAT_WITH_ZONE = 98`): adds
//!   all in-world players on the same `(map_id, instance_id)` to threat/combat.
//! - `CallAreaExploredOrEventHappens` (`15`/`26`), `FailQuest` (`6`), and
//!   `CallKilledMonster` (`33`): mutates canonical `Player` quest state on the
//!   map and queues `QuestUpdateComplete`, `QuestGiverQuestFailed`, or
//!   `QuestUpdateAddCreditSimple` deliveries.
//! - `execute_smart_pending_casts_like_cpp`: resolves and executes queued
//!   `SmartScriptPendingCastLikeCpp` spells against canonical map entities.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};

use wow_ai::{SmartActionOutput, SmartEventType, SmartTargetSpec};
use wow_core::{ObjectGuid, Position};
use wow_data::SpellStore;
use wow_data::spell::spell_effect_types;
use wow_entities::{Creature, MapObjectRecord};
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::quest::{
    QuestGiverQuestFailed, QuestUpdateAddCreditSimple, QuestUpdateComplete,
};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_runtime::{
    CreatureSummonTemplateCatalogsLikeCpp, CreatureTextCatalogsLikeCpp, CreatureTextDeliveryLikeCpp,
};
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptPendingCastLikeCpp,
    SmartScriptTickSummaryLikeCpp, apply_smart_action_to_creature, build_event_context,
};

/// C++ `QUEST_STATUS_COMPLETE` (`QuestDef.h`).
const QUEST_STATUS_COMPLETE_LIKE_CPP: u8 = 1;
/// C++ `QUEST_STATUS_INCOMPLETE` (`QuestDef.h`).
const QUEST_STATUS_INCOMPLETE_LIKE_CPP: u8 = 3;
/// C++ `QUEST_STATUS_FAILED` (`QuestDef.h`).
const QUEST_STATUS_FAILED_LIKE_CPP: u8 = 5;
/// C++ `QUEST_STATE_COMPLETE` (`QuestDef.h`).
const QUEST_STATE_COMPLETE_LIKE_CPP: u32 = 0x0001;
/// C++ `QUEST_STATE_FAIL` (`QuestDef.h`).
const QUEST_STATE_FAIL_LIKE_CPP: u32 = 0x0002;
/// C++ `QUEST_OBJECTIVE_MONSTER` (`QuestDef.h`).
const QUEST_OBJECTIVE_MONSTER_LIKE_CPP: u8 = 0;

/// Non-colliding counter range for runtime SmartAI temporary summons.
static SMART_SUMMON_COUNTER: AtomicI64 = AtomicI64::new(0x4000_0000);

fn next_smart_summon_low_guid() -> i64 {
    SMART_SUMMON_COUNTER.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn is_nonzero_position(pos: Position) -> bool {
    pos.x != 0.0 || pos.y != 0.0 || pos.z != 0.0
}

pub(crate) fn resolve_player_targets(
    target: &SmartTargetSpec,
    map_id: u16,
    instance_id: u32,
    include_all_on_map: bool,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
) -> Vec<ObjectGuid> {
    let mut targets = Vec::new();
    if include_all_on_map {
        for r in recipients {
            if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                targets.push(r.guid);
            }
        }
    } else {
        if let Some(inv) = target.invoker
            && inv.is_player()
        {
            targets.push(inv);
        }
        for &g in &target.stored {
            if g.is_player() && !targets.contains(&g) {
                targets.push(g);
            }
        }
    }
    targets
}

pub(crate) fn push_packet_to_player(
    player_guid: ObjectGuid,
    packet_bytes: Vec<u8>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    if let Some(r) = recipients.iter().find(|r| r.guid == player_guid && r.is_in_world) {
        deliveries.push(CreatureTextDeliveryLikeCpp {
            registration: r.registration,
            recipient_guid: r.guid,
            packet_bytes,
        });
    }
}

struct DeterministicSummonRandomLikeCpp(u64);

impl DeterministicSummonRandomLikeCpp {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl wow_data::CreatureModelSelectionRandomLikeCpp for DeterministicSummonRandomLikeCpp {
    fn weighted_model_roll_like_cpp(&mut self, total_weight: f32) -> f32 {
        if total_weight <= 0.0 || !total_weight.is_finite() {
            return 0.0;
        }
        let unit = ((self.next_u64() >> 40) as f32) / ((1_u32 << 24) as f32);
        (unit * total_weight).clamp(0.0, total_weight)
    }

    fn other_gender_roll_zero_like_cpp(&mut self) -> bool {
        (self.next_u64() & 1) == 0
    }
}

fn apply_creature_summon_template_like_cpp(
    summon: &mut Creature,
    entry: u32,
    difficulty_id: u8,
    summoner_faction: u32,
    seed: u64,
    catalogs: &CreatureSummonTemplateCatalogsLikeCpp,
) -> bool {
    let Some(template) = catalogs.template_store.get(entry) else {
        return false;
    };
    let mut rng = DeterministicSummonRandomLikeCpp(seed);
    let faction = if template.faction != 0 { template.faction } else { summoner_faction };
    if faction != 0 {
        summon.set_faction(faction);
    }
    let difficulty = catalogs.difficulty_store.get_like_cpp(template.entry, difficulty_id);
    let level = if difficulty.min_level >= difficulty.max_level {
        difficulty.min_level
    } else {
        let span = u64::from(difficulty.max_level - difficulty.min_level) + 1;
        difficulty.min_level + (rng.next_u64() % span) as u8
    };
    summon.unit_mut().set_level(level);
    summon.unit_mut().set_class(template.unit_class);
    if template.scale > 0.0 {
        summon.unit_mut().world_mut().object_mut().set_scale(template.scale);
    }
    let base_stats = catalogs.base_stats_store.get_like_cpp(level, template.unit_class);
    let health_rate = catalogs.health_rates.modifier_for_classification_like_cpp(template.classification);
    let scaled_hp = u64::from((base_stats.generate_health_like_cpp(difficulty) as f32 * health_rate) as u32);
    let final_hp = if scaled_hp > 0 { scaled_hp } else { 1000 };
    summon.unit_mut().set_max_health(final_hp);
    summon.unit_mut().set_health(final_hp);
    if let Some(model) = template.choose_display_model_like_cpp(&catalogs.model_info_store, None, &mut rng) {
        let dims = catalogs.model_info_store.get(model.creature_display_id).map(|m| {
            wow_entities::CreatureModelDimensions {
                bounding_radius: m.bounding_radius,
                combat_reach: m.combat_reach,
            }
        });
        summon.set_display_id(model.creature_display_id, true, dims);
    }
    use wow_constants::unit::{
        UNIT_FLAGS_ALLOWED_LIKE_CPP, UNIT_FLAGS2_ALLOWED_LIKE_CPP, UNIT_FLAGS3_ALLOWED_LIKE_CPP,
        UnitFlags, UnitFlags2, UnitFlags3,
    };
    summon.unit_mut().set_unit_flags_like_cpp(UnitFlags::from_bits_truncate(template.unit_flags & UNIT_FLAGS_ALLOWED_LIKE_CPP));
    summon.unit_mut().set_unit_flags2_like_cpp(UnitFlags2::from_bits_truncate(template.unit_flags2 & UNIT_FLAGS2_ALLOWED_LIKE_CPP));
    summon.unit_mut().set_unit_flags3_like_cpp(UnitFlags3::from_bits_truncate(template.unit_flags3 & UNIT_FLAGS3_ALLOWED_LIKE_CPP));
    summon.set_regenerate_health(template.regen_health);
    true
}

/// Spawn a temporary creature on the canonical `Map` owned by `summoner_guid`.
/// Shared by `SMART_ACTION_SUMMON_CREATURE` (`SmartScript.cpp:12`) and boss encounter
/// `SummonCreature` dispatch (`L15`).
///
/// When `summon_templates` contains `entry`, applies `CreatureTemplate` faction (falling back to
/// non-zero `summoner_faction` when `0`), deterministic level in `min..=max`, difficulty/class
/// base-stats health scaled by `health_rates` (falling back to `1000` HP when `0`), display model
/// and dimensions via `choose_display_model_like_cpp`, class, scale, allowed unit flags, and
/// `regen_health`. Otherwise falls back to non-zero `summoner_faction` and `1000` HP.
/// Does not emit `UpdateObject` create packets; schedules `forced_despawn_runtime` if `duration_ms > 0`.
#[allow(clippy::too_many_arguments)]
pub fn summon_temporary_creature_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    summoner_guid: ObjectGuid,
    entry: u32,
    position: Option<Position>,
    duration_ms: u32,
    attack_invoker: bool,
    invoker: Option<ObjectGuid>,
    summon_templates: Option<&CreatureSummonTemplateCatalogsLikeCpp>,
) -> Option<ObjectGuid> {
    if entry == 0 {
        return None;
    }
    let map_entry = map_guard.find_map_mut(u32::from(map_id), instance_id)?;
    let difficulty_id = map_entry.difficulty();
    let (summoner_pos, summoner_faction, summoner_victim) = map_entry
        .map()
        .get_typed_creature(summoner_guid)
        .map(|c| (c.position(), c.faction(), c.unit().attacking()))?;
    let spawn_pos = position.unwrap_or(summoner_pos);
    let low_guid = next_smart_summon_low_guid();
    let summon_guid =
        ObjectGuid::create_creature_like_cpp(summoner_guid.realm_id(), map_id, entry, low_guid);

    let mut summon = Creature::new(false);
    summon.unit_mut().world_mut().object_mut().create(summon_guid);
    summon.unit_mut().world_mut().object_mut().set_entry(entry);
    summon
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .ok()?;
    summon.unit_mut().world_mut().relocate(spawn_pos);
    summon.set_ai_home_position(spawn_pos);
    let seed = (low_guid as u64) ^ (u64::from(entry) << 32) ^ (u64::from(map_id) << 48);
    if !summon_templates.is_some_and(|cats| {
        apply_creature_summon_template_like_cpp(
            &mut summon,
            entry,
            difficulty_id,
            summoner_faction,
            seed,
            cats,
        )
    }) {
        if summoner_faction != 0 {
            summon.set_faction(summoner_faction);
        }
        summon.unit_mut().set_max_health(1000);
        summon.unit_mut().set_health(1000);
    }
    if duration_ms > 0 {
        let _ = summon.forced_despawn_runtime(duration_ms, 0, unix_now());
    }
    if attack_invoker
        && let Some(victim) = invoker.or(summoner_victim)
    {
        let combat = &mut summon.unit_mut().subsystems_mut().combat;
        let _ = combat.set_in_combat_with(victim, false, false);
        combat.add_threat(victim, 1.0);
        summon.unit_mut().set_attacking(Some(victim));
    }
    let record = MapObjectRecord::new_creature(summon).ok()?;
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(record)
        .ok()?;
    Some(summon_guid)
}

/// Execute world/map-level SmartAI actions that span multiple creatures or
/// canonical `Player` quest state. Unhandled actions are returned as `Some(action)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_world_smart_action_like_cpp(
    map_guard: &mut MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    action: SmartActionOutput,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    creature_names: Option<&HashMap<u32, String>>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> Option<SmartActionOutput> {
    let store = catalogs.smart_scripts.as_ref();
    match action {
        SmartActionOutput::SummonCreature {
            entry,
            duration_ms,
            attack_invoker,
            target,
            ..
        } => {
            let Some(summon_guid) = summon_temporary_creature_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                entry,
                is_nonzero_position(target.position).then_some(target.position),
                duration_ms,
                attack_invoker,
                target.invoker,
                catalogs.summon_templates.as_ref(),
            ) else {
                return None;
            };
            summary.state_mutations += 1;

            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let diff_id = map_entry.difficulty() as u32;
            let Some((summoner_entry, summoner_spawn)) = map_entry
                .map()
                .get_typed_creature(guid)
                .map(|c| (c.entry(), c.spawn_id()))
            else {
                return None;
            };

            // Fire SMART_EVENT_SUMMONED_UNIT on the summoner.
            let _ = map_entry.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                if let Some((rt, _)) = state.ensure_runtime(
                    (map_id, instance_id, guid),
                    summoner_entry,
                    summoner_spawn,
                    store,
                ) {
                    let ctx = build_event_context(creature, Some(summon_guid), entry, 0, diff_id);
                    let chained =
                        rt.process_events_for(SmartEventType::SummonedUnit, &ctx, Some(store));
                    summary.events_processed += 1;
                    for next in chained {
                        apply_smart_action_to_creature(
                            creature,
                            map_id,
                            instance_id,
                            guid,
                            next,
                            catalogs,
                            recipients,
                            creature_names,
                            deliveries,
                            summary,
                        );
                    }
                }
            });
            None
        }
        SmartActionOutput::KillUnit { target } => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let mut targets = target.stored;
            if targets.is_empty()
                && let Some(inv) = target.invoker
            {
                targets.push(inv);
            }
            for target_guid in targets {
                if !target_guid.is_creature() {
                    continue;
                }
                let _ = map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(target_guid, |victim| {
                        if victim.is_alive() {
                            victim.unit_mut().set_health(0);
                            victim.combat_stop();
                            summary.state_mutations += 1;
                        }
                    });
            }
            None
        }
        SmartActionOutput::SetInCombatWithZone => {
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let _ = map_entry.map_mut().with_creature_mut_like_cpp(guid, |creature| {
                if !creature.is_alive() {
                    return;
                }
                let mut added = false;
                for r in recipients {
                    if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                        let combat = &mut creature.unit_mut().subsystems_mut().combat;
                        let _ = combat.set_in_combat_with(r.guid, false, false);
                        combat.add_threat(r.guid, 1.0);
                        added = true;
                    }
                }
                if added {
                    summary.state_mutations += 1;
                }
            });
            None
        }
        SmartActionOutput::CallAreaExploredOrEventHappens {
            quest_id,
            group,
            target,
        } => {
            if quest_id == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, group, recipients);
            for player_guid in players {
                let completed = map_entry
                    .map_mut()
                    .get_typed_player_mut(player_guid)
                    .is_some_and(|player| {
                        let Some(record) = player
                            .gameplay_state_mut()
                            .quests
                            .status_mut_like_cpp(quest_id)
                        else {
                            return false;
                        };
                        if record.status != QUEST_STATUS_INCOMPLETE_LIKE_CPP {
                            return false;
                        }
                        record.explored = true;
                        let should_complete = record.objective_counts.is_empty();
                        if should_complete {
                            record.status = QUEST_STATUS_COMPLETE_LIKE_CPP;
                            if let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
                                let _ = player
                                    .set_quest_slot_state_like_cpp(slot, QUEST_STATE_COMPLETE_LIKE_CPP);
                            }
                        }
                        true
                    });
                if completed {
                    summary.state_mutations += 1;
                    push_packet_to_player(
                        player_guid,
                        QuestUpdateComplete { quest_id }.to_bytes(),
                        recipients,
                        deliveries,
                    );
                }
            }
            None
        }
        SmartActionOutput::FailQuest { quest_id, target } => {
            if quest_id == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            for player_guid in players {
                let failed = map_entry
                    .map_mut()
                    .get_typed_player_mut(player_guid)
                    .is_some_and(|player| {
                        let Some(record) = player
                            .gameplay_state_mut()
                            .quests
                            .status_mut_like_cpp(quest_id)
                        else {
                            return false;
                        };
                        if record.status != QUEST_STATUS_INCOMPLETE_LIKE_CPP {
                            return false;
                        }
                        record.status = QUEST_STATUS_FAILED_LIKE_CPP;
                        if let Some(slot) = player.find_quest_slot_like_cpp(quest_id) {
                            let _ =
                                player.set_quest_slot_state_like_cpp(slot, QUEST_STATE_FAIL_LIKE_CPP);
                        }
                        true
                    });
                if failed {
                    summary.state_mutations += 1;
                    push_packet_to_player(
                        player_guid,
                        QuestGiverQuestFailed {
                            quest_id,
                            reason: 0,
                        }
                        .to_bytes(),
                        recipients,
                        deliveries,
                    );
                }
            }
            None
        }
        SmartActionOutput::CallKilledMonster {
            creature_entry,
            target,
        } => {
            if creature_entry == 0 {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let players = resolve_player_targets(&target, map_id, instance_id, false, recipients);
            for player_guid in players {
                let active_quests: Vec<u32> = map_entry
                    .map()
                    .get_typed_player(player_guid)
                    .map(|player| {
                        player
                            .gameplay_state()
                            .quests
                            .objective_counts_by_quest_like_cpp()
                            .iter()
                            .filter_map(|(qid, _)| {
                                player
                                    .gameplay_state()
                                    .quests
                                    .status_like_cpp(*qid)
                                    .filter(|s| s.status == QUEST_STATUS_INCOMPLETE_LIKE_CPP)
                                    .map(|_| *qid)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for quest_id in active_quests {
                    summary.state_mutations += 1;
                    push_packet_to_player(
                        player_guid,
                        QuestUpdateAddCreditSimple {
                            quest_id,
                            object_id: creature_entry as i32,
                            objective_type: QUEST_OBJECTIVE_MONSTER_LIKE_CPP,
                        }
                        .to_bytes(),
                        recipients,
                        deliveries,
                    );
                }
            }
            None
        }
        SmartActionOutput::SendTargetToTarget { id, target } => {
            let Some(cloned) = state
                .get(map_id, instance_id, guid)
                .and_then(|rt| rt.stored_targets_opt(id))
                .map(ToOwned::to_owned)
            else {
                return None;
            };
            let targets =
                crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
                    guid, map_id, instance_id, &target, recipients,
                );
            for target_guid in targets {
                if !target_guid.is_creature() {
                    continue;
                }
                if let Some(rt) = state.get_mut(map_id, instance_id, target_guid) {
                    rt.set_stored_targets(id, cloned.clone());
                    summary.state_mutations += 1;
                } else if let Some((entry, spawn_id)) = map_guard
                    .find_map(u32::from(map_id), instance_id)
                    .and_then(|m| m.map().get_typed_creature(target_guid))
                    .map(|c| (c.entry(), c.spawn_id()))
                    && let Some((rt, _)) = state.ensure_runtime(
                        (map_id, instance_id, target_guid),
                        entry,
                        spawn_id,
                        store,
                    )
                {
                    rt.set_stored_targets(id, cloned.clone());
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::MoveOffset {
            point_id,
            offset,
            while_charmed,
            target,
        } => {
            let targets =
                crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
                    guid, map_id, instance_id, &target, recipients,
                );
            let moves: Vec<(ObjectGuid, Position)> = map_guard
                .find_map(u32::from(map_id), instance_id)
                .map(|map_entry| {
                    targets
                        .into_iter()
                        .filter(|g| g.is_creature())
                        .filter_map(|target_guid| {
                            let c = map_entry.map().get_typed_creature(target_guid)?;
                            if !while_charmed && c.unit().subsystems().control.is_charmed() {
                                return None;
                            }
                            let pos = c.position();
                            let o = f64::from(pos.orientation);
                            let tx = f64::from(offset[0]);
                            let ty = f64::from(offset[1]);
                            // C++ SmartScript.cpp:1199-1201: target_x is lateral, target_y is forward.
                            let x = (f64::from(pos.x)
                                + (o - std::f64::consts::FRAC_PI_2).cos() * tx
                                + o.cos() * ty) as f32;
                            let y = (f64::from(pos.y)
                                + (o - std::f64::consts::FRAC_PI_2).sin() * tx
                                + o.sin() * ty) as f32;
                            Some((target_guid, Position::new(x, y, pos.z + offset[2], pos.orientation)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            for (target_guid, dest) in moves {
                let _ = crate::smart_script_actions::relocate_creature_and_fire_movement_inform_like_cpp(
                    map_guard,
                    state,
                    map_id,
                    instance_id,
                    target_guid,
                    dest,
                    point_id,
                    catalogs,
                    recipients,
                    creature_names,
                    deliveries,
                    summary,
                );
            }
            None
        }
        SmartActionOutput::SetRangedMovement {
            distance,
            angle_deg,
            target,
        } => {
            if state.get(map_id, instance_id, guid).is_none() {
                return None;
            }
            let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
                return None;
            };
            let range = wow_movement::ChaseRange::new(distance as f32);
            let angle = wow_movement::ChaseAngle::new(
                (angle_deg as f32) / 180.0 * std::f32::consts::PI,
            );
            for target_guid in
                crate::smart_script_go_and_world_actions::resolve_unit_targets_like_cpp(
                    guid, map_id, instance_id, &target, recipients,
                )
            {
                if !target_guid.is_creature()
                    || !state
                        .get(map_id, instance_id, target_guid)
                        .is_some_and(|rt| rt.allow_combat_movement())
                {
                    continue;
                }
                if map_entry
                    .map_mut()
                    .with_creature_mut_like_cpp(target_guid, |creature| {
                        let Some(victim) = creature.unit().attacking() else {
                            return false;
                        };
                        let mut chase = wow_movement::ChaseMovementGenerator::new(
                            victim,
                            Some(range),
                            Some(angle),
                        );
                        chase.initialize_like_cpp();
                        let rt = creature.runtime_like_cpp_mut();
                        rt.active_chase_generator = Some(chase);
                        rt.active_chase_path_poly_refs.clear();
                        rt.runtime_motion_master.remove_kind(
                            wow_movement::MovementGeneratorType::Chase,
                            wow_movement::MovementSlot::Active,
                        );
                        rt.runtime_motion_master.add(
                            Box::new(wow_movement::ChaseMovementGenerator::new(
                                victim,
                                Some(range),
                                Some(angle),
                            )),
                            wow_movement::MovementSlot::Active,
                        );
                        rt.runtime_chase_target = Some(victim);
                        creature
                            .unit_mut()
                            .subsystems_mut()
                            .motion
                            .move_chase_like_cpp(victim);
                        true
                    })
                    .unwrap_or(false)
                {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::Equip {
            entry,
            mask,
            slots,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_equip_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                entry,
                mask,
                slots,
                &target,
                catalogs.equipment_store.as_deref(),
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::LoadEquipment { id, force, target } => {
            crate::smart_script_world_effects::apply_smart_load_equipment_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                id,
                force,
                &target,
                catalogs.equipment_store.as_deref(),
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::SetIngamePhaseId {
            phase_id,
            apply,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_phase_id_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                phase_id,
                apply,
                &target,
                catalogs.phase_store.as_deref(),
                recipients,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::SetIngamePhaseGroup {
            phase_group_id,
            apply,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_phase_group_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                phase_group_id,
                apply,
                &target,
                catalogs.phase_store.as_deref(),
                catalogs.phase_group_store.as_deref(),
                recipients,
                deliveries,
                summary,
            );
            None
        }
        SmartActionOutput::StartClosestWaypoint { path_ids, target } => {
            crate::smart_script_world_effects::apply_smart_start_closest_waypoint_like_cpp(
                map_guard,
                state,
                map_id,
                instance_id,
                guid,
                path_ids,
                &target,
                catalogs.waypoint_paths.as_deref(),
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::CrossCast {
            spell_id,
            cast_flags,
            caster_target,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_cross_cast_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                spell_id,
                cast_flags,
                &caster_target,
                &target,
                recipients,
                summary,
            );
            None
        }
        SmartActionOutput::TriggerGameEvent {
            event_id,
            use_sai_target_as_source,
            target,
        } => {
            crate::smart_script_world_effects::apply_smart_trigger_game_event_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                event_id,
                use_sai_target_as_source,
                &target,
                recipients,
                summary,
            );
            None
        }
        other => crate::smart_script_go_and_world_actions::execute_go_and_player_smart_action_like_cpp(
            map_guard,
            map_id,
            instance_id,
            guid,
            other,
            recipients,
            catalogs.listen_range_yell,
            deliveries,
            summary,
        ),
    }
}

/// Outcome of executing one `SmartScriptPendingCastLikeCpp` entry on the canonical map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartScriptExecutedCastLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub spell_id: u32,
    pub damage_applied: u32,
    pub heal_applied: u32,
}

/// Execute queued `SmartScriptPendingCastLikeCpp` spells against canonical map
/// creatures/players using `SpellStore` base effects (`SPELL_EFFECT_SCHOOL_DAMAGE`
/// / `SPELL_EFFECT_HEAL`).
pub fn execute_smart_pending_casts_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
) -> Vec<SmartScriptExecutedCastLikeCpp> {
    let mut executed = Vec::new();
    for cast in pending_casts {
        if cast.spell_id == 0 {
            continue;
        }
        let Some(map_entry) = map_guard.find_map_mut(u32::from(cast.map_id), cast.instance_id)
        else {
            continue;
        };
        let Some((caster_alive, current_victim)) = map_entry
            .map()
            .get_typed_creature(cast.caster_guid)
            .map(|c| (c.is_alive(), c.unit().attacking()))
        else {
            continue;
        };
        if !caster_alive {
            continue;
        }
        let target_guid = if cast.self_cast {
            cast.caster_guid
        } else if cast.invoker_cast {
            cast.invoker_guid.or(current_victim).unwrap_or(cast.caster_guid)
        } else {
            current_victim.or(cast.invoker_guid).unwrap_or(cast.caster_guid)
        };

        let (mut damage_amt, mut heal_amt) = (0u32, 0u32);
        if let Some(info) = spell_store.and_then(|s| s.get(cast.spell_id as i32)) {
            for eff in info.effects() {
                match eff.effect {
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                        if let Ok(dmg) = u32::try_from(eff.effect_base_points) {
                            damage_amt = damage_amt.saturating_add(dmg);
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_HEAL
                    | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                        if let Ok(heal) = u32::try_from(eff.effect_base_points) {
                            heal_amt = heal_amt.saturating_add(heal);
                        }
                    }
                    _ => {}
                }
            }
        }

        let mut damage_applied = 0u32;
        let mut heal_applied = 0u32;
        if target_guid.is_creature() {
            let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(target_guid, |target| {
                    if !target.is_alive() {
                        return;
                    }
                    if damage_amt > 0 {
                        let cur = target.current_health();
                        let next = cur.saturating_sub(u64::from(damage_amt));
                        damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                        target.unit_mut().set_health(next);
                        if next == 0 {
                            target.combat_stop();
                        }
                    }
                    if heal_amt > 0 && target.is_alive() {
                        let cur = target.current_health();
                        let max_hp = target.max_health();
                        let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                        heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                        target.unit_mut().set_health(next);
                    }
                });
        } else if target_guid.is_player()
            && let Some(player) = map_entry.map_mut().get_typed_player_mut(target_guid)
            && player.unit().is_alive()
        {
            if damage_amt > 0 {
                let cur = player.unit().data().health;
                let next = cur.saturating_sub(u64::from(damage_amt));
                damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
            }
            if heal_amt > 0 && player.unit().is_alive() {
                let cur = player.unit().data().health;
                let max_hp = player.unit().data().max_health;
                let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
            }
        }

        executed.push(SmartScriptExecutedCastLikeCpp {
            map_id: cast.map_id,
            instance_id: cast.instance_id,
            caster_guid: cast.caster_guid,
            target_guid,
            spell_id: cast.spell_id,
            damage_applied,
            heal_applied,
        });
    }
    executed
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_world_actions.rs"]
mod tests;
