// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure SmartAI event timer initialization, phase/difficulty matching, and
//! per-event condition evaluation (`SmartScript::ProcessEvent`).

use rand::rngs::StdRng;
use wow_core::ObjectGuid;

use super::action_output::SmartEventContext;
use super::engine::roll_range;
use super::types::{SmartEventType, SmartScriptHolder};

pub(super) fn initial_timer_ms(holder: &SmartScriptHolder, rng: &mut StdRng) -> u32 {
    match holder.event() {
        Some(SmartEventType::UpdateIc | SmartEventType::UpdateOoc | SmartEventType::Update) => {
            roll_range(rng, holder.event_params[0], holder.event_params[1])
        }
        // C++ `SmartScript::InitTimer` (`SmartScript.cpp:3598-3601`).
        Some(SmartEventType::DistanceCreature | SmartEventType::DistanceGameObject) => {
            holder.event_params[3]
        }
        _ => 0,
    }
}

pub(super) enum PollingEvalResult {
    Skip,
    MissBackoff {
        min_ms: u32,
        max_ms: u32,
    },
    Matched {
        override_invoker: Option<ObjectGuid>,
    },
}

fn aura_stack_count(stacks: &[(u32, u32)], fallback_ids: &[u32], spell_id: u32) -> u32 {
    if !stacks.is_empty() {
        stacks
            .iter()
            .filter(|(id, _)| *id == spell_id)
            .map(|(_, count)| *count)
            .fold(0u32, u32::saturating_add)
    } else {
        fallback_ids.iter().filter(|&&id| id == spell_id).count() as u32
    }
}

