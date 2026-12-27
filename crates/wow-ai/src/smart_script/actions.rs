// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI action dispatch (`SmartScript::ProcessAction`).

use rand::Rng;
use wow_core::{ObjectGuid, Position};

use super::action_output::{FlagMutationOp, SmartActionOutput, SmartEventContext, SmartTargetSpec};
use super::engine::{
    ActiveActionList, RuntimeEvent, SmartScriptRuntime, TimedEvent, initial_timer_ms, roll_range,
};
use super::types::{
    SmartActionType, SmartEventType, SmartReactState, SmartScriptHolder, SmartScriptStore,
    SmartScriptType, SmartTargetType, smart_event_flags,
};

impl SmartScriptRuntime {
    pub(super) fn build_target(
        &self,
        holder: &SmartScriptHolder,
        ctx: &SmartEventContext,
    ) -> SmartTargetSpec {
        let target_type = holder.target().unwrap_or(SmartTargetType::None);
        let stored = if target_type == SmartTargetType::Stored {
            self.stored_targets(holder.target_params[0]).to_vec()
        } else {
            Vec::new()
        };
        SmartTargetSpec {
            target_type,
            params: holder.target_params,
            position: Position::new(
                holder.target_x,
                holder.target_y,
                holder.target_z,
                holder.target_o,
            ),
            invoker: ctx.invoker,
            stored,
        }
    }

