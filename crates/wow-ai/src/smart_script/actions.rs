// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI action outputs, event context, and action dispatch (`SmartScript::ProcessAction`).

use rand::Rng;
use wow_core::{ObjectGuid, Position};

use super::engine::{ActiveActionList, RuntimeEvent, SmartScriptRuntime, TimedEvent, initial_timer_ms, roll_range};
use super::types::{
    SmartActionType, SmartEventType, SmartReactState, SmartScriptHolder, SmartScriptStore,
    SmartScriptType, SmartTargetType,
};

/// Target selector carried on every emitted [`SmartActionOutput`].
#[derive(Clone, Debug, PartialEq)]
pub struct SmartTargetSpec {
    pub target_type: SmartTargetType,
    pub params: [u32; 4],
    pub position: Position,
    pub invoker: Option<ObjectGuid>,
    pub stored: Vec<ObjectGuid>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FlagMutationOp {
    Set,
    Add,
    Remove,
}

/// Snapshot of world/combat context passed into SmartAI event evaluation.
#[derive(Clone, Debug, Default)]
pub struct SmartEventContext {
    pub invoker: Option<ObjectGuid>,
    pub var0: u32,
    pub var1: u32,
    pub string_param: Option<String>,
    pub health_pct: Option<u32>,
    pub mana_pct: Option<u32>,
    pub target_health_pct: Option<u32>,
    pub distance: Option<f32>,
    pub difficulty_id: u32,
    pub is_player_invoker: bool,
    pub active_auras: Vec<u32>,
}

/// Typed world/entity effect emitted by [`SmartScriptRuntime`] for host execution.
#[derive(Clone, Debug, PartialEq)]
pub enum SmartActionOutput {
    Talk {
        group_id: u32,
        duration_ms: u32,
        use_talk_target: bool,
        simple: bool,
        target: SmartTargetSpec,
    },
    Cast {
        spell_id: u32,
        cast_flags: u32,
        triggered_flags: u32,
        self_cast: bool,
        invoker_cast: bool,
        target: SmartTargetSpec,
    },
    SummonCreature {
        entry: u32,
        summon_type: u32,
        duration_ms: u32,
        attack_invoker: bool,
        flags: u32,
        target: SmartTargetSpec,
    },
    SummonGo {
        entry: u32,
        despawn_secs: u32,
        target: SmartTargetSpec,
    },
    ForceDespawn {
        delay_ms: u32,
        respawn_secs: u32,
        target: SmartTargetSpec,
    },
    FleeForAssist {
        with_emote: bool,
    },
    CallForHelp {
        radius: f32,
        with_emote: bool,
    },
    Evade {
        to_respawn_pos: bool,
    },
    Die {
        target: SmartTargetSpec,
    },
    KillUnit {
        target: SmartTargetSpec,
    },
    SetFaction {
        faction_id: u32,
        target: SmartTargetSpec,
    },
    SetReactState {
        state: SmartReactState,
    },
    SetEmoteState {
        emote_id: u32,
        target: SmartTargetSpec,
    },
    PlayEmote {
        emote_id: u32,
        target: SmartTargetSpec,
    },
    PlaySound {
        sound_id: u32,
        only_self: bool,
        target: SmartTargetSpec,
    },
    Morph {
        entry: u32,
        model_id: u32,
    },
    Mount {
        entry: u32,
        model_id: u32,
    },
    SetSheath {
        sheath: u32,
    },
    SetNpcFlags {
        op: FlagMutationOp,
        flags: u32,
        target: SmartTargetSpec,
    },
    SetUnitFieldBytes1 {
        apply: bool,
        bytes: u32,
        target: SmartTargetSpec,
    },
    OfferQuest {
        quest_id: u32,
        direct_add: bool,
        target: SmartTargetSpec,
    },
    FailQuest {
        quest_id: u32,
        target: SmartTargetSpec,
    },
    CallAreaExploredOrEventHappens {
        quest_id: u32,
        group: bool,
        target: SmartTargetSpec,
    },
    CallKilledMonster {
        creature_entry: u32,
        target: SmartTargetSpec,
    },
    AddItem {
        item_id: u32,
        count: u32,
        target: SmartTargetSpec,
    },
    RemoveItem {
        item_id: u32,
        count: u32,
        target: SmartTargetSpec,
    },
    RemoveAurasFromSpell {
        spell_id: u32,
        charges: u32,
        target: SmartTargetSpec,
    },
    InterruptSpell {
        with_delayed: bool,
        spell_id: u32,
        with_instant: bool,
        target: SmartTargetSpec,
    },
    MoveToPos {
        point_id: u32,
        position: Position,
        transport: bool,
        disable_pathfinding: bool,
    },
    SetHomePos {
        target: SmartTargetSpec,
    },
    SetRun {
        run: bool,
    },
    SetRoot {
        root: bool,
    },
    SetVisibility {
        visible: bool,
    },
    SetHealthPct {
        percent: u32,
        target: SmartTargetSpec,
    },
    SetData {
        field: u32,
        data: u32,
        target: SmartTargetSpec,
    },
    SetInstData {
        field: u32,
        data: u32,
        is_boss_state: bool,
    },
    Teleport {
        map_id: u32,
        position: Position,
        target: SmartTargetSpec,
    },
    CloseGossip,
    SendGossipMenu {
        menu_id: u32,
        option_id: u32,
        target: SmartTargetSpec,
    },
    WpStart {
        run: bool,
        path_id: u32,
        repeat: bool,
        quest_id: u32,
        despawn_time_ms: u32,
        react_state: u32,
    },
    WpPause {
        duration_ms: u32,
    },
    WpStop {
        despawn_time_ms: u32,
        quest_id: u32,
        fail_quest: bool,
    },
    WpResume,
    PlayAnimKit {
        anim_kit_id: u32,
        kit_type: u32,
        target: SmartTargetSpec,
    },
    ActivateGObject {
        target: SmartTargetSpec,
    },
    ResetGObject {
        target: SmartTargetSpec,
    },
    AttackStart {
        target: SmartTargetSpec,
    },
    AttackStop,
    CombatStop,
    SetInCombatWithZone,
    AddThreat {
        add: i32,
        target: SmartTargetSpec,
    },
    GameEventControl {
        event_id: u32,
        start: bool,
    },
    DoAction {
        action_id: u32,
        target: SmartTargetSpec,
    },
    SetDisableGravity {
        disable: bool,
    },
    SetPower {
        power_type: u32,
        amount: u32,
        target: SmartTargetSpec,
    },
    AddPower {
        power_type: u32,
        amount: u32,
        target: SmartTargetSpec,
    },
    RemovePower {
        power_type: u32,
        amount: u32,
        target: SmartTargetSpec,
    },
    CallScriptReset,
    ThreatSinglePct {
        delta_pct: i32,
        target: SmartTargetSpec,
    },
    ThreatAllPct {
        delta_pct: i32,
    },
    SetActive {
        active: bool,
    },
    SetOrientation {
        orientation: Option<f32>,
    },
    JumpToPos {
        position: Position,
        speed_xy: u32,
        speed_z: u32,
    },
    GoSetLootState {
        state: u8,
        target: SmartTargetSpec,
    },
    GoSetGoState {
        state: u8,
        target: SmartTargetSpec,
    },
    SetCorpseDelay {
        timer: u32,
        ignore_decay_ratio: bool,
    },
    SetHover {
        enable: bool,
    },
    SetImmunePc {
        immune: bool,
    },
    SetImmuneNpc {
        immune: bool,
    },
    SetUninteractible {
        uninteractible: bool,
    },
    SetIngamePhaseId {
        phase_id: u32,
        apply: bool,
        target: SmartTargetSpec,
    },
    PlayMovie {
        movie_id: u32,
        target: SmartTargetSpec,
    },
    EnableTempGObj {
        duration: u32,
        target: SmartTargetSpec,
    },
    SetMovementSpeed {
        move_type: u32,
        speed: f32,
        target: SmartTargetSpec,
    },
    PlaySpellVisualKit {
        kit_id: i32,
        kit_type: i32,
        duration: u32,
        target: SmartTargetSpec,
    },
    OverrideWeather {
        zone_id: u32,
        weather_id: u32,
        intensity: f32,
    },
    UnhandledAction {
        action_type: u8,
        params: [u32; 7],
        target: SmartTargetSpec,
    },
}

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
            SmartActionType::Talk => out.push(SmartActionOutput::Talk {
                group_id: p[0],
                duration_ms: p[1],
                use_talk_target: p[2] != 0,
                simple: false,
                target,
            }),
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
            SmartActionType::SetInCombatWithZone => out.push(SmartActionOutput::SetInCombatWithZone),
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
            SmartActionType::SetVisibility => out.push(SmartActionOutput::SetVisibility {
                visible: p[0] != 0,
            }),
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
            SmartActionType::SetUninteractible => {
                out.push(SmartActionOutput::SetUninteractible {
                    uninteractible: p[0] != 0,
                })
            }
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
            _ => out.push(SmartActionOutput::UnhandledAction {
                action_type: holder.action_type,
                params: p,
                target,
            }),
        }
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