/// Evaluate C++ 3.4.3 polling SmartAI events (`SmartScript.cpp:3029-3136, 3455-3560`).
pub(super) fn evaluate_polling_event_like_cpp(
    ev_type: SmartEventType,
    holder: &SmartScriptHolder,
    ctx: &SmartEventContext,
) -> PollingEvalResult {
    let p = holder.event_params;
    match ev_type {
        SmartEventType::UpdateIc | SmartEventType::UpdateOoc | SmartEventType::Update => {
            PollingEvalResult::Matched {
                override_invoker: None,
            }
        }
        SmartEventType::HealthPct => {
            if ctx.health_pct.is_some_and(|hp| hp >= p[0] && hp <= p[1]) {
                PollingEvalResult::Matched {
                    override_invoker: None,
                }
            } else {
                PollingEvalResult::Skip
            }
        }
        SmartEventType::ManaPct => {
            if ctx.mana_pct.is_some_and(|mp| mp >= p[0] && mp <= p[1]) {
                PollingEvalResult::Matched {
                    override_invoker: None,
                }
            } else {
                PollingEvalResult::Skip
            }
        }
        SmartEventType::Range => {
            if ctx.invoker.is_none() {
                return PollingEvalResult::Skip;
            }
            if ctx
                .distance
                .is_some_and(|d| d >= p[0] as f32 && d <= p[1] as f32)
            {
                PollingEvalResult::Matched {
                    override_invoker: ctx.invoker,
                }
            } else {
                // C++ `SmartScript.cpp:3069-3070`: predictable 500ms backoff on range miss.
                PollingEvalResult::MissBackoff {
                    min_ms: 500,
                    max_ms: 500,
                }
            }
        }
        SmartEventType::HasAura => {
            let count = aura_stack_count(&ctx.active_aura_stacks, &ctx.active_auras, p[0]);
            if (p[1] == 0 && count == 0) || (p[1] > 0 && count >= p[1]) {
                PollingEvalResult::Matched {
                    override_invoker: None,
                }
            } else {
                PollingEvalResult::Skip
            }
        }
        SmartEventType::VictimCasting => {
            let (Some(victim), Some(casting_spell_id)) = (ctx.invoker, ctx.target_casting_spell_id)
            else {
                return PollingEvalResult::Skip;
            };
            if p[2] > 0 && casting_spell_id != p[2] {
                return PollingEvalResult::Skip;
            }
            PollingEvalResult::Matched {
                override_invoker: Some(victim),
            }
        }
        SmartEventType::TargetBuffed => {
            let Some(victim) = ctx.invoker else {
                return PollingEvalResult::Skip;
            };
            let count = aura_stack_count(&ctx.target_aura_stacks, &[], p[0]);
            if count >= p[1] {
                PollingEvalResult::Matched {
                    override_invoker: Some(victim),
                }
            } else {
                PollingEvalResult::Skip
            }
        }
        SmartEventType::FriendlyHealthPct => {
            let radius = p[4] as f32;
            let best = ctx
                .nearby_friendly_units
                .iter()
                .filter(|u| {
                    u.in_combat
                        && (radius <= 0.0 || u.distance <= radius)
                        && u.health_pct >= p[0]
                        && u.health_pct <= p[1]
                })
                .min_by_key(|u| u.health_pct);
            match best {
                Some(unit) => PollingEvalResult::Matched {
                    override_invoker: Some(unit.guid),
                },
                None => PollingEvalResult::Skip,
            }
        }
        SmartEventType::FriendlyIsCc => {
            let radius = p[0] as f32;
            let matched = ctx
                .nearby_friendly_units
                .iter()
                .find(|u| u.in_combat && u.is_cc && (radius <= 0.0 || u.distance <= radius));
            match matched {
                Some(unit) => PollingEvalResult::Matched {
                    override_invoker: Some(unit.guid),
                },
                // C++ `SmartScript.cpp:3101`: 1000..3000ms backoff when no friendly is CC'd.
                None => PollingEvalResult::MissBackoff {
                    min_ms: 1_000,
                    max_ms: 3_000,
                },
            }
        }
        SmartEventType::FriendlyMissingBuff => {
            let spell_id = p[0];
            let radius = p[1] as f32;
            let matched = ctx.nearby_friendly_units.iter().find(|u| {
                (radius <= 0.0 || u.distance <= radius) && !u.active_auras.contains(&spell_id)
            });
            match matched {
                Some(unit) => PollingEvalResult::Matched {
                    override_invoker: Some(unit.guid),
                },
                None => PollingEvalResult::Skip,
            }
        }
        SmartEventType::DistanceCreature => {
            let target_spawn = u64::from(p[0]);
            let target_entry = p[1];
            let max_dist = p[2] as f32;
            let matched = ctx.nearby_creatures.iter().find(|c| {
                c.distance <= max_dist
                    && if target_spawn != 0 {
                        c.spawn_id == target_spawn
                    } else {
                        target_entry != 0 && c.entry == target_entry
                    }
            });
            match matched {
                Some(c) => PollingEvalResult::Matched {
                    override_invoker: Some(c.guid),
                },
                None => PollingEvalResult::Skip,
            }
        }
        SmartEventType::DistanceGameObject => {
            let target_spawn = u64::from(p[0]);
            let target_entry = p[1];
            let max_dist = p[2] as f32;
            let matched = ctx.nearby_gameobjects.iter().find(|g| {
                g.distance <= max_dist
                    && if target_spawn != 0 {
                        g.spawn_id == target_spawn
                    } else {
                        target_entry != 0 && g.entry == target_entry
                    }
            });
            match matched {
                Some(g) => PollingEvalResult::Matched {
                    override_invoker: Some(g.guid),
                },
                None => PollingEvalResult::Skip,
            }
        }
        _ => PollingEvalResult::Skip,
    }
}

pub(super) fn phase_matches(current_phase: u32, phase_mask: u32) -> bool {
    if phase_mask == 0 {
        return true;
    }
    if current_phase == 0 || current_phase > 12 {
        return false;
    }
    (phase_mask & (1u32 << (current_phase - 1))) != 0
}