    pub(super) fn execute_action(
        &mut self,
        holder: &SmartScriptHolder,
        ctx: &SmartEventContext,
        store: Option<&SmartScriptStore>,
        out: &mut Vec<SmartActionOutput>,
    ) {
        let p = holder.action_params;
        let target = self.build_target(holder, ctx);
        let Some(action) = holder.action() else {
            out.push(SmartActionOutput::UnhandledAction {
                action_type: holder.action_type,
                params: p,
                target,
            });
            return;
        };

        match action {
            SmartActionType::None => {}
            SmartActionType::Talk => {
                self.arm_text_timer_like_cpp(p[0], self.owner_entry, p[1]);
                out.push(SmartActionOutput::Talk {
                    group_id: p[0],
                    duration_ms: p[1],
                    use_talk_target: p[2] != 0,
                    simple: false,
                    target,
                });
            }
            SmartActionType::SimpleTalk => out.push(SmartActionOutput::Talk {
                group_id: p[0],
                duration_ms: 0,
                use_talk_target: false,
                simple: true,
                target,
            }),
            SmartActionType::SetFaction => out.push(SmartActionOutput::SetFaction {
                faction_id: p[0],
                target,
            }),
            SmartActionType::MorphToEntryOrModel => out.push(SmartActionOutput::Morph {
                entry: p[0],
                model_id: p[1],
            }),
            SmartActionType::MountToEntryOrModel => out.push(SmartActionOutput::Mount {
                entry: p[0],
                model_id: p[1],
            }),
            SmartActionType::Sound => out.push(SmartActionOutput::PlaySound {
                sound_id: p[0],
                only_self: p[1] != 0,
                target,
            }),
            SmartActionType::RandomSound => {
                let choices: Vec<u32> = p[0..5].iter().copied().filter(|&s| s != 0).collect();
                if !choices.is_empty() {
                    let sound_id = choices[self.rng.gen_range(0..choices.len())];
                    out.push(SmartActionOutput::PlaySound {
                        sound_id,
                        only_self: p[5] != 0,
                        target,
                    });
                }
            }
            SmartActionType::PlayEmote => out.push(SmartActionOutput::PlayEmote {
                emote_id: p[0],
                target,
            }),
            SmartActionType::RandomEmote => {
                let choices: Vec<u32> = p[0..6].iter().copied().filter(|&e| e != 0).collect();
                if !choices.is_empty() {
                    let emote_id = choices[self.rng.gen_range(0..choices.len())];
                    out.push(SmartActionOutput::PlayEmote { emote_id, target });
                }
            }
            SmartActionType::SetEmoteState => out.push(SmartActionOutput::SetEmoteState {
                emote_id: p[0],
                target,
            }),
            SmartActionType::FailQuest => out.push(SmartActionOutput::FailQuest {
                quest_id: p[0],
                target,
            }),
            SmartActionType::OfferQuest => out.push(SmartActionOutput::OfferQuest {
                quest_id: p[0],
                direct_add: p[1] != 0,
                target,
            }),
            SmartActionType::SetReactState => {
                self.react_state = SmartReactState::from_raw(p[0]);
                out.push(SmartActionOutput::SetReactState {
                    state: self.react_state,
                });
            }
            SmartActionType::ActivateGObject | SmartActionType::ActivateGameObject => {
                out.push(SmartActionOutput::ActivateGObject { target });
            }
            SmartActionType::ResetGObject => out.push(SmartActionOutput::ResetGObject { target }),
            SmartActionType::Cast => out.push(SmartActionOutput::Cast {
                spell_id: p[0],
                cast_flags: p[1],
                triggered_flags: p[2],
                self_cast: false,
                invoker_cast: false,
                target,
            }),
            SmartActionType::SelfCast => out.push(SmartActionOutput::Cast {
                spell_id: p[0],
                cast_flags: p[1],
                triggered_flags: 0,
                self_cast: true,
                invoker_cast: false,
                target,
            }),
            SmartActionType::InvokerCast => out.push(SmartActionOutput::Cast {
                spell_id: p[0],
                cast_flags: p[1],
                triggered_flags: 0,
                self_cast: false,
                invoker_cast: true,
                target,
            }),
            SmartActionType::SummonCreature => out.push(SmartActionOutput::SummonCreature {
                entry: p[0],
                summon_type: p[1],
                duration_ms: p[2],
                attack_invoker: p[3] != 0,
                flags: p[4],
                target,
            }),
            SmartActionType::SummonGo => out.push(SmartActionOutput::SummonGo {
                entry: p[0],
                despawn_secs: p[1],
                target,
            }),
            SmartActionType::AutoAttack => self.auto_attack = p[0] != 0,
            SmartActionType::AllowCombatMovement => self.allow_combat_movement = p[0] != 0,
            SmartActionType::SetEventPhase => {
                if p[0] <= 12 {
                    self.event_phase = p[0];
                }
            }
            SmartActionType::IncEventPhase => {
                if p[0] > 0 {
                    self.event_phase = self.event_phase.saturating_add(p[0]).min(12);
                } else if p[1] > 0 {
                    self.event_phase = self.event_phase.saturating_sub(p[1]);
                }
            }
            SmartActionType::RandomPhase => {
                let choices: Vec<u32> = p[0..6]
                    .iter()
                    .copied()
                    .filter(|&ph| ph > 0 && ph <= 12)
                    .collect();
                if !choices.is_empty() {
                    self.event_phase = choices[self.rng.gen_range(0..choices.len())];
                }
            }
            SmartActionType::RandomPhaseRange => {
                let lo = p[0].min(p[1]).min(12);
                let hi = p[0].max(p[1]).min(12);
                self.event_phase = self.rng.gen_range(lo..=hi);
            }
            SmartActionType::Evade => out.push(SmartActionOutput::Evade {
                to_respawn_pos: p[0] == 0,
            }),
            SmartActionType::FleeForAssist => out.push(SmartActionOutput::FleeForAssist {
                with_emote: p[0] != 0,
            }),
            SmartActionType::CallAreaExploredOrEventHappens => {
                out.push(SmartActionOutput::CallAreaExploredOrEventHappens {
                    quest_id: p[0],
                    group: false,
                    target,
                });
            }
            SmartActionType::CallGroupEventHappens => {
                out.push(SmartActionOutput::CallAreaExploredOrEventHappens {
                    quest_id: p[0],
                    group: true,
                    target,
                });
            }
            SmartActionType::CombatStop => out.push(SmartActionOutput::CombatStop),
            SmartActionType::RemoveAurasFromSpell => {
                out.push(SmartActionOutput::RemoveAurasFromSpell {
                    spell_id: p[0],
                    charges: p[1],
                    target,
                });
            }
            SmartActionType::CallKilledMonster => out.push(SmartActionOutput::CallKilledMonster {
                creature_entry: p[0],
                target,
            }),
            SmartActionType::SetInstData => out.push(SmartActionOutput::SetInstData {
                field: p[0],
                data: p[1],
                is_boss_state: p[2] != 0,
            }),
            SmartActionType::Die => out.push(SmartActionOutput::Die { target }),
            SmartActionType::KillUnit => out.push(SmartActionOutput::KillUnit { target }),
            SmartActionType::SetInCombatWithZone => {
                out.push(SmartActionOutput::SetInCombatWithZone)
            }
            SmartActionType::CallForHelp => out.push(SmartActionOutput::CallForHelp {
                radius: p[0] as f32,
                with_emote: p[1] != 0,
            }),
            SmartActionType::SetSheath => out.push(SmartActionOutput::SetSheath { sheath: p[0] }),
            SmartActionType::ForceDespawn => out.push(SmartActionOutput::ForceDespawn {
                delay_ms: p[0],
                respawn_secs: p[1],
                target,
            }),
            SmartActionType::SetInvincibilityHpLevel => {
                self.invincibility_hp_level = p[0].max(p[1]);
            }
            SmartActionType::SetData => out.push(SmartActionOutput::SetData {
                field: p[0],
                data: p[1],
                target,
            }),
            SmartActionType::AttackStop => out.push(SmartActionOutput::AttackStop),
            SmartActionType::AttackStart => out.push(SmartActionOutput::AttackStart { target }),
            SmartActionType::SetVisibility => {
                out.push(SmartActionOutput::SetVisibility { visible: p[0] != 0 })
            }
            SmartActionType::AddItem => out.push(SmartActionOutput::AddItem {
                item_id: p[0],
                count: p[1].max(1),
                target,
            }),
            SmartActionType::RemoveItem => out.push(SmartActionOutput::RemoveItem {
                item_id: p[0],
                count: p[1].max(1),
                target,
            }),
            SmartActionType::SetRun => out.push(SmartActionOutput::SetRun { run: p[0] != 0 }),
            SmartActionType::SetRoot => out.push(SmartActionOutput::SetRoot { root: p[0] != 0 }),
            SmartActionType::Teleport => out.push(SmartActionOutput::Teleport {
                map_id: p[0],
                position: target.position,
                target,
            }),
            SmartActionType::SetCounter => {
                let id = p[0];
                let new_val = if p[2] != 0 {
                    p[1]
                } else {
                    self.counter(id).saturating_add(p[1])
                };
                self.counters.insert(id, new_val);
                let mut c_ctx = ctx.clone();
                c_ctx.var0 = id;
                c_ctx.var1 = new_val;
                out.extend(self.process_events_for(SmartEventType::CounterSet, &c_ctx, store));
            }
            SmartActionType::StoreTargetList => {
                if let Some(inv) = ctx.invoker {
                    self.stored_targets.insert(p[0], vec![inv]);
                }
            }
            SmartActionType::AddToStoredTargetList => {
                if let Some(inv) = ctx.invoker {
                    self.stored_targets.entry(p[0]).or_default().push(inv);
                }
            }
            SmartActionType::CreateTimedEvent => {
                let id = p[0];
                let init = roll_range(&mut self.rng, p[1], p[2]);
                let chance = if p[5] == 0 { 100 } else { p[5].min(100) };
                self.timed_events.retain(|e| e.id != id);
                self.timed_events.push(TimedEvent {
                    id,
                    timer_ms: init,
                    repeat_min_ms: p[3],
                    repeat_max_ms: p[4],
                    chance,
                    active: true,
                });
            }
            SmartActionType::TriggerTimedEvent => {
                let mut t_ctx = ctx.clone();
                t_ctx.var0 = p[0];
                out.extend(self.process_events_for(
                    SmartEventType::TimedEventTriggered,
                    &t_ctx,
                    store,
                ));
            }
            SmartActionType::TriggerRandomTimedEvent => {
                let id = roll_range(&mut self.rng, p[0], p[1]);
                let mut t_ctx = ctx.clone();
                t_ctx.var0 = id;
                out.extend(self.process_events_for(
                    SmartEventType::TimedEventTriggered,
                    &t_ctx,
                    store,
                ));
            }
            SmartActionType::RemoveTimedEvent => self.timed_events.retain(|e| e.id != p[0]),
            SmartActionType::CallTimedActionList => {
                self.start_timed_action_list(p[0], p[1] != 0, p[2], store);
            }
            SmartActionType::CallRandomTimedActionList => {
                let candidates: Vec<u32> = p.iter().copied().filter(|&id| id != 0).collect();
                if !candidates.is_empty() {
                    let chosen = candidates[self.rng.gen_range(0..candidates.len())];
                    self.start_timed_action_list(chosen, false, 0, store);
                }
            }
            SmartActionType::CallRandomRangeTimedActionList => {
                let min_id = p[0];
                let max_id = p[1].max(min_id);
                if min_id != 0 {
                    let chosen = if min_id == max_id {
                        min_id
                    } else {
                        self.rng.gen_range(min_id..=max_id)
                    };
                    self.start_timed_action_list(chosen, false, 0, store);
                }
            }
            SmartActionType::WpStart => out.push(SmartActionOutput::WpStart {
                run: p[0] != 0,
                path_id: p[1],
                repeat: p[2] != 0,
                quest_id: p[3],
                despawn_time_ms: p[4],
                react_state: p[5],
            }),
            SmartActionType::WpPause => out.push(SmartActionOutput::WpPause { duration_ms: p[0] }),
            SmartActionType::WpStop => out.push(SmartActionOutput::WpStop {
                despawn_time_ms: p[0],
                quest_id: p[1],
                fail_quest: p[2] != 0,
            }),
            SmartActionType::WpResume => out.push(SmartActionOutput::WpResume),
            SmartActionType::MoveToPos => out.push(SmartActionOutput::MoveToPos {
                point_id: p[0],
                position: target.position,
                transport: p[1] != 0,
                disable_pathfinding: p[2] != 0,
            }),
            SmartActionType::CloseGossip => out.push(SmartActionOutput::CloseGossip),
            SmartActionType::SendGossipMenu => out.push(SmartActionOutput::SendGossipMenu {
                menu_id: p[0],
                option_id: p[1],
                target,
            }),
            SmartActionType::SetNpcFlag => out.push(SmartActionOutput::SetNpcFlags {
                op: FlagMutationOp::Set,
                flags: p[0],
                target,
            }),
            SmartActionType::AddNpcFlag => out.push(SmartActionOutput::SetNpcFlags {
                op: FlagMutationOp::Add,
                flags: p[0],
                target,
            }),
            SmartActionType::RemoveNpcFlag => out.push(SmartActionOutput::SetNpcFlags {
                op: FlagMutationOp::Remove,
                flags: p[0],
                target,
            }),
            SmartActionType::SetUnitFieldBytes1 => {
                out.push(SmartActionOutput::SetUnitFieldBytes1 {
                    apply: true,
                    bytes: p[0],
                    target,
                });
            }
            SmartActionType::RemoveUnitFieldBytes1 => {
                out.push(SmartActionOutput::SetUnitFieldBytes1 {
                    apply: false,
                    bytes: p[0],
                    target,
                });
            }
            SmartActionType::InterruptSpell => out.push(SmartActionOutput::InterruptSpell {
                with_delayed: p[0] != 0,
                spell_id: p[1],
                with_instant: p[2] != 0,
                target,
            }),
            SmartActionType::SetHomePos => out.push(SmartActionOutput::SetHomePos { target }),
            SmartActionType::DisableEvade => self.disable_evade = p[0] != 0,
            SmartActionType::AddThreat => out.push(SmartActionOutput::AddThreat {
                add: p[0] as i32 - p[1] as i32,
                target,
            }),
            SmartActionType::PlayAnimKit => out.push(SmartActionOutput::PlayAnimKit {
                anim_kit_id: p[0],
                kit_type: p[1],
                target,
            }),
            SmartActionType::GameEventStart => out.push(SmartActionOutput::GameEventControl {
                event_id: p[0],
                start: true,
            }),
            SmartActionType::GameEventStop => out.push(SmartActionOutput::GameEventControl {
                event_id: p[0],
                start: false,
            }),
            SmartActionType::SetHealthPct => out.push(SmartActionOutput::SetHealthPct {
                percent: p[0],
                target,
            }),
            SmartActionType::DoAction => out.push(SmartActionOutput::DoAction {
                action_id: p[0],
                target,
            }),
            SmartActionType::SetDisableGravity => {
                out.push(SmartActionOutput::SetDisableGravity { disable: p[0] != 0 })
            }
            SmartActionType::SetPower => out.push(SmartActionOutput::SetPower {
                power_type: p[0],
                amount: p[1],
                target,
            }),
            SmartActionType::AddPower => out.push(SmartActionOutput::AddPower {
                power_type: p[0],
                amount: p[1],
                target,
            }),
            SmartActionType::RemovePower => out.push(SmartActionOutput::RemovePower {
                power_type: p[0],
                amount: p[1],
                target,
            }),
            SmartActionType::CallScriptReset => {
                self.event_phase = 0;
                self.timed_events.clear();
                out.push(SmartActionOutput::CallScriptReset);
            }
            SmartActionType::ThreatSinglePct => out.push(SmartActionOutput::ThreatSinglePct {
                delta_pct: ((p[0] as i32).saturating_sub(p[1] as i32)).max(-100),
                target,
            }),
            SmartActionType::ThreatAllPct => out.push(SmartActionOutput::ThreatAllPct {
                delta_pct: ((p[0] as i32).saturating_sub(p[1] as i32)).max(-100),
            }),
            SmartActionType::SetActive => {
                out.push(SmartActionOutput::SetActive { active: p[0] != 0 })
            }
            SmartActionType::SetOrientation => {
                let orientation = (SmartTargetType::from_raw(holder.target_type)
                    == Some(SmartTargetType::Position))
                .then_some(holder.target_o);
                out.push(SmartActionOutput::SetOrientation { orientation });
            }
            SmartActionType::JumpToPos => out.push(SmartActionOutput::JumpToPos {
                position: target.position,
                speed_xy: p[0],
                speed_z: p[1],
            }),
            SmartActionType::GoSetLootState => out.push(SmartActionOutput::GoSetLootState {
                state: p[0] as u8,
                target,
            }),
            SmartActionType::GoSetGoState => out.push(SmartActionOutput::GoSetGoState {
                state: p[0] as u8,
                target,
            }),
            // C++ SmartScript.cpp:2120 passes `!e.action.corpseDelay.includeDecayRatio`.
            SmartActionType::SetCorpseDelay => out.push(SmartActionOutput::SetCorpseDelay {
                timer: p[0],
                ignore_decay_ratio: p[1] == 0,
            }),
            SmartActionType::SetHover => {
                out.push(SmartActionOutput::SetHover { enable: p[0] != 0 })
            }
            SmartActionType::SetImmunePc => {
                out.push(SmartActionOutput::SetImmunePc { immune: p[0] != 0 })
            }
            SmartActionType::SetImmuneNpc => {
                out.push(SmartActionOutput::SetImmuneNpc { immune: p[0] != 0 })
            }
            SmartActionType::SetUninteractible => out.push(SmartActionOutput::SetUninteractible {
                uninteractible: p[0] != 0,
            }),
            // C++ SmartScript.cpp:1098 checks `apply == 1` strictly (not `!= 0`).
            SmartActionType::SetIngamePhaseId => out.push(SmartActionOutput::SetIngamePhaseId {
                phase_id: p[0],
                apply: p[1] == 1,
                target,
            }),
            SmartActionType::PlayMovie => out.push(SmartActionOutput::PlayMovie {
                movie_id: p[0],
                target,
            }),
            SmartActionType::EnableTempGObj => out.push(SmartActionOutput::EnableTempGObj {
                duration: p[0],
                target,
            }),
            SmartActionType::SetMovementSpeed => {
                // C++ SmartScript.cpp:2329: integer + fraction / 10^(floor(log10(max(1, fraction))) + 1).
                let frac = p[2] as f32;
                let digits = (p[2].max(1) as f32).log10().floor() + 1.0;
                let speed = p[1] as f32 + frac / 10_f32.powf(digits);
                out.push(SmartActionOutput::SetMovementSpeed {
                    move_type: p[0],
                    speed,
                    target,
                });
            }
            SmartActionType::PlaySpellVisualKit => {
                out.push(SmartActionOutput::PlaySpellVisualKit {
                    kit_id: p[0] as i32,
                    kit_type: p[1] as i32,
                    duration: p[2],
                    target,
                })
            }
            SmartActionType::OverrideWeather => out.push(SmartActionOutput::OverrideWeather {
                zone_id: p[0],
                weather_id: p[1],
                intensity: p[2] as f32,
            }),
            SmartActionType::SetInstData64 => out.push(SmartActionOutput::SetInstData64 {
                field: p[0],
                target,
            }),
            SmartActionType::SendTargetToTarget => {
                out.push(SmartActionOutput::SendTargetToTarget { id: p[0], target })
            }
            SmartActionType::SetHealthRegen => out.push(SmartActionOutput::SetHealthRegen {
                enabled: p[0] != 0,
                target,
            }),
            SmartActionType::RespawnBySpawnId => out.push(SmartActionOutput::RespawnBySpawnId {
                spawn_type: p[0],
                spawn_id: p[1],
            }),
            SmartActionType::PlayCinematic => out.push(SmartActionOutput::PlayCinematic {
                cinematic_id: p[0],
                target,
            }),
            SmartActionType::OverrideLight => out.push(SmartActionOutput::OverrideLight {
                zone_id: p[0],
                area_light_id: p[1],
                override_light_id: p[2],
                transition_ms: p[3],
            }),
            SmartActionType::MoveOffset => out.push(SmartActionOutput::MoveOffset {
                point_id: p[0],
                offset: [holder.target_x, holder.target_y, holder.target_z],
                while_charmed: (holder.event_flags & smart_event_flags::WHILE_CHARMED) != 0,
                target,
            }),
            SmartActionType::RandomMove => out.push(SmartActionOutput::RandomMove {
                distance: p[0],
                target,
            }),
            // C++ SmartScriptMgr.h:1125-1130: p[0]=movementSlot, p[1]=pauseTimer, p[2]=force.
            SmartActionType::PauseMovement => out.push(SmartActionOutput::PauseMovement {
                movement_slot: p[0],
                pause_timer_ms: p[1],
                force: p[2] != 0,
                target,
            }),
            SmartActionType::SetRangedMovement => out.push(SmartActionOutput::SetRangedMovement {
                distance: p[0],
                angle_deg: p[1],
                target,
            }),
            SmartActionType::Equip => out.push(SmartActionOutput::Equip {
                entry: p[0] as i8,
                mask: p[1],
                slots: [p[2], p[3], p[4]],
                target,
            }),
            SmartActionType::LoadEquipment => out.push(SmartActionOutput::LoadEquipment {
                id: p[0] as i8,
                force: p[1] != 0,
                target,
            }),
            // C++ SmartScript.cpp:1103-1113: strict `apply == 1` check.
            SmartActionType::SetIngamePhaseGroup => {
                out.push(SmartActionOutput::SetIngamePhaseGroup {
                    phase_group_id: p[0],
                    apply: p[1] == 1,
                    target,
                });
            }
            // C++ SmartScriptMgr.h:698-706: p[0]=spell, p[1]=castFlags, p[2]=targetType, p[3..6]=targetParam1..3.
            SmartActionType::CrossCast => {
                let caster_type = u8::try_from(p[2])
                    .ok()
                    .and_then(SmartTargetType::from_raw)
                    .unwrap_or(SmartTargetType::None);
                let stored = if caster_type == SmartTargetType::Stored {
                    self.stored_targets(p[3]).to_vec()
                } else {
                    Vec::new()
                };
                out.push(SmartActionOutput::CrossCast {
                    spell_id: p[0],
                    cast_flags: p[1],
                    caster_target: SmartTargetSpec {
                        target_type: caster_type,
                        params: [p[3], p[4], p[5], 0],
                        position: Position::new(0.0, 0.0, 0.0, 0.0),
                        invoker: ctx.invoker,
                        stored,
                    },
                    target,
                });
            }
            // C++ SmartScriptMgr.h:1235-1239: p[0]=eventId, p[1]=useSaiTargetAsGameEventSource.
            SmartActionType::TriggerGameEvent => out.push(SmartActionOutput::TriggerGameEvent {
                event_id: p[0],
                use_sai_target_as_source: p[1] != 0,
                target,
            }),
            // C++ SmartScriptMgr.h:1077-1080: p[0..7] = candidate waypoint path IDs (0 skipped).
            SmartActionType::StartClosestWaypoint => {
                out.push(SmartActionOutput::StartClosestWaypoint {
                    path_ids: p,
                    target,
                });
            }
            // C++ SmartScriptMgr.h:864-867: p[0] = taxi path ID.
            SmartActionType::ActivateTaxi => out.push(SmartActionOutput::ActivateTaxi {
                taxi_path_id: p[0],
                target,
            }),
            // C++ SmartScriptMgr.h:795-799: p[0] = creature entry, p[1] = updateLevel != 0.
            SmartActionType::UpdateTemplate => out.push(SmartActionOutput::UpdateTemplate {
                entry: p[0],
                update_level: p[1] != 0,
                target,
            }),
            // C++ SmartScript.cpp:2125-2209: instant when minDelay == 0 && maxDelay == 0;
            // otherwise schedules a one-shot SMART_EVENT_UPDATE using raw min/max ms.
            SmartActionType::SpawnSpawnGroup | SmartActionType::DespawnSpawnGroup => {
                let (group_id, min_delay, max_delay, spawn_flags) = (p[0], p[1], p[2], p[3]);
                if min_delay == 0 && max_delay == 0 {
                    if action == SmartActionType::SpawnSpawnGroup {
                        out.push(SmartActionOutput::SpawnSpawnGroup {
                            group_id,
                            spawn_flags,
                        });
                    } else {
                        out.push(SmartActionOutput::DespawnSpawnGroup {
                            group_id,
                            spawn_flags,
                        });
                    }
                } else {
                    self.push_stored_event(SmartScriptHolder {
                        entry_or_guid: holder.entry_or_guid,
                        source_type: holder.source_type,
                        event_id: holder.event_id,
                        link: 0,
                        difficulties: Vec::new(),
                        event_type: SmartEventType::Update as u8,
                        event_phase_mask: 0,
                        event_chance: 100,
                        event_flags: smart_event_flags::NOT_REPEATABLE,
                        event_params: [min_delay, max_delay, 0, 0, 0],
                        event_param_string: String::new(),
                        action_type: action as u8,
                        action_params: [group_id, 0, 0, spawn_flags, 0, 0, 0],
                        target_type: holder.target_type,
                        target_params: holder.target_params,
                        target_x: holder.target_x,
                        target_y: holder.target_y,
                        target_z: holder.target_z,
                        target_o: holder.target_o,
                    });
                }
            }
            SmartActionType::Follow => out.push(SmartActionOutput::Follow {
                dist: p[0],
                angle: p[1],
                entry: p[2],
                credit: p[3],
                credit_type: p[4],
                target,
            }),
            SmartActionType::SummonCreatureGroup => {
                out.push(SmartActionOutput::SummonCreatureGroup {
                    group: p[0] as u8,
                    attack_invoker: p[1] != 0,
                    invoker: ctx.invoker,
                })
            }
            SmartActionType::ScenePlay => out.push(SmartActionOutput::ScenePlay {
                scene_id: p[0],
                target,
            }),
            SmartActionType::SceneCancel => out.push(SmartActionOutput::SceneCancel {
                scene_id: p[0],
                target,
            }),
            SmartActionType::CreateConversation => {
                out.push(SmartActionOutput::CreateConversation {
                    conversation_id: p[0],
                    target,
                })
            }
            SmartActionType::BecomePersonalCloneForPlayer => {
                // C++ `SmartScript.cpp:2494`: unconditionally truncate trailing action-list rows
                // (`event_id > e.event_id`), including while executing inside `update_action_list`.
                self.pending_action_list_truncate_after = Some(
                    self.pending_action_list_truncate_after
                        .map_or(holder.event_id, |prev| prev.min(holder.event_id)),
                );
                if let Some(al) = self.action_list.as_mut() {
                    al.events.retain(|ev| ev.holder.event_id <= holder.event_id);
                }
                let position = target.position;
                let invoker = ctx.invoker.or(self.last_invoker);
                out.push(SmartActionOutput::BecomePersonalCloneForPlayer {
                    summon_type: p[0],
                    duration_ms: p[1],
                    entry_or_guid: holder.entry_or_guid,
                    event_id: holder.event_id,
                    target,
                    position,
                    invoker,
                });
            }
        }
    }