pub(super) fn difficulty_matches(holder: &SmartScriptHolder, difficulty_id: u32) -> bool {
    holder.difficulties.is_empty() || holder.difficulties.contains(&difficulty_id)
}

pub(super) fn event_condition_matches(
    event_type: SmartEventType,
    holder: &SmartScriptHolder,
    ctx: &SmartEventContext,
) -> bool {
    let p = holder.event_params;
    match event_type {
        SmartEventType::SpellHit | SmartEventType::SpellHitTarget => {
            ctx.var0 != 0
                && (p[0] == 0 || p[0] == ctx.var0)
                && (p[1] == 0 || (p[1] & ctx.var1) != 0)
        }
        SmartEventType::Kill => {
            // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3205-3212`):
            // requires victim unit, enforces `playerOnly` (`p[2]`) and `creature` entry (`p[3]`).
            if ctx.invoker.is_none() {
                return false;
            }
            if p[2] != 0 && !ctx.is_player_invoker {
                return false;
            }
            p[3] == 0 || (!ctx.is_player_invoker && p[3] == ctx.var0)
        }
        SmartEventType::AcceptedQuest | SmartEventType::RewardQuest => {
            p[0] == 0 || p[0] == ctx.var0
        }
        // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3175-3197`):
        // `filter == 1` skips `OnReportUse` (`var0 != 0`), `filter == 2` skips
        // `OnGossipHello` (`var0 == 0`), `0` or any other value always runs.
        SmartEventType::GossipHello => match p[0] {
            1 => ctx.var0 == 0,
            2 => ctx.var0 != 0,
            _ => true,
        },
        // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3198-3204`):
        // exact `e.event.emote.emote == var0` match.
        SmartEventType::ReceiveEmote => p[0] == ctx.var0,
        SmartEventType::SummonedUnit
        | SmartEventType::SummonDespawned
        | SmartEventType::SummonedUnitDies
        | SmartEventType::AreaTriggerOnTrigger
        | SmartEventType::GameEventStart
        | SmartEventType::GameEventEnd
        | SmartEventType::GoLootStateChanged
        | SmartEventType::GoEventInform
        | SmartEventType::ActionDone => p[0] == 0 || p[0] == ctx.var0,
        // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3230-3243`): exact `spell->Id == p[0]`.
        SmartEventType::OnSpellCast
        | SmartEventType::OnSpellFailed
        | SmartEventType::OnSpellStart => ctx.var0 != 0 && p[0] == ctx.var0,
        SmartEventType::Damaged => ctx.var0 >= p[0] && (p[1] == 0 || ctx.var0 <= p[1]),
        // C++ `SmartScript::ProcessEvent` (`SmartScript.cpp:3314-3323`):
        // strict `[min, max]` bounds (`var0 >= min && var0 <= max`).
        SmartEventType::ReceiveHeal | SmartEventType::DamagedTarget => {
            ctx.var0 >= p[0] && ctx.var0 <= p[1]
        }
        SmartEventType::MovementInform
        | SmartEventType::WaypointStart
        | SmartEventType::WaypointReached
        | SmartEventType::WaypointPaused
        | SmartEventType::WaypointResumed
        | SmartEventType::WaypointStopped
        | SmartEventType::WaypointEnded => {
            (p[0] == 0 || p[0] == ctx.var0) && (p[1] == 0 || p[1] == ctx.var1)
        }
        SmartEventType::DataSet | SmartEventType::CounterSet => {
            p[0] == ctx.var0 && p[1] == ctx.var1
        }
        SmartEventType::TimedEventTriggered => p[0] == ctx.var0,
        SmartEventType::GossipSelect => p[0] == ctx.var0 && p[1] == ctx.var1,
        SmartEventType::TextOver => p[0] == ctx.var0 && (p[1] == 0 || p[1] == ctx.var1),
        SmartEventType::SceneTrigger => ctx
            .string_param
            .as_deref()
            .is_some_and(|s| s == holder.event_param_string),
        _ => true,
    }
}

#[cfg(test)]
mod p2_184_tests {
    use wow_core::ObjectGuid;

    use crate::smart_script::{
        SmartActionOutput, SmartActionType, SmartEventContext, SmartEventType, SmartScriptHolder,
        SmartScriptRuntime, SmartScriptStore, SmartScriptType, SmartTargetType, smart_event_flags,
    };

    fn row(
        entry: i64,
        event_id: u32,
        event_type: SmartEventType,
        event_params: [u32; 5],
        event_flags: u32,
        action_type: SmartActionType,
        action_params: [u32; 7],
    ) -> SmartScriptHolder {
        SmartScriptHolder {
            entry_or_guid: entry,
            source_type: SmartScriptType::Creature,
            event_id,
            link: 0,
            difficulties: Vec::new(),
            event_type: event_type as u8,
            event_phase_mask: 0,
            event_chance: 100,
            event_flags,
            event_params,
            event_param_string: String::new(),
            action_type: action_type as u8,
            action_params,
            target_type: SmartTargetType::Self_ as u8,
            target_params: [0; 4],
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            target_o: 0.0,
        }
    }

    #[test]
    fn p2_184_textover_strict_lt_rearm_and_simpletalk_no_arm_like_cpp() {
        let entry = 9184;
        let store = SmartScriptStore::from_rows(vec![
            // Aggro -> Talk(group=1, duration=2000ms)
            row(
                entry,
                0,
                SmartEventType::Aggro,
                [0; 5],
                0,
                SmartActionType::Talk,
                [1, 2_000, 0, 0, 0, 0, 0],
            ),
            // TextOver(group=1, entry=9184) -> Talk(group=2, duration=1000ms) (chains & re-arms!)
            row(
                entry,
                1,
                SmartEventType::TextOver,
                [1, entry as u32, 0, 0, 0],
                0,
                SmartActionType::Talk,
                [2, 1_000, 0, 0, 0, 0, 0],
            ),
            // TextOver(group=2, entry=0 wildcard) -> SimpleTalk(group=3, duration=1500ms) (must NOT arm!)
            row(
                entry,
                2,
                SmartEventType::TextOver,
                [2, 0, 0, 0, 0],
                0,
                SmartActionType::SimpleTalk,
                [3, 1_500, 0, 0, 0, 0, 0],
            ),
            // TextOver(group=3, entry=0) -> SetData(9, 9) (must NEVER fire from SimpleTalk)
            row(
                entry,
                3,
                SmartEventType::TextOver,
                [3, 0, 0, 0, 0],
                0,
                SmartActionType::SetData,
                [9, 9, 0, 0, 0, 0, 0],
            ),
            // TextOver(group=1, entry=9999 wrong entry) -> SetData(8, 8) (must NEVER fire)
            row(
                entry,
                4,
                SmartEventType::TextOver,
                [1, 9999, 0, 0, 0],
                0,
                SmartActionType::SetData,
                [8, 8, 0, 0, 0, 0, 0],
            ),
        ]);
        let mut rt = SmartScriptRuntime::new(store.get_script(entry, SmartScriptType::Creature), 7);
        rt.set_owner_entry_like_cpp(entry as u32);
        let ctx = SmartEventContext::default();

        // Aggro triggers Talk(1, 2000ms) and arms text timer to 2000ms.
        let aggro = rt.process_events_for(SmartEventType::Aggro, &ctx, Some(&store));
        assert_eq!(aggro.len(), 1);
        assert!(matches!(
            aggro[0],
            SmartActionOutput::Talk { group_id: 1, .. }
        ));

        // Exact diff == 2000ms must NOT fire yet (C++ strict `mTextTimer < diff`: 2000 - 2000 = 0).
        assert!(rt.on_update(2_000, &ctx, Some(&store)).is_empty());

        // Next tick (diff=1, 0 < 1) fires TextOver(1, 9184) -> Talk(2, 1000ms), skips wrong entry 9999.
        let chained = rt.on_update(1, &ctx, Some(&store));
        assert_eq!(chained.len(), 1);
        assert!(matches!(
            chained[0],
            SmartActionOutput::Talk { group_id: 2, .. }
        ));

        // Re-armed 1000ms timer fires on diff=1001 -> SimpleTalk(3, 1500ms).
        let chained2 = rt.on_update(1_001, &ctx, Some(&store));
        assert_eq!(chained2.len(), 1);
        assert!(matches!(
            chained2[0],
            SmartActionOutput::Talk { group_id: 3, .. }
        ));

        // SimpleTalk MUST NOT arm mUseTextTimer, so advancing 5000ms fires nothing.
        assert!(rt.on_update(5_000, &ctx, Some(&store)).is_empty());
    }