    /// C++ `SmartScript::SetTimedActionList` (`SmartScript.cpp:4180-4215`): start a timed action
    /// list at `start_from_event_id` (dropping rows with `event_id < start_from_event_id`) and
    /// preserving `invoker` for its events. Returns `true` if at least one row was scheduled.
    pub fn start_timed_action_list_from_like_cpp(
        &mut self,
        list_id: i64,
        start_from_event_id: u32,
        timer_update_type: u32,
        invoker: Option<ObjectGuid>,
        store: &SmartScriptStore,
    ) -> bool {
        let rows = store.get_script(list_id, SmartScriptType::TimedActionList);
        let events: Vec<RuntimeEvent> = rows
            .iter()
            .filter(|holder| holder.event_id >= start_from_event_id)
            .cloned()
            .map(|holder| {
                let timer_ms = initial_timer_ms(&holder, &mut self.rng);
                RuntimeEvent {
                    holder,
                    timer_ms,
                    active: true,
                    run_once: false,
                }
            })
            .collect();
        if events.is_empty() {
            return false;
        }
        self.action_list = Some(ActiveActionList {
            events,
            stop_after_combat: false,
            timer_update_type,
        });
        self.action_list_invoker = invoker;
        self.pending_action_list_truncate_after = None;
        true
    }

    fn start_timed_action_list(
        &mut self,
        list_id: u32,
        stop_after_combat: bool,
        timer_update_type: u32,
        store: Option<&SmartScriptStore>,
    ) {
        let Some(store) = store else {
            return;
        };
        let rows = store.get_script(i64::from(list_id), SmartScriptType::TimedActionList);
        if rows.is_empty() {
            return;
        }
        let events = rows
            .iter()
            .cloned()
            .map(|holder| {
                let timer_ms = initial_timer_ms(&holder, &mut self.rng);
                RuntimeEvent {
                    holder,
                    timer_ms,
                    active: true,
                    run_once: false,
                }
            })
            .collect();
        self.action_list = Some(ActiveActionList {
            events,
            stop_after_combat,
            timer_update_type,
        });
    }
}