    #[test]
    fn p2_184_reached_home_just_summoned_damaged_target_spell_and_despawn_like_cpp() {
        let entry = 9185;
        let store = SmartScriptStore::from_rows(vec![
            // ReachedHome (repeatable) + Reset
            row(
                entry,
                0,
                SmartEventType::ReachedHome,
                [0; 5],
                0,
                SmartActionType::SetData,
                [1, 1, 0, 0, 0, 0, 0],
            ),
            row(
                entry,
                1,
                SmartEventType::Reset,
                [0; 5],
                0,
                SmartActionType::SetData,
                [1, 0, 0, 0, 0, 0, 0],
            ),
            // JustSummoned (NOT_REPEATABLE)
            row(
                entry,
                2,
                SmartEventType::JustSummoned,
                [0; 5],
                smart_event_flags::NOT_REPEATABLE,
                SmartActionType::SetData,
                [2, 1, 0, 0, 0, 0, 0],
            ),
            // DamagedTarget strict [50, 150], cooldown 3000..3000ms
            row(
                entry,
                3,
                SmartEventType::DamagedTarget,
                [50, 150, 3_000, 3_000, 0],
                0,
                SmartActionType::SetData,
                [3, 1, 0, 0, 0, 0, 0],
            ),
            // OnSpellStart(spell=1001, cd 2000..2000ms)
            row(
                entry,
                4,
                SmartEventType::OnSpellStart,
                [1001, 2_000, 2_000, 0, 0],
                0,
                SmartActionType::SetData,
                [4, 1, 0, 0, 0, 0, 0],
            ),
            // OnSpellCast(spell=1001, cd 0..0)
            row(
                entry,
                5,
                SmartEventType::OnSpellCast,
                [1001, 0, 0, 0, 0],
                0,
                SmartActionType::SetData,
                [5, 1, 0, 0, 0, 0, 0],
            ),
            // OnSpellFailed(spell=1001, cd 0..0)
            row(
                entry,
                6,
                SmartEventType::OnSpellFailed,
                [1001, 0, 0, 0, 0],
                0,
                SmartActionType::SetData,
                [6, 1, 0, 0, 0, 0, 0],
            ),
            // CorpseRemoved & OnDespawn
            row(
                entry,
                7,
                SmartEventType::CorpseRemoved,
                [0; 5],
                0,
                SmartActionType::SetData,
                [7, 1, 0, 0, 0, 0, 0],
            ),
            row(
                entry,
                8,
                SmartEventType::OnDespawn,
                [0; 5],
                0,
                SmartActionType::SetData,
                [8, 1, 0, 0, 0, 0, 0],
            ),
        ]);
        let mut rt =
            SmartScriptRuntime::new(store.get_script(entry, SmartScriptType::Creature), 11);
        let ctx = SmartEventContext::default();
        let summoner = ObjectGuid::new(0x2000, 42);
        let player = ObjectGuid::create_player(1, 55);

        // JustSummoned fires once (NOT_REPEATABLE).
        let js1 = rt.on_just_summoned_like_cpp(Some(summoner), &ctx, Some(&store));
        assert_eq!(js1.len(), 1);
        assert!(matches!(
            js1[0],
            SmartActionOutput::SetData {
                field: 2,
                data: 1,
                ..
            }
        ));
        assert!(
            rt.on_just_summoned_like_cpp(Some(summoner), &ctx, Some(&store))
                .is_empty()
        );

        // ReachedHome runs OnReset then ReachedHome and repeats on second call.
        let rh1 = rt.on_reached_home_like_cpp(&ctx, Some(&store));
        assert_eq!(rh1.len(), 2);
        assert!(matches!(
            rh1[0],
            SmartActionOutput::SetData {
                field: 1,
                data: 0,
                ..
            }
        ));
        assert!(matches!(
            rh1[1],
            SmartActionOutput::SetData {
                field: 1,
                data: 1,
                ..
            }
        ));
        let rh2 = rt.on_reached_home_like_cpp(&ctx, Some(&store));
        assert_eq!(rh2.len(), 2);

        // DamagedTarget enforces strict [50, 150] and 3000ms cooldown.
        assert!(
            rt.on_damaged_target_like_cpp(player, 49, &ctx, Some(&store))
                .is_empty()
        );
        assert!(
            rt.on_damaged_target_like_cpp(player, 151, &ctx, Some(&store))
                .is_empty()
        );
        assert_eq!(
            rt.on_damaged_target_like_cpp(player, 100, &ctx, Some(&store))
                .len(),
            1
        );
        assert!(
            rt.on_damaged_target_like_cpp(player, 100, &ctx, Some(&store))
                .is_empty()
        );
        let _ = rt.on_update(3_000, &ctx, Some(&store));
        assert_eq!(
            rt.on_damaged_target_like_cpp(player, 150, &ctx, Some(&store))
                .len(),
            1
        );

        // OnSpellStart/Cast/Failed require exact spell_id match and enforce p[1]..p[2] cooldown.
        assert!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellStart, 9999, &ctx, Some(&store))
                .is_empty()
        );
        assert!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellStart, 0, &ctx, Some(&store))
                .is_empty()
        );
        assert_eq!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellStart, 1001, &ctx, Some(&store))
                .len(),
            1
        );
        assert!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellStart, 1001, &ctx, Some(&store))
                .is_empty()
        );
        let _ = rt.on_update(2_000, &ctx, Some(&store));
        assert_eq!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellStart, 1001, &ctx, Some(&store))
                .len(),
            1
        );
        assert_eq!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellCast, 1001, &ctx, Some(&store))
                .len(),
            1
        );
        assert_eq!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellCast, 1001, &ctx, Some(&store))
                .len(),
            1
        );
        assert_eq!(
            rt.on_spell_lifecycle_like_cpp(SmartEventType::OnSpellFailed, 1001, &ctx, Some(&store))
                .len(),
            1
        );

        // CorpseRemoved and OnDespawn fire cleanly.
        assert_eq!(
            rt.on_corpse_removed_like_cpp(30, &ctx, Some(&store)).len(),
            1
        );
        assert_eq!(rt.on_despawn_like_cpp(&ctx, Some(&store)).len(), 1);
    }

    #[test]
    fn p2_185_polling_events_backoff_ooc_and_trigger_callbacks_like_cpp() {
        use crate::smart_script::{SmartNearbyFriendlyUnitSnapshot, SmartNearbyObjectSnapshot};

        let entry = 9186;
        let ally_cc = ObjectGuid::new(0x2000, 10);
        let ally_low = ObjectGuid::new(0x2000, 11);
        let near_creature = ObjectGuid::new(0x2000, 12);
        let near_go = ObjectGuid::new(0x2000, 13);
        let victim = ObjectGuid::create_player(1, 56);

        let store = SmartScriptStore::from_rows(vec![
            // 0: Range [10..25], repeat 3000..3000 -> SetData(1, 1)
            row(
                entry,
                0,
                SmartEventType::Range,
                [10, 25, 3_000, 3_000, 0],
                0,
                SmartActionType::SetData,
                [1, 1, 0, 0, 0, 0, 0],
            ),
            // 1: HasAura(spell=500, count=2, repeat 1000..1000) -> SetData(2, 1) (OOC + IC)
            row(
                entry,
                1,
                SmartEventType::HasAura,
                [500, 2, 1_000, 1_000, 0],
                0,
                SmartActionType::SetData,
                [2, 1, 0, 0, 0, 0, 0],
            ),
            // 2: HasAura(spell=501, count=0 absence, repeat 1000..1000) -> SetData(2, 0)
            row(
                entry,
                2,
                SmartEventType::HasAura,
                [501, 0, 1_000, 1_000, 0],
                0,
                SmartActionType::SetData,
                [2, 0, 0, 0, 0, 0, 0],
            ),
            // 3: VictimCasting(repeat 2000..2000, spell=600) -> SetData(3, 1)
            row(
                entry,
                3,
                SmartEventType::VictimCasting,
                [2_000, 2_000, 600, 0, 0],
                0,
                SmartActionType::SetData,
                [3, 1, 0, 0, 0, 0, 0],
            ),
            // 4: TargetBuffed(spell=700, count=2, repeat 2000..2000) -> SetData(4, 1)
            row(
                entry,
                4,
                SmartEventType::TargetBuffed,
                [700, 2, 2_000, 2_000, 0],
                0,
                SmartActionType::SetData,
                [4, 1, 0, 0, 0, 0, 0],
            ),
            // 5: FriendlyHealthPct(min=1, max=40, repeat 2000..2000, radius=20) -> SetData(5, 1)
            row(
                entry,
                5,
                SmartEventType::FriendlyHealthPct,
                [1, 40, 2_000, 2_000, 20],
                0,
                SmartActionType::SetData,
                [5, 1, 0, 0, 0, 0, 0],
            ),
            // 6: FriendlyIsCc(radius=20, repeat 2000..2000) -> SetData(6, 1)
            row(
                entry,
                6,
                SmartEventType::FriendlyIsCc,
                [20, 2_000, 2_000, 0, 0],
                0,
                SmartActionType::SetData,
                [6, 1, 0, 0, 0, 0, 0],
            ),
            // 7: FriendlyMissingBuff(spell=800, radius=20, repeat 2000..2000) -> SetData(7, 1)
            row(
                entry,
                7,
                SmartEventType::FriendlyMissingBuff,
                [800, 20, 2_000, 2_000, 0],
                0,
                SmartActionType::SetData,
                [7, 1, 0, 0, 0, 0, 0],
            ),
            // 8: DistanceCreature(guid=0, entry=333, dist=15, repeat=1000) -> SetData(8, 1)
            row(
                entry,
                8,
                SmartEventType::DistanceCreature,
                [0, 333, 15, 1_000, 0],
                0,
                SmartActionType::SetData,
                [8, 1, 0, 0, 0, 0, 0],
            ),
            // 9: DistanceGameObject(guid=444, entry=0, dist=10, repeat=1000) -> SetData(9, 1)
            row(
                entry,
                9,
                SmartEventType::DistanceGameObject,
                [444, 0, 10, 1_000, 0],
                0,
                SmartActionType::SetData,
                [9, 1, 0, 0, 0, 0, 0],
            ),
        ]);
        let mut rt =
            SmartScriptRuntime::new(store.get_script(entry, SmartScriptType::Creature), 31);
        assert_eq!(
            rt.needs_polling_world_queries_like_cpp(),
            (true, true, true)
        );

        // Out of combat: HasAura(count=2), HasAura(count=0 absence), FriendlyMissingBuff fire;
        // DistanceCreature/DistanceGameObject have InitTimer = 1000ms so do NOT fire at diff=500ms!
        let ooc_ctx = SmartEventContext {
            active_aura_stacks: vec![(500, 2)],
            nearby_friendly_units: vec![SmartNearbyFriendlyUnitSnapshot {
                guid: ally_low,
                distance: 10.0,
                health_pct: 30,
                in_combat: false,
                is_cc: false,
                active_auras: vec![],
            }],
            nearby_creatures: vec![SmartNearbyObjectSnapshot {
                guid: near_creature,
                entry: 333,
                spawn_id: 1,
                distance: 12.0,
            }],
            nearby_gameobjects: vec![SmartNearbyObjectSnapshot {
                guid: near_go,
                entry: 99,
                spawn_id: 444,
                distance: 8.0,
            }],
            ..SmartEventContext::default()
        };
        let out_ooc = rt.on_update(500, &ooc_ctx, Some(&store));
        assert_eq!(out_ooc.len(), 3); // HasAura(500,2), HasAura(501,0), FriendlyMissingBuff(800)

        // Advance another 500ms -> InitTimer(1000ms) for DistanceCreature & DistanceGameObject expires!
        let out_dist = rt.on_update(500, &ooc_ctx, Some(&store));
        assert!(out_dist.iter().any(|a| matches!(a, SmartActionOutput::SetData { field: 8, target, .. } if target.invoker == Some(near_creature))));
        assert!(out_dist.iter().any(|a| matches!(a, SmartActionOutput::SetData { field: 9, target, .. } if target.invoker == Some(near_go))));

        // Enter combat: Range miss triggers 500ms backoff; FriendlyIsCc empty triggers 1000..3000ms backoff.
        rt.set_in_combat(true);
        let miss_ctx = SmartEventContext {
            invoker: Some(victim),
            distance: Some(5.0),                // outside [10..25]
            target_casting_spell_id: Some(999), // wrong spell
            target_aura_stacks: vec![(700, 1)], // below count=2
            ..SmartEventContext::default()
        };
        assert!(rt.on_update(50, &miss_ctx, Some(&store)).is_empty());

        // 250ms later, even with distance=15.0, Range is still on 500ms miss backoff!
        let hit_ctx = SmartEventContext {
            invoker: Some(victim),
            distance: Some(15.0),
            target_casting_spell_id: Some(600),
            target_aura_stacks: vec![(700, 2)],
            nearby_friendly_units: vec![
                SmartNearbyFriendlyUnitSnapshot {
                    guid: ally_low,
                    distance: 12.0,
                    health_pct: 25,
                    in_combat: true,
                    is_cc: false,
                    active_auras: vec![800],
                },
                SmartNearbyFriendlyUnitSnapshot {
                    guid: ally_cc,
                    distance: 15.0,
                    health_pct: 90,
                    in_combat: true,
                    is_cc: true,
                    active_auras: vec![800],
                },
            ],
            ..SmartEventContext::default()
        };
        let out_mid = rt.on_update(250, &hit_ctx, Some(&store));
        assert!(
            !out_mid
                .iter()
                .any(|a| matches!(a, SmartActionOutput::SetData { field: 1, .. })),
            "Range must honor 500ms miss backoff"
        );
        assert!(
            out_mid
                .iter()
                .any(|a| matches!(a, SmartActionOutput::SetData { field: 3, .. }))
        );
        assert!(
            out_mid
                .iter()
                .any(|a| matches!(a, SmartActionOutput::SetData { field: 4, .. }))
        );
        assert!(out_mid.iter().any(|a| matches!(a, SmartActionOutput::SetData { field: 5, target, .. } if target.invoker == Some(ally_low))));

        // After full backoff (3000ms), both Range and FriendlyIsCc fire with their expected invokers.
        let out_after = rt.on_update(3_000, &hit_ctx, Some(&store));
        assert!(
            out_after
                .iter()
                .any(|a| matches!(a, SmartActionOutput::SetData { field: 1, .. }))
        );
        assert!(out_after.iter().any(|a| matches!(a, SmartActionOutput::SetData { field: 6, target, .. } if target.invoker == Some(ally_cc))));
    }
}
